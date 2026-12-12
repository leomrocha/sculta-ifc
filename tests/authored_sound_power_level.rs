use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FAN: &str = "1q00000000000000000001";
const FAN_TYPE: &str = "1q00000000000000000051";
const TYPE_REL: &str = "1q00000000000000000052";
const OCC_PSET: &str = "1q00000000000000000161";
const TYPE_PSET: &str = "1q00000000000000000162";
const PSET_REL: &str = "1q00000000000000000163";
const PSET: &str = "Pset_EnvironmentalEmissions";
const SCENE: &str = "units(\"mm\")\nfan=box(300,180,200,z0=0)\n";

fn model() -> Value {
    json!({
        "objects":[{"id":FAN,"ifc_class":"IfcFan","select":{"kind":"part","name":"fan"}}],
        "types":[{"id":FAN_TYPE,"ifc_class":"IfcFanType","name":"Authored fan stock",
                  "predefined_type":"TUBEAXIAL","occurrence_ids":[FAN],"relationship_id":TYPE_REL}],
        "property_sets":[
            {"id":OCC_PSET,"relationship_id":PSET_REL,"name":PSET,"object_ids":[FAN],
             "properties":[{"kind":"single","name":"NoiseEmissions","value":{"type":"sound_power_level","value":43.25}}]},
            {"id":TYPE_PSET,"name":PSET,"object_ids":[FAN_TYPE],
             "properties":[{"kind":"single","name":"NoiseEmissions","value":{"type":"sound_power_level","value":47.125},"unit":null}]}
        ]
    })
}

fn script(model: &Value) -> String {
    format!("{SCENE}# sculta-ifc:begin v1\n# {model}\n# sculta-ifc:end\n")
}

fn export(source: &str) -> Result<String, String> {
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, source).map_err(|e| e.to_string())?;
    let model = parse_model_data(source).map_err(|e| e.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "sound-power-level.ifc")
        .map_err(|e| e.to_string())
        .map(|bytes| String::from_utf8(bytes).unwrap())
}

fn row<'a>(file: &'a str, prefix: &str) -> (&'a str, &'a str) {
    let mut rows = file.lines().filter_map(|line| {
        let (id, fields) = line.split_once('=')?;
        fields.starts_with(prefix).then_some((id, fields))
    });
    let item = rows.next().unwrap_or_else(|| panic!("missing {prefix}"));
    assert!(rows.next().is_none(), "duplicate {prefix}");
    item
}

#[test]
fn exact_sound_power_levels_keep_distinct_type_and_occurrence_owners() {
    let wire = export(&script(&model())).unwrap();
    let (p_occ, _) = row(
        &wire,
        "IFCPROPERTYSINGLEVALUE('NoiseEmissions',$,IFCSOUNDPOWERLEVELMEASURE(43.25),$);",
    );
    let (p_ty, _) = row(
        &wire,
        "IFCPROPERTYSINGLEVALUE('NoiseEmissions',$,IFCSOUNDPOWERLEVELMEASURE(47.125),$);",
    );
    let (occ_pset, _) = row(
        &wire,
        &format!("IFCPROPERTYSET('{OCC_PSET}',$,'{PSET}',$,({p_occ}));"),
    );
    let (ty_pset, _) = row(
        &wire,
        &format!("IFCPROPERTYSET('{TYPE_PSET}',$,'{PSET}',$,({p_ty}));"),
    );
    let (fan, _) = row(&wire, &format!("IFCFAN('{FAN}',"));
    let (ty, fields) = row(&wire, &format!("IFCFANTYPE('{FAN_TYPE}',"));
    assert!(fields.contains(&format!(",({ty_pset}),")) && fields.ends_with(",.TUBEAXIAL.);"));
    row(
        &wire,
        &format!("IFCRELDEFINESBYPROPERTIES('{PSET_REL}',$,$,$,({fan}),{occ_pset});"),
    );
    row(
        &wire,
        &format!("IFCRELDEFINESBYTYPE('{TYPE_REL}',$,$,$,({fan}),{ty});"),
    );
    let mut baseline = model();
    baseline["property_sets"] = json!([]);
    let baseline = export(&script(&baseline)).unwrap();
    let relation_count = |ifc: &str| ifc.matches("=IFCRELDEFINESBYPROPERTIES(").count();
    // The existing automatic property links remain. Only the authored
    // occurrence property set adds a relationship; the type owns its set.
    assert_eq!(relation_count(&wire), relation_count(&baseline) + 1);
    assert!(wire.contains("=IFCPRODUCTDEFINITIONSHAPE("));
    assert!(!wire.contains(".SOUNDPOWERLEVELUNIT."));
}

#[test]
fn absent_unit_is_neither_a_pressure_unit_nor_a_power_unit() {
    let mut data = model();
    let mut both = data["property_sets"][0]["properties"][0].clone();
    both["unit"] = Value::Null;
    data["property_sets"][0]["properties"][0] = both;
    data["property_sets"][1]["properties"][0]
        .as_object_mut()
        .unwrap()
        .remove("unit");
    let wire = export(&script(&data)).unwrap();
    assert_eq!(wire.matches("IFCSOUNDPOWERLEVELMEASURE(").count(), 2);
    assert!(!wire.contains(".SOUNDPOWERLEVELUNIT."));
    for unit in ["Pa", "W", "dB"] {
        let mut invalid = data.clone();
        invalid["property_sets"][0]["properties"][0]["unit"] = json!(unit);
        let why = export(&script(&invalid)).unwrap_err();
        if unit == "dB" {
            assert!(why.contains("unknown variant"), "{why}");
        } else {
            assert!(
                why.contains("explicit unit does not match IFCSOUNDPOWERLEVELMEASURE"),
                "{why}"
            );
        }
    }
    data["property_sets"][0]["properties"].as_array_mut().unwrap().extend([
        json!({"kind":"single","name":"Pressure control","value":{"type":"sound_pressure","value":0.125},"unit":"Pa"}),
        json!({"kind":"single","name":"Power control","value":{"type":"power","value":50},"unit":"W"}),
    ]);
    let wire = export(&script(&data)).unwrap();
    assert!(wire.contains(",.SOUNDPRESSUREUNIT.,"));
    assert!(
        wire.contains("IFCSOUNDPRESSUREMEASURE(0.125)") && wire.contains("IFCPOWERMEASURE(50.0)")
    );
    assert!(!wire.contains(".SOUNDPOWERLEVELUNIT."));
}

#[test]
fn level_uses_the_exact_decimal_path_without_an_invented_range() {
    let mut model = model();
    model["property_sets"][0]["properties"][0]["value"]["value"] = json!("B196_LEVEL_LITERAL");
    let text = script(&model);
    for (authored, encoded) in [("0", "0.0"), ("-3.25", "-3.25"), ("4.325e+1", "43.25")] {
        let wire = export(&text.replace("\"B196_LEVEL_LITERAL\"", authored)).unwrap();
        row(&wire,&format!("IFCPROPERTYSINGLEVALUE('NoiseEmissions',$,IFCSOUNDPOWERLEVELMEASURE({encoded}),$);"));
    }
    let why =
        export(&text.replace("\"B196_LEVEL_LITERAL\"", "43.25000000000000000000001")).unwrap_err();
    assert!(
        why.contains("authored decimal cannot be written without changing its value"),
        "{why}"
    );
}

#[test]
fn existing_schema_records_can_still_author_the_exact_wrapper() {
    let mut model = model();
    model["property_sets"] = json!([]);
    model["ifc_records"] = json!([
        {"entity":"IfcPropertySingleValue","key":"raw-sound-level","fields":{
            "Name":"NoiseEmissions","NominalValue":{"as":"IfcSoundPowerLevelMeasure","value":43.25}}},
        {"entity":"IfcPropertySet","key":"raw-emissions","fields":{
            "GlobalId":OCC_PSET,"Name":PSET,"HasProperties":[{"ref":"raw-sound-level"}]}},
        {"entity":"IfcRelDefinesByProperties","fields":{
            "GlobalId":PSET_REL,"RelatedObjects":[{"ref":FAN}],"RelatingPropertyDefinition":{"ref":"raw-emissions"}}}
    ]);
    let wire = export(&script(&model)).unwrap();
    row(
        &wire,
        "IFCPROPERTYSINGLEVALUE('NoiseEmissions',$,IFCSOUNDPOWERLEVELMEASURE(43.25),$);",
    );
    assert!(!wire.contains(".SOUNDPOWERLEVELUNIT."));
}

#[test]
fn compiled_schema_exposes_the_new_nominal_without_a_range_or_an_override() {
    let schema: Value = serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let choices = schema["$defs"]["widePropertyValue"]["oneOf"]
        .as_array()
        .unwrap();
    let level = choices
        .iter()
        .find(|v| v["properties"]["type"]["const"] == "sound_power_level")
        .unwrap();
    assert_eq!(level["properties"]["value"], json!({"type":"number"}));
    let units = schema["$defs"]["widePropertyUnit"]["enum"]
        .as_array()
        .unwrap();
    assert!(!units.contains(&json!("dB")));
    assert!(units.contains(&json!("Pa")) && units.contains(&json!("W")));
}
