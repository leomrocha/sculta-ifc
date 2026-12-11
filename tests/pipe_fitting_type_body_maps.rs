use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FIRST: &str = "1q00000000000000000001";
const SECOND: &str = "1q00000000000000000004";
const STOCK: &str = "1q00000000000000000005";
const TYPE: &str = "1q00000000000000000051";
const TYPING: &str = "1q00000000000000000052";
const FIELD: &str = "body_map_from_occurrence";

const SCRIPT: &str = r#"
units("mm")
bend_stock=box(56,15,12,z0=0)
inst(bend_stock,at=[(70,30,-5),(70,30,16)],rot=[(0,0,90),(0,0,90)],name="elbow",group="plumbing/bends")
"#;

fn model() -> Value {
    json!({
        "objects":[
            {"id":FIRST,"ifc_class":"IfcPipeFitting","name":"Authored pipe bend A",
             "select":{"kind":"instance","name":"elbow_0","group":"plumbing/bends"},
             "placement":{"origin":[70,30,-5],"rotation_deg":90}},
            {"id":SECOND,"ifc_class":"IfcPipeFitting","name":"Authored pipe bend B",
             "select":{"kind":"instance","name":"elbow_1","group":"plumbing/bends"},
             "placement":{"origin":[70,30,16],"rotation_deg":90}},
            {"id":STOCK,"ifc_class":"IfcBuildingElementProxy","name":"Retained stock",
             "select":{"kind":"part","name":"bend_stock"}},
        ],
        "types":[{
            "id":TYPE,"ifc_class":"IfcPipeFittingType","name":"Authored bend type",
            "predefined_type":"BEND","occurrence_ids":[FIRST,SECOND],"relationship_id":TYPING,
            "body_map_from_occurrence":FIRST
        }]
    })
}

fn export(data: Value, script: &str) -> Result<String, String> {
    let source = format!("{script}\n# sculta-ifc:begin v1\n# {data}\n# sculta-ifc:end\n");
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let wire = export_scene_ifc_with_data(&scene, &model, "pipe-fitting-type-map.ifc")
        .map_err(|why| why.to_string())?;
    Ok(String::from_utf8(wire).expect("IFC writer UTF-8 output"))
}

fn type_map(file: &str) -> &str {
    file.lines()
        .find(|row| row.contains(&format!("=IFCPIPEFITTINGTYPE('{TYPE}',")))
        // The known fixture type name contains no STEP delimiters.
        .and_then(|row| row.split(',').nth(6))
        .expect("one pipe-fitting type RepresentationMaps field")
}

fn geometry(file: &str) -> Vec<&str> {
    file.lines()
        .filter(|row| {
            row.split_once('=').is_some_and(|(_, fields)| {
                [
                    "IFCCARTESIANPOINT",
                    "IFCAXIS2PLACEMENT",
                    "IFCLOCALPLACEMENT",
                    "IFCPRODUCTDEFINITIONSHAPE",
                    "IFCSHAPEREPRESENTATION",
                    "IFCREPRESENTATIONMAP",
                    "IFCMAPPEDITEM",
                    "IFCPOLYGONALFACESET",
                ]
                .iter()
                .any(|entity| fields.starts_with(entity))
            })
        })
        .collect()
}

#[test]
fn attaches_the_same_existing_map_to_the_type_without_moving_occurrences() {
    let actual = export(model(), SCRIPT).expect("native pipe-fitting type Body map");
    let map = type_map(&actual).trim_matches(['(', ')']);
    assert!(map.starts_with('#'));
    assert!(actual.contains(&format!("{map}=IFCREPRESENTATIONMAP(")));
    assert_eq!(actual.matches("=IFCREPRESENTATIONMAP(").count(), 1);
    assert_eq!(actual.matches(&format!("=IFCMAPPEDITEM({map},")).count(), 2);

    for (class, id) in [
        ("IFCPIPEFITTING", FIRST),
        ("IFCPIPEFITTING", SECOND),
        ("IFCBUILDINGELEMENTPROXY", STOCK),
        ("IFCRELDEFINESBYTYPE", TYPING),
    ] {
        assert!(actual.contains(&format!("={class}('{id}',")));
    }
    let mut second = model();
    second["types"][0][FIELD] = json!(SECOND);
    second["types"][0]["ifc_class"] = json!("IfcPIPEFITTINGTYPE");
    let second_actual = export(second, SCRIPT).expect("same shared map from either member");
    assert_eq!(type_map(&actual), type_map(&second_actual));
    assert_eq!(geometry(&actual), geometry(&second_actual));

    let mut unrequested = model();
    unrequested["types"][0][FIELD] = Value::Null;
    let null = export(unrequested.clone(), SCRIPT).expect("null type map");
    unrequested["types"][0]
        .as_object_mut()
        .expect("type record")
        .remove(FIELD);
    let omitted = export(unrequested, SCRIPT).expect("omitted type map");
    for variant in [null, omitted] {
        assert_eq!(type_map(&variant), "$");
        assert_eq!(geometry(&actual), geometry(&variant));
    }
}

#[test]
fn separate_equal_sized_stock_or_nonidentical_local_points_cannot_be_substituted() {
    let independent_stock = format!(
        "{SCRIPT}\nother_stock=box(56,15,12,z0=0)\ninst(other_stock,at=[(70,30,16)],rot=(0,0,90),name=\"other_elbow\",group=\"plumbing/bends\")"
    );
    let mut independent = model();
    independent["objects"][1]["select"]["name"] = json!("other_elbow");
    let local_residual = SCRIPT.replace("(70,30,16)", "(145,92,16)");
    let mut moved = model();
    moved["objects"][1]["placement"]["origin"] = json!([145, 92, 16]);
    for (fixture, script) in [(independent, independent_stock), (moved, local_residual)] {
        let error = export(fixture, &script).expect_err("not the exact same native Body map");
        assert!(
            error.contains(FIELD) && error.contains("same native Body map"),
            "{error}"
        );
    }
}

#[test]
fn the_map_source_must_be_an_assigned_occurrence_that_already_has_a_map() {
    let mut wrong_target = model();
    wrong_target["types"][0][FIELD] = json!(STOCK);
    let error = export(wrong_target, SCRIPT).expect_err("stock is not an assigned fitting");
    assert!(
        error.contains(FIELD) && error.contains("authored member"),
        "{error}"
    );

    let mut direct = model();
    direct["objects"][0]["select"] = json!({"kind":"part","name":"fitting_a"});
    let script = format!("{SCRIPT}\nfitting_a=box(56,15,12,z0=0)");
    let error = export(direct, &script).expect_err("direct part has no native Body map");
    assert!(
        error.contains(FIELD) && error.contains("no existing native mapped Body"),
        "{error}"
    );
}

#[test]
fn adjacent_duct_fitting_type_is_still_outside_the_optional_map_path() {
    let mut duct = model();
    duct["types"][0]["ifc_class"] = json!("IfcDuctFittingType");
    for object in &mut duct["objects"].as_array_mut().expect("objects")[..2] {
        object["ifc_class"] = json!("IfcDuctFitting");
    }
    let error = export(duct.clone(), SCRIPT).expect_err("only the requested family changed");
    assert!(
        error.contains(FIELD) && error.contains("support this Body map binding"),
        "{error}"
    );
    duct["types"][0][FIELD] = Value::Null;
    assert!(export(duct, SCRIPT)
        .expect("ordinary duct fitting type")
        .contains("=IFCDUCTFITTINGTYPE("));
}
