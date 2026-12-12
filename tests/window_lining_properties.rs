use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const WIN: &str = "0000000000000000000001";
const TYPE: &str = "0000000000000000000002";
const MEMBER: &str = "0000000000000000000003";
const MEMBER_TYPE: &str = "0000000000000000000004";
const WALL: &str = "0000000000000000000005";
const PSET: &str = "0000000000000000000006";
const NAME: &str = "Pset_WindowLiningProperties";

fn model() -> Value {
    json!({
        "objects":[
            {"id":WIN,"ifc_class":"IfcWindow","select":{"kind":"part","name":"window"}},
            {"id":MEMBER,"ifc_class":"IfcMember","select":{"kind":"part","name":"frame"}},
            {"id":WALL,"ifc_class":"IfcWall","select":{"kind":"part","name":"wall"}}
        ],
        "types":[
            {"id":TYPE,"ifc_class":"IfcWindowType","predefined_type":"NOTDEFINED","operation_type":"SINGLE_PANEL","name":"Window A","occurrence_ids":[WIN]},
            {"id":MEMBER_TYPE,"ifc_class":"IfcMemberType","name":"Member A","occurrence_ids":[MEMBER]}
        ],
        "property_sets":[{"id":PSET,"name":NAME,"object_ids":[TYPE,WIN,MEMBER_TYPE,MEMBER],
            "properties":[
                {"kind":"single","name":"LiningDepth","value":{"type":"positive_length","value":0.5},"unit":"ft"},
                {"kind":"single","name":"SecondTransomOffset","value":{"type":"normalised_ratio","value":0.7}},
                {"kind":"single","name":"LiningOffset","value":{"type":"length","value":-0.007}},
                {"kind":"single","name":"LiningThickness","value":{"type":"non_negative_length","value":0}},
                {"kind":"single","name":"CustomSource","value":{"type":"label","value":"author input"}}
            ]
        }]
    })
}

fn export(data: Value) -> Result<String, String> {
    let source = format!(
        "units(\"ft\")\nwindow=box(3,.2,4)\nframe=box(.2,.2,4)|move(4,0,0)\nwall=box(8,1,7)|move(8,0,0)\n# sculta-ifc:begin v1\n# {}\n# sculta-ifc:end\n",
        serde_json::to_string(&data).unwrap()
    );
    let meta = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let out = export_scene_ifc_with_data(&scene, &meta, "window-lining.ifc")
        .map_err(|why| why.to_string())?;
    String::from_utf8(out).map_err(|why| why.to_string())
}

#[test]
fn modern_lining_preserves_optional_values_units_and_all_published_target_kinds() {
    let text = export(model()).unwrap();
    assert!(
        text.contains("IFCPROPERTYSET('0000000000000000000006',$,'Pset_WindowLiningProperties'")
    );
    assert!(text.contains("IFCPROPERTYSINGLEVALUE('LiningDepth',$,IFCPOSITIVELENGTHMEASURE(0.5),#"));
    assert!(text.contains(
        "IFCPROPERTYSINGLEVALUE('SecondTransomOffset',$,IFCNORMALISEDRATIOMEASURE(0.7),$)"
    ));
    assert!(text.contains(
        "IFCPROPERTYSINGLEVALUE('LiningThickness',$,IFCNONNEGATIVELENGTHMEASURE(0.0),$)"
    ));
    assert!(text.contains("IFCPROPERTYSINGLEVALUE('CustomSource',$,IFCLABEL('author input'),$)"));
    assert!(!text.contains("=IFCWINDOWLININGPROPERTIES("));
    assert!(!text.contains("IFCPROPERTYSINGLEVALUE('FirstTransomOffset'"));
    assert!(text.contains("=IFCMEMBERTYPE("));
    assert!(text.contains("=IFCWINDOWTYPE("));
}

#[test]
fn rejects_template_member_type_form_and_wrong_target_without_changing_general_property_sets() {
    let mut m = model();
    m["property_sets"][0]["properties"][0] = json!({"kind":"single","name":"LiningDepth","value":{"type":"label","value":"not a length"}});
    assert!(export(m.clone())
        .unwrap_err()
        .contains("requires IfcPositiveLengthMeasure"));
    m["property_sets"][0]["name"] = json!("CustomWindowMetadata");
    assert!(export(m).unwrap().contains("IFCLABEL('not a length')"));

    let mut m = model();
    m["property_sets"][0]["properties"][0] = json!({"kind":"list","name":"LiningDepth","values":[{"type":"positive_length","value":0.5}]});
    assert!(export(m)
        .unwrap_err()
        .contains("requires IfcPropertySingleValue"));

    let mut m = model();
    m["property_sets"][0]["object_ids"] = json!([WALL]);
    assert!(export(m).unwrap_err().contains("released applicability"));
}

#[test]
fn preserves_unknown_values_and_checks_explicit_units_even_when_values_are_missing() {
    let mut m = model();
    m["property_sets"][0]["properties"][0]["value"] = Value::Null;
    let text = export(m.clone()).unwrap();
    assert!(text.contains("IFCPROPERTYSINGLEVALUE('LiningDepth',$,$,#"));
    m["property_sets"][0]["properties"][0]["unit"] = json!("kg");
    assert!(export(m.clone())
        .unwrap_err()
        .contains("explicit unit does not match IfcPositiveLengthMeasure"));
    m["property_sets"][0]["properties"][0]["unit"] = json!("ft");
    m["property_sets"][0]["properties"][1]["value"] = Value::Null;
    m["property_sets"][0]["properties"][1]["unit"] = json!("m");
    assert!(export(m)
        .unwrap_err()
        .contains("explicit unit does not match IfcNormalisedRatioMeasure"));
}
