use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const DOOR: &str = "0D00000000000000000081";
const TYPE: &str = "0D00000000000000000082";
const LINK: &str = "0D00000000000000000083";

fn model() -> Value {
    json!({
        "objects":[{"id":DOOR,"ifc_class":"IfcDoor","select":{"kind":"part","name":"entrance"},
             "overall_width":0.95,"overall_height":2.05}],
        "types":[{"id":TYPE,"ifc_class":"IfcDoorType","name":"Entrance type",
            "predefined_type":"DOOR","operation_type":"SINGLE_SWING_LEFT",
            "occurrence_ids":[DOOR],"relationship_id":LINK}]
    })
}

fn export(meta: &Value) -> Result<String, String> {
    let source = format!(
        "units(\"m\")\nentrance=box(.95,.06,2.05,z0=0)\n# sculta-ifc:begin v1\n# {meta}\n# sculta-ifc:end\n"
    );
    let data = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &data, "authored-door.ifc")
        .map(|wire| String::from_utf8(wire).expect("IFC writer UTF-8 output"))
        .map_err(|why| why.to_string())
}

fn row<'a>(f: &'a str, cls: &str, guid: &str) -> &'a str {
    let expected = format!("={cls}('{guid}',");
    let mut lines = f.lines().filter(|l| l.contains(&expected));
    let found = lines.next().expect("authored IFC row");
    assert!(lines.next().is_none());
    found
}

fn raw_type(class: &str) -> Value {
    let mut fields = json!({"GlobalId":TYPE,"Name":"Entrance type","PredefinedType":"DOOR"});
    if class == "IfcDoorType" {
        fields["OperationType"] = json!("USERDEFINED");
    } else {
        fields["PredefinedType"] = json!("WINDOW");
        fields["PartitioningType"] = json!("SINGLE_PANEL");
    }
    json!([
        {"entity":class,"key":"entrance-type","fields":fields},
        {"entity":"IfcRelDefinesByType","fields":{"GlobalId":LINK,
            "RelatedObjects":[{"ref":DOOR}],"RelatingType":{"ref":"entrance-type"}}}
    ])
}

#[test]
fn classification_operation_and_dimensions_stay_in_their_authored_slots() {
    let mut m = model();
    let output = export(&m).unwrap();
    let door = row(&output, "IFCDOOR", DOOR);
    let kind = row(&output, "IFCDOORTYPE", TYPE);
    assert!(door.ends_with(",2.05,0.95,$,$,$);"), "{door}");
    assert!(
        kind.ends_with(",.DOOR.,.SINGLE_SWING_LEFT.,$,$);"),
        "{kind}"
    );
    assert_eq!(output.matches("=IFCPRODUCTDEFINITIONSHAPE(").count(), 1);
    m["types"] = json!([]);
    m["objects"][0]["door_operation_type"] = json!("USERDEFINED");
    let standalone = export(&m).unwrap();
    assert!(row(&standalone, "IFCDOOR", DOOR).ends_with(",2.05,0.95,$,.USERDEFINED.,$);"));
}

#[test]
fn both_type_enums_are_required_but_custom_operation_text_is_optional() {
    for slot in ["predefined_type", "operation_type"] {
        let mut m = model();
        m["types"][0].as_object_mut().unwrap().remove(slot);
        let why = export(&m).unwrap_err();
        assert!(
            why.contains(slot) && why.contains("required for IfcDoorType"),
            "{why}"
        );
    }
    let mut m = model();
    m["types"][0]["operation_type"] = json!("USERDEFINED");
    let text = export(&m).unwrap();
    assert!(row(&text, "IFCDOORTYPE", TYPE).ends_with(",.DOOR.,.USERDEFINED.,$,$);"));
    m["types"][0]["user_defined_operation_type"] = json!("Manual latch");
    let text = export(&m).unwrap();
    assert!(row(&text, "IFCDOORTYPE", TYPE).ends_with(",.DOOR.,.USERDEFINED.,$,'Manual latch');"));
}

#[test]
fn native_and_mixed_typing_report_occurrence_fields_in_conflict() {
    for raw in [false, true] {
        for (field, label) in [
            ("predefined_type", "DOOR"),
            ("door_operation_type", "USERDEFINED"),
        ] {
            let mut m = model();
            if raw {
                m["types"] = json!([]);
                m["ifc_records"] = raw_type("IfcDoorType");
            }
            m["objects"][0][field] = json!(label);
            let why = export(&m).unwrap_err();
            assert!(why.contains(field) && why.contains("6.1.3.16.J"), "{why}");
        }
    }
}

#[test]
fn mixed_route_keeps_optional_type_text_and_checks_exact_type_class() {
    let mut valid = model();
    valid["types"] = json!([]);
    valid["ifc_records"] = raw_type("IfcDoorType");
    let output = export(&valid).unwrap();
    assert!(row(&output, "IFCDOORTYPE", TYPE).ends_with(",.DOOR.,.USERDEFINED.,$,$);"));
    valid["ifc_records"] = raw_type("IfcWindowType");
    let why = export(&valid).unwrap_err();
    assert!(
        why.contains("IfcDoorType") && why.contains("IfcWindowType"),
        "{why}"
    );
}

#[test]
fn entrance_catalog_tag_stays_a_type_attribute_without_replacing_operation_or_instance_tag() {
    let mut input = model();
    input["types"][0]["tag"] = json!("FAMILY-D-01");
    input["objects"][0]["tag"] = json!("ENTRY-001");
    let wire = export(&input).unwrap();
    let door = row(&wire, "IFCDOOR", DOOR);
    let ty = row(&wire, "IFCDOORTYPE", TYPE);
    assert_eq!(door.split(',').nth(7), Some("'ENTRY-001'"));
    assert_eq!(ty.split(',').nth(7), Some("'FAMILY-D-01'"));
    assert!(door.ends_with(",2.05,0.95,$,$,$);"));
    assert!(ty.ends_with(",'FAMILY-D-01',$,.DOOR.,.SINGLE_SWING_LEFT.,$,$);"));
    assert_eq!(wire.matches("=IFCRELDEFINESBYTYPE(").count(), 1);
}
