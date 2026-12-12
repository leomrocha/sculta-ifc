use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const WIN_A: &str = "0000000000000000000Ma1";
const WIN_B: &str = "0000000000000000000mA1";
const DOOR_A: &str = "0000000000000000000Ma2";
const DOOR_B: &str = "0000000000000000000mA2";
const WTYPE: &str = "0000000000000000000Ma3";
const DTYPE: &str = "0000000000000000000mA3";
const PLAIN: &str = "0000000000000000000Ma4";
const OTHER: &str = "0000000000000000000mA4";

fn model() -> Value {
    json!({
        "objects":[
            {"id":WIN_A,"ifc_class":"IfcWindow",
             "select":{"kind":"instance","name":"window_0","group":"house/windows"},
             "placement":{"origin":[2048,0,1024],"rotation_deg":90}},
            {"id":WIN_B,"ifc_class":"IfcWindow",
             "select":{"kind":"instance","name":"window_1","group":"house/windows"},
             "placement":{"origin":[5120,0,1024],"rotation_deg":90}},
            {"id":DOOR_A,"ifc_class":"IfcDoor",
             "select":{"kind":"instance","name":"door_0","group":"house/doors"},
             "placement":{"origin":[2048,4096,0],"rotation_deg":-90}},
            {"id":DOOR_B,"ifc_class":"IfcDoor",
             "select":{"kind":"instance","name":"door_1","group":"house/doors"},
             "placement":{"origin":[5120,4096,0],"rotation_deg":-90}},
            {"id":PLAIN,"ifc_class":"IfcWindow","select":{"kind":"part","name":"window_stock"}},
            {"id":OTHER,"ifc_class":"IfcWindow",
             "select":{"kind":"instance","name":"different_map","group":"house/other"},
             "placement":{"origin":[8192,0,1024],"rotation_deg":90}}
        ],
        "types":[
            {"id":WTYPE,"ifc_class":"IfcWindowType","name":"Window type","predefined_type":"NOTDEFINED","operation_type":"SINGLE_PANEL",
             "occurrence_ids":[WIN_A,WIN_B],"body_map_from_occurrence":WIN_B},
            {"id":DTYPE,"ifc_class":"IfcDoorType","predefined_type":"NOTDEFINED","name":"Door type","operation_type":"SINGLE_SWING_LEFT",
             "occurrence_ids":[DOOR_A,DOOR_B],"body_map_from_occurrence":DOOR_A}
        ],
        "property_sets":[{"name":"Existing type property set","object_ids":[WTYPE],
            "properties":[{"kind":"single","name":"TypeSource","value":{"type":"label","value":"author"}}]
        }]
    })
}

fn export(model: Value) -> Result<String, String> {
    let source = format!(
        "units(\"mm\")\nwindow_stock=box(1024,128,1024,z0=0)\ndoor_stock=box(1024,128,2048,z0=0)\nother_stock=box(1024,128,1024,z0=0)\ninst(window_stock,at=[(2048,0,1024),(5120,0,1024)],name=\"window\",group=\"house/windows\")\ninst(door_stock,at=[(2048,4096,0),(5120,4096,0)],name=\"door\",group=\"house/doors\")\ninst(other_stock,at=[(8192,0,1024)],name=\"different_map\",group=\"house/other\")\n# sculta-ifc:begin v1\n# {}\n# sculta-ifc:end\n",
        serde_json::to_string(&model).unwrap()
    );
    let meta = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let out = export_scene_ifc_with_data(&scene, &meta, "fenestration-type-body-map.ifc")
        .map_err(|why| why.to_string())?;
    String::from_utf8(out).map_err(|why| why.to_string())
}

fn type_map<'a>(out: &'a str, class: &str, guid: &str) -> &'a str {
    let needle = format!("={class}('{guid}',");
    let offset = out.lines().find(|line| line.contains(&needle)).unwrap();
    offset.split(',').nth(6).unwrap()
}

#[test]
fn attaches_each_existing_body_map_without_creating_a_new_mapping_or_property_set() {
    let out = export(model()).unwrap();
    let w = type_map(&out, "IFCWINDOWTYPE", WTYPE).trim_matches(['(', ')']);
    let d = type_map(&out, "IFCDOORTYPE", DTYPE).trim_matches(['(', ')']);
    assert!(w.starts_with('#') && d.starts_with('#'));
    assert_ne!(w, d);
    for id in [w, d] {
        assert!(out
            .lines()
            .any(|l| l.starts_with(&format!("{id}=IFCREPRESENTATIONMAP("))));
        assert_eq!(out.matches(&format!("=IFCMAPPEDITEM({id},")).count(), 2);
    }
    assert_eq!(out.matches("=IFCREPRESENTATIONMAP(").count(), 3);
    assert!(out.contains("IFCLABEL('author')"));
}

#[test]
fn omitted_or_null_type_field_keeps_existing_instance_maps_and_unset_type_slots() {
    let mut data = model();
    data["types"][0]
        .as_object_mut()
        .unwrap()
        .remove("body_map_from_occurrence");
    data["types"][1]["body_map_from_occurrence"] = Value::Null;
    let out = export(data).unwrap();
    assert_eq!(type_map(&out, "IFCWINDOWTYPE", WTYPE), "$");
    assert_eq!(type_map(&out, "IFCDOORTYPE", DTYPE), "$");
    assert_eq!(out.matches("=IFCREPRESENTATIONMAP(").count(), 3);
}

#[test]
fn only_an_exact_existing_map_of_assigned_occurrences_can_be_bound() {
    let mut data = model();
    data["types"][0]["body_map_from_occurrence"] = json!(PLAIN);
    assert!(export(data)
        .unwrap_err()
        .contains("authored member of occurrence_ids"));
    let mut data = model();
    data["types"][0]["occurrence_ids"] = json!([PLAIN]);
    data["types"][0]["body_map_from_occurrence"] = json!(PLAIN);
    assert!(export(data)
        .unwrap_err()
        .contains("has no existing native mapped Body"));
    let mut data = model();
    data["types"][0]["occurrence_ids"] = json!([WIN_A, WIN_B, OTHER]);
    assert!(export(data.clone())
        .unwrap_err()
        .contains("must already use the same native Body map"));
    data["types"][0]["body_map_from_occurrence"] = Value::Null;
    assert!(
        export(data).is_ok(),
        "incompatible map identities matter only when a map is requested"
    );
    let mut data = model();
    data["types"][0]["ifc_class"] = json!("IfcWallType");
    let reason = export(data).unwrap_err();
    assert!(reason.contains("types[0].body_map_from_occurrence"));
    assert!(reason.contains("support this Body map binding"));
}
