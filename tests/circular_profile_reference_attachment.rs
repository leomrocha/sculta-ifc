use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};

#[path = "support/reference_qualification.rs"]
mod reference_qualification;

const BEAM: &str = "0000000000000000001601";
const CONTROL: &str = "0000000000000000001602";

fn input(hollow: bool) -> Value {
    let circle = if hollow {
        "IfcCircleHollowProfileDef"
    } else {
        "IfcCircleProfileDef"
    };
    let mut model = json!({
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
        "curve_representations":[
            {"element_id":BEAM,"identifier":"Axis","curves":[{"kind":"IfcPolyline","points":[[-1,0],[2,0]]}]},
            {"element_id":CONTROL,"identifier":"Reference","curves":[{"kind":"IfcPolyline","points":[[2,0,1],[2,5,4]]}]}
        ],
        "ifc_records":[
            {"entity":"IfcExtrudedAreaSolid","key":"sweep","fields":{
                "SweptArea":{"ref":"section"},"Position":{"ref":"solid-frame"},
                "ExtrudedDirection":{"ref":"sweep-dir"},"Depth":3.75
            }},
            {"entity":circle,"key":"section","fields":{
                "ProfileType":"AREA","ProfileName":"Source section","Position":{"ref":"profile-frame"},
                "Radius":1.375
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
    });
    if hollow {
        model["ifc_records"][1]["fields"]["WallThickness"] = json!(0.1875);
    }
    model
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
    String::from_utf8(export_scene_ifc_with_data(&scene, &data, "circular-section.ifc").unwrap())
        .unwrap()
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
    row.split_once('(')
        .unwrap()
        .1
        .trim_end_matches(");")
        .split(',')
        .collect()
}

fn beam_shape(file: &str) -> (&str, Vec<&str>) {
    let beam = fields(only(file, &format!("=IFCBEAM('{BEAM}',")));
    let definition = lookup(file, beam[beam.len() - 3]);
    let reps = definition
        .split_once("($,$,(")
        .unwrap()
        .1
        .trim_end_matches("));");
    (
        definition,
        reps.split(',').map(|rep| lookup(file, rep)).collect(),
    )
}

fn clear_attachment(data: &mut Value) {
    data["objects"][0]
        .as_object_mut()
        .unwrap()
        .remove("reference_swept_solid");
}

#[test]
fn circular_profile_lengths_and_signed_frames_are_preserved_with_the_old_roles() {
    for unit in ["m", "mm", "ft"] {
        for hollow in [false, true] {
            let mut data = input(hollow);
            let file = export(&source(unit, &data));
            let (definition, reprs) = beam_shape(&file);
            let roles = [
                "'Body','Tessellation'",
                "'Axis','Curve2D'",
                "'Box','BoundingBox'",
                "'Reference','Curve3D'",
                "'FootPrint','GeometricCurveSet'",
                "'Reference','SweptSolid'",
            ];
            assert_eq!(reprs.len(), roles.len());
            for (row, wanted) in reprs.iter().zip(roles) {
                assert!(row.contains(wanted), "{row}");
            }
            let ref_context = only(
                &file,
                "=IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Reference','Model',",
            );
            assert!(reprs[3].contains(&format!("({},'Reference','Curve3D'", id(ref_context))));
            assert!(reprs[5].contains(&format!("({},'Reference','SweptSolid'", id(ref_context))));
            let profile_type = if hollow {
                "=IFCCIRCLEHOLLOWPROFILEDEF("
            } else {
                "=IFCCIRCLEPROFILEDEF("
            };
            let profile = only(&file, profile_type);
            let pf = fields(profile);
            assert_eq!(pf[0], ".AREA.");
            assert_eq!(
                &pf[3..],
                if hollow {
                    &["1.375", "0.1875"][..]
                } else {
                    &["1.375"][..]
                }
            );
            assert!(lookup(&file, pf[2]).contains("=IFCAXIS2PLACEMENT2D("));
            assert!(file.contains("=IFCCARTESIANPOINT((0.125,-0.25))"));
            assert!(file.contains("=IFCDIRECTION((-2.0,1.0))"));
            let solid = only(&file, "=IFCEXTRUDEDAREASOLID(");
            let s = fields(solid);
            assert_eq!(s[0], id(profile));
            assert_eq!(s[3], "3.75");
            assert!(lookup(&file, s[1]).contains("=IFCAXIS2PLACEMENT3D("));
            assert!(file.contains("=IFCCARTESIANPOINT((4.5,-1.25,2.0))"));
            assert!(lookup(&file, s[2]).contains("=IFCDIRECTION((2.0,-3.0,-5.0))"));
            assert!(reprs[5].ends_with(&format!(",({}));", id(solid))));
            assert!(
                !file.contains("=IFCMATERIAL(") && !file.contains("=IFCRELASSOCIATESMATERIAL(")
            );
            assert_eq!(file.matches("=IFCPRODUCTDEFINITIONSHAPE(").count(), 2);

            for null in [true, false] {
                if null {
                    data["objects"][0]["reference_swept_solid"] = Value::Null;
                } else {
                    clear_attachment(&mut data);
                }
                let earlier = export(&source(unit, &data));
                let (prior_definition, prior_reps) = beam_shape(&earlier);
                assert_eq!(id(definition), id(prior_definition));
                assert_eq!(&reprs[..5], prior_reps);
                assert_eq!(only(&earlier, profile_type), profile);
                assert_eq!(only(&earlier, "=IFCEXTRUDEDAREASOLID("), solid);
                for role in [
                    "=IFCPRESENTATIONLAYERASSIGNMENT(",
                    &format!("=IFCBEAM('{BEAM}',"),
                    &format!("=IFCBUILDINGELEMENTPROXY('{CONTROL}',"),
                ] {
                    assert_eq!(only(&earlier, role), only(&file, role));
                }
                let placement = fields(only(&file, &format!("=IFCBEAM('{BEAM}',")))[5];
                assert_eq!(lookup(&earlier, placement), lookup(&file, placement));
            }
        }
    }
}

#[test]
fn a_native_material_profile_reuses_only_the_exact_authored_hollow_profile_id() {
    let mut data = input(true);
    data["materials"] = json!([{"key":"steel","name":"Authored steel"}]);
    data["material_profile_sets"] = json!([{
        "name":"Hollow section material","object_ids":[BEAM],"profiles":[
            {"profile":{"ref":"section"},"material_key":"steel"}
        ]
    }]);
    let mut twin = data["ifc_records"][1].clone();
    twin["key"] = json!("twin-section");
    data["ifc_records"].as_array_mut().unwrap().push(twin);
    for substitute in [false, true] {
        if substitute {
            data["ifc_records"][0]["fields"]["SweptArea"] = json!({"ref":"twin-section"});
        }
        let file = export(&source("m", &data));
        let profiles = file
            .lines()
            .filter(|s| s.contains("=IFCCIRCLEHOLLOWPROFILEDEF("))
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
    }
}

#[test]
fn hollow_profile_bound_compares_exact_ifc_decimals_not_equal_rounded_floats() {
    let mut data = input(true);
    // Wire test only: the adjacent integers above binary64's exact-integer
    // range exercise the IFC strict decimal comparison, not kernel geometry.
    data["ifc_records"][1]["fields"]["Radius"] = json!(9_007_199_254_740_993_u64);
    data["ifc_records"][1]["fields"]["WallThickness"] = json!(9_007_199_254_740_992_u64);
    let output = export(&source("mm", &data));
    assert!(only(&output, "=IFCCIRCLEHOLLOWPROFILEDEF(")
        .ends_with(",9007199254740993.0,9007199254740992.0);"));
}

#[test]
fn invalid_nested_fields_and_unwritable_input_decimals_never_publish() {
    let mut cases = Vec::new();
    for (field, val, needle) in [
        ("WallThickness", json!(-0.1875), "IfcPositiveLengthMeasure"),
        (
            "WallThickness",
            json!(1.375),
            "IfcCircleHollowProfileDef.WR1",
        ),
        ("WallThickness", json!(2.0), "IfcCircleHollowProfileDef.WR1"),
        ("WallThickness", Value::Null, "IfcPositiveLengthMeasure"),
        ("Radius", json!(-1), "IfcPositiveLengthMeasure"),
        ("Radius", Value::Null, "IfcPositiveLengthMeasure"),
        (
            "ProfileType",
            json!("CURVE"),
            "IfcSweptAreaSolid.SweptAreaType",
        ),
    ] {
        let mut data = input(true);
        data["ifc_records"][1]["fields"][field] = val;
        let path = format!(".reference_swept_solid.SweptArea.{field}");
        cases.push((source("m", &data), path, needle));
    }
    let mut data = input(true);
    data["ifc_records"][1]["fields"]["Radius"] = json!(9_007_199_254_740_992_u64);
    data["ifc_records"][1]["fields"]["WallThickness"] = json!(9_007_199_254_740_993_u64);
    cases.push((
        source("mm", &data),
        ".reference_swept_solid.SweptArea.WallThickness".into(),
        "IfcCircleHollowProfileDef.WR1",
    ));
    let mut data = input(false);
    reference_qualification::replace_section_with_raw_curved_void(&mut data);
    cases.push((
        source("ft", &data),
        ".reference_swept_solid.SweptArea.InnerCurves[0]".into(),
        reference_qualification::RAW_CURVED_VOID_REFUSAL,
    ));
    for (field, old, new) in [
        ("WallThickness", "0.1875", "1e-400"),
        ("Radius", "1.375", "1.375000000000000001"),
    ] {
        let source = source("mm", &input(true));
        let before = format!("\"{field}\": {old}");
        assert_eq!(source.matches(&before).count(), 1);
        let source = source.replacen(&before, &format!("\"{field}\": {new}"), 1);
        cases.push((
            source,
            format!("ifc_records[1].fields.{field}"),
            "without changing its value",
        ));
    }

    let stem = std::env::temp_dir().join(format!(
        "sculta-circular-profile-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    for (i, (source, path, reason)) in cases.into_iter().enumerate() {
        let file = stem.with_extension(format!("{i}.ifc"));
        let mut child = Command::new(env!("CARGO_BIN_EXE_sculta-ifc"))
            .args(["export", "--script", "-", "--out"])
            .arg(&file)
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(source.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success());
        assert!(
            error.contains(&path) && error.contains(reason),
            "expected {path} + {reason}; got {error}"
        );
        assert!(!file.exists());
    }
}
