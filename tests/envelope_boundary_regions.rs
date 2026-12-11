use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const MODEL: &str = include_str!("fixtures/two-room-envelope/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let t = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "sculta-envelope-boundaries-{}-{t}",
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

fn with_metadata(change: impl FnOnce(&mut Value)) -> String {
    let (source, comments) = MODEL.split_once(START).unwrap();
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

fn wire(source: &str, file: &Path) -> String {
    let result = run(source, file);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    std::fs::read_to_string(file).unwrap()
}

#[test]
fn accepts_concave_boundaries_with_collinear_and_repeated_points() {
    let scratch = Scratch::new();
    let source = with_metadata(|model| {
        // Area 16 m² after the inset at the northwest corner. The extra
        // collinear midpoint and one repeat do not change the region.
        let ring = [
            [0., 0.],
            [0., 2.25],
            [1., 2.25],
            [1., 2.75],
            [3., 2.75],
            [3., 2.75],
            [6., 2.75],
            [6., 0.],
        ];
        for side in 0..2 {
            let plane = if side == 0 { 0. } else { 0.25 };
            let mut element = ring.map(|[x, z]| [x, plane, z]);
            if side == 1 {
                element.reverse();
            }
            let space = element.map(|[x, y, z]| {
                if side == 0 {
                    [x, y + 3., z]
                } else {
                    [6. - x, 3.25 - y, z]
                }
            });
            model["space_boundaries"][side]["polygon"] = json!(space);
            model["space_boundaries"][side]["surface_on_related_element"]["polygon"] =
                json!(element);
        }
    });
    let text = wire(&source, &scratch.0.join("concave.ifc"));
    assert_eq!(text.matches("=IFCRELSPACEBOUNDARY2NDLEVEL(").count(), 4);
    assert_eq!(text.matches("=IFCCURVEBOUNDEDPLANE(").count(), 8);
    // Eight authored points plus the existing closing point remain on wire.
    let counts = text
        .lines()
        .filter(|line| line.contains("=IFCPOLYLINE(("))
        .filter(|line| line.matches(',').count() == 8)
        .count();
    assert_eq!(counts, 4);
}

#[test]
fn preserves_logical_and_space_side_only_boundaries_without_inference() {
    let scratch = Scratch::new();
    let source = with_metadata(|model| {
        let array = model["space_boundaries"].as_array_mut().unwrap();
        for value in array {
            value
                .as_object_mut()
                .unwrap()
                .remove("surface_on_related_element");
        }
        let logical = model["space_boundaries"][0].as_object_mut().unwrap();
        for key in ["normal", "polygon"] {
            logical.remove(key);
        }
    });
    let text = wire(&source, &scratch.0.join("partial.ifc"));
    assert_eq!(text.matches("=IFCRELSPACEBOUNDARY2NDLEVEL(").count(), 4);
    assert_eq!(text.matches("=IFCCURVEBOUNDEDPLANE(").count(), 3);
    for row in text
        .lines()
        .filter(|line| line.contains("=IFCCONNECTIONSURFACEGEOMETRY("))
    {
        assert!(row.ends_with(",$);"), "{row}");
    }
}

#[test]
fn refuses_self_crossing_and_zero_area_loops_on_either_scope_before_writing() {
    let scratch = Scratch::new();
    for (side, path) in [
        ("space", ".polygon"),
        ("related", ".surface_on_related_element.polygon"),
    ] {
        for crossing in [true, false] {
            let source = with_metadata(|model| {
                let item = &mut model["space_boundaries"][0];
                let points = if side == "space" {
                    &mut item["polygon"]
                } else {
                    &mut item["surface_on_related_element"]["polygon"]
                };
                let array = points.as_array_mut().unwrap();
                if crossing {
                    array.swap(1, 2);
                } else {
                    let y = array[0][1].as_f64().unwrap();
                    *points = json!([[0, y, 0], [0, y, 0.5], [0, y, 1], [0, y, 2]]);
                }
            });
            let target = scratch.0.join(format!("{side}-{crossing}.ifc"));
            let result = run(&source, &target);
            assert!(!result.status.success());
            assert!(!target.exists());
            let reason = String::from_utf8_lossy(&result.stderr);
            assert!(
                reason.contains(&format!("boundary '0e00000000000000000031'{path}")),
                "{reason}"
            );
            let kind = if crossing {
                "self-intersecting planar outline"
            } else {
                "planar outline"
            };
            assert!(reason.contains(kind), "{reason}");
            std::fs::write(&target, b"existing destination").unwrap();
            let retry = run(&source, &target);
            assert!(!retry.status.success());
            assert_eq!(retry.stderr, result.stderr);
            assert_eq!(std::fs::read(target).unwrap(), b"existing destination");
        }
    }
}
