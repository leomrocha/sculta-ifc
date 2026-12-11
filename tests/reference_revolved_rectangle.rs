use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

fn data() -> Value {
    json!({
        "objects":[{"id":"1q00000000000000000001","ifc_class":"IfcDuctFitting","predefined_type":"BEND",
            "select":{"kind":"part","name":"bend"},"placement":{"origin":[70,30,-5],"rotation_deg":90},
            "reference_swept_solid":{"ref":"sweep"}}],
        "ifc_records":[
            {"key":"section-origin","entity":"IfcCartesianPoint","fields":{"Coordinates":[40,0]}},
            {"key":"profile-position","entity":"IfcAxis2Placement2D","fields":{"Location":{"ref":"section-origin"}}},
            {"key":"section","entity":"IfcRectangleProfileDef","fields":{"ProfileType":"AREA","Position":{"ref":"profile-position"},"XDim":14.5,"YDim":6.25}},
            {"key":"axis-origin","entity":"IfcCartesianPoint","fields":{"Coordinates":[0,0,0]}},
            {"key":"axis-ratios","entity":"IfcDirection","fields":{"DirectionRatios":[0,2,0]}},
            {"key":"axis","entity":"IfcAxis1Placement","fields":{"Location":{"ref":"axis-origin"},"Axis":{"ref":"axis-ratios"}}},
            {"key":"solid-origin","entity":"IfcCartesianPoint","fields":{"Coordinates":[2,-3,4]}},
            {"key":"solid-position","entity":"IfcAxis2Placement3D","fields":{"Location":{"ref":"solid-origin"}}},
            {"key":"sweep","entity":"IfcRevolvedAreaSolid","fields":{"SweptArea":{"ref":"section"},"Position":{"ref":"solid-position"},
                "Axis":{"ref":"axis"},"Angle":std::f64::consts::FRAC_PI_2}}
        ]
    })
}

fn export(json: &str) -> Result<String, String> {
    let source = format!(
        "units(\"mm\")\nbend=box(56,15,12,at=(95,34,8))\n# sculta-ifc:begin v1\n# {json}\n# sculta-ifc:end\n"
    );
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "authored-revolved-reference.ifc")
        .map(|wire| String::from_utf8(wire).expect("IFC writer UTF-8 output"))
        .map_err(|why| why.to_string())
}

fn row<'a>(wire: &'a str, token: &str) -> &'a str {
    let mut rows = wire.lines().filter(|l| l.contains(token));
    let found = rows.next().expect("expected authored IFC row");
    assert!(rows.next().is_none(), "duplicated {token}");
    found
}

fn step(line: &str) -> &str {
    line.split('=').next().expect("STEP id")
}

#[test]
fn attaches_the_exact_sweep_and_declares_the_angle_once() {
    let wire = export(&data().to_string()).unwrap();
    let sweep = row(&wire, "=IFCREVOLVEDAREASOLID(");
    assert!(sweep.ends_with(",1.5707963267948966);"));
    let axis = step(row(&wire, "=IFCAXIS1PLACEMENT("));
    assert!(sweep.contains(&format!(",{axis},")));
    let repr = row(&wire, ",'Reference','SweptSolid',");
    assert!(repr.ends_with(&format!(",({}));", step(sweep))));
    let rad = step(row(&wire, "=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);"));
    let units = row(&wire, "=IFCUNITASSIGNMENT(");
    assert!(units.split(['(', ')', ',']).any(|token| token == rad));
    assert!(wire.contains(",'Body','Tessellation',"));
}

#[test]
fn unrequested_raw_sweep_does_not_get_a_representation_or_angle_unit() {
    let mut d = data();
    d["objects"][0]
        .as_object_mut()
        .unwrap()
        .remove("reference_swept_solid");
    let wire = export(&d.to_string()).unwrap();
    assert!(wire.contains("=IFCREVOLVEDAREASOLID("));
    assert!(!wire.contains(",'Reference','SweptSolid',"));
    assert!(!wire.contains(".PLANEANGLEUNIT."));
    assert!(wire.contains(",'Body','Tessellation',"));
}

#[test]
fn an_optional_solid_frame_can_remain_absent_and_a_boundary_touch_is_valid() {
    let mut d = data();
    d["ifc_records"][3]["fields"]["Coordinates"] = json!([32.75, 0, 0]);
    d["ifc_records"][8]["fields"]["Position"] = Value::Null;
    let wire = export(&d.to_string()).unwrap();
    assert!(row(&wire, "=IFCREVOLVEDAREASOLID(").contains(",$,"));
    assert!(wire.contains(",'Reference','SweptSolid',"));
}

#[test]
fn retains_the_authored_rotated_profile_and_oblique_planar_axis() {
    let mut d = data();
    d["ifc_records"][4]["fields"]["DirectionRatios"] = json!([1, 1, 0]);
    d["ifc_records"][1]["fields"]["RefDirection"] = json!({"ref":"profile-x"});
    d["ifc_records"].as_array_mut().unwrap().push(
        json!({"key":"profile-x","entity":"IfcDirection","fields":{"DirectionRatios":[2,1]}}),
    );
    let wire = export(&d.to_string()).unwrap();
    assert!(wire.contains("=IFCDIRECTION((1.0,1.0,0.0));"));
    assert!(wire.contains("=IFCDIRECTION((2.0,1.0));"));
    assert!(wire.contains(",'Reference','SweptSolid',"));
}

#[test]
fn refuses_an_incorrect_axis_angle_or_section_instead_of_inventing_geometry() {
    for (record, field, value, diagnostic) in [
        (3, "Coordinates", json!([0, 0, 1]), "AxisStartInXY"),
        (4, "DirectionRatios", json!([0, 1, 1]), "AxisDirectionInXY"),
        (
            4,
            "DirectionRatios",
            json!([0, 0, 0]),
            "MagnitudeGreaterZero",
        ),
        (3, "Coordinates", json!([0, 0]), "three finite coordinates"),
        (5, "Axis", Value::Null, ".Axis.Axis"),
        (
            3,
            "Coordinates",
            json!([40, 0, 0]),
            "intersects the rectangle interior",
        ),
        (8, "Angle", json!(-1), ".Angle"),
        (8, "Angle", json!(0), ".Angle"),
        (8, "Angle", json!(std::f64::consts::TAU), ".Angle"),
        (8, "Angle", Value::Null, ".Angle"),
        (2, "ProfileType", json!("CURVE"), "SweptAreaType"),
    ] {
        let mut d = data();
        d["ifc_records"][record]["fields"][field] = value;
        let why = export(&d.to_string()).unwrap_err();
        assert!(why.contains(diagnostic), "{diagnostic}: {why}");
    }
}

#[test]
fn exact_authored_angle_guard_refuses_a_rounded_decimal() {
    let source = data()
        .to_string()
        .replace("1.5707963267948966", "1.5707963267948966123456");
    let why = export(&source).unwrap_err();
    assert!(
        why.contains("Angle") && why.contains("without changing its value"),
        "{why}"
    );
}
