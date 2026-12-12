use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FIRST: &str = "0R00000000000000000001";
const SECOND: &str = "0r00000000000000000001";
const THIRD: &str = "0R00000000000000000002";
const FOURTH: &str = "0r00000000000000000002";
const FIRST_DUCT: &str = "0R00000000000000000003";
const SECOND_DUCT: &str = "0r00000000000000000003";
const FITTING: &str = "0R00000000000000000004";
const RELATION: &str = "0R00000000000000000005";
const RAW_RELATION: &str = "0r00000000000000000005";

fn native_port_link() -> Value {
    json!({"id": RELATION, "relating_port_id": FIRST, "related_port_id": SECOND})
}

fn raw_port_link(from: &str, to: &str) -> Value {
    json!({"entity": "IfcRelConnectsPorts", "fields": {
        "GlobalId": RAW_RELATION, "RelatingPort": {"ref": from}, "RelatedPort": {"ref": to}
    }})
}

fn export(native: &[Value], raw: &[Value]) -> Result<String, String> {
    let model = json!({
        "objects": [
            {"id": FIRST_DUCT, "ifc_class": "IfcDuctSegment", "select": {"kind": "part", "name": "a"}},
            {"id": SECOND_DUCT, "ifc_class": "IfcDuctSegment", "select": {"kind": "part", "name": "b"}},
            {"id": FITTING, "ifc_class": "IfcDuctFitting", "select": {"kind": "part", "name": "fitting"}},
            {"id": FIRST, "ifc_class": "IfcDistributionPort", "port_flow_direction": "SOURCE",
             "placement": {"origin":[35,5,0]}},
            {"id": SECOND, "ifc_class": "IfcDistributionPort", "port_flow_direction": "SINK",
             "placement": {"origin":[40,5,0]}},
            {"id": THIRD, "ifc_class": "IfcDistributionPort"},
            {"id": FOURTH, "ifc_class": "IfcDistributionPort"}
        ],
        "relationships": [
            {"kind": "nests", "relating_id": FIRST_DUCT, "related_ids": [THIRD, FIRST]},
            {"kind": "nests", "relating_id": SECOND_DUCT, "related_ids": [SECOND, FOURTH]}
        ],
        "port_connections": native,
        "ifc_records": raw,
    });
    let text = format!(
        "units(\"mm\")\na=box(70,50,5,z0=0)\nb=box(70,50,5,z0=0) | move(90,5,0)\nfitting=box(10,8,7,at=(15,5,5))\n# sculta-ifc:begin v1\n# {model}\n# sculta-ifc:end\n"
    );
    let metadata = parse_model_data(&text).map_err(|error| error.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &text).map_err(|error| error.to_string())?;
    let bytes = export_scene_ifc_with_data(&scene, &metadata, "ducts.ifc")
        .map_err(|error| error.to_string())?;
    String::from_utf8(bytes).map_err(|error| error.to_string())
}

fn row<'a>(spf: &'a str, guid: &str, typ: &str) -> (&'a str, &'a str) {
    let token = format!("={typ}('{guid}',");
    spf.lines()
        .find_map(|line| line.split_once(&token))
        .unwrap_or_else(|| panic!("missing {token}"))
}

#[test]
fn label_text_roles_and_realizer_are_exact() {
    let mut connection = native_port_link();
    connection["name"] = json!("Joint A's Ø");
    connection["description"] = json!("Supply segment to next segment.");
    connection["realizing_element_id"] = json!(FITTING);
    let spf = export(&[connection], &[]).unwrap();
    let (a, _) = row(&spf, FIRST, "IFCDISTRIBUTIONPORT");
    let (b, _) = row(&spf, SECOND, "IFCDISTRIBUTIONPORT");
    let (f, _) = row(&spf, FITTING, "IFCDUCTFITTING");
    let (_, args) = row(&spf, RELATION, "IFCRELCONNECTSPORTS");
    assert_eq!(
        args,
        format!(r"$,'Joint A''s \X2\00D8\X0\','Supply segment to next segment.',{a},{b},{f});")
    );
    assert_eq!(spf.matches("=IFCDISTRIBUTIONPORT(").count(), 4);
    assert_eq!(spf.matches("=IFCRELNESTS(").count(), 2);
}

#[test]
fn absent_fields_and_explicit_nulls_use_same_unset_slots() {
    let mut r = native_port_link();
    for explicit in [false, true] {
        if explicit {
            r["name"] = Value::Null;
            r["description"] = Value::Null;
            r["realizing_element_id"] = Value::Null;
        }
        let spf = export(std::slice::from_ref(&r), &[]).unwrap();
        let (a, _) = row(&spf, FIRST, "IFCDISTRIBUTIONPORT");
        let (b, _) = row(&spf, SECOND, "IFCDISTRIBUTIONPORT");
        let (_, args) = row(&spf, RELATION, "IFCRELCONNECTSPORTS");
        assert_eq!(args, format!("$,$,$,{a},{b},$);"));
    }
    let spf = export(&[], &[]).unwrap();
    assert!(!spf.contains("=IFCRELCONNECTSPORTS("));
}

#[test]
fn permits_opposite_roles_and_raw_only_rows_without_changing_canonical_direction() {
    let raw = raw_port_link(SECOND, THIRD);
    let spf = export(&[native_port_link()], std::slice::from_ref(&raw)).unwrap();
    let (a, _) = row(&spf, FIRST, "IFCDISTRIBUTIONPORT");
    let (b, _) = row(&spf, SECOND, "IFCDISTRIBUTIONPORT");
    let (c, _) = row(&spf, THIRD, "IFCDISTRIBUTIONPORT");
    assert_eq!(
        row(&spf, RELATION, "IFCRELCONNECTSPORTS").1,
        format!("$,$,$,{a},{b},$);")
    );
    assert_eq!(
        row(&spf, RAW_RELATION, "IFCRELCONNECTSPORTS").1,
        format!("$,$,$,{b},{c},$);")
    );
    assert_eq!(
        export(&[], &[raw])
            .unwrap()
            .matches("=IFCRELCONNECTSPORTS(")
            .count(),
        1
    );
}

#[test]
fn rejects_both_same_role_mixed_collisions() {
    for (from, to, field, inverse) in [
        (FIRST, FOURTH, "fields.RelatingPort", "ConnectedTo"),
        (THIRD, SECOND, "fields.RelatedPort", "ConnectedFrom"),
    ] {
        let error = export(&[native_port_link()], &[raw_port_link(from, to)]).unwrap_err();
        assert!(error.contains(field) && error.contains(inverse), "{error}");
    }
}

#[test]
fn preserves_ordinary_native_port_errors_and_rejects_long_label() {
    let mut second = native_port_link();
    second["id"] = Value::Null;
    second["related_port_id"] = json!(FOURTH);
    assert!(export(&[native_port_link(), second], &[])
        .unwrap_err()
        .contains("ConnectedTo"));
    let mut wrong = native_port_link();
    wrong["realizing_element_id"] = json!(THIRD);
    assert!(export(&[wrong], &[])
        .unwrap_err()
        .contains("expected IfcElement"));
    let mut bad = native_port_link();
    bad["name"] = json!("Ω".repeat(256));
    assert!(export(&[bad], &[])
        .unwrap_err()
        .contains("IfcLabel allows at most 255 characters"));
}

const RAW_FITTING: &str = "0R00000000000000000008";
const RAW_TYPE: &str = "0R00000000000000000009";

fn existing_raw_pipe_connector(id: &str) -> Value {
    json!({"entity":"IfcPipeFitting", "key":"raw-pipe-connector", "fields":{
        "GlobalId":id, "Name":"Authored coupling", "PredefinedType":"CONNECTOR"
    }})
}

#[test]
fn reuses_the_exact_raw_ifc_element_as_native_port_connection_realizer() {
    let raw = existing_raw_pipe_connector(RAW_FITTING);
    let with_endpoint = |value: Option<Value>| {
        let mut connection = native_port_link();
        if let Some(value) = value {
            connection["realizing_element_id"] = value;
        }
        export(&[connection], std::slice::from_ref(&raw)).unwrap()
    };
    let spf = with_endpoint(Some(json!(RAW_FITTING)));
    let (a, _) = row(&spf, FIRST, "IFCDISTRIBUTIONPORT");
    let (b, _) = row(&spf, SECOND, "IFCDISTRIBUTIONPORT");
    let (f, fitting) = row(&spf, RAW_FITTING, "IFCPIPEFITTING");
    let (relation, args) = row(&spf, RELATION, "IFCRELCONNECTSPORTS");
    assert_eq!(args, format!("$,$,$,{a},{b},{f});"));
    assert!(fitting.contains("'Authored coupling'") && fitting.ends_with(",.CONNECTOR.);"));
    assert_eq!(spf.matches("=IFCPIPEFITTING(").count(), 1);
    assert_eq!(spf.matches("=IFCDISTRIBUTIONPORT(").count(), 4);
    assert_eq!(spf.matches("=IFCRELNESTS(").count(), 2);

    let no_realizer = format!("$,$,$,{a},{b},$);");
    for other in [with_endpoint(None), with_endpoint(Some(Value::Null))] {
        assert_eq!(
            row(&other, RELATION, "IFCRELCONNECTSPORTS"),
            (relation, no_realizer.as_str())
        );
        assert_eq!(row(&other, RAW_FITTING, "IFCPIPEFITTING"), (f, fitting));
    }
}

#[test]
fn checks_raw_realizer_global_id_class_uniqueness_and_existing_port_roles() {
    let mut connection = native_port_link();
    let raw = existing_raw_pipe_connector(RAW_FITTING);
    for unknown in ["raw-pipe-connector", "0R00000000000000000010"] {
        connection["realizing_element_id"] = json!(unknown);
        let problem = export(
            std::slice::from_ref(&connection),
            std::slice::from_ref(&raw),
        )
        .unwrap_err();
        assert!(
            problem.contains("realizing_element_id") && problem.contains("unknown object"),
            "{problem}"
        );
    }

    connection["realizing_element_id"] = json!(RAW_TYPE);
    let non_element = json!({"entity":"IfcPipeFittingType", "fields":{
        "GlobalId":RAW_TYPE, "Name":"Authored type", "PredefinedType":"CONNECTOR"
    }});
    let problem = export(std::slice::from_ref(&connection), &[non_element]).unwrap_err();
    assert!(
        problem.contains("realizing_element_id")
            && problem.contains("IfcPipeFittingType")
            && problem.contains("expected IfcElement"),
        "{problem}"
    );

    connection["realizing_element_id"] = json!(FITTING);
    let duplicate = existing_raw_pipe_connector(FITTING);
    let problem = export(std::slice::from_ref(&connection), &[duplicate]).unwrap_err();
    assert!(
        problem.contains("duplicates GlobalId") && problem.contains(FITTING),
        "{problem}"
    );

    connection["realizing_element_id"] = json!(RAW_FITTING);
    let overlap = raw_port_link(FIRST, FOURTH);
    let problem = export(&[connection], &[raw, overlap]).unwrap_err();
    assert!(
        problem.contains("fields.RelatingPort") && problem.contains("ConnectedTo"),
        "{problem}"
    );
}
