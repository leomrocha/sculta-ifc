use sculta_ifc::{annex_a_catalog, model_data::model_data_schema, SCHEMA};
use serde_json::{json, Value};
use std::process::Command;

const TABLE_FRAGMENT: &str = include_str!("../schema/wide-properties-v1.json");

#[test]
fn annex_cli_exposes_exact_catalog_without_model_input() {
    let exe = env!("CARGO_BIN_EXE_sculta-ifc");
    let result = Command::new(exe)
        .args(["schema", "--annex"])
        .output()
        .expect("run annex discovery command");
    assert!(result.status.success());
    assert_eq!(result.stdout, annex_a_catalog().as_bytes());
    let data: Value = serde_json::from_slice(&result.stdout).expect("annex discovery is JSON");
    assert_eq!(data["schema"], SCHEMA);
    assert_eq!(data["counts"]["property_sets"], 645);
    assert_eq!(data["counts"]["quantity_sets"], 115);
    assert_eq!(data["counts"]["properties"], 3642);
    assert_eq!(data["counts"]["quantities"], 346);

    let ambiguous = Command::new(exe)
        .args(["schema", "--annex", "--wire"])
        .output()
        .expect("run incompatible schema flags");
    assert_eq!(ambiguous.status.code(), Some(2));
    assert!(ambiguous.stdout.is_empty());
}

#[test]
fn annex_examples_name_the_two_wire_types_and_apply_without_material_data() {
    let catalog: Value = serde_json::from_str(annex_a_catalog()).expect("valid Annex A index");
    let set = &catalog["templates"]["Pset_ElementKinematics"];
    let table = set["members"]
        .as_array()
        .expect("template members remain ordered")
        .iter()
        .find(|value| value["name"] == "LinearPath")
        .expect("published LinearPath member");
    assert_eq!(table["entity"], "IfcPropertyTableValue");
    assert_eq!(table["defining_type"], "IfcTimeMeasure");
    assert_eq!(table["defined_type"], "IfcLengthMeasure");
    assert_eq!(
        catalog["enumerations"]["PEnum_ElementStatus"],
        json!([
            "DEMOLISH",
            "EXISTING",
            "NEW",
            "TEMPORARY",
            "OTHER",
            "NOTKNOWN",
            "UNSET"
        ])
    );
    assert!(catalog["material_defaults"].is_null());
}

#[test]
fn authoring_schema_carries_table_and_optional_quantity_slots() {
    let annotation: Value = serde_json::from_str(model_data_schema()).expect("authoring JSON");
    let fragment: Value = serde_json::from_str(TABLE_FRAGMENT).expect("property schema JSON");
    for key in [
        "wideProperty",
        "widePropertyCurveInterpolation",
        "widePropertyReferenceTarget",
    ] {
        assert_eq!(annotation["$defs"][key], fragment["$defs"][key]);
    }
    assert_eq!(
        annotation["$defs"]["quantitySet"]["properties"]["method_of_measurement"]["anyOf"][0]
            ["maxLength"],
        255
    );
    assert_eq!(
        annotation["$defs"]["quantity"]["properties"]["formula"]["anyOf"][0]["maxLength"],
        255
    );
}
