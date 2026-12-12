use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const DOOR: &str = "0000000000000000000011";
const TYPE: &str = "0000000000000000000012";
const MEMBER: &str = "0000000000000000000013";
const MEMBER_TYPE: &str = "0000000000000000000014";
const WALL: &str = "0000000000000000000015";
const PSET: &str = "0000000000000000000016";
const OVERRIDE: &str = "0000000000000000000017";
const LEGACY: &str = "0000000000000000000018";
const NAME: &str = "Pset_DoorLiningProperties";

fn model() -> Value {
    json!({
        "objects":[
            {"id":DOOR,"ifc_class":"IfcDoor","select":{"kind":"part","name":"door"}},
            {"id":MEMBER,"ifc_class":"IfcMember","select":{"kind":"part","name":"frame"}},
            {"id":WALL,"ifc_class":"IfcWall","select":{"kind":"part","name":"wall"}}
        ],
        "types":[
            {"id":TYPE,"ifc_class":"IfcDoorType","predefined_type":"NOTDEFINED","operation_type":"SINGLE_SWING_LEFT",
             "name":"Door A","occurrence_ids":[DOOR],
             "door_lining":{"id":LEGACY,"name":"Compatibility set","lining_thickness":0.05}},
            {"id":MEMBER_TYPE,"ifc_class":"IfcMemberType","name":"Member A","occurrence_ids":[MEMBER]}
        ],
        "property_sets":[
            {"id":PSET,"name":NAME,"object_ids":[TYPE,MEMBER_TYPE,MEMBER],
             "properties":[
                {"kind":"single","name":"LiningDepth","value":{"type":"positive_length","value":0.5},"unit":"ft"},
                {"kind":"single","name":"ThresholdThickness","value":{"type":"non_negative_length","value":0}},
                {"kind":"single","name":"TransomOffset","value":{"type":"length","value":-0.007}},
                {"kind":"single","name":"CustomSource","value":{"type":"label","value":"author input"}}
            ]},
            {"id":OVERRIDE,"name":NAME,"object_ids":[DOOR],
             "properties":[{"kind":"single","name":"LiningDepth","value":{"type":"positive_length","value":0.25},"unit":"m"}]}
        ]
    })
}

fn export(data: Value) -> Result<String, String> {
    let source = format!(
        "units(\"ft\")\ndoor=box(3,.2,7)\nframe=box(.2,.2,7)|move(4,0,0)\nwall=box(8,1,7)|move(8,0,0)\n# sculta-ifc:begin v1\n# {}\n# sculta-ifc:end\n",
        serde_json::to_string(&data).unwrap()
    );
    let meta = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let out = export_scene_ifc_with_data(&scene, &meta, "door-lining.ifc")
        .map_err(|why| why.to_string())?;
    String::from_utf8(out).map_err(|why| why.to_string())
}

#[test]
fn modern_lining_retains_occurrence_overrides_and_legacy_compatibility() {
    let text = export(model()).unwrap();
    let row_id = |entity, guid| {
        let start = format!("={entity}('{guid}',");
        text.lines()
            .find_map(|l| l.split_once(&start).map(|p| p.0))
            .unwrap()
    };
    let door = row_id("IFCDOOR", DOOR);
    let pset = row_id("IFCPROPERTYSET", PSET);
    let occurrence = row_id("IFCPROPERTYSET", OVERRIDE);
    let legacy = row_id("IFCDOORLININGPROPERTIES", LEGACY);
    let ty = text
        .lines()
        .find(|line| line.starts_with(&format!("{}=", row_id("IFCDOORTYPE", TYPE))))
        .unwrap();
    assert!(ty.contains(&format!("({pset},{legacy})")));
    assert!(!ty.contains(&format!("({occurrence})")));
    let relation = text
        .lines()
        .filter(|l| l.contains("=IFCRELDEFINESBYPROPERTIES("))
        .find(|l| l.ends_with(&format!(",{occurrence});")))
        .unwrap();
    assert!(relation.ends_with(&format!(",({door}),{occurrence});")));
    assert!(text.contains("IFCPROPERTYSINGLEVALUE('LiningDepth',$,IFCPOSITIVELENGTHMEASURE(0.5),#"));
    assert!(
        text.contains("IFCPROPERTYSINGLEVALUE('LiningDepth',$,IFCPOSITIVELENGTHMEASURE(0.25),#")
    );
    assert!(text.contains(
        "IFCPROPERTYSINGLEVALUE('ThresholdThickness',$,IFCNONNEGATIVELENGTHMEASURE(0.0),$)"
    ));
    assert!(text.contains("IFCPROPERTYSINGLEVALUE('CustomSource',$,IFCLABEL('author input'),$)"));
    assert!(!text.contains("IFCPROPERTYSINGLEVALUE('TransomThickness'"));
}

#[test]
fn rejects_template_form_type_unit_and_target_only_for_named_contracts() {
    let mut m = model();
    m["property_sets"][0]["properties"][0] = json!({"kind":"single","name":"LiningDepth","value":{"type":"label","value":"not a length"}});
    assert!(export(m.clone())
        .unwrap_err()
        .contains("requires IfcPositiveLengthMeasure"));
    m["property_sets"][0]["name"] = json!("CustomDoorMetadata");
    assert!(export(m).unwrap().contains("IFCLABEL('not a length')"));

    let mut m = model();
    m["property_sets"][0]["properties"][0] = json!({"kind":"list","name":"LiningDepth","values":[{"type":"positive_length","value":0.5}]});
    assert!(export(m)
        .unwrap_err()
        .contains("requires IfcPropertySingleValue"));

    let mut m = model();
    m["property_sets"][0]["object_ids"] = json!([WALL]);
    assert!(export(m).unwrap_err().contains("released applicability"));

    let mut m = model();
    m["property_sets"][0]["properties"][0]["value"] = Value::Null;
    let text = export(m.clone()).unwrap();
    assert!(text.contains("IFCPROPERTYSINGLEVALUE('LiningDepth',$,$,#"));
    m["property_sets"][0]["properties"][0]["unit"] = json!("kg");
    assert!(export(m)
        .unwrap_err()
        .contains("explicit unit does not match IfcPositiveLengthMeasure"));
}

#[test]
fn window_template_choice_does_not_use_door_member_rules() {
    let mut m = model();
    m["objects"][0]["ifc_class"] = json!("IfcWindow");
    m["types"][0]["ifc_class"] = json!("IfcWindowType");
    m["types"][0]["operation_type"] = json!("SINGLE_PANEL");
    m["types"][0].as_object_mut().unwrap().remove("door_lining");
    m["property_sets"][0]["name"] = json!("Pset_WindowLiningProperties");
    m["property_sets"][0]["properties"] = json!([
        {"kind":"single","name":"FirstTransomOffset","value":{"type":"length","value":0.5}}
    ]);
    m["property_sets"].as_array_mut().unwrap().pop();
    assert!(export(m)
        .unwrap_err()
        .contains("requires IfcNormalisedRatioMeasure"));
}
