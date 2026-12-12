use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const SOURCE: &str = include_str!("fixtures/pitched-roof/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";
const CONTAINS: &str = "IFCRELCONTAINEDINSPATIALSTRUCTURE";
const REFERENCES: &str = "IFCRELREFERENCEDINSPATIALSTRUCTURE";

fn guid(n: u32) -> String {
    format!("0r{n:020}")
}

fn fixture() -> (&'static str, Value) {
    let (script, meta) = SOURCE.split_once(START).unwrap();
    let value = meta
        .split_once(END)
        .unwrap()
        .0
        .lines()
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    let data: Value = serde_json::from_str(&value).unwrap();
    assert_eq!(data["relationships"][3]["id"], guid(24));
    (script, data)
}

fn export(script: &str, data: &Value) -> Result<String, String> {
    let source = format!("{script}{START}# {data}\n{END}\n");
    let mut scene = Scene::new();
    let model = parse_model_data(&source).map_err(|error| error.to_string())?;
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|error| error.to_string())?;
    let bytes = export_scene_ifc_with_data(&scene, &model, "containment.ifc")
        .map_err(|error| error.to_string())?;
    Ok(String::from_utf8(bytes).unwrap())
}

fn entity<'a>(wire: &'a str, class: &str, n: u32) -> (&'a str, &'a str) {
    let marker = format!("={class}('{}',", guid(n));
    let line = wire
        .lines()
        .find(|row| row.contains(&marker))
        .unwrap_or_else(|| panic!("missing {marker}"));
    line.split_once('=').unwrap()
}

fn assert_text(wire: &str, name: &str, description: &str) {
    let (step, actual) = entity(wire, CONTAINS, 24);
    let (roof, _) = entity(wire, "IFCROOF", 4);
    let (window, _) = entity(wire, "IFCWINDOW", 9);
    let (storey, _) = entity(wire, "IFCBUILDINGSTOREY", 3);
    assert!(!step.is_empty());
    assert_eq!(
        actual,
        format!(
            "{CONTAINS}('{}',$,{name},{description},({roof},{window}),{storey});",
            guid(24)
        )
    );
}

#[test]
fn exact_containment_text_stays_on_the_authored_relationship() {
    let (script, mut data) = fixture();
    let old = export(script, &data).unwrap();
    data["relationships"][3]["name"] = json!("L'aile été");
    data["relationships"][3]["description"] = json!("Toiture\nRôle");
    let actual = export(script, &data).unwrap();
    assert_text(
        &actual,
        r"'L''aile \X2\00E9\X0\t\X2\00E9\X0\'",
        r"'Toiture\X\0AR\X2\00F4\X0\le'",
    );
    let roots = [
        ("IFCBUILDINGSTOREY", 3),
        ("IFCROOF", 4),
        ("IFCSLAB", 5),
        ("IFCSLAB", 6),
        ("IFCCOVERING", 7),
        ("IFCOPENINGELEMENT", 8),
        ("IFCWINDOW", 9),
        ("IFCSPACE", 10),
        ("IFCRELAGGREGATES", 23),
        ("IFCRELAGGREGATES", 25),
        ("IFCRELVOIDSELEMENT", 26),
        ("IFCRELFILLSELEMENT", 27),
    ];
    for (class, n) in roots {
        assert_eq!(entity(&actual, class, n), entity(&old, class, n));
    }
}

#[test]
fn absent_null_and_empty_containment_fields_are_independent() {
    let (script, mut data) = fixture();
    assert_text(&export(script, &data).unwrap(), "$", "$");
    data["relationships"][3]["name"] = Value::Null;
    data["relationships"][3]["description"] = Value::Null;
    assert_text(&export(script, &data).unwrap(), "$", "$");
    data["relationships"][3]["name"] = json!("");
    assert_text(&export(script, &data).unwrap(), "''", "$");
    data["relationships"][3]["name"] = Value::Null;
    data["relationships"][3]["description"] = json!("");
    assert_text(&export(script, &data).unwrap(), "$", "''");
    data["relationships"][3]["name"] = json!("");
    assert_text(&export(script, &data).unwrap(), "''", "''");
}

#[test]
fn containment_preserves_the_released_label_and_encoded_text_limits() {
    let (script, mut data) = fixture();
    data["relationships"][3]["name"] = json!("é".repeat(255));
    data["relationships"][3]["description"] = json!("x".repeat(32_767));
    let accepted = export(script, &data).unwrap();
    assert_text(
        &accepted,
        &format!("'{}'", r"\X2\00E9\X0\".repeat(255)),
        &format!("'{}'", "x".repeat(32_767)),
    );

    data["relationships"][3]["name"] = json!("é".repeat(256));
    let label = export(script, &data).unwrap_err();
    assert!(
        label.contains("relationships[3].name: IfcLabel allows at most 255 characters"),
        "{label}"
    );

    data["relationships"][3]["name"] = Value::Null;
    data["relationships"][3]["description"] = json!(format!("{}'", "x".repeat(32_766)));
    let text = export(script, &data).unwrap_err();
    assert!(
        text.contains("relationships[3].description: Part 21 string exceeds 32769 encoded octets"),
        "{text}"
    );
}

#[test]
fn spatial_references_and_other_relationship_kinds_keep_their_scope() {
    let (script, mut data) = fixture();
    data["relationships"].as_array_mut().unwrap().push(json!({
        "id": guid(40),
        "kind": "references",
        "relating_id": guid(10),
        "related_ids": [guid(9)],
        "name": "Shaft reference",
        "description": "Reference only."
    }));
    let old = export(script, &data).unwrap();
    data["relationships"][3]["name"] = json!("Physical containment");
    let actual = export(script, &data).unwrap();
    assert_text(&actual, "'Physical containment'", "$");
    let reference = entity(&actual, REFERENCES, 40);
    assert_eq!(reference, entity(&old, REFERENCES, 40));
    assert!(reference
        .1
        .contains(",'Shaft reference','Reference only.',"));
    for field in ["name", "description"] {
        let mut bad = data.clone();
        bad["relationships"][0][field] = json!("Other relationship");
        let why = export(script, &bad).unwrap_err();
        assert!(
            why.contains(&format!(
                "relationships[0].{field}: only contains and references"
            )),
            "{why}"
        );
    }
}

#[test]
fn containment_text_neither_creates_nor_relaxes_containment_links() {
    let (script, mut data) = fixture();
    data["relationships"][3]["name"] = json!("Original owner");
    let mut duplicate = data["relationships"][3].clone();
    duplicate["id"] = json!(guid(41));
    duplicate["name"] = json!("Duplicate owner");
    data["relationships"]
        .as_array_mut()
        .unwrap()
        .push(duplicate);
    let why = export(script, &data).unwrap_err();
    assert!(
        why.contains("has more than one containment parent"),
        "{why}"
    );
}

#[test]
fn raw_spatial_containment_keeps_its_existing_text_route() {
    let (script, mut data) = fixture();
    data["relationships"].as_array_mut().unwrap().remove(3);
    data["ifc_records"].as_array_mut().unwrap().push(json!({
        "entity": "IfcRelContainedInSpatialStructure",
        "fields": {
            "GlobalId": guid(24),
            "Name": "L'aile",
            "Description": "",
            "RelatedElements": [{"ref": guid(4)}, {"ref": guid(9)}],
            "RelatingStructure": {"ref": guid(3)}
        }
    }));
    assert_text(&export(script, &data).unwrap(), "'L''aile'", "''");
}
