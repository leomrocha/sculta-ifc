use sculta_core::Scene;
use sculta_ifc::{
    export_scene_ifc_with_data,
    model_data::{model_data_schema, parse_model_data},
};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/opening-filling-text/door-transom.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";

fn gid(n: u32) -> String {
    format!("0Y{n:020}")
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

fn row(data: &mut Value, listed: bool) -> &mut Value {
    if listed {
        &mut data["openings"][0]["fillings"][0]
    } else {
        &mut data["openings"][0]["filling"]
    }
}

fn wire(meta: &Value) -> Result<String, String> {
    let input = format!("{}{START}# {meta}\n{END}\n", fixture().0);
    let parsed = parse_model_data(&input).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &input).map_err(|why| why.to_string())?;
    let bytes = export_scene_ifc_with_data(&scene, &parsed, "filling-text.ifc")
        .map_err(|why| why.to_string())?;
    Ok(String::from_utf8(bytes).unwrap())
}

fn row_text<'a>(content: &'a str, class: &str, n: u32) -> &'a str {
    let marker = format!("={class}('{}',", gid(n));
    content
        .lines()
        .find(|line| line.contains(&marker))
        .unwrap_or_else(|| panic!("missing {marker}"))
}

fn step_id(item: &str) -> &str {
    item.split_once('=').unwrap().0
}

fn filling(content: &str, n: u32) -> &str {
    row_text(content, "IFCRELFILLSELEMENT", n)
}

fn rejects(meta: &Value, terms: &[&str]) {
    let error = wire(meta).unwrap_err();
    assert!(
        terms.iter().all(|term| error.contains(term)),
        "wanted {terms:?}; got {error}"
    );
}

#[test]
fn writes_exact_singular_and_list_metadata_on_separate_authored_fillings() {
    let (_, input) = fixture();
    let out = wire(&input).unwrap();
    let opening = step_id(row_text(&out, "IFCOPENINGELEMENT", 6));
    let door = step_id(row_text(&out, "IFCDOOR", 7));
    let transom = step_id(row_text(&out, "IFCWINDOW", 8));
    let first = filling(&out, 21);
    let second = filling(&out, 22);
    assert!(first.contains(r"'Entr\X2\00E9\X0\e / vantail d''origine'"));
    assert!(first.contains("Porte existante"));
    assert!(first.ends_with(&format!(",{opening},{door});")));
    assert!(second.contains(r"'Imposte sup\X2\00E9\X0\rieure'"));
    assert!(second.contains("raccord authored separately."));
    assert!(second.ends_with(&format!(",{opening},{transom});")));
    assert!(row_text(&out, "IFCDOOR", 7).contains("'Separate door leaf'"));
    assert!(row_text(&out, "IFCWINDOW", 8).contains("'Separate transom'"));
    assert_eq!(out.matches("=IFCRELFILLSELEMENT(").count(), 2);
    assert_eq!(out.matches("=IFCRELVOIDSELEMENT(").count(), 1);
}

#[test]
fn omission_null_and_empty_strings_are_distinct_for_both_native_forms() {
    let (_, original) = fixture();
    for mode in [None, Some(Value::Null), Some(json!(""))] {
        let mut input = original.clone();
        for listed in [false, true] {
            for field in ["name", "description"] {
                if let Some(value) = &mode {
                    row(&mut input, listed)[field] = value.clone();
                } else {
                    row(&mut input, listed)
                        .as_object_mut()
                        .unwrap()
                        .remove(field);
                }
            }
        }
        let out = wire(&input).unwrap();
        let marker = if mode == Some(json!("")) {
            "',$,'','',#"
        } else {
            "',$,$,$,#"
        };
        for num in [21, 22] {
            assert!(
                filling(&out, num).contains(marker),
                "{}",
                filling(&out, num)
            );
        }
    }
}

#[test]
fn uses_ifclabel_for_name_and_unbounded_ifctext_for_description() {
    let (_, original) = fixture();
    for listed in [false, true] {
        let mut input = original.clone();
        row(&mut input, listed)["name"] = json!("é".repeat(255));
        row(&mut input, listed)["description"] = json!("α".repeat(300));
        let out = wire(&input).unwrap();
        let rel = filling(&out, if listed { 22 } else { 21 });
        assert_eq!(rel.matches(r"\X2\00E9\X0\").count(), 255);
        assert_eq!(rel.matches(r"\X2\03B1\X0\").count(), 300);
        row(&mut input, listed)["name"] = json!("é".repeat(256));
        let loc = if listed {
            ".fillings[0].name"
        } else {
            ".filling.name"
        };
        rejects(&input, &[loc, "at most 255 characters"]);
    }
}

#[test]
fn single_legacy_and_raw_coexist_without_relabeling_either_existing_product() {
    let (_, mut input) = fixture();
    input["openings"][0]
        .as_object_mut()
        .unwrap()
        .remove("fillings");
    input["ifc_records"] = json!([{"entity":"IfcRelFillsElement","fields":{
        "GlobalId":gid(22),"RelatingOpeningElement":{"ref":gid(6)},
        "RelatedBuildingElement":{"ref":gid(8)},"Name":"Raw transom witness"
    }}]);
    let out = wire(&input).unwrap();
    assert!(filling(&out, 21).contains("Porte existante"));
    assert!(filling(&out, 22).contains("'Raw transom witness',$,#"));
    assert_eq!(out.matches("=IFCRELFILLSELEMENT(").count(), 2);
    assert_eq!(out.matches("=IFCRELVOIDSELEMENT(").count(), 1);
}

#[test]
fn text_does_not_replace_duplicate_id_and_fill_cardinality_checks() {
    let (_, original) = fixture();
    let mut input = original.clone();
    row(&mut input, true)["fills_id"] = json!(gid(21));
    rejects(&input, &["duplicates GlobalId", &gid(21)]);
    let mut input = original;
    row(&mut input, true)["id"] = json!(gid(7));
    rejects(&input, &["FillsVoids", "at most one opening"]);
}

#[test]
fn compiled_schema_exposes_optional_text_for_the_common_filling_record() {
    let schema: Value = serde_json::from_str(model_data_schema()).unwrap();
    let def = &schema["$defs"]["filling"];
    assert_eq!(def["required"], json!(["id"]));
    assert_eq!(def["properties"]["name"]["type"], json!(["string", "null"]));
    assert_eq!(def["properties"]["name"]["maxLength"], 255);
    assert_eq!(
        def["properties"]["description"]["type"],
        json!(["string", "null"])
    );
    assert!(def["properties"]["description"].get("maxLength").is_none());
}
