use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const ACTUATOR: &str = "0B14900000000000000001";
const PSET: &str = "0B14900000000000000003";
const BINDING: &str = "0B14900000000000000004";
const TYPE: &str = "0B14900000000000000007";
const TYPE_SET: &str = "0B14900000000000000008";

fn bounded(name: &str, kind: &str, unit: Option<Value>) -> Value {
    let mut p = json!({"kind":"bounded","name":name,
        "upper":{"type":kind,"value":2.1875},
        "lower":{"type":kind,"value":-0.125},
        "set_point":{"type":kind,"value":0}});
    if let Some(unit) = unit {
        p["unit"] = unit;
    }
    p
}

fn input(props: Vec<Value>) -> Value {
    json!({
        "objects":[{"id":ACTUATOR,"ifc_class":"IfcActuator","predefined_type":"ELECTRICACTUATOR",
                    "select":{"kind":"part","name":"actuator"}}],
        "property_sets":[{"id":PSET,"relationship_id":BINDING,"name":"Pset_ElectricalDeviceCommon",
                          "object_ids":[ACTUATOR],"properties":props}]
    })
}

fn export(text: &str) -> Result<String, String> {
    let src=format!("units(\"mm\")\nactuator = box(55, 53, 41)\n# sculta-ifc:begin v1\n# {text}\n# sculta-ifc:end\n");
    let model = parse_model_data(&src).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &src).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "authored-actuator-current.ifc")
        .map(|wire| String::from_utf8(wire).unwrap())
        .map_err(|why| why.to_string())
}

fn row<'a>(wire: &'a str, token: &str) -> &'a str {
    let mut lines = wire.lines().filter(|line| line.contains(token));
    let found = lines.next().expect("authored IFC STEP record");
    assert!(lines.next().is_none(), "{token}");
    found
}

fn id(line: &str) -> &str {
    line.split_once('=').unwrap().0
}

#[test]
fn explicit_ampere_is_distinct_from_voltage_and_frequency() {
    let out = export(
        &input(vec![
            bounded("RatedCurrent", "electric_current", Some(json!("A"))),
            bounded("RatedVoltage", "electric_voltage", Some(json!("V"))),
            bounded("NominalFrequencyRange", "frequency", Some(json!("Hz"))),
        ])
        .to_string(),
    )
    .unwrap();
    let amp = id(row(&out, "=IFCSIUNIT(*,.ELECTRICCURRENTUNIT.,$,.AMPERE.);"));
    let volt = id(row(&out, "=IFCSIUNIT(*,.ELECTRICVOLTAGEUNIT.,$,.VOLT.);"));
    let freq = id(row(&out, "=IFCSIUNIT(*,.FREQUENCYUNIT.,$,.HERTZ.);"));
    assert_ne!(amp, volt);
    assert_ne!(amp, freq);
    assert!(row(&out,"=IFCPROPERTYBOUNDEDVALUE('RatedCurrent'").ends_with(&format!(
        ",IFCELECTRICCURRENTMEASURE(2.1875),IFCELECTRICCURRENTMEASURE(-0.125),{amp},IFCELECTRICCURRENTMEASURE(0.0));"
    )));
    assert!(row(&out, "=IFCPROPERTYBOUNDEDVALUE('RatedVoltage'")
        .ends_with(&format!(",{volt},IFCELECTRICVOLTAGEMEASURE(0.0));")));
    assert!(
        row(&out, "=IFCPROPERTYBOUNDEDVALUE('NominalFrequencyRange'")
            .ends_with(&format!(",{freq},IFCFREQUENCYMEASURE(0.0));"))
    );
    assert!(!row(&out, "=IFCUNITASSIGNMENT(")
        .split(['(', ')', ','])
        .any(|x| x == amp));
}

#[test]
fn missing_unit_bounds_and_set_point_stay_missing() {
    for unit in [None, Some(Value::Null)] {
        let mut p = bounded("RatedCurrent", "electric_current", unit);
        p.as_object_mut().unwrap().remove("lower");
        p["set_point"] = Value::Null;
        let wire = export(&input(vec![p]).to_string()).unwrap();
        assert!(row(&wire, "=IFCPROPERTYBOUNDEDVALUE('RatedCurrent'")
            .ends_with(",$,IFCELECTRICCURRENTMEASURE(2.1875),$,$,$);"));
        assert!(!wire.contains(".ELECTRICCURRENTUNIT."));
    }
}

#[test]
fn current_on_a_reusable_type_does_not_create_an_occurrence_override() {
    let mut model = input(vec![bounded(
        "RatedCurrent",
        "electric_current",
        Some(json!("A")),
    )]);
    model["types"] = json!([{"id":TYPE,"ifc_class":"IfcActuatorType","name":"Authored reusable actuator",
                          "predefined_type":"ELECTRICACTUATOR"}]);
    let mut distinct = bounded("RatedCurrent", "electric_current", Some(json!("A")));
    distinct["upper"]["value"] = json!(4.0625);
    model["property_sets"].as_array_mut().unwrap().push(json!({
        "id":TYPE_SET,"name":"Pset_ElectricalDeviceCommon","object_ids":[TYPE],"properties":[distinct]
    }));
    let wire = export(&model.to_string()).unwrap();
    let a = row(&wire, &format!("=IFCPROPERTYSET('{PSET}'"));
    let b = row(&wire, &format!("=IFCPROPERTYSET('{TYPE_SET}'"));
    assert!(a.ends_with(&format!(
        "({}));",
        id(row(&wire, "IFCELECTRICCURRENTMEASURE(2.1875)"))
    )));
    assert!(b.ends_with(&format!(
        "({}));",
        id(row(&wire, "IFCELECTRICCURRENTMEASURE(4.0625)"))
    )));
    assert!(
        row(&wire, &format!("=IFCRELDEFINESBYPROPERTIES('{BINDING}'"))
            .ends_with(&format!(",{});", id(a)))
    );
    assert!(row(&wire, &format!("=IFCACTUATORTYPE('{TYPE}'")).contains(&format!("({})", id(b))));
    assert_eq!(wire.matches(".ELECTRICCURRENTUNIT.").count(), 1);
}

#[test]
fn authored_numbers_stay_exact_and_legacy_real_stays_real() {
    let old = export(&input(vec![bounded("RatedCurrent", "real", None)]).to_string()).unwrap();
    assert!(row(&old, "=IFCPROPERTYBOUNDEDVALUE('RatedCurrent'").contains("IFCREAL(2.1875)"));
    assert!(!old.contains("IFCELECTRICCURRENTMEASURE"));
    let src = input(vec![bounded(
        "RatedCurrent",
        "electric_current",
        Some(json!("A")),
    )])
    .to_string();
    let exact = src.replace("2.1875", "2.1875000000000");
    assert!(export(&exact)
        .unwrap()
        .contains("IFCELECTRICCURRENTMEASURE(2.1875)"));
    let lossy = src.replace("2.1875", "2.187500000000000000001");
    let msg = export(&lossy).unwrap_err();
    assert!(
        msg.contains("upper.value") && msg.contains("without changing its value"),
        "{msg}"
    );
}

#[test]
fn incompatible_units_or_mixed_value_types_are_refused() {
    for (kind, u, t) in [
        ("electric_current", "V", "IFCELECTRICCURRENTMEASURE"),
        ("electric_current", "Hz", "IFCELECTRICCURRENTMEASURE"),
        ("electric_voltage", "A", "IFCELECTRICVOLTAGEMEASURE"),
        ("real", "A", "IFCREAL"),
    ] {
        let error = export(&input(vec![bounded("RatedCurrent", kind, Some(json!(u)))]).to_string())
            .unwrap_err();
        assert!(
            error.contains("explicit unit does not match") && error.contains(t),
            "{error}"
        );
    }
    let mut p = bounded("RatedCurrent", "electric_current", None);
    p["lower"]["type"] = json!("electric_voltage");
    let error = export(&input(vec![p]).to_string()).unwrap_err();
    assert!(
        error.contains("expected a common IFC value type"),
        "{error}"
    );
}

#[test]
fn discovery_exposes_the_exact_numeric_wrapper_and_unit() {
    let compiled = sculta_ifc::model_data::model_data_schema();
    for text in [compiled, include_str!("../schema/wide-properties-v1.json")] {
        let schema: Value = serde_json::from_str(text).unwrap();
        let d = &schema["$defs"];
        let units = d["widePropertyUnit"]["enum"].as_array().unwrap();
        assert_eq!(units.iter().filter(|u| *u == "A").count(), 1);
        assert!(!units.contains(&json!("mA")));
        let vals = d["widePropertyValue"]["oneOf"].as_array().unwrap();
        let current: Vec<_> = vals
            .iter()
            .filter(|p| p["properties"]["type"]["const"] == "electric_current")
            .collect();
        assert_eq!(current.len(), 1);
        assert_eq!(current[0]["properties"]["value"], json!({"type":"number"}));
    }
}

const ELECTRICAL_SYSTEM: &str = "0B22200000000000000001";
const ELECTRICAL_SET: &str = "0B22200000000000000003";
const ELECTRICAL_BINDING: &str = "0B22200000000000000004";

fn resistance_value(unit: Option<Value>) -> Value {
    let mut m = input(vec![
        bounded("RatedVoltage", "electric_voltage", Some(json!("V"))),
        bounded("RatedCurrent", "electric_current", Some(json!("A"))),
        bounded("NominalFrequencyRange", "frequency", Some(json!("Hz"))),
    ]);
    m["systems"] = json!([{
        "id": ELECTRICAL_SYSTEM, "name":"Electrical system", "predefined_type":"ELECTRICAL",
        "member_ids":[ACTUATOR],"assignment_id":"0B22200000000000000002"
    }]);
    let mut property = json!({"kind":"single","name":"NetImpedance",
        "value":{"type":"electric_resistance","value":1.5625}});
    if let Some(unit) = unit {
        property["unit"] = unit;
    }
    m["property_sets"].as_array_mut().unwrap().push(json!({
        "id":ELECTRICAL_SET,"relationship_id":ELECTRICAL_BINDING,
        "name":"Pset_DistributionSystemTypeElectrical","object_ids":[ELECTRICAL_SYSTEM],
        "properties":[property]
    }));
    m
}

#[test]
fn explicit_ohm_belongs_only_to_the_authored_electrical_resistance_property() {
    for spelling in ["ohm", "Ω"] {
        let wire = export(&resistance_value(Some(json!(spelling))).to_string()).unwrap();
        let ohm = id(row(
            &wire,
            "=IFCSIUNIT(*,.ELECTRICRESISTANCEUNIT.,$,.OHM.);",
        ));
        let val = row(&wire, "=IFCPROPERTYSINGLEVALUE('NetImpedance'");
        assert!(val.ends_with(&format!(",IFCELECTRICRESISTANCEMEASURE(1.5625),{ohm});")));
        let system = id(row(
            &wire,
            &format!("=IFCDISTRIBUTIONSYSTEM('{ELECTRICAL_SYSTEM}'"),
        ));
        let set = row(&wire, &format!("=IFCPROPERTYSET('{ELECTRICAL_SET}'"));
        assert!(set.ends_with(&format!("$,({}));", id(val))));
        let binding = row(
            &wire,
            &format!("=IFCRELDEFINESBYPROPERTIES('{ELECTRICAL_BINDING}'"),
        );
        assert!(binding.ends_with(&format!(",({system}),{});", id(set))));
        for token in [
            ".ELECTRICVOLTAGEUNIT.,$,.VOLT.",
            ".ELECTRICCURRENTUNIT.,$,.AMPERE.",
            ".FREQUENCYUNIT.,$,.HERTZ.",
        ] {
            assert_ne!(id(row(&wire, token)), ohm);
        }
        assert!(!row(&wire, "=IFCUNITASSIGNMENT(")
            .split(['(', ')', ','])
            .any(|x| x == ohm));
    }
}

#[test]
fn absent_ohm_stays_absent_and_legacy_real_stays_real() {
    for unit in [None, Some(Value::Null)] {
        let m = resistance_value(unit);
        let wire = export(&m.to_string()).unwrap();
        assert!(!wire.contains(".ELECTRICRESISTANCEUNIT."));
        assert!(row(&wire, "=IFCPROPERTYSINGLEVALUE('NetImpedance'")
            .ends_with(",IFCELECTRICRESISTANCEMEASURE(1.5625),$);"));
        let mut legacy = m;
        legacy["property_sets"][1]["properties"][0]["value"]["type"] = json!("real");
        let wire = export(&legacy.to_string()).unwrap();
        assert!(
            row(&wire, "=IFCPROPERTYSINGLEVALUE('NetImpedance'").ends_with(",IFCREAL(1.5625),$);")
        );
    }
}

#[test]
fn resistance_refuses_other_unit_roles_and_lossy_values() {
    for unit in ["A", "V", "Hz"] {
        let error = export(&resistance_value(Some(json!(unit))).to_string()).unwrap_err();
        assert!(
            error.contains("explicit unit does not match IFCELECTRICRESISTANCEMEASURE"),
            "{error}"
        );
    }
    let mut unit_without_measure = resistance_value(Some(json!("ohm")));
    unit_without_measure["property_sets"][1]["properties"][0]["value"]["type"] = json!("real");
    let error = export(&unit_without_measure.to_string()).unwrap_err();
    assert!(
        error.contains("explicit unit does not match IFCREAL"),
        "{error}"
    );
    let number = resistance_value(Some(json!("ohm"))).to_string();
    let equivalent = number.replace("1.5625", "156250e-5");
    assert!(export(&equivalent)
        .unwrap()
        .contains("IFCELECTRICRESISTANCEMEASURE(1.5625)"));
    let lossy = number.replace("1.5625", "1.562500000000000000001");
    let error = export(&lossy).unwrap_err();
    assert!(error.contains("without changing its value"), "{error}");
}
