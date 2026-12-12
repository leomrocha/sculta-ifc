use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const PUMP: &str = "0F00000000000000000001";
const PIPE: &str = "0F00000000000000000002";
const PORT: &str = "0F00000000000000000003";
const ROOM: &str = "0F00000000000000000004";
const HIST: &str = "0F00000000000000000010";
const PUMP_TYPE: &str = "0F00000000000000000011";
const HISTORY_LINK: &str = "0F00000000000000000040";

fn model() -> Value {
    json!({
        "objects":[
            {"id":PUMP,"ifc_class":"IfcPump","select":{"kind":"part","name":"pump"}},
            {"id":PIPE,"ifc_class":"IfcPipeSegment"},
            {"id":PORT,"ifc_class":"IfcDistributionPort"},
            {"id":ROOM,"ifc_class":"IfcSpace"}
        ],
        "types":[{"id":PUMP_TYPE,"ifc_class":"IfcPumpType","name":"Authored pump type",
                  "predefined_type":"CIRCULATOR","occurrence_ids":[PUMP]}],
        "relationships":[{"id":HISTORY_LINK,"kind":"assigns_history_to_equipment",
                          "relating_id":HIST,"related_ids":[PIPE,PUMP]}],
        "ifc_records":[{"key":"history","entity":"IfcPerformanceHistory","fields":{
            "GlobalId":HIST,"Name":"History fixture","LifeCyclePhase":"COMMISSIONING"
        }}]
    })
}

fn export(data: Value) -> Result<String, String> {
    let source = format!(
        "units(\"mm\")\npump=box(56,44,28,at=(32,80,40))\n# sculta-ifc:begin v1\n# {}\n# sculta-ifc:end\n",
        serde_json::to_string(&data).expect("serialize synthetic input")
    );
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "equipment-history.ifc")
        .map(|wire| String::from_utf8(wire).expect("IFC writer UTF-8 output"))
        .map_err(|why| why.to_string())
}

fn row_id<'a>(wire: &'a str, prefix: &str) -> &'a str {
    let mut rows = wire.lines().filter_map(|line| {
        let (id, fields) = line.split_once('=')?;
        fields.starts_with(prefix).then_some(id)
    });
    let row = rows.next().expect("one exact authored IFC row");
    assert!(
        rows.next().is_none(),
        "multiple authored rows match {prefix}"
    );
    row
}

#[test]
fn explicit_assignment_references_existing_history_and_both_existing_occurrences() {
    let wire = export(model()).expect("export explicit history relationship");
    let source = row_id(&wire, &format!("IFCPERFORMANCEHISTORY('{HIST}',"));
    let pump = row_id(&wire, &format!("IFCPUMP('{PUMP}',"));
    let pipe = row_id(&wire, &format!("IFCPIPESEGMENT('{PIPE}',"));
    assert!(wire.contains(&format!(
        "IFCRELASSIGNSTOCONTROL('{HISTORY_LINK}',$,$,$,({pipe},{pump}),$,{source});"
    )));
    assert_eq!(wire.matches("=IFCPERFORMANCEHISTORY(").count(), 1);
    assert_eq!(wire.matches("=IFCRELASSIGNSTOCONTROL(").count(), 1);
    assert!(!wire.contains("=IFCREGULARTIMESERIES("));
    assert!(!wire.contains("=IFCRELFLOWCONTROLELEMENTS("));
}

#[test]
fn history_can_remain_unassigned_and_relationship_id_is_optional() {
    let mut data = model();
    data["relationships"] = json!([]);
    let wire = export(data).expect("history without assignment");
    assert!(wire.contains(&format!("=IFCPERFORMANCEHISTORY('{HIST}',")));
    assert!(!wire.contains("=IFCRELASSIGNSTOCONTROL("));

    let mut anonymous = model();
    anonymous["relationships"][0]
        .as_object_mut()
        .expect("one assignment")
        .remove("id");
    let wire = export(anonymous).expect("write IFC technical relationship ID");
    assert_eq!(wire.matches("=IFCRELASSIGNSTOCONTROL(").count(), 1);
    assert!(!wire.contains(HISTORY_LINK));
}

#[test]
fn a_history_alias_wrong_case_and_another_class_do_not_become_a_source() {
    for value in ["history", "0f00000000000000000010", PUMP] {
        let mut data = model();
        data["relationships"][0]["relating_id"] = json!(value);
        let why = export(data).expect_err("requires an exact authored history GlobalId");
        assert!(
            why.contains("relating_id requires an authored IfcPerformanceHistory GlobalId"),
            "{why}"
        );
    }
    let mut missing = model();
    missing["ifc_records"][0]["fields"]
        .as_object_mut()
        .expect("history fields")
        .remove("GlobalId");
    let why = export(missing).expect_err("cannot refer to a history with a generated ID");
    assert!(why.contains("relating_id requires an authored IfcPerformanceHistory GlobalId"));
}

#[test]
fn targets_must_be_existing_distribution_occurrences() {
    for bad in [PUMP_TYPE, ROOM, PORT] {
        let mut data = model();
        data["relationships"][0]["related_ids"] = json!([PUMP, bad]);
        let why = export(data).expect_err("wrong IFC target class");
        assert!(
            why.contains("relationships[0].related_ids[1]")
                && why.contains("expected IfcDistributionElement"),
            "{why}"
        );
    }
    let mut invalid = model();
    invalid["relationships"][0]["related_ids"] = json!([PUMP, "0f00000000000000000002"]);
    let why = export(invalid).expect_err("case-altered target does not resolve");
    assert!(
        why.contains("related_ids") && why.contains("unknown identifier"),
        "{why}"
    );
}

#[test]
fn assignment_requires_a_nonempty_set_without_duplicates() {
    for bad in [json!([]), json!([PUMP, PUMP])] {
        let mut data = model();
        data["relationships"][0]["related_ids"] = bad;
        let why = export(data).expect_err("invalid related object SET");
        assert!(why.contains("relationships[0].related_ids"), "{why}");
    }
}

#[test]
fn the_broader_existing_schema_record_route_is_not_restricted() {
    let mut data = model();
    data["relationships"] = json!([]);
    data["ifc_records"]
        .as_array_mut()
        .expect("raw records")
        .push(json!({
            "entity":"IfcRelAssignsToControl","fields":{
                "GlobalId":HISTORY_LINK,"Name":"Author's separately scoped history",
                "RelatingControl":{"ref":"history"},"RelatedObjects":[{"ref":ROOM}]
            }
        }));
    let wire = export(data).expect("preserve general authored raw relation");
    let source = row_id(&wire, &format!("IFCPERFORMANCEHISTORY('{HIST}',"));
    let room = row_id(&wire, &format!("IFCSPACE('{ROOM}',"));
    assert!(wire.contains(&format!(
        "IFCRELASSIGNSTOCONTROL('{HISTORY_LINK}',$,'Author''s separately scoped history',$,({room}),$,{source});"
    )));
}

#[test]
fn compiled_schema_exposes_the_relationship_kind() {
    let wire = sculta_ifc::model_data::model_data_schema();
    let schema: Value = serde_json::from_str(wire).expect("compiled schema");
    let kinds = schema["$defs"]["relationship"]["properties"]["kind"]["enum"]
        .as_array()
        .expect("compiled relationship options");
    assert!(kinds.contains(&json!("assigns_history_to_equipment")));
    assert!(kinds.contains(&json!("assigns_history_to_spaces")));
    assert!(kinds.contains(&json!("assigns_systems_to_port")));
}

fn room_assignment() -> Value {
    json!({"id":"0F00000000000000000041","kind":"assigns_history_to_spaces",
           "relating_id":HIST,"related_ids":[ROOM]})
}

#[test]
fn room_and_equipment_assignments_reuse_one_existing_history() {
    let room_two = "0F00000000000000000005";
    let mut data = model();
    data["objects"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":room_two,"ifc_class":"IfcSpace"}));
    let mut room = room_assignment();
    room["related_ids"] = json!([room_two, ROOM]);
    data["relationships"].as_array_mut().unwrap().push(room);
    let wire = export(data).unwrap();

    let history = row_id(&wire, &format!("IFCPERFORMANCEHISTORY('{HIST}',"));
    let pump = row_id(&wire, &format!("IFCPUMP('{PUMP}',"));
    let pipe = row_id(&wire, &format!("IFCPIPESEGMENT('{PIPE}',"));
    let first = row_id(&wire, &format!("IFCSPACE('{ROOM}',"));
    let second = row_id(&wire, &format!("IFCSPACE('{room_two}',"));
    assert!(wire.contains(&format!(
        "IFCRELASSIGNSTOCONTROL('0F00000000000000000041',$,$,$,({second},{first}),$,{history});"
    )));
    assert!(wire.contains(&format!(
        "IFCRELASSIGNSTOCONTROL('{HISTORY_LINK}',$,$,$,({pipe},{pump}),$,{history});"
    )));
    assert_eq!(wire.matches("=IFCPERFORMANCEHISTORY(").count(), 1);
    assert_eq!(wire.matches("=IFCRELASSIGNSTOCONTROL(").count(), 2);
    assert!(!wire.contains("=IFCREGULARTIMESERIES("));
}

#[test]
fn room_assignment_refuses_missing_or_wrong_sources_and_targets() {
    for source in ["history", "0f00000000000000000010", PUMP, ROOM] {
        let mut data = model();
        let mut room = room_assignment();
        room["relating_id"] = json!(source);
        data["relationships"] = json!([room]);
        let why = export(data).unwrap_err();
        assert!(
            why.contains("relating_id requires an authored IfcPerformanceHistory GlobalId"),
            "{why}"
        );
    }
    for target in [PUMP, PUMP_TYPE, PORT, PIPE] {
        let mut data = model();
        let mut room = room_assignment();
        room["related_ids"] = json!([ROOM, target]);
        data["relationships"] = json!([room]);
        let why = export(data).unwrap_err();
        assert!(
            why.contains("related_ids[1]") && why.contains("expected IfcSpace"),
            "{why}"
        );
    }

    let mut data = model();
    data["relationships"] = json!([room_assignment()]);
    data["ifc_records"][0]["entity"] = json!("IfcControl");
    let why = export(data).unwrap_err();
    assert!(
        why.contains("relating_id requires an authored IfcPerformanceHistory GlobalId"),
        "{why}"
    );
}

#[test]
fn room_assignment_keeps_set_identity_and_does_not_resolve_raw_rooms() {
    let raw_room = "0F00000000000000000016";
    let mut data = model();
    data["ifc_records"].as_array_mut().unwrap().push(json!({
        "entity":"IfcSpace","fields":{"GlobalId":raw_room,"Name":"Raw room"}
    }));
    for targets in [
        json!([]),
        json!([ROOM, ROOM]),
        json!(["0f00000000000000000004"]),
        json!([raw_room]),
    ] {
        let mut bad = data.clone();
        let mut room = room_assignment();
        room["related_ids"] = targets;
        bad["relationships"] = json!([room]);
        let why = export(bad).unwrap_err();
        assert!(why.contains("related_ids"), "{why}");
    }
}

#[test]
fn room_and_raw_assignments_keep_distinct_ids_and_refuse_duplicate_ids() {
    let room_rel = "0F00000000000000000041";
    let raw_rel = "0F00000000000000000042";
    let mut data = model();
    data["relationships"] = json!([room_assignment()]);
    data["ifc_records"].as_array_mut().unwrap().push(json!({
        "entity":"IfcRelAssignsToControl","fields":{"GlobalId":raw_rel,"Name":"Authored raw row",
          "RelatingControl":{"ref":"history"},"RelatedObjects":[{"ref":ROOM}]}
    }));
    let wire = export(data.clone()).unwrap();
    let history = row_id(&wire, &format!("IFCPERFORMANCEHISTORY('{HIST}',"));
    let room = row_id(&wire, &format!("IFCSPACE('{ROOM}',"));
    assert!(wire.contains(&format!(
        "IFCRELASSIGNSTOCONTROL('{room_rel}',$,$,$,({room}),$,{history});"
    )));
    assert!(wire.contains(&format!(
        "IFCRELASSIGNSTOCONTROL('{raw_rel}',$,'Authored raw row',$,({room}),$,{history});"
    )));
    data["ifc_records"][1]["fields"]["GlobalId"] = json!(room_rel);
    let why = export(data).unwrap_err();
    assert!(
        why.to_ascii_lowercase().contains("duplicate") && why.contains(room_rel),
        "{why}"
    );
}

#[test]
fn room_assignment_accepts_no_selected_body_and_no_authored_relationship_id() {
    let mut data = model();
    let mut room = room_assignment();
    room["id"] = Value::Null;
    data["relationships"] = json!([room]);
    let wire = export(data).unwrap();
    let space = row_id(&wire, &format!("IFCSPACE('{ROOM}',"));
    let history = row_id(&wire, &format!("IFCPERFORMANCEHISTORY('{HIST}',"));
    assert!(wire.contains(&format!(",$,$,$,({space}),$,{history});")));
    assert_eq!(wire.matches("=IFCRELASSIGNSTOCONTROL(").count(), 1);
    assert!(!wire.contains("0F00000000000000000041"));
}
