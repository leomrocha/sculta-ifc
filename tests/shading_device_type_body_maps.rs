use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/shading-device-type-maps/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";
const PATH: &str = "types[0].body_map_from_occurrence";

fn guid(n: u32) -> String {
    format!("0D{n:020}")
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

fn export(extra: &str, data: Value) -> Result<String, String> {
    let (scene, _) = fixture();
    let source = format!("{scene}{extra}{START}# {data}\n{END}\n");
    let metadata = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let out = export_scene_ifc_with_data(&scene, &metadata, "device.ifc")
        .map_err(|why| why.to_string())?;
    Ok(String::from_utf8(out).unwrap())
}

fn type_record(text: &str) -> &str {
    let mark = format!("=IFCSHADINGDEVICETYPE('{}',", guid(30));
    text.lines().find(|line| line.contains(&mark)).unwrap()
}

fn type_map(text: &str) -> &str {
    type_record(text).split(',').nth(6).unwrap()
}

fn normal_data(text: &str, unset_type_map: bool) -> String {
    let type_line = type_record(text);
    text.split_once("\nDATA;\n")
        .unwrap()
        .1
        .lines()
        .map(|line| {
            let (prefix, arguments) = line.split_once("('").unwrap_or((line, ""));
            if unset_type_map && line == type_line {
                let mut fields = line.split(',').collect::<Vec<_>>();
                fields[6] = "$";
                fields.join(",")
            } else if prefix.ends_with("=IFCPROPERTYSET")
                || prefix.ends_with("=IFCRELDEFINESBYPROPERTIES")
                || prefix.ends_with("=IFCRELDECLARES")
                || prefix.ends_with("=IFCGROUP")
                || prefix.ends_with("=IFCRELASSIGNSTOGROUP")
            {
                let (_, after_id) = arguments.split_once('\'').unwrap();
                format!("{prefix}('<generated>'{after_id}")
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn refuses(extra: &str, data: Value, field: &str, detail: &str) {
    let reason = export(extra, data).unwrap_err();
    assert!(
        reason.contains(field) && reason.contains(detail),
        "wanted {field:?} / {detail:?}; got {reason}"
    );
}

#[test]
fn attaches_the_exact_map_already_shared_by_the_two_shutters() {
    let (_, data) = fixture();
    let output = export("", data).unwrap();
    let map = type_map(&output).trim_matches(['(', ')']);
    assert!(map.starts_with('#'));
    assert_eq!(output.matches("=IFCREPRESENTATIONMAP(").count(), 1);
    assert_eq!(
        output
            .matches(&format!("{map}=IFCREPRESENTATIONMAP("))
            .count(),
        1
    );
    assert_eq!(output.matches(&format!("=IFCMAPPEDITEM({map},")).count(), 2);
    assert!(type_record(&output).ends_with(",.SHUTTER.);"));
    assert!(output.contains(&format!("=IFCRELDEFINESBYTYPE('{}',", guid(31))));
    assert!(!output.contains("=IFCRELVOIDS"));
    assert!(!output.contains("=IFCRELFILLS"));
    assert!(!output.contains("=IFCOPENINGELEMENT"));
}

#[test]
fn omission_and_null_keep_map_slot_unset_without_rewriting_any_instance() {
    let (_, mut meta) = fixture();
    let bound = export("", meta.clone()).unwrap();
    meta["types"][0]
        .as_object_mut()
        .unwrap()
        .remove("body_map_from_occurrence");
    let omitted = export("", meta.clone()).unwrap();
    meta["types"][0]["body_map_from_occurrence"] = Value::Null;
    let null = export("", meta).unwrap();
    assert_eq!(type_map(&omitted), "$");
    assert_eq!(type_map(&null), "$");
    assert_eq!(normal_data(&omitted, false), normal_data(&null, false));
    assert_eq!(normal_data(&bound, true), normal_data(&omitted, false));
}

#[test]
fn rejects_an_unassigned_or_unmapped_source_without_selecting_any_replacement() {
    let (_, mut meta) = fixture();
    meta["types"][0]["body_map_from_occurrence"] = json!(guid(10));
    refuses(
        "",
        meta.clone(),
        PATH,
        "must be an authored member of occurrence_ids",
    );
    meta["types"][0]["occurrence_ids"] = json!([guid(10)]);
    refuses(
        "",
        meta.clone(),
        "types[].occurrence_ids",
        "must omit its occurrence predefined_type",
    );
    let id = guid(10);
    let occurrence = meta["objects"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|obj| obj["id"].as_str() == Some(id.as_str()))
        .unwrap();
    assert!(occurrence
        .as_object_mut()
        .unwrap()
        .remove("predefined_type")
        .is_some());
    refuses("", meta, PATH, "has no existing native mapped Body");
}

#[test]
fn rejects_different_existing_map_identities_even_where_source_solids_look_equal() {
    let (_, mut meta) = fixture();
    let extra = concat!(
        "alternate_stock=box(1,.0625,.875,z0=0)\n",
        "inst(alternate_stock,at=[(7,-.1875,1.125)],name=\"separate_shutter\",group=\"facade/contrast\")\n"
    );
    meta["objects"].as_array_mut().unwrap().push(json!({
        "id":guid(11),"ifc_class":"IfcShadingDevice",
        "select":{"kind":"instance","name":"separate_shutter","group":"facade/contrast"}
    }));
    meta["types"][0]["occurrence_ids"] = json!([guid(7), guid(8), guid(11)]);
    refuses(
        extra,
        meta,
        PATH,
        "must already use the same native Body map",
    );
}

#[test]
fn unrelated_type_and_occurrence_pairing_remain_scoped() {
    let (_, mut meta) = fixture();
    meta["types"][0]["ifc_class"] = json!("IfcWallType");
    refuses("", meta, PATH, "support this Body map binding");
    let (_, mut meta) = fixture();
    let a = meta["objects"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["id"].as_str().is_some_and(|id| id == guid(7)))
        .unwrap();
    a["ifc_class"] = json!("IfcWindow");
    refuses("", meta, "types[0]", "IfcShadingDevice");
}
