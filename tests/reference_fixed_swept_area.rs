use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const DUCT: &str = "1g00000000000000000001";

fn metadata() -> Value {
    json!({
        "objects":[{"select":{"kind":"part","name":"duct"},
            "id":DUCT,"ifc_class":"IfcDuctFitting","predefined_type":"BEND",
            "placement":{"origin":[70,30,-5],"rotation_deg":90},
            "reference_swept_solid":{"ref":"sweep"}}],
        "curve_representations":[{"element_id":DUCT,"identifier":"Axis",
            "curves":[{"kind":"IfcPolyline","points":[[-1,0,0],[2,0,0]]}]}],
        "ifc_records":[
            {"entity":"IfcFixedReferenceSweptAreaSolid","key":"sweep","fields":{
                "Directrix":{"ref":"arc"},"FixedReference":{"ref":"normal"},
                "SweptArea":{"ref":"section"},"Position":{"ref":"sweep-frame"}}},
            {"entity":"IfcRectangleProfileDef","key":"section","fields":{
                "ProfileType":"AREA","ProfileName":"Source rectangle","XDim":14.5,"YDim":6.25,
                "Position":{"ref":"profile-frame"}}},
            {"entity":"IfcDirection","key":"normal","fields":{"DirectionRatios":[0,0,2]}},
            {"entity":"IfcIndexedPolyCurve","key":"arc","fields":{
                "Points":{"ref":"arc-points"},"SelfIntersect":false,"Segments":[{"as":"IfcArcIndex","value":[3,1,2]}]}},
            {"entity":"IfcCartesianPointList3D","key":"arc-points","fields":{
                "CoordList":[[32,24,9],[0,40,9],[40,0,9],[700,0,99]],"TagList":["middle","end","start","unused"]}},
            {"entity":"IfcAxis2Placement3D","key":"sweep-frame","fields":{
                "Location":{"ref":"sweep-origin"},"Axis":{"ref":"solid-axis"},"RefDirection":{"ref":"solid-reference"}}},
            {"entity":"IfcCartesianPoint","key":"sweep-origin","fields":{"Coordinates":[2,-3,4]}},
            {"entity":"IfcAxis2Placement2D","key":"profile-frame","fields":{
                "Location":{"ref":"profile-origin"},"RefDirection":{"ref":"profile-reference"}}},
            {"entity":"IfcCartesianPoint","key":"profile-origin","fields":{"Coordinates":[1.25,-2.0]}},
            {"entity":"IfcDirection","key":"profile-reference","fields":{"DirectionRatios":[0,1]}},
            {"entity":"IfcDirection","key":"solid-axis","fields":{"DirectionRatios":[0,0,4]}},
            {"entity":"IfcDirection","key":"solid-reference","fields":{"DirectionRatios":[7,0,0]}}
        ]
    })
}

fn source(data: &Value) -> String {
    format!("units(\"mm\")\nduct=box(56,15,12,at=(95,34,8))\n# sculta-ifc:begin v1\n# {data}\n# sculta-ifc:end\n")
}

fn export(text: &str) -> Result<String, String> {
    let model = parse_model_data(text).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, text).map_err(|why| why.to_string())?;
    String::from_utf8(
        export_scene_ifc_with_data(&scene, &model, "reference.ifc")
            .map_err(|why| why.to_string())?,
    )
    .map_err(|why| why.to_string())
}

#[test]
fn attaches_the_original_rectangle_arc_and_frames_separately() {
    let spf = export(&source(&metadata())).unwrap();
    let (solid, _) = spf
        .lines()
        .find_map(|line| line.split_once("=IFCFIXEDREFERENCESWEPTAREASOLID("))
        .unwrap();
    assert!(spf.contains(&format!(",'Reference','AdvancedSweptSolid',({solid}));")));
    assert_eq!(spf.matches("'Body','Tessellation'").count(), 1);
    assert_eq!(spf.matches("'Axis','Curve3D'").count(), 1);
    assert!(spf.contains("IFCARCINDEX((3,1,2))"));
    assert!(spf.contains("'Source rectangle'"));
    assert!(spf.contains("14.5,6.25);"));
    assert!(spf.contains("=IFCCARTESIANPOINT((1.25,-2.0));"));
    assert!(spf.contains("=IFCDIRECTION((0.0,0.0,2.0));"));
    assert!(spf.contains("=IFCDIRECTION((0.0,1.0));"));
}

#[test]
fn accepts_all_three_coordinate_plane_axes_and_omits_unsupplied_positions() {
    for axes in [[0, 1, 2], [2, 0, 1], [1, 2, 0]] {
        let mut m = metadata();
        let base = [[32, 24, 9], [0, 40, 9], [40, 0, 9], [700, 0, 99]];
        let coord = base.map(|p| axes.map(|i| p[i]));
        let ratio = axes.map(|i| if i == 2 { -2 } else { 0 });
        m["ifc_records"][4]["fields"]["CoordList"] = json!(coord);
        m["ifc_records"][2]["fields"]["DirectionRatios"] = json!(ratio);
        m["ifc_records"][0]["fields"]["Position"] = Value::Null;
        m["ifc_records"][0]["fields"]["StartParam"] = Value::Null;
        m["ifc_records"][0]["fields"]["EndParam"] = Value::Null;
        m["ifc_records"][1]["fields"]["Position"] = Value::Null;
        m["ifc_records"][3]["fields"]["SelfIntersect"] = Value::Null;
        let spf = export(&source(&m)).unwrap();
        let args = spf
            .lines()
            .find_map(|line| line.split_once("=IFCFIXEDREFERENCESWEPTAREASOLID("))
            .unwrap()
            .1;
        let parts = args.split(',').collect::<Vec<_>>();
        assert_eq!(parts.len(), 6);
        assert_eq!([parts[1], parts[3], parts[4]], ["$", "$", "$"]);
        assert!(spf.contains("IFCARCINDEX((3,1,2))"));
    }
}

#[test]
fn requires_only_the_supported_explicit_shape_and_preserves_raw_route() {
    let source_for = |key: &str, value: Value| {
        let mut m = metadata();
        *m.pointer_mut(key).unwrap() = value;
        source(&m)
    };
    for (key, value, wanted) in [
        (
            "/ifc_records/0/fields/FixedReference",
            Value::Null,
            ".FixedReference",
        ),
        (
            "/ifc_records/0/fields/Directrix",
            json!({"ref":"normal"}),
            "IfcIndexedPolyCurve",
        ),
        (
            "/ifc_records/1/fields/ProfileType",
            json!("CURVE"),
            "requires AREA",
        ),
        ("/ifc_records/1/fields/XDim", json!(0), ".XDim"),
        (
            "/ifc_records/2/fields/DirectionRatios",
            json!([1, 0, 1]),
            "one coordinate axis",
        ),
        (
            "/ifc_records/2/fields/DirectionRatios",
            json!([1, 0, 0]),
            "perpendicular coordinate plane",
        ),
        (
            "/ifc_records/3/fields/Segments",
            json!([{"as":"IfcLineIndex","value":[3,1,2]}]),
            "exactly one IfcArcIndex",
        ),
        (
            "/ifc_records/3/fields/Segments/0/value",
            json!([3, 3, 2]),
            "coincident or collinear",
        ),
        (
            "/ifc_records/3/fields/Segments/0/value",
            json!([3, 8, 2]),
            "between 1 and 4",
        ),
        (
            "/ifc_records/3/fields/SelfIntersect",
            json!(true),
            "must not self-intersect",
        ),
        (
            "/ifc_records/4/fields/CoordList/0/2",
            json!(10),
            "perpendicular coordinate plane",
        ),
    ] {
        let result = export(&source_for(key, value)).unwrap_err();
        assert!(result.contains(wanted), "{key}: {result}");
    }
    let raw = export(&source_for("/objects/0/reference_swept_solid", Value::Null)).unwrap();
    assert!(raw.contains("=IFCFIXEDREFERENCESWEPTAREASOLID("));
    assert!(!raw.contains("'Reference','AdvancedSweptSolid'"));
}

#[test]
fn refuses_lost_decimals_only_for_native_fixed_reference_input() {
    let source_text = source(&metadata());
    for (literal, changed, field) in [
        ("\"XDim\":14.5", "\"XDim\":14.50000000000000000001", ".XDim"),
        (
            "[32,24,9]",
            "[32,24.00000000000000000001,9]",
            ".CoordList[0][1]",
        ),
        (
            "[0,0,2]",
            "[0,0,2.00000000000000000001]",
            ".DirectionRatios[2]",
        ),
        (
            "[1.25,-2.0]",
            "[1.25,-2.00000000000000000001]",
            ".Coordinates[1]",
        ),
        (
            "[2,-3,4]",
            "[2,-3,4.00000000000000000001]",
            ".Coordinates[2]",
        ),
        ("[0,1]", "[0,1.00000000000000000001]", ".DirectionRatios[1]"),
        (
            "[7,0,0]",
            "[7.00000000000000000001,0,0]",
            ".DirectionRatios[0]",
        ),
    ] {
        assert_eq!(source_text.matches(literal).count(), 1, "{literal}");
        let bad = source_text.replace(literal, changed);
        let error = export(&bad).unwrap_err();
        assert!(
            error.contains(field) && error.contains("authored decimal"),
            "{error}"
        );
    }
}

fn hollow_metadata() -> Value {
    let mut m = metadata();
    m["ifc_records"][1]["entity"] = json!("IfcRectangleHollowProfileDef");
    let profile = m["ifc_records"][1]["fields"].as_object_mut().unwrap();
    profile.insert("ProfileName".into(), json!("Authored hollow rectangle"));
    profile.insert("WallThickness".into(), json!(1.125));
    profile.insert("InnerFilletRadius".into(), json!(0.375));
    profile.insert("OuterFilletRadius".into(), json!(1.5));
    m
}

fn hollow_record(wire: &str) -> (&str, Vec<&str>) {
    let (id, fields) = wire
        .lines()
        .find_map(|line| line.split_once("=IFCRECTANGLEHOLLOWPROFILEDEF("))
        .expect("one hollow profile");
    (id, fields.trim_end_matches(");").split(',').collect())
}

#[test]
fn attaches_the_authored_hollow_profile_without_rebuilding_body_or_directrix() {
    let file = export(&source(&hollow_metadata())).unwrap();
    let (profile, fields) = hollow_record(&file);
    assert_eq!(&fields[..2], [".AREA.", "'Authored hollow rectangle'"]);
    assert!(fields[2].starts_with('#'));
    assert_eq!(&fields[3..], ["14.5", "6.25", "1.125", "0.375", "1.5"]);
    let (sweep, sweep_fields) = file
        .lines()
        .find_map(|line| line.split_once("=IFCFIXEDREFERENCESWEPTAREASOLID("))
        .unwrap();
    assert!(sweep_fields.starts_with(&format!("{profile},#")));
    assert!(file.contains(&format!(",'Reference','AdvancedSweptSolid',({sweep}));")));
    assert!(file.contains("'Body','Tessellation'"));
    assert!(file.contains("'Axis','Curve3D'"));
    assert!(file.contains("IFCARCINDEX((3,1,2))"));
    assert!(file.contains("=IFCDIRECTION((0.0,0.0,2.0));"));
    assert!(file.contains("=IFCCARTESIANPOINT((1.25,-2.0));"));
}

#[test]
fn hollow_profile_keeps_zero_distinct_from_unset_and_uses_existing_frame_omission() {
    let mut m = hollow_metadata();
    m["ifc_records"][0]["fields"]["Position"] = Value::Null;
    let profile = m["ifc_records"][1]["fields"].as_object_mut().unwrap();
    profile.remove("Position");
    profile.insert("InnerFilletRadius".into(), json!(0));
    profile.insert("OuterFilletRadius".into(), Value::Null);
    let file = export(&source(&m)).unwrap();
    let (_, fields) = hollow_record(&file);
    assert_eq!(fields[2], "$");
    assert_eq!(&fields[3..], ["14.5", "6.25", "1.125", "0.0", "$"]);

    m["ifc_records"][1]["fields"]
        .as_object_mut()
        .unwrap()
        .remove("InnerFilletRadius");
    let file = export(&source(&m)).unwrap();
    let (_, fields) = hollow_record(&file);
    assert_eq!(&fields[6..], ["$", "$"]);
    m["objects"][0]["reference_swept_solid"] = Value::Null;
    let raw = export(&source(&m)).unwrap();
    assert!(raw.contains("=IFCFIXEDREFERENCESWEPTAREASOLID("));
    assert!(!raw.contains("'Reference','AdvancedSweptSolid'"));
}

#[test]
fn hollow_profile_respects_only_the_released_independent_wall_and_fillet_limits() {
    let mut edge = hollow_metadata();
    edge["ifc_records"][1]["fields"]["InnerFilletRadius"] = json!(2.0);
    edge["ifc_records"][1]["fields"]["OuterFilletRadius"] = json!(3.125);
    let file = export(&source(&edge)).unwrap();
    assert_eq!(&hollow_record(&file).1[6..], ["2.0", "3.125"]);

    for (field, value, why) in [
        ("WallThickness", json!(3.125), "ValidWallThickness"),
        ("InnerFilletRadius", json!(2.00001), "ValidInnerRadius"),
        ("OuterFilletRadius", json!(3.12501), "ValidOuterRadius"),
        ("InnerFilletRadius", json!(-0.25), ".InnerFilletRadius"),
        ("ProfileType", json!("CURVE"), "requires AREA"),
    ] {
        let mut m = hollow_metadata();
        m["ifc_records"][1]["fields"][field] = value;
        let error = export(&source(&m)).unwrap_err();
        assert!(error.contains(why), "{field}: {error}");
    }
}

#[test]
fn hollow_profile_checks_the_same_fixed_arc_contract_and_does_not_widen_taper() {
    let mut planar = hollow_metadata();
    planar["ifc_records"][2]["fields"]["DirectionRatios"] = json!([1, 0, 0]);
    let error = export(&source(&planar)).unwrap_err();
    assert!(error.contains("perpendicular coordinate plane"), "{error}");
    let mut wrong_profile = hollow_metadata();
    wrong_profile["ifc_records"][1]["entity"] = json!("IfcCircleHollowProfileDef");
    let error = export(&source(&wrong_profile)).unwrap_err();
    assert!(
        error.contains("SweptArea") && error.contains("expected authored IfcRectangleProfileDef"),
        "{error}"
    );
    let mut taper = hollow_metadata();
    taper["ifc_records"][0]["entity"] = json!("IfcExtrudedAreaSolidTapered");
    taper["ifc_records"][0]["fields"] = json!({
        "SweptArea":{"ref":"section"},
        "EndSweptArea":{"ref":"section"},
        "ExtrudedDirection":{"ref":"normal"},
        "Depth":20
    });
    let error = export(&source(&taper)).unwrap_err();
    assert!(
        error.contains("SweptArea") && error.contains("expected authored IfcRectangleProfileDef"),
        "{error}"
    );
}

#[test]
fn hollow_fixed_reference_reuses_scoped_exact_profile_decimal_handling() {
    let fixture = source(&hollow_metadata());
    let exact = fixture.replace("\"XDim\":14.5", "\"XDim\":9007199254740993e0");
    assert_ne!(exact, fixture);
    let wire = export(&exact).unwrap();
    assert_eq!(hollow_record(&wire).1[3], "9007199254740993.0");
    let recovered = fixture.replace(
        "\"WallThickness\":1.125",
        "\"WallThickness\":239999999999999960000000000000e-30",
    );
    assert_ne!(recovered, fixture);
    assert_eq!(
        hollow_record(&export(&recovered).unwrap()).1[5],
        "0.23999999999999996"
    );

    for (field, token) in [
        ("WallThickness", "1.12500000000000000001"),
        ("InnerFilletRadius", "1e-400"),
        ("OuterFilletRadius", "1.50000000000000000001"),
    ] {
        let before = match field {
            "WallThickness" => "1.125",
            "InnerFilletRadius" => "0.375",
            _ => "1.5",
        };
        let changed = fixture.replace(
            &format!("\"{field}\":{before}"),
            &format!("\"{field}\":{token}"),
        );
        assert_ne!(changed, fixture);
        let error = export(&changed).unwrap_err();
        assert!(
            error.contains(field) && error.contains("authored decimal"),
            "{error}"
        );
    }
}
