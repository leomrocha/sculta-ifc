use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const UNIT: &str = "0C00000000000000000001";

fn data(body: bool) -> Value {
    let mut object = json!({
        "id":UNIT,
        "ifc_class":"IfcUnitaryEquipment",
        "placement":{"origin":[50,70,20],"rotation_deg":90},
        "clearance_surfaces":[{"ref":"clear-a"}]
    });
    let mut raw = vec![
        json!({"entity":"IfcCartesianPoint","key":"plane-origin","fields":{"Coordinates":[36,1,7]}}),
        json!({"entity":"IfcAxis2Placement3D","key":"plane-axis","fields":{"Location":{"ref":"plane-origin"}}}),
        json!({"entity":"IfcPlane","key":"plane","fields":{"Position":{"ref":"plane-axis"}}}),
        json!({"entity":"IfcRectangularTrimmedSurface","key":"clear-a","fields":{
            "BasisSurface":{"ref":"plane"},"U1":0,"V1":0,"U2":30,"V2":22,"Usense":true,"Vsense":true
        }}),
    ];
    if body {
        object["select"] = json!({"kind":"part","name":"equipment"});
        object["reference_polyline"] = json!({"ref":"reference-line"});
        raw.extend([
            json!({"entity":"IfcCartesianPoint","key":"ref1","fields":{"Coordinates":[-5,0,4]}}),
            json!({"entity":"IfcCartesianPoint","key":"ref2","fields":{"Coordinates":[6,4,4]}}),
            json!({"entity":"IfcPolyline","key":"reference-line","fields":{"Points":[{"ref":"ref1"},{"ref":"ref2"}]}}),
        ]);
    }
    json!({"objects":[object],"ifc_records":raw})
}

fn export(meta: &Value, body: bool) -> Result<String, String> {
    let geometry = if body {
        "\nequipment=box(56,35,28,at=(45,75,25))"
    } else {
        ""
    };
    let source =
        format!("units(\"mm\"){geometry}\n# sculta-ifc:begin v1\n# {meta}\n# sculta-ifc:end\n");
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let file = export_scene_ifc_with_data(&scene, &model, "equipment.ifc")
        .map_err(|why| why.to_string())?;
    String::from_utf8(file).map_err(|why| why.to_string())
}

#[test]
fn writes_clearance_surface_separately_from_body_and_reference() {
    let file = export(&data(true), true).unwrap();
    let row = file
        .lines()
        .find(|l| l.contains(",'Clearance','Surface3D',("))
        .unwrap();
    let surface = file
        .lines()
        .find(|l| l.contains("=IFCRECTANGULARTRIMMEDSURFACE("))
        .unwrap();
    let id = surface.split_once('=').unwrap().0;
    assert!(row.ends_with(&format!("({id}));")));
    assert_eq!(file.matches(",'Clearance','Surface3D',(").count(), 1);
    assert_eq!(file.matches(",'Reference','Curve3D',(").count(), 1);
    assert!(file
        .lines()
        .any(|l| l.contains("=IFCSHAPEREPRESENTATION(") && l.contains(",'Body',")));
    for token in [
        "=IFCRELINTERFERESELEMENTS(",
        "=IFCRELCONNECTSPORTS(",
        "=IFCMATERIAL(",
    ] {
        assert!(!file.contains(token), "invented {token}");
    }
}

#[test]
fn optional_absence_keeps_body_untouched_and_standalone_clearance_does_not_require_body() {
    let mut a = data(true);
    a["objects"][0]
        .as_object_mut()
        .unwrap()
        .remove("clearance_surfaces");
    let implicit = export(&a, true).unwrap();
    assert!(!implicit.contains(",'Clearance','Surface3D',("));
    assert!(implicit.contains(",'Reference','Curve3D',("));
    a["objects"][0]["clearance_surfaces"] = Value::Null;
    let null = export(&a, true).unwrap();
    assert!(!null.contains(",'Clearance','Surface3D',("));

    let clearance_only = export(&data(false), false).unwrap();
    assert!(clearance_only.contains(",'Clearance','Surface3D',("));
    assert!(!clearance_only
        .lines()
        .any(|l| l.contains("=IFCSHAPEREPRESENTATION(") && l.contains(",'Body',")));
}

#[test]
fn admits_authored_reversed_ranges_and_distinct_case_sensitive_surface_aliases() {
    let mut a = data(false);
    let mut second = a["ifc_records"][3].clone();
    second["key"] = json!("Clear-a");
    second["fields"]["U2"] = json!(0);
    second["fields"]["U1"] = json!(30);
    second["fields"]["Usense"] = json!(false);
    a["ifc_records"].as_array_mut().unwrap().push(second);
    a["objects"][0]["clearance_surfaces"] = json!([{"ref":"clear-a"},{"ref":"Clear-a"}]);
    let file = export(&a, false).unwrap();
    let items = file
        .lines()
        .filter(|l| l.contains("=IFCRECTANGULARTRIMMEDSURFACE("))
        .map(|l| l.split_once('=').unwrap().0)
        .collect::<Vec<_>>();
    assert_eq!(items.len(), 2);
    assert!(file
        .lines()
        .any(|l| l.contains(",'Clearance','Surface3D',(")
            && l.ends_with(&format!("({},{}));", items[0], items[1]))));
}

#[test]
fn rejects_empty_duplicate_missing_wrong_class_and_unplaced_clearance_inputs() {
    for (aliases, hint) in [
        (json!([]), "at least one authored surface"),
        (
            json!([{"ref":"clear-a"},{"ref":"clear-a"}]),
            "repeats authored surface",
        ),
        (
            json!([{"ref":"missing"}]),
            "unknown authored IFC record reference",
        ),
        (
            json!([{"ref":"plane"}]),
            "expected authored IfcRectangularTrimmedSurface",
        ),
    ] {
        let mut a = data(false);
        a["objects"][0]["clearance_surfaces"] = aliases;
        let err = export(&a, false).unwrap_err();
        assert!(err.contains(hint), "{err}");
    }
    let mut a = data(false);
    a["objects"][0]["ifc_class"] = json!("IfcWall");
    assert!(export(&a, false)
        .unwrap_err()
        .contains("requires an IfcDistributionFlowElement"));
    let mut a = data(false);
    a["objects"][0].as_object_mut().unwrap().remove("placement");
    assert!(export(&a, false)
        .unwrap_err()
        .contains("requires an existing occurrence placement"));
}

#[test]
fn validates_authored_plane_dimension_trim_bounds_and_senses() {
    let mut a = data(false);
    a["ifc_records"][3]["fields"]["Usense"] = json!(false);
    assert!(export(&a, false).unwrap_err().contains("UsenseCompatible"));
    let mut a = data(false);
    a["ifc_records"][3]["fields"]["V2"] = json!(0);
    assert!(export(&a, false).unwrap_err().contains("V1AndV2Different"));
    let mut a = data(false);
    a["ifc_records"][3]["fields"]["BasisSurface"] = json!({"ref":"plane-axis"});
    assert!(export(&a, false)
        .unwrap_err()
        .contains("expected authored IfcPlane"));
    let mut a = data(false);
    a["ifc_records"][0]["fields"]["Coordinates"] = json!([36, 1]);
    assert!(export(&a, false)
        .unwrap_err()
        .contains("exactly three finite coordinates"));
}

#[test]
fn compares_exact_wire_decimal_tokens_not_rounded_binary() {
    let mut a = data(false);
    a["ifc_records"][3]["fields"]["U1"] = json!(9_007_199_254_740_992_u64);
    a["ifc_records"][3]["fields"]["U2"] = json!(9_007_199_254_740_993_u64);
    let file = export(&a, false).unwrap();
    assert!(file.contains("9007199254740992.0,0.0,9007199254740993.0"));
    a["ifc_records"][3]["fields"]["Usense"] = json!(false);
    assert!(export(&a, false).unwrap_err().contains("UsenseCompatible"));
}
