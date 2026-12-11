use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const PATH: &str = "reference_swept_solid";

fn source() -> (&'static str, Value) {
    let source = include_str!("fixtures/rectangular-taper/portico.sculta");
    let (geometry, annotation) = source.split_once("# sculta-ifc:begin v1\n").unwrap();
    let json = annotation
        .lines()
        .take_while(|line| *line != "# sculta-ifc:end")
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    (geometry, serde_json::from_str(&json).unwrap())
}

fn output(data: Value) -> Result<String, String> {
    let (geometry, _) = source();
    let source = format!("{geometry}# sculta-ifc:begin v1\n# {data}\n# sculta-ifc:end\n");
    let data = parse_model_data(&source).map_err(|error| error.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|error| error.to_string())?;
    String::from_utf8(
        export_scene_ifc_with_data(&scene, &data, "rectangular-taper.ifc")
            .map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())
}

fn shape_line<'a>(spf: &'a str, kind: &str) -> &'a str {
    let find = format!(",'Reference','{kind}',");
    spf.lines().find(|line| line.contains(&find)).unwrap()
}

fn typed_record<'a>(spf: &'a str, token: &str) -> (&'a str, &'a str) {
    spf.lines()
        .find_map(|line| line.split_once(token))
        .unwrap_or_else(|| panic!("missing {token}"))
}

#[test]
fn adds_one_advanced_reference_to_the_already_modelled_column() {
    let (_, meta) = source();
    let spf = output(meta).unwrap();
    let (solid, fields) = typed_record(&spf, "=IFCEXTRUDEDAREASOLIDTAPERED(");
    let (start, _) = typed_record(&spf, "=IFCRECTANGLEPROFILEDEF(.AREA.,'Start rectangle',");
    let (end, _) = typed_record(&spf, "=IFCRECTANGLEPROFILEDEF(.AREA.,'End rectangle',");
    let reference = fields.trim_end_matches(");").split(',').collect::<Vec<_>>();
    assert_eq!(reference[0], start);
    assert_eq!(reference[3], "3.0");
    assert_eq!(reference[4], end);
    assert!(spf.contains(&format!("{}=IFCDIRECTION((0.0,0.0,1.0));", reference[2])));
    assert!(shape_line(&spf, "AdvancedSweptSolid").ends_with(&format!("({solid}));")));
    assert!(!spf.contains(",'Reference','SweptSolid',"));
    assert_eq!(spf.matches(",'Body','Tessellation',").count(), 2);
    assert_eq!(spf.matches("=IFCCOLUMN(").count(), 1);
    assert_eq!(spf.matches("=IFCBEAM(").count(), 1);
    assert_eq!(
        spf.matches("=IFCRELCONTAINEDINSPATIALSTRUCTURE(").count(),
        1
    );
}

#[test]
fn retains_raw_unattached_taper_and_the_prior_straight_role() {
    let (_, mut meta) = source();
    meta["objects"][2].as_object_mut().unwrap().remove(PATH);
    let spf = output(meta.clone()).unwrap();
    assert!(spf.contains("=IFCEXTRUDEDAREASOLIDTAPERED("));
    assert!(!spf.contains(",'Reference','AdvancedSweptSolid',"));

    meta["objects"][2][PATH] = json!({"ref":"portico-taper"});
    meta["ifc_records"][0]["entity"] = json!("IfcExtrudedAreaSolid");
    meta["ifc_records"][0]["fields"]
        .as_object_mut()
        .unwrap()
        .remove("EndSweptArea");
    let straight = output(meta).unwrap();
    let (sweep, _) = typed_record(&straight, "=IFCEXTRUDEDAREASOLID(");
    assert!(shape_line(&straight, "SweptSolid").ends_with(&format!("({sweep}));")));
    assert!(!straight.contains(",'Reference','AdvancedSweptSolid',"));
}

#[test]
fn writes_explicit_optional_end_frame_and_does_not_normalize_direction_ratios() {
    let (_, mut meta) = source();
    meta["ifc_records"][3]["fields"]["DirectionRatios"] = json!([0, 0, 2]);
    meta["ifc_records"][2]["fields"]["Position"] = json!({"ref":"end-frame"});
    meta["ifc_records"].as_array_mut().unwrap().extend([
        json!({"key":"end-origin","entity":"IfcCartesianPoint","fields":{"Coordinates":[0.125,-0.25]}}),
        json!({"key":"end-frame","entity":"IfcAxis2Placement2D","fields":{"Location":{"ref":"end-origin"}}}),
    ]);
    let spf = output(meta).unwrap();
    let (direction, _) = typed_record(&spf, "=IFCDIRECTION((0.0,0.0,2.0));");
    let (point, _) = typed_record(&spf, "=IFCCARTESIANPOINT((0.125,-0.25));");
    let (frame, _) = typed_record(&spf, &format!("=IFCAXIS2PLACEMENT2D({point},$);"));
    let (end, _) = typed_record(
        &spf,
        &format!("=IFCRECTANGLEPROFILEDEF(.AREA.,'End rectangle',{frame},"),
    );
    let (_, solid) = typed_record(&spf, "=IFCEXTRUDEDAREASOLIDTAPERED(");
    assert!(solid.ends_with(&format!(",{direction},3.0,{end});")));
}

#[test]
fn rejects_missing_or_inadmissible_sections_only_on_the_native_route() {
    let (_, meta) = source();
    for (record, field, value, why) in [
        (0, "EndSweptArea", Value::Null, ".EndSweptArea"),
        (
            0,
            "EndSweptArea",
            json!({"ref":"up"}),
            "expected authored IfcRectangleProfileDef",
        ),
        (1, "XDim", json!(-1), ".SweptArea.XDim"),
        (2, "XDim", json!(0), ".EndSweptArea.XDim"),
        (
            2,
            "ProfileType",
            json!("CURVE"),
            ".EndSweptArea.ProfileType",
        ),
        (
            2,
            "Position",
            json!({"ref":"raw-frame"}),
            ".EndSweptArea.Position",
        ),
        (
            3,
            "DirectionRatios",
            json!([1, 0, 0]),
            "requires nonzero local Z",
        ),
        (0, "Depth", json!(0), ".Depth"),
    ] {
        let mut bad = meta.clone();
        bad["ifc_records"][record]["fields"][field] = value;
        let error = output(bad).unwrap_err();
        assert!(
            error.contains(PATH) && error.contains(why),
            "{error}: expected {why}"
        );
    }

    let mut other_ifc_taper = meta;
    for (i, radius) in [(1, 0.375), (2, 0.1875)] {
        let row = &mut other_ifc_taper["ifc_records"][i];
        row["entity"] = json!("IfcCircleProfileDef");
        row["fields"] = json!({"ProfileType":"AREA","Radius":radius});
    }
    let error = output(other_ifc_taper.clone()).unwrap_err();
    assert!(
        error.contains(".SweptArea") && error.contains("expected authored IfcRectangleProfileDef"),
        "{error}"
    );
    other_ifc_taper["objects"][2]
        .as_object_mut()
        .unwrap()
        .remove(PATH);
    assert!(output(other_ifc_taper)
        .unwrap()
        .contains("=IFCEXTRUDEDAREASOLIDTAPERED("));
}
