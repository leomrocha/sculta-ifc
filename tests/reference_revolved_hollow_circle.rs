use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

fn fixture() -> Value {
    json!({
        "objects":[{"id":"1q00000000000000000001","ifc_class":"IfcPipeFitting","predefined_type":"BEND",
            "select":{"kind":"part","name":"bend"},"placement":{"origin":[70,30,-5],"rotation_deg":90},
            "reference_swept_solid":{"ref":"sweep"}}],
        "ifc_records":[
            {"key":"section-origin","entity":"IfcCartesianPoint","fields":{"Coordinates":[2.5,-1.25]}},
            {"key":"section-x","entity":"IfcDirection","fields":{"DirectionRatios":[2,1]}},
            {"key":"section-position","entity":"IfcAxis2Placement2D",
                "fields":{"Location":{"ref":"section-origin"},"RefDirection":{"ref":"section-x"}}},
            {"key":"section","entity":"IfcCircleHollowProfileDef",
                "fields":{"ProfileType":"AREA","Position":{"ref":"section-position"},"Radius":8.25,"WallThickness":1.125}},
            {"key":"axis-origin","entity":"IfcCartesianPoint","fields":{"Coordinates":[-30,0,0]}},
            {"key":"axis-ratios","entity":"IfcDirection","fields":{"DirectionRatios":[0,2,0]}},
            {"key":"axis","entity":"IfcAxis1Placement",
                "fields":{"Location":{"ref":"axis-origin"},"Axis":{"ref":"axis-ratios"}}},
            {"key":"solid-origin","entity":"IfcCartesianPoint","fields":{"Coordinates":[11,7,9]}},
            {"key":"solid-position","entity":"IfcAxis2Placement3D","fields":{"Location":{"ref":"solid-origin"}}},
            {"key":"sweep","entity":"IfcRevolvedAreaSolid","fields":{"SweptArea":{"ref":"section"},
                "Position":{"ref":"solid-position"},"Axis":{"ref":"axis"},"Angle":1.125}}
        ],
        "curve_representations":[{"element_id":"1q00000000000000000001","identifier":"Axis",
            "curves":[{"kind":"IfcPolyline","points":[[-1,0,0],[2,0,0]]}]}]
    })
}

fn record<'a>(data: &'a mut Value, key: &str) -> &'a mut Value {
    let rows = data["ifc_records"]
        .as_array_mut()
        .expect("authored records");
    rows.iter_mut()
        .find(|row| row["key"] == key)
        .unwrap_or_else(|| panic!("missing record {key}"))
}

fn export(text: &str) -> Result<String, String> {
    let source = format!(
        "units(\"mm\")\nbend=box(56,15,12,at=(95,34,8))\n# sculta-ifc:begin v1\n# {text}\n# sculta-ifc:end\n"
    );
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "authored-hollow-revolution.ifc")
        .map(|wire| String::from_utf8(wire).expect("IFC writer UTF-8 output"))
        .map_err(|why| why.to_string())
}

fn row<'a>(wire: &'a str, token: &str) -> &'a str {
    let mut rows = wire.lines().filter(|l| l.contains(token));
    let found = rows.next().unwrap_or_else(|| panic!("missing {token}"));
    assert!(rows.next().is_none(), "duplicated {token}");
    found
}

fn step(line: &str) -> &str {
    line.split('=').next().expect("STEP id")
}

#[test]
fn attaches_the_exact_hollow_profile_axis_and_revolution() {
    let wire = export(&fixture().to_string()).unwrap();
    let sweep = row(&wire, "=IFCREVOLVEDAREASOLID(");
    let profile = row(&wire, "=IFCCIRCLEHOLLOWPROFILEDEF(");
    let profile_loc = step(row(&wire, "=IFCCARTESIANPOINT((2.5,-1.25));"));
    let profile_x = step(row(&wire, "=IFCDIRECTION((2.0,1.0));"));
    let profile_pos = step(row(
        &wire,
        &format!("=IFCAXIS2PLACEMENT2D({profile_loc},{profile_x});"),
    ));
    assert!(profile.ends_with(&format!(",{profile_pos},8.25,1.125);")));
    let origin = step(row(&wire, "=IFCCARTESIANPOINT((-30.0,0.0,0.0));"));
    let dir = step(row(&wire, "=IFCDIRECTION((0.0,2.0,0.0));"));
    let axis = step(row(&wire, &format!("=IFCAXIS1PLACEMENT({origin},{dir});")));
    let loc = step(row(&wire, "=IFCCARTESIANPOINT((11.0,7.0,9.0));"));
    let position = step(row(&wire, &format!("=IFCAXIS2PLACEMENT3D({loc},$,$);")));
    assert!(sweep.ends_with(&format!("({},{position},{axis},1.125);", step(profile))));
    assert!(row(&wire, ",'Reference','SweptSolid',").ends_with(&format!(",({}));", step(sweep))));
    let rad = step(row(&wire, "=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);"));
    assert!(row(&wire, "=IFCUNITASSIGNMENT(")
        .split(['(', ')', ','])
        .any(|token| token == rad));
    assert!(wire.contains(",'Body','Tessellation',"));
    assert!(wire.contains(",'Axis','Curve3D',"));
}

#[test]
fn exact_axis_aligned_and_oblique_tangency_are_not_interior_crossings() {
    for (ratios, origin) in [
        (json!([0, 2, 0]), json!([-5.75, 0, 0])),
        (json!([3, 4, 0]), json!([9.1, -6.2, 0])),
        (json!([-3, -4, 0]), json!([9.1, -6.2, 0])),
        (json!([0.375, 0.5, 0]), json!([9.1, -6.2, 0])),
        (
            json!([
                3_000_000_000_000_000_000_u64,
                4_000_000_000_000_000_000_u64,
                0
            ]),
            json!([9.1, -6.2, 0]),
        ),
        (json!([3, 4, 0]), json!([9.1000001, -6.2, 0])),
    ] {
        let mut input = fixture();
        record(&mut input, "axis-origin")["fields"]["Coordinates"] = origin;
        record(&mut input, "axis-ratios")["fields"]["DirectionRatios"] = ratios;
        let wire = export(&input.to_string()).unwrap();
        assert!(wire.contains(",'Reference','SweptSolid',"));
    }
    for (ratios, origin) in [
        (json!([0, 2, 0]), json!([-5.5, 0, 0])),
        (json!([0, 2, 0]), json!([2.5, 0, 0])),
        (json!([3, 4, 0]), json!([9.0999999, -6.2, 0])),
    ] {
        let mut input = fixture();
        record(&mut input, "axis-origin")["fields"]["Coordinates"] = origin;
        record(&mut input, "axis-ratios")["fields"]["DirectionRatios"] = ratios;
        let msg = export(&input.to_string()).unwrap_err();
        assert!(
            msg.contains("intersects the hollow circular profile interior"),
            "{msg}"
        );
    }
}

#[test]
fn exact_large_offset_tangent_keeps_the_written_integer_points() {
    let mut input = fixture();
    record(&mut input, "section-origin")["fields"]["Coordinates"] =
        json!([9_007_199_254_741_011_u64, 0]);
    record(&mut input, "axis-origin")["fields"]["Coordinates"] =
        json!([9_007_199_254_741_009_u64, 0, 0]);
    record(&mut input, "section")["fields"]["Radius"] = json!(2);
    let wire = export(&input.to_string()).unwrap();
    assert!(wire.contains("=IFCCARTESIANPOINT((9007199254741011.0,0.0));"));
    assert!(wire.contains("=IFCCARTESIANPOINT((9007199254741009.0,0.0,0.0));"));
    assert!(wire.contains(",'Reference','SweptSolid',"));
}

#[test]
fn omitted_or_null_positions_and_unrequested_raw_items_stay_unset() {
    for use_null in [false, true] {
        let mut input = fixture();
        for key in ["sweep", "section"] {
            let item = record(&mut input, key);
            if use_null {
                item["fields"]["Position"] = Value::Null;
            } else {
                item["fields"].as_object_mut().unwrap().remove("Position");
            }
        }
        let wire = export(&input.to_string()).unwrap();
        assert!(row(&wire, "=IFCCIRCLEHOLLOWPROFILEDEF(").ends_with(",$,8.25,1.125);"));
        assert!(row(&wire, "=IFCREVOLVEDAREASOLID(").contains(",$,"));
        assert!(wire.contains(",'Reference','SweptSolid',"));

        if use_null {
            input["objects"][0]["reference_swept_solid"] = Value::Null;
        } else {
            input["objects"][0]
                .as_object_mut()
                .unwrap()
                .remove("reference_swept_solid");
        }
        let wire = export(&input.to_string()).unwrap();
        assert!(wire.contains("=IFCREVOLVEDAREASOLID("));
        assert!(wire.contains("=IFCCIRCLEHOLLOWPROFILEDEF("));
        assert!(!wire.contains(",'Reference','SweptSolid',"));
        assert!(!wire.contains(".PLANEANGLEUNIT."));
    }
}

#[test]
fn only_the_new_exact_hollow_class_is_added_with_existing_ifc_rules() {
    for (key, field, value, diagnostic) in [
        (
            "section",
            "WallThickness",
            json!(8.25),
            "IfcCircleHollowProfileDef.WR1",
        ),
        (
            "section",
            "WallThickness",
            json!(0),
            "IfcPositiveLengthMeasure",
        ),
        ("section", "ProfileType", json!("CURVE"), "SweptAreaType"),
        (
            "axis-origin",
            "Coordinates",
            json!([-30, 0, 1]),
            "AxisStartInXY",
        ),
        (
            "axis-ratios",
            "DirectionRatios",
            json!([0, 2, 1]),
            "AxisDirectionInXY",
        ),
        ("sweep", "Angle", json!(0), ".Angle"),
        ("sweep", "Angle", json!(std::f64::consts::TAU), ".Angle"),
    ] {
        let mut input = fixture();
        record(&mut input, key)["fields"][field] = value;
        let msg = export(&input.to_string()).unwrap_err();
        assert!(msg.contains(diagnostic), "{diagnostic}: {msg}");
    }
    let mut wrong = fixture();
    let p = record(&mut wrong, "section");
    p["entity"] = json!("IfcCircleProfileDef");
    p["fields"].as_object_mut().unwrap().remove("WallThickness");
    let msg = export(&wrong.to_string()).unwrap_err();
    assert!(
        msg.contains("IfcCircleProfileDef") && msg.contains("SweptArea"),
        "{msg}"
    );
}

#[test]
fn rejects_lossy_profile_and_linked_frame_decimals_without_widening_raw() {
    let data = fixture().to_string();
    for (plain, inexact, key) in [
        (
            "\"Radius\":8.25",
            "\"Radius\":8.2500000000000000001",
            "Radius",
        ),
        (
            "\"WallThickness\":1.125",
            "\"WallThickness\":1.1250000000000000001",
            "WallThickness",
        ),
        (
            "\"Coordinates\":[2.5,-1.25]",
            "\"Coordinates\":[2.500000000000000001,-1.25]",
            "Coordinates[0]",
        ),
        (
            "\"DirectionRatios\":[2,1]",
            "\"DirectionRatios\":[2.000000000000000001,1]",
            "DirectionRatios[0]",
        ),
        (
            "\"Coordinates\":[-30,0,0]",
            "\"Coordinates\":[-30.000000000000000001,0,0]",
            "Coordinates[0]",
        ),
        (
            "\"Angle\":1.125",
            "\"Angle\":1.1250000000000000001",
            "Angle",
        ),
    ] {
        assert!(data.contains(plain), "{plain}");
        let msg = export(&data.replacen(plain, inexact, 1)).unwrap_err();
        assert!(
            msg.contains(key) && msg.contains("without changing its value"),
            "{msg}"
        );
    }
    let mut raw = fixture();
    raw["objects"][0]["reference_swept_solid"] = Value::Null;
    let out = export(&raw.to_string().replacen(
        "\"Radius\":8.25",
        "\"Radius\":8.2500000000000000001",
        1,
    ))
    .unwrap();
    assert!(out.contains("=IFCCIRCLEHOLLOWPROFILEDEF("));
    assert!(!out.contains(",'Reference','SweptSolid',"));
}
