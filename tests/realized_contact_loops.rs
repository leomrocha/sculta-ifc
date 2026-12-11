use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FIXTURE: &str = include_str!("fixtures/realized-contact-loops/connection.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";
const RELATING: &str = "surface_on_relating_element";
const RELATED: &str = "surface_on_related_element";
const PATH: &str = "realizing_element_connections[0].connection_surface_geometry";

fn fixture() -> (&'static str, Value) {
    let (source, comment) = FIXTURE.split_once(START).unwrap();
    let data = comment
        .split_once(END)
        .unwrap()
        .0
        .lines()
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    (source, serde_json::from_str(&data).unwrap())
}

fn export(data: Value) -> Result<String, String> {
    let (prefix, _) = fixture();
    let source = format!("{prefix}{START}# {data}\n{END}\n");
    let metadata = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let out = export_scene_ifc_with_data(&scene, &metadata, "contact.ifc")
        .map_err(|why| why.to_string())?;
    Ok(String::from_utf8(out).unwrap())
}

fn relation(data: &mut Value) -> &mut Value {
    &mut data["realizing_element_connections"][0]
}

fn geometry(data: &mut Value) -> &mut Value {
    &mut relation(data)["connection_surface_geometry"]
}

fn strip_holes(data: &mut Value) {
    for name in [RELATING, RELATED] {
        geometry(data)[name]
            .as_object_mut()
            .unwrap()
            .remove("inner_boundaries");
    }
}

fn data_section(text: &str) -> String {
    text.split_once("\nDATA;\n")
        .unwrap()
        .1
        .lines()
        .map(|line| {
            let (prefix, arguments) = line.split_once("('").unwrap_or((line, ""));
            if prefix.ends_with("=IFCPROPERTYSET")
                || prefix.ends_with("=IFCRELDEFINESBYPROPERTIES")
                || prefix.ends_with("=IFCRELDECLARES")
            {
                // In this fixture, only these three supporting IFC classes
                // receive generated IDs. Keep every authored ID and attribute.
                let (_, after_id) = arguments.split_once('\'').unwrap();
                format!("{prefix}('<generated>'{after_id}")
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn assert_refusal(data: Value, where_: &str, reason: &str) {
    let why = export(data).unwrap_err();
    assert!(
        why.contains(where_) && why.contains(reason),
        "wanted {where_:?} / {reason:?}, got {why}"
    );
}

#[test]
fn emits_separate_authored_rings_and_fastener_relationship() {
    let (_, mut meta) = fixture();
    geometry(&mut meta)[RELATING]["inner_boundaries"]
        .as_array_mut()
        .unwrap()
        .push(json!([
            [0.125, 0.125, 0.25],
            [0.125, 0.375, 0.25],
            [0.375, 0.375, 0.25],
            [0.375, 0.125, 0.25],
            [0.125, 0.125, 0.25]
        ]));
    let out = export(meta).unwrap();
    let planes: Vec<_> = out
        .lines()
        .filter(|line| line.contains("=IFCCURVEBOUNDEDPLANE("))
        .collect();
    assert_eq!(planes.len(), 2);
    assert_eq!(planes[0].matches('#').count(), 5);
    assert_eq!(planes[1].matches('#').count(), 4);
    assert_eq!(out.matches("=IFCPOLYLINE(").count(), 5);
    assert!(out.contains("=IFCRELCONNECTSWITHREALIZINGELEMENTS('0C00000000000000000020'"));
    assert!(out.contains("=IFCMECHANICALFASTENER('0C00000000000000000006'"));
    assert!(!out.contains("=IFCOPENINGELEMENT("));
}

#[test]
fn absent_related_surface_and_legacy_empty_rings_are_independent() {
    let (_, mut meta) = fixture();
    geometry(&mut meta).as_object_mut().unwrap().remove(RELATED);
    let out = export(meta).unwrap();
    assert_eq!(out.matches("=IFCCURVEBOUNDEDPLANE(").count(), 1);
    assert_eq!(out.matches("=IFCPOLYLINE(").count(), 2);
    let surface = out
        .lines()
        .find(|line| line.contains("=IFCCONNECTIONSURFACEGEOMETRY("))
        .unwrap();
    assert!(surface.ends_with(",$);"));

    let (_, mut meta) = fixture();
    strip_holes(&mut meta);
    let omitted = export(meta.clone()).unwrap();
    geometry(&mut meta)[RELATING]["inner_boundaries"] = Value::Null;
    geometry(&mut meta)[RELATED]["inner_boundaries"] = json!([]);
    let empty = export(meta).unwrap();
    assert_eq!(data_section(&omitted), data_section(&empty));
    assert!(omitted
        .lines()
        .filter(|line| line.contains("=IFCCURVEBOUNDEDPLANE("))
        .all(|line| line.ends_with(",());")));
}

#[test]
fn reports_endpoint_and_ring_for_non_planar_or_tiny_input() {
    let (_, mut meta) = fixture();
    geometry(&mut meta)[RELATED]["inner_boundaries"][0][1][2] = json!(0.125);
    assert_refusal(
        meta,
        &format!("{PATH}.{RELATED}.inner_boundaries[0]"),
        "authored IFC plane",
    );

    let (_, mut meta) = fixture();
    geometry(&mut meta)[RELATING]["inner_boundaries"][0] =
        json!([[0.5, 0.5, 0.25], [0.75, 0.5, 0.25]]);
    assert_refusal(
        meta,
        &format!("{PATH}.{RELATING}.inner_boundaries[0]"),
        "at least three 3D points",
    );
}

#[test]
fn refuses_wrong_orientation_touching_nested_and_crossed_loops() {
    let (_, mut meta) = fixture();
    geometry(&mut meta)[RELATING]["inner_boundaries"][0]
        .as_array_mut()
        .unwrap()
        .reverse();
    assert_refusal(meta, &format!("{PATH}.{RELATING}"), "must be clockwise");

    let (_, mut meta) = fixture();
    geometry(&mut meta)[RELATING]["inner_boundaries"][0][0][0] = json!(0);
    assert_refusal(meta, &format!("{PATH}.{RELATING}"), "strictly inside");

    let (_, mut meta) = fixture();
    geometry(&mut meta)[RELATING]["inner_boundaries"]
        .as_array_mut()
        .unwrap()
        .push(json!([
            [0.875, 0.875, 0.25],
            [0.875, 1.125, 0.25],
            [1.125, 1.125, 0.25],
            [1.125, 0.875, 0.25]
        ]));
    assert_refusal(
        meta,
        &format!("{PATH}.{RELATING}"),
        "must not touch, intersect, or nest",
    );

    let (_, mut meta) = fixture();
    geometry(&mut meta)[RELATING]["inner_boundaries"][0] = json!([
        [0.75, 0.75, 0.25],
        [1.25, 1.25, 0.25],
        [0.75, 1.25, 0.25],
        [1.25, 0.75, 0.25]
    ]);
    assert_refusal(
        meta,
        &format!("{PATH}.{RELATING}"),
        "self-intersecting planar outline",
    );
}

#[test]
fn keeps_point_geometry_mutually_exclusive_and_interference_separate() {
    let (_, mut meta) = fixture();
    let point = json!({"point_on_relating_element":[0,0,0.25]});
    relation(&mut meta)["connection_geometry"] = point.clone();
    assert_refusal(
        meta.clone(),
        "realizing_element_connections[0]",
        "mutually exclusive IFC geometry forms",
    );
    let no_holes = geometry(&mut meta).take();
    let out = export(meta).unwrap();
    assert_eq!(out.matches("=IFCCONNECTIONPOINTGEOMETRY(").count(), 1);
    assert!(!out.contains("=IFCCURVEBOUNDEDPLANE("));

    let (_, mut meta) = fixture();
    meta["realizing_element_connections"] = json!([]);
    meta["element_interferences"] = json!([{
        "id":"0C00000000000000000020",
        "relating_id":"0C00000000000000000004",
        "related_id":"0C00000000000000000005",
        "interference_geometry":no_holes
    }]);
    assert_refusal(meta, "inner_boundaries", "unknown field");
}
