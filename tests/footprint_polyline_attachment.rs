use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};

const A: &str = "0000000000000000001101";
const B: &str = "0000000000000000001102";
const PROJECT: &str = "0000000000000000001103";

fn model() -> Value {
    json!({
        "project":{"id":PROJECT},
        "objects":[
            {"select":{"kind":"part","name":"part_a"},"id":A,
             "placement":{"origin":[10,20,3],"rotation_deg":90},
             "bounding_box":{"ref":"bounds-box"},
             "reference_polyline":{"ref":"line"},
             "footprint_polyline":{"ref":"plan"}},
            {"select":{"kind":"part","name":"part_b"},"id":B}
        ],
        "curve_representations":[
            {"element_id":A,"identifier":"Axis","curves":[{"kind":"IfcPolyline","points":[[-1,0],[2,0]]}]},
            {"element_id":B,"identifier":"FootPrint","curves":[{"kind":"IfcCircle","center":[2,1],"radius":1}]}
        ],
        "presentation_layers":[{"name":"Source bodies","product_ids":[A,B]}],
        "ifc_records":[
            {"entity":"IfcBoundingBox","key":"bounds-box","fields":{
                "Corner":{"ref":"bounds-corner"},"XDim":2.5,"YDim":3.75,"ZDim":0.95
            }},
            {"entity":"IfcCartesianPoint","key":"bounds-corner","fields":{"Coordinates":[-0.125,-0.75,0.5]}},
            {"entity":"IfcPolyline","key":"line","fields":{"Points":[{"ref":"bounds-corner"},{"ref":"line-end"}]}},
            {"entity":"IfcCartesianPoint","key":"line-end","fields":{"Coordinates":[1.25,2.25,0.75]}},
            {"entity":"IfcPolyline","key":"plan","fields":{"Points":[{"ref":"plane-a"},{"ref":"plane-c"},{"ref":"plane-b"}]}},
            {"entity":"IfcCartesianPoint","key":"plane-b","fields":{"Coordinates":[-0.25,1.25]}},
            {"entity":"IfcCartesianPoint","key":"plane-a","fields":{"Coordinates":[-2.125,8.5]}},
            {"entity":"IfcCartesianPoint","key":"plane-c","fields":{"Coordinates":[1.125,2.75]}}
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
        export_scene_ifc_with_data(&scene, &data, "footprint.ifc")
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

fn shape_items(row: &str) -> Vec<&str> {
    row.rsplit_once(",(")
        .unwrap()
        .1
        .trim_end_matches("));")
        .split(',')
        .collect()
}

fn plane_curve(file: &str, closed: bool) -> &str {
    let a = id_for_row(single_row(file, "=IFCCARTESIANPOINT((-2.125,8.5))"));
    let b = id_for_row(single_row(file, "=IFCCARTESIANPOINT((-0.25,1.25))"));
    let c = id_for_row(single_row(file, "=IFCCARTESIANPOINT((1.125,2.75))"));
    let ids = if closed {
        format!("{a},{c},{b},{a}")
    } else {
        format!("{a},{c},{b}")
    };
    single_row(file, &format!("=IFCPOLYLINE(({ids}));"))
}

fn plan_context(file: &str) -> &str {
    let model = single_row(file, "=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,");
    let plan = single_row(file, "=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Plan',2,");
    let project = single_row(file, "=IFCPROJECT(");
    assert!(project.contains(&format!("({},{}),", id_for_row(model), id_for_row(plan))));
    let footprint = single_row(
        file,
        "=IFCGEOMETRICREPRESENTATIONSUBCONTEXT('FootPrint','Plan',",
    );
    assert!(footprint.ends_with(&format!("*,*,*,*,{},$,.PLAN_VIEW.,$);", id_for_row(plan))));
    id_for_row(footprint)
}

fn remove_attachment(model: &mut Value) {
    model["objects"][0]
        .as_object_mut()
        .unwrap()
        .remove("footprint_polyline");
}

#[test]
fn attaches_open_or_closed_exact_2d_items_without_second_unit_conversion() {
    for unit in ["m", "mm", "ft"] {
        for closed in [false, true] {
            let mut input = model();
            if closed {
                input["ifc_records"][4]["fields"]["Points"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"ref":"plane-a"}));
            }
            let file = export(&source(unit, &input)).unwrap();
            let ctx = plan_context(&file);
            let (pds, a) = pds_rows(&file, A);
            let (_, b) = pds_rows(&file, B);
            assert_eq!(a.len(), 5);
            for (row, rep) in a.iter().zip([
                ",'Body','Tessellation',(",
                ",'Axis','Curve2D',(",
                ",'Box','BoundingBox',(",
                ",'Reference','Curve3D',(",
                ",'FootPrint','GeometricCurveSet',(",
            ]) {
                assert!(row.contains(rep), "expected {rep} in {row}");
            }
            let raw = plane_curve(&file, closed);
            assert!(a[4].contains(&format!(
                "({ctx},'FootPrint','GeometricCurveSet',({}));",
                id_for_row(raw)
            )));
            assert_eq!(b.len(), 2);
            assert!(b[1].contains(&format!("({ctx},'FootPrint','GeometricCurveSet',(")));
            assert_eq!(file.matches("=IFCLOCALPLACEMENT(").count(), 2);
            assert_eq!(file.matches("=IFCPRODUCTDEFINITIONSHAPE(").count(), 2);

            remove_attachment(&mut input);
            let old = export(&source(unit, &input)).unwrap();
            let (old_pds, old_a) = pds_rows(&old, A);
            assert_eq!(id_for_row(pds), id_for_row(old_pds));
            assert_eq!(&a[..4], old_a.as_slice());
            assert_eq!(pds_rows(&file, B), pds_rows(&old, B));
            assert_eq!(raw, plane_curve(&old, closed)); // Same raw item can remain unattached.
            assert_eq!(
                single_row(&file, "=IFCPRESENTATIONLAYERASSIGNMENT("),
                single_row(&old, "=IFCPRESENTATIONLAYERASSIGNMENT(")
            );
            let placements = |s: &str| {
                s.lines()
                    .filter(|l| {
                        l.contains("=IFCLOCALPLACEMENT(") || l.contains("=IFCAXIS2PLACEMENT3D(")
                    })
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            };
            assert_eq!(placements(&file), placements(&old));
        }
    }
}

#[test]
fn merged_footprint_keeps_every_native_curve_group_and_first_slot() {
    let mut input = model();
    input["curve_representations"][1]["element_id"] = json!(A);
    input["curve_representations"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "element_id":A,"identifier":"FootPrint","curves":[
                {"kind":"IfcPolyline","points":[[2,0],[2,3],[-1,3],[-1,0],[2,0]]},
                {"kind":"IfcEllipse","center":[1,2],"semi_axis1":2,"semi_axis2":1}
            ]
        }));
    let file = export(&source("m", &input)).unwrap();
    let context = plan_context(&file);
    let (definition, rows) = pds_rows(&file, A);
    assert_eq!(rows.len(), 5);
    assert_eq!(pds_rows(&file, B).1.len(), 1);
    let foot = single_row(&file, ",'FootPrint','GeometricCurveSet',(");
    assert_eq!(foot, rows[2]);
    assert!(foot.contains(&format!("({context},'FootPrint'")));
    let items = shape_items(foot);
    assert_eq!(items.len(), 3);

    remove_attachment(&mut input);
    let before = export(&source("m", &input)).unwrap();
    let (previous_definition, previous_rows) = pds_rows(&before, A);
    assert_eq!(previous_rows.len(), 6);
    assert_eq!(id_for_row(definition), id_for_row(previous_definition));
    assert_eq!(&rows[..2], &previous_rows[..2]);
    assert_eq!(&rows[3..], &previous_rows[4..]);
    assert_eq!(id_for_row(foot), id_for_row(previous_rows[2]));
    assert_eq!(shape_items(previous_rows[2]), &items[..1]);
    assert_eq!(shape_items(previous_rows[3]), &items[1..2]);
    for &id in &items[..2] {
        assert!(row_for_id(&file, id).contains("=IFCGEOMETRICCURVESET("));
        assert_eq!(row_for_id(&file, id), row_for_id(&before, id));
    }
    assert_eq!(items[2], id_for_row(plane_curve(&file, false)));
}

#[test]
fn materializes_plan_only_for_non_null_native_or_raw_footprint() {
    let mut input = model();
    input
        .as_object_mut()
        .unwrap()
        .remove("curve_representations");
    let file = export(&source("m", &input)).unwrap();
    assert!(pds_rows(&file, A)
        .1
        .last()
        .unwrap()
        .contains(&format!("({},'FootPrint',", plan_context(&file))));
    assert_eq!(file.matches("=IFCGEOMETRICCURVESET(").count(), 0);
    for null in [false, true] {
        if null {
            input["objects"][0]["footprint_polyline"] = Value::Null;
        } else {
            remove_attachment(&mut input);
        }
        let older = export(&source("m", &input)).unwrap();
        assert!(!older.contains("=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Plan',"));
        assert!(!older.contains(",'FootPrint','GeometricCurveSet',("));
        assert!(older.contains("=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,"));
        assert!(older.contains(",'Reference','Curve3D',("));
        plane_curve(&older, false);
    }
}

#[test]
fn rejects_metadata_only_non_product_and_reference_only_owners() {
    let basic = || {
        let mut input = model();
        let a = input["objects"][0].as_object_mut().unwrap();
        a.remove("bounding_box");
        a.remove("reference_polyline");
        input
            .as_object_mut()
            .unwrap()
            .remove("curve_representations");
        input.as_object_mut().unwrap().remove("presentation_layers");
        input
    };
    let mut group = basic();
    group["objects"][0]["ifc_class"] = json!("IfcGroup");
    let error = export(&source("m", &group)).expect_err("not an IFC Product");
    assert!(
        error.contains("footprint_polyline") && error.contains("IFC Product"),
        "{error}"
    );

    let mut metadata = basic();
    metadata["objects"][0]
        .as_object_mut()
        .unwrap()
        .remove("select");
    metadata["objects"][0]["ifc_class"] = json!("IfcBuildingElementProxy");
    let error = export(&source("m", &metadata)).expect_err("no evaluated occurrence");
    assert!(error.contains("footprint_polyline"), "{error}");

    let mut opening = basic();
    opening["objects"][0]["ifc_class"] = json!("IfcOpeningElement");
    opening["openings"] = json!([{"id":A,"host_id":B,"mode":"REFERENCE"}]);
    let error = export(&source("m", &opening)).expect_err("no existing Body");
    assert!(
        error.contains("footprint_polyline") && error.contains("existing Body"),
        "{error}"
    );
}

#[test]
fn invalid_mixed_dimension_raw_polyline_produces_no_output_even_with_native_footprint() {
    let file = std::env::temp_dir().join(format!(
        "sculta-footprint-invalid-{}-{}.ifc",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
    ));
    let mut input = model();
    input["curve_representations"][1]["element_id"] = json!(A);
    input["ifc_records"][7]["fields"]["Coordinates"] = json!([1.125, 2.75, -1.0]);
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
        error.contains("footprint_polyline.Points[1].Coordinates") && error.contains("exactly two"),
        "{error}"
    );
    assert!(!file.exists());
}

fn indexed_plan_model(closed: bool) -> Value {
    let mut model = model();
    let mut points = vec![[5.125, -2.0], [-4.25, 2.0], [1.25, 0.0]];
    let mut tags = vec!["east", "west", "edge"];
    if closed {
        points.push(points[0]);
        tags.push("survey-close");
    }
    model["ifc_records"][4] = json!({
        "entity":"IfcIndexedPolyCurve","key":"plan",
        "fields":{"Points":{"ref":"survey-points"},"SelfIntersect":false}
    });
    model["ifc_records"].as_array_mut().unwrap().extend([
        json!({
            "entity":"IfcCartesianPointList2D","key":"survey-points",
            "fields":{"CoordList":points,"TagList":tags}
        }),
        json!({
            "entity":"IfcPresentationLayerAssignment","key":"survey-layer",
            "fields":{"Name":"Survey plan","AssignedItems":[{"ref":"plan"}],"Identifier":"SURVEY-1"}
        }),
    ]);
    model
}

fn survey_curve<'a>(file: &'a str, coordinates: &str, tags: &str, flag: &str) -> &'a str {
    let points = single_row(
        file,
        &format!("=IFCCARTESIANPOINTLIST2D({coordinates},{tags});"),
    );
    let id = id_for_row(single_row(
        file,
        &format!("=IFCINDEXEDPOLYCURVE({},$,{flag});", id_for_row(points)),
    ));
    let layer = single_row(file, "=IFCPRESENTATIONLAYERASSIGNMENT('Survey plan'");
    assert!(
        layer.ends_with(&format!("$,({id}),'SURVEY-1');")),
        "{layer}"
    );
    id
}

#[test]
fn attaches_the_same_tagged_open_or_closed_curve_in_project_units() {
    for unit in ["m", "mm", "ft"] {
        for closed in [false, true] {
            let mut input = indexed_plan_model(closed);
            let shape = if closed {
                input["ifc_records"][4]["fields"]["Segments"] = Value::Null;
                input["ifc_records"][4]["fields"]["SelfIntersect"] = Value::Null;
                (
                    "((5.125,-2.0),(-4.25,2.0),(1.25,0.0),(5.125,-2.0))",
                    "('east','west','edge','survey-close')",
                    "$",
                )
            } else {
                (
                    "((5.125,-2.0),(-4.25,2.0),(1.25,0.0))",
                    "('east','west','edge')",
                    ".F.",
                )
            };
            let current = export(&source(unit, &input)).unwrap();
            let id = survey_curve(&current, shape.0, shape.1, shape.2);
            let ctx = plan_context(&current);
            let (_, rows) = pds_rows(&current, A);
            let (foot, original_rows) = rows.split_last().unwrap();
            assert!(foot.contains(&format!("({ctx},'FootPrint','GeometricCurveSet',({id}));")));
            remove_attachment(&mut input);
            let old = export(&source(unit, &input)).unwrap();
            assert_eq!(id, survey_curve(&old, shape.0, shape.1, shape.2));
            assert_eq!(row_for_id(&current, id), row_for_id(&old, id));
            assert_eq!(original_rows, pds_rows(&old, A).1.as_slice());
            assert_eq!(pds_rows(&current, B), pds_rows(&old, B));
        }
    }
}

#[test]
fn merges_the_existing_curve_and_preserves_a_supplied_true_flag() {
    let mut input = indexed_plan_model(true);
    input["ifc_records"][4]["fields"]["SelfIntersect"] = json!(true);
    input["ifc_records"][8]["fields"]["CoordList"] = json!([
        [5.125, -2.0],
        [-4.25, 2.0],
        [5.125, 2.0],
        [-4.25, -2.0],
        [5.125, -2.0]
    ]);
    input["ifc_records"][8]["fields"]["TagList"] =
        json!(["east", "west", "up", "down", "survey-close"]);
    input["curve_representations"][1]["element_id"] = json!(A);
    let current = export(&source("m", &input)).unwrap();
    let id = survey_curve(
        &current,
        "((5.125,-2.0),(-4.25,2.0),(5.125,2.0),(-4.25,-2.0),(5.125,-2.0))",
        "('east','west','up','down','survey-close')",
        ".T.",
    );
    let plan = single_row(&current, ",'FootPrint','GeometricCurveSet',(");
    let items = shape_items(plan);
    assert_eq!(items.len(), 2);
    assert_eq!(items[1], id);
    remove_attachment(&mut input);
    let old = export(&source("m", &input)).unwrap();
    let old_plan = single_row(&old, ",'FootPrint','GeometricCurveSet',(");
    assert_eq!(id_for_row(plan), id_for_row(old_plan));
    assert_eq!(&items[..1], shape_items(old_plan));
    assert_eq!(row_for_id(&current, items[0]), row_for_id(&old, items[0]));
    assert_eq!(row_for_id(&current, id), row_for_id(&old, id));
}

#[test]
fn refuses_nonrepresentable_indexed_plan_aliases_without_changing_other_routes() {
    let mut arc = indexed_plan_model(false);
    arc["ifc_records"][4]["fields"]["Segments"] = json!([{"as":"IfcArcIndex","value":[1,2,3]}]);
    arc["ifc_records"][8]["fields"]["CoordList"] = json!([[0, 0], [1, 0], [2, 0]]);
    let error =
        export(&source("m", &arc)).expect_err("three collinear points do not define an arc");
    assert!(
        error.contains("footprint_polyline.Segments[0]") && error.contains("collinear"),
        "{error}"
    );
    remove_attachment(&mut arc);
    assert!(export(&source("m", &arc))
        .unwrap()
        .contains("IFCARCINDEX((1,2,3))"));

    let mut dimension = indexed_plan_model(false);
    dimension["ifc_records"][8]["entity"] = json!("IfcCartesianPointList3D");
    dimension["ifc_records"][8]["fields"]["CoordList"] =
        json!([[5.125, -2, 7], [-4.25, 2, 7], [1.25, 0, 9]]);
    let error = export(&source("m", &dimension)).unwrap_err();
    assert!(
        error.contains("footprint_polyline.Points") && error.contains("IfcCartesianPointList2D"),
        "{error}"
    );
    remove_attachment(&mut dimension);
    assert!(export(&source("m", &dimension))
        .unwrap()
        .contains("IFCCARTESIANPOINTLIST3D(((5.125,-2.0,7.0)"));

    let mut missing = indexed_plan_model(false);
    missing["ifc_records"][4]["fields"]["Points"] = json!({"ref":"missing"});
    let error = export(&source("m", &missing)).unwrap_err();
    assert!(
        error.contains("footprint_polyline.Points") && error.contains("missing"),
        "{error}"
    );

    let mut wrong_shape = indexed_plan_model(false);
    wrong_shape["ifc_records"][8]["fields"]["CoordList"][1] = json!([1.5, 2.5, 3.5]);
    let error = export(&source("m", &wrong_shape)).unwrap_err();
    assert!(
        error.contains("footprint_polyline.Points.CoordList[1]") && error.contains("exactly two"),
        "{error}"
    );

    let mut short = indexed_plan_model(false);
    short["ifc_records"][8]["fields"]["CoordList"] = json!([[5.125, -2]]);
    short["ifc_records"][8]["fields"]["TagList"] = json!(["east"]);
    let error = export(&source("m", &short)).unwrap_err();
    assert!(
        error.contains("footprint_polyline.Points.CoordList") && error.contains("at least two"),
        "{error}"
    );
}

#[test]
fn checks_exact_authored_decimal_only_for_the_selected_indexed_plan() {
    let script =
        source("m", &indexed_plan_model(false)).replacen("5.125", "5.12500000000000000000001", 1);
    let error = export(&script).unwrap_err();
    assert!(
        error.contains("ifc_records[8].fields.CoordList[0][0]")
            && error.contains("without changing its value"),
        "{error}"
    );

    let mut raw = indexed_plan_model(false);
    remove_attachment(&mut raw);
    let raw = source("m", &raw).replacen("5.125", "5.12500000000000000000001", 1);
    assert!(export(&raw)
        .unwrap()
        .contains("((5.125,-2.0),(-4.25,2.0),(1.25,0.0))"));
}

#[test]
fn rejects_consecutive_coincidence_at_project_precision_only() {
    for (unit, delta, valid) in [
        ("m", 0.000000001, false),
        ("mm", 0.000001, false),
        ("m", 0.000001, true),
        ("mm", 0.001, true),
    ] {
        let mut input = indexed_plan_model(false);
        input["ifc_records"][8]["fields"]["CoordList"] = json!([[0, 0], [delta, 0], [0, 2]]);
        input["ifc_records"][4]["fields"]
            .as_object_mut()
            .unwrap()
            .remove("SelfIntersect");
        let attempt = export(&source(unit, &input));
        if valid {
            assert!(attempt
                .unwrap()
                .contains(",'FootPrint','GeometricCurveSet',("));
        } else {
            let error = attempt.unwrap_err();
            assert!(
                error.contains("footprint_polyline.Points.CoordList[1]")
                    && error.contains("coincide"),
                "{error}"
            );
        }
    }
}

fn explicit_plan_model(closed: bool) -> Value {
    let mut input = indexed_plan_model(false);
    input["ifc_records"][8]["fields"]["CoordList"] = json!([
        [3.5, 2.875],
        [0, -2.875],
        [0, 2.875],
        [3.5, -2.875],
        [12.125, -2.875],
        [12.125, -2.875]
    ]);
    input["ifc_records"][8]["fields"]["TagList"] = json!([
        "north ridge",
        "south eave",
        "north eave",
        "south ridge",
        "unused one",
        "unused two"
    ]);
    input["ifc_records"][4]["fields"]["Segments"] = json!([
        {"as":"IfcLineIndex","value":[2,4,1]},
        {"as":"IfcLineIndex","value":if closed { vec![1,3,2] } else { vec![1,3] }}
    ]);
    input
}

fn explicit_survey_curve<'a>(file: &'a str, segments: &str, flag: &str) -> &'a str {
    let points = single_row(file, "=IFCCARTESIANPOINTLIST2D(");
    let id = id_for_row(single_row(
        file,
        &format!(
            "=IFCINDEXEDPOLYCURVE({},{segments},{flag});",
            id_for_row(points)
        ),
    ));
    let layer = single_row(file, "=IFCPRESENTATIONLAYERASSIGNMENT('Survey plan'");
    assert!(
        layer.ends_with(&format!("$,({id}),'SURVEY-1');")),
        "{layer}"
    );
    id
}

#[test]
fn attaches_open_or_closed_line_index_groups_in_one_existing_footprint() {
    for unit in ["m", "mm", "ft"] {
        for closed in [false, true] {
            let mut input = explicit_plan_model(closed);
            let (segments, flag) = if closed {
                input["ifc_records"][4]["fields"]["SelfIntersect"] = Value::Null;
                ("(IFCLINEINDEX((2,4,1)),IFCLINEINDEX((1,3,2)))", "$")
            } else {
                ("(IFCLINEINDEX((2,4,1)),IFCLINEINDEX((1,3)))", ".F.")
            };
            input["curve_representations"][1]["element_id"] = json!(A);
            let current = export(&source(unit, &input)).unwrap();
            let id = explicit_survey_curve(&current, segments, flag);
            let points = single_row(&current, "=IFCCARTESIANPOINTLIST2D(");
            // The point bank does not define traversal. Even unused duplicate
            // rows and their tags stay in the same authored wire positions.
            assert!(points.contains("((3.5,2.875),(0.0,-2.875),(0.0,2.875),(3.5,-2.875),(12.125,-2.875),(12.125,-2.875))"));
            assert!(points.contains(
                "('north ridge','south eave','north eave','south ridge','unused one','unused two')"
            ));
            let foot = single_row(&current, ",'FootPrint','GeometricCurveSet',(");
            assert!(foot.contains(&format!("({},'FootPrint'", plan_context(&current))));
            let items = shape_items(foot);
            assert_eq!(items.len(), 2);
            assert_ne!(items[1], id);
            assert!(row_for_id(&current, items[1])
                .ends_with(&format!("=IFCGEOMETRICCURVESET(({id}));")));
            assert_eq!(current.matches("=IFCINDEXEDPOLYCURVE(").count(), 1);
            assert_eq!(current.matches("=IFCGEOMETRICCURVESET(").count(), 2);

            remove_attachment(&mut input);
            let old = export(&source(unit, &input)).unwrap();
            let (pds, current_reps) = pds_rows(&current, A);
            let (old_pds, old_reps) = pds_rows(&old, A);
            let old_foot = single_row(&old, ",'FootPrint','GeometricCurveSet',(");
            assert_eq!(pds, old_pds);
            assert_eq!(id_for_row(foot), id_for_row(old_foot));
            assert_eq!(shape_items(old_foot), items[..1]);
            assert_eq!(row_for_id(&current, items[0]), row_for_id(&old, items[0]));
            assert_eq!(
                current_reps
                    .iter()
                    .copied()
                    .filter(|row| *row != foot)
                    .collect::<Vec<_>>(),
                old_reps
                    .iter()
                    .copied()
                    .filter(|row| *row != old_foot)
                    .collect::<Vec<_>>()
            );
            assert_eq!(pds_rows(&current, B), pds_rows(&old, B));
            assert_eq!(
                single_row(&current, "=IFCCARTESIANPOINTLIST2D("),
                single_row(&old, "=IFCCARTESIANPOINTLIST2D(")
            );
            assert_eq!(id, explicit_survey_curve(&old, segments, flag));
            assert_eq!(row_for_id(&current, id), row_for_id(&old, id));
            assert_eq!(
                current
                    .lines()
                    .filter(|row| row.contains("=IFCLOCALPLACEMENT("))
                    .collect::<Vec<_>>(),
                old.lines()
                    .filter(|row| row.contains("=IFCLOCALPLACEMENT("))
                    .collect::<Vec<_>>()
            );
        }
    }
}

#[test]
fn attaches_authored_arc_segments_without_changing_the_existing_plan_or_body() {
    for unit in ["m", "mm", "ft"] {
        for (segments, expected) in [
            (
                json!([{"as":"IfcArcIndex","value":[2,4,1]}]),
                "(IFCARCINDEX((2,4,1)))",
            ),
            (
                json!([{"as":"IfcArcIndex","value":[2,4,1]},{"as":"IfcLineIndex","value":[1,3,2]}]),
                "(IFCARCINDEX((2,4,1)),IFCLINEINDEX((1,3,2)))",
            ),
            (
                json!([{"as":"IfcLineIndex","value":[3,1]},{"as":"IfcArcIndex","value":[1,4,2]},{"as":"IfcArcIndex","value":[2,5,3]}]),
                "(IFCLINEINDEX((3,1)),IFCARCINDEX((1,4,2)),IFCARCINDEX((2,5,3)))",
            ),
        ] {
            let mut input = explicit_plan_model(false);
            input["ifc_records"][4]["fields"]["Segments"] = segments;
            input["curve_representations"][1]["element_id"] = json!(A);
            let attached = export(&source(unit, &input)).unwrap();
            let id = explicit_survey_curve(&attached, expected, ".F.");
            let foot = single_row(&attached, ",'FootPrint','GeometricCurveSet',(");
            let items = shape_items(foot);
            assert_eq!(items.len(), 2);
            assert!(row_for_id(&attached, items[1])
                .ends_with(&format!("=IFCGEOMETRICCURVESET(({id}));")));
            assert_eq!(attached.matches("=IFCINDEXEDPOLYCURVE(").count(), 1);
            remove_attachment(&mut input);
            let detached = export(&source(unit, &input)).unwrap();
            let detached_foot = single_row(&detached, ",'FootPrint','GeometricCurveSet',(");
            assert_eq!(shape_items(detached_foot), items[..1]);
            assert_eq!(
                row_for_id(&attached, items[0]),
                row_for_id(&detached, items[0])
            );
            assert_eq!(row_for_id(&attached, id), row_for_id(&detached, id));
            assert_eq!(pds_rows(&attached, B), pds_rows(&detached, B));
            assert_eq!(
                pds_rows(&attached, A)
                    .1
                    .into_iter()
                    .filter(|row| *row != foot)
                    .collect::<Vec<_>>(),
                pds_rows(&detached, A)
                    .1
                    .into_iter()
                    .filter(|row| *row != detached_foot)
                    .collect::<Vec<_>>(),
            );
        }
    }
}

#[test]
fn indexed_footprint_arcs_check_cardinality_connectivity_and_physical_precision() {
    for (segments, why) in [
        (
            json!([{"as":"IfcArcIndex","value":[2,4]}]),
            "exactly three indices",
        ),
        (
            json!([{"as":"IfcArcIndex","value":[2,4,1,3]}]),
            "exactly three indices",
        ),
        (
            json!([{"as":"IfcArcIndex","value":[2,4,7]}]),
            "between 1 and 6",
        ),
        (
            json!([{"as":"IfcArcIndex","value":[2,4,1]},{"as":"IfcLineIndex","value":[2,3]}]),
            "differs from preceding",
        ),
        (
            json!([{"as":"IfcArcIndex","value":[2,4,2]}]),
            "coincident or collinear",
        ),
    ] {
        let mut input = explicit_plan_model(false);
        input["ifc_records"][4]["fields"]["Segments"] = segments;
        let error = export(&source("m", &input)).unwrap_err();
        assert!(
            error.contains("footprint_polyline.Segments") && error.contains(why),
            "{error}"
        );
    }

    for (unit, height, accepts) in [
        ("m", 1e-9, false),
        ("m", 1e-6, true),
        ("mm", 1e-6, false),
        ("mm", 1e-3, true),
        ("ft", 1e-9, false),
        ("ft", 1e-6, true),
    ] {
        let mut input = explicit_plan_model(false);
        input["ifc_records"][8]["fields"]["CoordList"][3] = json!([0.0, height]);
        input["ifc_records"][8]["fields"]["CoordList"][1] = json!([-1.0, 0.0]);
        input["ifc_records"][8]["fields"]["CoordList"][0] = json!([1.0, 0.0]);
        input["ifc_records"][4]["fields"]["Segments"] =
            json!([{"as":"IfcArcIndex","value":[2,4,1]}]);
        match export(&source(unit, &input)) {
            Ok(wire) if accepts => {
                explicit_survey_curve(&wire, "(IFCARCINDEX((2,4,1)))", ".F.");
            }
            Err(error) if !accepts => assert!(error.contains("coincident or collinear"), "{error}"),
            result => panic!("{unit}, {height}, {accepts}: {result:?}"),
        }
    }
}

#[test]
fn explicit_plan_keeps_a_crossing_revisited_index_and_different_equal_xy_end_index() {
    let mut input = explicit_plan_model(false);
    input["ifc_records"][8]["fields"]["CoordList"] =
        json!([[2, 2], [0, 0], [0, 2], [2, 0], [3, 1], [0, 0]]);
    input["ifc_records"][4]["fields"]["Segments"] = json!([
        {"as":"IfcLineIndex","value":[2,1,3]},
        {"as":"IfcLineIndex","value":[3,4,2]},
        {"as":"IfcLineIndex","value":[2,5,6]}
    ]);
    input["ifc_records"][4]["fields"]["SelfIntersect"] = json!(true);
    let current = export(&source("m", &input)).unwrap();
    // Rows 2 and 6 have matching XY but distinct indices. The path is not a
    // polygon that can be normalized or closed by coordinate comparison.
    let id = explicit_survey_curve(
        &current,
        "(IFCLINEINDEX((2,1,3)),IFCLINEINDEX((3,4,2)),IFCLINEINDEX((2,5,6)))",
        ".T.",
    );
    let (_, reps) = pds_rows(&current, A);
    let foot = reps
        .iter()
        .find(|r| r.contains(",'FootPrint','GeometricCurveSet',("))
        .unwrap();
    let items = shape_items(foot);
    assert_eq!(items.len(), 1);
    assert!(row_for_id(&current, items[0]).ends_with(&format!("=IFCGEOMETRICCURVESET(({id}));")));
}

#[test]
fn rejects_bad_explicit_index_lists_before_writing() {
    for (segments, why) in [
        (
            json!([{"as":"IfcLineIndex","value":[2,4,1]},{"as":"IfcLineIndex","value":[3,2]}]),
            "start index differs from preceding end index",
        ),
        (
            json!([{"as":"IfcLineIndex","value":[2,7]}]),
            "indices must be between 1 and 6",
        ),
        (
            json!([{"as":"IfcLineIndex","value":[2,0]}]),
            "indices must be between 1 and 6",
        ),
        (
            json!([{"as":"IfcLineIndex","value":[2]}]),
            "requires at least two indices",
        ),
        (json!([]), "must contain at least one segment"),
    ] {
        let mut input = explicit_plan_model(false);
        input["ifc_records"][4]["fields"]["Segments"] = segments;
        let error = export(&source("m", &input)).expect_err("malformed explicit FootPrint indices");
        assert!(
            error.contains("footprint_polyline.Segments") && error.contains(why),
            "{error}"
        );
    }
}

#[test]
fn explicit_plan_checks_only_consecutive_traversed_points_at_output_precision() {
    for (unit, delta, valid) in [
        ("m", 0.000000001, false),
        ("mm", 0.000001, false),
        ("m", 0.000001, true),
        ("mm", 0.001, true),
    ] {
        let mut input = explicit_plan_model(false);
        input["ifc_records"][8]["fields"]["CoordList"][3] = json!([delta, -2.875]);
        let result = export(&source(unit, &input));
        if valid {
            assert!(result
                .unwrap()
                .contains(",'FootPrint','GeometricCurveSet',("));
        } else {
            let error = result.unwrap_err();
            assert!(
                error.contains("footprint_polyline.Points.CoordList[3]")
                    && error.contains("coincide"),
                "{error}"
            );
        }
    }
}

#[test]
fn explicit_plan_exact_decimal_guard_does_not_change_raw_only_records() {
    let input = explicit_plan_model(false);
    let lose_digit =
        |data: &Value| source("m", data).replacen("12.125", "12.12500000000000000000001", 1);
    let err = export(&lose_digit(&input)).unwrap_err();
    assert!(
        err.contains("ifc_records[8].fields.CoordList[4][0]")
            && err.contains("without changing its value"),
        "{err}"
    );

    let mut raw = input;
    remove_attachment(&mut raw);
    let current = export(&lose_digit(&raw)).unwrap();
    let (_, reps) = pds_rows(&current, A);
    assert!(reps.iter().all(|row| !row.contains(",'FootPrint',")));
    explicit_survey_curve(
        &current,
        "(IFCLINEINDEX((2,4,1)),IFCLINEINDEX((1,3)))",
        ".F.",
    );
}

#[test]
fn explicit_arc_checks_decimal_value_even_for_an_unused_point_bank_row() {
    let mut input = explicit_plan_model(false);
    input["ifc_records"][4]["fields"]["Segments"] = json!([{"as":"IfcArcIndex","value":[2,4,1]}]);
    let changed =
        |input: &Value| source("m", input).replacen("12.125", "12.12500000000000000000001", 1);
    let err = export(&changed(&input)).unwrap_err();
    assert!(
        err.contains("ifc_records[8].fields.CoordList[4][0]")
            && err.contains("without changing its value"),
        "{err}"
    );
    remove_attachment(&mut input);
    let detached = export(&changed(&input)).unwrap();
    explicit_survey_curve(&detached, "(IFCARCINDEX((2,4,1)))", ".F.");
}
