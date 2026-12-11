use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/pitched-roof/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";
const FIELD: &str = "connection_point_geometry";

fn guid(n: u32) -> String {
    format!("0r{n:020}")
}

fn fixture() -> (&'static str, Value) {
    let (scene, meta) = MODEL.split_once(START).unwrap();
    let payload = meta
        .split_once(END)
        .unwrap()
        .0
        .lines()
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    let mut model: Value = serde_json::from_str(&payload).unwrap();
    model["element_connections"] = json!([{
        "id":guid(40),"name":"Authored direct roof-eave contact point",
        "relating_id":guid(5),"related_id":guid(7),
        "connection_point_geometry":{
            "point_on_relating_element":[0,-2.5,0],
            "point_on_related_element":[0.125,0.375,0.125]
        }
    }]);
    (scene, model)
}

fn export(scene: &str, data: Value) -> Result<String, String> {
    let source = format!("{scene}{START}# {data}\n{END}\n");
    let metadata = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut evaluated = Scene::new();
    eval_script_typed(&mut evaluated, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let out = export_scene_ifc_with_data(&evaluated, &metadata, "eave.ifc")
        .map_err(|why| why.to_string())?;
    Ok(String::from_utf8(out).unwrap())
}

fn row<'a>(text: &'a str, kind: &str, n: u32) -> (&'a str, &'a str) {
    let token = format!("={kind}('{}',", guid(n));
    text.lines()
        .find_map(|line| line.split_once(&token))
        .unwrap()
}

fn point_data(text: &str) -> (&str, &str, &str) {
    let (id, fields) = text
        .lines()
        .find_map(|line| line.split_once("=IFCCONNECTIONPOINTGEOMETRY("))
        .unwrap();
    let (a, b) = fields.strip_suffix(");").unwrap().split_once(',').unwrap();
    (id, a, b)
}

fn refused(scene: &str, data: Value, field: &str, detail: &str) {
    let reason = export(scene, data).unwrap_err();
    assert!(
        reason.contains(field) && reason.contains(detail),
        "wanted {field:?} / {detail:?}; got {reason}"
    );
}

#[test]
fn emits_only_explicit_local_eave_contact_points_and_exact_endpoint_roles() {
    let (scene, data) = fixture();
    let output = export(scene, data).unwrap();
    let (geometry, a, b) = point_data(&output);
    assert!(output.contains(&format!("{a}=IFCCARTESIANPOINT((0.0,-2.5,0.0));")));
    assert!(output.contains(&format!("{b}=IFCCARTESIANPOINT((0.125,0.375,0.125));")));
    let slab = row(&output, "IFCSLAB", 5).0;
    let fascia = row(&output, "IFCCOVERING", 7).0;
    assert!(row(&output, "IFCRELCONNECTSELEMENTS", 40)
        .1
        .ends_with(&format!(",{geometry},{slab},{fascia});")));
    assert_eq!(output.matches("=IFCRELVOIDS").count(), 1);
    assert_eq!(output.matches("=IFCRELFILLS").count(), 1);
    assert!(!output.contains("=IFCRELCONNECTSWITHREALIZINGELEMENTS("));
    assert!(!output.contains("=IFCCONNECTIONPOINTECCENTRICITY("));
}

#[test]
fn leaves_related_point_or_entire_geometry_unset_on_explicit_omission() {
    let (scene, mut data) = fixture();
    data["element_connections"][0][FIELD]
        .as_object_mut()
        .unwrap()
        .remove("point_on_related_element");
    let wire = export(scene, data.clone()).unwrap();
    assert_eq!(point_data(&wire).2, "$");
    data["element_connections"][0][FIELD]["point_on_related_element"] = Value::Null;
    let wire = export(scene, data.clone()).unwrap();
    assert_eq!(point_data(&wire).2, "$");
    data["element_connections"][0][FIELD] = Value::Null;
    let null = export(scene, data.clone()).unwrap();
    data["element_connections"][0]
        .as_object_mut()
        .unwrap()
        .remove(FIELD);
    let absent = export(scene, data).unwrap();
    assert!(!absent.contains("=IFCCONNECTIONPOINTGEOMETRY("));
    assert_eq!(
        row(&null, "IFCRELCONNECTSELEMENTS", 40),
        row(&absent, "IFCRELCONNECTSELEMENTS", 40)
    );
}

#[test]
fn rejects_both_competing_forms_and_keeps_each_available_with_a_null_point() {
    let (scene, prototype) = fixture();
    for (field, body, marker) in [
        (
            "connection_geometry",
            json!({"surface_on_relating_element":{"polygon":[[0,0,0],[1,0,0],[0,1,0]]}}),
            "=IFCCONNECTIONSURFACEGEOMETRY(",
        ),
        (
            "connection_curve_geometry",
            json!({"curve_on_relating_element":[[0,0,0],[0,1,0]]}),
            "=IFCCONNECTIONCURVEGEOMETRY(",
        ),
    ] {
        let mut data = prototype.clone();
        data["element_connections"][0][field] = body;
        refused(scene, data.clone(), FIELD, "mutually exclusive");
        data["element_connections"][0][FIELD] = Value::Null;
        let wire = export(scene, data).unwrap();
        assert!(wire.contains(marker));
        assert!(!wire.contains("=IFCCONNECTIONPOINTGEOMETRY("));
    }
}

#[test]
fn refuses_non_plain_eccentricity_or_non_cartesian_point_shape() {
    let (scene, mut data) = fixture();
    data["element_connections"][0][FIELD]["eccentricity"] = json!({});
    refused(scene, data, "unknown field", "eccentricity");
    let (scene, mut data) = fixture();
    data["element_connections"][0][FIELD]["point_on_relating_element"] = json!([1, 2]);
    refused(scene, data, "invalid length", "array of length 3");
}

#[test]
fn refuses_project_unit_underflow_without_rounding_or_guessing_contact() {
    let scene = "units(\"ft\")\na=box(3,2,1,z0=0)\nb=box(3,2,1,z0=0)|move(3,0,0)\n";
    let data = json!({
        "objects":[
            {"id":guid(5),"ifc_class":"IfcSlab","select":{"kind":"part","name":"a"}},
            {"id":guid(7),"ifc_class":"IfcCovering","select":{"kind":"part","name":"b"}}
        ],
        "element_connections":[{
            "id":guid(40),"relating_id":guid(5),"related_id":guid(7),
            "connection_point_geometry":{"point_on_relating_element":[0,0,5e-324]}
        }]
    });
    refused(
        scene,
        data,
        "element_connections[0].connection_point_geometry.point_on_relating_element",
        "not representable in project units",
    );
}
