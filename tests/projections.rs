use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const HOST: &str = "0000000000000000000011";
const PROJECTION: &str = "0000000000000000000012";
const OTHER: &str = "0000000000000000000013";
const STOREY: &str = "0000000000000000000014";
const LINK: &str = "0000000000000000000020";

fn model() -> Value {
    json!({
        "objects": [
            {"id": HOST, "ifc_class": "IfcWall", "select":{"kind":"part","name":"wall"}},
            {"id": PROJECTION, "ifc_class": "IfcProjectionElement", "predefined_type":"USERDEFINED",
             "object_type":"Pilaster", "tag":"P-01", "select":{"kind":"part","name":"pilaster"}},
            {"id": OTHER, "ifc_class": "IfcWall", "select":{"kind":"part","name":"other"}},
            {"id": STOREY, "ifc_class": "IfcBuildingStorey"}
        ],
        "relationships":[{"kind":"contains","relating_id":STOREY,"related_ids":[HOST,OTHER]}],
        "projections":[{"id":LINK,"host_id":HOST,"projection_id":PROJECTION,"name":"East pilaster"}]
    })
}

fn export(meta: Value) -> Result<String, String> {
    let source = format!(
        "units(\"m\")\nwall=box(4,.2,3,z0=0)\npilaster=box(.3,.4,3,z0=0) | move(1,.2,0)\nother=box(4,.2,3,z0=0) | move(0,4,0)\n# sculta-ifc:begin v1\n# {}\n# sculta-ifc:end\n",
        serde_json::to_string(&meta).unwrap(),
    );
    let meta = parse_model_data(&source).map_err(|e| e.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|e| e.to_string())?;
    let out =
        export_scene_ifc_with_data(&scene, &meta, "pilaster.ifc").map_err(|e| e.to_string())?;
    String::from_utf8(out).map_err(|e| e.to_string())
}

#[test]
fn emits_projection_class_and_exact_relationship_endpoints() {
    let spf = export(model()).unwrap();
    let row_id = |guid: &str, entity: &str| {
        let prefix = format!("={entity}('{guid}',");
        spf.lines()
            .find_map(|line| line.split_once(&prefix).map(|(id, _)| id))
            .unwrap_or_else(|| panic!("missing {prefix}"))
    };
    let wall = row_id(HOST, "IFCWALL");
    let other = row_id(OTHER, "IFCWALL");
    let projection = row_id(PROJECTION, "IFCPROJECTIONELEMENT");
    let line = spf
        .lines()
        .find(|line| line.starts_with(&format!("{}=", row_id(LINK, "IFCRELPROJECTSELEMENT"))))
        .unwrap();
    assert!(
        line.ends_with(&format!(",'East pilaster',$,{wall},{projection});")),
        "{line}"
    );
    assert!(spf.contains("'P-01',.USERDEFINED.);"));
    let contain = spf
        .lines()
        .find(|l| l.contains("=IFCRELCONTAINEDINSPATIALSTRUCTURE("))
        .unwrap();
    assert!(contain.contains(&format!("({wall},{other})")));
    assert!(!spf.contains("=IFCBOOLEANRESULT("));
    assert!(!spf.contains("=IFCBOOLEANCLIPPINGRESULT("));
    assert_eq!(spf.matches("=IFCPROJECTIONELEMENT(").count(), 1);
    assert_eq!(spf.matches("=IFCRELPROJECTSELEMENT(").count(), 1);
}

#[test]
fn omitted_projection_metadata_leaves_whole_model_unchanged_in_scope() {
    let mut m = model();
    m.as_object_mut().unwrap().remove("projections");
    m["objects"][1]["ifc_class"] = json!("IfcBuildingElementProxy");
    m["objects"][1]
        .as_object_mut()
        .unwrap()
        .remove("predefined_type");
    let s = export(m).unwrap();
    assert_eq!(s.matches("=IFCWALL(").count(), 2);
    assert_eq!(s.matches("=IFCBUILDINGELEMENTPROXY(").count(), 1);
    assert!(!s.contains("=IFCRELPROJECTSELEMENT("));
}

#[test]
fn rejects_an_orphan_second_host_self_link_and_spatial_containment() {
    let mut m = model();
    m["projections"] = json!([]);
    assert!(export(m).unwrap_err().contains("one link in projections"));
    let mut m = model();
    let second = json!({"projection_id":PROJECTION,"host_id":OTHER});
    m["projections"].as_array_mut().unwrap().push(second);
    assert!(export(m).unwrap_err().contains("already has a host"));
    let mut m = model();
    m["projections"][0]["host_id"] = json!(PROJECTION);
    assert!(export(m).unwrap_err().contains("must be distinct"));
    let mut m = model();
    m["relationships"][0]["related_ids"] = json!([HOST, OTHER, PROJECTION]);
    assert!(export(m)
        .unwrap_err()
        .contains("IfcFeatureElement.NotContained"));
}

#[test]
fn rejects_wrong_classes_and_mixed_route_duplicates() {
    let mut m = model();
    m["projections"][0]["host_id"] = json!(STOREY);
    assert!(export(m).unwrap_err().contains("an IfcElement is required"));
    let mut m = model();
    m["projections"][0]["projection_id"] = json!(OTHER);
    assert!(export(m)
        .unwrap_err()
        .contains("requires ifc_class IfcProjectionElement"));
    let mut m = model();
    m["ifc_records"] = json!([{"entity":"IfcRelProjectsElement","fields":{
        "RelatingElement":{"ref":OTHER},"RelatedFeatureElement":{"ref":PROJECTION}}}]);
    assert!(export(m)
        .unwrap_err()
        .contains("conflicts with a native projection"));
}
