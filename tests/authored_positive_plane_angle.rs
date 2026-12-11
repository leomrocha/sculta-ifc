use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const BEND: &str = "0B15100000000000000002";
const TYPE: &str = "0B15100000000000000008";
const TYPE_REL: &str = "0B15100000000000000009";
const OVERLAY: &str = "0B15100000000000000019";
const OVERLAY_REL: &str = "0B15100000000000000020";
const TYPE_SET: &str = "0B15100000000000000021";

fn value(kind: &str, value: Value) -> Value {
    json!({ "type": kind, "value": value })
}

fn property(name: &str, value: Option<Value>, unit: Option<Value>) -> Value {
    let mut p = json!({ "kind": "single", "name": name });
    if let Some(value) = value {
        p["value"] = value;
    }
    if let Some(unit) = unit {
        p["unit"] = unit;
    }
    p
}

fn positive(name: &str, v: Value, unit: Option<Value>) -> Value {
    property(name, Some(value("positive_plane_angle", v)), unit)
}

fn model(properties: Vec<Value>) -> Value {
    json!({
        "objects":[{"id":BEND,"ifc_class":"IfcDuctFitting","select":{"kind":"part","name":"bend"}}],
        "types":[{"id":TYPE,"ifc_class":"IfcDuctFittingType","name":"Authored ventilation bend",
                  "predefined_type":"BEND","occurrence_ids":[BEND],"relationship_id":TYPE_REL}],
        "property_sets":[{"id":OVERLAY,"relationship_id":OVERLAY_REL,"name":"Pset_FittingBend",
                          "object_ids":[BEND],"properties":properties}]
    })
}

fn model_with_controls(properties: Vec<Value>) -> Value {
    let mut data = model(properties);
    data["property_sets"][0]["name"] = json!("AuthoredAngleControls");
    data
}

fn export(text: &str) -> Result<String, String> {
    let src = format!(
        "units(\"mm\")\nbend = box(55, 53, 41)\n# sculta-ifc:begin v1\n# {text}\n# sculta-ifc:end\n"
    );
    let model = parse_model_data(&src).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &src).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "authored-fitting-bend.ifc")
        .map(|wire| String::from_utf8(wire).unwrap())
        .map_err(|why| why.to_string())
}

fn row<'a>(wire: &'a str, token: &str) -> &'a str {
    let mut lines = wire.lines().filter(|line| line.contains(token));
    let found = lines.next().unwrap_or_else(|| panic!("missing {token}"));
    assert!(lines.next().is_none(), "{token}");
    found
}

fn id(line: &str) -> &str {
    line.split_once('=').unwrap().0
}

#[test]
fn emits_explicit_positive_plane_angles_without_converting_the_nominals() {
    let wire = export(
        &model_with_controls(vec![
            positive("BendAngle", json!(44.125), Some(json!("deg"))),
            positive(
                "PositiveRadianControl",
                json!(0.78515625),
                Some(json!("rad")),
            ),
            property(
                "SignedExisting",
                Some(value("plane_angle", json!(-17.5))),
                Some(json!("deg")),
            ),
            property(
                "ZeroExisting",
                Some(value("plane_angle", json!(0))),
                Some(json!("rad")),
            ),
        ])
        .to_string(),
    )
    .unwrap();
    let rad = id(row(&wire, "=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);"));
    let deg = id(row(&wire, ",.PLANEANGLEUNIT.,'degree',"));
    for (name, measure, unit) in [
        ("BendAngle", "IFCPOSITIVEPLANEANGLEMEASURE(44.125)", deg),
        (
            "PositiveRadianControl",
            "IFCPOSITIVEPLANEANGLEMEASURE(0.78515625)",
            rad,
        ),
        ("SignedExisting", "IFCPLANEANGLEMEASURE(-17.5)", deg),
        ("ZeroExisting", "IFCPLANEANGLEMEASURE(0.0)", rad),
    ] {
        assert!(row(&wire, &format!("=IFCPROPERTYSINGLEVALUE('{name}'"))
            .ends_with(&format!(",$,{measure},{unit});")));
    }
    assert!(row(&wire, "=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(").ends_with(&format!(",{rad});")));
    assert!(!row(&wire, "=IFCUNITASSIGNMENT(")
        .split(['(', ')', ','])
        .any(|token| token == rad || token == deg));
}

#[test]
fn explicit_type_and_occurrence_properties_remain_separate() {
    let mut data = model(vec![positive(
        "BendAngle",
        json!(44.125),
        Some(json!("deg")),
    )]);
    data["property_sets"].as_array_mut().unwrap().push(json!({
        "id":TYPE_SET,"name":"Pset_FittingBend","object_ids":[TYPE],
        "properties":[positive("BendAngle", json!(39.75), Some(json!("deg")))]
    }));
    let wire = export(&data.to_string()).unwrap();
    let a = row(&wire, &format!("=IFCPROPERTYSET('{OVERLAY}'"));
    let b = row(&wire, &format!("=IFCPROPERTYSET('{TYPE_SET}'"));
    let fitting = id(row(&wire, &format!("=IFCDUCTFITTING('{BEND}'")));
    let typ = row(&wire, &format!("=IFCDUCTFITTINGTYPE('{TYPE}'"));
    assert!(typ.contains(&format!("({})", id(b))));
    assert!(row(&wire, &format!("=IFCRELDEFINESBYTYPE('{TYPE_REL}'"))
        .ends_with(&format!(",({fitting}),{});", id(typ))));
    assert!(row(
        &wire,
        &format!("=IFCRELDEFINESBYPROPERTIES('{OVERLAY_REL}'")
    )
    .ends_with(&format!(",({fitting}),{});", id(a))));
    for (set, nominal) in [(a, 44.125), (b, 39.75)] {
        let v = row(&wire, &format!("IFCPOSITIVEPLANEANGLEMEASURE({nominal})"));
        assert!(set.ends_with(&format!("({}));", id(v))));
    }
    assert_eq!(wire.matches(",.PLANEANGLEUNIT.,'degree',").count(), 1);
}

#[test]
fn missing_unit_or_value_remains_unset() {
    for optional in [None, Some(Value::Null)] {
        let wire = export(
            &model_with_controls(vec![
                positive("BendAngle", json!(0.78515625), optional.clone()),
                property("AbsentValue", optional, None),
            ])
            .to_string(),
        )
        .unwrap();
        assert!(row(&wire, "=IFCPROPERTYSINGLEVALUE('BendAngle'")
            .ends_with(",$,IFCPOSITIVEPLANEANGLEMEASURE(0.78515625),$);"));
        assert!(row(&wire, "=IFCPROPERTYSINGLEVALUE('AbsentValue'").ends_with(",$,$,$);"));
        assert!(!wire.contains(".PLANEANGLEUNIT."));
    }
}

#[test]
fn authored_numbers_stay_exact_without_an_upper_angle_range() {
    let input = model_with_controls(vec![
        positive("BendAngle", json!(0.78515625), None),
        positive("AboveOneTurn", json!(380.125), Some(json!("deg"))),
        positive("WideInteger", json!(9_007_199_254_740_993_u64), None),
    ])
    .to_string();
    let exact = input.replace("0.78515625", "0.785156250000000000000");
    let out = export(&exact).unwrap();
    for token in ["0.78515625", "380.125", "9007199254740993.0"] {
        assert!(out.contains(&format!("IFCPOSITIVEPLANEANGLEMEASURE({token})")));
    }
    let lossy = input.replace("0.78515625", "0.785156250000000000001");
    let msg = export(&lossy).unwrap_err();
    assert!(
        msg.contains(".value") && msg.contains("without changing its value"),
        "{msg}"
    );
}

#[test]
fn checks_released_wr1_only_for_the_explicit_positive_plane_angle() {
    for invalid in [json!(-0.125), json!(0), json!(-0.0)] {
        let msg =
            export(&model(vec![positive("BendAngle", invalid, None)]).to_string()).unwrap_err();
        assert!(msg.contains("IfcPositivePlaneAngleMeasure.WR1"), "{msg}");
    }
    let msg =
        export(&model(vec![positive("BendAngle", json!(0.125), Some(json!("m")))]).to_string())
            .unwrap_err();
    assert!(
        msg.contains("explicit unit does not match IFCPOSITIVEPLANEANGLEMEASURE"),
        "{msg}"
    );
    let old = export(
        &model_with_controls(vec![property(
            "SignedControl",
            Some(value("plane_angle", json!(-0.5))),
            None,
        )])
        .to_string(),
    )
    .unwrap();
    assert!(row(&old, "=IFCPROPERTYSINGLEVALUE('SignedControl'")
        .ends_with(",$,IFCPLANEANGLEMEASURE(-0.5),$);"));
}

#[test]
fn exposes_the_distinct_measure_and_its_released_numeric_domain() {
    let compiled = sculta_ifc::model_data::model_data_schema();
    for text in [compiled, include_str!("../schema/wide-properties-v1.json")] {
        let d: Value = serde_json::from_str(text).unwrap();
        let defs = &d["$defs"];
        let units = defs["widePropertyUnit"]["enum"].as_array().unwrap();
        for token in ["rad", "deg"] {
            assert_eq!(units.iter().filter(|u| *u == token).count(), 1);
        }
        let vals = defs["widePropertyValue"]["oneOf"].as_array().unwrap();
        for (name, domain) in [
            ("plane_angle", json!({"type":"number"})),
            (
                "positive_plane_angle",
                json!({"type":"number","exclusiveMinimum":0}),
            ),
        ] {
            let selected: Vec<_> = vals
                .iter()
                .filter(|v| v["properties"]["type"]["const"] == name)
                .collect();
            assert_eq!(selected.len(), 1);
            assert_eq!(selected[0]["properties"]["value"], domain);
        }
    }
}
