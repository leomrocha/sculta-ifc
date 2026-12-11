use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FIRST: &str = "0D00000000000000000001";
const SECOND: &str = "0D00000000000000000002";
const TYPE: &str = "0D00000000000000000003";
const TYPING: &str = "0D00000000000000000004";
const STOCK: &str = "0D00000000000000000007";

const SCRIPT: &str = r#"
units("mm")
sink_stock=box(550,420,150,z0=0)
inst(sink_stock,at=[(1200,2500,300),(2300,6000,900)],name="sink",group="plumbing/fixtures")
"#;

fn model() -> Value {
    json!({
        "objects":[
            {"id":FIRST,"ifc_class":"IfcSanitaryTerminal","name":"Sink A",
             "select":{"kind":"instance","name":"sink_0","group":"plumbing/fixtures"},
             "placement":{"origin":[1200,2500,300],"rotation_deg":0}},
            {"id":SECOND,"ifc_class":"IfcSanitaryTerminal","name":"Sink B",
             "select":{"kind":"instance","name":"sink_1","group":"plumbing/fixtures"},
             "placement":{"origin":[2300,6000,900],"rotation_deg":0}},
            {"id":STOCK,"ifc_class":"IfcBuildingElementProxy","name":"Retained stock",
             "select":{"kind":"part","name":"sink_stock"}}
        ],
        "types":[{"id":TYPE,"ifc_class":"IfcSanitaryTerminalType","name":"Sink type",
                  "predefined_type":"SINK","occurrence_ids":[FIRST,SECOND],"relationship_id":TYPING,
                  "body_map_from_occurrence":FIRST}],
        "property_sets":[{"name":"Authored type record","object_ids":[TYPE],
            "properties":[{"kind":"single","name":"Identifier","value":{"type":"label","value":"author"}}]}]
    })
}

fn export(data: Value, script: &str) -> Result<String, String> {
    let source = format!(
        "{script}\n# sculta-ifc:begin v1\n# {}\n# sculta-ifc:end\n",
        serde_json::to_string(&data).expect("serialize authored fields")
    );
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "sanitary-terminal-type-map.ifc")
        .map(|wire| String::from_utf8(wire).expect("IFC writer UTF-8 output"))
        .map_err(|why| why.to_string())
}

fn type_map(file: &str) -> &str {
    let prefix = format!("=IFCSANITARYTERMINALTYPE('{TYPE}',");
    file.lines()
        .find(|row| row.contains(&prefix))
        .and_then(|row| row.split(',').nth(6))
        .expect("one sanitary terminal type with RepresentationMaps field")
}

fn geometry_records(file: &str) -> Vec<&str> {
    const TOKENS: &[&str] = &[
        "IFCAXIS2PLACEMENT",
        "IFCCARTESIANPOINT",
        "IFCDIRECTION(",
        "IFCLOCALPLACEMENT(",
        "IFCINDEXEDPOLYGONALFACE(",
        "IFCPOLYGONALFACESET(",
        "IFCPRODUCTDEFINITIONSHAPE(",
        "IFCSHAPEREPRESENTATION(",
        "IFCREPRESENTATIONMAP(",
        "IFCMAPPEDITEM(",
    ];
    file.lines()
        .filter(|line| {
            line.split_once('=')
                .is_some_and(|(_, fields)| TOKENS.iter().any(|token| fields.starts_with(token)))
        })
        .collect()
}

#[test]
fn attaches_the_exact_existing_map_of_two_instances_and_keeps_stock_and_placements() {
    let mapped = export(model(), SCRIPT).expect("attach one existing sanitary Body map");
    let map = type_map(&mapped).trim_matches(['(', ')']);
    assert!(map.starts_with('#'));
    assert!(mapped.contains(&format!("{map}=IFCREPRESENTATIONMAP(")));
    assert_eq!(mapped.matches("=IFCREPRESENTATIONMAP(").count(), 1);
    assert_eq!(mapped.matches(&format!("=IFCMAPPEDITEM({map},")).count(), 2);

    for (kind, id) in [
        ("IFCSANITARYTERMINAL", FIRST),
        ("IFCSANITARYTERMINAL", SECOND),
        ("IFCBUILDINGELEMENTPROXY", STOCK),
        ("IFCRELDEFINESBYTYPE", TYPING),
    ] {
        assert!(mapped.contains(&format!("={kind}('{id}',")));
    }
    assert!(mapped.contains("IFCLABEL('author')"));

    let mut legacy = model();
    legacy["types"][0]
        .as_object_mut()
        .expect("type record")
        .remove("body_map_from_occurrence");
    let omitted = export(legacy, SCRIPT).expect("existing no-map route");
    assert_eq!(type_map(&omitted), "$");
    assert_eq!(geometry_records(&mapped), geometry_records(&omitted));
}

#[test]
fn null_and_omitted_keep_the_unset_type_slot_and_unchanged_body() {
    let mut data = model();
    data["types"][0]["body_map_from_occurrence"] = Value::Null;
    let null = export(data.clone(), SCRIPT).expect("explicit null does not request a mapping");
    data["types"][0]
        .as_object_mut()
        .expect("type record")
        .remove("body_map_from_occurrence");
    let omitted = export(data, SCRIPT).expect("omitted map");
    assert_eq!(type_map(&null), "$");
    assert_eq!(type_map(&omitted), "$");
    assert_eq!(geometry_records(&null), geometry_records(&omitted));
}

#[test]
fn same_stock_with_a_different_local_body_does_not_alias_its_map() {
    let mut data = model();
    data["objects"][1]["placement"]["rotation_deg"] = json!(90);
    let diagnostic = export(data, SCRIPT).expect_err("rotated local body uses a separate map");
    assert!(
        diagnostic.contains("body_map_from_occurrence")
            && diagnostic.contains("same native Body map")
    );
}

#[test]
fn equal_size_distinct_stock_does_not_alias_its_map() {
    let mut data = model();
    data["objects"][1]["select"]["name"] = json!("alternate_sink");
    let script = format!(
        "{SCRIPT}\nother_stock=box(550,420,150,z0=0)\ninst(other_stock,at=[(2300,6000,900)],name=\"alternate_sink\",group=\"plumbing/fixtures\")\n"
    );
    let diagnostic = export(data, &script).expect_err("separate stock has its own existing map");
    assert!(
        diagnostic.contains("body_map_from_occurrence")
            && diagnostic.contains("same native Body map"),
        "{diagnostic}"
    );
}

#[test]
fn rejects_a_nonmember_or_plain_body_as_the_map_source() {
    let mut data = model();
    data["types"][0]["body_map_from_occurrence"] = json!(STOCK);
    let nonmember = export(data.clone(), SCRIPT).expect_err("the map source must be a type member");
    assert!(nonmember.contains("must be an authored member of occurrence_ids"));

    data["objects"][2]["ifc_class"] = json!("IfcSanitaryTerminal");
    data["types"][0]["occurrence_ids"] = json!([FIRST, SECOND, STOCK]);
    let unmapped = export(data, SCRIPT).expect_err("an ordinary part has no native Body map");
    assert!(
        unmapped.contains("body_map_from_occurrence")
            && unmapped.contains("no existing native mapped Body")
    );
}

#[test]
fn an_unrelated_type_cannot_use_this_scope() {
    let mut data = model();
    data["types"][0]["ifc_class"] = json!("IfcPipeSegmentType");
    data["types"][0]["predefined_type"] = json!("RIGIDSEGMENT");
    let invalid =
        export(data, SCRIPT).expect_err("the extra class must be sanitary terminal type only");
    assert!(
        invalid.contains("body_map_from_occurrence") && invalid.contains("IfcSanitaryTerminalType")
    );
}
