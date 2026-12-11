use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

#[path = "support/reference_qualification.rs"]
mod reference_qualification;

const BEAM: &str = "0000000000000000001401";
const CONTROL: &str = "0000000000000000001402";

fn input() -> Value {
    json!({
        "objects":[
            {"select":{"kind":"part","name":"beam"},"id":BEAM,"ifc_class":"IfcBeam",
             "placement":{"origin":[12,-6,3],"rotation_deg":-90},
             "reference_swept_solid":{"ref":"sweep"},
             "reference_polyline":{"ref":"reference-wire"},
             "footprint_polyline":{"ref":"plan"},
             "bounding_box":{"ref":"box"}},
            {"select":{"kind":"part","name":"control"},"id":CONTROL}
        ],
        "presentation_layers":[{"name":"Source bodies","product_ids":[BEAM,CONTROL]}],
        "curve_representations":[{"element_id":BEAM,"identifier":"Axis","curves":[{
            "kind":"IfcTrimmedCurve","basis":{"kind":"IfcCircle","center":[-1,2],"radius":1},
            "trim1":[{"kind":"IfcParameterValue","value":-90,"angle_unit":"degree"}],
            "trim2":[{"kind":"IfcParameterValue","value":45,"angle_unit":"degree"}],
            "sense_agreement":true,"master_representation":"PARAMETER"
        }]}],
        "ifc_records":[
            {"entity":"IfcExtrudedAreaSolid","key":"sweep","fields":{
                "SweptArea":{"ref":"section"},"Position":{"ref":"solid-frame"},
                "ExtrudedDirection":{"ref":"sweep-dir"},"Depth":3.75
            }},
            {"entity":"IfcIShapeProfileDef","key":"section","fields":{
                "ProfileType":"AREA","ProfileName":"Source I section","Position":{"ref":"profile-frame"},
                "OverallWidth":4.5,"OverallDepth":6.75,"WebThickness":0.625,"FlangeThickness":0.875
            }},
            {"entity":"IfcAxis2Placement3D","key":"solid-frame","fields":{
                "Location":{"ref":"solid-origin"},"Axis":{"ref":"solid-z"},"RefDirection":{"ref":"solid-x"}
            }},
            {"entity":"IfcCartesianPoint","key":"solid-origin","fields":{"Coordinates":[4.5,-1.25,2.0]}},
            {"entity":"IfcDirection","key":"solid-z","fields":{"DirectionRatios":[0,2,3]}},
            {"entity":"IfcDirection","key":"solid-x","fields":{"DirectionRatios":[3,0,1]}},
            {"entity":"IfcDirection","key":"sweep-dir","fields":{"DirectionRatios":[2,-3,-5]}},
            {"entity":"IfcAxis2Placement2D","key":"profile-frame","fields":{
                "Location":{"ref":"profile-origin"},"RefDirection":{"ref":"profile-x"}
            }},
            {"entity":"IfcCartesianPoint","key":"profile-origin","fields":{"Coordinates":[0.125,-0.25]}},
            {"entity":"IfcDirection","key":"profile-x","fields":{"DirectionRatios":[-2,1]}},
            {"entity":"IfcBoundingBox","key":"box","fields":{
                "Corner":{"ref":"box-corner"},"XDim":2.5,"YDim":3.75,"ZDim":0.95
            }},
            {"entity":"IfcCartesianPoint","key":"box-corner","fields":{"Coordinates":[-0.125,-0.75,0.5]}},
            {"entity":"IfcPolyline","key":"reference-wire","fields":{"Points":[{"ref":"box-corner"},{"ref":"end"}]}},
            {"entity":"IfcCartesianPoint","key":"end","fields":{"Coordinates":[1.25,2.25,0.75]}},
            {"entity":"IfcPolyline","key":"plan","fields":{"Points":[{"ref":"plan-a"},{"ref":"plan-b"}]}},
            {"entity":"IfcCartesianPoint","key":"plan-a","fields":{"Coordinates":[-2.125,8.5]}},
            {"entity":"IfcCartesianPoint","key":"plan-b","fields":{"Coordinates":[-0.25,1.25]}}
        ]
    })
}

fn source(unit: &str, data: &Value) -> String {
    let source = serde_json::to_string_pretty(data).unwrap();
    let comments = source
        .lines()
        .map(|line| format!("# {line}\n"))
        .collect::<String>();
    format!(
        "units(\"{unit}\")\nbeam = box(8,5,3) | move(12,-6,3)\ncontrol = box(2,2,2) | move(24,0,0)\n# sculta-ifc:begin v1\n{comments}# sculta-ifc:end\n"
    )
}

fn export(source: &str) -> String {
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, source).unwrap();
    let data = parse_model_data(source).unwrap();
    String::from_utf8(export_scene_ifc_with_data(&scene, &data, "isection.ifc").unwrap()).unwrap()
}

fn only<'a>(file: &'a str, token: &str) -> &'a str {
    let mut rows = file.lines().filter(|row| row.contains(token));
    let out = rows
        .next()
        .unwrap_or_else(|| panic!("missing row: {token}"));
    assert!(rows.next().is_none(), "duplicate row: {token}");
    out
}

fn id(row: &str) -> &str {
    row.split_once('=').unwrap().0
}

fn lookup<'a>(file: &'a str, id: &str) -> &'a str {
    file.lines()
        .find(|row| row.split_once('=').is_some_and(|(key, _)| key == id))
        .unwrap()
}

fn fields(row: &str) -> Vec<&str> {
    let (_, values) = row.split_once('(').unwrap();
    values.trim_end_matches(");").split(',').collect()
}

fn shape_rows(file: &str) -> (&str, Vec<&str>) {
    let beam = only(file, &format!("=IFCBEAM('{BEAM}',"));
    let product = fields(beam);
    let pds = lookup(file, product[product.len() - 3]);
    let reps = pds.split_once("($,$,(").unwrap().1.trim_end_matches("));");
    (pds, reps.split(',').map(|rep| lookup(file, rep)).collect())
}

#[test]
fn i_profile_typed_fields_and_existing_shapes_survive_signed_frames_and_project_units() {
    // All profile/sweep inputs are already in the output IFC project unit.
    for (unit, radius, edge) in [
        ("m", None, None),
        ("mm", Some(0.0), Some(0.0625)),
        ("ft", Some(1.9375), Some(0.0)), // Exact published upper fillet bound.
    ] {
        let mut model = input();
        let data = model["ifc_records"][1]["fields"].as_object_mut().unwrap();
        if let Some(value) = radius {
            data.insert("FilletRadius".into(), json!(value));
            data.insert("FlangeSlope".into(), json!(-0.125));
        }
        if let Some(value) = edge {
            data.insert("FlangeEdgeRadius".into(), json!(value));
        }
        let file = export(&source(unit, &model));
        let (pds, reps) = shape_rows(&file);
        let role_tokens = [
            "'Body','Tessellation'",
            "'Axis','Curve2D'",
            "'Box','BoundingBox'",
            "'Reference','Curve3D'",
            "'FootPrint','GeometricCurveSet'",
            "'Reference','SweptSolid'",
        ];
        assert_eq!(reps.len(), role_tokens.len());
        for (row, wanted) in reps.iter().zip(role_tokens) {
            assert!(row.contains(wanted), "{row}");
        }
        let context = only(
            &file,
            "=IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Reference','Model',",
        );
        for row in [reps[3], reps[5]] {
            assert!(row.contains(&format!("({},'Reference',", id(context))));
        }
        let profile = only(&file, "=IFCISHAPEPROFILEDEF(");
        let p = fields(profile);
        assert_eq!(p.len(), 10);
        assert_eq!(&p[3..7], &["4.5", "6.75", "0.625", "0.875"]);
        match unit {
            "m" => assert_eq!(&p[7..], &["$", "$", "$"]),
            "mm" => assert_eq!(&p[7..], &["0.0", "0.0625", "-0.125"]),
            "ft" => assert_eq!(&p[7..], &["1.9375", "0.0", "-0.125"]),
            _ => unreachable!(),
        }
        let xy = only(&file, "=IFCCARTESIANPOINT((0.125,-0.25))");
        let ref_2d = only(&file, "=IFCDIRECTION((-2.0,1.0))");
        assert!(lookup(&file, p[2]).contains(&format!(
            "=IFCAXIS2PLACEMENT2D({},{});",
            id(xy),
            id(ref_2d)
        )));
        let solid = only(&file, "=IFCEXTRUDEDAREASOLID(");
        let s = fields(solid);
        assert_eq!(s[0], id(profile));
        assert_eq!(s[3], "3.75");
        assert!(lookup(&file, s[2]).contains("=IFCDIRECTION((2.0,-3.0,-5.0))"));
        let xyz = only(&file, "=IFCCARTESIANPOINT((4.5,-1.25,2.0))");
        let z = only(&file, "=IFCDIRECTION((0.0,2.0,3.0))");
        let x = only(&file, "=IFCDIRECTION((3.0,0.0,1.0))");
        assert!(lookup(&file, s[1]).contains(&format!(
            "=IFCAXIS2PLACEMENT3D({},{},{});",
            id(xyz),
            id(z),
            id(x)
        )));
        assert!(reps[5].ends_with(&format!(",({}));", id(solid))));
        // The explicit parametric Axis in this fixture requests project radians.
        assert_eq!(file.matches(".PLANEANGLEUNIT.,$,.RADIAN.").count(), 1);
        assert_eq!(file.matches("=IFCPRODUCTDEFINITIONSHAPE(").count(), 2);
        assert!(!file.contains("=IFCMATERIAL(") && !file.contains("=IFCRELASSOCIATESMATERIAL("));

        for null in [true, false] {
            if null {
                model["objects"][0]["reference_swept_solid"] = Value::Null;
            } else {
                model["objects"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("reference_swept_solid");
            }
            let baseline = export(&source(unit, &model));
            let (before, before_reps) = shape_rows(&baseline);
            assert_eq!(id(pds), id(before));
            assert_eq!(&reps[..5], before_reps);
            assert_eq!(only(&baseline, "=IFCISHAPEPROFILEDEF("), profile);
            assert_eq!(only(&baseline, "=IFCEXTRUDEDAREASOLID("), solid);
            assert_eq!(
                only(&baseline, "=IFCPRESENTATIONLAYERASSIGNMENT("),
                only(&file, "=IFCPRESENTATIONLAYERASSIGNMENT(")
            );
            let control = format!("=IFCBUILDINGELEMENTPROXY('{CONTROL}',");
            assert_eq!(only(&baseline, &control), only(&file, &control));
            let placement = fields(only(&file, &format!("=IFCBEAM('{BEAM}',")))[5];
            assert_eq!(lookup(&baseline, placement), lookup(&file, placement));
        }
    }
}

#[test]
fn slope_only_uses_one_project_radian_without_forcing_units_for_raw_unattached_data() {
    let mut model = input();
    model
        .as_object_mut()
        .unwrap()
        .remove("curve_representations");
    for (slope_present, slope) in [
        (false, Value::Null),
        (true, Value::Null),
        (true, json!(-0.125)),
    ] {
        let fields = model["ifc_records"][1]["fields"].as_object_mut().unwrap();
        if slope_present {
            fields.insert("FlangeSlope".into(), slope.clone());
        } else {
            fields.remove("FlangeSlope");
        }
        let file = export(&source("m", &model));
        let profile = only(&file, "=IFCISHAPEPROFILEDEF(");
        if slope.is_null() {
            assert!(!file.contains(".PLANEANGLEUNIT."));
            assert!(profile.ends_with(",$);"));
        } else {
            assert!(profile.ends_with(",-0.125);"));
            let radian = only(&file, "=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);");
            let assignment = only(&file, "=IFCUNITASSIGNMENT(");
            assert!(assignment.contains(&format!(",{}));", id(radian))));
        }
    }

    model["objects"][0]
        .as_object_mut()
        .unwrap()
        .remove("reference_swept_solid");
    let baseline = export(&source("m", &model));
    assert!(only(&baseline, "=IFCISHAPEPROFILEDEF(").ends_with(",-0.125);"));
    assert!(!baseline.contains(".PLANEANGLEUNIT."));
    assert!(!baseline.contains(",'Reference','SweptSolid',("));
}

#[test]
fn i_profile_identity_is_shared_only_for_the_exact_selected_resource() {
    let mut model = input();
    model["materials"] = json!([{"key":"steel","name":"Author steel"}]);
    model["material_profile_sets"] = json!([{
        "name":"Material section","object_ids":[BEAM],
        "profiles":[{"profile":{"ref":"section"},"material_key":"steel"}]
    }]);
    let mut twin = model["ifc_records"][1].clone();
    twin["key"] = json!("equal-valued-section");
    model["ifc_records"].as_array_mut().unwrap().push(twin);
    for substitute in [false, true] {
        if substitute {
            model["ifc_records"][0]["fields"]["SweptArea"] = json!({"ref":"equal-valued-section"});
        }
        let file = export(&source("m", &model));
        let profiles = file
            .lines()
            .filter(|s| s.contains("=IFCISHAPEPROFILEDEF("))
            .collect::<Vec<_>>();
        assert_eq!(profiles.len(), 2);
        assert_eq!(
            profiles[0].split_once('=').unwrap().1,
            profiles[1].split_once('=').unwrap().1
        );
        assert_eq!(
            fields(only(&file, "=IFCMATERIALPROFILE("))[3],
            id(profiles[0])
        );
        assert_eq!(
            fields(only(&file, "=IFCEXTRUDEDAREASOLID("))[0],
            id(profiles[usize::from(substitute)])
        );
        assert_eq!(file.matches("=IFCMATERIAL(").count(), 1);
        assert_eq!(file.matches("=IFCRELASSOCIATESMATERIAL(").count(), 1);
    }
}

fn cli(model: &Value, unit: &str, path: &Path) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sculta-ifc"))
        .args(["export", "--script", "-", "--out"])
        .arg(path)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    command
        .stdin
        .take()
        .unwrap()
        .write_all(source(unit, model).as_bytes())
        .unwrap();
    command.wait_with_output().unwrap()
}

#[test]
fn invalid_i_profile_author_fields_reject_without_output_or_overwrite() {
    let stem = std::env::temp_dir().join(format!(
        "sculta-i-profile-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    for (i, (field, value, reason)) in [
        (
            "WebThickness",
            json!(4.5),
            "IfcIShapeProfileDef.ValidWebThickness",
        ),
        (
            "FlangeThickness",
            json!(3.375),
            "IfcIShapeProfileDef.ValidFlangeThickness",
        ),
        ("FilletRadius", json!(-0.125), "IfcNonNegativeLengthMeasure"),
        (
            "FilletRadius",
            json!(1.95),
            "IfcIShapeProfileDef.ValidFilletRadius",
        ),
        (
            "FlangeEdgeRadius",
            json!(-0.0625),
            "IfcNonNegativeLengthMeasure",
        ),
        ("FlangeSlope", json!("invalid"), "IfcPlaneAngleMeasure"),
    ]
    .into_iter()
    .enumerate()
    {
        let mut model = input();
        model["ifc_records"][1]["fields"][field] = value;
        let file = stem.with_extension(format!("{i}.ifc"));
        let output = cli(&model, ["m", "mm", "ft"][i % 3], &file);
        assert!(!output.status.success());
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(
            error.contains(&format!(".reference_swept_solid.SweptArea.{field}"))
                && error.contains(reason),
            "{error}"
        );
        assert!(!file.exists());
    }
    let file = stem.with_extension("ifc");
    std::fs::write(&file, b"sentinel from qualification").unwrap();
    let mut model = input();
    reference_qualification::replace_section_with_raw_curved_void(&mut model);
    let output = cli(&model, "m", &file);
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("reference_swept_solid.SweptArea.InnerCurves[0]")
            && error.contains(reference_qualification::RAW_CURVED_VOID_REFUSAL),
        "{error}"
    );
    let kept = std::fs::read(&file).unwrap();
    std::fs::remove_file(file).unwrap();
    assert_eq!(kept, b"sentinel from qualification");
}
