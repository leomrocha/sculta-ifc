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
