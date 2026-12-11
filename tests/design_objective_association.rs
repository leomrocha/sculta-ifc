use sculta_core::Scene;
use sculta_ifc::{
    export_scene_ifc_with_data,
    model_data::{model_data_schema, parse_model_data},
};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/design-objective-association/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";
const KEY: &str = "roof-retention-objective";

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

fn row(meta: &mut Value) -> &mut Value {
    &mut meta["objective_associations"][0]
}

fn run(meta: &Value) -> Result<String, String> {
    let input = format!("{}{START}# {meta}\n{END}\n", fixture().0);
    let parsed = parse_model_data(&input).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &input).map_err(|why| why.to_string())?;
    let output = export_scene_ifc_with_data(&scene, &parsed, "design-objective.ifc")
        .map_err(|why| why.to_string())?;
    Ok(String::from_utf8(output).unwrap())
}

fn row_text<'a>(wire: &'a str, marker: &str) -> (&'a str, &'a str) {
    let line = wire
        .lines()
        .find(|line| line.contains(marker))
        .unwrap_or_else(|| panic!("no IFC row matching {marker}"));
    let (id, _) = line.split_once('=').unwrap();
    (id, line)
}

fn link(wire: &str, n: u32) -> &str {
    row_text(wire, &format!("=IFCRELASSOCIATESCONSTRAINT('{}',", guid(n))).1
}

fn rejects(meta: &Value, terms: &[&str]) {
    let error = run(meta).unwrap_err();
    assert!(
        terms.iter().all(|term| error.contains(term)),
        "wanted {terms:?}; got {error}"
    );
}

#[test]
fn attaches_the_exact_existing_objective_only_to_supplied_roof_and_skylight() {
    let (_, input) = fixture();
    let wire = run(&input).unwrap();
    let roof = row_text(&wire, &format!("=IFCROOF('{}',", guid(4))).0;
    let skylight = row_text(&wire, &format!("=IFCWINDOW('{}',", guid(9))).0;
    let (objective, resource) = row_text(&wire, "=IFCOBJECTIVE('Conserver l''ouvrant existant',");
    assert!(
        resource.contains(".ADVISORY.,'Synthetic renovation brief'")
            && resource.ends_with(".DESIGNINTENT.,$);")
    );
    let actual = link(&wire, 80);
    assert!(
        actual.contains("'Renovation intent / toiture'")
            && actual.ends_with(&format!(
                ",({skylight},{roof}),'RATIONALE / conservation',{objective});"
            )),
        "{actual}"
    );
    assert_eq!(wire.matches("=IFCRELASSOCIATESCONSTRAINT(").count(), 1);
    assert_eq!(wire.matches("=IFCOBJECTIVE(").count(), 2);
    assert_eq!(wire.matches("=IFCRELFILLSELEMENT(").count(), 1);
    assert_eq!(wire.matches("=IFCRELVOIDSELEMENT(").count(), 1);
    assert!(!wire.contains("=IFCMETRIC(") && !wire.contains("=IFCRESOURCECONSTRAINTRELATIONSHIP("));
}

#[test]
fn absent_null_and_empty_lists_do_not_attach_unchanged_objectives() {
    for case in [None, Some(Value::Null), Some(json!([]))] {
        let (_, mut input) = fixture();
        if let Some(value) = case {
            input["objective_associations"] = value;
        } else {
            input
                .as_object_mut()
                .unwrap()
                .remove("objective_associations");
        }
        let wire = run(&input).unwrap();
        assert_eq!(wire.matches("=IFCOBJECTIVE(").count(), 2);
        assert!(!wire.contains("=IFCRELASSOCIATESCONSTRAINT("));
    }
}

#[test]
fn separate_native_and_raw_associations_can_share_one_authored_objective() {
    let (_, mut input) = fixture();
    input["objective_associations"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "id":guid(81),"name":"Second explicit association", "related_ids":[guid(4)],
            "objective_ref":{"ref":KEY}
        }));
    input["ifc_records"].as_array_mut().unwrap().push(json!({
        "entity":"IfcRelAssociatesConstraint","fields":{
            "GlobalId":guid(82),"RelatedObjects":[{"ref":guid(9)}],
            "Intent":"Raw intent","RelatingConstraint":{"ref":KEY}}
    }));
    let wire = run(&input).unwrap();
    let objective = row_text(&wire, "=IFCOBJECTIVE('Conserver l''ouvrant existant',").0;
    for n in [80, 81, 82] {
        assert!(link(&wire, n).ends_with(&format!(",{objective});")));
    }
    assert!(link(&wire, 81).contains("'Second explicit association'"));
    assert!(link(&wire, 82).ends_with(&format!(",'Raw intent',{objective});")));
    assert_eq!(wire.matches("=IFCRELASSOCIATESCONSTRAINT(").count(), 3);
    assert_eq!(wire.matches("=IFCOBJECTIVE(").count(), 2);
}

#[test]
fn association_metadata_null_empty_and_long_text_are_distinct() {
    let (_, mut input) = fixture();
    for field in ["name", "description", "intent"] {
        row(&mut input)[field] = Value::Null;
    }
    let wire = run(&input).unwrap();
    let objective = row_text(&wire, "=IFCOBJECTIVE('Conserver l''ouvrant existant',").0;
    let absent = link(&wire, 80);
    assert!(absent.contains("',$,$,$,(") && absent.ends_with(&format!(",$,{objective});")));

    row(&mut input)["name"] = json!("");
    row(&mut input)["description"] = json!("d".repeat(300));
    row(&mut input)["intent"] = json!("");
    let wire = run(&input).unwrap();
    let explicit = link(&wire, 80);
    assert!(explicit.contains("',$,'','dddd") && explicit.ends_with(&format!(",'',{objective});")));
    assert!(explicit.contains(&"d".repeat(300)));

    row(&mut input).as_object_mut().unwrap().remove("id");
    row(&mut input)["intent"] = json!("é".repeat(255));
    let wire = run(&input).unwrap();
    assert_eq!(wire.matches("=IFCRELASSOCIATESCONSTRAINT(").count(), 1);
    assert!(!wire.contains(&format!("'{}'", guid(80))));
}

#[test]
fn refuses_non_objective_resources_or_missing_aliases() {
    let (_, original) = fixture();
    let mut input = original.clone();
    row(&mut input)["objective_ref"] = json!({"ref":"missing"});
    rejects(
        &input,
        &[
            ".objective_ref.ref",
            "unknown authored IFC record reference",
            "missing",
        ],
    );
    let mut input = original.clone();
    row(&mut input)["objective_ref"] = json!({"ref":"  "});
    rejects(&input, &[".objective_ref.ref", "must not be blank"]);
    let mut input = original;
    input["ifc_records"].as_array_mut().unwrap().push(json!({
        "entity":"IfcCartesianPoint","key":"wrong-class","fields":{"Coordinates":[0,0,0]}
    }));
    row(&mut input)["objective_ref"] = json!({"ref":"wrong-class"});
    rejects(
        &input,
        &[
            ".objective_ref.ref",
            "IfcCartesianPoint",
            "expected IfcObjective",
        ],
    );
}

#[test]
fn refuses_non_native_non_product_or_ambiguous_endpoint_list() {
    let (_, original) = fixture();
    for (value, terms) in [
        (json!([]), vec![".related_ids", "cannot be empty"]),
        (json!([guid(4), guid(4)]), vec![".related_ids", "repeats"]),
        (
            json!([guid(99)]),
            vec![".related_ids", "references unknown identifier"],
        ),
        (
            json!([guid(1)]),
            vec![".related_ids[0]", "IfcProject", "native IfcProduct"],
        ),
    ] {
        let mut input = original.clone();
        row(&mut input)["related_ids"] = value;
        rejects(&input, &terms);
    }
    let mut input = original;
    input["ifc_records"].as_array_mut().unwrap().push(json!({
        "entity":"IfcRoof","key":"another-roof","fields":{"GlobalId":guid(92),"PredefinedType":"GABLE_ROOF"}
    }));
    row(&mut input)["related_ids"] = json!([guid(92)]);
    rejects(
        &input,
        &[".related_ids", "references unknown identifier", &guid(92)],
    );
}

#[test]
fn refuses_duplicate_ifc_roots_and_overlong_authored_labels() {
    let (_, original) = fixture();
    let mut input = original.clone();
    row(&mut input)["id"] = json!(guid(4));
    rejects(
        &input,
        &[
            "objective_associations[].id",
            "duplicates GlobalId",
            &guid(4),
        ],
    );
    for field in ["name", "intent"] {
        let mut input = original.clone();
        row(&mut input)[field] = json!("é".repeat(256));
        rejects(&input, &[&format!(".{field}"), "at most 255 characters"]);
    }
}

#[test]
fn compiled_schema_exposes_native_alias_targets_and_optional_labels() {
    let schema: Value = serde_json::from_str(model_data_schema()).unwrap();
    assert_eq!(
        schema["properties"]["objective_associations"]["type"],
        json!(["array", "null"])
    );
    let def = &schema["$defs"]["objectiveAssociation"];
    assert_eq!(def["required"], json!(["objective_ref", "related_ids"]));
    let props = &def["properties"];
    assert_eq!(props["related_ids"]["$ref"], "#/$defs/globalIds");
    assert_eq!(props["objective_ref"]["required"], json!(["ref"]));
    assert_eq!(props["intent"]["maxLength"], 255);
}
