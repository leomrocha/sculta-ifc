use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FAN: &str = "0E00000000000000000001";
const TYPE: &str = "0E00000000000000000003";
const TYPE_LINK: &str = "0E00000000000000000004";
const OCCURRENCE_SET: &str = "0E00000000000000000021";
const TYPE_SET: &str = "0E00000000000000000022";

fn atom(kind: &str, value: impl Into<Value>) -> Value {
    json!({"type":kind,"value":value.into()})
}

fn property(name: &str, value: Value, unit: Value) -> Value {
    json!({"kind":"single","name":name,"value":value,"unit":unit})
}

fn scene(occurrence: Value, type_property: Value) -> Value {
    json!({
        "objects":[{"id":FAN,"ifc_class":"IfcFan","select":{"kind":"part","name":"fan"}}],
        "types":[{"id":TYPE,"ifc_class":"IfcFanType","name":"Fan type",
                  "predefined_type":"PROPELLORAXIAL","occurrence_ids":[FAN],"relationship_id":TYPE_LINK}],
        "property_sets":[
            {"id":OCCURRENCE_SET,"name":"Pset_FanTypeCommon","object_ids":[FAN],"properties":[occurrence]},
            {"id":TYPE_SET,"name":"Pset_FanTypeCommon","object_ids":[TYPE],"properties":[type_property]}
        ]
    })
}

fn export(data: &Value) -> Result<String, String> {
    export_json(&data.to_string())
}

fn export_json(data: &str) -> Result<String, String> {
    let source = format!(
        "units(\"mm\")\nfan=box(64,48,32,at=(32,80,40))\n# sculta-ifc:begin v1\n# {data}\n# sculta-ifc:end\n"
    );
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "authored-fan-flow.ifc")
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
fn existing_fan_and_type_use_their_own_values_and_units() {
    let data = scene(
        property(
            "NominalAirFlowRate",
            atom("volumetric_flow_rate", 0.03125),
            json!("m3/s"),
        ),
        property(
            "NominalAirFlowRate",
            atom("volumetric_flow_rate", 28.125),
            json!("L/s"),
        ),
    );
    let wire = export(&data).expect("explicit authored fan properties");
    let metres = exact_id(&wire, "IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.)");
    let decimetres = exact_id(&wire, "IFCSIUNIT(*,.LENGTHUNIT.,.DECI.,.METRE.)");
    let seconds = exact_id(&wire, "IFCSIUNIT(*,.TIMEUNIT.,$,.SECOND.)");
    let metres_cubed = exact_id(&wire, &format!("IFCDERIVEDUNITELEMENT({metres},3)"));
    let decimetres_cubed = exact_id(&wire, &format!("IFCDERIVEDUNITELEMENT({decimetres},3)"));
    let second_inverse: Vec<_> = wire
        .lines()
        .filter_map(|row| row.split_once('='))
        .filter_map(|(id, rhs)| {
            (rhs == format!("IFCDERIVEDUNITELEMENT({seconds},-1);")).then_some(id)
        })
        .collect();
    assert_eq!(second_inverse.len(), 2);

    let m3_unit = exact_id(
        &wire,
        &format!(
            "IFCDERIVEDUNIT(({metres_cubed},{}),.VOLUMETRICFLOWRATEUNIT.",
            second_inverse[0]
        ),
    );
    let litre_unit = exact_id(
        &wire,
        &format!(
            "IFCDERIVEDUNIT(({decimetres_cubed},{}),.VOLUMETRICFLOWRATEUNIT.",
            second_inverse[1]
        ),
    );
    assert_ne!(m3_unit, litre_unit);
    assert!(wire.contains(&format!("IFCPROPERTYSINGLEVALUE('NominalAirFlowRate',$,IFCVOLUMETRICFLOWRATEMEASURE(0.03125),{m3_unit});")));
    assert!(wire.contains(&format!("IFCPROPERTYSINGLEVALUE('NominalAirFlowRate',$,IFCVOLUMETRICFLOWRATEMEASURE(28.125),{litre_unit});")));
    assert!(wire.contains(&format!("=IFCFANTYPE('{TYPE}',")));
    assert!(wire.contains(&format!("=IFCRELDEFINESBYTYPE('{TYPE_LINK}',")));
}

#[test]
fn absent_fields_and_existing_untyped_real_stay_unchanged() {
    let flow = property(
        "NominalAirFlowRate",
        atom("volumetric_flow_rate", 0.03125),
        Value::Null,
    );
    let absent = property("NominalAirFlowRate", Value::Null, Value::Null);
    let legacy = property("NominalAirFlowRate", atom("real", 29.5), Value::Null);
    let wire = export(&scene(flow, absent)).expect("optional flow fields");
    assert!(wire.contains(
        "IFCPROPERTYSINGLEVALUE('NominalAirFlowRate',$,IFCVOLUMETRICFLOWRATEMEASURE(0.03125),$);"
    ));
    assert!(wire.contains("IFCPROPERTYSINGLEVALUE('NominalAirFlowRate',$,$,$);"));
    assert!(!wire.contains(".VOLUMETRICFLOWRATEUNIT."));
    let mutable = scene(
        legacy,
        property("DifferentMember", atom("label", "kept"), Value::Null),
    );
    let wire = export(&mutable).expect("prior untyped fan route");
    assert!(wire.contains("IFCPROPERTYSINGLEVALUE('NominalAirFlowRate',$,IFCREAL(29.5),$);"));
    assert!(!wire.contains("IFCVOLUMETRICFLOWRATEMEASURE("));
}

#[test]
fn the_same_input_symbol_uses_distinct_measure_and_unit_roles() {
    let flow = atom("volumetric_flow_rate", 0.125);
    let mut data = scene(
        property("NominalAirFlowRate", flow.clone(), json!("m³/s")),
        property("NominalAirFlowRate", flow, json!("m^3/s")),
    );
    data["property_sets"][0]["properties"]
        .as_array_mut()
        .expect("occurrence properties")
        .push(property(
            "AuthoredMoistureControl",
            atom("moisture_diffusivity", 0.125),
            json!("m3/s"),
        ));
    let wire = export(&data).expect("separate same-dimension IFC roles");
    assert_eq!(wire.matches(".VOLUMETRICFLOWRATEUNIT.").count(), 1);
    assert_eq!(wire.matches(".MOISTUREDIFFUSIVITYUNIT.").count(), 1);
    let flow_rows: Vec<_> = wire
        .lines()
        .filter(|l| l.contains("IFCVOLUMETRICFLOWRATEMEASURE(0.125)"))
        .map(|l| l.rsplit(',').next().expect("value unit"))
        .collect();
    let moisture_row = wire
        .lines()
        .find(|l| l.contains("IFCMOISTUREDIFFUSIVITYMEASURE(0.125)"))
        .and_then(|l| l.rsplit(',').next())
        .expect("existing moisture unit");
    assert_eq!(flow_rows.len(), 2);
    assert_eq!(flow_rows[0], flow_rows[1]);
    assert_ne!(flow_rows[0], moisture_row);
}

#[test]
fn numeric_wrappers_in_validated_reusable_forms_select_the_same_unit() {
    let flow = atom("volumetric_flow_rate", 0.125);
    let mut data = scene(
        property("NominalAirFlowRate", flow.clone(), json!("m3/s")),
        property("AuthoredControl", atom("label", "preserved"), Value::Null),
    );
    let items = data["property_sets"][0]["properties"]
        .as_array_mut()
        .expect("property list");
    items.extend([
        json!({"kind":"list","name":"Authored Values","values":[flow],"unit":"m3/s"}),
        json!({"kind":"bounded","name":"Authored Bounds","lower":flow,"unit":"m3/s"}),
        json!({"kind":"table","name":"Authored Pairs","defining_values":[atom("integer",1)],
               "defined_values":[flow],"defined_unit":"m3/s"}),
        json!({"kind":"enumerated","name":"Authored Choices","values":[flow],
               "enumeration":{"name":"FixtureChoices","values":[flow],"unit":"m3/s"}}),
    ]);
    let wire = export(&data).expect("supported property containers retain their typed unit");
    assert_eq!(wire.matches(".VOLUMETRICFLOWRATEUNIT.").count(), 1);
    assert_eq!(
        wire.matches("IFCVOLUMETRICFLOWRATEMEASURE(0.125)").count(),
        6
    );
    assert!(wire.contains("=IFCPROPERTYLISTVALUE("));
    assert!(wire.contains("=IFCPROPERTYBOUNDEDVALUE("));
    assert!(wire.contains("=IFCPROPERTYTABLEVALUE("));
    assert!(wire.contains("=IFCPROPERTYENUMERATION("));
}

#[test]
fn incompatible_units_cannot_cast_either_authored_measure() {
    let legacy = property("NominalAirFlowRate", atom("real", 1.0), Value::Null);
    for (tag, unit, expected) in [
        ("volumetric_flow_rate", "Pa", "IFCVOLUMETRICFLOWRATEMEASURE"),
        ("volumetric_flow_rate", "m3", "IFCVOLUMETRICFLOWRATEMEASURE"),
        (
            "moisture_diffusivity",
            "L/s",
            "IFCMOISTUREDIFFUSIVITYMEASURE",
        ),
        ("real", "L/s", "IFCREAL"),
    ] {
        let p = property("NominalAirFlowRate", atom(tag, 1.0), json!(unit));
        let why = export(&scene(p, legacy.clone())).expect_err("wrong dimensions");
        assert!(
            why.contains("explicit unit does not match") && why.contains(expected),
            "{why}"
        );
    }
}

#[test]
fn decimal_reconciliation_preserves_exact_signed_and_large_authored_reals() {
    let data = scene(
        property(
            "NominalAirFlowRate",
            atom("volumetric_flow_rate", -0.03125),
            json!("m3/s"),
        ),
        property(
            "NominalAirFlowRate",
            atom("volumetric_flow_rate", 9_007_199_254_740_993_i64),
            Value::Null,
        ),
    );
    let json = data.to_string();
    let wire = export_json(&json).expect("authored real tokens remain unchanged");
    assert!(wire.contains("IFCVOLUMETRICFLOWRATEMEASURE(-0.03125)"));
    assert!(wire.contains("IFCVOLUMETRICFLOWRATEMEASURE(9007199254740993.0)"));
    let lossy = json.replace("-0.03125", "-0.0312500000000000000000001");
    assert_ne!(lossy, json);
    assert!(export_json(&lossy)
        .expect_err("lossy rounding is refused")
        .contains("authored decimal cannot be written without changing its value"));
}

#[test]
fn compiled_schema_and_discovery_fragment_expose_the_same_flow_authoring() {
    let source = sculta_ifc::model_data::model_data_schema();
    let schema: Value = serde_json::from_str(source).expect("compiled authoring schema");
    let fragment: Value = serde_json::from_str(include_str!("../schema/wide-properties-v1.json"))
        .expect("discovery authoring fragment");
    for key in ["widePropertyUnit", "widePropertyValue"] {
        assert_eq!(schema["$defs"][key], fragment["$defs"][key], "{key}");
    }
    assert!(schema["$defs"]["widePropertyUnit"]["enum"]
        .as_array()
        .expect("authoring unit enum")
        .contains(&json!("L/s")));
    assert!(schema["$defs"]["widePropertyValue"]["oneOf"]
        .as_array()
        .expect("authoring value variants")
        .iter()
        .any(|shape| shape["properties"]["type"]["const"] == "volumetric_flow_rate"));
}

#[test]
fn authored_litres_per_minute_share_decimetre_and_use_exact_minute() {
    let mut data = scene(
        property(
            "NominalAirFlowRate",
            atom("volumetric_flow_rate", 4.125),
            json!("L/min"),
        ),
        property(
            "NominalAirFlowRate",
            atom("volumetric_flow_rate", 28.125),
            json!("L/s"),
        ),
    );
    data["property_sets"][1]["properties"]
        .as_array_mut()
        .unwrap()
        .extend([
            property(
                "AuthoredPerMinuteAlias",
                atom("volumetric_flow_rate", -3.125),
                json!("l/min"),
            ),
            property("AuthoredDuration", atom("time", 2.5), json!("min")),
        ]);
    let wire = export(&data).expect("authored explicit litre and clock units");
    let decimetre = exact_id(&wire, "IFCSIUNIT(*,.LENGTHUNIT.,.DECI.,.METRE.)");
    let second = exact_id(&wire, "IFCSIUNIT(*,.TIMEUNIT.,$,.SECOND.)");
    let conversion = exact_id(
        &wire,
        &format!("IFCMEASUREWITHUNIT(IFCTIMEMEASURE(60.0),{second});"),
    );
    let minute_row = wire
        .lines()
        .find(|line| line.contains(",.TIMEUNIT.,'minute',"))
        .unwrap();
    assert!(minute_row.ends_with(&format!(",{conversion});")));
    let minute = minute_row.split_once('=').unwrap().0;
    assert_eq!(wire.matches(",.TIMEUNIT.,'minute',").count(), 1);

    let from_time = |base: &str| {
        let exponent = exact_id(&wire, &format!("IFCDERIVEDUNITELEMENT({base},-1);"));
        wire.lines()
            .find_map(|line| {
                let (id, fields) = line.split_once('=')?;
                let fields = fields.strip_prefix("IFCDERIVEDUNIT((")?;
                let (elements, _) = fields.split_once("),.VOLUMETRICFLOWRATEUNIT.")?;
                let (vol, clock) = elements.split_once(',')?;
                if clock != exponent {
                    return None;
                }
                assert!(wire.contains(&format!("{vol}=IFCDERIVEDUNITELEMENT({decimetre},3);")));
                Some(id)
            })
            .expect("volumetric unit with the exact named time factor")
    };
    let per_minute = from_time(minute);
    let per_second = from_time(second);
    assert_ne!(per_minute, per_second);
    assert_eq!(wire.matches(".VOLUMETRICFLOWRATEUNIT.").count(), 2);
    for (name, value, unit) in [
        ("NominalAirFlowRate", "4.125", per_minute),
        ("AuthoredPerMinuteAlias", "-3.125", per_minute),
        ("NominalAirFlowRate", "28.125", per_second),
    ] {
        assert!(wire.contains(&format!(
            "IFCPROPERTYSINGLEVALUE('{name}',$,IFCVOLUMETRICFLOWRATEMEASURE({value}),{unit});"
        )));
    }
    assert!(wire.contains(&format!(
        "IFCPROPERTYSINGLEVALUE('AuthoredDuration',$,IFCTIMEMEASURE(2.5),{minute});"
    )));
    let assignment = wire
        .lines()
        .find(|row| row.contains("=IFCUNITASSIGNMENT("))
        .unwrap();
    for unit in [minute, per_minute, per_second] {
        assert!(!assignment.split(['(', ')', ',']).any(|field| field == unit));
    }
}

#[test]
fn per_minute_override_does_not_coerce_other_measures_or_round_volumetric_values() {
    let untyped = property("NominalAirFlowRate", atom("real", 1.25), Value::Null);
    for (tag, expected) in [
        ("pressure", "IFCPRESSUREMEASURE"),
        ("moisture_diffusivity", "IFCMOISTUREDIFFUSIVITYMEASURE"),
        ("real", "IFCREAL"),
        ("rotational_frequency", "IFCROTATIONALFREQUENCYMEASURE"),
    ] {
        let probe = property("Authored", atom(tag, 4.125), json!("L/min"));
        let why = export(&scene(probe, untyped.clone())).unwrap_err();
        assert!(
            why.contains("explicit unit does not match") && why.contains(expected),
            "{why}"
        );
    }
    let wrong_spelling = property(
        "Authored",
        atom("volumetric_flow_rate", 4.125),
        json!("L/MIN"),
    );
    let why = export(&scene(wrong_spelling, untyped.clone())).unwrap_err();
    assert!(
        why.contains("unknown variant") && why.contains("L/MIN"),
        "{why}"
    );
    let data = scene(
        property(
            "NominalAirFlowRate",
            atom("volumetric_flow_rate", 9_007_199_254_740_993_i64),
            json!("L/min"),
        ),
        property(
            "NominalAirFlowRate",
            atom("volumetric_flow_rate", 4.125),
            Value::Null,
        ),
    );
    let json = data.to_string();
    let wire = export_json(&json).unwrap();
    assert!(wire.contains("IFCVOLUMETRICFLOWRATEMEASURE(9007199254740993.0)"));
    assert!(wire.contains("IFCVOLUMETRICFLOWRATEMEASURE(4.125),$);"));
    let lossy = json.replace("9007199254740993", "4.12500000000000000000001");
    let why = export_json(&lossy).unwrap_err();
    assert!(
        why.contains("authored decimal cannot be written without changing its value"),
        "{why}"
    );
}

#[test]
fn compiled_and_fragment_units_allow_only_the_two_explicit_minute_spellings() {
    let compiled: Value =
        serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let fragment: Value =
        serde_json::from_str(include_str!("../schema/wide-properties-v1.json")).unwrap();
    let path = |root: &Value| {
        root["$defs"]["widePropertyUnit"]["enum"]
            .as_array()
            .unwrap()
            .clone()
    };
    let a = path(&compiled);
    assert_eq!(a, path(&fragment));
    for unit in ["L/min", "l/min", "L/s", "m3/h", "m3/s"] {
        assert_eq!(a.iter().filter(|value| **value == json!(unit)).count(), 1);
    }
    assert!(!a.contains(&json!("L/MIN")));
}
