use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const DAMPER: &str = "0B14300000000000000001";
const TYPE: &str = "0B14300000000000000014";
const PSET: &str = "0B14300000000000000010";
const REL: &str = "0B14300000000000000011";
const TYPE_SET: &str = "0B14300000000000000015";

fn wrapped(kind: &str, values: &[f64]) -> Vec<Value> {
    values
        .iter()
        .map(|v| json!({"type":kind,"value":v}))
        .collect()
}

fn table(kind: &str, unit: Option<Value>, flow: &[f64], sounds: &[f64]) -> Value {
    let mut data = json!({
        "kind":"table",
        "name":"RegeneratedSoundCurve",
        "defining_values":wrapped("volumetric_flow_rate",flow),
        "defined_values":wrapped(kind,sounds),
        "defining_unit":"m3/s"
    });
    if let Some(unit) = unit {
        data["defined_unit"] = unit;
    }
    data
}

fn fixture(property: Value) -> Value {
    json!({
        "objects":[{"id":DAMPER,"ifc_class":"IfcDamper","predefined_type":"CONTROLDAMPER",
                    "select":{"kind":"part","name":"damper"}}],
        "property_sets":[{"id":PSET,"relationship_id":REL,"name":"Pset_DamperTypeCommon",
                          "object_ids":[DAMPER],"properties":[property]}]
    })
}

fn export(data: &str) -> Result<String, String> {
    let source = format!(
        "units(\"mm\")\ndamper = box(140, 90, 80)\n# sculta-ifc:begin v1\n# {data}\n# sculta-ifc:end\n"
    );
    let model = parse_model_data(&source).map_err(|e| e.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|e| e.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "authored-sound-pressure.ifc")
        .map(|wire| String::from_utf8(wire).expect("IFC STEP text"))
        .map_err(|e| e.to_string())
}

fn rows<'a>(wire: &'a str, token: &'a str) -> impl Iterator<Item = &'a str> {
    wire.lines().filter(move |row| row.contains(token))
}

fn row<'a>(wire: &'a str, token: &str) -> &'a str {
    let mut matches = wire.lines().filter(|row| row.contains(token));
    let line = matches.next().expect("authored STEP record");
    assert!(matches.next().is_none(), "{token}");
    line
}

fn id(line: &str) -> &str {
    line.split_once('=').expect("STEP assignment").0
}

#[test]
fn explicit_sound_pressure_table_has_distinct_unit_and_keeps_row_order() {
    let mut model = fixture(table(
        "sound_pressure",
        Some(json!("Pa")),
        &[0.25, 0.125, 0.5],
        &[0.03125, 0.015625, 0.046875],
    ));
    model["property_sets"][0]["properties"]
        .as_array_mut()
        .unwrap()
        .push(json!({"kind":"single","name":"OrdinaryPressure",
            "value":{"type":"pressure","value":0.03125},"unit":"Pa"}));
    let out = export(&model.to_string()).unwrap();
    let sound = row(&out, ".SOUNDPRESSUREUNIT.");
    let (elements, _) = sound.split_once("((").unwrap().1.split_once("),.").unwrap();
    let (force, area) = elements.split_once(',').unwrap();
    let n = id(row(&out, "=IFCSIUNIT(*,.FORCEUNIT.,$,.NEWTON.);"));
    assert!(row(&out, &format!("{force}=IFCDERIVEDUNITELEMENT(")).ends_with(&format!("({n},1);")));
    let area_line = row(&out, &format!("{area}=IFCDERIVEDUNITELEMENT("));
    let metre = area_line
        .split_once('(')
        .unwrap()
        .1
        .split_once(',')
        .unwrap()
        .0;
    assert!(area_line.ends_with(",-2);"));
    assert!(row(&out, &format!("{metre}=IFCSIUNIT(")).ends_with("(*,.LENGTHUNIT.,$,.METRE.);"));
    let ordinary = id(row(&out, "=IFCSIUNIT(*,.PRESSUREUNIT.,$,.PASCAL.);"));
    assert_ne!(id(sound), ordinary);
    assert!(row(&out, "=IFCPROPERTYSINGLEVALUE('OrdinaryPressure'")
        .ends_with(&format!(",IFCPRESSUREMEASURE(0.03125),{ordinary});")));
    let flow = id(row(&out, ".VOLUMETRICFLOWRATEUNIT."));
    let table = row(&out, "=IFCPROPERTYTABLEVALUE('RegeneratedSoundCurve'");
    assert!(table.ends_with(&format!(
        "$,(IFCVOLUMETRICFLOWRATEMEASURE(0.25),IFCVOLUMETRICFLOWRATEMEASURE(0.125),IFCVOLUMETRICFLOWRATEMEASURE(0.5)),(IFCSOUNDPRESSUREMEASURE(0.03125),IFCSOUNDPRESSUREMEASURE(0.015625),IFCSOUNDPRESSUREMEASURE(0.046875)),$,{},{},$);",
        flow, id(sound)
    )), "{table}");
    assert!(!row(&out, "=IFCUNITASSIGNMENT(")
        .split(['(', ')', ','])
        .any(|token| token == id(sound)));
}

#[test]
fn needs_neither_defined_unit_nor_named_template() {
    for unit in [None, Some(Value::Null)] {
        let mut prop = table("sound_pressure", unit, &[0.125], &[0.03125]);
        prop["name"] = json!("ArbitraryAuthoredSound");
        let mut model = fixture(prop);
        model["property_sets"][0]["name"] = json!("AuthorDefinedSoundData");
        let out = export(&model.to_string()).unwrap();
        let row = row(&out, "=IFCPROPERTYTABLEVALUE('ArbitraryAuthoredSound'");
        assert!(row.contains("(IFCSOUNDPRESSUREMEASURE(0.03125))"));
        assert!(row.ends_with(",$,$);"));
        assert!(!out.contains(".SOUNDPRESSUREUNIT."));
    }
    for (kind, unit, token) in [
        ("pressure", Some(json!("Pa")), "IFCPRESSUREMEASURE"),
        ("real", None, "IFCREAL"),
    ] {
        let out = export(&fixture(table(kind, unit, &[0.125], &[0.03125])).to_string()).unwrap();
        assert!(row(&out, "=IFCPROPERTYTABLEVALUE(").contains(&format!("{token}(0.03125)")));
        assert!(!out.contains("SOUNDPRESSURE"));
    }
}

#[test]
fn occurrence_and_type_keep_their_distinct_authored_tables() {
    let mut model = fixture(table(
        "sound_pressure",
        Some(json!("Pa")),
        &[0.25],
        &[0.03125],
    ));
    model["objects"][0]
        .as_object_mut()
        .unwrap()
        .remove("predefined_type");
    model["types"] = json!([{"id":TYPE,"ifc_class":"IfcDamperType","name":"Authored damper type",
                             "predefined_type":"CONTROLDAMPER","occurrence_ids":[DAMPER]}]);
    model["property_sets"].as_array_mut().unwrap().push(json!({
        "id":TYPE_SET,"name":"Pset_DamperTypeCommon","object_ids":[TYPE],
        "properties":[table("sound_pressure",Some(json!("Pa")),&[0.4375],&[0.078125])]
    }));
    let wire = export(&model.to_string()).unwrap();
    let occ = row(&wire, &format!("=IFCPROPERTYSET('{PSET}'"));
    let typ = row(&wire, &format!("=IFCPROPERTYSET('{TYPE_SET}'"));
    let own = row(&wire, &format!("=IFCRELDEFINESBYPROPERTIES('{REL}'"));
    let typed = row(&wire, &format!("=IFCDAMPERTYPE('{TYPE}'"));
    assert!(own.ends_with(&format!(",{});", id(occ))));
    assert!(typed.contains(&format!("({})", id(typ))));
    assert!(!typed.contains(&format!("({})", id(occ))));
    let occupied = row(&wire, "IFCSOUNDPRESSUREMEASURE(0.03125)");
    let reusable = row(&wire, "IFCSOUNDPRESSUREMEASURE(0.078125)");
    assert!(occ.ends_with(&format!("({}));", id(occupied))));
    assert!(typ.ends_with(&format!("({}));", id(reusable))));
    assert_eq!(rows(&wire, ".SOUNDPRESSUREUNIT.").count(), 1);
}

#[test]
fn zero_needs_no_special_rule_and_decimal_loss_is_rejected() {
    let model = fixture(table(
        "sound_pressure",
        Some(json!("Pa")),
        &[0.25],
        &[0.03125],
    ));
    let text = model.to_string();
    let zero = text.replace("0.03125", "0");
    assert!(export(&zero)
        .unwrap()
        .contains("IFCSOUNDPRESSUREMEASURE(0.0)"));
    let lossy = text.replace("0.03125", "0.031250000000000000001");
    let reason = export(&lossy).unwrap_err();
    assert!(
        reason.contains("defined_values[0].value") && reason.contains("without changing its value")
    );
}

#[test]
fn mismatched_units_and_invalid_table_are_not_coerced() {
    for (unit, expected) in [
        ("Hz", "explicit unit does not match IFCSOUNDPRESSUREMEASURE"),
        ("dB", "unknown variant"),
    ] {
        let model = fixture(table(
            "sound_pressure",
            Some(json!(unit)),
            &[0.125],
            &[0.03125],
        ));
        let error = export(&model.to_string()).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
    let mut model = fixture(table(
        "sound_pressure",
        Some(json!("Pa")),
        &[0.25, 0.125],
        &[0.03125, 0.015625],
    ));
    let table = &mut model["property_sets"][0]["properties"][0];
    table["defined_values"][1]["type"] = json!("pressure");
    let error = export(&model.to_string()).unwrap_err();
    assert!(
        error.contains("IfcPropertyTableValue.WR23") && error.contains("defined_values[1]"),
        "{error}"
    );
}

#[test]
fn seeded_positive_table_magnitudes_keep_order_and_are_never_recomputed() {
    let mut state: u32 = 0x143;
    for length in [3_usize, 6, 8] {
        let mut flow = Vec::new();
        let mut sounds = Vec::new();
        for i in 0..length {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            flow.push((1.0 + (length - i) as f64) / 8.0);
            sounds.push((1.0 + (((state >> 26) % 63) as f64)) / 64.0);
        }
        let wire =
            export(&fixture(table("sound_pressure", None, &flow, &sounds)).to_string()).unwrap();
        let ordered = sounds
            .iter()
            .map(|n| format!("IFCSOUNDPRESSUREMEASURE({n})"))
            .collect::<Vec<_>>()
            .join(",");
        let actual = row(&wire, "=IFCPROPERTYTABLEVALUE(");
        assert!(actual.contains(&format!("({ordered})")), "{actual}");
        assert!(!wire.contains(".SOUNDPRESSUREUNIT."));
    }
}

#[test]
fn schema_exposes_only_the_new_wrapper_and_existing_pascal_spelling() {
    let compiled = sculta_ifc::model_data::model_data_schema();
    for schema in [compiled, include_str!("../schema/wide-properties-v1.json")] {
        let v: Value = serde_json::from_str(schema).unwrap();
        let defs = &v["$defs"];
        let wrappers = defs["widePropertyValue"]["oneOf"].as_array().unwrap();
        assert_eq!(
            wrappers
                .iter()
                .filter(
                    |item| item["properties"]["type"]["const"] == "sound_pressure"
                        && item["properties"]["value"]["type"] == "number"
                )
                .count(),
            1
        );
        let units = defs["widePropertyUnit"]["enum"].as_array().unwrap();
        assert_eq!(units.iter().filter(|v| *v == "Pa").count(), 1);
        assert!(!units.contains(&json!("dB")));
    }
}
