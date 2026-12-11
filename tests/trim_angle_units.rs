use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const OBJECT: &str = "0000000000000000000001";
const RADIAN: &str = "=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);";

fn curve(with_parameters: bool) -> Value {
    let (a, b, master) = if with_parameters {
        (
            json!({"kind":"IfcParameterValue","value":0,"angle_unit":"degree"}),
            json!({"kind":"IfcParameterValue","value":90,"angle_unit":"degree"}),
            "PARAMETER",
        )
    } else {
        (
            json!({"kind":"IfcCartesianPoint","coordinates":[0.2,0]}),
            json!({"kind":"IfcCartesianPoint","coordinates":[0,0.2]}),
            "CARTESIAN",
        )
    };
    json!({"element_id":OBJECT,"identifier":"FootPrint","curves":[{
       "kind":"IfcTrimmedCurve","basis":{"kind":"IfcCircle","center":[0,0],"radius":0.2},
       "trim1":[a],"trim2":[b],"sense_agreement":true,"master_representation":master
    }]})
}

fn render(model: &Value) -> String {
    let script =
        format!("plate = box(1, 1, 0.1)\n# sculta-ifc:begin v1\n# {model}\n# sculta-ifc:end\n");
    let data = parse_model_data(&script).expect("valid optional IFC data");
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &script).expect("valid native geometry");
    String::from_utf8(
        export_scene_ifc_with_data(&scene, &data, "trim-unit.ifc").expect("valid IFC export"),
    )
    .expect("STEP text is UTF-8")
}

#[test]
fn native_conic_parameters_and_bending_share_the_project_radian_unit() {
    let mut data = json!({"objects":[{"id":OBJECT,"select":{"kind":"part","name":"plate"}}]});
    assert_eq!(render(&data).matches(RADIAN).count(), 0);

    data["curve_representations"] = json!([curve(false)]);
    assert_eq!(render(&data).matches(RADIAN).count(), 0);

    data["curve_representations"] = json!([curve(true)]);
    assert_eq!(render(&data).matches(RADIAN).count(), 1);

    data["types"] = json!([{
      "ifc_class":"IfcReinforcingBarType","predefined_type":"MAIN","name":"Authored bend",
      "attributes":{"BendingShapeCode":"S1","BendingParameters":[{"angle":1.25}]}
    }]);
    let with_both = render(&data);
    assert_eq!(with_both.matches(RADIAN).count(), 1);
    assert!(with_both.contains("IFCTRIMMEDCURVE("));
    assert!(with_both.contains("IFCREINFORCINGBARTYPE("));
}
