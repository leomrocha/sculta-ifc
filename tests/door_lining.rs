use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const DOOR: &str = "0000000000000000000011";
const TYPE: &str = "0000000000000000000012";
const LINING: &str = "0000000000000000000013";
const PROPS: &str = "0000000000000000000014";

fn model() -> Value {
    json!({
        "objects":[{"id":DOOR,"ifc_class":"IfcDoor","select":{"kind":"part","name":"door"}}],
        "types":[{
            "id":TYPE,"ifc_class":"IfcDoorType","predefined_type":"NOTDEFINED","name":"T","operation_type":"SINGLE_SWING_LEFT",
            "occurrence_ids":[DOOR],
            "door_lining":{
                "id":LINING,"name":"Authored door lining","description":"Moulding",
                "lining_depth":0.21,"lining_thickness":0.035,
                "threshold_depth":0.17,"threshold_thickness":0,
                "transom_thickness":0.055,"transom_offset":1.85,
                "lining_offset":-0.01,"threshold_offset":-0.021,
                "casing_thickness":0.012,"casing_depth":0.066,
                "lining_to_panel_offset_x":0.027,"lining_to_panel_offset_y":-0.038
            }
        }],
        "property_sets":[{
            "id": PROPS,"name":"Other door data","object_ids":[TYPE],
            "properties":[{"kind":"single","name":"DoorSource","value":{"type":"label","value":"Author"}}]
        }]
    })
}

fn export(data: Value, unit: &str) -> Result<String, String> {
    let source = format!(
        "units(\"{unit}\")\ndoor=box(0.9,.05,2.1,z0=0)\n# sculta-ifc:begin v1\n# {}\n# sculta-ifc:end\n",
        serde_json::to_string(&data).unwrap(),
    );
    let meta = parse_model_data(&source).map_err(|e| e.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|e| e.to_string())?;
    let bytes =
        export_scene_ifc_with_data(&scene, &meta, "door-lining.ifc").map_err(|e| e.to_string())?;
    String::from_utf8(bytes).map_err(|e| e.to_string())
}

#[test]
fn attaches_qualified_lining_at_the_correct_slots_and_keeps_other_type_properties() {
    let out = export(model(), "ft").unwrap();
    let row = |entity, guid| {
        let start = format!("={entity}('{guid}',");
        out.lines()
            .find_map(|line| line.split_once(&start))
            .expect("authored record")
    };
    let (lining, fields) = row("IFCDOORLININGPROPERTIES", LINING);
    let (other, _) = row("IFCPROPERTYSET", PROPS);
    let (_, ty) = row("IFCDOORTYPE", TYPE);
    assert!(ty.contains(&format!("({other},{lining})")));
    let slots = fields.trim_end_matches(");").split(',').collect::<Vec<_>>();
    assert_eq!(&slots[..3], ["$", "'Authored door lining'", "'Moulding'"]);
    assert_eq!(slots.len(), 16);
    assert_eq!(slots[13], "$", "deprecated shape aspect must be unset");
    for (i, expected) in [
        (3, 0.21),
        (4, 0.035),
        (5, 0.17),
        (6, 0.0),
        (7, 0.055),
        (8, 1.85),
        (9, -0.01),
        (10, -0.021),
        (11, 0.012),
        (12, 0.066),
        (14, 0.027),
        (15, -0.038),
    ] {
        let emitted = slots[i].parse::<f64>().unwrap();
        assert!(
            (emitted - expected * 0.3048).abs() < 1e-12,
            "invalid field {i}: {emitted}"
        );
    }
    assert!(out.lines().all(
        |l| !l.contains("=IFCRELDEFINESBYPROPERTIES(") || !l.ends_with(&format!(",{lining});"))
    ));
    assert!(out.contains("=IFCRELDEFINESBYTYPE("));
    assert!(out.contains("=IFCDOOR("));
}

#[test]
fn omission_creates_no_lining_and_empty_opt_in_keeps_every_measure_unset() {
    let mut input = model();
    input["types"][0]
        .as_object_mut()
        .unwrap()
        .remove("door_lining");
    let out = export(input.clone(), "m").unwrap();
    assert!(out.contains("=IFCPROPERTYSET("));
    assert!(!out.contains("=IFCDOORLININGPROPERTIES("));

    input["types"][0]["door_lining"] = json!({});
    let out = export(input, "m").unwrap();
    let parts = out
        .lines()
        .find(|r| r.contains("=IFCDOORLININGPROPERTIES("))
        .unwrap();
    assert_eq!(
        parts
            .trim_end_matches(");")
            .split(',')
            .skip(1)
            .collect::<Vec<_>>(),
        vec!["$"; 16]
    );
}

#[test]
fn enforces_formal_pairing_rules_and_door_type_ownership() {
    for (field, rule) in [
        ("lining_thickness", "WR31"),
        ("threshold_thickness", "WR32"),
        ("transom_offset", "WR33"),
        ("casing_thickness", "WR34"),
    ] {
        let mut m = model();
        m["types"][0]["door_lining"]
            .as_object_mut()
            .unwrap()
            .remove(field);
        assert!(export(m, "m").unwrap_err().contains(rule));
    }
    let mut m = model();
    m["types"][0]["ifc_class"] = json!("IfcWindowType");
    assert!(export(m, "m").unwrap_err().contains("WR35"));
    let mut m = model();
    m["types"][0]["door_lining"]["threshold_thickness"] = json!(-0.02);
    assert!(export(m, "m").unwrap_err().contains("nonnegative length"));
    let mut m = model();
    m["types"][0]["door_lining"]["lining_depth"] = json!(0);
    assert!(export(m, "m").unwrap_err().contains("positive length"));
}

#[test]
fn rejects_duplicate_type_property_set_name_and_deprecated_shapes() {
    let mut m = model();
    m["types"][0]["door_lining"]["name"] = json!("Other door data");
    assert!(export(m, "m").unwrap_err().contains("repeats property set"));
    let mut m = model();
    m["types"][0]["door_lining"]["shape_aspect_style"] = json!({"ref":"obsolete"});
    assert!(export(m, "m").unwrap_err().contains("unknown field"));
}
