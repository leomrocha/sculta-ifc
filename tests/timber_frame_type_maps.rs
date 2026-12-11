use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const MODEL: &str = include_str!("fixtures/timber-frame/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let t = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "sculta-timber-type-maps-{}-{t}",
            std::process::id()
        ));
        std::fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn guid(n: u32) -> String {
    format!("0f{n:020}")
}

fn annotated(extra_script: &str, change: impl FnOnce(&mut Value)) -> String {
    let (source, comments) = MODEL.split_once(START).unwrap();
    let payload = comments
        .lines()
        .take_while(|line| *line != "# sculta-ifc:end")
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    let mut model = serde_json::from_str::<Value>(&payload).unwrap();
    change(&mut model);
    format!("{source}{extra_script}{START}# {model}\n# sculta-ifc:end\n")
}

fn run(source: &str, output: &Path) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sculta-ifc"))
        .args(["export", "--script", "-", "--out"])
        .arg(output)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(source.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn good(source: &str, output: &Path) -> String {
    let result = run(source, output);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    std::fs::read_to_string(output).unwrap()
}

fn type_map<'a>(wire: &'a str, n: u32, kind: &str) -> &'a str {
    let prefix = format!("={kind}('{}',", guid(n));
    let mut entries = wire.lines().filter(|line| line.contains(&prefix));
    let line = entries.next().unwrap();
    assert!(entries.next().is_none());
    line.split(',').nth(6).unwrap()
}

#[test]
fn attaches_existing_beam_and_column_maps_without_adding_maps_or_profiles() {
    let scratch = Scratch::new();
    let wire = good(MODEL, &scratch.0.join("bound.ifc"));
    let beam = type_map(&wire, 31, "IFCBEAMTYPE").trim_matches(['(', ')']);
    let post = type_map(&wire, 33, "IFCCOLUMNTYPE").trim_matches(['(', ')']);
    assert!(beam.starts_with('#') && post.starts_with('#'));
    assert_ne!(beam, post);
    for (map, count) in [(beam, 2), (post, 4)] {
        assert_eq!(
            wire.matches(&format!("{map}=IFCREPRESENTATIONMAP("))
                .count(),
            1
        );
        assert_eq!(
            wire.matches(&format!("=IFCMAPPEDITEM({map},")).count(),
            count
        );
    }
    assert_eq!(wire.matches("=IFCREPRESENTATIONMAP(").count(), 2);
    assert_eq!(wire.matches("=IFCRECTANGLEPROFILEDEF(").count(), 2);
    assert_eq!(wire.matches("'Reference','SweptSolid'").count(), 6);
    assert_eq!(wire.matches("=IFCMATERIALPROFILESET(").count(), 2);
}

#[test]
fn omission_and_null_keep_type_slots_unset_without_removing_native_maps() {
    let scratch = Scratch::new();
    let source = annotated("", |m| {
        m["types"][0]
            .as_object_mut()
            .unwrap()
            .remove("body_map_from_occurrence");
        m["types"][1]["body_map_from_occurrence"] = Value::Null;
    });
    let wire = good(&source, &scratch.0.join("unbound.ifc"));
    assert_eq!(type_map(&wire, 31, "IFCBEAMTYPE"), "$");
    assert_eq!(type_map(&wire, 33, "IFCCOLUMNTYPE"), "$");
    assert_eq!(wire.matches("=IFCREPRESENTATIONMAP(").count(), 2);
    assert_eq!(wire.matches("=IFCMAPPEDITEM(").count(), 6);
}

#[test]
fn refuses_unassigned_plain_or_different_native_maps_without_writing() {
    let scratch = Scratch::new();
    for (name, reason) in [
        ("unassigned", "must be an authored member of occurrence_ids"),
        ("plain", "has no existing native mapped Body"),
        ("different", "must already use the same native Body map"),
    ] {
        let extra = if name == "different" {
            "alternate_stock=box(4,0.25,0.375,z0=0)\ninst(alternate_stock,at=[(6,7,3)],name=\"alternate_beam\",group=\"frame/contrast\")\n"
        } else {
            ""
        };
        let source = annotated(extra, |m| match name {
            "unassigned" => m["types"][0]["body_map_from_occurrence"] = json!(guid(12)),
            "plain" => {
                m["types"][0]["occurrence_ids"] = json!([guid(12)]);
                m["types"][0]["body_map_from_occurrence"] = json!(guid(12));
            }
            "different" => {
                m["objects"].as_array_mut().unwrap().push(json!({
                    "id":guid(14),"ifc_class":"IfcBeam","name":"Equivalent contrast shape",
                    "select":{"kind":"instance","name":"alternate_beam","group":"frame/contrast"},
                    "placement":{"origin":[6,7,3],"rotation_deg":0}
                }));
                m["types"][0]["occurrence_ids"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!(guid(14)));
            }
            _ => unreachable!(),
        });
        let output = scratch.0.join(format!("{name}.ifc"));
        let result = run(&source, &output);
        let message = String::from_utf8_lossy(&result.stderr);
        assert!(!result.status.success() && !output.exists());
        assert!(
            message.contains("body_map_from_occurrence") && message.contains(reason),
            "{message}"
        );
        std::fs::write(&output, b"existing destination").unwrap();
        let retry = run(&source, &output);
        assert!(!retry.status.success() && retry.stderr == result.stderr);
        assert_eq!(std::fs::read(output).unwrap(), b"existing destination");
    }
}
