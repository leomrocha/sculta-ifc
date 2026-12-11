use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FIRST: &str = "0S00000000000000000001";
const SECOND: &str = "0s00000000000000000001";
const TYPE_A: &str = "0S00000000000000000002";
const TYPE_B: &str = "0s00000000000000000002";
const ASSIGN_A: &str = "0S00000000000000000003";
const FLOW: &str = "0S00000000000000000004";
const LINK: &str = "0S00000000000000000005";
const ACTUATOR: &str = "0S00000000000000000006";
const ACTUATOR_TYPE: &str = "0S00000000000000000007";

fn metadata() -> Value {
    json!({
        "objects": [
            {"id": FIRST, "ifc_class": "IfcFlowInstrument", "tag": "Gauge A",
             "select": {"kind": "part", "name": "a"}},
            {"id": SECOND, "ifc_class": "IfcFlowInstrument", "predefined_type": "THERMOMETER",
             "select": {"kind": "part", "name": "b"}},
            {"id": FLOW, "ifc_class": "IfcPipeSegment", "select": {"kind": "part", "name": "pipe"}},
            {"id": ACTUATOR, "ifc_class": "IfcActuator"}
        ],
        "types": [
            {"id": TYPE_A, "ifc_class": "IfcFlowInstrumentType", "name": "Gauge spec",
             "predefined_type": "PRESSUREGAUGE", "relationship_id": ASSIGN_A, "occurrence_ids": [FIRST]},
            {"id": TYPE_B, "ifc_class": "IfcFlowInstrumentType", "name": "Unbound spec", "predefined_type": "NOTDEFINED"}
        ],
        "flow_control_connections": [
            {"id": LINK, "flow_element_id": FLOW, "control_element_ids": [FIRST]}
        ]
    })
}

fn export(metadata: &Value) -> Result<String, String> {
    let source = format!(
        "units(\"mm\")\na=box(10,8,7,at=(15,5,50))\nb=box(10,8,7,at=(85,5,50))\npipe=box(90,60,44,at=(15,5,0))\n# sculta-ifc:begin v1\n# {metadata}\n# sculta-ifc:end\n"
    );
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let ifc = export_scene_ifc_with_data(&scene, &model, "instrument.ifc")
        .map_err(|why| why.to_string())?;
    String::from_utf8(ifc).map_err(|why| why.to_string())
}

fn row<'a>(spf: &'a str, guid: &str, ty: &str) -> (&'a str, &'a str) {
    let token = format!("={ty}('{guid}',");
    spf.lines()
        .find_map(|line| line.split_once(&token))
        .unwrap_or_else(|| panic!("missing {token}"))
}

fn raw_binding(products: &[&str], ty: &str) -> Value {
    let related: Vec<_> = products.iter().map(|id| json!({"ref": id})).collect();
    json!({"entity": "IfcRelDefinesByType", "fields": {
        "RelatedObjects": related, "RelatingType": {"ref": ty}
    }})
}

#[test]
fn emits_instrument_and_required_type_without_copying_values_or_inventing_ports() {
    let spf = export(&metadata()).unwrap();
    let (a, a_fields) = row(&spf, FIRST, "IFCFLOWINSTRUMENT");
    let (_, b_fields) = row(&spf, SECOND, "IFCFLOWINSTRUMENT");
    let (ty, ty_fields) = row(&spf, TYPE_A, "IFCFLOWINSTRUMENTTYPE");
    let (_, ty_b_fields) = row(&spf, TYPE_B, "IFCFLOWINSTRUMENTTYPE");
    let (_, assignment) = row(&spf, ASSIGN_A, "IFCRELDEFINESBYTYPE");
    let (flow, _) = row(&spf, FLOW, "IFCPIPESEGMENT");
    let (_, association) = row(&spf, LINK, "IFCRELFLOWCONTROLELEMENTS");
    assert!(a_fields.ends_with(",'Gauge A',$);"));
    assert!(b_fields.ends_with(",$,.THERMOMETER.);"));
    assert_eq!(ty_fields, "$,'Gauge spec',$,$,$,$,$,$,.PRESSUREGAUGE.);");
    assert!(ty_b_fields.ends_with(",$,.NOTDEFINED.);"));
    assert_eq!(assignment, format!("$,$,$,({a}),{ty});"));
    assert_eq!(association, format!("$,$,$,({a}),{flow});"));
    assert_eq!(spf.matches("=IFCRELDEFINESBYTYPE(").count(), 1);
    assert!(!spf.contains("=IFCDISTRIBUTIONPORT("));
    let mut property_sets = spf.lines().filter(|line| line.contains("=IFCPROPERTYSET("));
    assert!(property_sets
        .clone()
        .any(|line| line.contains("'ScultaSourceGeometry'")));
    assert!(property_sets.all(|line| [
        "'ScultaSourceIdentity'",
        "'ScultaSourceAppearance'",
        "'ScultaSourceGeometry'",
    ]
    .iter()
    .any(|&name| line.contains(name))));
    assert!(!spf.contains("=IFCELEMENTQUANTITY("));
}

#[test]
fn exact_enums_cover_all_released_occurrence_and_type_values() {
    for label in [
        "AMMETER",
        "COMBINED",
        "FREQUENCYMETER",
        "PHASEANGLEMETER",
        "POWERFACTORMETER",
        "PRESSUREGAUGE",
        "THERMOMETER",
        "VOLTMETER",
        "VOLTMETER_PEAK",
        "VOLTMETER_RMS",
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
        assert!(row(&spf, FIRST, "IFCFLOWINSTRUMENT").1.ends_with(&wanted));
        assert!(row(&spf, TYPE_A, "IFCFLOWINSTRUMENTTYPE")
            .1
            .ends_with(&wanted));
    }
}

#[test]
fn omission_or_null_does_not_supply_the_required_type_enum() {
    let mut m = metadata();
    m["types"][0]
        .as_object_mut()
        .unwrap()
        .remove("predefined_type");
    assert!(export(&m)
        .unwrap_err()
        .contains("required for IfcFlowInstrumentType"));
    m["types"][0]["predefined_type"] = Value::Null;
    m["types"][0]["ifc_class"] = json!("IfcFLOWINSTRUMENTTYPE");
    assert!(export(&m)
        .unwrap_err()
        .contains("required for IfcFlowInstrumentType"));
}

#[test]
fn rejects_bad_labels_and_wrong_native_type_or_role() {
    for (field, replacement, hint) in [
        (
            "/objects/0/predefined_type",
            json!("USERDEFINED"),
            "requires ObjectType",
        ),
        (
            "/objects/1/predefined_type",
            json!("PRESSURESENSOR"),
            "invalid PredefinedType",
        ),
        (
            "/types/0/predefined_type",
            json!("USERDEFINED"),
            "object_type",
        ),
        (
            "/types/0/occurrence_ids",
            json!([FLOW]),
            "expected IfcFlowInstrument",
        ),
        (
            "/flow_control_connections/0/control_element_ids",
            json!([TYPE_A]),
            "unknown object",
        ),
    ] {
        let mut m = metadata();
        let (r, key) = field.rsplit_once('/').unwrap();
        m.pointer_mut(r).unwrap()[key] = replacement;
        let error = export(&m).unwrap_err();
        assert!(error.contains(hint), "{field}: {error}");
    }
}

#[test]
fn raw_native_type_bindings_stay_typed_and_have_one_inverse() {
    let mut m = metadata();
    m["objects"][1]["predefined_type"] = Value::Null;
    m["ifc_records"] = json!([raw_binding(&[SECOND], TYPE_B)]);
    assert_eq!(
        export(&m).unwrap().matches("=IFCRELDEFINESBYTYPE(").count(),
        2
    );

    m["ifc_records"] = json!([raw_binding(&[FIRST], TYPE_B)]);
    assert!(export(&m)
        .unwrap_err()
        .contains("IsTypedBy allows at most one"));

    m["types"].as_array_mut().unwrap().push(json!({
        "id": ACTUATOR_TYPE, "ifc_class": "IfcActuatorType", "name": "Actuator", "predefined_type": "ELECTRICACTUATOR"
    }));
    m["ifc_records"] = json!([raw_binding(&[ACTUATOR, SECOND], ACTUATOR_TYPE)]);
    let failure = export(&m).unwrap_err();
    assert!(
        failure.contains("RelatingType") && failure.contains("expected IfcFlowInstrumentType"),
        "{failure}"
    );
}

#[test]
fn both_authoring_paths_reject_the_occurrence_enum_when_typed() {
    let mut m = metadata();
    m["objects"][0]["predefined_type"] = json!("PRESSUREGAUGE");
    let native = export(&m).unwrap_err();
    assert!(
        native.contains("must omit its occurrence predefined_type") && native.contains("7.2.3.7.E"),
        "{native}"
    );
    let mut m = metadata();
    m["ifc_records"] = json!([raw_binding(&[SECOND], TYPE_B)]);
    let raw = export(&m).unwrap_err();
    assert!(
        raw.contains("must omit its occurrence predefined_type") && raw.contains("ifc_records[0]"),
        "{raw}"
    );
}
