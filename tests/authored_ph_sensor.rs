use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const SENSOR: &str = "0B14500000000000000003";
const PSET: &str = "0B14500000000000000012";
const BIND: &str = "0B14500000000000000013";
const TYPE: &str = "0B14500000000000000016";
const TYPE_SET: &str = "0B14500000000000000017";

fn ph(v: f64) -> Value {
    json!({"type":"ph","value":v})
}

fn model(p: Value) -> Value {
    json!({
        "objects":[{"id":SENSOR,"ifc_class":"IfcSensor","predefined_type":"PHSENSOR",
                     "select":{"kind":"part","name":"sensor"}}],
        "property_sets":[{"id":PSET,"relationship_id":BIND,"name":"Pset_SensorTypePHSensor",
                           "object_ids":[SENSOR],"properties":[p]}]
    })
}

fn command(data: &str) -> Result<String, String> {
    let input = format!(
        "units(\"mm\")\nsensor = box(36, 48, 61)\n# sculta-ifc:begin v1\n# {data}\n# sculta-ifc:end\n"
    );
    let model = parse_model_data(&input).map_err(|e| e.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &input).map_err(|e| e.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "authored-ph-sensor.ifc")
        .map(|wire| String::from_utf8(wire).unwrap())
        .map_err(|e| e.to_string())
}

fn run(p: Value) -> Result<String, String> {
    command(&model(p).to_string())
}

fn row<'a>(wire: &'a str, needle: &str) -> &'a str {
    let mut matches = wire.lines().filter(|line| line.contains(needle));
    let first = matches.next().expect("authored STEP record");
    assert!(matches.next().is_none(), "{needle}");
    first
}

fn id(row: &str) -> &str {
    row.split_once('=').unwrap().0
}

#[test]
fn optional_slots_stay_absent_and_explicit_zero_and_fourteen_are_values() {
    let mut value = json!({"kind":"bounded","name":"SetPointPH","set_point":ph(6.875)});
    let wire = run(value.clone()).unwrap();
    assert!(row(&wire, "=IFCPROPERTYBOUNDEDVALUE('SetPointPH'")
        .ends_with(",$,$,$,$,IFCPHMEASURE(6.875));"));
    for field in ["upper", "lower", "unit"] {
        value[field] = Value::Null;
    }
    let null = run(value.clone()).unwrap();
    assert!(row(&null, "=IFCPROPERTYBOUNDEDVALUE('SetPointPH'")
        .ends_with(",$,$,$,$,IFCPHMEASURE(6.875));"));
    value["set_point"] = Value::Null;
    value["lower"] = ph(0.0);
    value["upper"] = ph(14.0);
    let edge = run(value).unwrap();
    assert!(row(&edge, "=IFCPROPERTYBOUNDEDVALUE('SetPointPH'")
        .ends_with(",$,IFCPHMEASURE(14.0),IFCPHMEASURE(0.0),$,$);"));
    for out in [wire, null, edge] {
        assert!(!out.contains(".PHUNIT."));
    }
}

#[test]
fn may_attach_distinct_authored_property_values_to_type_and_occurrence() {
    let mut data = model(json!({"kind":"bounded","name":"SetPointPH","set_point":ph(6.875)}));
    data["types"] = json!([{"id":TYPE,"name":"Authored sensor type","ifc_class":"IfcSensorType",
                             "predefined_type":"PHSENSOR"}]);
    data["property_sets"].as_array_mut().unwrap().push(json!({
        "id":TYPE_SET,"name":"Pset_SensorTypePHSensor","object_ids":[TYPE],"properties":[
            {"kind":"bounded","name":"SetPointPH","set_point":ph(7.625)}]
    }));
    let out = command(&data.to_string()).unwrap();
    let occurrence_set = row(&out, &format!("=IFCPROPERTYSET('{PSET}'"));
    let type_set = row(&out, &format!("=IFCPROPERTYSET('{TYPE_SET}'"));
    assert!(occurrence_set.ends_with(&format!("({}));", id(row(&out, "IFCPHMEASURE(6.875)")))));
    assert!(type_set.ends_with(&format!("({}));", id(row(&out, "IFCPHMEASURE(7.625)")))));
    assert!(row(&out, &format!("=IFCRELDEFINESBYPROPERTIES('{BIND}'"))
        .ends_with(&format!(",{});", id(occurrence_set))));
    assert!(row(&out, &format!("=IFCSENSORTYPE('{TYPE}'")).contains(&format!("({})", id(type_set))));
    assert!(!out.contains("=IFCRELDEFINESBYTYPE("));
}

#[test]
fn only_explicit_ph_values_get_the_released_domain_rule() {
    for (slot, n) in [
        ("lower", -0.0625),
        ("upper", 14.0625),
        ("set_point", 14.0625),
    ] {
        let mut p = json!({"kind":"bounded","name":"SetPointPH","set_point":ph(6.875)});
        p[slot] = ph(n);
        let error = run(p).unwrap_err();
        assert!(error.contains("IfcPHMeasure.WR21"), "{error}");
    }
    let old = run(
        json!({"kind":"bounded","name":"SetPointPH","set_point":{"type":"real","value":14.0625}}),
    )
    .unwrap();
    assert!(old.contains("IFCREAL(14.0625)"));
    assert!(!old.contains("IFCPHMEASURE"));
}

#[test]
fn exact_decimals_units_and_value_type_consistency() {
    let p = model(json!({"kind":"bounded","name":"SetPointPH","set_point":ph(6.875)}));
    let exact = p.to_string().replace("6.875", "6.8750000000");
    assert!(command(&exact).unwrap().contains("IFCPHMEASURE(6.875)"));
    let lossy = p.to_string().replace("6.875", "6.875000000000000000001");
    let bad = command(&lossy).unwrap_err();
    assert!(
        bad.contains("set_point.value") && bad.contains("without changing its value"),
        "{bad}"
    );
    let wrong_unit =
        run(json!({"kind":"bounded","name":"SetPointPH","set_point":ph(6.875),"unit":"Pa"}))
            .unwrap_err();
    assert!(
        wrong_unit.contains("explicit unit does not match IFCPHMEASURE"),
        "{wrong_unit}"
    );
    let mismatched = run(json!({"kind":"bounded","name":"SetPointPH",
        "set_point":ph(6.875),"upper":{"type":"real","value":9.0625}}))
    .unwrap_err();
    assert!(
        mismatched.contains("expected a common IFC value type"),
        "{mismatched}"
    );
}

#[test]
fn compiled_and_fragment_schemas_declare_the_released_bounded_measure() {
    let schema = sculta_ifc::model_data::model_data_schema();
    for source in [schema, include_str!("../schema/wide-properties-v1.json")] {
        let decoded: Value = serde_json::from_str(source).unwrap();
        let defs = &decoded["$defs"];
        let variants = defs["widePropertyValue"]["oneOf"].as_array().unwrap();
        let chosen: Vec<_> = variants
            .iter()
            .filter(|v| v["properties"]["type"]["const"] == "ph")
            .collect();
        assert_eq!(chosen.len(), 1);
        let bounds = &chosen[0]["properties"]["value"];
        assert_eq!(bounds, &json!({"type":"number","minimum":0,"maximum":14}));
        assert!(!defs["widePropertyUnit"]["enum"]
            .as_array()
            .unwrap()
            .contains(&json!("pH")));
    }
}
