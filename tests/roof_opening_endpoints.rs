use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const ROOF: &str = include_str!("fixtures/pitched-roof/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let t = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("sculta-roof-openings-{}-{t}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn guid(n: u32) -> String {
    format!("0r{n:020}")
}

fn annotated(change: impl FnOnce(&mut Value)) -> String {
    let (source, comments) = ROOF.split_once(START).unwrap();
    let payload = comments
        .lines()
        .take_while(|line| *line != "# sculta-ifc:end")
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    let mut model = serde_json::from_str::<Value>(&payload).unwrap();
    change(&mut model);
    format!("{source}{START}# {model}\n# sculta-ifc:end\n")
}

fn run(source: &str, file: &Path) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sculta-ifc"))
        .args(["export", "--script", "-", "--out"])
        .arg(file)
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

fn root<'a>(wire: &'a str, n: u32, kind: &str) -> (&'a str, &'a str) {
    let needle = format!("={kind}('{}',", guid(n));
    let mut rows = wire.lines().filter(|row| row.contains(&needle));
    let line = rows.next().unwrap_or_else(|| panic!("missing {needle}"));
    assert!(rows.next().is_none(), "duplicated {needle}");
    line.split_once('=').unwrap()
}

#[test]
fn exports_authored_inclined_roof_and_preserves_legal_filling_subclasses() {
    let scratch = Scratch::new();
    for (i, label, step, predefined) in [
        (0, Some("IfcWindow"), "IFCWINDOW", Some("SKYLIGHT")),
        (
            1,
            Some("IfcDiscreteAccessory"),
            "IFCDISCRETEACCESSORY",
            Some("FILLER"),
        ),
        (2, None, "IFCBUILDINGELEMENTPROXY", None),
    ] {
        let source = if i == 0 {
            ROOF.to_owned()
        } else {
            annotated(|model| {
                let id = guid(9);
                let object = model["objects"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|obj| obj["id"] == id)
                    .unwrap()
                    .as_object_mut()
                    .unwrap();
                for field in [
                    "ifc_class",
                    "predefined_type",
                    "overall_width",
                    "overall_height",
                ] {
                    object.remove(field);
                }
                if let Some(label) = label {
                    object.insert("ifc_class".into(), json!(label));
                }
                if let Some(value) = predefined {
                    object.insert("predefined_type".into(), json!(value));
                }
            })
        };
        let output = scratch.0.join(format!("roof-{i}.ifc"));
        let result = run(&source, &output);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let text = std::fs::read_to_string(output).unwrap();
        let (host, _) = root(&text, 5, "IFCSLAB");
        let (opening, _) = root(&text, 8, "IFCOPENINGELEMENT");
        let (filler, _) = root(&text, 9, step);
        assert!(root(&text, 26, "IFCRELVOIDSELEMENT")
            .1
            .ends_with(&format!(",{host},{opening});")));
        assert!(root(&text, 27, "IFCRELFILLSELEMENT")
            .1
            .ends_with(&format!(",{opening},{filler});")));
        assert!(root(&text, 4, "IFCROOF").1.ends_with(",.GABLE_ROOF.);"));
        assert_eq!(text.matches("'Reference','SweptSolid'").count(), 2);
    }
}

#[test]
fn refuses_non_elements_in_either_opening_endpoint_without_writing() {
    let scratch = Scratch::new();
    for (slot, class, number, field) in [
        ("host", "IfcBuildingStorey", 3, "openings[].host_id"),
        ("filling", "IfcSpace", 10, "openings[].filling.id"),
    ] {
        let source = annotated(|model| {
            if slot == "host" {
                model["openings"][0]["host_id"] = json!(guid(number));
            } else {
                model["openings"][0]["filling"]["id"] = json!(guid(number));
            }
        });
        let output = scratch.0.join(format!("{slot}.ifc"));
        let result = run(&source, &output);
        assert!(!result.status.success());
        assert!(!output.exists());
        let error = String::from_utf8_lossy(&result.stderr);
        let detail = format!(
            "{field} object '{}' is {class}; an IfcElement is required",
            guid(number)
        );
        assert!(error.contains(&detail), "{error}");
        std::fs::write(&output, b"existing destination").unwrap();
        let existing = run(&source, &output);
        assert!(!existing.status.success());
        assert!(String::from_utf8_lossy(&existing.stderr).contains(&detail));
        assert_eq!(std::fs::read(output).unwrap(), b"existing destination");
    }
}
