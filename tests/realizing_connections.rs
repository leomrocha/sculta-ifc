use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FIRST: &str = "0000000000000000000011";
const SECOND: &str = "0000000000000000000012";
const SPACE: &str = "0000000000000000000013";
const BOLT_A: &str = "00000000000000000000Aa";
const BOLT_B: &str = "00000000000000000000aA";

fn connection() -> Value {
    json!({
        "id":"0000000000000000000020","relating_id":FIRST,"related_id":SECOND,
        "realizing_element_ids":[BOLT_A,BOLT_B],"connection_type":"Bolt d'assemblage"
    })
}

fn export(c: Value) -> Result<String, String> {
    export_in(c, "mm")
}

fn export_in(c: Value, unit: &str) -> Result<String, String> {
    let v = json!({"objects":[
        {"id":FIRST,"ifc_class":"IfcPlate","predefined_type":"SPLICE_PLATE","select":{"kind":"part","name":"first"}},
        {"id":SECOND,"ifc_class":"IfcPlate","predefined_type":"SPLICE_PLATE","select":{"kind":"part","name":"second"},"placement":{"origin":[1,-1,1]}},
        {"id":BOLT_A,"ifc_class":"IfcMechanicalFastener","predefined_type":"BOLT","select":{"kind":"part","name":"bolt_a"}},
        {"id":BOLT_B,"ifc_class":"IfcMechanicalFastener","predefined_type":"BOLT","select":{"kind":"part","name":"bolt_b"}},
        {"id":SPACE,"ifc_class":"IfcSpace"}
    ],"realizing_element_connections":[c]});
    let source = format!(
        "units(\"{unit}\")\nfirst=box(72,28,2,z0=0)\nsecond=box(72,28,2,z0=2)\nbolt_a=cyl(2,8) | move(12,0,0)\nbolt_b=cyl(2,8) | move(-12,0,0)\n# sculta-ifc:begin v1\n# {}\n# sculta-ifc:end\n",
        serde_json::to_string(&v).unwrap(),
    );
    let meta = parse_model_data(&source).map_err(|e| e.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|e| e.to_string())?;
    let b = export_scene_ifc_with_data(&scene, &meta, "plates.ifc").map_err(|e| e.to_string())?;
    String::from_utf8(b).map_err(|e| e.to_string())
}

#[test]
fn emits_ordered_plate_roles_and_case_sensitive_realizer_set_without_geometry() {
    let text = export(connection()).unwrap();
    let step = |entity: &str, id: &str| {
        let marker = format!("={entity}('{id}',");
        text.lines()
            .find(|l| l.contains(&marker))
            .unwrap()
            .split_once('=')
            .unwrap()
            .0
            .to_owned()
    };
    let a = step("IFCPLATE", FIRST);
    let b = step("IFCPLATE", SECOND);
    let f = step("IFCMECHANICALFASTENER", BOLT_A);
    let g = step("IFCMECHANICALFASTENER", BOLT_B);
    assert_ne!(f, g);
    assert!(text.contains(&format!("=IFCRELCONNECTSWITHREALIZINGELEMENTS('0000000000000000000020',$,$,$,$,{a},{b},({f},{g}),'Bolt d''assemblage');")));
}

#[test]
fn accepts_single_existing_element_and_an_unset_connection_label() {
    let mut c = connection();
    c["realizing_element_ids"] = json!([BOLT_A]);
    c["connection_type"] = Value::Null;
    let text = export(c).unwrap();
    assert!(text
        .lines()
        .find(|l| l.contains("IFCRELCONNECTSWITHREALIZINGELEMENTS("))
        .unwrap()
        .ends_with(",$);"));
}

#[test]
fn refuses_self_connections_empty_or_duplicate_realizers_and_invalid_labels() {
    let mut c = connection();
    c["related_id"] = json!(FIRST);
    assert!(export(c).unwrap_err().contains("NoSelfReference"));
    let mut c = connection();
    c["realizing_element_ids"] = json!([]);
    assert!(export(c).unwrap_err().contains("cannot be empty"));
    let mut c = connection();
    c["realizing_element_ids"] = json!([BOLT_A, BOLT_A]);
    assert!(export(c).unwrap_err().contains("repeats"));
    let mut c = connection();
    c["realizing_element_ids"] = json!([SPACE]);
    assert!(export(c).unwrap_err().contains("an IfcElement is required"));
    let mut c = connection();
    c["connection_type"] = json!("Ω".repeat(256));
    assert!(export(c)
        .unwrap_err()
        .contains("IfcLabel allows at most 255 characters"));
}

fn point_records(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|l| l.contains("=IFCCONNECTIONPOINT"))
        .collect()
}

fn point_coordinates(text: &str, id: &str) -> Vec<f64> {
    let prefix = format!("{id}=IFCCARTESIANPOINT((");
    text.lines()
        .find_map(|line| line.strip_prefix(&prefix))
        .unwrap()
        .strip_suffix("));")
        .unwrap()
        .split(',')
        .map(|value| value.parse::<f64>().unwrap())
        .collect()
}

#[test]
fn emits_both_authored_points_in_ifc_role_order_and_converts_inches_once() {
    let mut c = connection();
    c["connection_geometry"] = json!({
        "point_on_relating_element":[1,-2,3],
        "point_on_related_element":[0,-1,2]
    });
    let text = export_in(c, "in").unwrap();
    let records = point_records(&text);
    assert_eq!(records.len(), 1);
    let (id, body) = records[0]
        .split_once("=IFCCONNECTIONPOINTGEOMETRY(")
        .unwrap();
    let (a, b) = body.strip_suffix(");").unwrap().split_once(',').unwrap();
    assert_ne!(a, b);
    for (id, expected) in [(a, [0.0254, -0.0508, 0.0762]), (b, [0.0, -0.0254, 0.0508])] {
        let actual = point_coordinates(&text, id);
        assert_eq!(actual.len(), 3);
        for (encoded, target) in actual.into_iter().zip(expected) {
            assert!((encoded - target).abs() < 1e-12);
        }
    }
    assert!(text.contains(&format!(
        "=IFCRELCONNECTSWITHREALIZINGELEMENTS('0000000000000000000020',$,$,$,{id},"
    )));
}

#[test]
fn preserves_related_point_omission_in_plain_and_offset_cases() {
    let mut c = connection();
    c["connection_geometry"] = json!({"point_on_relating_element":[1,-1,1]});
    let text = export(c.clone()).unwrap();
    let rows = point_records(&text);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].contains("=IFCCONNECTIONPOINTGEOMETRY("));
    assert!(rows[0].ends_with(",$);"));
    c["connection_geometry"]["eccentricity"] = json!({"offsets":[1,-2,0]});
    let text = export_in(c, "in").unwrap();
    let rows = point_records(&text);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].contains("=IFCCONNECTIONPOINTECCENTRICITY("));
    assert!(rows[0].ends_with(",$,0.0254,-0.0508,0.0);"));
}

#[test]
fn preserves_displacement_by_two_points_without_inventing_offset_values() {
    let mut c = connection();
    c["connection_geometry"] = json!({
        "point_on_relating_element":[1,2,3],
        "point_on_related_element":[4,5,6],
        "eccentricity":{}
    });
    let text = export(c).unwrap();
    let rows = point_records(&text);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].contains("=IFCCONNECTIONPOINTECCENTRICITY("));
    assert!(rows[0].ends_with(",$,$,$);"));
}

#[test]
fn rejects_underspecified_or_malformed_point_connections() {
    let mut c = connection();
    c["connection_geometry"] = json!({"point_on_related_element":[0,0,0]});
    assert!(export(c.clone())
        .unwrap_err()
        .contains("missing field `point_on_relating_element`"));
    c["connection_geometry"] = json!({"point_on_relating_element":[0,0]});
    assert!(export(c.clone()).unwrap_err().contains("invalid length 2"));
    c["connection_geometry"] = json!({"point_on_relating_element":[0,0,0], "eccentricity":{}});
    assert!(export(c.clone())
        .unwrap_err()
        .contains("eccentricity requires point_on_related_element or offsets"));
    c["connection_geometry"]["eccentricity"]["offsets"] = json!([0, 1]);
    assert!(export(c).unwrap_err().contains("invalid length 2"));
}

fn surface(dual: bool) -> Value {
    let mut surface = json!({"surface_on_relating_element": {
        "polygon":[[5,4,2],[15,4,2],[15,10,2],[5,10,2]],"normal":[0,0,1]
    }});
    if dual {
        surface["surface_on_related_element"] = json!({
            "polygon":[[4,11,1],[14,11,1],[14,5,1],[4,5,1]],"normal":[0,0,-1]
        });
    }
    surface
}

#[test]
fn emits_one_or_two_authored_planar_faces_with_exact_realizer_ids() {
    for dual in [false, true] {
        let mut c = connection();
        c["connection_surface_geometry"] = surface(dual);
        c["connection_geometry"] = Value::Null;
        let spf = export(c).unwrap();
        let step = |entity: &str, guid: &str| {
            let marker = format!("={entity}('{guid}',");
            spf.lines()
                .find_map(|line| line.split_once(&marker))
                .unwrap()
                .0
        };
        let (surface_id, fields) = spf
            .lines()
            .find_map(|line| line.split_once("=IFCCONNECTIONSURFACEGEOMETRY("))
            .unwrap();
        let a = step("IFCPLATE", FIRST);
        let b = step("IFCPLATE", SECOND);
        let f = step("IFCMECHANICALFASTENER", BOLT_A);
        let g = step("IFCMECHANICALFASTENER", BOLT_B);
        assert_ne!(f, g);
        assert_eq!(
            spf.matches("=IFCCURVEBOUNDEDPLANE(").count(),
            if dual { 2 } else { 1 }
        );
        assert_eq!(fields.ends_with(",$);"), !dual);
        assert!(spf.contains(&format!("=IFCRELCONNECTSWITHREALIZINGELEMENTS('0000000000000000000020',$,$,$,{surface_id},{a},{b},({f},{g}),'Bolt d''assemblage');")));
        assert!(!spf.contains("=IFCBOOLEANRESULT("));
        assert!(point_records(&spf).is_empty());
    }
}

#[test]
fn point_and_surface_forms_are_mutually_exclusive_but_null_does_not_select_a_form() {
    let mut c = connection();
    c["connection_geometry"] = json!({"point_on_relating_element":[1,-1,1]});
    c["connection_surface_geometry"] = surface(false);
    assert!(export(c.clone())
        .unwrap_err()
        .contains("mutually exclusive IFC geometry forms"));
    c["connection_surface_geometry"] = Value::Null;
    assert_eq!(point_records(&export(c.clone()).unwrap()).len(), 1);
    c["connection_geometry"] = Value::Null;
    let spf = export(c).unwrap();
    assert!(point_records(&spf).is_empty());
    assert!(!spf.contains("=IFCCONNECTIONSURFACEGEOMETRY("));
}

#[test]
fn refuses_incomplete_or_unrepresentable_connection_surfaces() {
    let mut c = connection();
    c["connection_surface_geometry"] = json!({"surface_on_related_element": {
        "polygon":[[0,0,0],[1,0,0],[1,1,0]]
    }});
    assert!(export(c.clone())
        .unwrap_err()
        .contains("missing field `surface_on_relating_element`"));
    c["connection_surface_geometry"] = surface(true);
    c["connection_surface_geometry"]["surface_on_relating_element"]["polygon"][2][2] = json!(3);
    let error = export(c).unwrap_err();
    assert!(error.contains("connection_surface_geometry.surface_on_relating_element"));
    assert!(error.contains("on the authored IFC plane"));
}
