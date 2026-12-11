use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const VALVE: &str = "0B14500000000000000002";
const SENSOR: &str = "0B14500000000000000003";
const TYPE: &str = "0B14700000000000000001";
const A: &str = "0B14700000000000000002";
const B: &str = "0B14700000000000000003";
const UNKNOWN: &str = "0B14700000000000000099";

fn case() -> Value {
    json!({
        "objects":[
            {"id":VALVE,"ifc_class":"IfcValve","predefined_type":"ISOLATING",
             "select":{"kind":"part","name":"valve"}},
            {"id":SENSOR,"ifc_class":"IfcSensor","predefined_type":"PHSENSOR",
             "select":{"kind":"part","name":"sensor"}}
        ],
        "types":[{"id":TYPE,"ifc_class":"IfcValveType","name":"Reusable valve","predefined_type":"ISOLATING"}],
        "ifc_records":[
            {"entity":"IfcApproval","key":"existing-review","fields":{
                "Identifier":"SYNTH-APPROVAL-017","Name":"Existing review","Description":"Supplied record text"}},
            {"entity":"IfcApproval","key":"decoy-review","fields":{
                "Identifier":"SYNTH-APPROVAL-071","Name":"Existing review"}}
        ],
        "approval_associations":[
            {"id":A,"object_ids":[VALVE,SENSOR],"approval_ref":{"ref":"existing-review"},"name":"Installed valve and sensor"},
            {"id":B,"object_ids":[TYPE],"approval_ref":{"ref":"existing-review"},"description":"Author notes"}
        ]
    })
}

fn export(data: &Value) -> Result<String, String> {
    let source = format!(
        "units(\"mm\")\nvalve = box(55, 60, 25)\nsensor = box(12, 14, 22) | move(90, 15, 11)\n# sculta-ifc:begin v1\n# {data}\n# sculta-ifc:end\n"
    );
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "authored-approval.ifc")
        .map(|wire| String::from_utf8(wire).unwrap())
        .map_err(|why| why.to_string())
}

fn row<'a>(wire: &'a str, token: &str) -> &'a str {
    let mut rows = wire.lines().filter(|l| l.contains(token));
    let one = rows.next().expect("authored wire record");
    assert!(rows.next().is_none(), "{token}");
    one
}

fn step(line: &str) -> &str {
    line.split_once('=').unwrap().0
}

#[test]
fn separate_authored_links_reuse_one_existing_approval_and_keep_type_distinct() {
    let out = export(&case()).unwrap();
    let a = step(row(&out, "=IFCAPPROVAL('SYNTH-APPROVAL-017'"));
    let decoy = step(row(&out, "=IFCAPPROVAL('SYNTH-APPROVAL-071'"));
    assert_ne!(a, decoy);
    assert_eq!(out.matches("=IFCAPPROVAL(").count(), 2);
    assert_eq!(out.matches("=IFCRELASSOCIATESAPPROVAL(").count(), 2);
    let valve = step(row(&out, &format!("=IFCVALVE('{VALVE}'")));
    let sensor = step(row(&out, &format!("=IFCSENSOR('{SENSOR}'")));
    let typ = step(row(&out, &format!("=IFCVALVETYPE('{TYPE}'")));
    assert!(
        row(&out, &format!("=IFCRELASSOCIATESAPPROVAL('{A}'")).ends_with(&format!(
            ",'Installed valve and sensor',$,({valve},{sensor}),{a});"
        ))
    );
    assert!(row(&out, &format!("=IFCRELASSOCIATESAPPROVAL('{B}'"))
        .ends_with(&format!(",$,'Author notes',({typ}),{a});")));
    assert!(row(&out, "=IFCAPPROVAL('SYNTH-APPROVAL-017'")
        .ends_with(",'Supplied record text',$,$,$,$,$,$);"));
}

#[test]
fn absence_never_creates_any_link_or_discards_an_unused_record() {
    let mut d = case();
    d.as_object_mut().unwrap().remove("approval_associations");
    for list in [None, Some(Value::Null), Some(json!([]))] {
        let mut current = d.clone();
        if let Some(list) = list {
            current["approval_associations"] = list;
        }
        let out = export(&current).unwrap();
        assert_eq!(out.matches("=IFCAPPROVAL(").count(), 2);
        assert!(!out.contains("=IFCRELASSOCIATESAPPROVAL("));
    }
}

#[test]
fn authored_empty_label_and_description_are_distinct_from_omission() {
    let mut d = case();
    d["approval_associations"][0]["name"] = json!("");
    d["approval_associations"][1]["description"] = json!("");
    let out = export(&d).unwrap();
    let install = row(&out, &format!("=IFCRELASSOCIATESAPPROVAL('{A}'"));
    let reusable = row(&out, &format!("=IFCRELASSOCIATESAPPROVAL('{B}'"));
    assert!(install.contains(",$,'',$,("));
    assert!(reusable.contains(",$,$,'',("));
}

#[test]
fn wrong_alias_or_class_cannot_select_another_resource() {
    let mut d = case();
    d["approval_associations"][0]["approval_ref"]["ref"] = json!("Existing-review");
    let missing = export(&d).unwrap_err();
    assert!(
        missing.contains("approval_ref") && missing.contains("Existing-review"),
        "{missing}"
    );
    d["approval_associations"][0]["approval_ref"]["ref"] = json!("other-resource");
    d["ifc_records"].as_array_mut().unwrap().push(json!({
        "entity":"IfcPropertySingleValue","key":"other-resource","fields":{"Name":"Another IFC class"}
    }));
    let wrong = export(&d).unwrap_err();
    for token in ["approval_ref", "IfcPropertySingleValue", "IfcApproval"] {
        assert!(wrong.contains(token), "{wrong}");
    }
}

#[test]
fn explicit_membership_and_relation_ids_are_preserved_or_refused() {
    for (members, needle) in [
        (json!([]), "cannot be empty"),
        (json!([VALVE, VALVE]), "repeats"),
        (json!([UNKNOWN]), "unknown identifier"),
    ] {
        let mut d = case();
        d["approval_associations"][0]["object_ids"] = members;
        let err = export(&d).unwrap_err();
        assert!(err.contains("object_ids") && err.contains(needle), "{err}");
    }
    let mut d = case();
    d["approval_associations"][1]["id"] = json!(A);
    let invalid = export(&d).unwrap_err();
    assert!(
        invalid.contains("duplicates GlobalId") && invalid.contains(A),
        "{invalid}"
    );
}

#[test]
fn schema_native_branch_is_optional_and_uses_existing_keyed_approval() {
    let schema: Value = serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let property = &schema["properties"]["approval_associations"];
    assert_eq!(property["type"], json!(["array", "null"]));
    assert_eq!(property["items"]["$ref"], "#/$defs/approvalAssociation");
    let def = &schema["$defs"]["approvalAssociation"];
    assert_eq!(def["additionalProperties"], false);
    assert_eq!(def["required"].as_array().unwrap().len(), 2);
    for f in ["approval_ref", "object_ids"] {
        assert!(def["required"].as_array().unwrap().contains(&json!(f)));
    }
}
