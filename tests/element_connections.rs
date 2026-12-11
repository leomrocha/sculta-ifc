use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const SLAB: &str = "0000000000000000000031";
const WALL: &str = "0000000000000000000032";
const SPACE: &str = "0000000000000000000033";
const CONNECTION: &str = "0000000000000000000034";

fn authored() -> Value {
    json!({
        "objects":[
            {"id":SLAB,"ifc_class":"IfcSlab","select":{"kind":"part","name":"slab"}},
            {"id":WALL,"ifc_class":"IfcWall","select":{"kind":"part","name":"wall"}},
            {"id":SPACE,"ifc_class":"IfcSpace"}
        ],
        "element_connections":[{
            "id":CONNECTION,"name":"Authored contact",
            "relating_id":SLAB,"related_id":WALL,
            "connection_geometry":{
                "surface_on_relating_element":{
                    "polygon":[[-1,-0.1,0.2],[1,-0.1,0.2],[1,0.1,0.2],[-1,0.1,0.2]],
                    "normal":[0,0,1]
                },
                "surface_on_related_element":{
                    "polygon":[[-1,0.1,0],[1,0.1,0],[1,-0.1,0],[-1,-0.1,0]]
                }
            }
        }]
    })
}

fn export(model: Value) -> Result<String, String> {
    let source = format!(
        "units(\"m\")\nslab=box(3,2,.2,z0=0)\nwall=box(2,.2,3,z0=0) | move(0,0,.2)\n# sculta-ifc:begin v1\n# {}\n# sculta-ifc:end\n",
        serde_json::to_string(&model).unwrap()
    );
    let model = parse_model_data(&source).map_err(|e| e.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|e| e.to_string())?;
    let bytes = export_scene_ifc_with_data(&scene, &model, "surface-contact.ifc")
        .map_err(|e| e.to_string())?;
    String::from_utf8(bytes).map_err(|e| e.to_string())
}

#[test]
fn emits_base_element_connection_and_the_two_authored_bounded_planes() {
    let out = export(authored()).unwrap();
    let row_id = |entity, guid| {
        let start = format!("={entity}('{guid}',");
        out.lines()
            .find_map(|line| line.split_once(&start).map(|(id, _)| id))
            .expect("authored product")
    };
    let slab = row_id("IFCSLAB", SLAB);
    let wall = row_id("IFCWALL", WALL);
    let (geo_id, surfaces) = out
        .lines()
        .find_map(|line| line.split_once("=IFCCONNECTIONSURFACEGEOMETRY("))
        .unwrap();
    assert!(surfaces.starts_with('#') && !surfaces.contains('$'));
    let rel = out
        .lines()
        .find(|line| line.contains(&format!("=IFCRELCONNECTSELEMENTS('{CONNECTION}',")))
        .unwrap();
    assert!(
        rel.ends_with(&format!(",'Authored contact',$,{geo_id},{slab},{wall});")),
        "{rel}"
    );
    assert_eq!(out.matches("=IFCCURVEBOUNDEDPLANE(").count(), 2);
    assert!(!out.contains("=IFCRELCONNECTSPATHELEMENTS("));
    assert!(!out.contains("=IFCRELCONNECTSWITHREALIZINGELEMENTS("));
}

#[test]
fn preserves_optional_geometry_and_does_not_infer_connections() {
    let mut model = authored();
    model["element_connections"][0]["connection_geometry"]
        .as_object_mut()
        .unwrap()
        .remove("surface_on_related_element");
    let out = export(model.clone()).unwrap();
    let geom = out
        .lines()
        .find(|line| line.contains("=IFCCONNECTIONSURFACEGEOMETRY("))
        .unwrap();
    assert!(geom.ends_with(",$);"));
    assert_eq!(out.matches("=IFCCURVEBOUNDEDPLANE(").count(), 1);
    model["element_connections"][0]
        .as_object_mut()
        .unwrap()
        .remove("connection_geometry");
    let out = export(model.clone()).unwrap();
    let rel = out
        .lines()
        .find(|line| line.contains("=IFCRELCONNECTSELEMENTS("))
        .unwrap();
    assert!(rel.contains(",'Authored contact',$,$,#"));
    assert!(!out.contains("=IFCCONNECTIONSURFACEGEOMETRY("));
    model.as_object_mut().unwrap().remove("element_connections");
    let out = export(model).unwrap();
    assert!(!out.contains("=IFCRELCONNECTSELEMENTS("));
    assert!(out.contains("=IFCSLAB(") && out.contains("=IFCWALL("));
}

#[test]
fn rejects_unrepresentable_contacts_without_loss_or_role_guessing() {
    let mut data = authored();
    data["element_connections"][0]["related_id"] = json!(SLAB);
    assert!(export(data).unwrap_err().contains("NoSelfReference"));
    let mut data = authored();
    data["element_connections"][0]["related_id"] = json!(SPACE);
    assert!(export(data)
        .unwrap_err()
        .contains("an IfcElement is required"));
    let mut data = authored();
    data["element_connections"][0]["connection_geometry"]["surface_on_relating_element"]
        ["polygon"][0][2] = json!(0.8);
    assert!(export(data)
        .unwrap_err()
        .contains("on the authored IFC plane"));
    let mut data = authored();
    data["element_connections"][0]["connection_geometry"]["surface_on_relating_element"]
        ["polygon"] = json!([[-1, -1, 0], [1, 1, 0], [-1, 1, 0], [1, -1, 0]]);
    assert!(export(data)
        .unwrap_err()
        .contains("self-intersecting planar outline"));
    let mut data = authored();
    data["element_connections"][0]["connection_geometry"]["surface_on_relating_element"]
        ["polygon"] = json!([[0, 0, 0], [1, 0, 0], [2, 0, 0]]);
    assert!(export(data)
        .unwrap_err()
        .contains("overlapping edges in the planar outline"));
}
