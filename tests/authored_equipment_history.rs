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
    assert!(kinds.contains(&json!("assigns_systems_to_port")));
}
