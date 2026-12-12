use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/pitched-roof/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";
const SEAM: &str = "connection_curve_geometry";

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
    (scene, serde_json::from_str(&payload).unwrap())
}

fn input(meta: &Value) -> String {
    let (scene, _) = fixture();
    format!(
        "{scene}ridge_bracket=box(.25,.125,.125,z0=0)|move(3,1,5.625)\nridge_anchorplate=box(.125,.25,.0625,z0=0)|move(3,4,5.625)\n{START}# {meta}\n{END}\n"
    )
}

fn model() -> Value {
    let (_, mut meta) = fixture();
    meta["objects"].as_array_mut().unwrap().extend([
        json!({"id":guid(11),"ifc_class":"IfcDiscreteAccessory","predefined_type":"BRACKET",
            "select":{"kind":"part","name":"ridge_bracket"},"placement":{"origin":[3,1,5.625]}}),
        json!({"id":guid(12),"ifc_class":"IfcDiscreteAccessory","predefined_type":"ANCHORPLATE",
            "select":{"kind":"part","name":"ridge_anchorplate"},"placement":{"origin":[3,4,5.625],"rotation_deg":90}}),
    ]);
    meta["relationships"].as_array_mut().unwrap().push(json!({
        "id":guid(28),"kind":"contains","relating_id":guid(3),"related_ids":[guid(11),guid(12)]
    }));
    meta["element_connections"] = json!([{
        "id":guid(30),"relating_id":guid(5),"related_id":guid(7),
        "connection_curve_geometry":{
            "curve_on_relating_element":[[0,-2.875,0],[0,0,0],[0,2.875,0]],
            "curve_on_related_element":[[0.125,0,0.125],[0.125,2.875,0.125],[0.125,5.75,0.125]]
        }
    }]);
    meta["realizing_element_connections"] = json!([{
        "id":guid(31),"relating_id":guid(5),"related_id":guid(6),
        "realizing_element_ids":[guid(12),guid(11)],"name":"Authored ridge interface",
        "description":"Existing connectors and an explicit seam","connection_type":"Author's ridge fixing",
        "connection_curve_geometry":{
            "curve_on_relating_element":[[3.5,-2.875,2.625],[3.5,0,2.625],[3.5,2.875,2.625]],
            "curve_on_related_element":[[0,2.875,0],[0,0,0],[0,-2.875,0]]
        }
    }]);
    meta
}

fn link(meta: &mut Value) -> &mut Value {
    &mut meta["realizing_element_connections"][0]
}

fn run(source: &str) -> Result<String, String> {
    let meta = parse_model_data(source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, source).map_err(|why| why.to_string())?;
    let output = export_scene_ifc_with_data(&scene, &meta, "realized-ridge.ifc")
        .map_err(|why| why.to_string())?;
    Ok(String::from_utf8(output).unwrap())
}

fn write(meta: &Value) -> String {
    run(&input(meta)).unwrap()
}

fn find_id<'a>(wire: &'a str, class: &str, n: u32) -> &'a str {
    let marker = format!("={class}('{}',", guid(n));
    wire.lines()
        .find_map(|line| line.split_once(&marker).map(|p| p.0))
        .unwrap()
}

fn row<'a>(wire: &'a str, id: &str, class: &str) -> &'a str {
    let marker = format!("{id}={class}(");
    wire.lines()
        .find_map(|line| line.strip_prefix(&marker))
        .and_then(|line| line.strip_suffix(");"))
        .unwrap()
}

fn geometry<'a>(wire: &'a str, relation: &str) -> &'a str {
    let fields = row(wire, relation, "IFCRELCONNECTSWITHREALIZINGELEMENTS");
    fields.split(',').nth(4).unwrap()
}

fn points<'a>(wire: &'a str, polyline: &str) -> Vec<&'a str> {
    let data = row(wire, polyline, "IFCPOLYLINE");
    data.trim_matches(['(', ')'])
        .split(',')
        .map(|id| row(wire, id, "IFCCARTESIANPOINT"))
        .collect()
}

fn reject(meta: &Value, terms: &[&str]) {
    let reason = run(&input(meta)).unwrap_err();
    assert!(
        terms.iter().all(|term| reason.contains(term)),
        "wanted {terms:?}; got {reason}"
    );
}

#[test]
fn realized_ridge_keeps_both_ordered_local_curves_explicit_endpoints_and_connectors() {
    let wire = write(&model());
    let west = find_id(&wire, "IFCSLAB", 5);
    let east = find_id(&wire, "IFCSLAB", 6);
    let bracket = find_id(&wire, "IFCDISCRETEACCESSORY", 11);
    let plate = find_id(&wire, "IFCDISCRETEACCESSORY", 12);
    let relation = find_id(&wire, "IFCRELCONNECTSWITHREALIZINGELEMENTS", 31);
    let geom = geometry(&wire, relation);
    let (l, r) = row(&wire, geom, "IFCCONNECTIONCURVEGEOMETRY")
        .split_once(',')
        .unwrap();
    assert_eq!(
        points(&wire, l),
        ["(3.5,-2.875,2.625)", "(3.5,0.0,2.625)", "(3.5,2.875,2.625)"]
    );
    assert_eq!(
        points(&wire, r),
        ["(0.0,2.875,0.0)", "(0.0,0.0,0.0)", "(0.0,-2.875,0.0)"]
    );
    let line = row(&wire, relation, "IFCRELCONNECTSWITHREALIZINGELEMENTS");
    assert!(
        line.ends_with(&format!(
            ",{geom},{west},{east},({plate},{bracket}),'Author''s ridge fixing'"
        )),
        "{line}"
    );
    assert_eq!(wire.matches("=IFCCONNECTIONCURVEGEOMETRY(").count(), 2);
    assert_eq!(wire.matches("=IFCRELVOIDSELEMENT(").count(), 1);
    assert_eq!(wire.matches("=IFCRELFILLSELEMENT(").count(), 1);
}

#[test]
fn related_curve_and_the_entire_geometry_stay_unset_when_not_authored() {
    for null in [false, true] {
        let mut meta = model();
        if null {
            link(&mut meta)[SEAM]["curve_on_related_element"] = Value::Null;
        } else {
            link(&mut meta)[SEAM]
                .as_object_mut()
                .unwrap()
                .remove("curve_on_related_element");
        }
        let wire = write(&meta);
        let id = find_id(&wire, "IFCRELCONNECTSWITHREALIZINGELEMENTS", 31);
        assert!(row(&wire, geometry(&wire, id), "IFCCONNECTIONCURVEGEOMETRY").ends_with(",$"));
        link(&mut meta)[SEAM] = Value::Null;
        let wire = write(&meta);
        let id = find_id(&wire, "IFCRELCONNECTSWITHREALIZINGELEMENTS", 31);
        assert_eq!(geometry(&wire, id), "$");
        assert_eq!(wire.matches("=IFCCONNECTIONCURVEGEOMETRY(").count(), 1);
    }
}

#[test]
fn keeps_old_point_surface_and_plain_curve_separate() {
    for (field, object, entity) in [
        (
            "connection_geometry",
            json!({"point_on_relating_element":[3.5,0,2.625],
            "point_on_related_element":[0,0,0]}),
            "IFCCONNECTIONPOINTGEOMETRY",
        ),
        (
            "connection_surface_geometry",
            json!({"surface_on_relating_element":{
            "polygon":[[3.5,-1,2.5625],[3.5,1,2.5625],[3.5,1,2.6875],[3.5,-1,2.6875]]}}),
            "IFCCONNECTIONSURFACEGEOMETRY",
        ),
    ] {
        let mut meta = model();
        link(&mut meta)[SEAM] = Value::Null;
        link(&mut meta)[field] = object;
        let wire = write(&meta);
        let id = find_id(&wire, "IFCRELCONNECTSWITHREALIZINGELEMENTS", 31);
        assert!(!row(&wire, geometry(&wire, id), entity).is_empty());
        assert_eq!(wire.matches("=IFCCONNECTIONCURVEGEOMETRY(").count(), 1);
        assert!(wire.contains("=IFCRELCONNECTSELEMENTS("));
    }
}

#[test]
fn preserves_the_supplied_second_curve_without_matching_or_reordering_it() {
    let mut meta = model();
    link(&mut meta)[SEAM]["curve_on_related_element"][0][0] = json!(0.1875);
    let wire = write(&meta);
    let id = find_id(&wire, "IFCRELCONNECTSWITHREALIZINGELEMENTS", 31);
    let (_, r) = row(&wire, geometry(&wire, id), "IFCCONNECTIONCURVEGEOMETRY")
        .split_once(',')
        .unwrap();
    assert_eq!(points(&wire, r)[0], "(0.1875,2.875,0.0)");
}

#[test]
fn rejects_empty_or_repeated_points_for_either_supplied_endpoint() {
    for field in ["curve_on_relating_element", "curve_on_related_element"] {
        for (points, expected) in [
            (json!([[0, 0, 0]]), "requires at least two 3D points"),
            (json!([[1, 2, 3], [1, 2, 3]]), "repeats the previous point"),
        ] {
            let mut meta = model();
            link(&mut meta)[SEAM][field] = points;
            reject(
                &meta,
                &[
                    "realizing_element_connections[0].connection_curve_geometry",
                    field,
                    expected,
                ],
            );
        }
    }
}

#[test]
fn rejects_geometry_conflicts_and_unresolved_connectors_without_changing_old_policy() {
    for (field, object) in [
        (
            "connection_geometry",
            json!({"point_on_relating_element":[0,0,0]}),
        ),
        (
            "connection_surface_geometry",
            json!({"surface_on_relating_element":{
            "polygon":[[0,0,0],[1,0,0],[0,1,0]]}}),
        ),
    ] {
        let mut meta = model();
        link(&mut meta)[field] = object;
        reject(&meta, &[SEAM, "mutually exclusive"]);
    }
    let mut meta = model();
    link(&mut meta)["realizing_element_ids"] = json!([guid(11), guid(11)]);
    reject(&meta, &["realizing_element_ids", "repeats"]);
    link(&mut meta)["realizing_element_ids"] = json!([guid(99)]);
    reject(&meta, &["realizing_element_ids", "unknown"]);
}

#[test]
fn reuses_project_length_representability_and_compiled_connection_curve_schema() {
    let mut meta = model();
    link(&mut meta)[SEAM]["curve_on_related_element"] = json!([[0, 0, 0], [0, 1, 5e-324_f64]]);
    let out = run(&input(&meta).replace("units(\"m\")", "units(\"ft\")")).unwrap_err();
    assert!(out.contains("realizing_element_connections[0].connection_curve_geometry.curve_on_related_element[1]")
            && out.contains("not representable in project units"), "{out}");
    let schema: Value = serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let defs = &schema["$defs"];
    assert_eq!(
        defs["realizingElementConnection"]["properties"][SEAM],
        defs["elementConnection"]["properties"][SEAM]
    );
    assert_eq!(
        defs["realizingElementConnection"]["not"]["anyOf"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|rule| {
                !rule["required"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|field| field == "connection_volume_ref")
            })
            .count(),
        3
    );
}
