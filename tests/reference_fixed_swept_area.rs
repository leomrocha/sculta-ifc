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
