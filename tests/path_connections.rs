use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FIRST: &str = "0000000000000000000011";
const SECOND: &str = "0000000000000000000012";
const SPACE: &str = "0000000000000000000013";

fn connection() -> Value {
    json!({
        "id":"0000000000000000000020","relating_id":FIRST,"related_id":SECOND,
        "relating_connection_type":"ATPATH","related_connection_type":"ATEND",
        "relating_priorities":[100,33,0],"related_priorities":[71],
        "connection_geometry":{"curve_on_relating_element":[[2,0],[2,0.2]],
                              "curve_on_related_element":[[0,0],[0.2,0]]}
    })
}

fn export(c: Value) -> Result<String, String> {
    let v = json!({"objects":[
        {"id":FIRST,"ifc_class":"IfcWall","select":{"kind":"part","name":"first"}},
        {"id":SECOND,"ifc_class":"IfcWall","select":{"kind":"part","name":"second"}},
        {"id":SPACE,"ifc_class":"IfcSpace"}
    ],"path_connections":[c]});
    let source = format!(
        "units(\"m\")\nfirst=box(4,.2,3,z0=0)\nsecond=box(2,.2,3,z0=0)\n# sculta-ifc:begin v1\n# {}\n# sculta-ifc:end\n",
        serde_json::to_string(&v).unwrap(),
    );
    let meta = parse_model_data(&source).map_err(|e| e.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|e| e.to_string())?;
    let b = export_scene_ifc_with_data(&scene, &meta, "walls.ifc").map_err(|e| e.to_string())?;
    String::from_utf8(b).map_err(|e| e.to_string())
}

#[test]
fn exact_ifc_order_for_path_types_priorities_and_two_local_curves() {
    let result = export(connection()).unwrap();
    let mut rel = result
        .lines()
        .filter(|l| l.contains("=IFCRELCONNECTSPATHELEMENTS("));
    let line = rel.next().unwrap();
    assert!(
        line.ends_with(",(100,33,0),(71),.ATEND.,.ATPATH.);"),
        "{line}"
    );
    assert!(rel.next().is_none());
    assert_eq!(result.matches("IFCCONNECTIONCURVEGEOMETRY(").count(), 1);
    assert_eq!(result.matches("IFCPOLYLINE(").count(), 2);
}

#[test]
fn preserves_omitted_connection_geometry_and_priority_lists() {
    let mut c = connection();
    for field in [
        "connection_geometry",
        "relating_priorities",
        "related_priorities",
    ] {
        c.as_object_mut().unwrap().remove(field);
    }
    let result = export(c).unwrap();
    assert!(!result.contains("IFCCONNECTIONCURVEGEOMETRY("));
    assert!(result.contains(",(),(),.ATEND.,.ATPATH.);"));
}

#[test]
fn rejects_bad_endpoints_priorities_or_curve_arity() {
    let mut c = connection();
    c["related_id"] = json!(FIRST);
    assert!(export(c).unwrap_err().contains("NoSelfReference"));
    let mut c = connection();
    c["related_id"] = json!(SPACE);
    assert!(export(c).unwrap_err().contains("an IfcElement is required"));
    let mut c = connection();
    c["relating_priorities"] = json!([101]);
    assert!(export(c)
        .unwrap_err()
        .contains("NormalizedRelatingPriorities"));
    let mut c = connection();
    c["connection_geometry"]["curve_on_related_element"] = json!([[0, 0]]);
    assert!(export(c)
        .unwrap_err()
        .contains("requires at least two 2D points"));
}
