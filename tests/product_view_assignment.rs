use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/product-view-assignment/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";

fn guid(n: u32) -> String {
    format!("0U{n:020}")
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

fn relation(meta: &mut Value) -> &mut Value {
    meta["relationships"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["id"] == guid(34))
        .unwrap()
}

fn write(meta: &Value) -> Result<String, String> {
    let input = format!("{}{START}# {meta}\n{END}\n", fixture().0);
    let meta = parse_model_data(&input).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &input).map_err(|why| why.to_string())?;
    let result =
        export_scene_ifc_with_data(&scene, &meta, "views.ifc").map_err(|why| why.to_string())?;
    Ok(String::from_utf8(result).unwrap())
}

fn record<'a>(wire: &'a str, class: &str, n: u32) -> (&'a str, &'a str) {
    let needle = format!("={class}('{}',", guid(n));
    let line = wire.lines().find(|line| line.contains(&needle)).unwrap();
    (line.split_once('=').unwrap().0, line)
}

fn rejects(meta: &Value, terms: &[&str]) {
    let err = write(meta).unwrap_err();
    assert!(
        terms.iter().all(|term| err.contains(term)),
        "wanted {terms:?}; got {err}"
    );
}

#[test]
fn existing_occurrence_or_type_can_relate_the_same_existing_assembly() {
    for (n, class) in [(9, "IFCSLAB"), (30, "IFCSLABTYPE")] {
        let (_, mut meta) = fixture();
        relation(&mut meta)["relating_id"] = json!(guid(n));
        let wire = write(&meta).unwrap();
        let (target, _) = record(&wire, class, n);
        let (assembly, _) = record(&wire, "IFCELEMENTASSEMBLY", 10);
        let (_, assignment) = record(&wire, "IFCRELASSIGNSTOPRODUCT", 34);
        assert!(
            assignment.ends_with(&format!(",$,$,$,({assembly}),$,{target});")),
            "{assignment}"
        );
        assert_eq!(wire.matches("=IFCRELASSIGNSTOPRODUCT(").count(), 1);
        assert_eq!(wire.matches("=IFCRELAGGREGATES(").count(), 3);
        assert_eq!(
            wire.matches("=IFCRELCONTAINEDINSPATIALSTRUCTURE(").count(),
            2
        );
        assert_eq!(wire.matches("=IFCRELDEFINESBYTYPE(").count(), 1);
        assert_eq!(wire.matches("=IFCMAPPEDITEM(").count(), 2);
        assert!(!wire.contains("=IFCRELNESTS("));
    }
}

#[test]
fn multiple_distinct_existing_products_stay_in_author_order() {
    let (_, mut meta) = fixture();
    relation(&mut meta)["related_ids"] = json!([guid(10), guid(5)]);
    let wire = write(&meta).unwrap();
    let (target, _) = record(&wire, "IFCSLAB", 9);
    let (assembly, _) = record(&wire, "IFCELEMENTASSEMBLY", 10);
    let (wall, _) = record(&wire, "IFCWALL", 5);
    let (_, assignment) = record(&wire, "IFCRELASSIGNSTOPRODUCT", 34);
    assert!(
        assignment.ends_with(&format!(",({assembly},{wall}),$,{target});")),
        "{assignment}"
    );
}

#[test]
fn omission_keeps_no_view_relationship_and_raw_can_still_write_the_same_type_link() {
    let (_, mut meta) = fixture();
    meta["relationships"]
        .as_array_mut()
        .unwrap()
        .retain(|row| row["id"] != guid(34));
    let previous = write(&meta).unwrap();
    assert!(!previous.contains("=IFCRELASSIGNSTOPRODUCT("));
    meta["ifc_records"] = json!([{"entity":"IfcRelAssignsToProduct","fields":{
        "GlobalId":guid(34),"RelatedObjects":[{"ref":guid(10)}],"RelatingProduct":{"ref":guid(30)}
    }}]);
    let raw = write(&meta).unwrap();
    let (target, _) = record(&raw, "IFCSLABTYPE", 30);
    let (assembly, _) = record(&raw, "IFCELEMENTASSEMBLY", 10);
    let (_, assignment) = record(&raw, "IFCRELASSIGNSTOPRODUCT", 34);
    assert!(
        assignment.ends_with(&format!(",({assembly}),$,{target});")),
        "{assignment}"
    );
}

#[test]
fn rejects_empty_duplicate_self_and_unknown_targets() {
    for (value, reason) in [
        (json!([]), "cannot be empty"),
        (json!([guid(10), guid(10)]), "repeats"),
        (json!([guid(9)]), "same object at both endpoints"),
        (json!([guid(42)]), "related_ids references unknown identifier"),
    ] {
        let (_, mut meta) = fixture();
        relation(&mut meta)["related_ids"] = value;
        rejects(&meta, &[reason]);
    }
    let (_, mut meta) = fixture();
    relation(&mut meta)["relating_id"] = json!(guid(42));
    rejects(&meta, &["relating_id references unknown identifier"]);
}

#[test]
fn rejects_nonproduct_native_endpoints_without_adding_inferred_relationships() {
    let (_, mut meta) = fixture();
    meta["objects"].as_array_mut().unwrap().push(json!({
        "id":guid(40),"ifc_class":"IfcGroup","name":"Existing non-product group"
    }));
    relation(&mut meta)["relating_id"] = json!(guid(40));
    rejects(
        &meta,
        &[
            "relating_id",
            "IfcGroup",
            "requires an authored IfcProduct or IfcTypeProduct",
        ],
    );
    relation(&mut meta)["relating_id"] = json!(guid(9));
    relation(&mut meta)["related_ids"] = json!([guid(40)]);
    rejects(
        &meta,
        &[
            "related_ids[0]",
            "IfcGroup",
            "requires an authored IfcProduct occurrence",
        ],
    );
}
