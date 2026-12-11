use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/architectural-design-grids/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";
const KIND: &str = "positions_products_by_grid";

fn guid(n: u32) -> String {
    format!("0F{n:020}")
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

fn plan(data: &mut Value) -> usize {
    let edges = data["relationships"].as_array_mut().unwrap();
    let first = edges.len();
    edges.push(json!({
        "kind":KIND, "id":guid(60), "relating_id":guid(50),
        "related_ids":[guid(5),guid(6)]
    }));
    edges.push(json!({
        "kind":KIND, "id":guid(61), "relating_id":guid(52),
        "related_ids":[guid(6),guid(8)]
    }));
    first
}

fn export(data: Value) -> Result<String, String> {
    let (scene, _) = fixture();
    let source = format!("{scene}{START}# {data}\n{END}\n");
    let metadata = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let result = export_scene_ifc_with_data(&scene, &metadata, "house.ifc")
        .map_err(|why| why.to_string())?;
    Ok(String::from_utf8(result).unwrap())
}

fn record(text: &str, n: u32, kind: &str) -> (String, String) {
    let token = format!("={kind}('{}',", guid(n));
    let (id, fields) = text
        .lines()
        .find_map(|line| line.split_once(&token))
        .unwrap();
    (id.into(), fields.into())
}

fn placement_lines(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|row| {
            row.contains("=IFCLOCALPLACEMENT(")
                || row.contains("=IFCAXIS2PLACEMENT3D(")
                || row.contains("=IFCGRIDAXIS(")
        })
        .collect()
}

fn refuses(data: Value, where_: &str, explanation: &str) {
    let reason = export(data).unwrap_err();
    assert!(
        reason.contains(where_) && reason.contains(explanation),
        "wanted {where_:?} / {explanation:?}; got {reason}"
    );
}

#[test]
fn writes_only_explicit_grid_relations_and_preserves_every_existing_placement() {
    let (_, mut meta) = fixture();
    let old = export(meta.clone()).unwrap();
    plan(&mut meta);
    let new = export(meta).unwrap();
    assert_eq!(old.matches("=IFCRELPOSITIONS(").count(), 0);
    assert_eq!(new.matches("=IFCRELPOSITIONS(").count(), 2);

    let grid = record(&new, 50, "IFCGRID").0;
    let standalone_grid = record(&new, 52, "IFCGRID").0;
    let wall = record(&new, 5, "IFCWALL").0;
    let cladding = record(&new, 6, "IFCCOVERING").0;
    let trim = record(&new, 8, "IFCCOVERING").0;
    assert_eq!(
        record(&new, 60, "IFCRELPOSITIONS").1,
        format!("$,$,$,{grid},({wall},{cladding}));"),
    );
    assert_eq!(
        record(&new, 61, "IFCRELPOSITIONS").1,
        format!("$,$,$,{standalone_grid},({cladding},{trim}));"),
    );
    for (n, kind) in [
        (50, "IFCGRID"),
        (52, "IFCGRID"),
        (5, "IFCWALL"),
        (6, "IFCCOVERING"),
        (8, "IFCCOVERING"),
    ] {
        assert_eq!(record(&old, n, kind), record(&new, n, kind));
    }
    assert_eq!(placement_lines(&old), placement_lines(&new));
    assert!(!new.contains("=IFCGRIDPLACEMENT("));
}

#[test]
fn supports_one_explicit_link_and_an_optional_technical_relationship_identifier() {
    let (_, mut meta) = fixture();
    let first = plan(&mut meta);
    meta["relationships"]
        .as_array_mut()
        .unwrap()
        .truncate(first + 1);
    meta["relationships"][first]
        .as_object_mut()
        .unwrap()
        .remove("id");
    meta["relationships"][first]["related_ids"] = json!([guid(8)]);
    let spf = export(meta).unwrap();
    let link = spf
        .lines()
        .find(|row| row.contains("=IFCRELPOSITIONS("))
        .unwrap();
    assert!(link.ends_with(&format!(
        ",{},({}));",
        record(&spf, 50, "IFCGRID").0,
        record(&spf, 8, "IFCCOVERING").0
    )));
    assert_eq!(spf.matches("=IFCRELPOSITIONS(").count(), 1);
    assert!(!spf.contains("=IFCGRIDPLACEMENT("));
}

#[test]
fn refuses_non_grid_source_and_non_product_target() {
    let (_, mut meta) = fixture();
    let first = plan(&mut meta);
    meta["relationships"][first]["relating_id"] = json!(guid(5));
    meta["relationships"][first]["related_ids"] = json!([guid(6), guid(8)]);
    refuses(
        meta,
        &format!("relationships[{first}].relating_id"),
        "requires an authored IfcGrid occurrence",
    );

    let (_, mut meta) = fixture();
    let first = plan(&mut meta);
    meta["relationships"][first]["related_ids"] = json!([guid(1)]);
    refuses(
        meta,
        &format!("relationships[{first}].related_ids[0]"),
        "requires an authored IfcProduct occurrence",
    );
}

#[test]
fn refuses_missing_empty_repeated_or_self_related_authored_ids() {
    for (targets, fragment) in [
        (json!([guid(99)]), "unknown identifier"),
        (json!([]), "cannot be empty"),
        (json!([guid(5), guid(5)]), "repeats"),
        (json!([guid(50)]), "same object at both endpoints"),
    ] {
        let (_, mut data) = fixture();
        let first = plan(&mut data);
        data["relationships"][first]["related_ids"] = targets;
        refuses(data, &format!("relationships[{first}]"), fragment);
    }
}
