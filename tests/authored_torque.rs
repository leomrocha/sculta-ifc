use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const DAMPER: &str = "0Z00000000000000000001";

fn bound(kind: &str, unit: Value) -> Value {
    json!({"kind":"bounded","name":"TorqueRange",
        "upper":{"type":kind,"value":12.125},"lower":{"type":kind,"value":0},
        "set_point":{"type":kind,"value":6.25},"unit":unit})
}

fn atom(name: &str, kind: &str, value: Value, unit: Value) -> Value {
    json!({"kind":"single","name":name,"value":{"type":kind,"value":value},"unit":unit})
}

fn input(props: Vec<Value>) -> String {
    json!({
        "objects":[{"id":DAMPER,"ifc_class":"IfcDamper","predefined_type":"CONTROLDAMPER"}],
        "property_sets":[{"id":"0Z00000000000000000051","relationship_id":"0Z00000000000000000053",
            "name":"Pset_DamperTypeControlDamper","object_ids":[DAMPER],"properties":props}]
    })
    .to_string()
}

fn export(json: &str) -> Result<String, String> {
    let source = format!("units(\"mm\")\n# sculta-ifc:begin v1\n# {json}\n# sculta-ifc:end\n");
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "authored-torque.ifc")
        .map(|wire| String::from_utf8(wire).expect("IFC writer UTF-8 output"))
        .map_err(|why| why.to_string())
}

fn row<'a>(wire: &'a str, token: &str) -> &'a str {
    let mut matches = wire.lines().filter(|line| line.contains(token));
    let line = matches.next().expect("authored STEP row");
    assert!(matches.next().is_none(), "{token}");
    line
}

fn step(line: &str) -> &str {
    line.split('=').next().expect("STEP id")
}

#[test]
fn explicit_newton_metre_preserves_torque_and_is_not_energy() {
    let wire = export(&input(vec![
        bound("torque", json!("N*m")),
        atom(
            "AuthoredSignedTorque",
            "torque",
            json!(-0.125),
            json!("N*m"),
        ),
        atom("AuthoredEnergy", "energy", json!(12.125), json!("J")),
        atom("AuthoredPressure", "pressure", json!(27.5), json!("Pa")),
    ]))
    .unwrap();
    let metre = step(row(&wire, "=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);"));
    let newton = step(row(&wire, "=IFCSIUNIT(*,.FORCEUNIT.,$,.NEWTON.);"));
    let a = step(row(&wire, &format!("=IFCDERIVEDUNITELEMENT({newton},1);")));
    let b = step(row(&wire, &format!("=IFCDERIVEDUNITELEMENT({metre},1);")));
    let torque_line = row(&wire, ".TORQUEUNIT.");
    assert!(torque_line.contains(&format!("=IFCDERIVEDUNIT(({a},{b}),.TORQUEUNIT.,$,$);")));
    let torque = step(torque_line);
    assert!(row(&wire, "IFCTORQUEMEASURE(12.125)").ends_with(&format!(
        ",IFCTORQUEMEASURE(12.125),IFCTORQUEMEASURE(0.0),{torque},IFCTORQUEMEASURE(6.25));"
    )));
    assert!(row(&wire, "IFCTORQUEMEASURE(-0.125)").ends_with(&format!(",{torque});")));
    let energy = step(row(&wire, "=IFCSIUNIT(*,.ENERGYUNIT.,$,.JOULE.);"));
    let pressure = step(row(&wire, "=IFCSIUNIT(*,.PRESSUREUNIT.,$,.PASCAL.);"));
    assert_ne!(torque, energy);
    assert!(row(&wire, "IFCENERGYMEASURE(12.125)").ends_with(&format!(",{energy});")));
    assert!(row(&wire, "IFCPRESSUREMEASURE(27.5)").ends_with(&format!(",{pressure});")));
    assert!(!row(&wire, "=IFCUNITASSIGNMENT(")
        .split(['(', ')', ','])
        .any(|token| token == torque));
}

#[test]
fn authored_open_bound_and_zero_need_no_inferred_unit() {
    let wire = export(&input(vec![
        json!({"kind":"bounded","name":"TorqueRange","lower":{"type":"torque","value":0}}),
        atom("AuthoredZero", "torque", json!(0), Value::Null),
    ]))
    .unwrap();
    assert!(wire.contains("('TorqueRange',$,$,IFCTORQUEMEASURE(0.0),$,$);"));
    assert!(wire.contains("('AuthoredZero',$,IFCTORQUEMEASURE(0.0),$);"));
    assert!(!wire.contains(".TORQUEUNIT."));
}

#[test]
fn preserves_legacy_real_and_rejects_mismatched_unit_roles() {
    let old = export(&input(vec![bound("real", Value::Null)])).unwrap();
    assert!(old.contains("('TorqueRange',$,IFCREAL(12.125),IFCREAL(0.0),$,IFCREAL(6.25));"));
    assert!(!old.contains("IFCTORQUEMEASURE"));
    for (kind, unit, token) in [
        ("torque", "J", "IFCTORQUEMEASURE"),
        ("torque", "Pa", "IFCTORQUEMEASURE"),
        ("energy", "N*m", "IFCENERGYMEASURE"),
        ("pressure", "N*m", "IFCPRESSUREMEASURE"),
        ("real", "N*m", "IFCREAL"),
    ] {
        let why = export(&input(vec![bound(kind, json!(unit))])).unwrap_err();
        assert!(
            why.contains("explicit unit does not match") && why.contains(token),
            "{why}"
        );
    }
}

#[test]
fn preserves_exact_torque_decimal_or_refuses_rounding() {
    let data = input(vec![atom(
        "AuthoredTorque",
        "torque",
        json!(12.125),
        json!("N*m"),
    )]);
    let exact = data.replace("12.125", "9007199254740993");
    assert!(export(&exact)
        .unwrap()
        .contains("IFCTORQUEMEASURE(9007199254740993.0)"));
    let lossy = data.replace("12.125", "0.123456789123456789");
    let why = export(&lossy).unwrap_err();
    assert!(why.contains("without changing its value"), "{why}");
}

#[test]
fn compiled_and_fragment_schema_agree_on_torque_and_its_explicit_unit() {
    let compiled: Value =
        serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let fragment: Value =
        serde_json::from_str(include_str!("../schema/wide-properties-v1.json")).unwrap();
    for doc in [compiled, fragment] {
        let defs = &doc["$defs"];
        assert!(defs["widePropertyUnit"]["enum"]
            .as_array()
            .unwrap()
            .contains(&json!("N*m")));
        let kinds = defs["widePropertyValue"]["oneOf"].as_array().unwrap();
        let torque = kinds
            .iter()
            .find(|row| row["properties"]["type"]["const"] == "torque")
            .unwrap();
        assert_eq!(torque["properties"]["value"]["type"], "number");
    }
}
