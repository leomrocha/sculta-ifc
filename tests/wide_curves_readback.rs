use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};

const SOURCE: &str = include_str!("fixtures/wide_curves/source.sculta");

fn export(source: &str) -> Result<String, String> {
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, source).map_err(|error| error.to_string())?;
    let data = parse_model_data(source).map_err(|error| error.to_string())?;
    let bytes = export_scene_ifc_with_data(&scene, &data, "wide-curves.ifc")
        .map_err(|error| error.to_string())?;
    String::from_utf8(bytes).map_err(|error| error.to_string())
}

#[test]
fn native_curve_shapes_keep_bodies_and_do_not_create_model_objects() {
    let text = export(SOURCE).expect("curves fixture without forced building metadata");
    for token in [
        ",'Axis','Curve2D',(",
        ",'FootPrint','GeometricCurveSet',(",
        ",'Reference','Curve3D',(",
        "=IFCGEOMETRICCURVESET(",
        "=IFCCARTESIANPOINTLIST2D(",
        "(IFCLINEINDEX((1,2)),IFCARCINDEX((2,3,4)),IFCLINEINDEX((4,5))),.F.);",
        "=IFCCIRCLE(",
        "=IFCELLIPSE(",
        "=IFCGEOMETRICREPRESENTATIONSUBCONTEXT('FootPrint','Plan',*,*,*,*,",
        ",$,.PLAN_VIEW.,$);",
    ] {
        assert!(text.contains(token), "missing {token}");
    }
    assert_eq!(text.matches("=IFCBUILDINGELEMENTPROXY(").count(), 3);
    assert_eq!(text.matches("=IFCPRODUCTDEFINITIONSHAPE(").count(), 3);
    assert_eq!(text.matches(",'Body','Tessellation',(").count(), 2);
    assert_eq!(text.matches("=IFCLOCALPLACEMENT(").count(), 3);
    assert!(text
        .lines()
        .any(|line| line.contains("=IFCINDEXEDPOLYCURVE(") && line.ends_with(",$,$);")));
    assert!(!text.contains("=IFCBUILDING("));
    assert!(!text.contains("=IFCBUILDINGSTOREY("));
}

#[test]
fn wrong_arc_cardinality_and_nonconsecutive_segments_are_errors() {
    let short = SOURCE.replacen("\"indices\":[2,3,4]", "\"indices\":[2,3]", 1);
    let error = export(&short).expect_err("arc requires exactly 3 indices");
    assert!(error.contains("invalid length"), "{error}");

    let nonconsecutive = SOURCE.replacen("\"indices\":[2,3,4]", "\"indices\":[1,3,4]", 1);
    let error = export(&nonconsecutive).expect_err("curve path cannot jump between segments");
    assert!(error.contains("preceding end index"), "{error}");

    let invalid = SOURCE.replacen("\"indices\":[4,5]", "\"indices\":[4,0]", 1);
    let error = export(&invalid).expect_err("zero is not an IFC point index");
    assert!(error.contains("between 1 and 5"), "{error}");
}

#[test]
fn rejects_invalid_curve_roles_and_conic_frames() {
    let bad_dimensions = SOURCE
        .replacen("\"center\":[1,1]", "\"center\":[1,1,1]", 1)
        .replacen(",\"ref_direction\":[0,1]", "", 1);
    let error = export(&bad_dimensions).expect_err("FootPrint does not take a 3D conic");
    assert!(error.contains("FootPrint requires 2D"), "{error}");

    let bad_direction = SOURCE.replacen("\"axis\":[0,1,1]", "\"axis\":[1,0,0]", 1);
    let error = export(&bad_direction).expect_err("conic placement directions may not be parallel");
    assert!(error.contains("must not be parallel"), "{error}");

    let no_reference = SOURCE.replacen(",\"ref_direction\":[1,0,0]", "", 1);
    let error = export(&no_reference).expect_err("3D placement requires both orientation vectors");
    assert!(
        error.contains("requires both axis and ref_direction"),
        "{error}"
    );
}

#[test]
fn collinear_arc_reports_precision_error_instead_of_changing_curve_kind() {
    let flat = SOURCE.replacen("[5,1]", "[4,1]", 1);
    let error = export(&flat).expect_err("collinear arc does not describe a circle");
    assert!(
        error.contains("IfcArcIndex points are collinear"),
        "{error}"
    );
}

#[test]
fn seeded_circle_radii_preserve_the_declared_ifc_unit() {
    let mut rng = 0x2108_3b16_e80a_22a1_u64;
    for (unit, expected_scale) in [("m", 1.0), ("mm", 1.0), ("ft", 0.3048), ("in", 0.0254)] {
        for _ in 0..5 {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            let radius = (rng % 3000 + 1) as f64 / 8.0;
            let source = SOURCE
                .replacen("units(\"ft\")", &format!("units(\"{unit}\")"), 1)
                .replacen("\"radius\":0.75", &format!("\"radius\":{radius}"), 1);
            let text = export(&source).expect("export a seeded authored circle");
            let actual: f64 = text
                .lines()
                .find(|line| line.contains("=IFCCIRCLE("))
                .and_then(|line| line.trim_end_matches(");").rsplit_once(','))
                .expect("circle radius token")
                .1
                .parse()
                .expect("real IFC radius");
            assert!((actual - radius * expected_scale).abs() < 1e-12);
        }
    }
}
