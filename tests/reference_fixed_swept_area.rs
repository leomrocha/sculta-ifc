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
    wrong_profile["ifc_records"][1] = json!({
        "entity":"IfcCircleProfileDef", "key":"section",
        "fields":{"ProfileType":"AREA","Position":{"ref":"profile-frame"},"Radius":8.25}
    });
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

fn circular_metadata() -> Value {
    let mut m = metadata();
    m["ifc_records"][1] = json!({
        "entity":"IfcCircleHollowProfileDef", "key":"section",
        "fields":{
            "ProfileType":"AREA", "ProfileName":"Authored hollow circle",
            "Position":{"ref":"profile-frame"}, "Radius":8.25, "WallThickness":1.125
        }
    });
    m
}

fn step_fields<'a>(wire: &'a str, marker: &str) -> (&'a str, Vec<&'a str>) {
    let mut lines = wire.lines().filter_map(|line| line.split_once(marker));
    let (id, fields) = lines.next().unwrap_or_else(|| panic!("missing {marker}"));
    assert!(lines.next().is_none(), "duplicated {marker}");
    (id, fields.trim_end_matches(");").split(',').collect())
}

fn circle_profile(wire: &str) -> (&str, Vec<&str>) {
    step_fields(wire, "=IFCCIRCLEHOLLOWPROFILEDEF(")
}

fn fixed_solid(wire: &str) -> (&str, Vec<&str>) {
    step_fields(wire, "=IFCFIXEDREFERENCESWEPTAREASOLID(")
}

fn with_circular_dimension(input: &str, field: &str, before: &str, after: &str) -> String {
    let from = format!("\"{field}\":{before}");
    assert_eq!(input.matches(&from).count(), 1, "{from}");
    input.replacen(&from, &format!("\"{field}\":{after}"), 1)
}

#[test]
fn circular_fixed_attachment_keeps_exact_profile_solid_frames_and_directrix() {
    let file = export(&source(&circular_metadata())).unwrap();
    let (ring, fields) = circle_profile(&file);
    assert_eq!(&fields[..2], [".AREA.", "'Authored hollow circle'"]);
    assert_eq!(&fields[3..], ["8.25", "1.125"]);
    let p2 = step_fields(&file, "=IFCCARTESIANPOINT((1.25,-2.0));").0;
    let x2 = step_fields(&file, "=IFCDIRECTION((0.0,1.0));").0;
    let profile_frame = step_fields(&file, &format!("=IFCAXIS2PLACEMENT2D({p2},{x2});")).0;
    assert_eq!(fields[2], profile_frame);

    let (solid, args) = fixed_solid(&file);
    let p3 = step_fields(&file, "=IFCCARTESIANPOINT((2.0,-3.0,4.0));").0;
    let z3 = step_fields(&file, "=IFCDIRECTION((0.0,0.0,4.0));").0;
    let x3 = step_fields(&file, "=IFCDIRECTION((7.0,0.0,0.0));").0;
    let solid_frame = step_fields(&file, &format!("=IFCAXIS2PLACEMENT3D({p3},{z3},{x3});")).0;
    let normal = step_fields(&file, "=IFCDIRECTION((0.0,0.0,2.0));").0;
    assert_eq!(&args[..2], [ring, solid_frame]);
    assert_eq!(&args[3..], ["$", "$", normal]);
    assert!(file.lines().any(|line| {
        line.starts_with(&format!("{}=IFCINDEXEDPOLYCURVE(", args[2]))
            && line.contains("IFCARCINDEX((3,1,2))")
    }));
    assert!(file.contains("'middle','end','start','unused'"));
    assert_eq!(file.matches("'Body','Tessellation'").count(), 1);
    assert_eq!(file.matches("'Axis','Curve3D'").count(), 1);
    assert_eq!(file.matches(&format!(",'Reference','AdvancedSweptSolid',({solid}));")).count(), 1);
    assert!(!file.contains(".PLANEANGLEUNIT."));
}

#[test]
fn circular_fixed_keeps_absence_and_null_distinct_from_an_attachment() {
    for use_null in [false, true] {
        let mut m = circular_metadata();
        for index in [0, 1] {
            let frame = m["ifc_records"][index]["fields"].as_object_mut().unwrap();
            if use_null {
                frame.insert("Position".into(), Value::Null);
            } else {
                frame.remove("Position");
            }
        }
        let file = export(&source(&m)).unwrap();
        assert_eq!(circle_profile(&file).1[2], "$");
        assert_eq!(fixed_solid(&file).1[1], "$");
        assert!(file.contains("'Reference','AdvancedSweptSolid'"));

        if use_null {
            m["objects"][0]["reference_swept_solid"] = Value::Null;
        } else {
            m["objects"][0]
                .as_object_mut()
                .unwrap()
                .remove("reference_swept_solid");
        }
        let raw = export(&source(&m)).unwrap();
        assert_eq!(circle_profile(&raw).1[2], "$");
        assert_eq!(fixed_solid(&raw).1[1], "$");
        assert!(!raw.contains("'Reference','AdvancedSweptSolid'"));
        assert!(!raw.contains(".PLANEANGLEUNIT."));
    }
}

#[test]
fn circular_fixed_checks_written_positive_dimensions_and_strict_wr1() {
    let fixture = source(&circular_metadata());
    let below = with_circular_dimension(&fixture, "WallThickness", "1.125", "8.249999999999998");
    let file = export(&below).unwrap();
    assert_eq!(&circle_profile(&file).1[3..], ["8.25", "8.249999999999998"]);
    for wall in ["8.25", "8.250000000000002"] {
        let input = with_circular_dimension(&fixture, "WallThickness", "1.125", wall);
        let error = export(&input).unwrap_err();
        assert!(error.contains("IfcCircleHollowProfileDef.WR1"), "{wall}: {error}");
    }
    for (field, before, invalid) in [("WallThickness", "1.125", "0"),
                                     ("WallThickness", "1.125", "-0.5"),
                                     ("Radius", "8.25", "0")] {
        let error = export(&with_circular_dimension(&fixture, field, before, invalid)).unwrap_err();
        assert!(error.contains(field) && error.contains("IfcPositiveLengthMeasure"), "{error}");
    }
    let mut profile = circular_metadata();
    profile["ifc_records"][1]["fields"]["ProfileType"] = json!("CURVE");
    let error = export(&source(&profile)).unwrap_err();
    assert!(error.contains("IfcSweptAreaSolid.SweptAreaType"), "{error}");

    // WR1 is part of the selected native attachment, not a new raw policy.
    profile = circular_metadata();
    profile["objects"][0]["reference_swept_solid"] = Value::Null;
    profile["ifc_records"][1]["fields"]["WallThickness"] = json!(8.25);
    let raw = export(&source(&profile)).unwrap();
    assert_eq!(&circle_profile(&raw).1[3..], ["8.25", "8.25"]);
    assert!(!raw.contains("'Reference','AdvancedSweptSolid'"));
}

#[test]
fn circular_fixed_checks_exact_recovery_and_both_profile_and_solid_source_frames() {
    let fixture = source(&circular_metadata());
    // Pure numeric transport controls: these dimensions do not assert a rendered bend.
    let r = with_circular_dimension(&fixture, "Radius", "8.25", "9007199254740993e0");
    assert_eq!(circle_profile(&export(&r).unwrap()).1[3], "9007199254740993.0");
    let wall = with_circular_dimension(
        &fixture, "WallThickness", "1.125", "239999999999999960000000000000e-30",
    );
    assert_eq!(circle_profile(&export(&wall).unwrap()).1[4], "0.23999999999999996");

    for (before, changed, field) in [
        ("\"Radius\":8.25", "\"Radius\":8.25000000000000000001", ".Radius"),
        ("\"WallThickness\":1.125", "\"WallThickness\":1e-400", ".WallThickness"),
        ("\"WallThickness\":1.125", "\"WallThickness\":8.2499999999999999999", ".WallThickness"),
        ("[1.25,-2.0]", "[1.25,-2.00000000000000000001]", ".Coordinates[1]"),
        ("[0,1]", "[0,1.00000000000000000001]", ".DirectionRatios[1]"),
        ("[2,-3,4]", "[2,-3,4.00000000000000000001]", ".Coordinates[2]"),
        ("[7,0,0]", "[7.00000000000000000001,0,0]", ".DirectionRatios[0]"),
    ] {
        assert_eq!(fixture.matches(before).count(), 1, "{before}");
        let error = export(&fixture.replacen(before, changed, 1)).unwrap_err();
        assert!(error.contains(field) && error.contains("authored decimal"), "{error}");
    }
}

#[test]
fn circular_fixed_keeps_authored_system_members_ports_and_type_binding() {
    let mut m = circular_metadata();
    let downstream = "1q00000000000000000002";
    let first = "1q00000000000000000011";
    let second = "1q00000000000000000012";
    let owners = m["objects"].as_array_mut().unwrap();
    owners[0]["ifc_class"] = json!("IfcPipeFitting");
    owners[0].as_object_mut().unwrap().remove("predefined_type");
    owners.extend([
        json!({"id":downstream,"ifc_class":"IfcPipeSegment","name":"Authored downstream pipe"}),
        json!({"id":first,"ifc_class":"IfcDistributionPort","predefined_type":"PIPE",
               "port_system_type":"DOMESTICCOLDWATER","port_flow_direction":"SOURCE",
               "placement":{"origin":[78,35,-4]}}),
        json!({"id":second,"ifc_class":"IfcDistributionPort","predefined_type":"PIPE",
               "port_system_type":"DOMESTICCOLDWATER","port_flow_direction":"SINK",
               "placement":{"origin":[79,35,-4]}}),
    ]);
    m["relationships"] = json!([
        {"kind":"nests","id":"1q00000000000000000021","relating_id":DUCT,"related_ids":[first]},
        {"kind":"nests","id":"1q00000000000000000022","relating_id":downstream,"related_ids":[second]}
    ]);
    m["port_connections"] = json!([
        {"id":"1q00000000000000000031","relating_port_id":first,"related_port_id":second}
    ]);
    m["systems"] = json!([
        {"id":"1q00000000000000000041","name":"Authored domestic water branch","predefined_type":"DOMESTICCOLDWATER",
         "member_ids":[downstream,DUCT],"assignment_id":"1q00000000000000000042"}
    ]);
    m["types"] = json!([
        {"id":"1q00000000000000000051","ifc_class":"IfcPipeFittingType","name":"Authored pipe bend type",
         "predefined_type":"BEND","occurrence_ids":[DUCT],"relationship_id":"1q00000000000000000052"}
    ]);
    for attached in [true, false] {
        if !attached {
            m["objects"][0]["reference_swept_solid"] = Value::Null;
        }
        let wire = export(&source(&m)).unwrap();
        let (owner, _) = step_fields(&wire, "=IFCPIPEFITTING(");
        let (type_id, _) = step_fields(&wire, "=IFCPIPEFITTINGTYPE(");
        let (_, binding) = step_fields(&wire, "=IFCRELDEFINESBYTYPE(");
        let typed_members = format!("({owner})");
        assert!(binding.contains(&typed_members.as_str()) && binding.last() == Some(&type_id));
        let (_, connection) = step_fields(&wire, "=IFCRELCONNECTSPORTS(");
        for (port, authored) in [(connection[4], first), (connection[5], second)] {
            let line = wire.lines().find(|line| line.starts_with(&format!("{port}=IFCDISTRIBUTIONPORT("))).unwrap();
            assert!(line.contains(authored) && line.contains(".DOMESTICCOLDWATER."), "{line}");
        }
        assert_eq!(wire.matches("=IFCDISTRIBUTIONPORT(").count(), 2);
        assert_eq!(wire.matches("=IFCRELNESTS(").count(), 2);
        assert_eq!(wire.matches("=IFCRELASSIGNSTOGROUP(").count(), 1);
        assert!(wire.contains("1q00000000000000000042"));
        assert!(wire.contains("'Body','Tessellation'") && wire.contains("'Axis','Curve3D'"));
        assert_eq!(wire.contains("'Reference','AdvancedSweptSolid'"), attached);
    }
}

fn surface_sweep_metadata() -> Value {
    let mut m = hollow_metadata();
    m["ifc_records"][0]["entity"] = json!("IfcSurfaceCurveSweptAreaSolid");
    let sweep = m["ifc_records"][0]["fields"].as_object_mut().unwrap();
    sweep.remove("FixedReference");
    sweep.insert("ReferenceSurface".into(), json!({"ref":"authored-reference-plane"}));
    m["ifc_records"].as_array_mut().unwrap().extend([
        json!({"entity":"IfcPlane","key":"authored-reference-plane",
               "fields":{"Position":{"ref":"reference-plane-frame"}}}),
        json!({"entity":"IfcAxis2Placement3D","key":"reference-plane-frame",
               "fields":{"Location":{"ref":"reference-plane-origin"},
                         "Axis":{"ref":"reference-plane-normal"},
                         "RefDirection":{"ref":"reference-plane-x"}}}),
        json!({"entity":"IfcCartesianPoint","key":"reference-plane-origin",
               "fields":{"Coordinates":[13,-11,9]}}),
        json!({"entity":"IfcDirection","key":"reference-plane-normal",
               "fields":{"DirectionRatios":[0,0,-2]}}),
        json!({"entity":"IfcDirection","key":"reference-plane-x",
               "fields":{"DirectionRatios":[3,0,0]}}),
    ]);
    m
}

fn surface_fields<'a>(input: &'a mut Value, key: &str) -> &'a mut Value {
    &mut input["ifc_records"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["key"] == key)
        .unwrap_or_else(|| panic!("missing {key}"))["fields"]
}

fn step_entity_at<'a>(wire: &'a str, id: &str, name: &str) -> &'a str {
    let prefix = format!("{id}={name}(");
    wire.lines()
        .find_map(|line| line.strip_prefix(&prefix))
        .unwrap_or_else(|| panic!("missing {prefix}"))
        .strip_suffix(");")
        .expect("terminated STEP record")
}

#[test]
fn attaches_the_authored_surface_and_active_arc_in_separate_frames() {
    let wire = export(&source(&surface_sweep_metadata())).unwrap();
    let (solid, args) = step_fields(&wire, "=IFCSURFACECURVESWEPTAREASOLID(");
    let (plane, plane_args) = step_fields(&wire, "=IFCPLANE(");
    let (section, section_args) = hollow_record(&wire);
    assert_eq!(args[0], section);
    assert_eq!(&args[3..], ["$", "$", plane]);
    assert_eq!(&section_args[3..], ["14.5", "6.25", "1.125", "0.375", "1.5"]);
    assert_eq!(plane_args.len(), 1);
    let plane_pose = step_entity_at(&wire, plane_args[0], "IFCAXIS2PLACEMENT3D");
    let frame = plane_pose.split(',').collect::<Vec<_>>();
    assert_eq!(step_entity_at(&wire, frame[0], "IFCCARTESIANPOINT"), "(13.0,-11.0,9.0)");
    assert_eq!(step_entity_at(&wire, frame[1], "IFCDIRECTION"), "(0.0,0.0,-2.0)");
    assert_eq!(step_entity_at(&wire, frame[2], "IFCDIRECTION"), "(3.0,0.0,0.0)");
    assert_ne!(args[1], plane_args[0]);
    let solid_pose = step_entity_at(&wire, args[1], "IFCAXIS2PLACEMENT3D");
    let solid_origin = solid_pose.split(',').next().unwrap();
    assert_eq!(step_entity_at(&wire, solid_origin, "IFCCARTESIANPOINT"), "(2.0,-3.0,4.0)");
    let arc = step_entity_at(&wire, args[2], "IFCINDEXEDPOLYCURVE");
    assert!(arc.contains("IFCARCINDEX((3,1,2))"));
    let point_list = arc.split(',').next().unwrap();
    let original_points = step_entity_at(&wire, point_list, "IFCCARTESIANPOINTLIST3D");
    assert!(original_points.contains("(700.0,0.0,99.0)"));
    assert!(original_points.contains("'middle','end','start','unused'"));
    assert_eq!(wire.matches(&format!(",'Reference','AdvancedSweptSolid',({solid}));")).count(), 1);
    assert_eq!(wire.matches("'Body','Tessellation'").count(), 1);
    assert_eq!(wire.matches("'Axis','Curve3D'").count(), 1);
    assert!(!wire.contains(".PLANEANGLEUNIT."));
    assert!(!wire.contains("=IFCFIXEDREFERENCESWEPTAREASOLID("));
}

#[test]
fn surface_sweep_keeps_signed_principal_plane_directions_and_unset_frame_axes() {
    let origin = [13, -11, 9];
    let points = [[32,24,9],[0,40,9],[40,0,9],[700,0,99]];
    for (perm, normal_sign) in [([0,1,2], 2), ([2,0,1], -2), ([1,2,0], -2)] {
        let reorder = |v: [i32; 3]| perm.map(|idx| v[idx]);
        let mut m = surface_sweep_metadata();
        for (alias, field, value) in [
            ("reference-plane-origin", "Coordinates", json!(reorder(origin))),
            ("reference-plane-normal", "DirectionRatios", json!(reorder([0,0,normal_sign]))),
            ("reference-plane-x", "DirectionRatios", json!(reorder([3,0,0]))),
            ("arc-points", "CoordList", json!(points.map(reorder))),
        ] {
            surface_fields(&mut m, alias)[field] = value;
        }
        let wire = export(&source(&m)).unwrap();
        let (_, args) = step_fields(&wire, "=IFCPLANE(");
        let pose = step_entity_at(&wire, args[0], "IFCAXIS2PLACEMENT3D");
        let axis = pose.split(',').nth(1).unwrap();
        let [x,y,z] = reorder([0,0,normal_sign]);
        assert_eq!(step_entity_at(&wire, axis, "IFCDIRECTION"), format!("({x}.0,{y}.0,{z}.0)"));
        assert!(wire.contains("'Reference','AdvancedSweptSolid'"));
    }

    for explicit_null in [false,true] {
        let mut m = surface_sweep_metadata();
        let frame = surface_fields(&mut m, "reference-plane-frame").as_object_mut().unwrap();
        for field in ["Axis","RefDirection"] {
            if explicit_null {
                frame.insert(field.into(), Value::Null);
            } else {
                frame.remove(field);
            }
        }
        surface_fields(&mut m, "sweep")["Position"] = Value::Null;
        let wire = export(&source(&m)).unwrap();
        let (_, args) = step_fields(&wire, "=IFCPLANE(");
        assert!(step_entity_at(&wire, args[0], "IFCAXIS2PLACEMENT3D").ends_with(",$,$"));
        assert_eq!(step_fields(&wire, "=IFCSURFACECURVESWEPTAREASOLID(").1[1], "$");
        assert!(wire.contains("'Reference','AdvancedSweptSolid'"));
    }
}

#[test]
fn surface_sweep_checks_plane_incidence_and_keeps_raw_unbound_graph() {
    for (key, field, value) in [
        ("reference-plane-origin", "Coordinates", json!([13,-11,9.125])),
        ("arc-points", "CoordList", json!([[32,24,9.125],[0,40,9],[40,0,9],[700,0,99]])),
    ] {
        let mut m = surface_sweep_metadata();
        surface_fields(&mut m, key)[field] = value;
        let error = export(&source(&m)).unwrap_err();
        let words = error.to_ascii_lowercase();
        assert!(words.contains("reference_swept_solid") && words.contains("plane"), "{error}");

        for use_null in [true, false] {
            if use_null {
                m["objects"][0]["reference_swept_solid"] = Value::Null;
            } else {
                m["objects"][0].as_object_mut().unwrap().remove("reference_swept_solid");
            }
            let wire = export(&source(&m)).unwrap();
            assert!(wire.contains("=IFCSURFACECURVESWEPTAREASOLID("));
            assert!(wire.contains("=IFCPLANE(") && wire.contains("9.125"));
            assert!(!wire.contains("'Reference','AdvancedSweptSolid'"));
        }
    }
}

#[test]
fn surface_sweep_keeps_unrelated_selects_and_trim_outside_its_native_scope() {
    let mut other_surface = surface_sweep_metadata();
    let row = other_surface["ifc_records"].as_array_mut().unwrap()
        .iter_mut().find(|r| r["key"] == "authored-reference-plane").unwrap();
    row["entity"] = json!("IfcCylindricalSurface");
    row["fields"]["Radius"] = json!(40);
    let error = export(&source(&other_surface)).unwrap_err();
    assert!(error.contains("ReferenceSurface") && error.contains("IfcPlane"), "{error}");

    let mut other_profile = surface_sweep_metadata();
    other_profile["ifc_records"][1] = metadata()["ifc_records"][1].clone();
    let error = export(&source(&other_profile)).unwrap_err();
    assert!(error.contains("SweptArea") && error.contains("IfcRectangleHollowProfileDef"), "{error}");

    for (key, field, value, text) in [
        ("reference-plane-frame", "Axis", Value::Null, "AxisAndRefDirProvision"),
        ("sweep", "StartParam", json!({"as":"IfcParameterValue","value":0}), "StartParam"),
        ("section", "WallThickness", json!(3.125), "ValidWallThickness"),
    ] {
        let mut m = surface_sweep_metadata();
        surface_fields(&mut m, key)[field] = value;
        let error = export(&source(&m)).unwrap_err();
        assert!(error.contains(text), "{text}: {error}");
    }

    let mut oblique = surface_sweep_metadata();
    surface_fields(&mut oblique, "reference-plane-normal")["DirectionRatios"] = json!([1,1,-2]);
    let error = export(&source(&oblique)).unwrap_err();
    assert!(error.contains("ReferenceSurface") && error.to_ascii_lowercase().contains("coordinate"), "{error}");
}

#[test]
fn surface_sweep_preserves_exact_profile_numbers_and_rejects_lost_frame_digits() {
    let fixture = source(&surface_sweep_metadata());
    let recover = with_circular_dimension(
        &fixture, "WallThickness", "1.125", "239999999999999960000000000000e-30",
    );
    let wire = export(&recover).unwrap();
    assert_eq!(hollow_record(&wire).1[5], "0.23999999999999996");

    for (literal, changed, field) in [
        ("[13,-11,9]", "[13,-11,9.00000000000000000001]", ".Coordinates[2]"),
        ("[0,0,-2]", "[0,0,-2.00000000000000000001]", ".DirectionRatios[2]"),
        ("[3,0,0]", "[3.00000000000000000001,0,0]", ".DirectionRatios[0]"),
        ("[32,24,9]", "[32,24,9.00000000000000000001]", ".CoordList[0][2]"),
        ("[1.25,-2.0]", "[1.25,-2.00000000000000000001]", ".Coordinates[1]"),
        ("[2,-3,4]", "[2,-3,4.00000000000000000001]", ".Coordinates[2]"),
        ("\"WallThickness\":1.125", "\"WallThickness\":1.12500000000000000001", ".WallThickness"),
    ] {
        assert_eq!(fixture.matches(literal).count(), 1, "{literal}");
        let error = export(&fixture.replacen(literal, changed, 1)).unwrap_err();
        assert!(error.contains(field) && error.contains("authored decimal"), "{error}");
    }
}

fn circular_surface_sweep_metadata() -> Value {
    let mut m = surface_sweep_metadata();
    m["ifc_records"][1] = circular_metadata()["ifc_records"][1].clone();
    m["objects"][0]["ifc_class"] = json!("IfcPipeFitting");
    m
}

#[test]
fn circular_surface_sweep_reuses_the_authored_plane_arc_and_pipe_section() {
    let wire = export(&source(&circular_surface_sweep_metadata())).unwrap();
    let (solid, args) = step_fields(&wire, "=IFCSURFACECURVESWEPTAREASOLID(");
    let (plane, plane_args) = step_fields(&wire, "=IFCPLANE(");
    let (ring, fields) = circle_profile(&wire);
    assert_eq!(&fields[..2], [".AREA.", "'Authored hollow circle'"]);
    assert_eq!(&fields[3..], ["8.25", "1.125"]);
    assert_eq!(args[0], ring);
    assert_eq!(&args[3..], ["$", "$", plane]);

    let profile = step_entity_at(&wire, fields[2], "IFCAXIS2PLACEMENT2D");
    let (center, direction) = profile.split_once(',').unwrap();
    assert_eq!(step_entity_at(&wire, center, "IFCCARTESIANPOINT"), "(1.25,-2.0)");
    assert_eq!(step_entity_at(&wire, direction, "IFCDIRECTION"), "(0.0,1.0)");

    assert_ne!(args[1], plane_args[0]);
    let pose = step_entity_at(&wire, plane_args[0], "IFCAXIS2PLACEMENT3D");
    let p = pose.split(',').collect::<Vec<_>>();
    assert_eq!(step_entity_at(&wire, p[0], "IFCCARTESIANPOINT"), "(13.0,-11.0,9.0)");
    assert_eq!(step_entity_at(&wire, p[1], "IFCDIRECTION"), "(0.0,0.0,-2.0)");
    assert_eq!(step_entity_at(&wire, p[2], "IFCDIRECTION"), "(3.0,0.0,0.0)");

    let solid_pose = step_entity_at(&wire, args[1], "IFCAXIS2PLACEMENT3D");
    let location = solid_pose.split(',').next().unwrap();
    assert_eq!(step_entity_at(&wire, location, "IFCCARTESIANPOINT"), "(2.0,-3.0,4.0)");
    let arc = step_entity_at(&wire, args[2], "IFCINDEXEDPOLYCURVE");
    assert!(arc.contains("IFCARCINDEX((3,1,2))"));
    let point_list = step_entity_at(&wire, arc.split(',').next().unwrap(), "IFCCARTESIANPOINTLIST3D");
    assert!(point_list.contains("(700.0,0.0,99.0)"));
    assert!(point_list.contains("'middle','end','start','unused'"));
    assert_eq!(wire.matches(&format!(",'Reference','AdvancedSweptSolid',({solid}));")).count(), 1);
    assert_eq!(wire.matches("'Axis','Curve3D'").count(), 1);
    assert_eq!(wire.matches("'Body','Tessellation'").count(), 1);
    assert!(!wire.contains(".PLANEANGLEUNIT."));
    assert!(!wire.contains("=IFCFIXEDREFERENCESWEPTAREASOLID("));

    // The corresponding existing hollow-rectangle duct and fixed circle remain separate.
    let duct = export(&source(&surface_sweep_metadata())).unwrap();
    assert!(duct.contains("=IFCDUCTFITTING("));
    assert!(duct.contains("=IFCRECTANGLEHOLLOWPROFILEDEF("));
    assert!(duct.contains("=IFCSURFACECURVESWEPTAREASOLID("));
    let fixed = export(&source(&circular_metadata())).unwrap();
    assert!(fixed.contains("=IFCCIRCLEHOLLOWPROFILEDEF("));
    assert!(fixed.contains("=IFCFIXEDREFERENCESWEPTAREASOLID("));
    assert!(!fixed.contains("=IFCSURFACECURVESWEPTAREASOLID("));
}

#[test]
fn circular_surface_sweep_keeps_optional_frames_unset_and_surface_normal_signed() {
    for null in [false, true] {
        let mut m = circular_surface_sweep_metadata();
        for (alias, attrs) in [
            ("reference-plane-frame", &["Axis","RefDirection"][..]),
            ("sweep", &["Position"][..]),
            ("section", &["Position"][..]),
        ] {
            let frame = surface_fields(&mut m, alias).as_object_mut().unwrap();
            for &attr in attrs {
                if null {
                    frame.insert(attr.into(), Value::Null);
                } else {
                    frame.remove(attr);
                }
            }
        }
        let wire = export(&source(&m)).unwrap();
        let (_, plane) = step_fields(&wire, "=IFCPLANE(");
        assert!(step_entity_at(&wire, plane[0], "IFCAXIS2PLACEMENT3D").ends_with(",$,$"));
        assert_eq!(step_fields(&wire, "=IFCSURFACECURVESWEPTAREASOLID(").1[1], "$");
        assert_eq!(circle_profile(&wire).1[2], "$");
        assert!(wire.contains("'Reference','AdvancedSweptSolid'"));
    }

    let mut sign_changed = circular_surface_sweep_metadata();
    surface_fields(&mut sign_changed, "reference-plane-normal")["DirectionRatios"] = json!([0,0,2]);
    let wire = export(&source(&sign_changed)).unwrap();
    let (_, args) = step_fields(&wire, "=IFCPLANE(");
    let pose = step_entity_at(&wire, args[0], "IFCAXIS2PLACEMENT3D");
    assert_eq!(step_entity_at(&wire, pose.split(',').nth(1).unwrap(), "IFCDIRECTION"), "(0.0,0.0,2.0)");
}

#[test]
fn circular_surface_native_checks_wr1_and_preserves_unbound_raw_data() {
    let fixture = source(&circular_surface_sweep_metadata());
    let below = with_circular_dimension(&fixture, "WallThickness", "1.125", "8.249999999999998");
    let wire = export(&below).unwrap();
    assert_eq!(&circle_profile(&wire).1[3..], ["8.25","8.249999999999998"]);
    for wall in ["8.25","8.250000000000002"] {
        let text = with_circular_dimension(&fixture, "WallThickness", "1.125", wall);
        let error = export(&text).unwrap_err();
        assert!(error.contains(".SweptArea.WallThickness") && error.contains("IfcCircleHollowProfileDef.WR1"), "{error}");
    }
    for (field, before, invalid) in [("WallThickness","1.125","0"),("Radius","8.25","-1")] {
        let text = with_circular_dimension(&fixture, field, before, invalid);
        let error = export(&text).unwrap_err();
        assert!(error.contains(field) && error.contains("IfcPositiveLengthMeasure"), "{error}");
    }

    let mut raw = circular_surface_sweep_metadata();
    raw["objects"][0]["reference_swept_solid"] = Value::Null;
    surface_fields(&mut raw, "section")["WallThickness"] = json!(8.25);
    let wire = export(&source(&raw)).unwrap();
    assert_eq!(&circle_profile(&wire).1[3..], ["8.25","8.25"]);
    assert!(wire.contains("=IFCSURFACECURVESWEPTAREASOLID("));
    assert!(!wire.contains("'Reference','AdvancedSweptSolid'"));
}

#[test]
fn circular_surface_native_retains_the_existing_active_plane_and_profile_class_gates() {
    for (key, field, value) in [
        ("reference-plane-origin","Coordinates",json!([13,-11,9.125])),
        ("arc-points","CoordList",json!([[32,24,9.125],[0,40,9],[40,0,9],[700,0,99]])),
    ] {
        let mut m = circular_surface_sweep_metadata();
        surface_fields(&mut m, key)[field] = value;
        let err = export(&source(&m)).unwrap_err();
        assert!(err.contains(".Directrix") && err.contains("ReferenceSurface plane"), "{err}");

        m["objects"][0].as_object_mut().unwrap().remove("reference_swept_solid");
        let raw = export(&source(&m)).unwrap();
        assert!(raw.contains("=IFCSURFACECURVESWEPTAREASOLID(") && raw.contains("9.125"));
        assert!(!raw.contains("'Reference','AdvancedSweptSolid'"));
    }

    let mut other = circular_surface_sweep_metadata();
    other["ifc_records"][1]["entity"] = json!("IfcCircleProfileDef");
    surface_fields(&mut other, "section").as_object_mut().unwrap().remove("WallThickness");
    let err = export(&source(&other)).unwrap_err();
    assert!(err.contains(".SweptArea") && err.contains("IfcCircleProfileDef") &&
            err.contains("IfcCircleHollowProfileDef"), "{err}");
}

#[test]
fn circular_surface_native_recovers_exact_lengths_and_captures_both_placed_graphs() {
    let fixture = source(&circular_surface_sweep_metadata());
    // Wire transport only: do not infer hydraulic geometry from these exact tokens.
    let radius = with_circular_dimension(&fixture, "Radius", "8.25", "9007199254740993e0");
    assert_eq!(circle_profile(&export(&radius).unwrap()).1[3], "9007199254740993.0");
    let wall = with_circular_dimension(
        &fixture, "WallThickness", "1.125", "239999999999999960000000000000e-30",
    );
    assert_eq!(circle_profile(&export(&wall).unwrap()).1[4], "0.23999999999999996");

    for (plain, inexact, key) in [
        ("\"Radius\":8.25", "\"Radius\":8.2500000000000000001", ".Radius"),
        ("\"WallThickness\":1.125", "\"WallThickness\":1e-400", ".WallThickness"),
        ("[13,-11,9]", "[13.00000000000000000001,-11,9]", ".Coordinates[0]"),
        ("[0,0,-2]", "[0,0,-2.00000000000000000001]", ".DirectionRatios[2]"),
        ("[3,0,0]", "[3.00000000000000000001,0,0]", ".DirectionRatios[0]"),
        ("[32,24,9]", "[32,24,9.00000000000000000001]", ".CoordList[0][2]"),
        ("[1.25,-2.0]", "[1.25,-2.00000000000000000001]", ".Coordinates[1]"),
        ("[0,1]", "[0,1.00000000000000000001]", ".DirectionRatios[1]"),
        ("[2,-3,4]", "[2,-3,4.00000000000000000001]", ".Coordinates[2]"),
    ] {
        assert_eq!(fixture.matches(plain).count(), 1, "{plain}");
        let err = export(&fixture.replacen(plain, inexact, 1)).unwrap_err();
        assert!(err.contains(key) && err.contains("authored decimal"), "{err}");
    }
}
