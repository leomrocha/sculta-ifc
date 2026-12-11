use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const HOUSE: &str = include_str!("fixtures/combined-house/model.sculta");
const ROOTS: &[(u32, &str)] = &[
    (1, "IFCPROJECT"),
    (2, "IFCBUILDING"),
    (3, "IFCBUILDINGSTOREY"),
    (4, "IFCSLAB"),
    (5, "IFCWALL"),
    (6, "IFCWALL"),
    (7, "IFCWALL"),
    (8, "IFCWALL"),
    (9, "IFCROOF"),
    (10, "IFCOPENINGELEMENT"),
    (11, "IFCDOOR"),
    (12, "IFCOPENINGELEMENT"),
    (13, "IFCWINDOW"),
    (14, "IFCOPENINGELEMENT"),
    (15, "IFCSPACE"),
    (16, "IFCSPATIALZONE"),
    (21, "IFCRELAGGREGATES"),
    (22, "IFCRELAGGREGATES"),
    (23, "IFCRELAGGREGATES"),
    (24, "IFCRELCONTAINEDINSPATIALSTRUCTURE"),
    (25, "IFCRELVOIDSELEMENT"),
    (26, "IFCRELFILLSELEMENT"),
    (27, "IFCRELVOIDSELEMENT"),
    (28, "IFCRELFILLSELEMENT"),
    (29, "IFCRELVOIDSELEMENT"),
    (30, "IFCRELREFERENCEDINSPATIALSTRUCTURE"),
];

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "sculta-combined-house-{}-{now}",
            std::process::id()
        ));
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
    format!("0h{n:020}")
}

fn command() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sculta-ifc"));
    command.arg("export");
    command
}

fn stdin_export(source: &str, file: &Path) -> Output {
    let mut child = command()
        .args(["--script", "-", "--out"])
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

fn successful_file(result: Output, file: &Path) -> String {
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    std::fs::read_to_string(file).unwrap()
}

fn root<'a>(wire: &'a str, n: u32, kind: &str) -> (&'a str, &'a str) {
    let needle = format!("={kind}('{}',", guid(n));
    let mut rows = wire.lines().filter(|row| row.contains(&needle));
    let row = rows.next().unwrap_or_else(|| panic!("missing {needle}"));
    assert!(rows.next().is_none(), "duplicated {needle}");
    row.split_once('=').unwrap()
}

fn authored_population(wire: &str) {
    let mut found = BTreeSet::new();
    for (n, kind) in ROOTS {
        assert!(found.insert(root(wire, *n, kind).0));
    }
    let typed = [
        "IFCPROJECT",
        "IFCBUILDING",
        "IFCBUILDINGSTOREY",
        "IFCSLAB",
        "IFCWALL",
        "IFCROOF",
        "IFCOPENINGELEMENT",
        "IFCDOOR",
        "IFCWINDOW",
        "IFCSPACE",
        "IFCSPATIALZONE",
        "IFCSITE",
        "IFCBUILDINGELEMENTPROXY",
        "IFCRELAGGREGATES",
        "IFCRELCONTAINEDINSPATIALSTRUCTURE",
        "IFCRELVOIDSELEMENT",
        "IFCRELFILLSELEMENT",
        "IFCRELREFERENCEDINSPATIALSTRUCTURE",
    ];
    for line in wire.lines() {
        let Some((id, data)) = line.split_once('=') else {
            continue;
        };
        let Some((entity, _)) = data.split_once('(') else {
            continue;
        };
        if typed.contains(&entity) {
            assert!(
                found.contains(id),
                "unexpected occurrence or relationship {line}"
            );
        }
    }
}

fn connections(wire: &str) {
    let front = root(wire, 5, "IFCWALL").0;
    let slab = root(wire, 4, "IFCSLAB").0;
    let door_open = root(wire, 10, "IFCOPENINGELEMENT").0;
    let win_open = root(wire, 12, "IFCOPENINGELEMENT").0;
    let floor_open = root(wire, 14, "IFCOPENINGELEMENT").0;
    let door = root(wire, 11, "IFCDOOR").0;
    let win = root(wire, 13, "IFCWINDOW").0;
    let storey = root(wire, 3, "IFCBUILDINGSTOREY").0;
    let zone = root(wire, 16, "IFCSPATIALZONE");
    let space = root(wire, 15, "IFCSPACE").0;
    for (row, class, a, b) in [
        (25, "IFCRELVOIDSELEMENT", front, door_open),
        (26, "IFCRELFILLSELEMENT", door_open, door),
        (27, "IFCRELVOIDSELEMENT", front, win_open),
        (28, "IFCRELFILLSELEMENT", win_open, win),
        (29, "IFCRELVOIDSELEMENT", slab, floor_open),
    ] {
        assert!(root(wire, row, class).1.ends_with(&format!(",{a},{b});")));
    }
    assert!(root(wire, 23, "IFCRELAGGREGATES")
        .1
        .ends_with(&format!(",{storey},({space}));")));
    assert!(zone.1.contains(".THERMAL."));
    assert!(root(wire, 30, "IFCRELREFERENCEDINSPATIALSTRUCTURE")
        .1
        .ends_with(&format!(",({space}),{});", zone.0)));
    assert_eq!(wire.matches("'Reference','SweptSolid'").count(), 2);
    assert_eq!(wire.matches("=IFCARBITRARYPROFILEDEFWITHVOIDS(").count(), 1);
    assert_eq!(wire.matches("=IFCARBITRARYCLOSEDPROFILEDEF(").count(), 1);
    assert_eq!(wire.matches("'Axis','Curve3D'").count(), 1);
}

#[test]
fn one_house_scene_exports_the_same_authored_graph_from_file_stdin_and_a_rebound_window() {
    let dir = Scratch::new();
    let input = dir.0.join("model.sculta");
    std::fs::write(&input, HOUSE).unwrap();
    let file = dir.0.join("house.ifc");
    let wire = successful_file(
        command()
            .arg("--script")
            .arg(&input)
            .arg("--out")
            .arg(&file)
            .output()
            .unwrap(),
        &file,
    );
    let stdin_file = dir.0.join("house-stdin.ifc");
    let via_stdin = successful_file(stdin_export(HOUSE, &stdin_file), &stdin_file);
    let rebound = HOUSE
        .replace("window_fill", "window_review")
        .replace("Front window", "Front window reviewed");
    let rebound_file = dir.0.join("house-rebound.ifc");
    let revised = successful_file(stdin_export(&rebound, &rebound_file), &rebound_file);
    for output in [&wire, &via_stdin, &revised] {
        assert!(output.contains("FILE_SCHEMA(('IFC4X3_ADD2'))"));
        authored_population(output);
        connections(output);
    }
    assert!(root(&revised, 13, "IFCWINDOW")
        .1
        .contains("'Front window reviewed'"));
}

#[test]
fn unknown_house_opening_host_does_not_publish_or_overwrite_a_file() {
    let dir = Scratch::new();
    let file = dir.0.join("house.ifc");
    let old = format!("\"host_id\": \"{}\"", guid(5));
    let new = format!("\"host_id\": \"{}\"", guid(99));
    assert_eq!(HOUSE.matches(&old).count(), 2);
    let wrong = HOUSE.replacen(&old, &new, 1);
    let result = stdin_export(&wrong, &file);
    assert!(!result.status.success());
    assert!(!file.exists());
    let error = String::from_utf8_lossy(&result.stderr);
    assert!(
        error.contains("host") && error.contains(&guid(99)),
        "{error}"
    );
    std::fs::write(&file, b"checkpoint already on disk").unwrap();
    assert!(!stdin_export(&wrong, &file).status.success());
    assert_eq!(std::fs::read(&file).unwrap(), b"checkpoint already on disk");
}
