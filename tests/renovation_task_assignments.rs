use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const HOUSE: &str = include_str!("fixtures/combined-house/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";
const KIND: &str = "assigns_products_to_task";

fn guid(n: u32) -> String {
    format!("0h{n:020}")
}

fn fixture() -> (&'static str, Value) {
    let (scene, meta) = HOUSE.split_once(START).unwrap();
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

fn model() -> Value {
    let (_, mut meta) = fixture();
    let rows = meta["ifc_records"].as_array_mut().unwrap();
    for (n, kind, name) in [
        (90, "RENOVATION", "Renovate existing entrance"),
        (91, "INSPECTION", "Inspect existing front opening"),
    ] {
        rows.push(
            json!({"key":format!("task-{n}"),"entity":"IfcTask","fields":{
                "GlobalId":guid(n),"Name":name,"IsMilestone":false,"PredefinedType":kind
            }}),
        );
    }
    meta
}

fn native() -> Value {
    let mut meta = model();
    meta["relationships"].as_array_mut().unwrap().extend([
        json!({"kind":KIND,"id":guid(92),"relating_id":guid(90),"related_ids":[guid(5),guid(11)],
               "operation":"Renovation d'Ouest"}),
        json!({"kind":KIND,"id":guid(93),"relating_id":guid(91),"related_ids":[guid(5),guid(13)],
               "operation":"inspecté"}),
    ]);
    meta
}

fn relation(meta: &mut Value, n: u32) -> &mut Value {
    meta["relationships"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["id"] == guid(n))
        .unwrap()
}

fn task(meta: &mut Value, n: u32) -> &mut Value {
    meta["ifc_records"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["key"] == format!("task-{n}"))
        .unwrap()
}

fn run(meta: &Value) -> Result<String, String> {
    let input = format!("{}{START}# {meta}\n{END}\n", fixture().0);
    let parsed = parse_model_data(&input).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &input).map_err(|why| why.to_string())?;
    let output = export_scene_ifc_with_data(&scene, &parsed, "renovation.ifc")
        .map_err(|why| why.to_string())?;
    Ok(String::from_utf8(output).unwrap())
}

fn row<'a>(wire: &'a str, class: &str, n: u32) -> (&'a str, &'a str) {
    let marker = format!("={class}('{}',", guid(n));
    let line = wire.lines().find(|line| line.contains(&marker)).unwrap();
    (line.split_once('=').unwrap().0, line)
}

fn reject(meta: &Value, terms: &[&str]) {
    let error = run(meta).unwrap_err();
    assert!(
        terms.iter().all(|term| error.contains(term)),
        "wanted {terms:?}; got {error}"
    );
}

#[test]
fn attaches_two_existing_tasks_to_exact_overlapping_native_house_products() {
    let wire = run(&native()).unwrap();
    let (wall, _) = row(&wire, "IFCWALL", 5);
    let (door, _) = row(&wire, "IFCDOOR", 11);
    let (window, _) = row(&wire, "IFCWINDOW", 13);
    let (reno, _) = row(&wire, "IFCTASK", 90);
    let (inspect, _) = row(&wire, "IFCTASK", 91);
    let (_, link1) = row(&wire, "IFCRELASSIGNSTOPROCESS", 92);
    let (_, link2) = row(&wire, "IFCRELASSIGNSTOPROCESS", 93);
    assert!(
        link1.ends_with(&format!(
            ",$,'Renovation d''Ouest',$,({wall},{door}),$,{reno},$);"
        )),
        "{link1}"
    );
    assert!(
        link2.contains("inspect")
            && link2.ends_with(&format!("',$,({wall},{window}),$,{inspect},$);")),
        "{link2}"
    );
    assert_eq!(wire.matches("=IFCTASK(").count(), 2);
    assert_eq!(wire.matches("=IFCRELASSIGNSTOPROCESS(").count(), 2);
    assert_eq!(wire.matches("=IFCRELVOIDSELEMENT(").count(), 3);
    assert_eq!(wire.matches("=IFCRELFILLSELEMENT(").count(), 2);
    assert!(!wire.contains("=IFCTASKTIME("));
    assert!(!wire.contains("=IFCRELSEQUENCE("));
    assert!(!wire.contains("=IFCWORKSCHEDULE("));
}

#[test]
fn absent_null_and_empty_operation_keep_distinct_ifc_label_semantics() {
    let mut inputs = native();
    relation(&mut inputs, 92)
        .as_object_mut()
        .unwrap()
        .remove("operation");
    relation(&mut inputs, 93)["operation"] = Value::Null;
    let wire = run(&inputs).unwrap();
    for n in [92, 93] {
        let (_, link) = row(&wire, "IFCRELASSIGNSTOPROCESS", n);
        assert!(link.contains(&format!("('{}',$,$,$,(", guid(n))), "{link}");
    }
    relation(&mut inputs, 92)["operation"] = json!("");
    let wire = run(&inputs).unwrap();
    let (_, link) = row(&wire, "IFCRELASSIGNSTOPROCESS", 92);
    assert!(
        link.contains(&format!("('{}',$,'',$,(", guid(92))),
        "{link}"
    );
}

#[test]
fn leaves_unassigned_tasks_and_existing_raw_work_links_untouched() {
    let mut inputs = model();
    let no_links = run(&inputs).unwrap();
    assert_eq!(no_links.matches("=IFCTASK(").count(), 2);
    assert!(!no_links.contains("=IFCRELASSIGNSTOPROCESS("));
    inputs["ifc_records"].as_array_mut().unwrap().push(json!({
        "entity":"IfcRelAssignsToProcess","fields":{
            "GlobalId":guid(92),"Name":"Author's raw operation",
            "RelatedObjects":[{"ref":guid(5)},{"ref":guid(11)}],
            "RelatingProcess":{"ref":"task-90"}
        }
    }));
    let raw = run(&inputs).unwrap();
    let (task, _) = row(&raw, "IFCTASK", 90);
    let (wall, _) = row(&raw, "IFCWALL", 5);
    let (door, _) = row(&raw, "IFCDOOR", 11);
    let (_, link) = row(&raw, "IFCRELASSIGNSTOPROCESS", 92);
    assert!(
        link.ends_with(&format!(
            ",$,'Author''s raw operation',$,({wall},{door}),$,{task},$);"
        )),
        "{link}"
    );
    assert_eq!(raw.matches("=IFCRELASSIGNSTOPROCESS(").count(), 1);
}

#[test]
fn requires_a_concrete_task_with_an_explicit_authored_global_id() {
    let input = native();
    for wrong in [guid(99), guid(5), "task-90".to_owned()] {
        let mut m = input.clone();
        relation(&mut m, 92)["relating_id"] = json!(wrong);
        reject(
            &m,
            &[".relating_id", "requires an authored IfcTask GlobalId"],
        );
    }
    let mut wrong_class = input.clone();
    task(&mut wrong_class, 90)["entity"] = json!("IfcTaskType");
    reject(
        &wrong_class,
        &[".relating_id", "requires an authored IfcTask GlobalId"],
    );
    let mut missing = input;
    task(&mut missing, 90)["fields"]
        .as_object_mut()
        .unwrap()
        .remove("GlobalId");
    reject(
        &missing,
        &[".relating_id", "requires an authored IfcTask GlobalId"],
    );
}

#[test]
fn rejects_empty_duplicate_unknown_and_nonproduct_related_endpoints() {
    let input = native();
    for (values, message) in [
        (json!([]), "cannot be empty"),
        (json!([guid(5), guid(5)]), "repeats"),
        (json!([guid(5), guid(99)]), "unknown identifier"),
        (
            json!([guid(5), guid(1)]),
            "expected IfcProduct or a subtype",
        ),
    ] {
        let mut m = input.clone();
        relation(&mut m, 92)["related_ids"] = values;
        reject(&m, &[".related_ids", message]);
    }
}

#[test]
fn scope_only_accepts_a_representable_operation_for_task_assignments() {
    let input = native();
    let mut m = input.clone();
    relation(&mut m, 92)["operation"] = json!("é".repeat(256));
    reject(
        &m,
        &[".operation", "IfcLabel allows at most 255 characters"],
    );
    let mut m = input.clone();
    relation(&mut m, 92)["factor"] = json!(0.5);
    reject(&m, &[".factor", "only groups_by_factor"]);
    let mut m = input;
    relation(&mut m, 92)["kind"] = json!("assigns_to_product");
    reject(&m, &[".operation", "only assigns_products_to_task"]);
}

#[test]
fn compiled_schema_publishes_task_kind_and_exact_optional_name_field() {
    let compiled: Value =
        serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let schema = &compiled["$defs"]["relationship"];
    assert!(schema["properties"]["kind"]["enum"]
        .as_array()
        .unwrap()
        .contains(&json!(KIND)));
    assert_eq!(schema["properties"]["operation"]["maxLength"], json!(255));
    assert_eq!(
        schema["properties"]["operation"]["type"],
        json!(["string", "null"])
    );
    assert!(schema["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .any(
            |constraint| constraint["if"]["properties"]["kind"]["const"] == KIND
                && constraint["else"]["properties"]["operation"]["type"] == "null"
        ));
}

fn add_task_quantities(meta: &mut Value) {
    meta["ifc_records"].as_array_mut().unwrap().extend([
        json!({"entity":"IfcSIUnit","key":"task-length-unit","fields":{"UnitType":"LENGTHUNIT","Name":"METRE"}}),
        json!({"entity":"IfcMeasureWithUnit","key":"task-extent","fields":{
            "ValueComponent":{"as":"IfcLengthMeasure","value":0.875},
            "UnitComponent":{"ref":"task-length-unit"}
        }}),
        json!({"entity":"IfcMeasureWithUnit","key":"independent-decoy","fields":{
            "ValueComponent":{"as":"IfcLengthMeasure","value":1.375},
            "UnitComponent":{"ref":"task-length-unit"}
        }}),
    ]);
}

fn exact_task_measure_id(wire: &str) -> &str {
    let line = wire
        .lines()
        .find(|line| line.contains("=IFCMEASUREWITHUNIT(IFCLENGTHMEASURE(0.875),"))
        .unwrap();
    let (id, fields) = line.split_once('=').unwrap();
    let unit_id = fields.rsplit_once(',').unwrap().1.trim_end_matches(");");
    assert!(wire.contains(&format!("{unit_id}=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);")));
    id
}

#[test]
fn task_quantity_binds_the_exact_existing_measure_without_changing_other_tasks() {
    let mut m = native();
    add_task_quantities(&mut m);
    relation(&mut m, 92)["quantity_in_process_ref"] = json!({"ref":"task-extent"});
    relation(&mut m, 93)["quantity_in_process_ref"] = Value::Null;
    let wire = run(&m).unwrap();
    let (task, _) = row(&wire, "IFCTASK", 90);
    let (wall, _) = row(&wire, "IFCWALL", 5);
    let (door, _) = row(&wire, "IFCDOOR", 11);
    let (a, link) = row(&wire, "IFCRELASSIGNSTOPROCESS", 92);
    let (z, without) = row(&wire, "IFCRELASSIGNSTOPROCESS", 93);
    let n = |id: &str| id.trim_start_matches('#').parse::<u32>().unwrap();
    assert!(n(a) < n(z));
    let measure = exact_task_measure_id(&wire);
    assert!(link.ends_with(&format!(
        ",$,'Renovation d''Ouest',$,({wall},{door}),$,{task},{measure});"
    )));
    assert!(without.ends_with(",$);"));
    assert_eq!(wire.matches("=IFCMEASUREWITHUNIT(").count(), 2);
    assert_eq!(wire.matches("=IFCRELASSIGNSTOPROCESS(").count(), 2);
    assert!(!wire.contains("=IFCTASKTIME("));
    assert!(!wire.contains("=IFCWORKSCHEDULE("));
}

#[test]
fn task_quantity_omission_and_existing_raw_quantified_route_keep_their_roles() {
    let mut m = native();
    add_task_quantities(&mut m);
    let absent = run(&m).unwrap();
    relation(&mut m, 92)["quantity_in_process_ref"] = Value::Null;
    let null = run(&m).unwrap();
    let (_, a) = row(&absent, "IFCRELASSIGNSTOPROCESS", 92);
    let (_, n) = row(&null, "IFCRELASSIGNSTOPROCESS", 92);
    assert_eq!(a, n);
    assert!(n.ends_with(",$);"));
    let mut raw = model();
    add_task_quantities(&mut raw);
    raw["ifc_records"].as_array_mut().unwrap().push(json!({
        "entity":"IfcRelAssignsToProcess","fields":{
            "GlobalId":guid(92),"Name":"Author's raw operation",
            "RelatedObjects":[{"ref":guid(5)},{"ref":guid(11)}],
            "RelatingProcess":{"ref":"task-90"},
            "QuantityInProcess":{"ref":"task-extent"}
        }
    }));
    let wire = run(&raw).unwrap();
    let measure = exact_task_measure_id(&wire);
    assert!(row(&wire, "IFCRELASSIGNSTOPROCESS", 92)
        .1
        .ends_with(&format!(",{measure});")));
    assert_eq!(wire.matches("=IFCMEASUREWITHUNIT(").count(), 2);
}

#[test]
fn task_quantity_rejects_bad_record_alias_and_unrelated_relationship_role() {
    let mut m = native();
    add_task_quantities(&mut m);
    for alias in [
        "absent-extent",
        "Task-Extent",
        "task-90",
        "task-length-unit",
    ] {
        relation(&mut m, 92)["quantity_in_process_ref"] = json!({"ref":alias});
        reject(
            &m,
            &[".quantity_in_process_ref", alias, "IfcMeasureWithUnit"],
        );
    }
    let mut wrong_role = m.clone();
    let r = relation(&mut wrong_role, 92);
    r["kind"] = json!("groups");
    r["operation"] = Value::Null;
    r["quantity_in_process_ref"] = json!({"ref":"task-extent"});
    reject(
        &wrong_role,
        &[".quantity_in_process_ref", "only assigns_products_to_task"],
    );
    let mut missing_value = m;
    relation(&mut missing_value, 92)["quantity_in_process_ref"] = json!({"ref":"task-extent"});
    let measure = missing_value["ifc_records"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|record| record["key"] == "task-extent")
        .unwrap();
    measure["fields"]
        .as_object_mut()
        .unwrap()
        .remove("ValueComponent");
    reject(
        &missing_value,
        &["ValueComponent", "required IFC attribute"],
    );
}

#[test]
fn compiled_schema_publishes_task_only_nullable_measure_reference() {
    let compiled: Value =
        serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let rel = &compiled["$defs"]["relationship"];
    assert_eq!(
        rel["properties"]["quantity_in_process_ref"]["anyOf"],
        json!([{"$ref":"#/$defs/widePropertyReferenceTarget"},{"type":"null"}])
    );
    assert!(rel["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .any(
            |constraint| constraint["if"]["properties"]["kind"]["const"] == KIND
                && constraint["else"]["properties"]["quantity_in_process_ref"]["type"] == "null"
        ));
}
