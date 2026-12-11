use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FIRST: &str = "0Q00000000000000000001";
const SECOND: &str = "0q00000000000000000001";
const TYPE_A: &str = "0Q00000000000000000002";
const TYPE_B: &str = "0q00000000000000000002";
const ASSIGN_A: &str = "0Q00000000000000000003";
const FLOW: &str = "0Q00000000000000000004";
const LINK: &str = "0Q00000000000000000005";
const SENSOR: &str = "0Q00000000000000000006";

fn metadata() -> Value {
    json!({
        "objects": [
            {"id": FIRST, "ifc_class": "IfcActuator", "tag": "Actuator A",
             "select": {"kind": "part", "name": "a"}},
            {"id": SECOND, "ifc_class": "IfcActuator", "predefined_type": "ELECTRICACTUATOR",
             "select": {"kind": "part", "name": "b"}},
            {"id": FLOW, "ifc_class": "IfcValve", "select": {"kind": "part", "name": "valve"}},
            {"id": SENSOR, "ifc_class": "IfcSensor"}
        ],
        "types": [
            {"id": TYPE_A, "ifc_class": "IfcActuatorType", "name": "Spec",
             "predefined_type": "PNEUMATICACTUATOR", "relationship_id": ASSIGN_A, "occurrence_ids": [FIRST]},
            {"id": TYPE_B, "ifc_class": "IfcActuatorType", "name": "Unbound spec", "predefined_type": "NOTDEFINED"}
        ],
        "flow_control_connections": [
            {"id": LINK, "flow_element_id": FLOW, "control_element_ids": [FIRST]}
        ]
    })
}

fn export(metadata: &Value) -> Result<String, String> {
    let source = format!(
        "units(\"mm\")\na=box(10,8,7,at=(15,5,50))\nb=box(10,8,7,at=(85,5,50))\nvalve=box(90,60,44,at=(15,5,0))\n# sculta-ifc:begin v1\n# {metadata}\n# sculta-ifc:end\n"
    );
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let ifc = export_scene_ifc_with_data(&scene, &model, "actuator.ifc")
        .map_err(|why| why.to_string())?;
    String::from_utf8(ifc).map_err(|why| why.to_string())
}

fn row<'a>(spf: &'a str, guid: &str, ty: &str) -> (&'a str, &'a str) {
    let token = format!("={ty}('{guid}',");
    spf.lines()
        .find_map(|line| line.split_once(&token))
        .unwrap_or_else(|| panic!("missing {token}"))
}

fn raw_binding(product: &str, ty: &str) -> Value {
    json!({"entity": "IfcRelDefinesByType", "fields": {
        "RelatedObjects": [{"ref": product}], "RelatingType": {"ref": ty}
    }})
}

#[test]
fn emits_actuator_and_type_in_exact_slots_without_copying_values() {
    let spf = export(&metadata()).unwrap();
    let (a, a_fields) = row(&spf, FIRST, "IFCACTUATOR");
    let (_, b_fields) = row(&spf, SECOND, "IFCACTUATOR");
    let (ty, ty_fields) = row(&spf, TYPE_A, "IFCACTUATORTYPE");
    let (_, ty_b_fields) = row(&spf, TYPE_B, "IFCACTUATORTYPE");
    let (_, assignment) = row(&spf, ASSIGN_A, "IFCRELDEFINESBYTYPE");
    let (flow, _) = row(&spf, FLOW, "IFCVALVE");
    let (_, association) = row(&spf, LINK, "IFCRELFLOWCONTROLELEMENTS");
    assert!(a_fields.ends_with(",'Actuator A',$);"));
    assert!(b_fields.ends_with(",$,.ELECTRICACTUATOR.);"));
    assert_eq!(ty_fields, "$,'Spec',$,$,$,$,$,$,.PNEUMATICACTUATOR.);");
    assert!(ty_b_fields.ends_with(",$,.NOTDEFINED.);"));
    assert_eq!(assignment, format!("$,$,$,({a}),{ty});"));
    assert_eq!(association, format!("$,$,$,({a}),{flow});"));
    assert_eq!(spf.matches("=IFCRELDEFINESBYTYPE(").count(), 1);
    assert!(!spf.contains("=IFCDISTRIBUTIONPORT("));
}

#[test]
fn exact_actuator_enums_cover_all_released_values() {
    for label in [
        "ELECTRICACTUATOR",
        "HANDOPERATEDACTUATOR",
        "HYDRAULICACTUATOR",
        "PNEUMATICACTUATOR",
        "THERMOSTATICACTUATOR",
        "USERDEFINED",
        "NOTDEFINED",
    ] {
        let mut m = metadata();
        m["objects"][0]["predefined_type"] = json!(label);
        m["types"][0]["predefined_type"] = json!(label);
        m["types"][0]["occurrence_ids"] = json!([]);
        m["types"][0]
            .as_object_mut()
            .unwrap()
            .remove("relationship_id");
        if label == "USERDEFINED" {
            m["objects"][0]["object_type"] = json!("occurrence");
            m["types"][0]["element_type"] = json!("definition");
        }
        let spf = export(&m).unwrap();
        let wanted = format!(",.{label}.);");
        assert!(row(&spf, FIRST, "IFCACTUATOR").1.ends_with(&wanted));
        assert!(row(&spf, TYPE_A, "IFCACTUATORTYPE").1.ends_with(&wanted));
    }
}

#[test]
fn requires_explicit_type_value_while_occurrence_may_omit_it() {
    let mut m = metadata();
    m["types"][0]
        .as_object_mut()
        .unwrap()
        .remove("predefined_type");
    assert!(export(&m)
        .unwrap_err()
        .contains("required for IfcActuatorType"));
    m["types"][0]["predefined_type"] = Value::Null;
    assert!(export(&m)
        .unwrap_err()
        .contains("required for IfcActuatorType"));
    m["types"][0]["ifc_class"] = json!("IfcACTUATORTYPE");
    assert!(export(&m)
        .unwrap_err()
        .contains("required for IfcActuatorType"));
    m["types"][0]["ifc_class"] = json!("IfcActuatorType");
    m["types"][0]["predefined_type"] = json!("NOTDEFINED");
    m["objects"][0]["predefined_type"] = Value::Null;
    let spf = export(&m).unwrap();
    assert!(row(&spf, FIRST, "IFCACTUATOR").1.ends_with(",$);"));
}

#[test]
fn refuses_missing_user_labels_wrong_enums_wrong_members_and_second_types() {
    for (field, replacement, hint) in [
        (
            "/objects/0/predefined_type",
            json!("USERDEFINED"),
            "requires ObjectType",
        ),
        (
            "/objects/1/predefined_type",
            json!("PNEUMATIC"),
            "invalid PredefinedType",
        ),
        (
            "/types/0/predefined_type",
            json!("USERDEFINED"),
            "object_type",
        ),
        (
            "/types/0/predefined_type",
            json!("ELECTRIC"),
            "invalid PredefinedType",
        ),
        ("/types/0/occurrence_ids", json!([FLOW]), "IfcActuator"),
        (
            "/flow_control_connections/0/control_element_ids",
            json!([TYPE_A]),
            "unknown object",
        ),
    ] {
        let mut m = metadata();
        let (row, key) = field.rsplit_once('/').unwrap();
        m.pointer_mut(row)
            .unwrap_or_else(|| panic!("missing {row}"))[key] = replacement;
        let error = export(&m).unwrap_err();
        assert!(error.contains(hint), "{field}: {error}");
    }
    let mut m = metadata();
    m["types"][1]["occurrence_ids"] = json!([FIRST]);
    assert!(export(&m).unwrap_err().contains("already has a type"));
}

#[test]
fn native_actuator_type_bindings_check_schema_records_without_dropping_them() {
    let mut m = metadata();
    m["objects"][1]["predefined_type"] = Value::Null;
    m["ifc_records"] = json!([raw_binding(SECOND, TYPE_B)]);
    let spf = export(&m).unwrap();
    assert_eq!(spf.matches("=IFCRELDEFINESBYTYPE(").count(), 2);

    m["ifc_records"] = json!([raw_binding(FIRST, TYPE_B)]);
    assert!(export(&m)
        .unwrap_err()
        .contains("IsTypedBy allows at most one"));

    m["types"][1]["ifc_class"] = json!("IfcSensorType");
    m["types"][1]["predefined_type"] = json!("PRESSURESENSOR");
    m["ifc_records"] = json!([raw_binding(SECOND, TYPE_B)]);
    let failure = export(&m).unwrap_err();
    assert!(
        failure.contains("fields.RelatingType") && failure.contains("expected IfcActuatorType"),
        "{failure}"
    );
}

#[test]
fn rejects_conflicting_typed_and_occurrence_enums_without_dropping_either() {
    let mut m = metadata();
    m["objects"][0]["predefined_type"] = json!("PNEUMATICACTUATOR");
    let error = export(&m).unwrap_err();
    assert!(
        error.contains("must omit its occurrence predefined_type"),
        "{error}"
    );

    let mut m = metadata();
    m["ifc_records"] = json!([raw_binding(SECOND, TYPE_B)]);
    let error = export(&m).unwrap_err();
    assert!(
        error.contains("must omit its occurrence predefined_type")
            && error.contains("ifc_records[0]"),
        "{error}"
    );
}

#[test]
fn no_actuator_or_type_is_inferred_from_ordinary_geometry() {
    let spf = export(&json!({})).unwrap();
    assert_eq!(spf.matches("=IFCBUILDINGELEMENTPROXY(").count(), 3);
    assert!(!spf.contains("=IFCACTUATOR("));
    assert!(!spf.contains("=IFCACTUATORTYPE("));
}
