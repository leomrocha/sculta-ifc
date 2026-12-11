use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};

const GUID: &str = "0000000000000000000810";

fn source(unit: &str, role: &str, item: Value) -> String {
    let model = json!({
        "objects": [{"select":{"kind":"part","name":"part_a"},"id":GUID}],
        "curve_representations": [{"element_id":GUID,"identifier":role,"curves":[item]}]
    });
    let content = serde_json::to_string_pretty(&model)
        .unwrap()
        .lines()
        .map(|line| format!("# {line}\n"))
        .collect::<String>();
    format!(
        "units(\"{unit}\")\npart_a = box(8,5,3)\ncontrol = box(2,2,2) | move(12,0,0)\n# sculta-ifc:begin v1\n{content}# sculta-ifc:end\n"
    )
}

fn export(source: &str) -> Result<String, String> {
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, source).map_err(|error| error.to_string())?;
    let data = parse_model_data(source).map_err(|error| error.to_string())?;
    String::from_utf8(
        export_scene_ifc_with_data(&scene, &data, "trimmed.ifc")
            .map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())
}

fn circle() -> Value {
    json!({
        "kind":"IfcTrimmedCurve",
        "basis":{"kind":"IfcCircle","center":[1,2],"radius":2},
        "trim1":[{"kind":"IfcCartesianPoint","coordinates":[1,0]},
                 {"kind":"IfcParameterValue","value":-90,"angle_unit":"degree"}],
        "trim2":[{"kind":"IfcParameterValue","value":5,"angle_unit":"radian"}],
        "sense_agreement":false,
        "master_representation":"PARAMETER"
    })
}

fn trim_row(text: &str) -> &str {
    text.lines()
        .find(|l| l.contains("=IFCTRIMMEDCURVE("))
        .expect("native trimmed conic")
}

#[test]
fn signed_parameters_trim_set_order_and_ifc_fields_are_preserved() {
    let ifc = export(&source("m", "Axis", circle())).expect("mixed trim choices");
    let row = trim_row(&ifc);
    let expected_part = format!(
        ",IFCPARAMETERVALUE({})),(IFCPARAMETERVALUE(5.0)),.F.,.PARAMETER.);",
        -std::f64::consts::FRAC_PI_2
    );
    assert!(row.ends_with(&expected_part), "actual trim row {row}");
    assert!(row
        .split("=IFCTRIMMEDCURVE(")
        .nth(1)
        .unwrap()
        .contains(",(#"));
    assert_eq!(ifc.matches("=IFCLOCALPLACEMENT(").count(), 2);
    assert_eq!(ifc.matches("=IFCPRODUCTDEFINITIONSHAPE(").count(), 2);
    assert_eq!(ifc.matches(",'Body','Tessellation',(").count(), 2);
    assert!(ifc.contains(",'Axis','Curve2D',("));
    assert_eq!(ifc.matches("*,.PLANEANGLEUNIT.,$,.RADIAN.").count(), 1);
    assert!(!ifc.contains("=IFCBUILDING("));
}

#[test]
fn projects_nonorthogonal_reference_direction_in_tilted_cartesian_ellipse() {
    let dy = 2.0_f64.sqrt();
    let item = json!({
        "kind":"IfcTrimmedCurve",
        "basis":{"kind":"IfcEllipse","center":[1,2,3],"semi_axis1":3,"semi_axis2":2,
                 "axis":[0,1,1],"ref_direction":[2,3,3]},
        "trim1":[{"kind":"IfcCartesianPoint","coordinates":[4,2,3]}],
        "trim2":[{"kind":"IfcCartesianPoint","coordinates":[1,2.0+dy,3.0-dy]}],
        "sense_agreement":true,
        "master_representation":"PARAMETER"
    });
    // With only Cartesian alternatives the IFC preference is still preserved.
    let ifc = export(&source("ft", "Reference", item)).expect("tilted ellipse");
    let row = trim_row(&ifc);
    assert!(row.ends_with(",.T.,.PARAMETER.);"), "{row}");
    assert!(!row.contains("IFCPARAMETERVALUE"));
    assert!(ifc.contains("=IFCELLIPSE("));
    assert!(ifc.contains("((2.0,3.0,3.0));"));
    assert!(ifc.contains(",'Reference','Curve3D',("));
    assert!(!ifc.contains(".PLANEANGLEUNIT."));
    assert_eq!(ifc.matches(",'Body','Tessellation',(").count(), 2);
}

#[test]
fn same_physical_precision_for_m_mm_and_ft() {
    let mut rng = 0xa2d7_e8f2_7169_b8f3_u64;
    for (unit, metre) in [("m", 1.0), ("mm", 0.001), ("ft", 0.3048)] {
        for _ in 0..5 {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            let radius = (rng % 200 + 1) as f64 / (100.0 * metre);
            let d = 0.25e-8 / metre;
            let mut item = circle();
            item["basis"]["radius"] = json!(radius);
            item["trim1"][0]["coordinates"] = json!([1.0, 2.0 - radius + d]);
            let ok =
                export(&source(unit, "FootPrint", item.clone())).expect("within IFC precision");
            assert!(ok.contains(",'FootPrint','GeometricCurveSet',("));
            item["trim1"][0]["coordinates"] = json!([1.0, 2.0 - radius + 16.0 * d]);
            let err = export(&source(unit, "FootPrint", item)).expect_err("outside IFC precision");
            assert!(
                err.contains("trim1: Cartesian point and parameter do not coincide"),
                "{err}"
            );
        }
    }
}

#[test]
fn rejects_bounded_bases_wrong_dimensions_duplicates_and_off_basis_choices() {
    type Rejection = (&'static str, fn(&mut Value), &'static str);
    let cases: [Rejection; 7] = [
        (
            "Axis",
            |v| v["basis"] = json!({"kind":"IfcPolyline","points":[[0,0],[1,1]]}),
            "unknown variant",
        ),
        (
            "Axis",
            |v| v["trim1"] = json!([]),
            "one or two typed alternatives",
        ),
        (
            "Axis",
            |v| {
                let a = v["trim1"][0].clone();
                v["trim1"][1] = a;
            },
            "duplicate IfcCartesianPoint",
        ),
        (
            "Axis",
            |v| {
                let a = v["trim1"][1].clone();
                v["trim1"][0] = a;
            },
            "duplicate IfcParameterValue",
        ),
        (
            "Axis",
            |v| v["trim1"][0]["coordinates"] = json!([1, 0, 0]),
            "match the basis dimensions",
        ),
        (
            "Axis",
            |v| v["trim1"] = json!([{"kind":"IfcCartesianPoint","coordinates":[1,0.01]}]),
            "off the conic basis",
        ),
        ("Reference", |_| {}, "Reference requires 3D"),
    ];
    for (role, change, error) in cases {
        let mut item = circle();
        change(&mut item);
        let actual = export(&source("m", role, item)).expect_err(error);
        assert!(actual.contains(error), "expected {error}, got {actual}");
    }
}

#[test]
fn cyclic_equals_reject_but_small_distinct_parameters_are_not_rounded() {
    for values in [
        [0.0, 360.0],
        [30.0, 390.0],
        [-30.0, 330.0],
        [-30.0, 3_599_970.0],
    ] {
        let mut item = circle();
        item["trim1"] =
            json!([{"kind":"IfcParameterValue","value":values[0],"angle_unit":"degree"}]);
        item["trim2"] =
            json!([{"kind":"IfcParameterValue","value":values[1],"angle_unit":"degree"}]);
        let error = export(&source("m", "Axis", item)).expect_err("identical cyclic endpoints");
        assert!(
            error.contains("parameter endpoints coincide on the closed conic"),
            "{error}"
        );
    }
    let mut item = circle();
    item["trim1"] = json!([{"kind":"IfcParameterValue","value": -1e-14,"angle_unit":"degree"}]);
    item["trim2"] = json!([{"kind":"IfcParameterValue","value": -2e-14,"angle_unit":"degree"}]);
    export(&source("m", "Axis", item)).expect("preserve adjacent degree values");
}

#[test]
fn angular_token_overflow_and_degree_conversion_underflow_are_rejected() {
    let source_with_overflow =
        source("m", "Axis", circle()).replace("\"value\": -90", "\"value\": 1e999");
    let error = export(&source_with_overflow).expect_err("non-finite parameter");
    assert!(error.contains("number out of range"), "{error}");

    let mut tiny = circle();
    tiny["trim1"] =
        json!([{"kind":"IfcParameterValue","value":f64::from_bits(1),"angle_unit":"degree"}]);
    let error = export(&source("m", "Axis", tiny)).expect_err("degree conversion underflows");
    assert!(
        error.contains("trim1: parameter cannot be represented in project radians"),
        "{error}"
    );
}

#[test]
fn malformed_explicit_trim_publishes_no_output_through_cli() {
    let file = std::env::temp_dir().join(format!(
        "sculta-trimmed-conic-invalid-{}-{}.ifc",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
    ));
    let mut item = circle();
    item["trim1"][0]["coordinates"] = json!([2, 0]);
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_sculta-ifc"))
        .args(["export", "--script", "-", "--out"])
        .arg(&file)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run standalone export");
    cmd.stdin
        .take()
        .unwrap()
        .write_all(source("m", "Axis", item).as_bytes())
        .unwrap();
    let out = cmd.wait_with_output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr)
        .contains("trim1: Cartesian point and parameter do not coincide"));
    assert!(!file.exists());
}
