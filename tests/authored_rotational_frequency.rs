use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FAN: &str = "0Z00000000000000000001";
const PUMP: &str = "0Z00000000000000000002";
const FAN_TYPE: &str = "0Z00000000000000000005";
const PUMP_TYPE: &str = "0Z00000000000000000006";

fn property(kind: &str, value: Value, unit: Value) -> Value {
    json!({
        "kind":"single","name":"NominalRotationSpeed",
        "value":{"type":kind,"value":value},"unit":unit
    })
}

fn model() -> Value {
    json!({
        "objects":[
            {"id":FAN,"ifc_class":"IfcFan","select":{"kind":"part","name":"fan"}},
            {"id":PUMP,"ifc_class":"IfcPump","select":{"kind":"part","name":"pump"}}
        ],
        "types":[
            {"id":FAN_TYPE,"ifc_class":"IfcFanType","name":"Fan type","predefined_type":"PROPELLORAXIAL",
             "occurrence_ids":[FAN],"relationship_id":"0Z00000000000000000007"},
            {"id":PUMP_TYPE,"ifc_class":"IfcPumpType","name":"Pump type","predefined_type":"CIRCULATOR",
             "occurrence_ids":[PUMP],"relationship_id":"0Z00000000000000000008"}
        ],
        "property_sets":[
            {"id":"0Z00000000000000000031","relationship_id":"0Z00000000000000000035",
             "name":"Pset_FanTypeCommon","object_ids":[FAN],
             "properties":[property("rotational_frequency",json!(-43.75),json!("rev/s"))]},
            {"id":"0Z00000000000000000032","name":"Pset_FanTypeCommon","object_ids":[FAN_TYPE],
             "properties":[property("rotational_frequency",json!(0),Value::Null)]},
            {"id":"0Z00000000000000000033","relationship_id":"0Z00000000000000000036",
             "name":"Pset_PumpTypeCommon","object_ids":[PUMP],
             "properties":[property("rotational_frequency",json!(28.125),Value::Null)]},
            {"id":"0Z00000000000000000034","name":"Pset_PumpTypeCommon","object_ids":[PUMP_TYPE],
             "properties":[property("rotational_frequency",json!(36.375),json!("rev/s"))]}
        ]
    })
}

fn export_json(json: &str) -> Result<String, String> {
    let source = format!(
        "units(\"mm\")\nfan=box(64,48,32,at=(32,80,40))\npump=box(48,64,32,at=(160,120,56))\n# sculta-ifc:begin v1\n# {json}\n# sculta-ifc:end\n"
    );
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "authored-rotational-frequency.ifc")
        .map(|wire| String::from_utf8(wire).expect("IFC writer UTF-8 output"))
        .map_err(|why| why.to_string())
}

fn row<'a>(wire: &'a str, token: &str) -> &'a str {
    let mut rows = wire.lines().filter(|l| l.contains(token));
    let found = rows.next().expect("expected authored IFC row");
    assert!(rows.next().is_none(), "duplicated {token}");
    found
}

fn step_id(line: &str) -> &str {
    line.split('=').next().expect("STEP id")
}

#[test]
fn signed_and_zero_speed_preserves_optional_unit_roles() {
    let wire = export_json(&model().to_string()).expect("authored speeds");
    let unit = row(&wire, ".ROTATIONALFREQUENCYUNIT.");
    let second = step_id(row(&wire, ".TIMEUNIT.,$,.SECOND."));
    let factor = step_id(row(&wire, &format!("=IFCDERIVEDUNITELEMENT({second},-1);")));
    assert!(unit.contains(&format!("(({factor}),.ROTATIONALFREQUENCYUNIT.")));
    for (number, unit_ref) in [
        ("-43.75", step_id(unit)),
        ("0.0", "$"),
        ("28.125", "$"),
        ("36.375", step_id(unit)),
    ] {
        let p = row(&wire, &format!("IFCROTATIONALFREQUENCYMEASURE({number})"));
        assert!(p.ends_with(&format!(",{unit_ref});")), "{p}");
    }
    let project_units = row(&wire, "=IFCUNITASSIGNMENT(");
    assert!(!project_units
        .split(['(', ')', ','])
        .any(|field| field == step_id(unit)));
}

#[test]
fn authored_prototypes_and_occurrences_keep_their_own_properties() {
    let wire = export_json(&model().to_string()).expect("authored speeds");
    for (owner, set_id, assignment_id, class) in [
        (FAN, "31", Some("35"), "IFCFAN"),
        (FAN_TYPE, "32", None, "IFCFANTYPE"),
        (PUMP, "33", Some("36"), "IFCPUMP"),
        (PUMP_TYPE, "34", None, "IFCPUMPTYPE"),
    ] {
        let root = row(&wire, &format!("={class}('{owner}',"));
        let set = row(
            &wire,
            &format!("=IFCPROPERTYSET('0Z000000000000000000{set_id}',"),
        );
        let set_ref = step_id(set);
        if let Some(id) = assignment_id {
            let assignment = row(
                &wire,
                &format!("=IFCRELDEFINESBYPROPERTIES('0Z000000000000000000{id}',"),
            );
            assert!(assignment.ends_with(&format!(",({}),{set_ref});", step_id(root))));
        } else {
            assert!(root.contains(&format!("({set_ref})")));
        }
    }
}

#[test]
fn existing_real_keeps_its_wrapper_and_omission_creates_nothing() {
    let mut data = model();
    data["property_sets"] = json!([{
        "id":"0Z00000000000000000031","relationship_id":"0Z00000000000000000035",
        "name":"Pset_FanTypeCommon","object_ids":[FAN],
        "properties":[property("real",json!(43.75),Value::Null)]
    }]);
    let wire = export_json(&data.to_string()).expect("old generic real stays supported");
    assert!(row(&wire, "IFCREAL(43.75)").ends_with(",$);"));
    assert!(!wire.contains("IFCROTATIONALFREQUENCYMEASURE"));
    assert!(!wire.contains(".ROTATIONALFREQUENCYUNIT."));
    data["property_sets"] = json!([]);
    let wire = export_json(&data.to_string()).expect("omitted property sets");
    assert!(!wire.contains("NominalRotationSpeed"));
}

#[test]
fn wrong_unit_cannot_convert_or_cast_either_value() {
    for (kind, unit, token) in [
        ("rotational_frequency", "s", "IFCROTATIONALFREQUENCYMEASURE"),
        (
            "rotational_frequency",
            "rad",
            "IFCROTATIONALFREQUENCYMEASURE",
        ),
        (
            "rotational_frequency",
            "kg/s",
            "IFCROTATIONALFREQUENCYMEASURE",
        ),
        ("real", "rev/s", "IFCREAL"),
        (
            "volumetric_flow_rate",
            "rev/s",
            "IFCVOLUMETRICFLOWRATEMEASURE",
        ),
    ] {
        let mut data = model();
        data["property_sets"][0]["properties"][0] = property(kind, json!(37.125), json!(unit));
        let err = export_json(&data.to_string()).expect_err("wrong explicit unit");
        assert!(
            err.contains("explicit unit does not match") && err.contains(token),
            "{err}"
        );
    }
}

#[test]
fn large_integer_never_rounds_and_unrepresentable_decimal_fails() {
    let base = model().to_string();
    let exact = base.replace("-43.75", "9007199254740993");
    assert!(export_json(&exact)
        .expect("exact integer lexical output")
        .contains("IFCROTATIONALFREQUENCYMEASURE(9007199254740993.0)"));
    let lossy = base.replace("-43.75", "0.123456789123456789");
    let reason = export_json(&lossy).expect_err("reject silent numerical change");
    assert!(reason.contains("without changing its value"), "{reason}");
}

#[test]
fn compiled_and_fragment_schema_agree_on_new_explicit_measure_and_unit() {
    let complete: Value =
        serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let fragment: Value =
        serde_json::from_str(include_str!("../schema/wide-properties-v1.json")).unwrap();
    for doc in [complete, fragment] {
        let defs = &doc["$defs"];
        assert!(defs["widePropertyUnit"]["enum"]
            .as_array()
            .unwrap()
            .contains(&json!("rev/s")));
        let domain = defs["widePropertyValue"]["oneOf"].as_array().unwrap();
        let kind = domain
            .iter()
            .find(|row| row["properties"]["type"]["const"] == "rotational_frequency")
            .unwrap();
        assert_eq!(kind["properties"]["value"]["type"], "number");
    }
}

#[test]
fn authored_rotation_per_minute_reuses_minute_without_converting_values() {
    let mut data = model();
    data["property_sets"][0]["properties"][0] =
        property("rotational_frequency", json!(-37.125), json!("rpm"));
    data["property_sets"][2]["properties"][0]["unit"] = json!("rev/s");
    data["property_sets"][3]["properties"][0] =
        property("rotational_frequency", json!(1475.125), json!("rev/min"));
    data["property_sets"].as_array_mut().unwrap().push(json!({
        "id":"0Z00000000000000000037",
        "name":"AuthoredDurationControl","object_ids":[PUMP_TYPE],
        "properties":[{"kind":"single","name":"Duration",
            "value":{"type":"time","value":2.5},"unit":"min"}]
    }));
    let wire = export_json(&data.to_string()).expect("explicit rpm and rev/s metadata");
    let minute_line = row(&wire, "'minute'");
    let minute = step_id(minute_line);
    let second = step_id(row(&wire, ".TIMEUNIT.,$,.SECOND."));
    let factor_line = row(&wire, "IFCTIMEMEASURE(60.0)");
    assert!(factor_line.ends_with(&format!(",{second});")));
    assert!(minute_line.ends_with(&format!(",{});", step_id(factor_line))));
    let per_minute = step_id(row(&wire, &format!("=IFCDERIVEDUNITELEMENT({minute},-1);")));
    let rpm = step_id(row(
        &wire,
        &format!("=IFCDERIVEDUNIT(({per_minute}),.ROTATIONALFREQUENCYUNIT."),
    ));
    let per_second = step_id(row(&wire, &format!("=IFCDERIVEDUNITELEMENT({second},-1);")));
    let rps = step_id(row(
        &wire,
        &format!("=IFCDERIVEDUNIT(({per_second}),.ROTATIONALFREQUENCYUNIT."),
    ));
    assert_ne!(rpm, rps);
    assert_eq!(wire.matches(".ROTATIONALFREQUENCYUNIT.").count(), 2);
    for (number, unit) in [
        ("-37.125", rpm),
        ("1475.125", rpm),
        ("28.125", rps),
        ("0.0", "$"),
    ] {
        let line = row(&wire, &format!("IFCROTATIONALFREQUENCYMEASURE({number})"));
        assert!(line.ends_with(&format!(",{unit});")), "{line}");
    }
    assert!(row(&wire, "IFCTIMEMEASURE(2.5)").ends_with(&format!(",{minute});")));
    let project = row(&wire, "=IFCUNITASSIGNMENT(");
    for unit in [minute, rpm, rps] {
        assert!(!project.split(['(', ')', ',']).any(|field| field == unit));
    }
}

#[test]
fn rpm_requires_the_existing_rotational_measure_and_preserves_exact_input() {
    for (kind, unit) in [
        ("frequency", "rpm"),
        ("real", "rev/min"),
        ("rotational_frequency", "Hz"),
    ] {
        let mut data = model();
        data["property_sets"][0]["properties"][0] = property(kind, json!(12.5), json!(unit));
        let why = export_json(&data.to_string()).unwrap_err();
        assert!(why.contains("explicit unit does not match"), "{why}");
    }
    let mut data = model();
    data["property_sets"][0]["properties"][0] =
        property("rotational_frequency", json!(-37.125), json!("rpm"));
    let exact = data.to_string().replace("-37.125", "9007199254740993");
    assert!(export_json(&exact)
        .expect("integer token is preserved with the rpm unit")
        .contains("IFCROTATIONALFREQUENCYMEASURE(9007199254740993.0)"));
    let lossy = data.to_string().replace("-37.125", "0.123456789123456789");
    let why = export_json(&lossy).unwrap_err();
    assert!(why.contains("without changing its value"), "{why}");
}

#[test]
fn both_unit_schemas_keep_rev_per_second_and_accept_two_minute_spellings() {
    for schema in [
        sculta_ifc::model_data::model_data_schema(),
        include_str!("../schema/wide-properties-v1.json"),
    ] {
        let doc: Value = serde_json::from_str(schema).unwrap();
        let options = doc["$defs"]["widePropertyUnit"]["enum"].as_array().unwrap();
        for spelling in ["rev/s", "rev/min", "rpm", "Hz", "min"] {
            assert!(options.contains(&json!(spelling)), "{spelling}");
        }
        assert!(!options.contains(&json!("RPM")));
    }
}
