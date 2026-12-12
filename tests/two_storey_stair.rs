use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const STAIR: &str = include_str!("fixtures/two-storey-stair/model.sculta");

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let t = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("sculta-storey-stair-{}-{t}", std::process::id()));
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
    format!("0s{n:020}")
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

fn successful(source: &str, file: &Path) -> String {
    let result = run(source, file);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    std::fs::read_to_string(file).unwrap()
}

fn root<'a>(wire: &'a str, n: u32, kind: &str) -> (&'a str, Vec<&'a str>) {
    let needle = format!("={kind}('{}',", guid(n));
    let mut rows = wire.lines().filter(|row| row.contains(&needle));
    let found = rows.next().unwrap_or_else(|| panic!("missing {needle}"));
    assert!(rows.next().is_none(), "duplicate {needle}");
    let (id, body) = found.split_once('=').unwrap();
    let fields = body
        .trim_start_matches(kind)
        .trim_start_matches('(')
        .trim_end_matches(");")
        .split(',')
        .collect();
    (id, fields)
}

fn placement_parent<'a>(wire: &'a str, frame: &str) -> &'a str {
    let prefix = format!("{frame}=IFCLOCALPLACEMENT(");
    wire.lines()
        .find_map(|line| line.strip_prefix(&prefix))
        .unwrap_or_else(|| panic!("missing {prefix}"))
        .split_once(',')
        .unwrap()
        .0
}

fn without_stair_frame() -> String {
    let start_text = "#       \"name\": \"Straight-run stair\",\n";
    let start = STAIR.find(start_text).unwrap() + start_text.len();
    assert!(STAIR[start..].starts_with("#       \"placement\": {\n"));
    let end = start + STAIR[start..].find("#       \"predefined_type\"").unwrap();
    format!("{}{}", &STAIR[..start], &STAIR[end..])
}

#[test]
fn places_authored_stair_products_in_the_explicit_stair_frame_and_keeps_reference_separate() {
    let scratch = Scratch::new();
    let wire = successful(STAIR, &scratch.0.join("stair.ifc"));
    let (stair, fields) = root(&wire, 7, "IFCSTAIR");
    let stair_place = fields[5];
    assert_eq!(fields[6], "$", "aggregate stair Body must remain absent");
    let (ground, ground_fields) = root(&wire, 3, "IFCBUILDINGSTOREY");
    let (upper, _) = root(&wire, 4, "IFCBUILDINGSTOREY");
    assert_eq!(placement_parent(&wire, stair_place), ground_fields[5]);
    for (n, class) in [
        (8, "IFCSTAIRFLIGHT"),
        (9, "IFCSTAIRFLIGHT"),
        (10, "IFCSLAB"),
        (11, "IFCRAILING"),
    ] {
        let (_, f) = root(&wire, n, class);
        assert_eq!(placement_parent(&wire, f[5]), stair_place);
        if [8, 9].contains(&n) {
            assert_eq!(&f[8..13], ["$", "$", "$", "$", ".STRAIGHT."]);
        }
    }
    let (_, contains) = root(&wire, 23, "IFCRELCONTAINEDINSPATIALSTRUCTURE");
    assert_eq!(contains.last(), Some(&ground));
    let (_, reference) = root(&wire, 26, "IFCRELREFERENCEDINSPATIALSTRUCTURE");
    assert_eq!(&reference[4..], [format!("({stair})"), upper.to_string()]);
    assert_eq!(wire.matches("=IFCSTAIR(").count(), 1);
    assert_eq!(wire.matches("=IFCSTAIRFLIGHT(").count(), 2);
    assert_eq!(wire.matches("=IFCRAILING(").count(), 1);
    assert_eq!(wire.matches("=IFCSITE(").count(), 0);
    assert!(wire.contains("'NumberOfRiser',$,IFCCOUNTMEASURE(8)"));
    assert!(wire.contains("'Height',$,IFCPOSITIVELENGTHMEASURE(0.9375)"));
}

#[test]
fn keeps_omitted_stair_frame_omitted_without_dropping_the_authored_aggregate() {
    let scratch = Scratch::new();
    let wire = successful(&without_stair_frame(), &scratch.0.join("no-frame.ifc"));
    let (stair, fields) = root(&wire, 7, "IFCSTAIR");
    assert_eq!(&fields[5..7], ["$", "$"]);
    let (_, aggregate) = root(&wire, 25, "IFCRELAGGREGATES");
    assert_eq!(aggregate[4], stair);
    assert_eq!(aggregate.len(), 9);
    for (n, class) in [
        (8, "IFCSTAIRFLIGHT"),
        (9, "IFCSTAIRFLIGHT"),
        (10, "IFCSLAB"),
        (11, "IFCRAILING"),
    ] {
        let (_, f) = root(&wire, n, class);
        assert_eq!(placement_parent(&wire, f[5]), "$");
    }
}

#[test]
fn refuses_an_unknown_authored_rail_selector_without_publishing_a_file() {
    let scratch = Scratch::new();
    let target = scratch.0.join("stale.ifc");
    let bad = STAIR.replace("\"name\": \"landing_rail\"", "\"name\": \"missing_rail\"");
    assert_ne!(bad, STAIR);
    let result = run(&bad, &target);
    assert!(!result.status.success());
    assert!(!target.exists());
    let error = String::from_utf8_lossy(&result.stderr);
    assert!(
        error.contains("missing_rail") && error.contains("matches no occurrence"),
        "{error}"
    );
    std::fs::write(&target, b"already saved").unwrap();
    assert!(!run(&bad, &target).status.success());
    assert_eq!(std::fs::read(target).unwrap(), b"already saved");
}

fn stair_reference_variant(edit: impl FnOnce(&mut serde_json::Value)) -> String {
    let (code, payload) = STAIR.split_once("# sculta-ifc:begin v1\n").unwrap();
    let (payload, _) = payload.split_once("# sculta-ifc:end\n").unwrap();
    let json = payload
        .lines()
        .map(|l| l.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    let mut meta = serde_json::from_str(&json).unwrap();
    edit(&mut meta);
    format!("{code}# sculta-ifc:begin v1\n# {meta}\n# sculta-ifc:end\n")
}

fn native_stair_reference(meta: &mut serde_json::Value) -> &mut serde_json::Value {
    meta["relationships"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["id"].as_str() == Some(guid(26).as_str()))
        .unwrap()
}

fn stair_reference_text(wire: &str) -> (&str, &str) {
    let (_, f) = root(wire, 26, "IFCRELREFERENCEDINSPATIALSTRUCTURE");
    assert_eq!(f.len(), 6);
    assert_eq!(f[1], "$");
    let (upper, _) = root(wire, 4, "IFCBUILDINGSTOREY");
    let (stair, _) = root(wire, 7, "IFCSTAIR");
    assert_eq!(f[4], format!("({stair})"));
    assert_eq!(f[5], upper);
    (f[2], f[3])
}

#[test]
fn keeps_exact_authored_spatial_reference_text_and_the_existing_stair_roles() {
    let scratch = Scratch::new();
    let name = "Accès d'été";
    let description = "Upper\\landing\nSecond line";
    let native = stair_reference_variant(|m| {
        let r = native_stair_reference(m);
        r["name"] = name.into();
        r["description"] = description.into();
    });
    let raw = stair_reference_variant(|m| {
        m["relationships"]
            .as_array_mut()
            .unwrap()
            .retain(|r| r["id"].as_str() != Some(guid(26).as_str()));
        m["ifc_records"] = serde_json::json!([{
            "entity": "IfcRelReferencedInSpatialStructure",
            "fields": {
                "GlobalId": guid(26),
                "Name": name,
                "Description": description,
                "RelatedElements": [{"ref": guid(7)}],
                "RelatingStructure": {"ref": guid(4)}
            }
        }]);
    });
    let n = successful(&native, &scratch.0.join("native.ifc"));
    let r = successful(&raw, &scratch.0.join("raw.ifc"));
    let expected = (
        r"'Acc\X2\00E8\X0\s d''\X2\00E9\X0\t\X2\00E9\X0\'",
        r"'Upper\\landing\X\0ASecond line'",
    );
    assert_eq!(stair_reference_text(&n), expected);
    assert_eq!(stair_reference_text(&r), expected);
    for wire in [&n, &r] {
        let (stair, f) = root(wire, 7, "IFCSTAIR");
        assert_eq!(f[2], "'Straight-run stair'");
        let (ground, f0) = root(wire, 3, "IFCBUILDINGSTOREY");
        assert_eq!(placement_parent(wire, f[5]), f0[5]);
        let (_, contains) = root(wire, 23, "IFCRELCONTAINEDINSPATIALSTRUCTURE");
        let (_, agg) = root(wire, 25, "IFCRELAGGREGATES");
        assert_eq!(contains.last(), Some(&ground));
        assert_eq!(agg[4], stair);
    }
}

#[test]
fn distinguishes_missing_null_and_empty_reference_text() {
    let scratch = Scratch::new();
    let base = successful(STAIR, &scratch.0.join("omit.ifc"));
    assert_eq!(stair_reference_text(&base), ("$", "$"));
    let explicit = stair_reference_variant(|m| {
        let r = native_stair_reference(m);
        r["name"] = serde_json::Value::Null;
        r["description"] = serde_json::Value::Null;
    });
    let null = successful(&explicit, &scratch.0.join("null.ifc"));
    assert_eq!(stair_reference_text(&null), ("$", "$"));
    let explicit = stair_reference_variant(|m| {
        let r = native_stair_reference(m);
        r["name"] = "".into();
        r["description"] = "".into();
    });
    let empty = successful(&explicit, &scratch.0.join("empty.ifc"));
    assert_eq!(stair_reference_text(&empty), ("''", "''"));
    let limit = stair_reference_variant(|m| {
        let r = native_stair_reference(m);
        r["name"] = "é".repeat(255).into();
        r["description"] = "x".repeat(300).into();
    });
    let wire = successful(&limit, &scratch.0.join("limit.ifc"));
    let (name, desc) = stair_reference_text(&wire);
    assert_eq!(name.matches(r"\X2\00E9\X0\").count(), 255);
    assert_eq!(desc, format!("'{}'", "x".repeat(300)));
}

#[test]
fn refuses_reference_text_from_other_kinds_or_invalid_value_types_atomically() {
    let scratch = Scratch::new();
    for (source, terms) in [
        (
            stair_reference_variant(|m| {
                assert_eq!(m["relationships"][0]["kind"], "aggregates");
                m["relationships"][0]["name"] = "wrong row".into();
            }),
            ("relationships[0].name", "only contains and references"),
        ),
        (
            stair_reference_variant(|m| {
                assert_eq!(m["relationships"][0]["kind"], "aggregates");
                m["relationships"][0]["description"] = "wrong row".into();
            }),
            ("relationships[0].description", "only contains and references"),
        ),
        (
            stair_reference_variant(|m| {
                native_stair_reference(m)["name"] = "é".repeat(256).into();
            }),
            (
                "relationships[5].name",
                "IfcLabel allows at most 255 characters",
            ),
        ),
        (
            stair_reference_variant(|m| {
                native_stair_reference(m)["description"] = serde_json::json!({"text": "x"});
            }),
            ("invalid type", "expected a string"),
        ),
        (
            stair_reference_variant(|m| {
                native_stair_reference(m)["description"] =
                    format!("{}ab", "'".repeat(16_383)).into();
            }),
            (
                "relationships[5].description",
                "Part 21 string exceeds 32769 encoded octets including quotes; got 32770",
            ),
        ),
    ] {
        let path = scratch.0.join("refused.ifc");
        let result = run(&source, &path);
        assert!(!result.status.success() && !path.exists());
        let diagnostic = String::from_utf8_lossy(&result.stderr);
        assert!(
            diagnostic.contains(terms.0) && diagnostic.contains(terms.1),
            "{diagnostic}"
        );
        std::fs::write(&path, b"old result").unwrap();
        let result = run(&source, &path);
        assert!(!result.status.success());
        assert_eq!(std::fs::read(&path).unwrap(), b"old result");
        std::fs::remove_file(path).unwrap();
    }
}
