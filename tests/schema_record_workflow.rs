use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, express_wire_schema, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::Value;
use std::process::Command;

const GUIDE: &str = include_str!("../schema-records.md");

fn example() -> &'static str {
    GUIDE
        .split_once("```text\n")
        .and_then(|(_, tail)| tail.split_once("```"))
        .map(|(example, _)| example)
        .expect("documented Sculta-Pipe example")
}

#[test]
fn documented_workflow_adds_records_without_removing_scene_objects() {
    let script = example();
    let data = parse_model_data(script).expect("valid documented model data");
    assert_eq!(data.ifc_records.len(), 2);

    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, script).expect("valid documented scene");
    assert_eq!(scene.part_names().len(), 2);

    let bytes = export_scene_ifc_with_data(&scene, &data, "example.ifc")
        .expect("documented example exports");
    let p21 = String::from_utf8(bytes).expect("valid STEP text");
    assert_eq!(p21.matches("=IFCBUILDINGELEMENTPROXY(").count(), 2);
    assert_eq!(p21.matches("=IFCRELASSOCIATESAPPROVAL(").count(), 1);
    assert!(p21.contains("=IFCAPPROVAL('A-001',$,$,$,'Accepted',$,$,$,$);"));
}

#[test]
fn wire_catalog_is_discoverable_without_a_scene_or_changes_to_sculta() {
    let tool = env!("CARGO_BIN_EXE_sculta-ifc");
    let wire = Command::new(tool)
        .args(["schema", "--wire"])
        .output()
        .expect("run schema command");
    assert!(wire.status.success());
    assert_eq!(wire.stdout, express_wire_schema().as_bytes());
    let dictionary: Value = serde_json::from_slice(&wire.stdout).expect("valid dictionary JSON");
    assert_eq!(dictionary["schema"], "IFC4X3_ADD2");
    assert_eq!(
        dictionary["entities"]
            .as_object()
            .expect("entity map")
            .len(),
        876
    );
    assert_eq!(
        dictionary["types"].as_object().expect("type map").len(),
        436
    );
    assert_eq!(
        dictionary["entities"]["IfcRelAssociatesApproval"]["fields"][4]["name"],
        "RelatedObjects"
    );

    let authoring = Command::new(tool)
        .arg("schema")
        .output()
        .expect("run default schema command");
    assert!(authoring.status.success());
    let schema: Value = serde_json::from_slice(&authoring.stdout).expect("valid authoring JSON");
    assert_eq!(schema["properties"]["ifc_records"]["type"], "array");

    let bad = Command::new(tool)
        .args(["schema", "--wire", "surplus"])
        .output()
        .expect("run schema command with surplus argument");
    assert_eq!(bad.status.code(), Some(2));
    assert!(bad.stdout.is_empty());
}
