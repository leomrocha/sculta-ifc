use sculta_core::Scene;
use sculta_ifc::{
    export_scene_ifc_with_data,
    model_data::{model_data_schema, parse_model_data},
};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const HOUSE: &str = include_str!("fixtures/shading-device-type-maps/model.sculta");
const STAIR: &str = include_str!("fixtures/two-storey-stair/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";

fn guid(n: u32) -> String {
    format!("0D{n:020}")
}

fn fixture() -> (&'static str, Value) {
    let (script, annotation) = HOUSE.split_once(START).unwrap();
    let payload = annotation
        .split_once(END)
        .unwrap()
        .0
        .lines()
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    let mut data: Value = serde_json::from_str(&payload).unwrap();
    for n in [7, 8] {
        let row = object(&mut data, n);
        row["ifc_class"] = json!("IfcRailing");
        row["name"] = json!(format!("Authored railing {n}"));
        row.as_object_mut().unwrap().remove("predefined_type");
    }
    data["types"][0]["ifc_class"] = json!("IfcRailingType");
    data["types"][0]["name"] = json!("Repeated railing panel");
    data["types"][0]["predefined_type"] = json!("GUARDRAIL");
    (script, data)
}

fn object(data: &mut Value, n: u32) -> &mut Value {
    let guid = guid(n);
    data["objects"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["id"] == guid)
        .unwrap()
}

fn run(source: &str) -> Result<String, String> {
    let metadata = parse_model_data(source).map_err(|error| error.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, source).map_err(|error| error.to_string())?;
    let bytes = export_scene_ifc_with_data(&scene, &metadata, "railings.ifc")
        .map_err(|error| error.to_string())?;
    Ok(String::from_utf8(bytes).unwrap())
}

fn export(script: &str, model: &Value) -> Result<String, String> {
    run(&format!("{script}{START}# {model}\n{END}\n"))
}

fn line<'a>(wire: &'a str, class: &str, gid: &str) -> (&'a str, &'a str) {
    let marker = format!("={class}('{gid}',");
    let row = wire
        .lines()
        .find(|row| row.contains(&marker))
        .expect(&marker);
    (row.split_once('=').unwrap().0, row)
}

fn structure(wire: &str, type_guid: u32, mapped: bool, members: &[u32]) -> String {
    let (type_step, type_row) = line(wire, "IFCRAILINGTYPE", &guid(type_guid));
    assert!(type_row.ends_with(",.GUARDRAIL.);"));
    let map = wire
        .lines()
        .find(|line| line.contains("=IFCREPRESENTATIONMAP("))
        .unwrap()
        .split_once('=')
        .unwrap()
        .0;
    let slot = type_row.split(',').nth(6).unwrap();
    if mapped {
        assert_eq!(slot, format!("({map})"));
    } else {
        assert_eq!(slot, "$");
    }
    let relation = line(wire, "IFCRELDEFINESBYTYPE", &guid(31)).1;
    let member_steps = members
        .iter()
        .map(|n| {
            let (step, row) = line(wire, "IFCRAILING", &guid(*n));
            assert!(row.ends_with(",$);"));
            step
        })
        .collect::<Vec<_>>()
        .join(",");
    assert!(relation.ends_with(&format!(",({member_steps}),{type_step});")));
    map.to_owned()
}

fn stable(wire: &str) -> Vec<String> {
    let source_psets: Vec<_> = wire
        .lines()
        .filter_map(|row| {
            let (step, record) = row.split_once('=')?;
            let (_, tail) = record.strip_prefix("IFCPROPERTYSET('")?.split_once("',")?;
            [
                "$,'ScultaSourceIdentity',$,(",
                "$,'ScultaSourceAppearance',$,(",
                "$,'ScultaSourceGeometry',$,(",
            ]
            .iter()
            .any(|prefix| tail.starts_with(prefix))
            .then_some(step)
        })
        .collect();
    let scene_groups: Vec<_> = wire
        .lines()
        .filter_map(|row| {
            let (step, record) = row.split_once('=')?;
            let (_, tail) = record.strip_prefix("IFCGROUP('")?.split_once("',")?;
            matches!(tail, "$,'facade',$,$);" | "$,'facade/repeated',$,$);").then_some(step)
        })
        .collect();
    assert_eq!(source_psets.len(), 21);
    assert_eq!(scene_groups.len(), 2);
    let project = line(wire, "IFCPROJECT", &guid(1)).0;
    let project_link = format!("$,$,$,{project},(");
    let mut masked = 0;
    let rows = wire
        .lines()
        .filter(|row| !row.starts_with("FILE_NAME("))
        .map(|row| {
            if let Some((head, args)) = row.split_once("('") {
                if let Some((gid, tail)) = args.split_once("',") {
                    let Some((step, _)) = head.split_once('=') else {
                        return row.to_owned();
                    };
                    let related = tail
                        .strip_suffix(");")
                        .and_then(|record| record.rsplit_once(','))
                        .map(|(_, step)| step);
                    let generated = source_psets.contains(&step)
                        || scene_groups.contains(&step)
                        || (head.ends_with("=IFCRELDEFINESBYPROPERTIES")
                            && related.is_some_and(|step| source_psets.contains(&step)))
                        || (head.ends_with("=IFCRELASSIGNSTOGROUP")
                            && related.is_some_and(|step| scene_groups.contains(&step)))
                        || (head.ends_with("=IFCRELDECLARES") && tail.starts_with(&project_link));
                    if generated {
                        // Only the generated root identifier can vary between otherwise
                        // identical exports. Keep every STEP ID, authored GUID and reference.
                        assert_eq!(gid.len(), 22);
                        assert!(matches!(gid.as_bytes()[0], b'0'..=b'3'));
                        assert!(gid
                            .bytes()
                            .all(|b| { b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$') }));
                        assert!(!gid
                            .strip_prefix("0D")
                            .is_some_and(|suffix| { suffix.bytes().all(|b| b.is_ascii_digit()) }));
                        masked += 1;
                        return format!("{head}('<generated IFC GlobalId>',{tail}");
                    }
                }
            }
            row.to_owned()
        })
        .collect();
    assert_eq!(masked, 48);
    rows
}

fn omit_selector(value: &mut Value) {
    value["types"][0]
        .as_object_mut()
        .unwrap()
        .remove("body_map_from_occurrence");
}

fn require_error(script: &str, model: &Value, markers: &[&str]) {
    let diagnostic = export(script, model).unwrap_err();
    assert!(
        markers.iter().all(|m| diagnostic.contains(m)),
        "{markers:?}: {diagnostic}"
    );
}

#[test]
fn railing_type_map_changes_exactly_one_existing_ifc_field() {
    let (script, mut data) = fixture();
    let attached = export(script, &data).unwrap();
    let map = structure(&attached, 30, true, &[7, 8]);
    assert_eq!(attached.matches("=IFCREPRESENTATIONMAP(").count(), 1);
    assert_eq!(
        attached.matches(&format!("=IFCMAPPEDITEM({map},")).count(),
        2
    );
    assert!(line(&attached, "IFCSHADINGDEVICE", &guid(9))
        .1
        .ends_with(",.AWNING.);"));
    assert!(line(&attached, "IFCSHADINGDEVICE", &guid(10))
        .1
        .ends_with(",.SHUTTER.);"));

    data["types"][0]["body_map_from_occurrence"] = json!(guid(8));
    let other = export(script, &data).unwrap();
    assert_eq!(stable(&attached), stable(&other));
    data["types"][0]["body_map_from_occurrence"] = Value::Null;
    let null = export(script, &data).unwrap();
    omit_selector(&mut data);
    let omitted = export(script, &data).unwrap();
    assert_eq!(stable(&null), stable(&omitted));
    assert_eq!(structure(&omitted, 30, false, &[7, 8]), map);

    let chosen = line(&attached, "IFCRAILINGTYPE", &guid(30)).1;
    let absent = line(&omitted, "IFCRAILINGTYPE", &guid(30)).1;
    assert_eq!(chosen.replacen(&format!(",({map}),"), ",$,", 1), absent);
    assert_eq!(
        stable(&attached.replacen(chosen, absent, 1)),
        stable(&omitted)
    );
}

#[test]
fn selecting_one_occurrence_does_not_type_another_user_of_the_same_map() {
    let (script, mut data) = fixture();
    data["types"][0]["occurrence_ids"] = json!([guid(7)]);
    let out = export(script, &data).unwrap();
    let map = structure(&out, 30, true, &[7]);
    assert_eq!(out.matches("=IFCRELDEFINESBYTYPE(").count(), 1);
    assert_eq!(out.matches(&format!("=IFCMAPPEDITEM({map},")).count(), 2);
    assert!(line(&out, "IFCRAILING", &guid(8)).1.ends_with(",$);"));

    let old_stair = run(STAIR).unwrap();
    let (_, old_type) = line(&old_stair, "IFCRAILINGTYPE", "0s00000000000000000034");
    assert_eq!(old_type.split(',').nth(6), Some("$"));
}

#[test]
fn wrong_selector_and_nonmapped_target_are_reported_without_changing_model() {
    let (script, mut data) = fixture();
    data["types"][0]["body_map_from_occurrence"] = json!(guid(9));
    require_error(
        script,
        &data,
        &[
            "body_map_from_occurrence",
            "authored member of occurrence_ids",
        ],
    );

    let independent = object(&mut data, 9);
    independent["ifc_class"] = json!("IfcRailing");
    independent
        .as_object_mut()
        .unwrap()
        .remove("predefined_type");
    data["types"][0]["occurrence_ids"] = json!([guid(9)]);
    require_error(
        script,
        &data,
        &[
            "body_map_from_occurrence",
            "has no existing native mapped Body",
        ],
    );

    data["types"][0]["body_map_from_occurrence"] = json!(guid(7));
    data["types"][0]["occurrence_ids"] = json!([guid(7), guid(8), guid(9)]);
    require_error(
        script,
        &data,
        &[
            "body_map_from_occurrence",
            "must already use the same native Body map",
        ],
    );

    data["types"][0]["occurrence_ids"] = json!([guid(7), guid(8)]);
    data["types"][0]["ifc_class"] = json!("IfcRoofType");
    data["types"][0]["predefined_type"] = json!("GABLE_ROOF");
    require_error(script, &data, &["is IfcRailing", "expected IfcRoof"]);
}

#[test]
fn identical_stock_from_a_different_map_does_not_merge() {
    let (script, mut data) = fixture();
    let script = format!(
        "{script}separate_stock=box(1,.0625,.875,z0=0)\n\
        inst(separate_stock,at=[(3,-.1875,1.125)],name=\"decoy\",group=\"facade/control\")\n"
    );
    data["objects"].as_array_mut().unwrap().push(json!({
        "id":guid(11),"ifc_class":"IfcRailing","name":"Independent equal-size railing",
        "placement":{"origin":[3,-0.1875,1.125],"rotation_deg":0},
        "select":{"kind":"instance","group":"facade/control","name":"decoy"}
    }));
    data["types"][0]["occurrence_ids"] = json!([guid(7), guid(8), guid(11)]);
    require_error(
        &script,
        &data,
        &[
            "body_map_from_occurrence",
            "must already use the same native Body map",
        ],
    );
    omit_selector(&mut data);
    let out = export(&script, &data).unwrap();
    assert_eq!(out.matches("=IFCREPRESENTATIONMAP(").count(), 2);
    assert_eq!(out.matches("=IFCMAPPEDITEM(").count(), 3);
    assert_eq!(
        line(&out, "IFCRAILINGTYPE", &guid(30)).1.split(',').nth(6),
        Some("$")
    );
}

#[test]
fn selector_is_discoverable_and_still_limits_the_scope() {
    let schema: Value = serde_json::from_str(model_data_schema()).unwrap();
    let ty = &schema["$defs"]["typeAssignment"];
    assert!(ty["properties"]["body_map_from_occurrence"]["description"]
        .as_str()
        .unwrap()
        .contains("IfcRailing"));
    assert!(ty["allOf"][0]["then"]["properties"]["ifc_class"]["pattern"]
        .as_str()
        .unwrap()
        .contains("[Rr][Aa][Ii][Ll][Ii][Nn][Gg]"));
    let (script, mut data) = fixture();
    data["types"][0]["ifc_class"] = json!("IfcStairType");
    require_error(
        script,
        &data,
        &["body_map_from_occurrence", "support this Body map binding"],
    );
}
