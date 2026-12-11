use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use serde_json::{json, Value};

const PORT: &str = "0H00000000000000000001";
const CIRCUIT: &str = "0H00000000000000000002";
const SYSTEM: &str = "0H00000000000000000003";
const SECOND: &str = "0h00000000000000000003";
const REL: &str = "0H00000000000000000004";
const REL_2: &str = "0H00000000000000000005";
const KIND: &str = "assigns_systems_to_port";

fn base() -> Value {
    json!({
        "objects":[
            {"id":PORT,"ifc_class":"IfcDistributionPort","predefined_type":"PIPE"},
            {"id":CIRCUIT,"ifc_class":"IfcDistributionCircuit","predefined_type":"HEATING"}
        ],
        "systems":[{"id":SYSTEM,"predefined_type":"DOMESTICHOTWATER"}],
        "relationships":[{"id":REL,"kind":KIND,"relating_id":PORT,"related_ids":[SYSTEM,CIRCUIT]}]
    })
}

fn export(meta: &Value) -> Result<String, String> {
    let source = format!("# sculta-ifc:begin v1\n# {meta}\n# sculta-ifc:end\n");
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let ifc = export_scene_ifc_with_data(&Scene::new(), &model, "supplies.ifc")
        .map_err(|why| why.to_string())?;
    String::from_utf8(ifc).map_err(|why| why.to_string())
}

fn row<'a>(spf: &'a str, guid: &str, ty: &str) -> (&'a str, &'a str) {
    let token = format!("={ty}('{guid}',");
    spf.lines()
        .find_map(|line| line.split_once(&token))
        .unwrap_or_else(|| panic!("missing {token}"))
}

#[test]
fn emits_the_directed_system_origin_without_other_relationships() {
    let spf = export(&base()).unwrap();
    let (port, _) = row(&spf, PORT, "IFCDISTRIBUTIONPORT");
    let (system, _) = row(&spf, SYSTEM, "IFCDISTRIBUTIONSYSTEM");
    let (circuit, _) = row(&spf, CIRCUIT, "IFCDISTRIBUTIONCIRCUIT");
    let (_, assignment) = row(&spf, REL, "IFCRELASSIGNSTOPRODUCT");
    assert_eq!(assignment, format!("$,$,$,({system},{circuit}),$,{port});"));
    for token in [
        "=IFCRELASSIGNSTOGROUP(",
        "=IFCRELCONNECTSPORTS(",
        "=IFCRELNESTS(",
    ] {
        assert!(!spf.contains(token), "invented {token}");
    }
}

#[test]
fn keeps_multiple_assignments_and_case_distinct_system_ids() {
    let mut meta = base();
    meta["systems"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":SECOND,"predefined_type":"HEATING"}));
    meta["relationships"].as_array_mut().unwrap().push(json!({
        "id":REL_2,"kind":KIND,"relating_id":PORT,"related_ids":[SECOND]
    }));
    let spf = export(&meta).unwrap();
    let (port, _) = row(&spf, PORT, "IFCDISTRIBUTIONPORT");
    let (system, _) = row(&spf, SECOND, "IFCDISTRIBUTIONSYSTEM");
    assert_eq!(
        row(&spf, REL_2, "IFCRELASSIGNSTOPRODUCT").1,
        format!("$,$,$,({system}),$,{port});")
    );
    assert_eq!(spf.matches("=IFCRELASSIGNSTOPRODUCT(").count(), 2);
}

#[test]
fn keeps_omission_inactive_and_does_not_require_a_relationship_id() {
    let mut meta = base();
    meta["relationships"][0]
        .as_object_mut()
        .unwrap()
        .remove("id");
    assert_eq!(
        export(&meta)
            .unwrap()
            .matches("=IFCRELASSIGNSTOPRODUCT(")
            .count(),
        1
    );
    meta.as_object_mut().unwrap().remove("relationships");
    assert!(!export(&meta).unwrap().contains("=IFCRELASSIGNSTOPRODUCT("));
}

#[test]
fn reports_endpoint_class_membership_and_exact_reference_errors() {
    for (field, value, reason) in [
        (
            "relating_id",
            json!(SYSTEM),
            "same object at both endpoints",
        ),
        (
            "relating_id",
            json!(CIRCUIT),
            "same object at both endpoints",
        ),
        ("related_ids", json!([]), "related_ids cannot be empty"),
        (
            "related_ids",
            json!([SYSTEM, SYSTEM]),
            "related_ids repeats",
        ),
        (
            "related_ids",
            json!([SECOND]),
            "references unknown identifier",
        ),
    ] {
        let mut meta = base();
        meta["relationships"][0][field] = value;
        let error = export(&meta).unwrap_err();
        assert!(error.contains(reason), "{error}");
    }
    let mut meta = base();
    meta["relationships"][0]["relating_id"] = json!(SYSTEM);
    meta["relationships"][0]["related_ids"] = json!([CIRCUIT]);
    assert!(export(&meta)
        .unwrap_err()
        .contains("requires an IfcDistributionPort"));
    meta["objects"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":SECOND,"ifc_class":"IfcWall"}));
    meta["relationships"][0]["relating_id"] = json!(PORT);
    meta["relationships"][0]["related_ids"] = json!([SECOND]);
    assert!(export(&meta)
        .unwrap_err()
        .contains("requires an IfcDistributionSystem or IfcDistributionCircuit"));
}

#[test]
fn schema_driven_assignment_retains_general_product_endpoint() {
    let mut data = base();
    data.as_object_mut().unwrap().remove("relationships");
    data["objects"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":SECOND,"ifc_class":"IfcWall"}));
    data["ifc_records"] = json!([{"entity":"IfcRelAssignsToProduct","fields":{
        "GlobalId":REL,"RelatedObjects":[{"ref":CIRCUIT}],"RelatingProduct":{"ref":SECOND}
    }}]);
    let spf = export(&data).unwrap();
    let (wall, _) = row(&spf, SECOND, "IFCWALL");
    let (circuit, _) = row(&spf, CIRCUIT, "IFCDISTRIBUTIONCIRCUIT");
    assert_eq!(
        row(&spf, REL, "IFCRELASSIGNSTOPRODUCT").1,
        format!("$,$,$,({circuit}),$,{wall});")
    );
}
