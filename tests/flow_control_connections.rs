use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FLOW_A: &str = "0N00000000000000000001";
const FLOW_B: &str = "0n00000000000000000001";
const CTRL_A: &str = "0N00000000000000000002";
const CTRL_B: &str = "0n00000000000000000002";
const CTRL_C: &str = "0N00000000000000000003";
const FLOW_METER: &str = "0N00000000000000000004";
const PORT: &str = "0N00000000000000000005";
const LINK: &str = "0N00000000000000000006";

fn relation(flow: &str, controls: &[&str]) -> Value {
    json!({"flow_element_id": flow, "control_element_ids": controls})
}

fn raw_relation(flow: &str, control: &str) -> Value {
    json!({"entity": "IfcRelFlowControlElements", "fields": {
        "RelatingFlowElement": {"ref": flow}, "RelatedControlElements": [{"ref": control}]
    }})
}

fn export(relations: &[Value], raw: &[Value]) -> Result<String, String> {
    let model = json!({
        "objects": [
            {"id": FLOW_A, "ifc_class": "IfcValve", "select": {"kind": "part", "name": "a"}},
            {"id": FLOW_B, "ifc_class": "IfcValve", "select": {"kind": "part", "name": "b"}},
            {"id": CTRL_A, "ifc_class": "IfcSensor", "select": {"kind": "part", "name": "c"}},
            {"id": CTRL_B, "ifc_class": "IfcSensor"},
            {"id": CTRL_C, "ifc_class": "IfcProtectiveDeviceTrippingUnit"},
            {"id": FLOW_METER, "ifc_class": "IfcFlowMeter"},
            {"id": PORT, "ifc_class": "IfcDistributionPort"}
        ],
        "flow_control_connections": relations,
        "ifc_records": raw,
    });
    let text = format!(
        "units(\"mm\")\na=box(70,50,5,z0=0)\nb=box(70,50,5,z0=0) | move(90,5,0)\nc=box(10,8,7,at=(15,5,5))\n# sculta-ifc:begin v1\n# {}\n# sculta-ifc:end\n",
        serde_json::to_string(&model).unwrap()
    );
    let metadata = parse_model_data(&text).map_err(|error| error.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &text).map_err(|error| error.to_string())?;
    let bytes = export_scene_ifc_with_data(&scene, &metadata, "flow.ifc")
        .map_err(|error| error.to_string())?;
    String::from_utf8(bytes).map_err(|error| error.to_string())
}

fn find<'a>(spf: &'a str, guid: &str, typ: &str) -> (&'a str, &'a str) {
    let token = format!("={typ}('{guid}',");
    spf.lines()
        .find_map(|line| line.split_once(&token))
        .unwrap_or_else(|| panic!("missing {token}"))
}

#[test]
fn emits_the_ifc_set_first_and_each_exact_authored_role() {
    let mut authored = relation(FLOW_A, &[CTRL_C, CTRL_A]);
    authored["id"] = json!(LINK);
    authored["name"] = json!("operator's input");
    authored["description"] = json!("Explicit author text.");
    let spf = export(&[authored, relation(FLOW_B, &[CTRL_B])], &[]).unwrap();
    let (a, _) = find(&spf, FLOW_A, "IFCVALVE");
    let (c, _) = find(&spf, CTRL_A, "IFCSENSOR");
    let (e, _) = find(&spf, CTRL_C, "IFCPROTECTIVEDEVICETRIPPINGUNIT");
    let (_, args) = find(&spf, LINK, "IFCRELFLOWCONTROLELEMENTS");
    assert_eq!(
        args,
        format!("$,'operator''s input','Explicit author text.',({e},{c}),{a});")
    );
    assert_eq!(spf.matches("=IFCRELFLOWCONTROLELEMENTS(").count(), 2);
    assert_eq!(spf.matches("=IFCDISTRIBUTIONPORT(").count(), 1);
    assert!(!spf.contains("=IFCRELCONNECTSPORTS("));
}

#[test]
fn absence_does_not_infer_sensing_and_disjoint_raw_records_still_export() {
    assert!(!export(&[], &[])
        .unwrap()
        .contains("=IFCRELFLOWCONTROLELEMENTS("));
    let raw = raw_relation(FLOW_B, CTRL_B);
    assert_eq!(
        export(&[], std::slice::from_ref(&raw))
            .unwrap()
            .matches("=IFCRELFLOWCONTROLELEMENTS(")
            .count(),
        1
    );
    let spf = export(&[relation(FLOW_A, &[CTRL_A])], &[raw]).unwrap();
    assert_eq!(spf.matches("=IFCRELFLOWCONTROLELEMENTS(").count(), 2);
}

#[test]
fn refuses_wrong_roles_unknown_ids_and_invalid_sets() {
    for (row, diagnostic) in [
        (
            relation(CTRL_A, &[CTRL_B]),
            "requires IfcDistributionFlowElement",
        ),
        (
            relation(FLOW_A, &[FLOW_METER]),
            "requires IfcDistributionControlElement",
        ),
        (
            relation(FLOW_A, &[PORT]),
            "requires IfcDistributionControlElement",
        ),
        (
            relation(FLOW_A, &[FLOW_A]),
            "requires IfcDistributionControlElement",
        ),
        (relation(LINK, &[CTRL_A]), "references unknown object"),
        (relation(FLOW_A, &[LINK]), "references unknown object"),
        (relation(FLOW_A, &[]), "control_element_ids cannot be empty"),
        (
            relation(FLOW_A, &[CTRL_A, CTRL_A]),
            "control_element_ids repeats",
        ),
    ] {
        let error = export(&[row], &[]).unwrap_err();
        assert!(error.contains(diagnostic), "{diagnostic}: {error}");
    }
}

#[test]
fn no_endpoint_may_participate_twice_and_no_records_are_merged() {
    for (second, diagnostic) in [
        (
            relation(FLOW_A, &[CTRL_B]),
            "HasControlElements allows at most one",
        ),
        (
            relation(FLOW_B, &[CTRL_A]),
            "AssignedToFlowElement allows at most one",
        ),
    ] {
        let error = export(&[relation(FLOW_A, &[CTRL_A]), second], &[]).unwrap_err();
        assert!(error.contains(diagnostic), "{error}");
    }
    for (raw, diagnostic) in [
        (raw_relation(FLOW_A, CTRL_B), "fields.RelatingFlowElement"),
        (
            raw_relation(FLOW_B, CTRL_A),
            "fields.RelatedControlElements[0]",
        ),
    ] {
        let error = export(&[relation(FLOW_A, &[CTRL_A])], &[raw]).unwrap_err();
        assert!(error.contains(diagnostic), "{error}");
        assert!(
            error.contains("already has a native flow-control relationship"),
            "{error}"
        );
    }
}

#[test]
fn validates_authored_link_id_and_ifc_label() {
    let mut row = relation(FLOW_A, &[CTRL_A]);
    row["id"] = json!(FLOW_A);
    assert!(export(&[row.clone()], &[])
        .unwrap_err()
        .contains("duplicates GlobalId"));
    row["id"] = Value::Null;
    row["name"] = json!("Ω".repeat(256));
    assert!(export(&[row], &[])
        .unwrap_err()
        .contains("IfcLabel allows at most 255 characters"));
}

const RAW_CONTROL: &str = "0N00000000000000000007";
const RAW_CONTROL_KEY: &str = "0N00000000000000000008";

fn raw_control() -> Value {
    json!({
        "entity":"IfcSensor",
        "key":RAW_CONTROL_KEY,
        "fields":{
            "GlobalId":RAW_CONTROL,
            "Name":"Authored independent temperature sensor",
            "PredefinedType":"TEMPERATURESENSOR"
        }
    })
}

#[test]
fn native_controls_reference_an_existing_raw_sensor_by_exact_global_id() {
    let mut authored = relation(FLOW_A, &[RAW_CONTROL, CTRL_A]);
    authored["id"] = json!(LINK);
    authored["name"] = json!("Authored sensing");
    authored["description"] = json!("Explicit author text.");
    let spf = export(&[authored], &[raw_control(), raw_relation(FLOW_B, CTRL_B)]).unwrap();
    let (a, _) = find(&spf, FLOW_A, "IFCVALVE");
    let (c, _) = find(&spf, CTRL_A, "IFCSENSOR");
    let (raw, fields) = find(&spf, RAW_CONTROL, "IFCSENSOR");
    assert_eq!(
        fields,
        "$,'Authored independent temperature sensor',$,$,$,$,$,.TEMPERATURESENSOR.);"
    );
    let (_, args) = find(&spf, LINK, "IFCRELFLOWCONTROLELEMENTS");
    assert_eq!(
        args,
        format!("$,'Authored sensing','Explicit author text.',({raw},{c}),{a});")
    );
    assert_eq!(
        spf.matches(&format!("=IFCSENSOR('{RAW_CONTROL}',")).count(),
        1
    );
    assert_eq!(spf.matches("=IFCRELFLOWCONTROLELEMENTS(").count(), 2);
    assert!(!spf.contains("=IFCRELCONNECTSPORTS("));

    let raw = export(&[], &[raw_control(), raw_relation(FLOW_A, RAW_CONTROL_KEY)]).unwrap();
    assert_eq!(raw.matches("=IFCRELFLOWCONTROLELEMENTS(").count(), 1);
}

#[test]
fn raw_control_keys_and_wrong_endpoint_classes_are_refused() {
    let wrong = json!({
        "entity":"IfcFlowMeter",
        "fields":{"GlobalId":RAW_CONTROL,"PredefinedType":"WATERMETER"}
    });
    let missing_global_id = json!({
        "entity":"IfcSensor","key":RAW_CONTROL,"fields":{"PredefinedType":"TEMPERATURESENSOR"}
    });
    for (id, record, diagnostic) in [
        (RAW_CONTROL_KEY, raw_control(), "references unknown object"),
        (RAW_CONTROL, missing_global_id, "references unknown object"),
        (
            RAW_CONTROL,
            wrong,
            "requires IfcDistributionControlElement",
        ),
    ] {
        let why = export(&[relation(FLOW_A, &[id])], &[record]).unwrap_err();
        assert!(
            why.contains("control_element_ids[0]") && why.contains(diagnostic),
            "{why}"
        );
    }
    let raw_flow = json!({
        "entity":"IfcValve","fields":{"GlobalId":RAW_CONTROL,"PredefinedType":"ISOLATING"}
    });
    let why = export(&[relation(RAW_CONTROL, &[CTRL_A])], &[raw_flow]).unwrap_err();
    assert!(
        why.contains("flow_element_id") && why.contains("references unknown object"),
        "{why}"
    );
}

#[test]
fn rejects_any_second_flow_control_assignment_to_the_same_raw_sensor() {
    for alias in [RAW_CONTROL, RAW_CONTROL_KEY] {
        let why = export(
            &[relation(FLOW_A, &[RAW_CONTROL])],
            &[raw_control(), raw_relation(FLOW_B, alias)],
        )
        .unwrap_err();
        assert!(why.contains("fields.RelatedControlElements[0]"), "{why}");
        assert!(why.contains("AssignedToFlowElement allows at most one"), "{why}");
    }
    let why = export(
        &[
            relation(FLOW_A, &[RAW_CONTROL]),
            relation(FLOW_B, &[RAW_CONTROL]),
        ],
        &[raw_control()],
    )
    .unwrap_err();
    assert!(why.contains("AssignedToFlowElement allows at most one"), "{why}");
}
