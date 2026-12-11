use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const UNIT: &str = "0M00000000000000000001";
const T: &str = "0M00000000000000000006";
const LINK: &str = "0M00000000000000000007";
const OCC: &str = "IfcUnitaryEquipment";
const TYPE: &str = "IfcUnitaryEquipmentType";
const HANDLER: &str = "AIRHANDLER";

const ENUM: &[&str] = &[
    "AIRCONDITIONINGUNIT",
    HANDLER,
    "DEHUMIDIFIER",
    "ROOFTOPUNIT",
    "SPLITSYSTEM",
    "USERDEFINED",
    "NOTDEFINED",
];

fn model() -> Value {
    json!({
        "objects":[{"id":UNIT,"ifc_class":OCC,"select":{"kind":"part","name":"air_handler"},
                    "placement":{"origin":[32,80,40],"rotation_deg":90}}],
        "types":[{"id":T,"name":"Authored air_handler type","ifc_class":TYPE,"predefined_type":HANDLER,
                  "occurrence_ids":[UNIT],"relationship_id":LINK}]
    })
}

fn raw(kind: &str, value: &str) -> Value {
    json!([
        {"entity":kind,"key":"raw-type","fields":{"GlobalId":T,"Name":"Authored raw type","PredefinedType":value}},
        {"entity":"IfcRelDefinesByType","fields":{"GlobalId":LINK,
            "RelatingType":{"ref":"raw-type"},"RelatedObjects":[{"ref":UNIT}]}}
    ])
}

fn export(data: Value) -> Result<String, String> {
    let source = format!(
        "units(\"mm\")\nair_handler=box(64,48,32,at=(32,80,40))\n# sculta-ifc:begin v1\n# {}\n# sculta-ifc:end\n",
        serde_json::to_string(&data).expect("serialize synthetic model")
    );
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "unitary-equipment-types.ifc")
        .map(|wire| String::from_utf8(wire).expect("IFC writer UTF-8 output"))
        .map_err(|why| why.to_string())
}

fn row<'a>(wire: &'a str, kind: &str, guid: &str) -> &'a str {
    let entry = format!("={kind}('{guid}',");
    let mut rows = wire.lines().filter(|l| l.contains(&entry));
    let found = rows.next().expect("expected authored IFC row");
    assert!(rows.next().is_none(), "duplicate {guid}");
    found
}

#[test]
fn explicit_native_type_owns_enum_and_keeps_occurrence_body() {
    let wire = export(model()).expect("valid typed air_handler");
    let occurrence = row(&wire, "IFCUNITARYEQUIPMENT", UNIT);
    let rtype = row(&wire, "IFCUNITARYEQUIPMENTTYPE", T);
    let rel = row(&wire, "IFCRELDEFINESBYTYPE", LINK);
    assert!(occurrence.ends_with(",$);"));
    assert!(rtype.ends_with(&format!(",.{HANDLER}.);")));
    let o = occurrence.split('=').next().unwrap();
    let t = rtype.split('=').next().unwrap();
    assert!(rel.ends_with(&format!(",({o}),{t});")));
    assert_eq!(wire.matches("=IFCPRODUCTDEFINITIONSHAPE(").count(), 1);
    assert!(!wire.contains("=IFCDISTRIBUTIONPORT("));
}

#[test]
fn each_released_enum_stays_on_the_authored_occurrence_or_independent_type() {
    for label in ENUM {
        let mut data = model();
        data["types"][0]["occurrence_ids"] = json!([]);
        data["types"][0]["relationship_id"] = Value::Null;
        data["types"][0]["predefined_type"] = json!(label);
        data["objects"][0]["predefined_type"] = json!(label);
        if *label == "USERDEFINED" {
            data["objects"][0]["object_type"] = json!("Authored occurrence label");
            data["types"][0]["element_type"] = json!("Authored type label");
        }
        let wire = export(data).expect("preserve each released value with no inferred assignment");
        assert!(row(&wire, "IFCUNITARYEQUIPMENT", UNIT).ends_with(&format!(",.{label}.);")));
        assert!(row(&wire, "IFCUNITARYEQUIPMENTTYPE", T).ends_with(&format!(",.{label}.);")));
        assert!(!wire.contains("=IFCRELDEFINESBYTYPE("));
    }
}

#[test]
fn typed_native_and_raw_paths_refuse_equal_and_conflicting_dual_enums() {
    for explicit in [HANDLER, "DEHUMIDIFIER"] {
        for raw_route in [false, true] {
            let mut data = model();
            data["objects"][0]["predefined_type"] = json!(explicit);
            if raw_route {
                data["types"] = json!([]);
                data["ifc_records"] = raw(TYPE, HANDLER);
            }
            let why = export(data).expect_err("no second enum under an authored type");
            assert!(
                why.contains("7.5.3.61.D") && why.contains("predefined_type"),
                "{why}"
            );
        }
    }
}

#[test]
fn type_class_and_authored_enum_are_required_within_scope() {
    let mut data = model();
    data["types"][0]
        .as_object_mut()
        .unwrap()
        .remove("predefined_type");
    let why = export(data).expect_err("no invented NOTDEFINED");
    assert!(
        why.contains("required for IfcUnitaryEquipmentType"),
        "{why}"
    );

    let mut data = model();
    data["types"] = json!([]);
    data["ifc_records"] = raw("IfcCoilType", "WATERHEATINGCOIL");
    let why = export(data.clone()).expect_err("wrong raw type");
    assert!(why.contains("IfcUnitaryEquipmentType"), "{why}");
    data["ifc_records"] = raw(TYPE, HANDLER);
    let wire = export(data).expect("matching authored raw type");
    assert!(row(&wire, "IFCUNITARYEQUIPMENTTYPE", T).ends_with(&format!(",.{HANDLER}.);")));
}

#[test]
fn user_defined_labels_and_optional_untyped_occurrence_are_preserved() {
    let mut occurrence = model();
    occurrence["types"] = json!([]);
    let wire = export(occurrence.clone()).expect("no type or occurrence enum inferred");
    assert!(row(&wire, "IFCUNITARYEQUIPMENT", UNIT).ends_with(",$);"));
    assert!(!wire.contains("=IFCUNITARYEQUIPMENTTYPE("));
    occurrence["objects"][0]["predefined_type"] = json!("USERDEFINED");
    let why = export(occurrence).expect_err("USERDEFINED occurrence needs its label");
    assert!(
        why.contains("PredefinedType USERDEFINED requires ObjectType"),
        "{why}"
    );
    let mut typed = model();
    typed["types"][0]["predefined_type"] = json!("USERDEFINED");
    let why = export(typed).expect_err("USERDEFINED type needs its label");
    assert!(why.contains("element_type"), "{why}");
}

#[test]
fn compiled_schema_lists_the_released_air_handler_labels() {
    let v: Value =
        serde_json::from_str(sculta_ifc::model_data::model_data_schema()).expect("compiled schema");
    assert_eq!(v["$defs"]["unitaryEquipmentTypeLabel"]["enum"], json!(ENUM));
    assert!(v["$defs"]["object"]["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .any(|value| value["if"]["properties"]["ifc_class"]["const"] == OCC));
    assert!(v["$defs"]["typeAssignment"]["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .any(
            |value| value["then"]["properties"]["predefined_type"]["$ref"]
                == "#/$defs/unitaryEquipmentTypeLabel"
        ));
}
