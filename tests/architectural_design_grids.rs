use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/architectural-design-grids/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const PLAN: &str = "0F00000000000000000050";
const TRIANGULAR: &str = "0F00000000000000000052";
const CONTAINS: &str = "0F00000000000000000051";
const STOREY: &str = "0F00000000000000000003";

fn metadata() -> Value {
    let (_, annotated) = MODEL.split_once(START).unwrap();
    let payload = annotated.split_once("# sculta-ifc:end").unwrap().0;
    let text = payload
        .lines()
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    serde_json::from_str(&text).unwrap()
}

fn run(metadata: &Value) -> Result<String, String> {
    let (script, _) = MODEL.split_once(START).unwrap();
    let source = format!("{script}{START}# {metadata}\n# sculta-ifc:end\n");
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let contents =
        export_scene_ifc_with_data(&scene, &model, "house.ifc").map_err(|why| why.to_string())?;
    String::from_utf8(contents).map_err(|why| why.to_string())
}

fn row<'a>(spf: &'a str, class: &str, key: &str) -> (&'a str, &'a str) {
    let token = format!("={class}('{key}',");
    spf.lines()
        .find_map(|line| line.split_once(&token))
        .unwrap_or_else(|| panic!("missing {token}"))
}

fn object<'a>(m: &'a mut Value, id: &str) -> &'a mut Value {
    m["objects"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|obj| obj["id"] == id)
        .unwrap()
}

#[test]
fn emits_ordered_authored_axes_without_forcing_a_body_or_standalone_containment() {
    let spf = run(&metadata()).unwrap();
    let (a, a_fields) = row(&spf, "IFCGRIDAXIS", "A");
    let (b, b_fields) = row(&spf, "IFCGRIDAXIS", "B");
    let (one, one_fields) = row(&spf, "IFCGRIDAXIS", "1");
    let (two, two_fields) = row(&spf, "IFCGRIDAXIS", "2");
    let (plan, plan_fields) = row(&spf, "IFCGRID", PLAN);
    assert!(a_fields.ends_with(",.T.);"));
    assert!(b_fields.ends_with(",.F.);"));
    assert!(one_fields.ends_with(",.T.);"));
    assert!(two_fields.ends_with(",.F.);"));
    assert!(plan_fields.ends_with(&format!(",$,({a},{b}),({one},{two}),$,.RECTANGULAR.);")));
    let (t, _) = row(&spf, "IFCGRIDAXIS", "T");
    let (empty, _) = row(&spf, "IFCGRIDAXIS", "");
    let (unknown, _) = spf
        .lines()
        .find_map(|line| line.split_once("=IFCGRIDAXIS($,"))
        .unwrap();
    let (tri, tri_fields) = row(&spf, "IFCGRID", TRIANGULAR);
    assert!(tri_fields.ends_with(&format!(",$,({t}),({unknown}),({empty}),.TRIANGULAR.);")));
    let (storey, _) = row(&spf, "IFCBUILDINGSTOREY", STOREY);
    let (_, rel) = row(&spf, "IFCRELCONTAINEDINSPATIALSTRUCTURE", CONTAINS);
    assert_eq!(rel, format!("$,$,$,({plan}),{storey});"));
    assert!(!spf.lines().any(|line| {
        line.contains("=IFCRELCONTAINEDINSPATIALSTRUCTURE(") && line.contains(&format!("({tri})"))
    }));
    assert_eq!(spf.matches("=IFCGRIDAXIS(").count(), 7);
    assert_eq!(spf.matches("=IFCGRID(").count(), 2);
    assert!(!spf.contains("=IFCGRIDPLACEMENT("));
}

#[test]
fn optional_w_type_and_labels_are_written_only_as_authored() {
    let mut m = metadata();
    let grid = object(&mut m, PLAN);
    grid["grid_axes"]["w"] = Value::Null;
    grid["predefined_type"] = Value::Null;
    grid["grid_axes"]["u"][0]["axis_tag"] = json!(" B ");
    grid["grid_axes"]["u"][1]["axis_tag"] = json!(" B ");
    let text = run(&m).unwrap();
    assert!(row(&text, "IFCGRID", PLAN).1.ends_with("),$,$);"));
    assert_eq!(text.matches("=IFCGRIDAXIS(' B ',").count(), 2);
    assert_eq!(text.matches("=IFCGRIDAXIS(").count(), 7);
}

#[test]
fn refuses_missing_placement_and_unrepresentable_axis_input() {
    let base = metadata();
    for (key, value, needle) in [
        (
            "placement",
            Value::Null,
            "IfcPositioningElement.HasPlacement",
        ),
        (
            "grid_axes",
            Value::Null,
            "needs authored U and V axis lists",
        ),
        (
            "predefined_type",
            json!("PARALLEL"),
            "invalid PredefinedType",
        ),
    ] {
        let mut m = base.clone();
        object(&mut m, PLAN)[key] = value;
        let error = run(&m).unwrap_err();
        assert!(error.contains(needle), "{error}");
    }

    for (list, value, needle) in [
        ("u", json!([]), "grid_axes.u"),
        ("w", json!([]), "grid_axes.w"),
        ("v", json!([{"points":[[0,0],[1,1]]}]), "same_sense"),
        (
            "v",
            json!([{"points":[[0,0]],"same_sense":false}]),
            "needs at least two points",
        ),
        (
            "v",
            json!([{"points":[[0,0,1],[1,1,1]],"same_sense":true}]),
            "expected exactly two coordinates",
        ),
    ] {
        let mut m = base.clone();
        object(&mut m, PLAN)["grid_axes"][list] = value;
        let error = run(&m).unwrap_err();
        assert!(error.contains(needle), "{error}");
    }
    let mut m = base;
    object(&mut m, PLAN)["ifc_class"] = json!("IfcBuilding");
    assert!(run(&m)
        .unwrap_err()
        .contains("grid_axes requires ifc_class IfcGrid"));
}

#[test]
fn plain_house_has_no_inferred_grid() {
    let mut m = metadata();
    m["objects"].as_array_mut().unwrap().truncate(7);
    m["relationships"].as_array_mut().unwrap().pop();
    let text = run(&m).unwrap();
    assert!(text.contains("=IFCWALL(") && text.contains("=IFCCOVERING("));
    assert!(!text.contains("=IFCGRID") && !text.contains("=IFCPOLYLINE("));
}
