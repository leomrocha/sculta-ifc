use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/finish-complex-quantities/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const OCCURRENCE_SET: &str = "0F00000000000000000040";
const OCCURRENCE_REL: &str = "0F00000000000000000041";
const TYPE_SET: &str = "0F00000000000000000042";
const COVERING: &str = "0F00000000000000000006";
const COVERING_TYPE: &str = "0F00000000000000000025";

fn metadata() -> Value {
    let (_, annotated) = MODEL.split_once(START).unwrap();
    let payload = annotated.split_once("# sculta-ifc:end").unwrap().0;
    let text = payload
        .lines()
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    serde_json::from_str(&text).unwrap()
}

fn run(metadata: &Value) -> Result<String, String> {
    let (script, _) = MODEL.split_once(START).unwrap();
    let source = format!("{script}{START}# {metadata}\n# sculta-ifc:end\n");
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let contents =
        export_scene_ifc_with_data(&scene, &model, "house.ifc").map_err(|why| why.to_string())?;
    String::from_utf8(contents).map_err(|why| why.to_string())
}

fn row<'a>(spf: &'a str, class: &str, key: &str) -> (&'a str, &'a str) {
    let token = format!("={class}('{key}',");
    spf.lines()
        .find_map(|line| line.split_once(&token))
        .unwrap_or_else(|| panic!("missing {token}"))
}

#[test]
fn exports_authored_groups_to_the_correct_occurrence_and_type_roles() {
    let spf = run(&metadata()).unwrap();
    let (occ_qto, fields) = row(&spf, "IFCELEMENTQUANTITY", OCCURRENCE_SET);
    let (typ_qto, type_qto_fields) = row(&spf, "IFCELEMENTQUANTITY", TYPE_SET);
    let (covered, _) = row(&spf, "IFCCOVERING", COVERING);
    let (_, type_fields) = row(&spf, "IFCCOVERINGTYPE", COVERING_TYPE);
    let (_, rel) = row(&spf, "IFCRELDEFINESBYPROPERTIES", OCCURRENCE_REL);
    let (panels, count) = row(&spf, "IFCQUANTITYCOUNT", "Panels");
    let (face, face_fields) = row(&spf, "IFCPHYSICALCOMPLEXQUANTITY", "Face layer");
    let (backing, backing_fields) = row(&spf, "IFCPHYSICALCOMPLEXQUANTITY", "Backing layer");
    let (catalogue, catalogue_fields) =
        row(&spf, "IFCPHYSICALCOMPLEXQUANTITY", "Catalogue dimensions");
    assert_eq!(count, "$,$,3,$);");
    assert!(face_fields.starts_with("'Supplied grouping',("));
    assert!(face_fields.ends_with("),'layer','sample','finish');"));
    assert!(backing_fields.ends_with("),'layer',$,$);"));
    assert!(catalogue_fields.ends_with("),'profile',$,$);"));
    assert_eq!(
        fields,
        format!(
            "$,'Authored finish measurements',$,'Fixture records only',({panels},{face},{backing}));"
        )
    );
    assert_eq!(
        type_qto_fields,
        format!("$,'Authored type quantity group',$,$,({catalogue}));")
    );
    assert_eq!(rel, format!("$,$,$,({covered}),{occ_qto});"));
    assert!(type_fields.contains(&format!("({typ_qto}),")));
    assert!(!spf.lines().any(|line| {
        line.contains("=IFCRELDEFINESBYPROPERTIES(") && line.ends_with(&format!(",{typ_qto});"))
    }));
    assert_eq!(spf.matches("=IFCPHYSICALCOMPLEXQUANTITY(").count(), 3);
    assert_eq!(spf.matches("=IFCQUANTITYAREA('Surface',").count(), 2);
    assert!(spf.contains(",8.25,'literal input');"));
    assert!(spf.contains(",1.125,$);"));
    assert!(spf.contains(",200.0,$);"));
}

#[test]
fn preserves_case_across_groups_and_applies_uniqueness_per_parent_set() {
    let mut m = metadata();
    m["quantities"][0]["complex_quantities"][0]["quantities"][1]["name"] = json!("surface");
    let valid = run(&m).unwrap();
    assert!(valid.contains("=IFCQUANTITYVOLUME('surface',"));
    m["quantities"][0]["complex_quantities"][0]["quantities"][1]["name"] = json!("Surface");
    assert!(run(&m)
        .unwrap_err()
        .contains("duplicate quantity name 'Surface'"));
    m = metadata();
    m["quantities"][0]["complex_quantities"][1]["name"] = json!("Face layer");
    assert!(run(&m)
        .unwrap_err()
        .contains("duplicate quantity name 'Face layer'"));
    m["quantities"][0]["complex_quantities"][1]["name"] = json!("Panels");
    assert!(run(&m)
        .unwrap_err()
        .contains("duplicate quantity name 'Panels'"));
    m["quantities"][0]["complex_quantities"][1]["name"] = json!("face layer");
    assert!(run(&m).is_ok());
}

#[test]
fn guards_required_shape_and_does_not_infer_discrimination_or_children() {
    let base = metadata();
    for (field, value, text) in [
        ("quantities", json!([]), "needs at least one member"),
        ("name", json!("  "), "complex_quantities[0].name"),
        ("discrimination", Value::Null, "invalid type"),
        ("complex_quantities", json!([]), "unknown field"),
    ] {
        let mut m = base.clone();
        m["quantities"][0]["complex_quantities"][0][field] = value;
        let err = run(&m).unwrap_err();
        assert!(err.contains(text), "{field}: {err}");
    }
    let mut m = base;
    m["quantities"][0]["complex_quantities"][0]
        .as_object_mut()
        .unwrap()
        .remove("discrimination");
    assert!(run(&m)
        .unwrap_err()
        .contains("missing field `discrimination`"));
    m["quantities"][0]["quantities"] = json!([]);
    m["quantities"][0]["complex_quantities"] = json!([]);
    assert!(run(&m)
        .unwrap_err()
        .contains("needs at least one simple quantity or group"));
}

#[test]
fn literal_group_fields_and_existing_measure_validation_are_preserved() {
    let mut m = metadata();
    let group = &mut m["quantities"][0]["complex_quantities"][0];
    group["description"] = json!("Authored field, not computed");
    group["discrimination"] = json!("LayEr");
    group["quality"] = json!("");
    group["usage"] = json!("  keep  ");
    let text = run(&m).unwrap();
    let (_, fields) = row(&text, "IFCPHYSICALCOMPLEXQUANTITY", "Face layer");
    assert!(fields.starts_with("'Authored field, not computed',"));
    assert!(fields.ends_with(",'LayEr','','  keep  ');"));
    m["quantities"][0]["complex_quantities"][0]["quality"] = json!("x".repeat(256));
    assert!(run(&m)
        .unwrap_err()
        .contains("complex_quantities[0].quality"));
    m = metadata();
    m["quantities"][0]["complex_quantities"][0]["quantities"][0]["unit"] = json!("kg");
    let error = run(&m).unwrap_err();
    assert!(
        error.contains("complex_quantities[0].quantities[0].unit"),
        "{error}"
    );
    m["quantities"][0]["complex_quantities"][0]["quantities"][0] =
        json!({"name":"Partial count","kind":"count","value":2.5});
    assert!(run(&m).unwrap_err().contains("requires an integer count"));
}

#[test]
fn no_group_input_preserves_flat_quantities_and_plain_scene() {
    let mut m = metadata();
    m["quantities"].as_array_mut().unwrap().truncate(1);
    m["quantities"][0]
        .as_object_mut()
        .unwrap()
        .remove("complex_quantities");
    let text = run(&m).unwrap();
    assert!(text.contains("=IFCQUANTITYCOUNT('Panels',$,$,3,$);"));
    assert!(!text.contains("=IFCPHYSICALCOMPLEXQUANTITY("));
    m.as_object_mut().unwrap().remove("quantities");
    let text = run(&m).unwrap();
    assert!(!text.contains("=IFCELEMENTQUANTITY("));
}
