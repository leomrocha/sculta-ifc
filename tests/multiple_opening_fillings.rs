use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

fn source() -> (&'static str, Value) {
    source_parts(include_str!(
        "fixtures/multiple-opening-fillings/door-transom.sculta"
    ))
}

fn source_parts(source: &'static str) -> (&'static str, Value) {
    let (geometry, annotation) = source.split_once("# sculta-ifc:begin v1\n").unwrap();
    let json = annotation
        .lines()
        .take_while(|line| *line != "# sculta-ifc:end")
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    (geometry, serde_json::from_str(&json).unwrap())
}

fn record(guid: &str, typ: &str, spf: &str) -> (String, String) {
    let prefix = format!("={typ}('{guid}',");
    let (record, fields) = spf
        .lines()
        .find_map(|line| line.split_once(&prefix))
        .unwrap_or_else(|| panic!("missing {prefix}"));
    (record.into(), fields.into())
}

fn write(data: Value) -> Result<String, String> {
    let (geometry, _) = source();
    write_with_geometry(data, geometry)
}

fn write_with_geometry(data: Value, geometry: &str) -> Result<String, String> {
    let source = format!("{geometry}# sculta-ifc:begin v1\n# {data}\n# sculta-ifc:end\n");
    let data = parse_model_data(&source).map_err(|e| e.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|e| e.to_string())?;
    String::from_utf8(
        export_scene_ifc_with_data(&scene, &data, "door-transom.ifc").map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

fn guid(n: u32) -> String {
    format!("0Y{n:020}")
}

fn single(mut data: Value) -> Value {
    let entries = data["openings"][0].as_object_mut().unwrap();
    let list = entries.remove("fillings").unwrap();
    entries.insert("filling".into(), list[0].clone());
    data
}

fn raw(id: u32, related: u32) -> Value {
    json!({"entity": "IfcRelFillsElement", "fields": {
        "GlobalId": guid(id), "RelatingOpeningElement": {"ref": guid(6)},
        "RelatedBuildingElement": {"ref": guid(related)}
    }})
}

fn normalized_spf(text: &str) -> String {
    text.lines()
        .filter(|line| !line.starts_with("FILE_NAME("))
        .map(|line| {
            if let Some((head, tail)) = line.split_once("('") {
                if let Some((id, fields)) = tail.split_once("',") {
                    let is_fixture_generated = [
                        "=IFCPROPERTYSET",
                        "=IFCRELDEFINESBYPROPERTIES",
                        "=IFCRELDECLARES",
                    ]
                    .iter()
                    .any(|kind| head.ends_with(kind));
                    if is_fixture_generated && id.len() == 22 {
                        return format!("{head}('<generated>',{fields}");
                    }
                }
            }
            line.into()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn emits_one_void_and_distinct_authored_fillings_in_input_order() {
    let (_, mut meta) = source();
    let normal = write(meta.clone()).unwrap();
    let (wall_id, _) = record(&guid(5), "IFCWALL", &normal);
    let (opening_id, _) = record(&guid(6), "IFCOPENINGELEMENT", &normal);
    let (door_id, _) = record(&guid(7), "IFCDOOR", &normal);
    let (window_id, _) = record(&guid(8), "IFCWINDOW", &normal);
    assert_eq!(
        record(&guid(20), "IFCRELVOIDSELEMENT", &normal).1,
        format!("$,$,$,{wall_id},{opening_id});")
    );
    assert_eq!(
        record(&guid(21), "IFCRELFILLSELEMENT", &normal).1,
        format!("$,$,$,{opening_id},{door_id});")
    );
    assert_eq!(
        record(&guid(22), "IFCRELFILLSELEMENT", &normal).1,
        format!("$,$,$,{opening_id},{window_id});")
    );
    assert_eq!(normal.matches("=IFCRELVOIDSELEMENT(").count(), 1);
    assert_eq!(normal.matches("=IFCRELFILLSELEMENT(").count(), 2);

    let opening = meta["openings"][0].as_object_mut().unwrap();
    let list = opening.get("fillings").unwrap().as_array().unwrap().clone();
    opening.insert("filling".into(), list[0].clone());
    opening.insert("fillings".into(), json!([list[1]]));
    assert_eq!(
        normalized_spf(&write(meta).unwrap()),
        normalized_spf(&normal)
    );

    let (_, mut meta) = source();
    meta["openings"][0]["fillings"]
        .as_array_mut()
        .unwrap()
        .reverse();
    let reversed = write(meta).unwrap();
    assert!(
        reversed
            .find(&format!("=IFCRELFILLSELEMENT('{}'", guid(22)))
            .unwrap()
            < reversed
                .find(&format!("=IFCRELFILLSELEMENT('{}'", guid(21)))
                .unwrap()
    );
}

#[test]
fn empty_or_null_lists_keep_legacy_single_and_raw_compatibility() {
    let (_, meta) = source();
    let baseline = single(meta);
    let normal = write(baseline.clone()).unwrap();
    assert_eq!(normal.matches("=IFCRELFILLSELEMENT(").count(), 1);
    for none in [Value::Null, json!([])] {
        let mut meta = baseline.clone();
        meta["openings"][0]["fillings"] = none.clone();
        assert_eq!(
            normalized_spf(&write(meta).unwrap()),
            normalized_spf(&normal)
        );
        let mut raw_legacy = baseline.clone();
        raw_legacy["ifc_records"] = json!([raw(22, 8)]);
        let both = write(raw_legacy.clone()).unwrap();
        assert_eq!(both.matches("=IFCRELFILLSELEMENT(").count(), 2);
        raw_legacy["openings"][0]["fillings"] = none;
        assert_eq!(
            normalized_spf(&write(raw_legacy).unwrap()),
            normalized_spf(&both)
        );
    }
}

#[test]
fn native_list_and_unrelated_legacy_raw_filling_can_coexist() {
    let (_, mut meta) = source();
    meta["openings"][0]["fillings"]
        .as_array_mut()
        .unwrap()
        .pop();
    meta["ifc_records"] = json!([raw(22, 8)]);
    let spf = write(meta).unwrap();
    assert_eq!(spf.matches("=IFCRELVOIDSELEMENT(").count(), 1);
    assert_eq!(spf.matches("=IFCRELFILLSELEMENT(").count(), 2);
    record(&guid(21), "IFCRELFILLSELEMENT", &spf);
    record(&guid(22), "IFCRELFILLSELEMENT", &spf);
}

#[test]
fn rejects_unrepresentable_fields_and_native_duplicate_targets() {
    let (_, meta) = source();
    for (id, why) in [
        (4, "an IfcElement is required"),
        (5, "distinct from its opening and host"),
        (6, "distinct from its opening and host"),
        (7, "IfcElement.FillsVoids"),
        (99, "0Y00000000000000000099"),
    ] {
        let mut case = meta.clone();
        case["openings"][0]["fillings"][1]["id"] = json!(guid(id));
        let err = write(case).unwrap_err();
        assert!(err.contains("openings[0].fillings[1].id"), "{err}");
        assert!(err.contains(why), "{err}: expected {why}");
    }

    let mut mixed = meta.clone();
    mixed["openings"][0]["filling"] = json!({"id": guid(8), "fills_id": guid(25)});
    assert!(write(mixed).unwrap_err().contains("IfcElement.FillsVoids"));

    let mut across = meta.clone();
    let objs = across["objects"].as_array_mut().unwrap();
    let mut second_opening = objs
        .iter()
        .find(|obj| obj["id"] == guid(6))
        .unwrap()
        .clone();
    second_opening["id"] = json!(guid(9));
    second_opening["placement"]["origin"] = json!([0.5, 0, 1]);
    second_opening["select"]["name"] = json!("aperture_second");
    objs.push(second_opening);
    across["openings"].as_array_mut().unwrap().push(json!({
        "id": guid(9), "host_id": guid(5), "mode": "BODY", "voids_id": guid(23)
    }));
    let (geometry, _) = source();
    let geometry = format!("{geometry}aperture_second=box(.25,.5,.5,z0=0) | move(.5,0,1)\n");
    let control = write_with_geometry(across.clone(), &geometry).unwrap();
    assert_eq!(control.matches("=IFCRELVOIDSELEMENT(").count(), 2);
    across["openings"][1]["fillings"] = json!([{"id": guid(8), "fills_id": guid(24)}]);
    let err = write_with_geometry(across, &geometry).unwrap_err();
    assert!(err.contains("openings[1].fillings[0].id"), "{err}");
    assert!(err.contains("IfcElement.FillsVoids"), "{err}");

    let mut overlap = meta.clone();
    overlap["ifc_records"] = json!([raw(24, 8)]);
    let why = write(overlap).unwrap_err();
    assert!(
        why.contains("ifc_records[0].fields.RelatedBuildingElement"),
        "{why}"
    );
    assert!(why.contains("IfcElement.FillsVoids"), "{why}");

    let mut duplicate_guid = meta.clone();
    duplicate_guid["openings"][0]["fillings"][1]["fills_id"] = json!(guid(21));
    assert!(write(duplicate_guid)
        .unwrap_err()
        .contains("openings[].fillings[].fills_id"));
}

#[test]
fn raw_filling_cannot_assign_the_same_native_singular_filler_twice() {
    let (_, meta) = source();
    for absent_list in [None, Some(Value::Null), Some(json!([]))] {
        let mut overlap = single(meta.clone());
        if let Some(value) = absent_list {
            overlap["openings"][0]["fillings"] = value;
        }
        overlap["ifc_records"] = json!([raw(24, 7)]);
        let why = write(overlap).expect_err("the authored door already fills this opening");
        assert!(
            why.contains("ifc_records[0].fields.RelatedBuildingElement")
                && why.contains("IfcElement.FillsVoids"),
            "{why}"
        );
    }
}

#[test]
fn raw_filling_cannot_reassign_a_native_window_to_another_opening() {
    let (geometry, mut meta) = source_parts(include_str!("fixtures/combined-house/model.sculta"));
    let house = |id| format!("0h{id:020}");
    meta["ifc_records"].as_array_mut().unwrap().push(json!({
        "entity":"IfcRelFillsElement",
        "fields":{
            "GlobalId":house(93),
            "RelatingOpeningElement":{"ref":house(10)},
            "RelatedBuildingElement":{"ref":house(13)}
        }
    }));
    let why = write_with_geometry(meta, geometry)
        .expect_err("the window is already an authored filling for a different opening");
    assert!(
        why.contains("fields.RelatedBuildingElement") && why.contains("IfcElement.FillsVoids"),
        "{why}"
    );
}

#[test]
fn raw_filling_records_alone_keep_both_distinct_filling_edges() {
    let (_, mut meta) = source();
    meta["openings"][0]
        .as_object_mut()
        .unwrap()
        .remove("fillings");
    meta["ifc_records"] = json!([raw(21, 7), raw(22, 8)]);
    let spf = write(meta).expect("the native guard must not rewrite a raw-only filling set");
    assert_eq!(spf.matches("=IFCRELVOIDSELEMENT(").count(), 1);
    assert_eq!(spf.matches("=IFCRELFILLSELEMENT(").count(), 2);
    for (rel, class, number) in [(21, "IFCDOOR", 7), (22, "IFCWINDOW", 8)] {
        let (filler, _) = record(&guid(number), class, &spf);
        let (opening, _) = record(&guid(6), "IFCOPENINGELEMENT", &spf);
        let (_, relationship) = record(&guid(rel), "IFCRELFILLSELEMENT", &spf);
        assert!(relationship.ends_with(&format!(",{opening},{filler});")));
    }
}
