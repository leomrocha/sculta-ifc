use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};

const A: &str = "0000000000000000001201";
const B: &str = "0000000000000000001202";
const PROJECT: &str = "0000000000000000001203";

fn model() -> Value {
    json!({
        "project":{"id":PROJECT},
        "objects":[
            {"select":{"kind":"part","name":"part_a"},"id":A,"ifc_class":"IfcBeam",
             "placement":{"origin":[10,20,3],"rotation_deg":90},
             "bounding_box":{"ref":"bounds-box"},
             "reference_polyline":{"ref":"line"},
             "footprint_polyline":{"ref":"plan"},
             "reference_swept_solid":{"ref":"sweep"}},
            {"select":{"kind":"part","name":"part_b"},"id":B}
        ],
        "curve_representations":[
            {"element_id":A,"identifier":"Axis","curves":[{"kind":"IfcPolyline","points":[[-1,0],[2,0]]}]},
            {"element_id":B,"identifier":"Reference","curves":[
                {"kind":"IfcPolyline","points":[[0,0,0],[1,1,1]]}
            ]}
        ],
        "presentation_layers":[{"name":"Source bodies","product_ids":[A,B]}],
        "ifc_records":[
            {"entity":"IfcExtrudedAreaSolid","key":"sweep","fields":{
                "SweptArea":{"ref":"rectangle"},"Position":{"ref":"sweep-frame"},
                "ExtrudedDirection":{"ref":"sweep-dir"},"Depth":3.75
            }},
            {"entity":"IfcRectangleProfileDef","key":"rectangle","fields":{
                "ProfileType":"AREA","ProfileName":"Authored rectangle","Position":{"ref":"profile-frame"},
                "XDim":1.375,"YDim":0.875
            }},
            {"entity":"IfcAxis2Placement3D","key":"sweep-frame","fields":{
                "Location":{"ref":"sweep-origin"},"Axis":{"ref":"sweep-z"},"RefDirection":{"ref":"sweep-x"}
            }},
            {"entity":"IfcCartesianPoint","key":"sweep-origin","fields":{"Coordinates":[4.5,-1.25,2.0]}},
            {"entity":"IfcDirection","key":"sweep-z","fields":{"DirectionRatios":[0,2,3]}},
            {"entity":"IfcDirection","key":"sweep-x","fields":{"DirectionRatios":[3,0,1]}},
            {"entity":"IfcDirection","key":"sweep-dir","fields":{"DirectionRatios":[2,-3,-5]}},
            {"entity":"IfcAxis2Placement2D","key":"profile-frame","fields":{
                "Location":{"ref":"profile-origin"},"RefDirection":{"ref":"profile-x"}
            }},
            {"entity":"IfcCartesianPoint","key":"profile-origin","fields":{"Coordinates":[0.125,-0.25]}},
            {"entity":"IfcDirection","key":"profile-x","fields":{"DirectionRatios":[-2,1]}},
            {"entity":"IfcBoundingBox","key":"bounds-box","fields":{
                "Corner":{"ref":"bounds-corner"},"XDim":2.5,"YDim":3.75,"ZDim":0.95
            }},
            {"entity":"IfcCartesianPoint","key":"bounds-corner","fields":{"Coordinates":[-0.125,-0.75,0.5]}},
            {"entity":"IfcPolyline","key":"line","fields":{"Points":[{"ref":"bounds-corner"},{"ref":"line-end"}]}},
            {"entity":"IfcCartesianPoint","key":"line-end","fields":{"Coordinates":[1.25,2.25,0.75]}},
            {"entity":"IfcPolyline","key":"plan","fields":{"Points":[{"ref":"plane-a"},{"ref":"plane-b"}]}},
            {"entity":"IfcCartesianPoint","key":"plane-a","fields":{"Coordinates":[-2.125,8.5]}},
            {"entity":"IfcCartesianPoint","key":"plane-b","fields":{"Coordinates":[-0.25,1.25]}}
        ]
    })
}

fn source(unit: &str, data: &Value) -> String {
    let source = serde_json::to_string_pretty(data).unwrap();
    let content = source
        .lines()
        .map(|line| format!("# {line}\n"))
        .collect::<String>();
    format!(
        "units(\"{unit}\")\npart_a = box(8,5,3) | move(10,20,3)\npart_b = box(2,2,2) | move(12,0,0)\n# sculta-ifc:begin v1\n{content}# sculta-ifc:end\n"
    )
}

fn export(source: &str) -> Result<String, String> {
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, source).map_err(|error| error.to_string())?;
    let data = parse_model_data(source).map_err(|error| error.to_string())?;
    String::from_utf8(
        export_scene_ifc_with_data(&scene, &data, "sweep.ifc")
            .map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())
}

fn row_for_id<'a>(file: &'a str, id: &str) -> &'a str {
    let part = format!("{id}=");
    file.lines()
        .find(|line| line.starts_with(&part))
        .expect("STEP entity")
}

fn single_row<'a>(file: &'a str, token: &str) -> &'a str {
    let mut rows = file.lines().filter(|line| line.contains(token));
    let row = rows.next().expect("STEP record present");
    assert!(rows.next().is_none(), "multiple rows for {token}");
    row
}

fn id_for_row(row: &str) -> &str {
    row.split_once('=').unwrap().0
}

fn pds_rows<'a>(file: &'a str, class: &str, guid: &str) -> (&'a str, Vec<&'a str>) {
    let product = single_row(file, &format!("={class}('{guid}',"));
    let pds = product
        .trim_end_matches(");")
        .split(',')
        .nth_back(2)
        .unwrap();
    let pds = row_for_id(file, pds);
    let list = pds.split_once("($,$,(").unwrap().1.trim_end_matches("));");
    (
        pds,
        list.split(',').map(|rep| row_for_id(file, rep)).collect(),
    )
}

fn rejectable_owner() -> Value {
    let mut model = model();
    let owner = model["objects"][0].as_object_mut().unwrap();
    for field in ["bounding_box", "reference_polyline", "footprint_polyline"] {
        owner.remove(field);
    }
    model
        .as_object_mut()
        .unwrap()
        .remove("curve_representations");
    model.as_object_mut().unwrap().remove("presentation_layers");
    model
}

#[test]
fn attaches_swept_solid_without_moving_old_shapes_or_converting_authored_lengths() {
    for unit in ["m", "mm", "ft"] {
        let mut input = model();
        let file = export(&source(unit, &input)).unwrap();
        let (pds, a) = pds_rows(&file, "IFCBEAM", A);
        assert_eq!(a.len(), 6);
        for (row, rep) in a.iter().zip([
            ",'Body','Tessellation',(",
            ",'Axis','Curve2D',(",
            ",'Box','BoundingBox',(",
            ",'Reference','Curve3D',(",
            ",'FootPrint','GeometricCurveSet',(",
            ",'Reference','SweptSolid',(",
        ]) {
            assert!(row.contains(rep), "expected {rep} in {row}");
        }
        let context = single_row(
            &file,
            "=IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Reference','Model',",
        );
        let ctx = id_for_row(context);
        let b = pds_rows(&file, "IFCBUILDINGELEMENTPROXY", B).1;
        assert_eq!(b.len(), 2);
        for row in [a[3], b[1]] {
            assert!(row.contains(&format!("({ctx},'Reference','Curve3D',(")));
        }
        let sweep = single_row(&file, "=IFCEXTRUDEDAREASOLID(");
        let profile = single_row(&file, "=IFCRECTANGLEPROFILEDEF(");
        let direction = single_row(&file, "=IFCDIRECTION((2.0,-3.0,-5.0))");
        let origin = single_row(&file, "=IFCCARTESIANPOINT((4.5,-1.25,2.0))");
        assert!(profile.ends_with(",1.375,0.875);"));
        assert!(sweep.contains(&format!("=IFCEXTRUDEDAREASOLID({},", id_for_row(profile))));
        assert!(sweep.ends_with(&format!(",{},3.75);", id_for_row(direction))));
        assert!(a[5].contains(&format!(
            "({ctx},'Reference','SweptSolid',({}));",
            id_for_row(sweep)
        )));
        let solid_frame_id = sweep.split(',').nth(1).unwrap();
        assert!(row_for_id(&file, solid_frame_id)
            .contains(&format!("=IFCAXIS2PLACEMENT3D({},", id_for_row(origin))));
        assert!(!file.contains("=IFCMATERIAL("));
        assert!(!file.contains("=IFCRELASSOCIATESMATERIAL("));
        assert_eq!(file.matches("=IFCPRODUCTDEFINITIONSHAPE(").count(), 2);

        for null in [true, false] {
            if null {
                input["objects"][0]["reference_swept_solid"] = Value::Null;
            } else {
                input["objects"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("reference_swept_solid");
            }
            let old = export(&source(unit, &input)).unwrap();
            let (old_pds, old_a) = pds_rows(&old, "IFCBEAM", A);
            assert_eq!(id_for_row(pds), id_for_row(old_pds));
            assert_eq!(&a[..5], old_a.as_slice());
            assert_eq!(
                pds_rows(&file, "IFCBUILDINGELEMENTPROXY", B),
                pds_rows(&old, "IFCBUILDINGELEMENTPROXY", B)
            );
            assert_eq!(single_row(&old, "=IFCEXTRUDEDAREASOLID("), sweep);
            assert_eq!(
                single_row(&old, "=IFCPRESENTATIONLAYERASSIGNMENT("),
                single_row(&file, "=IFCPRESENTATIONLAYERASSIGNMENT(")
            );
            let placements = |s: &str| {
                s.lines()
                    .filter(|l| l.contains("=IFCLOCALPLACEMENT("))
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            };
            assert_eq!(placements(&old), placements(&file));
        }
    }
}

#[test]
fn preserves_omitted_placements_and_emits_reference_role_without_other_attachments() {
    let mut input = rejectable_owner();
    for idx in [0, 1] {
        input["ifc_records"][idx]["fields"]
            .as_object_mut()
            .unwrap()
            .remove("Position");
    }
    let file = export(&source("m", &input)).unwrap();
    let (_, a) = pds_rows(&file, "IFCBEAM", A);
    assert_eq!(a.len(), 2);
    assert!(a[0].contains(",'Body','Tessellation',("));
    let context = single_row(
        &file,
        "=IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Reference','Model',",
    );
    assert!(a[1].contains(&format!(
        "({},'Reference','SweptSolid',(",
        id_for_row(context)
    )));
    let raw = single_row(&file, "=IFCEXTRUDEDAREASOLID(");
    let profile = single_row(&file, "=IFCRECTANGLEPROFILEDEF(");
    assert!(raw.contains(&format!("({},{},", id_for_row(profile), "$")));
    assert!(profile.ends_with("(.AREA.,'Authored rectangle',$,1.375,0.875);"));
    assert!(!file.contains("=IFCMATERIAL("));
    assert!(!file.contains(",'Reference','Curve3D',("));
    assert!(!file.contains("=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Plan',"));
}

#[test]
fn solid_and_material_profiles_reuse_exact_authored_id_without_geometry_matching() {
    let mut input = model();
    input["materials"] = json!([{"key":"steel","name":"Authored steel"}]);
    input["material_profile_sets"] = json!([{
        "name":"Section profiles","object_ids":[A],
        "profiles":[{"profile":{"ref":"rectangle"},"material_key":"steel"}]
    }]);
    let mut same_values = input["ifc_records"][1].clone();
    same_values["key"] = json!("twin-profile");
    input["ifc_records"]
        .as_array_mut()
        .unwrap()
        .push(same_values);
    for substitute in [false, true] {
        if substitute {
            input["ifc_records"][0]["fields"]["SweptArea"] = json!({"ref":"twin-profile"});
        }
        let file = export(&source("m", &input)).unwrap();
        let profiles = file
            .lines()
            .filter(|s| s.contains("=IFCRECTANGLEPROFILEDEF("))
            .collect::<Vec<_>>();
        assert_eq!(profiles.len(), 2);
        assert_eq!(
            profiles[0].split_once('=').unwrap().1,
            profiles[1].split_once('=').unwrap().1
        );
        let shape = single_row(&file, "=IFCEXTRUDEDAREASOLID(");
        let mat = single_row(&file, "=IFCMATERIALPROFILE(");
        assert!(shape.contains(&format!(
            "=IFCEXTRUDEDAREASOLID({},",
            id_for_row(profiles[usize::from(substitute)])
        )));
        assert!(mat.contains(&format!(",{},$,$);", id_for_row(profiles[0]))));
        assert_eq!(file.matches("=IFCMATERIAL(").count(), 1);
    }
}

#[test]
fn rejects_metadata_only_non_product_and_reference_only_owners() {
    let mut group = rejectable_owner();
    group["objects"][0]["ifc_class"] = json!("IfcGroup");
    let error = export(&source("m", &group)).expect_err("not an IFC Product");
    assert!(
        error.contains("reference_swept_solid") && error.contains("IFC Product"),
        "{error}"
    );

    let mut metadata = rejectable_owner();
    metadata["objects"][0]
        .as_object_mut()
        .unwrap()
        .remove("select");
    let error = export(&source("m", &metadata)).expect_err("no evaluated occurrence");
    assert!(error.contains("reference_swept_solid"), "{error}");

    let mut opening = rejectable_owner();
    opening["objects"][0]["ifc_class"] = json!("IfcOpeningElement");
    opening["openings"] = json!([{"id":A,"host_id":B,"mode":"REFERENCE"}]);
    let error = export(&source("m", &opening)).expect_err("no existing Body");
    assert!(
        error.contains("reference_swept_solid") && error.contains("existing Body"),
        "{error}"
    );
}

#[test]
fn invalid_depth_fails_atomically_through_cli_even_with_existing_reference_curves() {
    let file = std::env::temp_dir().join(format!(
        "sculta-sweep-invalid-{}-{}.ifc",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
    ));
    let mut input = model();
    input["ifc_records"][0]["fields"]["Depth"] = json!(0);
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
        .write_all(source("m", &input).as_bytes())
        .unwrap();
    let out = cmd.wait_with_output().unwrap();
    assert!(!out.status.success());
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(
        error.contains("reference_swept_solid") && error.contains("Depth"),
        "{error}"
    );
    assert!(!file.exists());
}
