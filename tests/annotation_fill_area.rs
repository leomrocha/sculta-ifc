use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/annotation-fill-area/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";

fn gid(n: u32) -> String {
    format!("0Y{n:020}")
}

fn fixture() -> (&'static str, Value) {
    let (scene, meta) = MODEL.split_once(START).unwrap();
    let payload = meta
        .split_once(END)
        .unwrap()
        .0
        .lines()
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    (scene, serde_json::from_str(&payload).unwrap())
}

fn annotation(meta: &mut Value) -> &mut Value {
    &mut meta["objects"][5]
}

fn raw<'a>(meta: &'a mut Value, key: &str) -> &'a mut Value {
    &mut meta["ifc_records"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["key"] == key)
        .unwrap()["fields"]
}

fn source_write(input: &str) -> Result<String, String> {
    let meta = parse_model_data(input).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, input).map_err(|why| why.to_string())?;
    let result =
        export_scene_ifc_with_data(&scene, &meta, "plan.ifc").map_err(|why| why.to_string())?;
    Ok(String::from_utf8(result).unwrap())
}

fn write(meta: &Value) -> Result<String, String> {
    source_write(&format!("{}{START}# {meta}\n{END}\n", fixture().0))
}

fn record<'a>(wire: &'a str, class: &str, needle: &str) -> (&'a str, &'a str) {
    let marker = format!("={class}(");
    let line = wire
        .lines()
        .find(|line| line.contains(&marker) && line.contains(needle))
        .unwrap();
    (line.split_once('=').unwrap().0, line)
}

fn rejects(meta: &Value, terms: &[&str]) {
    let error = write(meta).unwrap_err();
    assert!(
        terms.iter().all(|term| error.contains(term)),
        "wanted {terms:?}; got {error}"
    );
}

#[test]
fn attaches_the_exact_area_to_the_existing_annotation_in_the_shared_plan() {
    let (_, meta) = fixture();
    let wire = write(&meta).unwrap();
    let (area, _) = record(&wire, "IFCANNOTATIONFILLAREA", "");
    let (plan, _) = record(&wire, "IFCGEOMETRICREPRESENTATIONCONTEXT", "'Plan',2");
    let (ann_ctx, row) = record(
        &wire,
        "IFCGEOMETRICREPRESENTATIONSUBCONTEXT",
        "'Annotation','Plan'",
    );
    assert!(
        row.ends_with(&format!(",{plan},$,.PLAN_VIEW.,$);")),
        "{row}"
    );
    let (shape, row) = record(
        &wire,
        "IFCSHAPEREPRESENTATION",
        "'Annotation','Annotation2D'",
    );
    assert!(
        row.ends_with(&format!(
            "({ann_ctx},'Annotation','Annotation2D',({area}));"
        )),
        "{row}"
    );
    let (definition, _) = record(&wire, "IFCPRODUCTDEFINITIONSHAPE", &format!("({shape})"));
    let (_, anno) = record(&wire, "IFCANNOTATION", &gid(8));
    assert!(
        anno.ends_with(&format!(",{definition},.SYMBOL.);")),
        "{anno}"
    );
    assert_eq!(wire.matches("=IFCANNOTATIONFILLAREA(").count(), 1);
    assert_eq!(
        wire.matches("=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Plan',2")
            .count(),
        1
    );
    assert!(wire.contains("'FootPrint','GeometricCurveSet'"));
    assert_eq!(wire.matches("'Body','Tessellation'").count(), 3);
    assert!(!wire.contains("=IFCFILLAREASTYLE("));
    assert!(!wire.contains("=IFCRELVOIDSELEMENT("));
}

#[test]
fn creates_only_the_requested_technical_plan_context_and_retains_an_authored_layer() {
    let (_, mut meta) = fixture();
    meta.as_object_mut()
        .unwrap()
        .remove("curve_representations");
    meta["presentation_layers"] = json!([{"name":"Drawing layer","product_ids":[gid(8)]}]);
    let wire = write(&meta).unwrap();
    let (shape, _) = record(
        &wire,
        "IFCSHAPEREPRESENTATION",
        "'Annotation','Annotation2D'",
    );
    let (_, layer) = record(&wire, "IFCPRESENTATIONLAYERASSIGNMENT", "'Drawing layer'");
    assert!(layer.ends_with(&format!(",$,({shape}),$);")), "{layer}");
    assert_eq!(
        wire.matches("=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Plan',2")
            .count(),
        1
    );
    assert!(!wire.contains("'FootPrint','GeometricCurveSet'"));
}

#[test]
fn optional_null_and_omission_leave_the_area_as_an_explicit_unattached_raw_resource() {
    for null in [false, true] {
        let (_, mut meta) = fixture();
        if null {
            annotation(&mut meta)["annotation_fill_area_ref"] = Value::Null;
        } else {
            annotation(&mut meta)
                .as_object_mut()
                .unwrap()
                .remove("annotation_fill_area_ref");
        }
        let wire = write(&meta).unwrap();
        let (_, anno) = record(&wire, "IFCANNOTATION", &gid(8));
        assert!(anno.ends_with(",$,.SYMBOL.);"), "{anno}");
        assert_eq!(wire.matches("=IFCANNOTATIONFILLAREA(").count(), 1);
        assert!(wire.contains("'FootPrint','GeometricCurveSet'"));
        assert!(!wire.contains("'Annotation','Annotation2D'"));
    }
}

#[test]
fn compatible_exact_closure_may_use_a_distinct_point_and_inner_loops_are_optional() {
    let (_, mut meta) = fixture();
    raw(&mut meta, "drawing-fill")["InnerBoundaries"] = Value::Null;
    meta["ifc_records"].as_array_mut().unwrap().push(json!({
        "key":"separate-closure","entity":"IfcCartesianPoint","fields":{"Coordinates":[0,0]}
    }));
    raw(&mut meta, "outline")["Points"][4] = json!({"ref":"separate-closure"});
    let wire = write(&meta).unwrap();
    let (_, area) = record(&wire, "IFCANNOTATIONFILLAREA", "");
    assert!(area.ends_with(",$);"), "{area}");
    let area_fields = area.split_once("IFCANNOTATIONFILLAREA(").unwrap().1;
    let outer_id = area_fields.split_once(',').unwrap().0;
    let outer_line = wire
        .lines()
        .find(|row| row.starts_with(&format!("{outer_id}=IFCPOLYLINE((")))
        .unwrap();
    let point_ids: Vec<_> = outer_line
        .split_once("IFCPOLYLINE((")
        .unwrap()
        .1
        .strip_suffix("));")
        .unwrap()
        .split(',')
        .collect();
    assert_eq!(point_ids.len(), 5);
    assert_ne!(point_ids.first(), point_ids.last(), "{outer_line}");
    assert!(wire.contains("'Annotation','Annotation2D'"));
}

#[test]
fn rejects_missing_or_incompatible_explicit_targets_and_exact_resources() {
    let (_, mut meta) = fixture();
    annotation(&mut meta)["placement"] = Value::Null;
    rejects(
        &meta,
        &[
            "annotation_fill_area_ref",
            "requires an authored annotation placement",
        ],
    );
    annotation(&mut meta)["placement"] = json!({"origin":[1,1,0.5]});
    annotation(&mut meta)["ifc_class"] = json!("IfcSlab");
    rejects(
        &meta,
        &[
            "annotation_fill_area_ref",
            "requires an authored IfcAnnotation",
        ],
    );
    annotation(&mut meta)["ifc_class"] = json!("IfcAnnotation");
    annotation(&mut meta)["annotation_fill_area_ref"]["ref"] = json!("unknown");
    rejects(
        &meta,
        &["annotation_fill_area_ref", "unknown authored IFC record"],
    );
    annotation(&mut meta)["annotation_fill_area_ref"]["ref"] = json!("outline");
    rejects(
        &meta,
        &[
            "annotation_fill_area_ref",
            "expected authored IfcAnnotationFillArea",
        ],
    );
}

#[test]
fn refuses_open_3d_self_intersecting_and_nonexact_ring_coordinates() {
    let (_, mut meta) = fixture();
    raw(&mut meta, "outline")["Points"][4] = json!({"ref":"inner-a-0"});
    rejects(&meta, &["OuterBoundary.Points", "must explicitly close"]);
    raw(&mut meta, "outline")["Points"][4] = json!({"ref":"outline-0"});
    raw(&mut meta, "outline-0")["Coordinates"] = json!([0, 0, 0]);
    rejects(&meta, &["OuterBoundary", "2D IfcCartesianPoint"]);
    raw(&mut meta, "outline-0")["Coordinates"] = json!([0, 0]);
    raw(&mut meta, "outline")["Points"]
        .as_array_mut()
        .unwrap()
        .swap(1, 2);
    rejects(&meta, &["OuterBoundary.Points", "intersect"]);
    let decimal = MODEL.replacen(
        "\"Coordinates\": [1.0, 1.0]",
        "\"Coordinates\": [1.00000000000000001, 1.0]",
        1,
    );
    assert_ne!(decimal, MODEL, "missing original decimal fixture token");
    let reason = source_write(&decimal).unwrap_err();
    assert!(
        reason.contains("authored decimal cannot be written without changing its value"),
        "{reason}"
    );
}

#[test]
fn refuses_crossing_touching_or_nested_inner_rings() {
    let (_, mut meta) = fixture();
    raw(&mut meta, "inner-a-0")["Coordinates"] = json!([0, 1]);
    rejects(&meta, &["InnerBoundaries[0]", "within", "touch"]);
    raw(&mut meta, "inner-a-0")["Coordinates"] = json!([1, 1]);
    for (i, p) in [
        [1.125, 1.125],
        [1.125, 1.375],
        [1.875, 1.375],
        [1.875, 1.125],
    ]
    .into_iter()
    .enumerate()
    {
        raw(&mut meta, &format!("inner-b-{i}"))["Coordinates"] = json!(p);
    }
    rejects(&meta, &["InnerBoundaries[1]", "enclose"]);
}

fn with_indexed_inner(meta: &mut Value) {
    raw(meta, "drawing-fill")["InnerBoundaries"][0] = json!({"ref":"indexed-cutout"});
    meta["ifc_records"].as_array_mut().unwrap().extend([
        json!({
            "key":"indexed-coords","entity":"IfcCartesianPointList2D","fields":{
                "CoordList":[[1.125,1.0],[1.125,1.5],[2.0,1.5],[2.0,1.0],[1.125,1.0]],
                "TagList":["first","second","third","fourth","last"]
            }
        }),
        json!({
            "key":"indexed-cutout","entity":"IfcIndexedPolyCurve",
            "fields":{"Points":{"ref":"indexed-coords"},"SelfIntersect":false}
        }),
    ]);
}

#[test]
fn attaches_the_exact_tagged_indexed_exclusion_with_the_old_outer_and_inner() {
    let (_, mut meta) = fixture();
    with_indexed_inner(&mut meta);
    let coordinates = "((1.125,1.0),(1.125,1.5),(2.0,1.5),(2.0,1.0),(1.125,1.0)),('first','second','third','fourth','last')";
    for reverse in [false, true] {
        let wire = write(&meta).unwrap();
        let (points, _) = record(&wire, "IFCCARTESIANPOINTLIST2D", coordinates);
        let flag = if reverse { "$" } else { ".F." };
        let (cutout, _) = record(
            &wire,
            "IFCINDEXEDPOLYCURVE",
            &format!("({points},$,{flag});"),
        );
        // Guard actual graph references instead of matching the first raw curve.
        let (area, row) = record(&wire, "IFCANNOTATIONFILLAREA", cutout);
        let (outer, inners) = row
            .split_once("IFCANNOTATIONFILLAREA(")
            .unwrap()
            .1
            .split_once(",(")
            .unwrap();
        let inners = inners
            .trim_end_matches("));")
            .split(',')
            .collect::<Vec<_>>();
        let index = usize::from(reverse);
        assert_eq!(inners.len(), 2);
        assert_eq!(inners[index], cutout);
        for id in [outer, inners[1 - index]] {
            assert!(wire.contains(&format!("{id}=IFCPOLYLINE(")));
        }
        let (shape, row) = record(
            &wire,
            "IFCSHAPEREPRESENTATION",
            "'Annotation','Annotation2D'",
        );
        assert!(row.ends_with(&format!(",({area}));")));
        let (owner, _) = record(&wire, "IFCPRODUCTDEFINITIONSHAPE", &format!("({shape})"));
        let (_, anno) = record(&wire, "IFCANNOTATION", &gid(8));
        assert!(anno.ends_with(&format!(",{owner},.SYMBOL.);")));
        assert_eq!(wire.matches("=IFCINDEXEDPOLYCURVE(").count(), 1);
        assert_eq!(wire.matches("'Body','Tessellation'").count(), 3);
        assert!(wire.contains("'FootPrint','GeometricCurveSet'"));
        assert!(!wire.contains("=IFCRELVOIDSELEMENT("));
        assert!(!wire.contains("=IFCFILLAREASTYLE("));

        let mut no_request = meta.clone();
        annotation(&mut no_request)["annotation_fill_area_ref"] = Value::Null;
        let unbound = write(&no_request).unwrap();
        let (raw_points, _) = record(&unbound, "IFCCARTESIANPOINTLIST2D", coordinates);
        record(
            &unbound,
            "IFCINDEXEDPOLYCURVE",
            &format!("({raw_points},$,{flag});"),
        );
        assert!(!unbound.contains("'Annotation','Annotation2D'"));

        raw(&mut meta, "drawing-fill")["InnerBoundaries"]
            .as_array_mut()
            .unwrap()
            .swap(0, 1);
        raw(&mut meta, "indexed-cutout")["Segments"] = Value::Null;
        raw(&mut meta, "indexed-cutout")["SelfIntersect"] = Value::Null;
    }
}

#[test]
fn indexes_are_not_enabled_on_the_outer_boundary_or_explicit_segments() {
    let (_, mut meta) = fixture();
    with_indexed_inner(&mut meta);
    raw(&mut meta, "drawing-fill")["OuterBoundary"] = json!({"ref":"indexed-cutout"});
    rejects(&meta, &["OuterBoundary", "expected authored IfcPolyline"]);
    raw(&mut meta, "drawing-fill")["OuterBoundary"] = json!({"ref":"outline"});
    raw(&mut meta, "indexed-cutout")["Segments"] =
        json!([{"as":"IfcLineIndex","value":[1,2,3,4,5]}]);
    rejects(&meta, &["InnerBoundaries[0].Segments", "omitted or null"]);

    annotation(&mut meta)["annotation_fill_area_ref"] = Value::Null;
    assert!(write(&meta).unwrap().contains("IFCLINEINDEX((1,2,3,4,5))"));
}

#[test]
fn rejects_an_open_wrong_dimension_degenerate_or_self_intersecting_new_ring() {
    let (_, mut set) = fixture();
    with_indexed_inner(&mut set);
    for (field, value, terms) in [
        (
            "open",
            json!([1.25, 1.0]),
            &[
                "InnerBoundaries[0].Points.CoordList",
                "must explicitly close",
            ][..],
        ),
        (
            "3d",
            json!([1.125, 1.5, 0.0]),
            &["InnerBoundaries[0].Points.CoordList[1]", "exactly two"][..],
        ),
        (
            "degenerate",
            json!([1.125, 1.0]),
            &[
                "InnerBoundaries[0].Points.CoordList[1]",
                "coincident consecutive",
            ][..],
        ),
        (
            "flag",
            json!(true),
            &[
                "InnerBoundaries[0].SelfIntersect",
                "cannot declare SelfIntersect true",
            ][..],
        ),
    ] {
        let mut meta = set.clone();
        if field == "flag" {
            raw(&mut meta, "indexed-cutout")["SelfIntersect"] = value;
        } else {
            let at = if field == "open" { 4 } else { 1 };
            raw(&mut meta, "indexed-coords")["CoordList"][at] = value;
        }
        rejects(&meta, terms);
    }
}

#[test]
fn checks_exact_inner_decimals_only_for_the_typed_attachment() {
    let (_, mut meta) = fixture();
    with_indexed_inner(&mut meta);
    let code = |data: &Value| {
        format!("{}{START}# {data}\n{END}\n", fixture().0).replacen(
            "1.125",
            "1.125000000000000000000001",
            1,
        )
    };
    let err = source_write(&code(&meta)).unwrap_err();
    assert!(
        err.contains(".CoordList[0][0]") && err.contains("without changing its value"),
        "{err}"
    );
    annotation(&mut meta)["annotation_fill_area_ref"] = Value::Null;
    assert!(source_write(&code(&meta)).unwrap().contains("((1.125,1.0)"));
}

#[test]
fn rejects_indexed_inner_contact_and_mixed_nesting_with_the_legacy_ring() {
    let (_, mut set) = fixture();
    with_indexed_inner(&mut set);
    let mut touch = set.clone();
    raw(&mut touch, "indexed-coords")["CoordList"] =
        json!([[0, 1], [0, 1.5], [2, 1.5], [2, 1], [0, 1]]);
    rejects(&touch, &["InnerBoundaries[0]", "within", "touch"]);
    raw(&mut set, "indexed-coords")["CoordList"] = json!([
        [2.625, 0.625],
        [2.625, 1.375],
        [3.125, 1.375],
        [3.125, 0.625],
        [2.625, 0.625]
    ]);
    rejects(&set, &["InnerBoundaries[1]", "enclose"]);
}
