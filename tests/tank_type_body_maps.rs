use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FIRST: &str = "0L00000000000000000001";
const SECOND: &str = "0L00000000000000000002";
const TYPE: &str = "0L00000000000000000003";
const TYPING: &str = "0L00000000000000000004";
const STOCK: &str = "0L00000000000000000007";

const SCRIPT: &str = r#"
units("mm")
tank_stock=box(880,660,840,z0=0)
inst(tank_stock,at=[(1250,2300,300),(3700,5850,900)],name="tank",group="plumbing/fixtures")
"#;

fn model() -> Value {
    json!({
        "objects":[
            {"id":FIRST,"ifc_class":"IfcTank","name":"Authored tank A",
             "select":{"kind":"instance","name":"tank_0","group":"plumbing/fixtures"},
             "placement":{"origin":[1250,2300,300],"rotation_deg":0}},
            {"id":SECOND,"ifc_class":"IfcTank","name":"Authored tank B",
             "select":{"kind":"instance","name":"tank_1","group":"plumbing/fixtures"},
             "placement":{"origin":[3700,5850,900],"rotation_deg":0}},
            {"id":STOCK,"ifc_class":"IfcBuildingElementProxy","name":"Retained stock",
             "select":{"kind":"part","name":"tank_stock"}}
        ],
        "types":[{"id":TYPE,"ifc_class":"IfcTankType","name":"Tank type",
                  "predefined_type":"STORAGE","occurrence_ids":[FIRST,SECOND],"relationship_id":TYPING,
                  "body_map_from_occurrence":FIRST}],
        "property_sets":[{"name":"Authored storage type record","object_ids":[TYPE],
            "properties":[{"kind":"single","name":"Identifier","value":{"type":"label","value":"author"}}]}]
    })
}

fn export(data: Value, script: &str) -> Result<String, String> {
    let source = format!("{script}\n# sculta-ifc:begin v1\n# {data}\n# sculta-ifc:end\n");
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "tank-type-map.ifc")
        .map(|wire| String::from_utf8(wire).expect("IFC writer UTF-8 output"))
        .map_err(|why| why.to_string())
}

fn type_map(file: &str) -> &str {
    let prefix = format!("=IFCTANKTYPE('{TYPE}',");
    file.lines()
        .find(|row| row.contains(&prefix))
        .and_then(|row| row.split(',').nth(6))
        .expect("one tank type with RepresentationMaps field")
}

fn geometry(file: &str) -> Vec<&str> {
    file.lines()
        .filter(|line| {
            [
                "IFCAXIS2PLACEMENT",
                "IFCCARTESIANPOINT",
                "IFCLOCALPLACEMENT",
                "IFCPRODUCTDEFINITIONSHAPE",
                "IFCSHAPEREPRESENTATION",
                "IFCREPRESENTATIONMAP",
                "IFCMAPPEDITEM",
                "IFCPOLYGONALFACESET",
            ]
            .iter()
            .any(|entity| {
                line.split_once('=')
                    .is_some_and(|(_, fields)| fields.starts_with(entity))
            })
        })
        .collect()
}

#[test]
fn only_the_explicit_type_attachment_changes_for_two_authored_tanks() {
    let mapped = export(model(), SCRIPT).expect("attach one existing tank Body map");
    let map = type_map(&mapped).trim_matches(['(', ')']);
    assert!(map.starts_with('#'));
    assert!(mapped.contains(&format!("{map}=IFCREPRESENTATIONMAP(")));
    assert_eq!(mapped.matches("=IFCREPRESENTATIONMAP(").count(), 1);
    assert_eq!(mapped.matches(&format!("=IFCMAPPEDITEM({map},")).count(), 2);
    for (kind, id) in [
        ("IFCTANK", FIRST),
        ("IFCTANK", SECOND),
        ("IFCBUILDINGELEMENTPROXY", STOCK),
        ("IFCRELDEFINESBYTYPE", TYPING),
    ] {
        assert!(mapped.contains(&format!("={kind}('{id}',")));
    }
    assert!(mapped.contains("IFCLABEL('author')"));

    let mut legacy = model();
    legacy["types"][0]["body_map_from_occurrence"] = Value::Null;
    let null = export(legacy.clone(), SCRIPT).expect("explicit null does not request binding");
    legacy["types"][0]
        .as_object_mut()
        .expect("type record")
        .remove("body_map_from_occurrence");
    let omitted = export(legacy, SCRIPT).expect("current no-type-map behavior");
    for variant in [&null, &omitted] {
        assert_eq!(type_map(variant), "$");
        assert_eq!(geometry(&mapped), geometry(variant));
    }
}

#[test]
fn equal_size_distinct_stock_does_not_replace_an_authored_tank_body() {
    let mut data = model();
    data["objects"][1]["select"]["name"] = json!("alternate_tank");
    let script = format!(
        "{SCRIPT}\nother_stock=box(880,660,840,z0=0)\ninst(other_stock,at=[(3700,5850,900)],name=\"alternate_tank\",group=\"plumbing/fixtures\")"
    );
    let error = export(data, &script).expect_err("separate stock has its own existing map");
    assert!(
        error.contains("body_map_from_occurrence") && error.contains("same native Body map"),
        "{error}"
    );
}

#[test]
fn nonmember_and_nonmapped_sources_remain_refused() {
    let mut data = model();
    data["types"][0]["body_map_from_occurrence"] = json!(STOCK);
    let error = export(data.clone(), SCRIPT).expect_err("stock must be an authored type member");
    assert!(
        error.contains("must be an authored member of occurrence_ids"),
        "{error}"
    );
    data["types"][0]["occurrence_ids"] = json!([FIRST, SECOND, STOCK]);
    data["objects"][2]["ifc_class"] = json!("IfcTank");
    let error = export(data, SCRIPT).expect_err("stock is a direct Body, not a map");
    assert!(error.contains("no existing native mapped Body"), "{error}");
}

#[test]
fn compiled_schema_matches_the_narrow_new_type_scope() {
    let schema: Value = serde_json::from_str(sculta_ifc::model_data::model_data_schema())
        .expect("compiled authoring schema");
    let body_rule = &schema["$defs"]["typeAssignment"]["allOf"][0];
    let pattern = body_rule["then"]["properties"]["ifc_class"]["pattern"]
        .as_str()
        .expect("type Body-map binding scope");
    assert!(pattern.contains("|[Tt][Aa][Nn][Kk])"));
    assert!(!pattern.contains("[Pp][Uu][Mm][Pp]"));
}
