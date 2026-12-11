use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FAN: &str = "0Z00000000000000000001";

fn value(kind: &str, value: Value) -> Value {
    json!({"type":kind,"value":value})
}

fn bounded(kind: &str, unit: Value) -> Value {
    json!({"kind":"bounded","name":"NominalFrequencyRange",
           "upper":value(kind,json!(57.875)),"lower":value(kind,json!(0)),
           "set_point":value(kind,json!(50.125)),"unit":unit})
}

fn single(name: &str, kind: &str, v: Value, unit: Value) -> Value {
    json!({"kind":"single","name":name,"value":value(kind,v),"unit":unit})
}

fn model(properties: Vec<Value>) -> Value {
    json!({
        "objects":[{"id":FAN,"ifc_class":"IfcFan","name":"Authored ventilation fan"}],
        "property_sets":[{"id":"0Z00000000000000000041","relationship_id":"0Z00000000000000000043",
            "name":"Pset_ElectricalDeviceCommon","object_ids":[FAN],"properties":properties}]
    })
}

fn export(json: &str) -> Result<String, String> {
    let source = format!("units(\"mm\")\n# sculta-ifc:begin v1\n# {json}\n# sculta-ifc:end\n");
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "authored-frequency.ifc")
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
fn authored_frequency_and_rotation_keep_separate_ifc_roles() {
    let wire = export(
        &model(vec![
            bounded("frequency", json!("Hz")),
            single(
                "AuthoredFrequencyLiteral",
                "frequency",
                json!(-0.125),
                json!("Hz"),
            ),
            single(
                "AuthoredRotationControl",
                "rotational_frequency",
                json!(33.875),
                json!("rev/s"),
            ),
        ])
        .to_string(),
    )
    .expect("authored frequency data");
    let hz = step(row(&wire, "=IFCSIUNIT(*,.FREQUENCYUNIT.,$,.HERTZ.);"));
    let rotation = step(row(&wire, ".ROTATIONALFREQUENCYUNIT."));
    assert_ne!(hz, rotation);
    assert!(
        row(&wire, "IFCFREQUENCYMEASURE(57.875)").ends_with(&format!(
        ",IFCFREQUENCYMEASURE(57.875),IFCFREQUENCYMEASURE(0.0),{hz},IFCFREQUENCYMEASURE(50.125));"
    ))
    );
    assert!(row(&wire, "IFCFREQUENCYMEASURE(-0.125)").ends_with(&format!(",{hz});")));
    assert!(
        row(&wire, "IFCROTATIONALFREQUENCYMEASURE(33.875)").ends_with(&format!(",{rotation});"))
    );
    assert!(!row(&wire, "=IFCUNITASSIGNMENT(")
        .split(['(', ')', ','])
        .any(|field| field == hz || field == rotation));
}

#[test]
fn open_bounds_omitted_unit_and_explicit_null_preserve_authored_slots() {
    let wire = export(
        &model(vec![
            json!({"kind":"bounded","name":"NominalFrequencyRange",
                "lower":value("frequency",json!(0))}),
            json!({"kind":"bounded","name":"AuthoredOpenUpper",
                "upper":value("frequency",json!(55.125)),"lower":null,"unit":null}),
            single("AuthoredNoUnit", "frequency", json!(0), Value::Null),
        ])
        .to_string(),
    )
    .expect("open and omitted fields");
    assert!(wire.contains("('NominalFrequencyRange',$,$,IFCFREQUENCYMEASURE(0.0),$,$);"));
    assert!(wire.contains("('AuthoredOpenUpper',$,IFCFREQUENCYMEASURE(55.125),$,$,$);"));
    assert!(wire.contains("('AuthoredNoUnit',$,IFCFREQUENCYMEASURE(0.0),$);"));
    assert!(!wire.contains(".FREQUENCYUNIT."));
}

#[test]
fn wrong_units_and_mixed_ifc_bound_types_are_not_coerced() {
    for (kind, unit, wrapper) in [
        ("frequency", "rev/s", "IFCFREQUENCYMEASURE"),
        ("frequency", "s", "IFCFREQUENCYMEASURE"),
        (
            "rotational_frequency",
            "Hz",
            "IFCROTATIONALFREQUENCYMEASURE",
        ),
        ("real", "Hz", "IFCREAL"),
    ] {
        let why = export(&model(vec![bounded(kind, json!(unit))]).to_string()).unwrap_err();
        assert!(
            why.contains("explicit unit does not match") && why.contains(wrapper),
            "{why}"
        );
    }
    let mut mixed = bounded("frequency", Value::Null);
    mixed["lower"] = value("real", json!(0));
    let why = export(&model(vec![mixed]).to_string()).unwrap_err();
    assert!(
        why.contains("same explicit IFC value type") || why.contains("common IFC value type"),
        "{why}"
    );
}

#[test]
fn existing_real_under_the_same_name_remains_ifc_real() {
    let wire = export(&model(vec![bounded("real", Value::Null)]).to_string()).unwrap();
    assert!(wire
        .contains("('NominalFrequencyRange',$,IFCREAL(57.875),IFCREAL(0.0),$,IFCREAL(50.125));"));
    assert!(!wire.contains("IFCFREQUENCYMEASURE"));
    assert!(!wire.contains(".FREQUENCYUNIT."));
}

#[test]
fn exact_authored_frequency_decimal_is_preserved_or_refused() {
    let d = model(vec![single(
        "AuthoredFrequency",
        "frequency",
        json!(12.125),
        json!("Hz"),
    )])
    .to_string();
    let exact = d.replace("12.125", "9007199254740993");
    assert!(export(&exact)
        .unwrap()
        .contains("IFCFREQUENCYMEASURE(9007199254740993.0)"));
    let lossy = d.replace("12.125", "0.123456789123456789");
    let why = export(&lossy).unwrap_err();
    assert!(why.contains("without changing its value"), "{why}");
}

#[test]
fn compiled_and_fragment_schema_agree_on_exact_frequency_wrapper_and_unit() {
    let compiled: Value =
        serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let fragment: Value =
        serde_json::from_str(include_str!("../schema/wide-properties-v1.json")).unwrap();
    for doc in [compiled, fragment] {
        let defs = &doc["$defs"];
        assert!(defs["widePropertyUnit"]["enum"]
            .as_array()
            .unwrap()
            .contains(&json!("Hz")));
        let domain = defs["widePropertyValue"]["oneOf"].as_array().unwrap();
        let kind = domain
            .iter()
            .find(|row| row["properties"]["type"]["const"] == "frequency")
            .unwrap();
        assert_eq!(kind["properties"]["value"]["type"], "number");
    }
}

fn rated_voltage(kind: &str, unit: Value) -> Value {
    json!({"kind":"bounded","name":"RatedVoltage",
          "upper":value(kind,json!(21.875)),"lower":value(kind,json!(0)),
          "set_point":value(kind,json!(20.125)),"unit":unit})
}

#[test]
fn authored_voltage_uses_its_named_si_role_without_a_project_unit() {
    let wire = export(
        &model(vec![
            rated_voltage("electric_voltage", json!("V")),
            single(
                "SignedVoltage",
                "electric_voltage",
                json!(-0.125),
                json!("V"),
            ),
            bounded("frequency", json!("Hz")),
            single(
                "OldRotation",
                "rotational_frequency",
                json!(33.875),
                json!("rev/s"),
            ),
        ])
        .to_string(),
    )
    .expect("authored voltage data");
    let volts = step(row(&wire, "=IFCSIUNIT(*,.ELECTRICVOLTAGEUNIT.,$,.VOLT.);"));
    let hz = step(row(&wire, "=IFCSIUNIT(*,.FREQUENCYUNIT.,$,.HERTZ.);"));
    let rotation = step(row(&wire, ".ROTATIONALFREQUENCYUNIT."));
    assert_ne!(volts, hz);
    assert_ne!(volts, rotation);
    assert!(row(&wire, "IFCELECTRICVOLTAGEMEASURE(21.875)").ends_with(&format!(
        ",IFCELECTRICVOLTAGEMEASURE(21.875),IFCELECTRICVOLTAGEMEASURE(0.0),{volts},IFCELECTRICVOLTAGEMEASURE(20.125));"
    )));
    assert!(row(&wire, "IFCELECTRICVOLTAGEMEASURE(-0.125)").ends_with(&format!(",{volts});")));
    assert!(!row(&wire, "=IFCUNITASSIGNMENT(")
        .split(['(', ')', ','])
        .any(|field| field == volts));
}

#[test]
fn authored_voltage_preserves_open_bounds_absent_units_and_legacy_real() {
    let wire = export(
        &model(vec![
            json!({"kind":"bounded","name":"RatedVoltage",
                "lower":value("electric_voltage",json!(0))}),
            json!({"kind":"bounded","name":"OpenLowerVoltage","upper":value("electric_voltage",json!(21.875)),
                "lower":null,"unit":null}),
            single("SignedNoUnit", "electric_voltage", json!(-0.125), Value::Null),
        ])
        .to_string(),
    )
    .expect("open and omitted fields");
    assert!(wire.contains("('RatedVoltage',$,$,IFCELECTRICVOLTAGEMEASURE(0.0),$,$);"));
    assert!(wire.contains("('OpenLowerVoltage',$,IFCELECTRICVOLTAGEMEASURE(21.875),$,$,$);"));
    assert!(wire.contains("('SignedNoUnit',$,IFCELECTRICVOLTAGEMEASURE(-0.125),$);"));
    assert!(!wire.contains(".ELECTRICVOLTAGEUNIT."));
    let real = export(&model(vec![rated_voltage("real", Value::Null)]).to_string()).unwrap();
    assert!(real.contains("('RatedVoltage',$,IFCREAL(21.875),IFCREAL(0.0),$,IFCREAL(20.125));"));
    assert!(!real.contains("IFCELECTRICVOLTAGEMEASURE"));
}

#[test]
fn authored_voltage_refuses_wrong_roles_and_nonrepresentable_decimal() {
    for (kind, unit, expected) in [
        ("electric_voltage", "Hz", "IFCELECTRICVOLTAGEMEASURE"),
        ("electric_voltage", "W", "IFCELECTRICVOLTAGEMEASURE"),
        ("frequency", "V", "IFCFREQUENCYMEASURE"),
        ("rotational_frequency", "V", "IFCROTATIONALFREQUENCYMEASURE"),
        ("real", "V", "IFCREAL"),
    ] {
        let why = export(&model(vec![rated_voltage(kind, json!(unit))]).to_string()).unwrap_err();
        assert!(
            why.contains("explicit unit does not match") && why.contains(expected),
            "{why}"
        );
    }
    let d = model(vec![single(
        "ExactVoltage",
        "electric_voltage",
        json!(21.875),
        json!("V"),
    )])
    .to_string();
    assert!(export(&d.replace("21.875", "9007199254740993"))
        .unwrap()
        .contains("IFCELECTRICVOLTAGEMEASURE(9007199254740993.0)"));
    assert!(export(&d.replace("21.875", "0.123456789123456789"))
        .unwrap_err()
        .contains("without changing its value"));
}

#[test]
fn compiled_and_fragment_schema_agree_on_exact_voltage_wrapper_and_unit() {
    let compiled: Value =
        serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let fragment: Value =
        serde_json::from_str(include_str!("../schema/wide-properties-v1.json")).unwrap();
    for doc in [compiled, fragment] {
        let defs = &doc["$defs"];
        assert!(defs["widePropertyUnit"]["enum"]
            .as_array()
            .unwrap()
            .contains(&json!("V")));
        let domain = defs["widePropertyValue"]["oneOf"].as_array().unwrap();
        let kind = domain
            .iter()
            .find(|row| row["properties"]["type"]["const"] == "electric_voltage")
            .unwrap();
        assert_eq!(kind["properties"]["value"]["type"], "number");
    }
}
