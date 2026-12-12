use sculta_core::Scene;
use sculta_ifc::{
    export_scene_ifc_with_data,
    model_data::{model_data_schema, parse_model_data},
};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/structural-member-point/model.sculta");
const LINE_RECORDS: &str = include_str!("fixtures/structural-member-curve/line-records.json");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";
const KIND: &str = "connects_structural_member_to_curve";

fn guid(n: u32) -> String {
    format!("0f{n:020}")
}

fn scene_source() -> &'static str {
    MODEL.split_once(START).unwrap().0
}

fn model() -> Value {
    let payload = MODEL
        .split_once(START)
        .unwrap()
        .1
        .split_once(END)
        .unwrap()
        .0
        .lines()
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    let mut meta: Value = serde_json::from_str(&payload).unwrap();
    let records: Vec<Value> = serde_json::from_str(LINE_RECORDS).unwrap();
    meta["ifc_records"].as_array_mut().unwrap().extend(records);
    meta
}

fn attach(meta: &mut Value) -> &mut Value {
    let rows = meta["relationships"].as_array_mut().unwrap();
    rows.push(json!({
        "kind": KIND, "id": guid(91), "relating_id": guid(80), "related_ids": [guid(88)]
    }));
    rows.last_mut().unwrap()
}

fn run(meta: &Value) -> Result<String, String> {
    let input = format!("{}{START}# {meta}\n{END}\n", scene_source());
    let parsed = parse_model_data(&input).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &input).map_err(|why| why.to_string())?;
    let output = export_scene_ifc_with_data(&scene, &parsed, "structural-member-curve.ifc")
        .map_err(|why| why.to_string())?;
    Ok(String::from_utf8(output).unwrap())
}

fn root<'a>(wire: &'a str, class: &str, n: u32) -> (&'a str, &'a str) {
    let marker = format!("={class}('{}',", guid(n));
    let record = wire
        .lines()
        .find(|line| line.contains(&marker))
        .unwrap_or_else(|| panic!("missing IFC {class} with {}", guid(n)));
    record.split_once('=').map(|(id, _)| (id, record)).unwrap()
}

fn connection_slots(wire: &str, member: u32, target: u32, target_class: &str) -> String {
    let (m, _) = root(wire, "IFCSTRUCTURALCURVEMEMBER", member);
    let (t, _) = root(wire, target_class, target);
    format!(",$,$,$,{m},{t},$,$,$,$);")
}

fn link(wire: &str, id: u32, member: u32, target: u32, target_class: &str) {
    let (_, line) = root(wire, "IFCRELCONNECTSSTRUCTURALMEMBER", id);
    assert!(
        line.ends_with(&connection_slots(wire, member, target, target_class)),
        "unexpected relationship slots: {line}"
    );
}

fn rejects(meta: &Value, terms: &[&str]) {
    let error = run(meta).unwrap_err();
    assert!(
        terms.iter().all(|term| error.contains(term)),
        "wanted {terms:?}; got {error}"
    );
}

#[test]
fn emits_one_explicit_analytical_line_link_and_keeps_old_points_and_raw_link() {
    let mut meta = model();
    attach(&mut meta);
    let wire = run(&meta).unwrap();
    for (id, member, point) in [(83, 80, 81), (86, 84, 81), (87, 80, 82)] {
        link(&wire, id, member, point, "IFCSTRUCTURALPOINTCONNECTION");
    }
    for (id, member) in [(90, 89), (91, 80)] {
        link(&wire, id, member, 88, "IFCSTRUCTURALCURVECONNECTION");
    }
    for (class, count) in [
        ("IFCRELCONNECTSSTRUCTURALMEMBER", 5),
        ("IFCSTRUCTURALCURVEMEMBER", 3),
        ("IFCSTRUCTURALPOINTCONNECTION", 2),
        ("IFCSTRUCTURALCURVECONNECTION", 1),
        ("IFCBOUNDARYEDGECONDITION", 0),
        ("IFCSTRUCTURALANALYSISMODEL", 0),
        ("IFCSTRUCTURALLOADCASE", 0),
    ] {
        assert_eq!(
            wire.matches(&format!("={class}(")).count(),
            count,
            "{class}"
        );
    }
}

#[test]
fn omission_and_existing_raw_route_need_no_typed_link() {
    let mut meta = model();
    let omit = run(&meta).unwrap();
    link(&omit, 90, 89, 88, "IFCSTRUCTURALCURVECONNECTION");
    assert!(!omit.contains(&guid(91)));

    meta["ifc_records"].as_array_mut().unwrap().push(json!({
        "entity": "IfcRelConnectsStructuralMember", "fields": {
            "GlobalId": guid(91), "RelatingStructuralMember": {"ref": guid(80)},
            "RelatedStructuralConnection": {"ref": guid(88)}
        }
    }));
    link(
        &run(&meta).unwrap(),
        91,
        80,
        88,
        "IFCSTRUCTURALCURVECONNECTION",
    );
}

#[test]
fn omitting_the_relationship_id_remains_independent_of_endpoint_ids() {
    let mut meta = model();
    attach(&mut meta).as_object_mut().unwrap().remove("id");
    let wire = run(&meta).unwrap();
    assert!(!wire.contains(&guid(91)));
    let expected = connection_slots(&wire, 80, 88, "IFCSTRUCTURALCURVECONNECTION");
    assert_eq!(
        wire.lines()
            .filter(|line| line.contains("=IFCRELCONNECTSSTRUCTURALMEMBER(")
                && line.ends_with(&expected))
            .count(),
        1
    );
}

#[test]
fn enforces_exact_member_and_line_roles_without_affecting_point_kind() {
    let mut meta = model();
    attach(&mut meta)["relating_id"] = json!(guid(9));
    rejects(
        &meta,
        &[".relating_id", "IfcBeam", "IfcStructuralCurveMember"],
    );

    let mut meta = model();
    attach(&mut meta)["related_ids"] = json!([guid(81)]);
    rejects(
        &meta,
        &[
            ".related_ids[0]",
            "IfcStructuralPointConnection",
            "IfcStructuralCurveConnection",
        ],
    );

    let mut meta = model();
    attach(&mut meta)["kind"] = json!("connects_structural_member_to_point");
    rejects(
        &meta,
        &[
            ".related_ids[0]",
            "IfcStructuralCurveConnection",
            "expected IfcStructuralPointConnection",
        ],
    );
}

#[test]
fn refuses_missing_multiple_and_unknown_existing_endpoints() {
    for targets in [
        json!([]),
        json!([guid(88), guid(81)]),
        json!([guid(88), guid(88)]),
    ] {
        let mut meta = model();
        attach(&mut meta)["related_ids"] = targets;
        rejects(
            &meta,
            &[
                ".related_ids",
                "exactly one authored IfcStructuralCurveConnection",
            ],
        );
    }
    let mut meta = model();
    attach(&mut meta)["relating_id"] = json!(guid(99));
    rejects(
        &meta,
        &[".relating_id references unknown identifier", &guid(99)],
    );
    let mut meta = model();
    attach(&mut meta)["related_ids"] = json!([guid(99)]);
    rejects(
        &meta,
        &[".related_ids references unknown identifier", &guid(99)],
    );
}

#[test]
fn keeps_existing_root_and_non_structural_field_checks() {
    let mut meta = model();
    attach(&mut meta)["id"] = json!(guid(90));
    rejects(&meta, &["duplicates GlobalId", &guid(90)]);
    for (name, value) in [
        ("factor", json!(1)),
        ("operation", json!("Not an operation field")),
        (
            "quantity_in_process_ref",
            json!({"ref":"not-a-support-condition"}),
        ),
    ] {
        let mut meta = model();
        attach(&mut meta)[name] = value;
        rejects(&meta, &[&format!(".{name}")]);
    }
}

#[test]
fn compiled_discovery_limits_curve_targets_without_modifying_the_point_clause() {
    let schema: Value = serde_json::from_str(model_data_schema()).unwrap();
    let def = &schema["$defs"]["relationship"];
    let kinds = def["properties"]["kind"]["enum"].as_array().unwrap();
    let clauses = def["allOf"].as_array().unwrap();
    assert_eq!(
        def["properties"]["related_ids"]["$ref"],
        "#/$defs/globalIds"
    );
    for kind in [KIND, "connects_structural_member_to_point"] {
        assert!(kinds.contains(&json!(kind)));
        assert!(clauses.contains(&json!({
            "if": {"properties": {"kind": {"const": kind}}},
            "then": {"properties": {"related_ids": {"maxItems": 1}}}
        })));
    }
}

#[test]
fn preserves_authored_curve_support_length_in_its_exact_slot() {
    let mut meta = model();
    let row = attach(&mut meta);
    row["supported_length"] = json!(0.375);
    let output = run(&meta).unwrap();
    let (m, _) = root(&output, "IFCSTRUCTURALCURVEMEMBER", 80);
    let (t, _) = root(&output, "IFCSTRUCTURALCURVECONNECTION", 88);
    let (_, record) = root(&output, "IFCRELCONNECTSSTRUCTURALMEMBER", 91);
    assert!(record.ends_with(&format!(",$,$,$,{m},{t},$,$,0.375,$);")));
    for (id, member, point) in [(83, 80, 81), (86, 84, 81), (87, 80, 82)] {
        link(&output, id, member, point, "IFCSTRUCTURALPOINTCONNECTION");
    }
    link(&output, 90, 89, 88, "IFCSTRUCTURALCURVECONNECTION");
}

#[test]
fn leaves_null_unset_and_keeps_zero_and_decimal_digits() {
    let mut meta = model();
    attach(&mut meta);
    let omitted = run(&meta).unwrap();
    let row = meta["relationships"]
        .as_array_mut()
        .unwrap()
        .last_mut()
        .unwrap();
    row["supported_length"] = Value::Null;
    let without_generated_metadata = |wire: &str| {
        wire.lines()
            .filter(|line| !line.starts_with("FILE_NAME("))
            .map(|line| {
                let Some((head, tail)) = line.split_once("('") else {
                    return line.to_owned();
                };
                let Some((_, class)) = head.split_once('=') else {
                    return line.to_owned();
                };
                let Some((guid, body)) = tail.split_once('\'') else {
                    return line.to_owned();
                };
                if !guid.strip_prefix("0f").is_some_and(|tail| {
                    tail.len() == 20 && tail.bytes().all(|c| c.is_ascii_digit())
                }) && matches!(
                    class,
                    "IFCPROPERTYSET"
                        | "IFCRELDEFINESBYPROPERTIES"
                        | "IFCGROUP"
                        | "IFCRELASSIGNSTOGROUP"
                        | "IFCRELDECLARES"
                ) {
                    return format!("{head}('<generated-id>'{body}");
                }
                line.to_owned()
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(
        without_generated_metadata(&run(&meta).unwrap()),
        without_generated_metadata(&omitted)
    );

    let raw = meta.to_string();
    for (number, step) in [
        ("0", "0.0"),
        ("375e-3", "375.0E-3"),
        ("0.374999999999999999999", "0.374999999999999999999"),
    ] {
        let payload = raw.replace(
            "\"supported_length\":null",
            &format!("\"supported_length\":{number}"),
        );
        let input = format!("{}{START}# {payload}\n{END}\n", scene_source());
        let parsed = parse_model_data(&input).unwrap();
        let mut scene = Scene::new();
        eval_script_typed(&mut scene, Dialect::Pipe, &input).unwrap();
        let output =
            export_scene_ifc_with_data(&scene, &parsed, "structural-member-curve.ifc").unwrap();
        let wire = String::from_utf8(output).unwrap();
        let (_, record) = root(&wire, "IFCRELCONNECTSSTRUCTURALMEMBER", 91);
        assert!(record.ends_with(&format!(",$,$,{step},$);")), "{record}");
    }
}

#[test]
fn rejects_authored_length_on_other_kinds_and_non_number_input() {
    let mut meta = model();
    let row = attach(&mut meta);
    row["kind"] = json!("connects_structural_member_to_point");
    row["related_ids"] = json!([guid(81)]);
    row["supported_length"] = json!(0.375);
    rejects(&meta, &[".supported_length", KIND]);

    for value in [
        json!("0.375"),
        json!(true),
        json!([]),
        json!({"value": 0.375}),
    ] {
        let mut meta = model();
        attach(&mut meta)["supported_length"] = value;
        rejects(&meta, &["supported_length must be a finite JSON number"]);
    }
}

#[test]
fn discovers_the_optional_curve_only_number_and_preserves_the_raw_route() {
    let schema: Value = serde_json::from_str(model_data_schema()).unwrap();
    let relationship = &schema["$defs"]["relationship"];
    assert_eq!(
        relationship["properties"]["supported_length"]["type"],
        json!(["number", "null"])
    );
    assert!(relationship["allOf"].as_array().unwrap().contains(&json!({
        "if": {"properties": {"kind": {"const": KIND}}},
        "else": {"properties": {"supported_length": {"type": "null"}}}
    })));

    let mut meta = model();
    meta["ifc_records"].as_array_mut().unwrap().push(json!({
        "entity":"IfcRelConnectsStructuralMember", "fields":{
            "GlobalId":guid(91), "RelatingStructuralMember":{"ref":guid(80)},
            "RelatedStructuralConnection":{"ref":guid(88)}, "SupportedLength":0.375
        }
    }));
    let wire = run(&meta).unwrap();
    let (_, record) = root(&wire, "IFCRELCONNECTSSTRUCTURALMEMBER", 91);
    assert!(record.ends_with(",$,$,0.375,$);"), "{record}");
}
