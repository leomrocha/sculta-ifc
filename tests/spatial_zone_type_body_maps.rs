use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FIRST: &str = "0Y00000000000000000001";
const SECOND: &str = "0Y00000000000000000002";
const TYPE: &str = "0Y00000000000000000003";
const TYPING: &str = "0Y00000000000000000004";
const STOCK: &str = "0Y00000000000000000007";

const SCRIPT: &str = r#"
units("mm")
zone_stock=box(460,220,35,z0=0)
inst(zone_stock,at=[(1320,2860,2430),(3750,5470,2540)],rot=[(0,0,90),(0,0,90)],name="thermal_zone",group="architecture/thermal-zones")
"#;

fn model() -> Value {
    json!({
        "objects":[
            {"id":FIRST,"ifc_class":"IfcSpatialZone","name":"Authored thermal_zone A",
             "select":{"kind":"instance","name":"thermal_zone_0","group":"architecture/thermal-zones"},
             "placement":{"origin":[1320,2860,2430],"rotation_deg":90}},
            {"id":SECOND,"ifc_class":"IfcSpatialZone","name":"Authored thermal_zone B",
             "select":{"kind":"instance","name":"thermal_zone_1","group":"architecture/thermal-zones"},
             "placement":{"origin":[3750,5470,2540],"rotation_deg":90}},
            {"id":STOCK,"ifc_class":"IfcBuildingElementProxy","name":"Retained stock",
             "select":{"kind":"part","name":"zone_stock"}}
        ],
        "types":[{"id":TYPE,"ifc_class":"IfcSpatialZoneType","name":"Thermal zone type",
                  "predefined_type":"THERMAL","occurrence_ids":[FIRST,SECOND],"relationship_id":TYPING,
                  "body_map_from_occurrence":FIRST}],
        "property_sets":[{"name":"Authored thermal_zone type record","object_ids":[TYPE],
            "properties":[{"kind":"single","name":"Identifier","value":{"type":"label","value":"author"}}]}]
    })
}

fn export(data: Value, script: &str) -> Result<String, String> {
    let source = format!("{script}\n# sculta-ifc:begin v1\n# {data}\n# sculta-ifc:end\n");
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "thermal_zone-type-map.ifc")
        .map(|wire| String::from_utf8(wire).expect("IFC writer UTF-8 output"))
        .map_err(|why| why.to_string())
}

fn type_map(file: &str) -> &str {
    let prefix = format!("=IFCSPATIALZONETYPE('{TYPE}',");
    file.lines()
        .find(|row| row.contains(&prefix))
        .and_then(|row| row.split(',').nth(6))
        .expect("one thermal_zone type with RepresentationMaps field")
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
fn only_the_explicit_type_attachment_changes_for_two_authored_thermal_zones() {
    let mapped = export(model(), SCRIPT).expect("attach one existing thermal_zone Body map");
    let map = type_map(&mapped).trim_matches(['(', ')']);
    assert!(map.starts_with('#'));
    assert!(mapped.contains(&format!("{map}=IFCREPRESENTATIONMAP(")));
    assert_eq!(mapped.matches("=IFCREPRESENTATIONMAP(").count(), 1);
    assert_eq!(mapped.matches(&format!("=IFCMAPPEDITEM({map},")).count(), 2);
    for (kind, id) in [
        ("IFCSPATIALZONE", FIRST),
        ("IFCSPATIALZONE", SECOND),
        ("IFCBUILDINGELEMENTPROXY", STOCK),
        ("IFCRELDEFINESBYTYPE", TYPING),
    ] {
        assert!(mapped.contains(&format!("={kind}('{id}',")));
    }
    assert!(mapped.contains("IFCLABEL('author')"));
    assert!(mapped.lines().any(
        |row| row.contains(&format!("=IFCSPATIALZONETYPE('{TYPE}',")) && row.contains(",.THERMAL.")
    ));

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
fn equal_size_distinct_stock_does_not_replace_an_authored_thermal_zone_body() {
    let mut data = model();
    data["objects"][1]["select"]["name"] = json!("alternate_thermal_zone");
    let script = format!(
        "{SCRIPT}\nother_stock=box(460,220,35,z0=0)\ninst(other_stock,at=[(3750,5470,2540)],rot=(0,0,90),name=\"alternate_thermal_zone\",group=\"architecture/thermal-zones\")"
    );
    let error = export(data, &script).expect_err("separate stock has its own existing map");
    assert!(
        error.contains("body_map_from_occurrence") && error.contains("same native Body map"),
        "{error}"
    );
}

#[test]
fn different_native_frames_are_not_rebuilt_or_merged() {
    let source = SCRIPT.replace("(0,0,90),(0,0,90)", "(0,0,90),(0,0,0)");
    let mut data = model();
    data["objects"][1]["placement"]["rotation_deg"] = json!(0);
    let error = export(data.clone(), &source).expect_err("separate frames use separate maps");
    assert!(error.contains("same native Body map"), "{error}");
    data["types"][0]["body_map_from_occurrence"] = Value::Null;
    let valid = export(data, &source).expect("no map was requested");
    assert_eq!(type_map(&valid), "$");
    assert_eq!(valid.matches("=IFCREPRESENTATIONMAP(").count(), 2);
}

#[test]
fn direct_and_unequal_bodies_stay_direct_without_a_request() {
    let mut data = model();
    for (i, selector) in ["thermal_zone_a", "thermal_zone_b"].iter().enumerate() {
        data["objects"][i]["select"] = json!({"kind":"part","name":selector});
    }
    let script = r#"
units("mm")
zone_stock=box(460,220,35,z0=0)
thermal_zone_a=box(220,460,35,at=(1320,2860,2447.5))
thermal_zone_b=box(220,472,35,at=(3750,5470,2557.5))
"#;
    let error = export(data.clone(), script).expect_err("a direct Body supplies no map");
    assert!(error.contains("no existing native mapped Body"), "{error}");
    data["types"][0]["body_map_from_occurrence"] = Value::Null;
    let current = export(data, script).expect("do not coalesce direct Bodies");
    assert_eq!(type_map(&current), "$");
    assert_eq!(current.matches("=IFCREPRESENTATIONMAP(").count(), 0);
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
    data["objects"][2]["ifc_class"] = json!("IfcSpatialZone");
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
    let choices = pattern
        .split_once('(')
        .unwrap()
        .1
        .split_once(')')
        .unwrap()
        .0;
    assert!(choices
        .split('|')
        .any(|class| class == "[Ss][Pp][Aa][Tt][Ii][Aa][Ll][Zz][Oo][Nn][Ee]"));
    assert!(!pattern.contains("[Pp][Uu][Mm][Pp]"));
}
