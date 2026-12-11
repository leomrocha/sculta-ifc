use sculta_core::Scene;
use sculta_ifc::{
    export_scene_ifc_with_data,
    model_data::{model_data_schema, parse_model_data},
};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/pitched-roof/model.sculta");
const ANNOTATION: &str =
    include_str!("fixtures/classification-reference-association/association.json");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";

fn gid(n: u32) -> String {
    format!("0r{n:020}")
}

fn fixture_json(source: &'static str) -> (&'static str, Value) {
    let (scene, meta) = source.split_once(START).unwrap();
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

fn fixture() -> (&'static str, Value) {
    let (scene, mut existing) = fixture_json(MODEL);
    let added: Value = serde_json::from_str(ANNOTATION).unwrap();
    for field in ["classifications", "classification_associations"] {
        assert!(existing.get(field).is_none());
        existing[field] = added[field].clone();
    }
    existing["ifc_records"]
        .as_array_mut()
        .unwrap()
        .extend(added["ifc_records"].as_array().unwrap().iter().cloned());
    (scene, existing)
}

fn wire(data: &Value) -> Result<String, String> {
    wire_scene(fixture().0, data)
}

fn wire_scene(scene_src: &str, data: &Value) -> Result<String, String> {
    let script = format!("{scene_src}{START}# {data}\n{END}\n");
    let parsed = parse_model_data(&script).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &script).map_err(|why| why.to_string())?;
    let bytes = export_scene_ifc_with_data(&scene, &parsed, "classification.ifc")
        .map_err(|why| why.to_string())?;
    Ok(String::from_utf8(bytes).unwrap())
}

fn row<'a>(content: &'a str, marker: &str) -> &'a str {
    let mut rows = content.lines().filter(|line| line.contains(marker));
    let first = rows
        .next()
        .unwrap_or_else(|| panic!("missing marker {marker}"));
    assert!(rows.next().is_none(), "duplicate marker {marker}");
    first
}

fn step(line: &str) -> &str {
    line.split_once('=').unwrap().0
}

fn root(content: &str, name: &str, n: u32) -> String {
    row(content, &format!("={name}('{}',", gid(n))).to_owned()
}

fn leaf(content: &str) -> &str {
    row(
        content,
        "=IFCCLASSIFICATIONREFERENCE('https://example.invalid/catalog/envelope/retained','ENV.RETAINED',",
    )
}

fn confirms_refusal(data: &Value, terms: &[&str]) {
    let message = wire(data).unwrap_err();
    assert!(
        terms.iter().all(|term| message.contains(term)),
        "wanted {terms:?}; got {message}"
    );
}

#[test]
fn existing_reference_is_linked_once_without_flattening_the_catalog() {
    let (_, input) = fixture();
    let output = wire(&input).unwrap();
    let roof = root(&output, "IFCROOF", 4);
    let skylight = root(&output, "IFCWINDOW", 9);
    let fascia = root(&output, "IFCCOVERING", 7);
    let parent = row(
        &output,
        "=IFCCLASSIFICATIONREFERENCE($,'ENV','Envelope families',",
    );
    let system = row(&output, ",'Synthetic renovation inventory',");
    let existing = leaf(&output);
    let sibling = row(
        &output,
        "=IFCCLASSIFICATIONREFERENCE($,'ENV.REVIEW','Review separately',",
    );
    assert!(parent.contains(&format!(",{},$,'10');", step(system))));
    assert!(existing.contains(&format!(
        ",{},'Synthetic inventory entry for retained fabric','03');",
        step(parent)
    )));
    assert!(sibling.ends_with(&format!(",{},$,'04');", step(parent))));
    assert_eq!(output.matches("=IFCCLASSIFICATIONREFERENCE(").count(), 4);
    assert_eq!(output.matches("=IFCCLASSIFICATION(").count(), 2);

    let added = root(&output, "IFCRELASSOCIATESCLASSIFICATION", 65);
    assert!(added.ends_with(&format!(
        ",({},{}),{});",
        step(&roof),
        step(&skylight),
        step(existing)
    )));
    let legacy = root(&output, "IFCRELASSOCIATESCLASSIFICATION", 66);
    assert!(legacy.contains(&format!(",({}),", step(&fascia))));
    assert_eq!(
        output.matches("=IFCRELASSOCIATESCLASSIFICATION(").count(),
        2
    );
    assert_eq!(output.matches("=IFCRELVOIDSELEMENT(").count(), 1);
    assert_eq!(output.matches("=IFCRELFILLSELEMENT(").count(), 1);
}

#[test]
fn omission_null_and_empty_preserve_earlier_flat_and_unassigned_raw_routes() {
    let (_, original) = fixture();
    for value in [None, Some(Value::Null), Some(json!([]))] {
        let mut data = original.clone();
        if let Some(value) = value {
            data["classification_associations"] = value;
        } else {
            data.as_object_mut()
                .unwrap()
                .remove("classification_associations");
        }
        let output = wire(&data).unwrap();
        assert_eq!(
            output.matches("=IFCRELASSOCIATESCLASSIFICATION(").count(),
            1
        );
        assert!(root(&output, "IFCRELASSOCIATESCLASSIFICATION", 66).contains(&gid(66)));
        assert_eq!(output.matches("=IFCCLASSIFICATIONREFERENCE(").count(), 4);
        assert!(leaf(&output).contains("'ENV.RETAINED'"));
    }
}

#[test]
fn independent_relations_may_reuse_the_same_resource_and_remain_separate() {
    let (_, mut data) = fixture();
    data["classification_associations"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "id":gid(67),"reference_ref":{"ref":"retained-envelope"},"object_ids":[gid(9),gid(6)]
        }));
    let output = wire(&data).unwrap();
    let shared = format!(",{});", step(leaf(&output)));
    assert!(root(&output, "IFCRELASSOCIATESCLASSIFICATION", 65).ends_with(&shared));
    assert!(root(&output, "IFCRELASSOCIATESCLASSIFICATION", 67).ends_with(&shared));
    assert_eq!(
        output.matches("=IFCRELASSOCIATESCLASSIFICATION(").count(),
        3
    );
    assert_eq!(output.matches("=IFCCLASSIFICATIONREFERENCE(").count(), 4);
}

#[test]
fn rejects_missing_or_wrong_class_reference_and_unemitted_targets() {
    let (_, original) = fixture();
    for (alias, expected) in [
        ("missing-reference", "missing-reference"),
        ("survey-catalog", "IfcClassificationReference"),
        ("west-sweep", "IfcClassificationReference"),
    ] {
        let mut data = original.clone();
        data["classification_associations"][0]["reference_ref"]["ref"] = json!(alias);
        confirms_refusal(
            &data,
            &["classification_associations[0].reference_ref", expected],
        );
    }
    for target in [gid(1), gid(99)] {
        let mut data = original.clone();
        data["classification_associations"][0]["object_ids"] = json!([target]);
        confirms_refusal(
            &data,
            &["classification_associations[0].object_ids", &target],
        );
    }
    let mut data = original;
    data["ifc_records"].as_array_mut().unwrap().push(json!({
        "entity":"IfcSlabType","fields":{"GlobalId":gid(78),"PredefinedType":"ROOF","Name":"Raw slab type"}
    }));
    data["classification_associations"][0]["object_ids"] = json!([gid(78)]);
    confirms_refusal(
        &data,
        &["classification_associations[0].object_ids", &gid(78)],
    );
}

#[test]
fn rejects_empty_or_repeated_targets_and_duplicate_native_or_raw_globalid() {
    let (_, original) = fixture();
    for values in [json!([]), json!([gid(4), gid(4)])] {
        let mut data = original.clone();
        data["classification_associations"][0]["object_ids"] = values;
        confirms_refusal(&data, &["classification_associations[0].object_ids"]);
    }
    let mut data = original.clone();
    data["classification_associations"][0]["id"] = json!(gid(66));
    confirms_refusal(&data, &["duplicate", &gid(66)]);
    let mut data = original;
    data["ifc_records"].as_array_mut().unwrap().push(json!({
        "entity":"IfcRelAssociatesClassification","fields":{
            "GlobalId":gid(65),"RelatedObjects":[{"ref":gid(7)}],
            "RelatingClassification":{"ref":"review-envelope"}
        }
    }));
    confirms_refusal(&data, &["duplicate", &gid(65)]);
}

#[test]
fn compiled_schema_has_only_explicit_classification_relation_fields() {
    let schema: Value = serde_json::from_str(model_data_schema()).unwrap();
    let declaration = &schema["properties"]["classification_associations"];
    assert_eq!(declaration["type"], json!(["array", "null"]));
    let row = &schema["$defs"]["classificationAssociation"];
    assert_eq!(row["required"], json!(["reference_ref", "object_ids"]));
    assert_eq!(row["additionalProperties"], false);
    assert_eq!(row["properties"]["object_ids"]["$ref"], "#/$defs/globalIds");
    assert_eq!(schema["$defs"]["globalIds"]["minItems"], 1);
    assert_eq!(schema["$defs"]["globalIds"]["uniqueItems"], true);
    assert_eq!(row["properties"].as_object().unwrap().len(), 3);
}

fn roof_fixture() -> (&'static str, Value) {
    fixture_json(include_str!(
        "fixtures/native-type-classification/model.sculta"
    ))
}

fn roof_gid(n: u32) -> String {
    format!("0P{n:020}")
}

fn roof_root(content: &str, name: &str, n: u32) -> String {
    row(content, &format!("={name}('{}',", roof_gid(n))).to_owned()
}

fn review_ref(content: &str) -> &str {
    row(
        content,
        "=IFCCLASSIFICATIONREFERENCE($,'ENV.REVIEW','Review separately',",
    )
}

#[test]
fn classification_targets_the_existing_roof_type_and_selected_occurrence_only() {
    let (scene, mut data) = roof_fixture();
    let out = wire_scene(scene, &data).unwrap();
    let type_record = roof_root(&out, "IFCROOFTYPE", 30);
    let occ = roof_root(&out, "IFCROOF", 8);
    let prior = roof_root(&out, "IFCROOF", 7);
    let mixed = roof_root(&out, "IFCRELASSOCIATESCLASSIFICATION", 66);
    assert!(mixed.ends_with(&format!(
        ",({},{}),{});",
        step(&type_record),
        step(&occ),
        step(review_ref(&out))
    )));
    let prior_targets = format!(",({}),{});", step(&prior), step(leaf(&out)));
    assert!(roof_root(&out, "IFCRELASSOCIATESCLASSIFICATION", 65).ends_with(&prior_targets));
    assert_eq!(out.matches("=IFCRELASSOCIATESCLASSIFICATION(").count(), 2);
    assert_eq!(out.matches("=IFCREPRESENTATIONMAP(").count(), 1);
    assert!(out.contains("'ENV.UNASSIGNED'"));
    data["classification_associations"]
        .as_array_mut()
        .unwrap()
        .pop();
    let omitted = wire_scene(scene, &data).unwrap();
    assert_eq!(roof_root(&omitted, "IFCROOFTYPE", 30), type_record);
    assert_eq!(roof_root(&omitted, "IFCROOF", 8), occ);
    assert_eq!(roof_root(&omitted, "IFCROOF", 7), prior);
    assert_eq!(
        omitted.matches("=IFCRELASSOCIATESCLASSIFICATION(").count(),
        1
    );
}

#[test]
fn a_native_type_only_association_does_not_copy_it_to_its_occurrences() {
    let (scene, mut input) = roof_fixture();
    input["classification_associations"][1]["object_ids"] = json!([roof_gid(30)]);
    let wire = wire_scene(scene, &input).unwrap();
    let ty = roof_root(&wire, "IFCROOFTYPE", 30);
    let edge = roof_root(&wire, "IFCRELASSOCIATESCLASSIFICATION", 66);
    let only_type = format!(",({}),{});", step(&ty), step(review_ref(&wire)));
    assert!(edge.ends_with(&only_type));
    assert_eq!(wire.matches("=IFCRELASSOCIATESCLASSIFICATION(").count(), 2);
    assert_eq!(wire.matches("=IFCRELDEFINESBYTYPE(").count(), 1);
}

#[test]
fn raw_type_target_remains_an_independent_unchanged_relation() {
    let (scene, mut input) = roof_fixture();
    input["classification_associations"]
        .as_array_mut()
        .unwrap()
        .pop();
    input["ifc_records"].as_array_mut().unwrap().push(json!({
        "entity":"IfcRelAssociatesClassification","fields":{
            "GlobalId":roof_gid(66),"RelatedObjects":[{"ref":roof_gid(30)},{"ref":roof_gid(8)}],
            "RelatingClassification":{"ref":"review-envelope"}
        }
    }));
    let out = wire_scene(scene, &input).unwrap();
    let ty = roof_root(&out, "IFCROOFTYPE", 30);
    let occurrence = roof_root(&out, "IFCROOF", 8);
    assert!(
        roof_root(&out, "IFCRELASSOCIATESCLASSIFICATION", 66).ends_with(&format!(
            ",({},{}),{});",
            step(&ty),
            step(&occurrence),
            step(review_ref(&out))
        ))
    );
    assert_eq!(out.matches("=IFCRELASSOCIATESCLASSIFICATION(").count(), 2);
}
