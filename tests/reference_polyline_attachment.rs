use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};

const A: &str = "0000000000000000001001";
const B: &str = "0000000000000000001002";
const PROJECT: &str = "0000000000000000001003";

fn data() -> Value {
    json!({
        "project":{"id":PROJECT},
        "objects":[
            {"select":{"kind":"part","name":"part_a"},"id":A,
             "placement":{"origin":[10,20,3],"rotation_deg":29},
             "bounding_box":{"ref":"bounds-box"},
             "reference_polyline":{"ref":"line-a"}},
            {"select":{"kind":"part","name":"part_b"},"id":B}
        ],
        "curve_representations":[
            {"element_id":A,"identifier":"Axis","curves":[{"kind":"IfcPolyline","points":[[-1,0],[2,0]]}]},
            {"element_id":A,"identifier":"FootPrint","curves":[{"kind":"IfcPolyline","points":[[2,0],[2,3],[-1,3],[-1,0],[2,0]]}]},
            {"element_id":B,"identifier":"Reference","curves":[{"kind":"IfcPolyline","points":[[0,0,0],[1,1,1]]}]}
        ],
        "presentation_layers":[{"name":"Source bodies","product_ids":[A,B]}],
        "ifc_records":[
            {"entity":"IfcBoundingBox","key":"bounds-box","fields":{
                "Corner":{"ref":"bounds-corner"},"XDim":2.5,"YDim":3.75,"ZDim":0.95
            }},
            {"entity":"IfcCartesianPoint","key":"bounds-corner","fields":{"Coordinates":[-0.125,-0.75,0.5]}},
            {"entity":"IfcPolyline","key":"line-a","fields":{"Points":[{"ref":"end-a"},{"ref":"end-c"},{"ref":"end-b"},{"ref":"end-a"}]}},
            {"entity":"IfcCartesianPoint","key":"end-b","fields":{"Coordinates":[0.125,-1.25,2.5]}},
            {"entity":"IfcCartesianPoint","key":"end-a","fields":{"Coordinates":[-2.125,8.5,4.0]}},
            {"entity":"IfcCartesianPoint","key":"end-c","fields":{"Coordinates":[1.125,2.75,-1.0]}}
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
        export_scene_ifc_with_data(&scene, &data, "reference.ifc")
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

fn pds_rows<'a>(file: &'a str, guid: &str) -> (&'a str, Vec<&'a str>) {
    let product = single_row(file, &format!("=IFCBUILDINGELEMENTPROXY('{guid}',"));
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

fn remove_reference_attachment(data: &mut Value) {
    data["objects"][0]
        .as_object_mut()
        .unwrap()
        .remove("reference_polyline");
}

#[test]
fn attaches_box_and_reference_polyline_without_duplicating_native_context_or_changing_values() {
    for unit in ["m", "mm", "ft"] {
        let model = data();
        let exported = export(&source(unit, &model)).expect("native box and Reference together");
        let (pds, shape) = pds_rows(&exported, A);
        assert_eq!(shape.len(), 5);
        for (row, rep) in shape.iter().zip([
            ",'Body','Tessellation',(",
            ",'Axis','Curve2D',(",
            ",'FootPrint','GeometricCurveSet',(",
            ",'Box','BoundingBox',(",
            ",'Reference','Curve3D',(",
        ]) {
            assert!(row.contains(rep), "expected {rep} in {row}");
        }
        let b = pds_rows(&exported, B).1;
        assert_eq!(b.len(), 2);
        assert!(b[0].contains(",'Body','Tessellation',("));
        assert!(b[1].contains(",'Reference','Curve3D',("));
        let context = single_row(
            &exported,
            "=IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Reference','Model',",
        );
        let model_ctx = single_row(&exported, "=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',");
        assert!(context.ends_with(&format!(
            "*,*,*,*,{},$,.MODEL_VIEW.,$);",
            id_for_row(model_ctx)
        )));
        assert!(b[1].starts_with(&format!(
            "{}=IFCSHAPEREPRESENTATION({},",
            id_for_row(b[1]),
            id_for_row(context)
        )));
        let end_a = id_for_row(single_row(
            &exported,
            "=IFCCARTESIANPOINT((-2.125,8.5,4.0))",
        ));
        let end_b = id_for_row(single_row(
            &exported,
            "=IFCCARTESIANPOINT((0.125,-1.25,2.5))",
        ));
        let end_c = id_for_row(single_row(
            &exported,
            "=IFCCARTESIANPOINT((1.125,2.75,-1.0))",
        ));
        let trace = format!("=IFCPOLYLINE(({end_a},{end_c},{end_b},{end_a}));");
        let line = single_row(&exported, &trace);
        assert!(shape[4].ends_with(&format!(
            "({},'Reference','Curve3D',({}));",
            id_for_row(context),
            id_for_row(line)
        )));
        assert_eq!(exported.matches("=IFCLOCALPLACEMENT(").count(), 2);
        assert_eq!(exported.matches("=IFCPRODUCTDEFINITIONSHAPE(").count(), 2);

        let mut no_attachment = model;
        remove_reference_attachment(&mut no_attachment);
        let b09 = export(&source(unit, &no_attachment)).unwrap();
        let (reference_pds, reference_reps) = pds_rows(&b09, A);
        assert_eq!(id_for_row(pds), id_for_row(reference_pds));
        assert_eq!(&shape[..4], reference_reps.as_slice());
        assert_eq!(pds_rows(&b09, B), pds_rows(&exported, B));
        assert_eq!(single_row(&b09, &trace), line);
        assert_eq!(
            single_row(&exported, "=IFCPRESENTATIONLAYERASSIGNMENT("),
            single_row(&b09, "=IFCPRESENTATIONLAYERASSIGNMENT(")
        );
        let old_frames: Vec<_> = b09
            .lines()
            .filter(|r| r.contains("=IFCLOCALPLACEMENT("))
            .collect();
        let frames: Vec<_> = exported
            .lines()
            .filter(|r| r.contains("=IFCLOCALPLACEMENT("))
            .collect();
        assert_eq!(frames, old_frames);
    }
}

#[test]
fn creates_one_late_reference_context_without_requiring_any_native_curve_annotations() {
    let mut model = data();
    model["objects"][0]
        .as_object_mut()
        .unwrap()
        .remove("bounding_box");
    model
        .as_object_mut()
        .unwrap()
        .remove("curve_representations");
    let file = export(&source("m", &model)).unwrap();
    let a = pds_rows(&file, A).1;
    let b = pds_rows(&file, B).1;
    assert_eq!(a.len(), 2);
    assert_eq!(b.len(), 1);
    let context = single_row(
        &file,
        "=IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Reference','Model',",
    );
    assert!(a[1].starts_with(&format!(
        "{}=IFCSHAPEREPRESENTATION({},'Reference','Curve3D',",
        id_for_row(a[1]),
        id_for_row(context)
    )));
    assert!(!file.contains(",'Box','BoundingBox',("));
}

#[test]
fn null_and_absent_preserve_the_optional_b09_box_path_and_raw_rows() {
    let mut null = data();
    null["objects"][0]["reference_polyline"] = Value::Null;
    let mut absent = null.clone();
    remove_reference_attachment(&mut absent);
    let left = export(&source("m", &null)).unwrap();
    let right = export(&source("m", &absent)).unwrap();
    let normalise = |text: &str| {
        let is_generated_pset = |line: &str| {
            line.contains("=IFCPROPERTYSET('")
                && (line.contains(",'ScultaSourceAppearance',")
                    || line.contains(",'ScultaSourceGeometry',"))
        };
        let generated_rel_targets = text
            .lines()
            .filter(|line| is_generated_pset(line))
            .map(id_for_row)
            .map(|id| format!(",{id});"))
            .collect::<Vec<_>>();
        text.lines()
            .map(|line| {
                if line.starts_with("FILE_NAME(") {
                    let (p, rest) = line.split_once(",'").unwrap();
                    let (_, suffix) = rest.split_once("',").unwrap();
                    format!("{p},'<utc>',{suffix}")
                } else if line.contains("=IFCRELDECLARES('")
                    || is_generated_pset(line)
                    || (line.contains("=IFCRELDEFINESBYPROPERTIES('")
                        && generated_rel_targets
                            .iter()
                            .any(|target| line.ends_with(target)))
                {
                    let (prefix, rest) = line.split_once("('").unwrap();
                    let (_, suffix) = rest.split_once("',").unwrap();
                    format!("{prefix}('<generated>',{suffix}")
                } else {
                    line.to_owned()
                }
            })
            .collect::<Vec<_>>()
    };
    let rows = normalise(&left);
    let reference = normalise(&right);
    assert_eq!(rows.len(), reference.len());
    for (a, b) in rows.iter().zip(reference) {
        assert_eq!(*a, b);
    }
    assert!(left.contains(",'Box','BoundingBox',("));
    assert_eq!(left.matches(",'Reference','Curve3D',(").count(), 1); // only B's native curve
}

#[test]
fn rejects_ineligible_owners_without_generating_shape_or_placement() {
    let basic = || {
        let mut model = data();
        model["objects"][0]
            .as_object_mut()
            .unwrap()
            .remove("bounding_box");
        model
            .as_object_mut()
            .unwrap()
            .remove("curve_representations");
        model.as_object_mut().unwrap().remove("presentation_layers");
        model
    };
    let mut group = basic();
    group["objects"][0]["ifc_class"] = json!("IfcGroup");
    let error = export(&source("m", &group)).expect_err("not an IFC Product");
    assert!(
        error.contains("reference_polyline") && error.contains("IFC Product"),
        "{error}"
    );

    let mut metadata = basic();
    metadata["objects"][0]
        .as_object_mut()
        .unwrap()
        .remove("select");
    metadata["objects"][0]["ifc_class"] = json!("IfcBuildingElementProxy");
    let error = export(&source("m", &metadata)).expect_err("not evaluated");
    assert!(error.contains("reference_polyline"), "{error}");

    let mut opening = basic();
    opening["objects"][0]["ifc_class"] = json!("IfcOpeningElement");
    opening["openings"] = json!([{"id":A,"host_id":B,"mode":"REFERENCE"}]);
    let error = export(&source("m", &opening)).expect_err("no existing Body");
    assert!(
        error.contains("reference_polyline") && error.contains("existing Body"),
        "{error}"
    );
}

#[test]
fn merges_every_same_owner_native_reference_item_with_the_authored_raw_item() {
    let mut model = data();
    model["curve_representations"][2]["element_id"] = json!(A);
    model["curve_representations"][2]["curves"]
        .as_array_mut()
        .unwrap()
        .push(json!({"kind":"IfcCircle","center":[1,2,-3],"radius":1.5}));
    model["curve_representations"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "element_id":A,"identifier":"Reference","curves":[
                {"kind":"IfcIndexedPolyCurve","points":[[1,8,2],[-1,1,2]],"self_intersect":false}
            ]
        }));

    let file = export(&source("m", &model)).unwrap();
    let (definition, rows) = pds_rows(&file, A);
    assert_eq!(rows.len(), 5);
    assert_eq!(pds_rows(&file, B).1.len(), 1);
    let reference = single_row(&file, ",'Reference','Curve3D',(");
    assert_eq!(reference, rows[3]);
    let items = |row: &str| {
        row.split_once(",'Reference','Curve3D',(")
            .unwrap()
            .1
            .trim_end_matches("));")
            .split(',')
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let merged = items(reference);
    assert_eq!(merged.len(), 4);

    let mut prior = model;
    remove_reference_attachment(&mut prior);
    let baseline = export(&source("m", &prior)).unwrap();
    let (baseline_definition, baseline_rows) = pds_rows(&baseline, A);
    assert_eq!(baseline_rows.len(), 6);
    assert_eq!(id_for_row(definition), id_for_row(baseline_definition));
    assert_eq!(&rows[..3], &baseline_rows[..3]);
    assert_eq!(rows[4], baseline_rows[5]); // original Box wrapper
    assert_eq!(id_for_row(reference), id_for_row(baseline_rows[3]));
    let mut original_native_items = items(baseline_rows[3]);
    original_native_items.extend(items(baseline_rows[4]));
    assert_eq!(&merged[..3], original_native_items);
    for (id, kind) in
        original_native_items
            .iter()
            .zip(["IFCPOLYLINE", "IFCCIRCLE", "IFCINDEXEDPOLYCURVE"])
    {
        let row = row_for_id(&file, id);
        assert!(row.contains(&format!("={kind}(")), "{row}");
        assert_eq!(row_for_id(&baseline, id), row);
    }

    let end_a = id_for_row(single_row(&file, "=IFCCARTESIANPOINT((-2.125,8.5,4.0))"));
    let end_b = id_for_row(single_row(&file, "=IFCCARTESIANPOINT((0.125,-1.25,2.5))"));
    let end_c = id_for_row(single_row(&file, "=IFCCARTESIANPOINT((1.125,2.75,-1.0))"));
    let trace = format!("=IFCPOLYLINE(({end_a},{end_c},{end_b},{end_a}));");
    let raw = single_row(&file, &trace);
    assert_eq!(single_row(&baseline, &trace), raw);
    assert_eq!(merged[3], id_for_row(raw));
}

#[test]
fn malformed_raw_reference_is_not_discarded_when_a_native_reference_exists() {
    let file = std::env::temp_dir().join(format!(
        "sculta-reference-invalid-{}-{}.ifc",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
    ));
    let mut model = data();
    model["curve_representations"][2]["element_id"] = json!(A);
    model["objects"][0]["reference_polyline"]["ref"] = json!("bad-polyline-key");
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
        .write_all(source("m", &model).as_bytes())
        .unwrap();
    let out = cmd.wait_with_output().unwrap();
    assert!(!out.status.success());
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(
        error.contains("reference_polyline")
            && error.contains("bad-polyline-key")
            && error.contains(A),
        "{error}"
    );
    assert!(!file.exists());
}
