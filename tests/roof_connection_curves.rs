use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const NORTH: &str = "0000000000000000000Ra1";
const SOUTH: &str = "0000000000000000000rA1";
const ROOF: &str = "0000000000000000000Ra2";
const SPACE: &str = "0000000000000000000Ra3";
const RIDGE: &str = "0000000000000000000Ra4";

fn model() -> Value {
    json!({
        "objects":[
            {"id":ROOF,"ifc_class":"IfcRoof","predefined_type":"GABLE_ROOF"},
            {"id":NORTH,"ifc_class":"IfcSlab","predefined_type":"ROOF","select":{"kind":"part","name":"north"},
             "placement":{"origin":[0,0,12],"rotation_deg":0}},
            {"id":SOUTH,"ifc_class":"IfcSlab","predefined_type":"ROOF","select":{"kind":"part","name":"south"},
             "placement":{"origin":[1,2,13],"rotation_deg":90}},
            {"id":SPACE,"ifc_class":"IfcSpace"}
        ],
        "relationships":[{"kind":"aggregates","relating_id":ROOF,"related_ids":[NORTH,SOUTH]}],
        "element_connections":[{
            "id":RIDGE,"name":"Authored ridge seam","description":"No candidate seam calculation",
            "relating_id":NORTH,"related_id":SOUTH,
            "connection_curve_geometry":{
                "curve_on_relating_element":[[-6,0,2],[0,0,1.5],[6,0,1]],
                "curve_on_related_element":[[-2,-5.0,0],[-2,1.0,0.5],[-2,7.0,1]]
            }
        }]
    })
}

fn export(model: Value) -> Result<String, String> {
    let source = format!(
        "units(\"ft\")\nnorth=box(12,6,.3,z0=0)|rot(-25,0,0)|move(0,3,14)\nsouth=box(12,6,.3,z0=0)|rot(25,0,0)|move(0,-3,14)\n# sculta-ifc:begin v1\n# {}\n# sculta-ifc:end\n",
        serde_json::to_string(&model).unwrap()
    );
    let meta = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let out = export_scene_ifc_with_data(&scene, &meta, "roof-connection-curves.ifc")
        .map_err(|why| why.to_string())?;
    String::from_utf8(out).map_err(|why| why.to_string())
}

#[test]
fn emits_explicit_direct_ridge_curve_in_each_ordered_endpoint_frame() {
    let out = export(model()).unwrap();
    let row_id = |entity, guid| {
        let start = format!("={entity}('{guid}',");
        out.lines()
            .find_map(|line| line.split_once(&start).map(|p| p.0))
            .unwrap()
    };
    let north = row_id("IFCSLAB", NORTH);
    let south = row_id("IFCSLAB", SOUTH);
    assert!(out.contains("=IFCROOF("));
    let (geo_id, references) = out
        .lines()
        .find_map(|line| line.split_once("=IFCCONNECTIONCURVEGEOMETRY("))
        .unwrap();
    let (a, b) = references.trim_end_matches(");").split_once(',').unwrap();
    assert_ne!(a, b);
    for id in [a, b] {
        assert!(out
            .lines()
            .any(|line| line.starts_with(&format!("{id}=IFCPOLYLINE("))));
    }
    assert!(out
        .lines()
        .any(|line| line.ends_with(&format!(",{geo_id},{north},{south});"))));
    assert!(
        out.contains("IFCCARTESIANPOINT((0.0,0.0,0.45720000000000005))")
            || out.contains("IFCCARTESIANPOINT((0.0,0.0,0.4572))")
    );
    assert!(!out.contains("=IFCRELCONNECTSPATHELEMENTS("));
}

#[test]
fn optional_related_curve_and_absent_geometry_remain_unset() {
    let mut data = model();
    data["element_connections"][0]["connection_curve_geometry"]["curve_on_related_element"] =
        Value::Null;
    let out = export(data.clone()).unwrap();
    let g = out
        .lines()
        .find(|line| line.contains("=IFCCONNECTIONCURVEGEOMETRY("))
        .unwrap();
    assert!(g.ends_with(",$);"));
    data["element_connections"][0]["connection_curve_geometry"] = Value::Null;
    let out = export(data).unwrap();
    let r = out
        .lines()
        .find(|line| line.contains("=IFCRELCONNECTSELEMENTS("))
        .unwrap();
    assert!(r.contains(",$,#"));
    assert!(!out.contains("=IFCCONNECTIONCURVEGEOMETRY("));
}

#[test]
fn malformed_3d_curves_and_conflicting_representations_are_rejected() {
    let mut data = model();
    data["element_connections"][0]["connection_curve_geometry"]["curve_on_relating_element"] =
        json!([[0, 0, 0]]);
    assert!(export(data)
        .unwrap_err()
        .contains("requires at least two 3D points"));
    let mut data = model();
    data["element_connections"][0]["connection_curve_geometry"]["curve_on_related_element"] =
        json!([[0, 0, 0], [0, 0, 0]]);
    assert!(export(data)
        .unwrap_err()
        .contains("repeats the previous point"));
    let mut data = model();
    data["element_connections"][0]["connection_curve_geometry"]["curve_on_related_element"] =
        json!([[0, 0], [1, 1]]);
    assert!(export(data).is_err());
    let mut data = model();
    data["element_connections"][0]["connection_geometry"] = json!({
        "surface_on_relating_element":{"polygon":[[0,0,0],[1,0,0],[0,1,0]]}
    });
    assert!(export(data)
        .unwrap_err()
        .contains("mutually exclusive IFC geometry forms"));
    let mut data = model();
    data["element_connections"][0]["related_id"] = json!(NORTH);
    assert!(export(data).unwrap_err().contains("NoSelfReference"));
    let mut data = model();
    data["element_connections"][0]["related_id"] = json!(SPACE);
    assert!(export(data)
        .unwrap_err()
        .contains("an IfcElement is required"));
}

#[test]
fn export_does_not_silently_report_an_unrepresentable_project_coordinate() {
    let mut data = model();
    data["element_connections"][0]["connection_curve_geometry"]["curve_on_relating_element"] =
        json!([[0, 0, 0], [1, 0, 5e-324]]);
    assert!(export(data)
        .unwrap_err()
        .contains("not representable in project units"));
}
