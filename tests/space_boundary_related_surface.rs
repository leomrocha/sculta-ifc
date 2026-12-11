use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const SPACE: &str = "0000000000000000000001";
const WALL: &str = "0000000000000000000002";
const BOUNDARY: &str = "0000000000000000000003";

fn spec(with_space: bool, related: Option<Value>) -> Value {
    let mut b = json!({
        "id": BOUNDARY, "space_id": SPACE, "element_id": WALL,
        "kind": "PHYSICAL", "exposure": "EXTERNAL",
    });
    if with_space {
        b["polygon"] = json!([[2, 0, 0], [2, 1, 0], [2, 1, 3], [2, 0, 3]]);
        b["normal"] = json!([1, 0, 0]);
    }
    if let Some(related) = related {
        b["surface_on_related_element"] = related;
    }
    json!({
        "objects": [
            {"id":SPACE, "ifc_class":"IfcSpace", "select":{"kind":"part","name":"room"}},
            {"id":WALL, "ifc_class":"IfcWall", "select":{"kind":"part","name":"wall"}},
        ],
        "space_boundaries": [b],
    })
}

fn related() -> Value {
    json!({"polygon":[[0,0.2,0],[1,0.2,0],[1,0.2,3],[0,0.2,3]],"normal":[0,-1,0]})
}

fn export(doc: Value) -> Result<String, String> {
    let script = "units(\"m\")\nroom=box(4,2,3,z0=0)\nwall=box(0.2,2,3,z0=0)\n";
    let annotation = serde_json::to_string_pretty(&doc).unwrap();
    let source = format!(
        "{script}# sculta-ifc:begin v1\n{}\n# sculta-ifc:end\n",
        annotation
            .lines()
            .map(|line| format!("# {line}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    let data = parse_model_data(&source).map_err(|e| e.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|e| e.to_string())?;
    let bytes =
        export_scene_ifc_with_data(&scene, &data, "boundary.ifc").map_err(|e| e.to_string())?;
    String::from_utf8(bytes).map_err(|e| e.to_string())
}

#[test]
fn writes_two_distinct_surfaces_in_the_original_ifc_connection() {
    let text = export(spec(true, Some(related()))).unwrap();
    let row = text
        .lines()
        .find(|line| line.contains("=IFCCONNECTIONSURFACEGEOMETRY("))
        .unwrap();
    let (_, args) = row.split_once("IFCCONNECTIONSURFACEGEOMETRY(").unwrap();
    let (a, b) = args.trim_end_matches(");").split_once(',').unwrap();
    assert_ne!(a, b);
    for id in [a, b] {
        assert!(
            text.contains(&format!("{id}=IFCCURVEBOUNDEDPLANE(")),
            "{id}"
        );
    }
    assert!(text.contains("IFCCARTESIANPOINT((2.0,0.0,0.0))"));
    assert!(text.contains("IFCCARTESIANPOINT((0.0,0.2,0.0))"));
}

#[test]
fn omission_or_null_does_not_infer_a_related_surface() {
    for optional in [None, Some(Value::Null)] {
        let text = export(spec(true, optional)).unwrap();
        let row = text
            .lines()
            .find(|line| line.contains("=IFCCONNECTIONSURFACEGEOMETRY("))
            .unwrap();
        assert!(row.ends_with(",$);"));
        assert_eq!(text.matches("IFCCURVEBOUNDEDPLANE(").count(), 1);
    }
    let text = export(spec(false, None)).unwrap();
    assert!(!text.contains("IFCCONNECTIONSURFACEGEOMETRY("));
}

#[test]
fn a_related_surface_requires_the_space_surface_and_a_valid_plane() {
    let bad = export(spec(false, Some(related()))).unwrap_err();
    assert!(
        bad.contains("surface_on_related_element requires the space-local polygon"),
        "{bad}"
    );

    let mut short = related();
    short["polygon"].as_array_mut().unwrap().truncate(2);
    let bad = export(spec(true, Some(short))).unwrap_err();
    assert!(
        bad.contains("surface_on_related_element.polygon requires at least three points"),
        "{bad}"
    );

    let mut nonplanar = related();
    nonplanar["polygon"][2][1] = json!(0.3);
    let bad = export(spec(true, Some(nonplanar))).unwrap_err();
    assert!(
        bad.contains(
            "surface_on_related_element: points cannot be encoded on the authored IFC plane"
        ),
        "{bad}"
    );
}
