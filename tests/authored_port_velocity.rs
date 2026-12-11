use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FIRST: &str = "0Z00000000000000000011";
const SECOND: &str = "0Z00000000000000000012";
const THIRD: &str = "0Z00000000000000000013";
const FOURTH: &str = "0Z00000000000000000014";

fn atom(kind: &str, value: Value) -> Value {
    json!({"type":kind,"value":value})
}

fn model() -> Value {
    let v = |value| atom("linear_velocity", value);
    json!({
        "objects":[
            {"id":FIRST,"ifc_class":"IfcDistributionPort","predefined_type":"DUCT","port_flow_direction":"SOURCE"},
            {"id":SECOND,"ifc_class":"IfcDistributionPort","predefined_type":"DUCT","port_flow_direction":"SINK"},
            {"id":THIRD,"ifc_class":"IfcDistributionPort","predefined_type":"PIPE","port_flow_direction":"SOURCE"},
            {"id":FOURTH,"ifc_class":"IfcDistributionPort","predefined_type":"PIPE","port_flow_direction":"SINK"}
        ],
        "property_sets":[
            {"id":"0Z00000000000000000041","relationship_id":"0Z00000000000000000045",
             "name":"Pset_DistributionPortTypeDuct","object_ids":[FIRST],
             "properties":[{"kind":"bounded","name":"Velocity","lower":v(json!(-0.75)),
                            "upper":v(json!(2.125)),"set_point":v(json!(0)),"unit":"m/s"},
                           {"kind":"bounded","name":"VolumetricFlowRate",
                            "upper":atom("volumetric_flow_rate",json!(0.125)),"unit":"m3/s"}]},
            {"id":"0Z00000000000000000042","relationship_id":"0Z00000000000000000046",
             "name":"Pset_DistributionPortTypeDuct","object_ids":[SECOND],
             "properties":[{"kind":"bounded","name":"Velocity","lower":v(json!(0))}]},
            {"id":"0Z00000000000000000043","relationship_id":"0Z00000000000000000047",
             "name":"Pset_DistributionPortTypePipe","object_ids":[THIRD],
             "properties":[{"kind":"bounded","name":"Velocity","lower":v(json!(-1.125)),
                            "upper":v(json!(1.5)),"set_point":v(json!(-0.25)),"unit":"m/s"}]},
            {"id":"0Z00000000000000000044","relationship_id":"0Z00000000000000000048",
             "name":"Pset_DistributionPortTypePipe","object_ids":[FOURTH],
             "properties":[{"kind":"bounded","name":"Velocity","upper":v(json!(0)),"unit":null}]}
        ]
    })
}

fn export_json(json: &str) -> Result<String, String> {
    let source = format!("units(\"mm\")\n# sculta-ifc:begin v1\n# {json}\n# sculta-ifc:end\n");
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "authored-port-velocity.ifc")
        .map(|wire| String::from_utf8(wire).expect("IFC writer UTF-8 output"))
        .map_err(|why| why.to_string())
}

fn row<'a>(wire: &'a str, token: &str) -> &'a str {
    let mut rows = wire.lines().filter(|l| l.contains(token));
    let found = rows.next().expect("expected authored IFC row");
    assert!(rows.next().is_none(), "duplicated {token}");
    found
}

fn step(line: &str) -> &str {
    line.split('=').next().expect("STEP id")
}

#[test]
fn signed_and_zero_velocity_bounds_are_distinct_from_omission() {
    let wire = export_json(&model().to_string()).expect("authored velocity bounds");
    let unit = step(row(&wire, ".LINEARVELOCITYUNIT."));
    let first = row(&wire, "IFCLINEARVELOCITYMEASURE(2.125)");
    assert!(first.ends_with(&format!(
        ",IFCLINEARVELOCITYMEASURE(2.125),IFCLINEARVELOCITYMEASURE(-0.75),{unit},IFCLINEARVELOCITYMEASURE(0.0));"
    )));
    let second = row(&wire, "IFCLINEARVELOCITYMEASURE(-1.125)");
    assert!(second.ends_with(&format!(
        ",IFCLINEARVELOCITYMEASURE(1.5),IFCLINEARVELOCITYMEASURE(-1.125),{unit},IFCLINEARVELOCITYMEASURE(-0.25));"
    )));
    assert!(wire.contains("('Velocity',$,$,IFCLINEARVELOCITYMEASURE(0.0),$,$);"));
    assert!(wire.contains("('Velocity',$,IFCLINEARVELOCITYMEASURE(0.0),$,$,$);"));
    assert_eq!(wire.matches("=IFCDISTRIBUTIONPORT(").count(), 4);
    assert!(!wire.contains("=IFCRELNESTS("));
    assert!(!wire.contains("=IFCRELCONNECTSPORTS("));
}

#[test]
fn metre_per_second_cannot_replace_the_existing_volume_or_rotation_roles() {
    let mut d = model();
    d["property_sets"][0]["properties"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "kind":"bounded","name":"Authored independent control",
            "upper":atom("rotational_frequency",json!(4.25)),"unit":"rev/s"
        }));
    let wire = export_json(&d.to_string()).expect("separate property measure dimensions");
    let velocity = step(row(&wire, ".LINEARVELOCITYUNIT."));
    let flow = step(row(&wire, ".VOLUMETRICFLOWRATEUNIT."));
    let rotation = step(row(&wire, ".ROTATIONALFREQUENCYUNIT."));
    assert_ne!(velocity, flow);
    assert_ne!(velocity, rotation);
    assert_ne!(flow, rotation);
    assert!(row(&wire, "IFCVOLUMETRICFLOWRATEMEASURE(0.125)").ends_with(&format!(",{flow},$);")));
    assert!(
        row(&wire, "IFCROTATIONALFREQUENCYMEASURE(4.25)").ends_with(&format!(",{rotation},$);"))
    );
    assert!(!row(&wire, "=IFCUNITASSIGNMENT(")
        .split(['(', ')', ','])
        .any(|field| field == velocity));
}

#[test]
fn existing_real_under_the_same_name_remains_ifc_real() {
    let mut d = model();
    d["property_sets"].as_array_mut().unwrap().truncate(1);
    d["property_sets"][0]["properties"][0] =
        json!({"kind":"bounded","name":"Velocity","upper":atom("real",json!(2.125))});
    let wire = export_json(&d.to_string()).expect("old generic real stays supported");
    assert!(row(&wire, "IFCREAL(2.125)").contains("('Velocity',$,IFCREAL(2.125),$,$,$);"));
    assert!(!wire.contains("IFCLINEARVELOCITYMEASURE"));
    assert!(!wire.contains(".LINEARVELOCITYUNIT."));
}

#[test]
fn wrong_unit_or_different_bound_type_is_not_coerced() {
    for (kind, unit, token) in [
        ("linear_velocity", "s", "IFCLINEARVELOCITYMEASURE"),
        ("linear_velocity", "rev/s", "IFCLINEARVELOCITYMEASURE"),
        ("linear_velocity", "m3/s", "IFCLINEARVELOCITYMEASURE"),
        ("real", "m/s", "IFCREAL"),
        (
            "volumetric_flow_rate",
            "m/s",
            "IFCVOLUMETRICFLOWRATEMEASURE",
        ),
        (
            "rotational_frequency",
            "m/s",
            "IFCROTATIONALFREQUENCYMEASURE",
        ),
    ] {
        let mut d = model();
        d["property_sets"][0]["properties"][0] =
            json!({"kind":"bounded","name":"Velocity","upper":atom(kind,json!(2.125)),"unit":unit});
        let err = export_json(&d.to_string()).expect_err("wrong explicit unit");
        assert!(
            err.contains("explicit unit does not match") && err.contains(token),
            "{err}"
        );
    }
    let mut d = model();
    d["property_sets"][0]["properties"][0]["lower"] = atom("real", json!(-0.75));
    d["property_sets"][0]["properties"][0]["unit"] = Value::Null;
    let err = export_json(&d.to_string()).expect_err("preserve coherent authored bound type");
    assert!(
        err.contains("same explicit IFC value type") || err.contains("common IFC value type"),
        "{err}"
    );
}

#[test]
fn exact_decimal_token_is_preserved_or_refused() {
    let base = model().to_string();
    let exact = base.replace("2.125", "9007199254740993");
    assert!(export_json(&exact)
        .expect("exact integer lexical output")
        .contains("IFCLINEARVELOCITYMEASURE(9007199254740993.0)"));
    let lossy = base.replace("2.125", "0.123456789123456789");
    let reason = export_json(&lossy).expect_err("reject silent numerical change");
    assert!(reason.contains("without changing its value"), "{reason}");
}

#[test]
fn compiled_and_fragment_schema_agree_on_new_measure_and_unit() {
    let complete: Value =
        serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let fragment: Value =
        serde_json::from_str(include_str!("../schema/wide-properties-v1.json")).unwrap();
    for doc in [complete, fragment] {
        let defs = &doc["$defs"];
        assert!(defs["widePropertyUnit"]["enum"]
            .as_array()
            .unwrap()
            .contains(&json!("m/s")));
        let domain = defs["widePropertyValue"]["oneOf"].as_array().unwrap();
        let kind = domain
            .iter()
            .find(|row| row["properties"]["type"]["const"] == "linear_velocity")
            .unwrap();
        assert_eq!(kind["properties"]["value"]["type"], "number");
    }
}
