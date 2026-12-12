use sculta_core::Scene;
use sculta_ifc::{
    export_scene_ifc_with_data,
    model_data::{model_data_schema, parse_model_data},
};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/structural-member-point/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";
const KIND: &str = "connects_structural_member_to_point";

fn guid(n: u32) -> String {
    format!("0f{n:020}")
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
    meta["relationships"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["kind"] == KIND)
        .unwrap()
}

fn run(meta: &Value) -> Result<String, String> {
    let input = format!("{}{START}# {meta}\n{END}\n", fixture().0);
    let parsed = parse_model_data(&input).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &input).map_err(|why| why.to_string())?;
    let output = export_scene_ifc_with_data(&scene, &parsed, "structural-member-point.ifc")
        .map_err(|why| why.to_string())?;
    Ok(String::from_utf8(output).unwrap())
}

fn record<'a>(wire: &'a str, ty: &str, n: u32) -> (&'a str, &'a str) {
    let marker = format!("={ty}('{}',", guid(n));
    let line = wire
        .lines()
        .find(|line| line.contains(&marker))
        .unwrap_or_else(|| panic!("no IFC {ty} with {}", guid(n)));
    line.split_once('=').map(|(key, _)| (key, line)).unwrap()
}

fn link(wire: &str, n: u32, member: u32, point: u32) {
    let (a, _) = record(wire, "IFCSTRUCTURALCURVEMEMBER", member);
    let (b, _) = record(wire, "IFCSTRUCTURALPOINTCONNECTION", point);
    let (_, actual) = record(wire, "IFCRELCONNECTSSTRUCTURALMEMBER", n);
    assert!(
        actual.ends_with(&format!(",$,$,$,{a},{b},$,$,$,$);")),
        "{actual}"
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
fn connects_exact_authored_member_and_node_without_optional_analysis_data() {
    let (_, input) = fixture();
    let wire = run(&input).unwrap();
    link(&wire, 83, 80, 81);
    link(&wire, 86, 84, 81);
    link(&wire, 87, 80, 82);
    assert_eq!(wire.matches("=IFCRELCONNECTSSTRUCTURALMEMBER(").count(), 3);
    assert_eq!(wire.matches("=IFCSTRUCTURALCURVEMEMBER(").count(), 2);
    assert_eq!(wire.matches("=IFCSTRUCTURALPOINTCONNECTION(").count(), 2);
    assert_eq!(wire.matches("=IFCTOPOLOGYREPRESENTATION(").count(), 4);
    assert_eq!(wire.matches("=IFCREPRESENTATIONMAP(").count(), 2);
    for marker in [
        "=IFCBOUNDARYNODECONDITION(",
        "=IFCSTRUCTURALANALYSISMODEL(",
        "=IFCSTRUCTURALLOADCASE(",
        "=IFCRELCONNECTSWITHECCENTRICITY(",
    ] {
        assert!(!wire.contains(marker), "invented {marker}");
    }
}

#[test]
fn omission_keeps_raw_relationships_and_only_the_author_can_add_a_second_link() {
    let (_, mut input) = fixture();
    input["relationships"]
        .as_array_mut()
        .unwrap()
        .retain(|r| r["kind"] != KIND);
    let previous = run(&input).unwrap();
    link(&previous, 86, 84, 81);
    link(&previous, 87, 80, 82);
    assert_eq!(
        previous.matches("=IFCRELCONNECTSSTRUCTURALMEMBER(").count(),
        2
    );

    let (_, mut input) = fixture();
    input["relationships"].as_array_mut().unwrap().push(json!({
        "kind": KIND,"id":guid(85),"relating_id":guid(84),"related_ids":[guid(82)]
    }));
    let changed = run(&input).unwrap();
    link(&changed, 83, 80, 81);
    link(&changed, 85, 84, 82);
    link(&changed, 86, 84, 81);
    link(&changed, 87, 80, 82);
    assert_eq!(
        changed.matches("=IFCRELCONNECTSSTRUCTURALMEMBER(").count(),
        4
    );
}

#[test]
fn raw_counterpart_and_no_id_are_independent() {
    let (_, mut input) = fixture();
    input["relationships"]
        .as_array_mut()
        .unwrap()
        .retain(|r| r["kind"] != KIND);
    input["ifc_records"].as_array_mut().unwrap().push(json!({
        "entity":"IfcRelConnectsStructuralMember","fields":{
            "GlobalId":guid(83),"RelatingStructuralMember":{"ref":guid(80)},
            "RelatedStructuralConnection":{"ref":guid(81)}}
    }));
    link(&run(&input).unwrap(), 83, 80, 81);

    let (_, mut input) = fixture();
    row(&mut input).as_object_mut().unwrap().remove("id");
    let wire = run(&input).unwrap();
    assert!(!wire.contains(&format!("'{}'", guid(83))));
    let (member, _) = record(&wire, "IFCSTRUCTURALCURVEMEMBER", 80);
    let (point, _) = record(&wire, "IFCSTRUCTURALPOINTCONNECTION", 81);
    let suffix = format!(",$,$,$,{member},{point},$,$,$,$);");
    assert_eq!(
        wire.lines()
            .filter(
                |line| line.contains("=IFCRELCONNECTSSTRUCTURALMEMBER(") && line.ends_with(&suffix)
            )
            .count(),
        1
    );
}

#[test]
fn wrong_endpoint_classes_fail_even_if_the_ids_exist() {
    let (_, original) = fixture();
    let mut input = original.clone();
    row(&mut input)["relating_id"] = json!(guid(9));
    rejects(
        &input,
        &[
            ".relating_id",
            "IfcBeam",
            "expected IfcStructuralCurveMember",
        ],
    );

    let mut input = original.clone();
    row(&mut input)["related_ids"] = json!([guid(84)]);
    rejects(
        &input,
        &[
            ".related_ids[0]",
            "IfcStructuralCurveMember",
            "expected IfcStructuralPointConnection",
        ],
    );

    let mut input = original;
    row(&mut input)["relating_id"] = json!(guid(81));
    row(&mut input)["related_ids"] = json!([guid(80)]);
    rejects(
        &input,
        &[
            ".relating_id",
            "IfcStructuralPointConnection",
            "expected IfcStructuralCurveMember",
        ],
    );
}

#[test]
fn requires_one_explicit_existing_global_id_at_each_endpoint() {
    let (_, original) = fixture();
    for related in [
        json!([]),
        json!([guid(81), guid(82)]),
        json!([guid(81), guid(81)]),
    ] {
        let mut input = original.clone();
        row(&mut input)["related_ids"] = related;
        rejects(&input, &[".related_ids", "supply exactly one authored"]);
    }
    let mut input = original.clone();
    row(&mut input)["relating_id"] = json!("analytical-record-member");
    rejects(
        &input,
        &[
            ".relating_id references unknown identifier",
            "analytical-record-member",
        ],
    );

    let mut input = original;
    row(&mut input)["related_ids"] = json!([guid(99)]);
    rejects(
        &input,
        &[".related_ids references unknown identifier", &guid(99)],
    );
}

#[test]
fn duplicate_root_id_and_non_connection_fields_do_not_write() {
    let (_, original) = fixture();
    let mut input = original.clone();
    row(&mut input)["id"] = json!(guid(86));
    rejects(&input, &["duplicates GlobalId", &guid(86)]);

    let mut input = original.clone();
    row(&mut input)["factor"] = json!(1);
    rejects(&input, &[".factor", "only groups_by_factor"]);

    let mut input = original;
    row(&mut input)["operation"] = json!("not a task");
    rejects(&input, &[".operation", "only assigns_products_to_task"]);
}

#[test]
fn compiled_schema_discovers_the_typed_point_relation_without_restricting_other_kinds() {
    let schema: Value = serde_json::from_str(model_data_schema()).unwrap();
    let def = &schema["$defs"]["relationship"];
    assert!(def["properties"]["kind"]["enum"]
        .as_array()
        .unwrap()
        .contains(&json!(KIND)));
    assert_eq!(
        def["properties"]["related_ids"]["$ref"],
        "#/$defs/globalIds"
    );
    let clause = def["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["if"]["properties"]["kind"]["const"] == KIND)
        .unwrap();
    assert_eq!(clause["then"]["properties"]["related_ids"]["maxItems"], 1);
}
fn raw_condition(key: &str, class: &str, name: &str) -> Value {
    json!({"key":key,"entity":class,"fields":{"Name":name}})
}

#[test]
fn writes_the_explicit_point_link_condition_without_replacing_the_node_condition() {
    let (_, mut input) = fixture();
    let raw = input["ifc_records"].as_array_mut().unwrap();
    raw.iter_mut()
        .find(|r| r["key"] == "analytical-record-start")
        .unwrap()["fields"]["AppliedCondition"] = json!({"ref":"node-condition"});
    raw.push(raw_condition(
        "node-condition",
        "IfcBoundaryNodeCondition",
        "Independent node support",
    ));
    raw.push(raw_condition(
        "link-condition",
        "IfcBoundaryNodeConditionWarping",
        "Independent link warping",
    ));
    row(&mut input)["applied_condition_ref"] = json!({"ref":"link-condition"});
    let wire = run(&input).expect("write the authored condition on the point link");
    let (a, _) = record(&wire, "IFCSTRUCTURALCURVEMEMBER", 80);
    let (b, node) = record(&wire, "IFCSTRUCTURALPOINTCONNECTION", 81);
    let (_, link) = record(&wire, "IFCRELCONNECTSSTRUCTURALMEMBER", 83);
    let key = |name: &str| {
        wire.lines()
            .find(|r| r.contains(name))
            .unwrap()
            .split_once('=')
            .unwrap()
            .0
    };
    let node_condition = key("=IFCBOUNDARYNODECONDITION('Independent node support'");
    let link_condition = key("=IFCBOUNDARYNODECONDITIONWARPING('Independent link warping'");
    assert_ne!(node_condition, link_condition);
    assert!(node.contains(&format!(",{node_condition},")), "{node}");
    assert!(
        link.ends_with(&format!(",$,$,$,{a},{b},{link_condition},$,$,$);")),
        "{link}"
    );

    row(&mut input)["applied_condition_ref"] = Value::Null;
    let wire = run(&input).expect("explicit null leaves the link slot unset");
    link_unset(&wire);
}

fn link_unset(wire: &str) {
    link(wire, 83, 80, 81);
    assert!(wire.contains("=IFCBOUNDARYNODECONDITION('Independent node support'"));
}

#[test]
fn point_link_condition_checks_reference_role_and_keeps_the_raw_route() {
    let (_, mut input) = fixture();
    row(&mut input)["applied_condition_ref"] = json!({"ref":"MissingCondition"});
    rejects(
        &input,
        &[
            "applied_condition_ref",
            "unknown authored IFC record reference",
        ],
    );
    row(&mut input)["applied_condition_ref"] = json!({"ref":"analytical-up"});
    rejects(
        &input,
        &[
            "applied_condition_ref",
            "IfcDirection",
            "IfcBoundaryNodeCondition",
        ],
    );
    row(&mut input)["kind"] = json!("connects_structural_member_to_curve");
    rejects(
        &input,
        &[
            "applied_condition_ref",
            "only connects_structural_member_to_point",
        ],
    );
}

fn add_point_link_frame(m: &mut Value, axis: Option<[i32; 3]>, reference: Option<[i32; 3]>) {
    let rows = m["ifc_records"].as_array_mut().unwrap();
    rows.push(
        json!({"key":"link-frame-origin","entity":"IfcCartesianPoint",
                    "fields":{"Coordinates":[0,0,0]}}),
    );
    let mut fields = json!({"Location":{"ref":"link-frame-origin"}});
    if let Some(axis) = axis {
        rows.push(json!({"key":"link-frame-axis","entity":"IfcDirection",
                        "fields":{"DirectionRatios":axis}}));
        fields["Axis"] = json!({"ref":"link-frame-axis"});
    }
    if let Some(reference) = reference {
        rows.push(json!({"key":"link-frame-ref","entity":"IfcDirection",
                        "fields":{"DirectionRatios":reference}}));
        fields["RefDirection"] = json!({"ref":"link-frame-ref"});
    }
    rows.push(json!({"key":"point-link-frame","entity":"IfcAxis2Placement3D","fields":fields}));
    row(m)["condition_coordinate_system_ref"] = json!({"ref":"point-link-frame"});
}

#[test]
fn attaches_the_authored_frame_in_the_last_slot_without_inventing_a_condition() {
    let (_, mut m) = fixture();
    add_point_link_frame(&mut m, Some([0, -2, 0]), Some([3, 0, 0]));
    let wire = run(&m).expect("existing frame fits the point link");
    let (a, _) = record(&wire, "IFCSTRUCTURALCURVEMEMBER", 80);
    let (b, _) = record(&wire, "IFCSTRUCTURALPOINTCONNECTION", 81);
    let (_, link) = record(&wire, "IFCRELCONNECTSSTRUCTURALMEMBER", 83);
    let (_, frame) = link.trim_end_matches(");").rsplit_once(',').unwrap();
    assert!(frame.starts_with('#') && link.ends_with(&format!(",{a},{b},$,$,$,{frame});")));
    assert!(wire.contains(&format!("{frame}=IFCAXIS2PLACEMENT3D(")));
    assert!(wire.contains("IFCDIRECTION((0.0,-2.0,0.0))"));
    assert!(wire.contains("IFCDIRECTION((3.0,0.0,0.0))"));
    row(&mut m)["condition_coordinate_system_ref"] = Value::Null;
    let wire = run(&m).expect("null emits no frame");
    let (_, link) = record(&wire, "IFCRELCONNECTSSTRUCTURALMEMBER", 83);
    assert!(link.ends_with(",$,$,$,$);"));
}

#[test]
fn accepts_both_axes_omitted_and_reports_one_sided_or_parallel_frames() {
    let (_, mut omitted) = fixture();
    add_point_link_frame(&mut omitted, None, None);
    assert!(run(&omitted).is_ok());
    let (_, mut one) = fixture();
    add_point_link_frame(&mut one, Some([0, 0, 1]), None);
    rejects(
        &one,
        &["condition_coordinate_system_ref", "AxisAndRefDirProvision"],
    );
    let (_, mut parallel) = fixture();
    add_point_link_frame(&mut parallel, Some([0, 0, 1]), Some([0, 0, -5]));
    rejects(
        &parallel,
        &["condition_coordinate_system_ref", "AxisToRefDirPosition"],
    );
}
