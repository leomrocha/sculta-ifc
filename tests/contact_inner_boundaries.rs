use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FIRST: &str = "0000000000000000000Ha1";
const SECOND: &str = "0000000000000000000hA1";
const CONTACT: &str = "0000000000000000000Ha2";

fn model() -> Value {
    json!({
        "objects":[
            {"id":FIRST,"ifc_class":"IfcSlab","predefined_type":"ROOF","select":{"kind":"part","name":"roof"}},
            {"id":SECOND,"ifc_class":"IfcCovering","predefined_type":"ROOFING","select":{"kind":"part","name":"curb"}}
        ],
        "element_connections":[{
            "id":CONTACT,"name":"Contact around authored holes","relating_id":FIRST,"related_id":SECOND,
            "connection_geometry":{
                "surface_on_relating_element":{
                    "polygon":[[-3,-2,0.2],[3,-2,0.2],[3,2,0.2],[-3,2,0.2]],
                    "normal":[0,0,1],
                    "inner_boundaries":[
                        [[-2,-1,0.2],[-2,1,0.2],[-0.5,1,0.2],[-0.5,-1,0.2]],
                        [[0.5,-0.5,0.2],[0.5,0.5,0.2],[2,0.5,0.2],[2,-0.5,0.2],[0.5,-0.5,0.2]]
                    ]
                },
                "surface_on_related_element":{
                    "polygon":[[-3,2,0],[3,2,0],[3,-2,0],[-3,-2,0]],"normal":[0,0,-1],
                    "inner_boundaries":[[[-0.5,-1,0],[-0.5,1,0],[-2,1,0],[-2,-1,0]]]
                }
            }
        }]
    })
}

fn export(model: Value) -> Result<String, String> {
    let source = format!(
        "units(\"m\")\nroof=box(6,4,0.2,z0=0)\ncurb=box(6,4,0.1,z0=0)|move(0,0,0.2)\n# sculta-ifc:begin v1\n# {}\n# sculta-ifc:end\n",
        serde_json::to_string(&model).unwrap()
    );
    let meta = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let out = export_scene_ifc_with_data(&scene, &meta, "contact-inner-boundaries.ifc")
        .map_err(|why| why.to_string())?;
    String::from_utf8(out).map_err(|why| why.to_string())
}

fn relating(model: &mut Value) -> &mut Value {
    &mut model["element_connections"][0]["connection_geometry"]["surface_on_relating_element"]
}

#[test]
fn emits_separate_explicit_inner_bounds_for_both_endpoint_surfaces() {
    let text = export(model()).unwrap();
    let planes: Vec<_> = text
        .lines()
        .filter(|l| l.contains("=IFCCURVEBOUNDEDPLANE("))
        .collect();
    assert_eq!(planes.len(), 2);
    assert_eq!(planes[0].matches('#').count(), 5);
    assert_eq!(planes[1].matches('#').count(), 4);
    assert!(!planes[0].ends_with(",());"));
    assert!(!planes[1].ends_with(",());"));
    assert_eq!(text.matches("=IFCPOLYLINE(").count(), 5);
    assert!(text.contains("=IFCRELCONNECTSELEMENTS("));
    assert!(!text.contains("=IFCOPENINGELEMENT("));
}

#[test]
fn omission_or_null_does_not_invent_an_inner_loop() {
    let mut data = model();
    let g = &mut data["element_connections"][0]["connection_geometry"];
    g["surface_on_relating_element"]["inner_boundaries"] = Value::Null;
    g["surface_on_related_element"]["inner_boundaries"] = json!([]);
    let text = export(data).unwrap();
    assert_eq!(
        text.lines()
            .filter(|l| l.contains("=IFCCURVEBOUNDEDPLANE(") && l.ends_with(",());"))
            .count(),
        2
    );
    assert_eq!(text.matches("=IFCPOLYLINE(").count(), 2);
}

#[test]
fn verifies_coplanarity_winding_and_containment_for_authored_bounds() {
    let mut data = model();
    relating(&mut data)["inner_boundaries"][0][1][2] = json!(0.21);
    assert!(export(data).unwrap_err().contains("authored IFC plane"));
    let mut data = model();
    relating(&mut data)["inner_boundaries"][0]
        .as_array_mut()
        .unwrap()
        .reverse();
    assert!(export(data)
        .unwrap_err()
        .contains("inner boundary must be clockwise"));
    let mut data = model();
    relating(&mut data)["polygon"]
        .as_array_mut()
        .unwrap()
        .reverse();
    assert!(export(data)
        .unwrap_err()
        .contains("outer boundary must be counterclockwise"));
    let mut data = model();
    relating(&mut data)["inner_boundaries"][0] =
        json!([[-3, -1, 0.2], [-3, 1, 0.2], [-0.5, 1, 0.2], [-0.5, -1, 0.2]]);
    assert!(export(data)
        .unwrap_err()
        .contains("strictly inside the outer boundary"));
}

#[test]
fn rejects_touching_intersecting_and_nested_inner_bounds_without_a_repair() {
    let mut data = model();
    relating(&mut data)["inner_boundaries"][1] = json!([
        [-1, -0.5, 0.2],
        [-1, 0.5, 0.2],
        [1, 0.5, 0.2],
        [1, -0.5, 0.2]
    ]);
    assert!(export(data)
        .unwrap_err()
        .contains("must not touch, intersect, or nest"));
    let mut data = model();
    relating(&mut data)["inner_boundaries"][1] = json!([
        [-1.5, -0.5, 0.2],
        [-1.5, 0.5, 0.2],
        [-1, 0.5, 0.2],
        [-1, -0.5, 0.2]
    ]);
    assert!(export(data)
        .unwrap_err()
        .contains("must not touch, intersect, or nest"));
    let mut data = model();
    relating(&mut data)["inner_boundaries"][0] =
        json!([[-2, -1, 0.2], [-0.5, 1, 0.2], [-2, 1, 0.2], [-0.5, -1, 0.2]]);
    assert!(export(data)
        .unwrap_err()
        .contains("self-intersecting planar outline"));
}
