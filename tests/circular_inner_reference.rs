use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/circular-inner-void/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";

fn fixture() -> (&'static str, Value) {
    let (scene, meta) = MODEL.split_once(START).unwrap();
    let payload = meta
        .split_once(END)
        .unwrap()
        .0
        .lines()
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    (scene, serde_json::from_str(&payload).unwrap())
}

fn source(data: &Value) -> String {
    format!("{}{START}# {data}\n{END}\n", fixture().0)
}

fn export_text(input: &str) -> Result<String, String> {
    let meta = parse_model_data(input).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, input).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &meta, "circle.ifc")
        .map(|bytes| String::from_utf8(bytes).unwrap())
        .map_err(|why| why.to_string())
}

fn export(data: &Value) -> Result<String, String> {
    export_text(&source(data))
}

fn record<'a>(data: &'a mut Value, key: &str) -> &'a mut Value {
    data["ifc_records"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["key"] == key)
        .unwrap()
}

fn center(data: &mut Value, x: f64, y: f64) {
    record(data, "slab-round-origin")["fields"]["Coordinates"] = json!([x, y]);
}

fn additional_circle(data: &mut Value, x: f64, y: f64, radius: f64) {
    data["ifc_records"].as_array_mut().unwrap().extend([
        json!({"entity":"IfcCartesianPoint","key":"second-origin","fields":{"Coordinates":[x,y]}}),
        json!({"entity":"IfcAxis2Placement2D","key":"second-pose","fields":{"Location":{"ref":"second-origin"}}}),
        json!({"entity":"IfcCircle","key":"second-circle","fields":{"Position":{"ref":"second-pose"},"Radius":radius}}),
    ]);
    record(data, "floor-profile")["fields"]["InnerCurves"]
        .as_array_mut()
        .unwrap()
        .push(json!({"ref":"second-circle"}));
}

fn check_targeted_void(wire: &str, count: usize) {
    assert_eq!(wire.matches("=IFCCIRCLE(").count(), count);
    assert_eq!(wire.matches("'Reference','SweptSolid'").count(), 2);
    assert_eq!(wire.matches("=IFCRELVOIDSELEMENT(").count(), 3);
    assert_eq!(wire.matches("=IFCRELFILLSELEMENT(").count(), 2);
    assert_eq!(wire.matches("'Axis','Curve3D'").count(), 1);
    assert!(wire.contains("IFCSLAB('0h00000000000000000004',"));
}

fn rejects(data: &Value, messages: &[&str]) {
    let error = export(data).unwrap_err();
    assert!(
        messages.iter().all(|expected| error.contains(expected)),
        "expected {messages:?}; got {error}"
    );
}

#[test]
fn attaches_the_exact_circle_and_leaves_existing_house_openings_alone() {
    let wire = export_text(MODEL).unwrap();
    check_targeted_void(&wire, 1);
    let circle = wire.lines().find(|r| r.contains("=IFCCIRCLE(")).unwrap();
    let (circle_id, fields) = circle.split_once('=').unwrap();
    assert!(fields.ends_with(",0.25);"));
    let pose_id = fields.split_once('(').unwrap().1.split(',').next().unwrap();
    let pose = wire
        .lines()
        .find(|r| r.starts_with(&format!("{pose_id}=IFCAXIS2PLACEMENT2D(")))
        .unwrap();
    let (origin, dir) = pose
        .split_once('(')
        .unwrap()
        .1
        .trim_end_matches(");")
        .split_once(',')
        .unwrap();
    assert!(wire.contains(&format!("{origin}=IFCCARTESIANPOINT((-1.5,-2.0));")));
    assert!(wire.contains(&format!("{dir}=IFCDIRECTION((0.0,1.0));")));
    assert!(wire
        .lines()
        .any(|r| r.contains("=IFCARBITRARYPROFILEDEFWITHVOIDS(")
            && r.ends_with(&format!(",({circle_id}));"))));
}

#[test]
fn supports_explicit_disjoint_polygon_and_circular_holes_in_either_order() {
    let (_, mut data) = fixture();
    for reversed in [false, true] {
        let mut keys = ["floor-inner", "slab-round-void"];
        if reversed {
            keys.reverse();
        }
        record(&mut data, "floor-profile")["fields"]["InnerCurves"] =
            json!(keys.map(|key| json!({"ref":key})));
        let wire = export(&data).unwrap();
        check_targeted_void(&wire, 1);
    }
    additional_circle(&mut data, 1.0, -1.0, 0.125);
    let wire = export(&data).unwrap();
    check_targeted_void(&wire, 2);
}

#[test]
fn checks_circle_containment_and_boundary_precision_analytically() {
    let (_, mut data) = fixture();
    for center_x in [-1.75, -1.749999999, -1.875, -2.25] {
        center(&mut data, center_x, -2.0);
        rejects(
            &data,
            &[
                "SweptArea.InnerCurves[0]",
                "within the outer curve",
                "IFC context precision",
            ],
        );
    }
    center(&mut data, -1.749999, -2.0);
    check_targeted_void(&export(&data).unwrap(), 1);
}

#[test]
fn refuses_touching_crossing_or_nested_inner_regions_regardless_of_order() {
    let (_, model) = fixture();
    for (x, y, radius) in [
        (-1.0, -2.0, 0.25),
        (-1.125, -2.0, 0.25),
        (-1.5, -2.0, 0.125),
    ] {
        let mut data = model.clone();
        additional_circle(&mut data, x, y, radius);
        rejects(
            &data,
            &[
                "SweptArea.InnerCurves[1]",
                "inner curves must not cross",
                "enclose",
            ],
        );
    }
    for (x, y, radius) in [
        (1.5625, -4.75, 0.25),
        (2.0, -4.75, 0.125),
        (1.5, -4.75, 0.75),
    ] {
        for reversed in [false, true] {
            let mut data = model.clone();
            center(&mut data, x, y);
            record(&mut data, "slab-round-void")["fields"]["Radius"] = json!(radius);
            let mut keys = ["floor-inner", "slab-round-void"];
            if reversed {
                keys.reverse();
            }
            record(&mut data, "floor-profile")["fields"]["InnerCurves"] =
                json!(keys.map(|key| json!({"ref":key})));
            rejects(
                &data,
                &[
                    "SweptArea.InnerCurves[1]",
                    "inner curves must not cross",
                    "enclose",
                ],
            );
        }
    }
}

#[test]
fn preserves_omitted_2d_orientation_and_rejects_nonrepresentable_roles() {
    let (_, mut data) = fixture();
    record(&mut data, "slab-round-placement")["fields"]["RefDirection"] = Value::Null;
    let wire = export(&data).unwrap();
    check_targeted_void(&wire, 1);
    let circle = wire.lines().find(|r| r.contains("=IFCCIRCLE(")).unwrap();
    let pose = circle.split_once('(').unwrap().1.split(',').next().unwrap();
    assert!(wire
        .lines()
        .any(|r| r.starts_with(&format!("{pose}=IFCAXIS2PLACEMENT2D(")) && r.ends_with(",$);")));
    let original = data.clone();
    for value in [0.0, -0.5] {
        record(&mut data, "slab-round-void")["fields"]["Radius"] = json!(value);
        rejects(
            &data,
            &[
                "SweptArea.InnerCurves[0].Radius",
                "IfcPositiveLengthMeasure",
            ],
        );
    }
    data = original;
    let pose = record(&mut data, "slab-round-placement");
    pose["entity"] = json!("IfcAxis2Placement3D");
    pose["fields"]
        .as_object_mut()
        .unwrap()
        .remove("RefDirection");
    record(&mut data, "slab-round-origin")["fields"]["Coordinates"] = json!([-1.5, -2.0, 0.0]);
    rejects(
        &data,
        &[
            "SweptArea.InnerCurves[0].Position",
            "expected authored IfcAxis2Placement2D",
        ],
    );
}

#[test]
fn scoped_decimal_guard_does_not_change_raw_resource_export() {
    for (token, changed, field) in [
        (
            "\"Radius\":0.25",
            "\"Radius\":0.2500000000000000000001",
            ".Radius",
        ),
        (
            "[-1.5,-2]",
            "[-1.5000000000000000000001,-2]",
            ".Coordinates[0]",
        ),
        (
            "\"DirectionRatios\":[0,1]",
            "\"DirectionRatios\":[0,1.0000000000000000001]",
            ".DirectionRatios[1]",
        ),
    ] {
        let variant = MODEL.replace(token, changed);
        assert_ne!(variant, MODEL);
        let error = export_text(&variant).unwrap_err();
        assert!(
            error.contains(field)
                && error.contains("authored decimal cannot be written without changing its value"),
            "{error}"
        );
        let raw = variant.replace(",\"reference_swept_solid\":{\"ref\":\"floor-sweep\"}", "");
        let wire = export_text(&raw).unwrap();
        assert!(wire.contains("=IFCCIRCLE("));
        assert_eq!(wire.matches("'Reference','SweptSolid'").count(), 1);
    }
}
