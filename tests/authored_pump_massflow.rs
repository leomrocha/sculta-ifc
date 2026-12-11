use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const PUMP: &str = "0I00000000000000000001";
const TYPE: &str = "0I00000000000000000004";
const TYPE_LINK: &str = "0I00000000000000000009";
const OCCURRENCE_SET: &str = "0I00000000000000000021";
const TYPE_SET: &str = "0I00000000000000000022";

fn atom(kind: &str, value: impl Into<Value>) -> Value {
    json!({"type":kind,"value":value.into()})
}

fn bounded(upper: Value, lower: Value, set_point: Value, unit: Value) -> Value {
    json!({"kind":"bounded","name":"FlowRateRange","upper":upper,
           "lower":lower,"set_point":set_point,"unit":unit})
}

fn scene(occurrence: Value, type_property: Value) -> Value {
    json!({
        "objects":[{"id":PUMP,"ifc_class":"IfcPump","select":{"kind":"part","name":"pump"}}],
        "types":[{"id":TYPE,"ifc_class":"IfcPumpType","name":"Pump type",
                  "predefined_type":"CIRCULATOR","occurrence_ids":[PUMP],"relationship_id":TYPE_LINK}],
        "property_sets":[
            {"id":OCCURRENCE_SET,"name":"Pset_PumpTypeCommon","object_ids":[PUMP],"properties":[occurrence]},
            {"id":TYPE_SET,"name":"Pset_PumpTypeCommon","object_ids":[TYPE],"properties":[type_property]}
        ]
    })
}

fn export(data: &Value) -> Result<String, String> {
    export_json(&data.to_string())
}

fn export_json(data: &str) -> Result<String, String> {
    let source = format!(
        "units(\"mm\")\npump=box(64,48,32,at=(32,80,40))\n# sculta-ifc:begin v1\n# {data}\n# sculta-ifc:end\n"
    );
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "authored-pump-massflow.ifc")
        .map(|wire| String::from_utf8(wire).expect("IFC writer UTF-8 output"))
        .map_err(|why| why.to_string())
}

fn exact_id<'a>(wire: &'a str, prefix: &str) -> &'a str {
    let mut matching = wire.lines().filter_map(|line| {
        let (id, value) = line.split_once('=')?;
        value.starts_with(prefix).then_some(id)
    });
    let id = matching.next().expect("expected one matching IFC row");
    assert!(matching.next().is_none(), "multiple rows for {prefix}");
    id
}

#[test]
fn existing_pump_and_type_preserve_open_bounded_values_and_unit_override() {
    let mass = |v| atom("mass_flow_rate", v);
    let wire = export(&scene(
        bounded(mass(0.0625), Value::Null, mass(0.03125), json!("kg/s")),
        bounded(mass(1.125), mass(0.125), mass(0.5625), Value::Null),
    ))
    .expect("authored mass flow on occurrence and type");
    let kg = exact_id(&wire, "IFCSIUNIT(*,.MASSUNIT.,.KILO.,.GRAM.)");
    let second = exact_id(&wire, "IFCSIUNIT(*,.TIMEUNIT.,$,.SECOND.)");
    let kg_factor = exact_id(&wire, &format!("IFCDERIVEDUNITELEMENT({kg},1)"));
    let seconds_factor = exact_id(&wire, &format!("IFCDERIVEDUNITELEMENT({second},-1)"));
    let unit = exact_id(
        &wire,
        &format!("IFCDERIVEDUNIT(({kg_factor},{seconds_factor}),.MASSFLOWRATEUNIT."),
    );
    assert!(wire.contains(&format!(
        "IFCPROPERTYBOUNDEDVALUE('FlowRateRange',$,IFCMASSFLOWRATEMEASURE(0.0625),$,{},IFCMASSFLOWRATEMEASURE(0.03125));",
        unit
    )));
    assert!(wire.contains(
        "IFCPROPERTYBOUNDEDVALUE('FlowRateRange',$,IFCMASSFLOWRATEMEASURE(1.125),IFCMASSFLOWRATEMEASURE(0.125),$,IFCMASSFLOWRATEMEASURE(0.5625));"
    ));
    assert!(wire.contains(&format!("=IFCPUMPTYPE('{TYPE}',")));
    assert!(wire.contains(&format!("=IFCRELDEFINESBYTYPE('{TYPE_LINK}',")));
}

#[test]
fn omitted_values_and_existing_reals_are_not_reclassified() {
    let empty = bounded(Value::Null, Value::Null, Value::Null, Value::Null);
    let legacy = bounded(
        atom("real", 1.125),
        atom("real", 0.125),
        Value::Null,
        Value::Null,
    );
    let wire = export(&scene(empty, legacy)).expect("base absent and Real properties");
    assert!(wire.contains("IFCPROPERTYBOUNDEDVALUE('FlowRateRange',$,$,$,$,$);"));
    assert!(wire
        .contains("IFCPROPERTYBOUNDEDVALUE('FlowRateRange',$,IFCREAL(1.125),IFCREAL(0.125),$,$);"));
    assert!(!wire.contains("IFCMASSFLOWRATEMEASURE("));
    assert!(!wire.contains(".MASSFLOWRATEUNIT."));
    let no_values_with_unit = bounded(Value::Null, Value::Null, Value::Null, json!("kg/s"));
    let no_values = bounded(Value::Null, Value::Null, Value::Null, Value::Null);
    let wire =
        export(&scene(no_values_with_unit, no_values)).expect("explicit unit with no values");
    assert_eq!(wire.matches(".MASSFLOWRATEUNIT.").count(), 1);
    assert!(!wire.contains("IFCMASSFLOWRATEMEASURE("));
}

#[test]
fn mass_flow_does_not_change_volume_flow_or_moisture_units() {
    let mass = bounded(
        atom("mass_flow_rate", 0.125),
        Value::Null,
        Value::Null,
        json!("kg/s"),
    );
    let mut data = scene(
        mass,
        bounded(Value::Null, Value::Null, Value::Null, Value::Null),
    );
    data["property_sets"][0]["properties"]
        .as_array_mut()
        .expect("occurrence properties")
        .extend([
            json!({"kind":"single","name":"FabricatedFlowExample",
                "value":atom("volumetric_flow_rate",0.125),"unit":"m3/s"}),
            json!({"kind":"single","name":"FabricatedMoistureExample",
                "value":atom("moisture_diffusivity",0.125),"unit":"m3/s"}),
        ]);
    let wire = export(&data).expect("independent typed units for similar names");
    for role in [
        "MASSFLOWRATEUNIT",
        "VOLUMETRICFLOWRATEUNIT",
        "MOISTUREDIFFUSIVITYUNIT",
    ] {
        assert_eq!(wire.matches(&format!(".{role}.")).count(), 1);
    }
    for value in [
        "MASSFLOWRATEMEASURE",
        "VOLUMETRICFLOWRATEMEASURE",
        "MOISTUREDIFFUSIVITYMEASURE",
    ] {
        assert_eq!(wire.matches(&format!("IFC{value}(0.125)")).count(), 1);
    }
}

#[test]
fn incompatible_units_or_mixed_bounded_measures_cannot_cast_values() {
    let empty = bounded(Value::Null, Value::Null, Value::Null, Value::Null);
    for (tag, unit, expected) in [
        ("mass_flow_rate", "L/s", "IFCMASSFLOWRATEMEASURE"),
        ("mass_flow_rate", "m3/s", "IFCMASSFLOWRATEMEASURE"),
        ("mass_flow_rate", "kg", "IFCMASSFLOWRATEMEASURE"),
        ("real", "kg/s", "IFCREAL"),
        (
            "volumetric_flow_rate",
            "kg/s",
            "IFCVOLUMETRICFLOWRATEMEASURE",
        ),
    ] {
        let bad = bounded(atom(tag, 1.0), Value::Null, Value::Null, json!(unit));
        let why = export(&scene(bad, empty.clone())).expect_err("wrong dimensions");
        assert!(
            why.contains("explicit unit does not match") && why.contains(expected),
            "{why}"
        );
    }
    let mixed = bounded(
        atom("mass_flow_rate", 1.0),
        atom("volumetric_flow_rate", 0.5),
        Value::Null,
        Value::Null,
    );
    let why = export(&scene(mixed, empty)).expect_err("mixed IFC bounded value kinds");
    assert!(why.contains("expected a common IFC value type"), "{why}");
}

#[test]
fn exact_reconciliation_covers_every_bounded_slot() {
    let data = scene(
        bounded(
            atom("mass_flow_rate", 9_007_199_254_740_993_i64),
            atom("mass_flow_rate", -0.03125),
            atom("mass_flow_rate", 0),
            json!("kg/s"),
        ),
        bounded(Value::Null, Value::Null, Value::Null, Value::Null),
    );
    let json = data.to_string();
    let wire = export_json(&json).expect("authored signed REAL and full integer must survive");
    assert!(wire.contains("IFCMASSFLOWRATEMEASURE(9007199254740993.0)"));
    assert!(wire.contains("IFCMASSFLOWRATEMEASURE(-0.03125)"));
    assert!(wire.contains("IFCMASSFLOWRATEMEASURE(0.0)"));
    let lossy = json.replace("-0.03125", "-0.0312500000000000000000001");
    assert_ne!(lossy, json);
    assert!(export_json(&lossy)
        .expect_err("lossy rounding is refused")
        .contains("authored decimal cannot be written without changing its value"));
}

#[test]
fn compiled_schema_and_discovery_fragment_expose_the_same_mass_flow_authoring() {
    let schema: Value = serde_json::from_str(sculta_ifc::model_data::model_data_schema())
        .expect("compiled authoring schema");
    let fragment: Value = serde_json::from_str(include_str!("../schema/wide-properties-v1.json"))
        .expect("discovery authoring fragment");
    for key in ["widePropertyUnit", "widePropertyValue"] {
        assert_eq!(schema["$defs"][key], fragment["$defs"][key], "{key}");
    }
    assert!(schema["$defs"]["widePropertyUnit"]["enum"]
        .as_array()
        .expect("authoring unit enum")
        .contains(&json!("kg/s")));
    assert!(schema["$defs"]["widePropertyValue"]["oneOf"]
        .as_array()
        .expect("authoring value variants")
        .iter()
        .any(|shape| shape["properties"]["type"]["const"] == "mass_flow_rate"));
}
