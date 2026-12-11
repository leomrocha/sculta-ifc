use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FAN: &str = "1q00000000000000000001";
const T: &str = "1q00000000000000000051";
const LINK: &str = "1q00000000000000000052";
const IFC_FAN: &str = "IfcFan";
const IFC_TYPE: &str = "IfcFanType";
const ENUMS: &[&str] = &[
    "CENTRIFUGALAIRFOIL",
    "CENTRIFUGALBACKWARDINCLINEDCURVED",
    "CENTRIFUGALFORWARDCURVED",
    "CENTRIFUGALRADIAL",
    "PROPELLORAXIAL",
    "TUBEAXIAL",
    "VANEAXIAL",
    "USERDEFINED",
    "NOTDEFINED",
];

fn fixture() -> Value {
    json!({
        "objects":[{"id":FAN,"ifc_class":IFC_FAN,"select":{"kind":"part","name":"fan"},
                    "placement":{"origin":[70,30,-5],"rotation_deg":90}}],
        "types":[{"id":T,"name":"Authored fan type","ifc_class":IFC_TYPE,"predefined_type":"TUBEAXIAL",
                  "occurrence_ids":[FAN],"relationship_id":LINK}],
        "property_sets":[{"name":"Pset_FanTypeCommon","object_ids":[FAN],"properties":[{
            "kind":"single","name":"NominalAirFlowRate","unit":"m³/h",
            "value":{"type":"volumetric_flow_rate","value":112.5}
        }]}]
    })
}

fn raw_binding(kind: &str, value: &str) -> Value {
    json!([
        {"entity":kind,"key":"authored-type","fields":{"GlobalId":T,"Name":"Authored type","PredefinedType":value}},
        {"entity":"IfcRelDefinesByType","fields":{"GlobalId":LINK,
            "RelatingType":{"ref":"authored-type"},"RelatedObjects":[{"ref":FAN}]}}
    ])
}

fn export(data: Value, script: &str) -> Result<String, String> {
    let source = format!("{script}\n# sculta-ifc:begin v1\n# {data}\n# sculta-ifc:end\n");
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "fan-type.ifc")
        .map(|wire| String::from_utf8(wire).expect("IFC writer UTF-8 output"))
        .map_err(|why| why.to_string())
}

fn native(data: Value) -> Result<String, String> {
    export(data, "units(\"mm\")\nfan=box(56,15,12,at=(95,34,8))")
}

fn row<'a>(wire: &'a str, kind: &str, guid: &str) -> &'a str {
    let marker = format!("={kind}('{guid}',");
    let mut rows = wire.lines().filter(|line| line.contains(&marker));
    let found = rows.next().expect("authored IFC row");
    assert!(rows.next().is_none(), "duplicate {guid}");
    found
}

#[test]
fn matching_exact_authored_type_owns_enum_and_retains_body_and_flow() {
    for raw in [false, true] {
        let mut m = fixture();
        m["objects"][0]["predefined_type"] = Value::Null;
        if raw {
            m["types"] = json!([]);
            m["ifc_records"] = raw_binding(IFC_TYPE, "TUBEAXIAL");
        }
        let wire = native(m).expect("matching authored type");
        let occurrence = row(&wire, "IFCFAN", FAN);
        let ty = row(&wire, "IFCFANTYPE", T);
        assert!(occurrence.ends_with(",$);"), "{occurrence}");
        assert!(ty.ends_with(",.TUBEAXIAL.);"), "{ty}");
        let fan_id = occurrence.split('=').next().unwrap();
        let type_id = ty.split('=').next().unwrap();
        assert!(
            row(&wire, "IFCRELDEFINESBYTYPE", LINK).ends_with(&format!(",({fan_id}),{type_id});"))
        );
        assert!(wire.contains("IFCVOLUMETRICFLOWRATEMEASURE(112.5)"));
        assert!(wire.contains("IFCTIMEMEASURE(3600.0)"));
        assert_eq!(wire.matches("=IFCPRODUCTDEFINITIONSHAPE(").count(), 1);
    }
}

#[test]
fn untyped_occurrences_and_standalone_types_preserve_nine_labels() {
    for label in ENUMS {
        let mut m = fixture();
        m["types"][0]["occurrence_ids"] = json!([]);
        m["types"][0]["relationship_id"] = Value::Null;
        m["types"][0]["predefined_type"] = json!(label);
        m["objects"][0]["predefined_type"] = json!(label);
        if *label == "USERDEFINED" {
            m["objects"][0]["object_type"] = json!("Authored occurrence label");
            m["types"][0]["element_type"] = json!("Authored type label");
        }
        let wire = native(m).expect("explicit untyped occurrence and independent type");
        let occurrence = row(&wire, "IFCFAN", FAN);
        let ty = row(&wire, "IFCFANTYPE", T);
        assert!(occurrence.ends_with(&format!(",.{label}.);")));
        assert!(ty.ends_with(&format!(",.{label}.);")));
        if *label == "USERDEFINED" {
            assert!(occurrence.contains("'Authored occurrence label'"));
            assert!(ty.contains("'Authored type label'"));
        }
        assert!(!wire.contains("=IFCRELDEFINESBYTYPE("));
    }
    let mut m = fixture();
    m["types"] = json!([]);
    let wire = native(m).expect("optional untyped enum stays absent");
    assert!(row(&wire, "IFCFAN", FAN).ends_with(",$);"));
    assert!(!wire.contains("=IFCFANTYPE("));
}

#[test]
fn equal_or_conflicting_enum_is_not_written_on_native_occurrence_with_a_type() {
    for explicit in ["TUBEAXIAL", "VANEAXIAL"] {
        for raw in [false, true] {
            let mut m = fixture();
            m["objects"][0]["predefined_type"] = json!(explicit);
            if raw {
                m["types"] = json!([]);
                m["ifc_records"] = raw_binding(IFC_TYPE, "TUBEAXIAL");
            }
            let why = native(m).expect_err("no second enum with an authored type");
            assert!(
                why.contains("7.5.3.37.D") && why.contains("predefined_type"),
                "{why}"
            );
        }
    }
}

#[test]
fn type_class_missing_enum_and_user_defined_text_errors_are_separate() {
    for explicit_null in [false, true] {
        let mut m = fixture();
        if explicit_null {
            m["types"][0]["predefined_type"] = Value::Null;
        } else {
            m["types"][0]
                .as_object_mut()
                .unwrap()
                .remove("predefined_type");
        }
        let error = native(m).expect_err("no invented NOTDEFINED");
        assert!(error.contains("required for IfcFanType"), "{error}");
    }
    let mut m = fixture();
    m["types"][0]["ifc_class"] = json!("IfcPumpType");
    m["types"][0]["predefined_type"] = json!("CIRCULATOR");
    let error = native(m).expect_err("retain the established native class guard");
    assert!(error.contains("is IfcFan; expected IfcPump"), "{error}");
    let mut m = fixture();
    m["types"] = json!([]);
    m["ifc_records"] = raw_binding("IfcPumpType", "CIRCULATOR");
    let error = native(m).expect_err("not the existing matching fan type");
    assert!(
        error.contains("RelatingType") && error.contains("IfcFanType"),
        "{error}"
    );

    let mut m = fixture();
    m["types"][0]["predefined_type"] = json!("USERDEFINED");
    let error = native(m).expect_err("authored IFC ElementType is needed");
    assert!(error.contains("element_type"), "{error}");
    let mut m = fixture();
    m["types"] = json!([]);
    m["objects"][0]["predefined_type"] = json!("USERDEFINED");
    let error = native(m).expect_err("authored IFC ObjectType is needed");
    assert!(error.contains("USERDEFINED requires ObjectType"), "{error}");
}

#[test]
fn unmodified_pure_raw_fan_and_type_export_through_the_generic_route() {
    let mut rows = raw_binding(IFC_TYPE, "TUBEAXIAL");
    rows.as_array_mut().unwrap().insert(
        0,
        json!({
            "entity":"IfcFan","key":FAN,"fields":{"GlobalId":FAN,"Name":"Authored raw fan"}
        }),
    );
    let wire = export(json!({"ifc_records":rows}), "units(\"mm\")").expect("pure raw graph");
    assert!(row(&wire, "IFCFAN", FAN).ends_with(",$);"));
    assert!(row(&wire, "IFCFANTYPE", T).ends_with(",.TUBEAXIAL.);"));
    assert!(wire.contains("=IFCRELDEFINESBYTYPE("));
}

#[test]
fn compiled_schema_keeps_optional_occurrence_and_requires_existing_enum_on_the_type() {
    let schema: Value = serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let defs = &schema["$defs"];
    assert_eq!(defs["fanTypeLabel"]["enum"], json!(ENUMS));
    let occurrence = defs["object"]["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|condition| condition["if"]["properties"]["ifc_class"]["pattern"] == "^IfcF[Aa][Nn]$")
        .unwrap();
    assert!(occurrence["then"].get("required").is_none());
    assert_eq!(
        occurrence["then"]["properties"]["predefined_type"]["anyOf"][1]["type"],
        "null"
    );
    let ty = defs["typeAssignment"]["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|condition| {
            condition["if"]["properties"]["ifc_class"]["pattern"]
                == "^IfcF[Aa][Nn][Tt][Yy][Pp][Ee]$"
        })
        .unwrap();
    assert_eq!(ty["then"]["required"], json!(["predefined_type"]));
    assert_eq!(
        ty["then"]["properties"]["predefined_type"]["$ref"],
        "#/$defs/fanTypeLabel"
    );
}
