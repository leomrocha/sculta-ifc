use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FIRST: &str = "0C00000000000000000001";
const SECOND: &str = "0c00000000000000000001";
const TYPE_A: &str = "0C00000000000000000002";
const TYPE_B: &str = "0c00000000000000000002";
const ASSIGN_A: &str = "0C00000000000000000003";
const SENSOR: &str = "0C00000000000000000004";
const LINK: &str = "0C00000000000000000005";
const PORT: &str = "0C00000000000000000006";
const WRONG_TYPE: &str = "0C00000000000000000007";

fn metadata() -> Value {
    json!({
        "objects": [
            {"id":FIRST, "ifc_class":"IfcCondenser", "tag":"Condenser A",
             "select":{"kind":"part","name":"a"}},
            {"id":SECOND, "ifc_class":"IfcCondenser", "predefined_type":"WATERCOOLED",
             "select":{"kind":"part","name":"b"}},
            {"id":SENSOR, "ifc_class":"IfcSensor", "predefined_type":"TEMPERATURESENSOR"}
        ],
        "types": [
            {"id":TYPE_A, "ifc_class":"IfcCondenserType", "name":"Air-cooled",
             "predefined_type":"AIRCOOLED", "relationship_id":ASSIGN_A,"occurrence_ids":[FIRST]},
            {"id":TYPE_B, "ifc_class":"IfcCondenserType", "name":"Unassigned", "predefined_type":"NOTDEFINED"}
        ],
        "flow_control_connections": [
            {"id":LINK, "flow_element_id":FIRST, "control_element_ids":[SENSOR]}
        ]
    })
}

fn export(metadata: &Value) -> Result<String, String> {
    let source = format!(
        "units(\"mm\")\na=box(80,48,32,at=(15,5,50))\nb=box(95,40,30,at=(185,5,50))\n# sculta-ifc:begin v1\n# {metadata}\n# sculta-ifc:end\n"
    );
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let ifc = export_scene_ifc_with_data(&scene, &model, "condenser.ifc")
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
    json!({"entity":"IfcRelDefinesByType","fields":{
        "RelatedObjects":[{"ref":product}], "RelatingType":{"ref":ty}
    }})
}

#[test]
fn emits_typed_and_untyped_condensers_without_inferred_content() {
    let spf = export(&metadata()).unwrap();
    let (a, a_fields) = row(&spf, FIRST, "IFCCONDENSER");
    let (_, b_fields) = row(&spf, SECOND, "IFCCONDENSER");
    let (ty, ty_fields) = row(&spf, TYPE_A, "IFCCONDENSERTYPE");
    let (_, ty_b_fields) = row(&spf, TYPE_B, "IFCCONDENSERTYPE");
    let (_, assignment) = row(&spf, ASSIGN_A, "IFCRELDEFINESBYTYPE");
    let (ctrl, _) = row(&spf, SENSOR, "IFCSENSOR");
    let (_, association) = row(&spf, LINK, "IFCRELFLOWCONTROLELEMENTS");
    assert!(a_fields.ends_with(",'Condenser A',$);"));
    assert!(b_fields.ends_with(",$,.WATERCOOLED.);"));
    assert_eq!(ty_fields, "$,'Air-cooled',$,$,$,$,$,$,.AIRCOOLED.);");
    assert!(ty_b_fields.ends_with(",$,.NOTDEFINED.);"));
    assert_eq!(assignment, format!("$,$,$,({a}),{ty});"));
    assert_eq!(association, format!("$,$,$,({ctrl}),{a});"));
    assert_eq!(spf.matches("=IFCRELDEFINESBYTYPE(").count(), 1);
    assert!(!spf.contains("=IFCDISTRIBUTIONPORT("));
    assert!(!spf.contains("=IFCELEMENTQUANTITY("));
    assert!(spf
        .lines()
        .filter(|l| l.contains("=IFCPROPERTYSET("))
        .all(|line| [
            "'ScultaSourceIdentity'",
            "'ScultaSourceAppearance'",
            "'ScultaSourceGeometry'"
        ]
        .iter()
        .any(|name| line.contains(name))));
}

#[test]
fn keeps_explicit_authored_port_and_allows_omitted_untyped_enum() {
    let mut m = metadata();
    m["objects"][1]["predefined_type"] = Value::Null;
    m["objects"].as_array_mut().unwrap().push(json!({
        "id":PORT, "ifc_class":"IfcDistributionPort",
        "placement":{"origin":[9,11,13]}, "port_flow_direction":"SOURCE"
    }));
    m["relationships"] = json!([{"kind":"nests","relating_id":FIRST,"related_ids":[PORT]}]);
    let spf = export(&m).unwrap();
    let (_, b_fields) = row(&spf, SECOND, "IFCCONDENSER");
    let (port, port_fields) = row(&spf, PORT, "IFCDISTRIBUTIONPORT");
    let (owner, _) = row(&spf, FIRST, "IFCCONDENSER");
    assert!(b_fields.ends_with(",$,$);"));
    assert!(port_fields.ends_with(",.SOURCE.,$,$);"));
    assert!(spf
        .lines()
        .any(|l| l.contains("=IFCRELNESTS(") && l.ends_with(&format!(",{owner},({port}));"))));
    assert_eq!(spf.matches("=IFCDISTRIBUTIONPORT(").count(), 1);
}

#[test]
fn exact_released_enums_work_on_occurrence_and_type() {
    for label in [
        "AIRCOOLED",
        "EVAPORATIVECOOLED",
        "WATERCOOLED",
        "WATERCOOLEDBRAZEDPLATE",
        "WATERCOOLEDSHELLCOIL",
        "WATERCOOLEDSHELLTUBE",
        "WATERCOOLEDTUBEINTUBE",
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
            m["objects"][0]["object_type"] = json!("authored occurrence");
            m["types"][0]["element_type"] = json!("authored type");
        }
        let spf = export(&m).unwrap();
        let wanted = format!(",.{label}.);");
        assert!(row(&spf, FIRST, "IFCCONDENSER").1.ends_with(&wanted));
        assert!(row(&spf, TYPE_A, "IFCCONDENSERTYPE").1.ends_with(&wanted));
    }
}

#[test]
fn a_condenser_type_enum_is_explicit_and_the_control_role_cannot_reverse() {
    let mut m = metadata();
    m["types"][0]
        .as_object_mut()
        .unwrap()
        .remove("predefined_type");
    assert!(export(&m)
        .unwrap_err()
        .contains("required for IfcCondenserType"));
    m["types"][0]["predefined_type"] = Value::Null;
    m["types"][0]["ifc_class"] = json!("IfcCONDENSERTYPE");
    assert!(export(&m)
        .unwrap_err()
        .contains("required for IfcCondenserType"));
    for (field, replacement, hint) in [
        (
            "/objects/1/predefined_type",
            json!("USERDEFINED"),
            "requires ObjectType",
        ),
        (
            "/objects/1/predefined_type",
            json!("aircooled"),
            "requires an exact upper-case IFC enum label",
        ),
        (
            "/types/0/predefined_type",
            json!("USERDEFINED"),
            "element_type",
        ),
        (
            "/types/0/occurrence_ids",
            json!([SENSOR]),
            "expected IfcCondenser",
        ),
        (
            "/flow_control_connections/0/flow_element_id",
            json!(SENSOR),
            "requires IfcDistributionFlowElement",
        ),
        (
            "/flow_control_connections/0/control_element_ids",
            json!([SECOND]),
            "requires IfcDistributionControlElement",
        ),
    ] {
        let mut m = metadata();
        let (obj, key) = field.rsplit_once('/').unwrap();
        m.pointer_mut(obj).unwrap()[key] = replacement;
        let error = export(&m).unwrap_err();
        assert!(error.contains(hint), "{field}: {error}");
    }
}

#[test]
fn exact_type_identity_and_enum_exclusion_also_apply_through_raw_assignments() {
    let mut m = metadata();
    m["objects"][1]["predefined_type"] = Value::Null;
    m["ifc_records"] = json!([raw_binding(SECOND, TYPE_B)]);
    assert_eq!(
        export(&m).unwrap().matches("=IFCRELDEFINESBYTYPE(").count(),
        2
    );
    m["ifc_records"] = json!([raw_binding(FIRST, TYPE_B)]);
    assert!(export(&m)
        .unwrap_err()
        .contains("IsTypedBy allows at most one"));
    m["types"].as_array_mut().unwrap().push(json!({
        "id":WRONG_TYPE,"ifc_class":"IfcFlowInstrumentType","name":"Meter", "predefined_type":"THERMOMETER"
    }));
    m["ifc_records"] = json!([raw_binding(SECOND, WRONG_TYPE)]);
    let error = export(&m).unwrap_err();
    assert!(
        error.contains("RelatingType") && error.contains("expected IfcCondenserType"),
        "{error}"
    );

    let mut m = metadata();
    m["objects"][0]["predefined_type"] = json!("AIRCOOLED");
    let error = export(&m).unwrap_err();
    assert!(
        error.contains("must omit its occurrence predefined_type") && error.contains("7.5.3.17.D"),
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
