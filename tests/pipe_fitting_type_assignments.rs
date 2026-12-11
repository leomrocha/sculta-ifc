use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FIRST: &str = "0P00000000000000000001";
const SECOND: &str = "0p00000000000000000001";
const TYPE_A: &str = "0P00000000000000000002";
const TYPE_B: &str = "0p00000000000000000002";
const ASSIGN_A: &str = "0P00000000000000000003";
const SENSOR: &str = "0P00000000000000000004";
const LINK: &str = "0P00000000000000000005";
const PORT: &str = "0P00000000000000000006";
const WRONG_TYPE: &str = "0P00000000000000000007";
const SYSTEM: &str = "0P00000000000000000008";
const MEMBER: &str = "0P00000000000000000009";

fn metadata() -> Value {
    json!({
        "objects": [
            {"id":FIRST, "ifc_class":"IfcPipeFitting", "tag":"Fitting A",
             "select":{"kind":"part","name":"a"}},
            {"id":SECOND, "ifc_class":"IfcPipeFitting", "predefined_type":"BEND",
             "select":{"kind":"part","name":"b"}},
            {"id":SENSOR, "ifc_class":"IfcSensor", "predefined_type":"TEMPERATURESENSOR"}
        ],
        "types": [
            {"id":TYPE_A, "ifc_class":"IfcPipeFittingType", "name":"Typed transition A",
             "predefined_type":"TRANSITION", "relationship_id":ASSIGN_A,"occurrence_ids":[FIRST]},
            {"id":TYPE_B, "ifc_class":"IfcPipeFittingType", "name":"Unassigned", "predefined_type":"NOTDEFINED"}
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
    let ifc = export_scene_ifc_with_data(&scene, &model, "pipe_fitting.ifc")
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
fn emits_typed_and_untyped_pipe_fittings_without_inferred_content() {
    let spf = export(&metadata()).unwrap();
    let (a, a_fields) = row(&spf, FIRST, "IFCPIPEFITTING");
    let (_, b_fields) = row(&spf, SECOND, "IFCPIPEFITTING");
    let (ty, ty_fields) = row(&spf, TYPE_A, "IFCPIPEFITTINGTYPE");
    let (_, ty_b_fields) = row(&spf, TYPE_B, "IFCPIPEFITTINGTYPE");
    let (_, assignment) = row(&spf, ASSIGN_A, "IFCRELDEFINESBYTYPE");
    let (ctrl, _) = row(&spf, SENSOR, "IFCSENSOR");
    let (_, association) = row(&spf, LINK, "IFCRELFLOWCONTROLELEMENTS");
    assert!(a_fields.ends_with(",'Fitting A',$);"));
    assert!(b_fields.ends_with(",$,.BEND.);"));
    assert_eq!(
        ty_fields,
        "$,'Typed transition A',$,$,$,$,$,$,.TRANSITION.);"
    );
    assert!(ty_b_fields.ends_with(",$,.NOTDEFINED.);"));
    assert_eq!(assignment, format!("$,$,$,({a}),{ty});"));
    assert_eq!(association, format!("$,$,$,({ctrl}),{a});"));
    assert_eq!(spf.matches("=IFCRELDEFINESBYTYPE(").count(), 1);
    assert!(!spf.contains("=IFCDISTRIBUTIONPORT("));
    assert!(!spf.contains("=IFCELEMENTQUANTITY("));
    assert!(!spf.contains("=IFCDISTRIBUTIONSYSTEM("));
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
fn keeps_authored_port_and_ordered_system_members_and_allows_untyped_enum_omission() {
    let mut m = metadata();
    m["objects"][1]["predefined_type"] = Value::Null;
    m["objects"].as_array_mut().unwrap().push(json!({
        "id":PORT, "ifc_class":"IfcDistributionPort",
        "placement":{"origin":[9,11,13]}, "port_flow_direction":"SOURCE"
    }));
    m["relationships"] = json!([{"kind":"nests","relating_id":FIRST,"related_ids":[PORT]}]);
    m["systems"] = json!([{
        "id":SYSTEM, "assignment_id":MEMBER, "name":"Authored HVAC system",
        "predefined_type":"DOMESTICCOLDWATER", "member_ids":[SECOND,FIRST]
    }]);
    let spf = export(&m).unwrap();
    let (b, b_fields) = row(&spf, SECOND, "IFCPIPEFITTING");
    let (port, port_fields) = row(&spf, PORT, "IFCDISTRIBUTIONPORT");
    let (owner, _) = row(&spf, FIRST, "IFCPIPEFITTING");
    assert!(b_fields.ends_with(",$,$);"));
    assert!(port_fields.ends_with(",.SOURCE.,$,$);"));
    assert!(spf
        .lines()
        .any(|l| l.contains("=IFCRELNESTS(") && l.ends_with(&format!(",{owner},({port}));"))));
    assert_eq!(spf.matches("=IFCDISTRIBUTIONPORT(").count(), 1);
    let (system, fields) = row(&spf, SYSTEM, "IFCDISTRIBUTIONSYSTEM");
    assert!(fields.ends_with(",.DOMESTICCOLDWATER.);"));
    let (_, member_fields) = row(&spf, MEMBER, "IFCRELASSIGNSTOGROUP");
    assert_eq!(member_fields, format!("$,$,$,({b},{owner}),$,{system});"));
}

#[test]
fn exact_released_enums_work_on_occurrence_and_type() {
    for label in [
        "BEND",
        "CONNECTOR",
        "ENTRY",
        "EXIT",
        "JUNCTION",
        "OBSTRUCTION",
        "TRANSITION",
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
        assert!(row(&spf, FIRST, "IFCPIPEFITTING").1.ends_with(&wanted));
        assert!(row(&spf, TYPE_A, "IFCPIPEFITTINGTYPE").1.ends_with(&wanted));
    }
}

#[test]
fn a_pipe_fitting_type_enum_is_explicit_and_the_control_role_cannot_reverse() {
    let mut m = metadata();
    m["types"][0]
        .as_object_mut()
        .unwrap()
        .remove("predefined_type");
    assert!(export(&m)
        .unwrap_err()
        .contains("required for IfcPipeFittingType"));
    m["types"][0]["predefined_type"] = Value::Null;
    m["types"][0]["ifc_class"] = json!("IfcPIPEFITTINGTYPE");
    assert!(export(&m)
        .unwrap_err()
        .contains("required for IfcPipeFittingType"));
    for (field, replacement, hint) in [
        (
            "/objects/1/predefined_type",
            json!("USERDEFINED"),
            "requires ObjectType",
        ),
        (
            "/objects/1/predefined_type",
            json!("transition"),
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
            "expected IfcPipeFitting",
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
        "id":WRONG_TYPE,"ifc_class":"IfcDuctFittingType","name":"Duct transition", "predefined_type":"TRANSITION"
    }));
    m["ifc_records"] = json!([raw_binding(SECOND, WRONG_TYPE)]);
    let error = export(&m).unwrap_err();
    assert!(
        error.contains("RelatingType") && error.contains("expected IfcPipeFittingType"),
        "{error}"
    );

    let mut m = metadata();
    m["objects"][0]["predefined_type"] = json!("TRANSITION");
    let error = export(&m).unwrap_err();
    assert!(
        error.contains("must omit its occurrence predefined_type") && error.contains("7.5.3.49.D"),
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
