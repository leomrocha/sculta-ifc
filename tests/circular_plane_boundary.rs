use sculta_core::Scene;
use sculta_ifc::{
    export_scene_ifc_with_data,
    model_data::{model_data_schema, parse_model_data},
};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/combined-house/model.sculta");
const RECORDS: &str = include_str!("fixtures/circular-plane-boundary/geometry-records.json");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";

fn gid(n: u32) -> String {
    format!("0h{n:020}")
}

fn fixture() -> (&'static str, Value) {
    let (scene, meta) = MODEL.split_once(START).unwrap();
    let data = meta
        .split_once(END)
        .unwrap()
        .0
        .lines()
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    let mut meta: Value = serde_json::from_str(&data).unwrap();
    let records: Vec<Value> = serde_json::from_str(RECORDS).unwrap();
    meta["ifc_records"].as_array_mut().unwrap().extend(records);
    meta["space_boundaries"] = json!([
        {"id":gid(42),"space_id":gid(15),"element_id":gid(6),"level":"first",
         "kind":"PHYSICAL","exposure":"EXTERNAL"},
        {"id":gid(41),"space_id":gid(15),"element_id":gid(4),"level":"first",
         "kind":"PHYSICAL","exposure":"EXTERNAL",
         "connection_geometry_ref":{"ref":"space-only-circle-geometry"}}
    ]);
    (scene, meta)
}

fn resource<'a>(meta: &'a mut Value, key: &str) -> &'a mut Value {
    &mut meta["ifc_records"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["key"] == key)
        .unwrap()["fields"]
}

fn wire_text(payload: &str) -> Result<String, String> {
    let input = format!("{}{START}# {payload}\n{END}\n", fixture().0);
    let parsed = parse_model_data(&input).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &input).map_err(|why| why.to_string())?;
    let bytes = export_scene_ifc_with_data(&scene, &parsed, "circular-plane-boundary.ifc")
        .map_err(|why| why.to_string())?;
    Ok(String::from_utf8(bytes).unwrap())
}

fn wire(meta: &Value) -> Result<String, String> {
    wire_text(&meta.to_string())
}

fn record<'a>(contents: &'a str, class: &str, number: u32) -> &'a str {
    let marker = format!("={class}('{}',", gid(number));
    contents
        .lines()
        .find(|line| line.contains(&marker))
        .unwrap_or_else(|| panic!("missing {marker}"))
}

fn fields<'a>(contents: &'a str, key: &str, class: &str) -> &'a str {
    let marker = format!("{key}={class}(");
    contents
        .lines()
        .find_map(|line| line.strip_prefix(&marker))
        .and_then(|line| line.strip_suffix(");"))
        .unwrap_or_else(|| panic!("missing {marker}"))
}

fn rejects(meta: &Value, terms: &[&str]) {
    let error = wire(meta).unwrap_err();
    assert!(
        terms.iter().all(|term| error.contains(term)),
        "wanted {terms:?}; got {error}"
    );
}

#[test]
fn attaches_the_original_circle_and_space_local_plane_without_additional_geometry() {
    let (_, input) = fixture();
    let result = wire(&input).unwrap();
    let boundary = record(&result, "IFCRELSPACEBOUNDARY1STLEVEL", 41);
    let body = boundary.split_once('(').unwrap().1;
    let boundary_fields = body.split(',').collect::<Vec<_>>();
    let space = record(&result, "IFCSPACE", 15).split_once('=').unwrap().0;
    let slab = record(&result, "IFCSLAB", 4).split_once('=').unwrap().0;
    assert_eq!(boundary_fields[4], space);
    assert_eq!(boundary_fields[5], slab);
    let geometry = fields(&result, boundary_fields[6], "IFCCONNECTIONSURFACEGEOMETRY");
    let (surface, related) = geometry.split_once(',').unwrap();
    assert_eq!(related, "$");
    let surface = fields(&result, surface, "IFCCURVEBOUNDEDPLANE");
    let parts = surface.split(',').collect::<Vec<_>>();
    assert_eq!(parts[2], "()");
    let plane = fields(&result, parts[0], "IFCPLANE");
    let pose = fields(&result, plane, "IFCAXIS2PLACEMENT3D");
    let origin = fields(
        &result,
        pose.split(',').next().unwrap(),
        "IFCCARTESIANPOINT",
    );
    assert_eq!(origin, "(0.25,0.5,0.0)");
    let circle = fields(&result, parts[1], "IFCCIRCLE");
    let (axis, radius) = circle.split_once(',').unwrap();
    assert_eq!(radius, "0.75");
    let axis = fields(&result, axis, "IFCAXIS2PLACEMENT2D");
    let point = fields(
        &result,
        axis.split(',').next().unwrap(),
        "IFCCARTESIANPOINT",
    );
    assert_eq!(point, "(1.5,1.25)");
    assert_eq!(result.matches("=IFCCURVEBOUNDEDPLANE(").count(), 1);
    assert_eq!(result.matches("=IFCCIRCLE(").count(), 1);
    assert!(record(&result, "IFCRELSPACEBOUNDARY1STLEVEL", 42).contains(",$,.PHYSICAL."));
}

#[test]
fn omission_and_null_keep_the_authored_circle_unbound_and_optional_axes_can_be_absent() {
    let (_, meta) = fixture();
    for omit in [true, false] {
        let mut input = meta.clone();
        let row = &mut input["space_boundaries"][1];
        if omit {
            row.as_object_mut()
                .unwrap()
                .remove("connection_geometry_ref");
        } else {
            row["connection_geometry_ref"] = Value::Null;
        }
        let result = wire(&input).unwrap();
        assert!(record(&result, "IFCRELSPACEBOUNDARY1STLEVEL", 41).contains(",$,.PHYSICAL."));
        assert_eq!(result.matches("=IFCCIRCLE(").count(), 1);
    }
    let mut input = meta;
    for (key, name) in [
        ("circle-plane-placement", "Axis"),
        ("circle-plane-placement", "RefDirection"),
        ("space-boundary-circle-placement", "RefDirection"),
    ] {
        resource(&mut input, key)
            .as_object_mut()
            .unwrap()
            .remove(name);
    }
    let result = wire(&input).unwrap();
    assert!(result
        .lines()
        .any(|row| row.contains("=IFCAXIS2PLACEMENT3D(") && row.ends_with(",$,$);")));
    assert!(result
        .lines()
        .any(|row| row.contains("=IFCAXIS2PLACEMENT2D(") && row.ends_with(",$);")));
}

#[test]
fn refuses_non_circle_wrong_basis_and_explicit_inner_rings() {
    let (_, original) = fixture();
    for (key, field, value, terms) in [
        (
            "circular-plane-patch",
            "OuterBoundary",
            json!({"ref":"circle-plane"}),
            [".OuterBoundary", "IfcCircle"],
        ),
        (
            "circular-plane-patch",
            "BasisSurface",
            json!({"ref":"space-boundary-circle"}),
            [".BasisSurface", "IfcPlane"],
        ),
        (
            "circular-plane-patch",
            "InnerBoundaries",
            json!([{"ref":"space-boundary-circle"}]),
            [".InnerBoundaries", "explicit empty"],
        ),
        (
            "space-boundary-circle",
            "Position",
            json!({"ref":"circle-plane-placement"}),
            [".OuterBoundary.Position", "IfcAxis2Placement2D"],
        ),
        (
            "circle-plane",
            "Position",
            json!({"ref":"space-boundary-circle-placement"}),
            [".BasisSurface.Position", "IfcAxis2Placement3D"],
        ),
    ] {
        let mut input = original.clone();
        resource(&mut input, key)[field] = value;
        rejects(&input, &terms);
    }
    for radius in [json!(0), json!(-0.75)] {
        let mut input = original.clone();
        resource(&mut input, "space-boundary-circle")["Radius"] = radius;
        rejects(
            &input,
            &[".OuterBoundary.Radius", "IfcPositiveLengthMeasure"],
        );
    }
}

#[test]
fn refuses_a_related_side_or_non_first_level_without_replacing_either_input() {
    let (_, original) = fixture();
    let mut input = original.clone();
    resource(&mut input, "space-only-circle-geometry")["SurfaceOnRelatedElement"] =
        json!({"ref":"circular-plane-patch"});
    rejects(
        &input,
        &[
            ".SurfaceOnRelatedElement",
            "only the authored relating space-side",
        ],
    );
    let mut input = original;
    input["space_boundaries"][1]["level"] = json!("second");
    rejects(
        &input,
        &["connection_geometry_ref", "requires explicit level: first"],
    );
}

#[test]
fn attached_radius_and_both_frames_refuse_lost_source_digits_without_changing_raw() {
    let (_, original) = fixture();
    for (key, field, value, needle, replacement) in [
        (
            "space-boundary-circle",
            "Radius",
            json!(0.75_f64),
            "\"Radius\":0.75",
            "\"Radius\":0.750000000000000000001",
        ),
        (
            "circle-plane-origin",
            "Coordinates",
            json!([91.25, 92.5, 93]),
            "91.25",
            "91.250000000000000000001",
        ),
        (
            "space-boundary-centre-2d",
            "Coordinates",
            json!([81.75, 82.5]),
            "81.75",
            "81.750000000000000000001",
        ),
        (
            "space-boundary-x-2d",
            "DirectionRatios",
            json!([97.25, 0]),
            "97.25",
            "97.250000000000000000001",
        ),
    ] {
        let mut input = original.clone();
        resource(&mut input, key)[field] = value;
        let payload = input.to_string();
        assert_eq!(payload.matches(needle).count(), 1, "{needle}");
        let err = wire_text(&payload.replace(needle, replacement)).unwrap_err();
        assert!(
            err.contains(field) && err.contains("without changing its value"),
            "{err}"
        );
        input["space_boundaries"][1]["connection_geometry_ref"] = Value::Null;
        assert!(wire_text(&input.to_string().replace(needle, replacement)).is_ok());
    }
}

#[test]
fn compiled_schema_describes_the_exact_circle_option_on_the_existing_alias() {
    let json: Value = serde_json::from_str(model_data_schema()).unwrap();
    let field = &json["$defs"]["spaceBoundary"]["properties"]["connection_geometry_ref"];
    let descr = field["description"].as_str().unwrap();
    for term in [
        "IfcCurveBoundedPlane",
        "2D IfcCircle",
        "closed 2D IfcIndexedPolyCurve",
        "Omit or set Segments to null",
        "straight IfcLineIndex groups",
        "no inner rings",
        "Leave the related-element side omitted or null",
    ] {
        assert!(descr.contains(term), "{descr}");
    }
    assert_eq!(field["anyOf"][1]["type"], "null");
}

fn indexed_ceiling() -> Value {
    let (_, mut meta) = fixture();
    meta["space_boundaries"][1]["element_id"] = json!(gid(9));
    resource(&mut meta, "circle-plane-origin")["Coordinates"] = json!([6.5, 0, 2.75]);
    resource(&mut meta, "circle-plane-x")["DirectionRatios"] = json!([0, 1, 0]);
    resource(&mut meta, "circular-plane-patch")["OuterBoundary"] = json!({"ref":"ceiling-ring"});
    meta["ifc_records"].as_array_mut().unwrap().extend([
        json!({"key":"ceiling-points","entity":"IfcCartesianPointList2D","fields":{
            "CoordList":[[0,0],[4.5,0],[4.5,6.5],[0,6.5],[0,0]],
            "TagList":["first","second","third","fourth","closure"]}}),
        json!({"key":"ceiling-ring","entity":"IfcIndexedPolyCurve","fields":{
            "Points":{"ref":"ceiling-points"},"SelfIntersect":false}}),
    ]);
    meta
}

#[test]
fn attaches_the_existing_tagged_ceiling_polygon_in_its_rotated_plane() {
    let input = indexed_ceiling();
    let result = wire(&input).unwrap();
    let link = record(&result, "IFCRELSPACEBOUNDARY1STLEVEL", 41);
    let rel = link
        .split_once('(')
        .unwrap()
        .1
        .split(',')
        .collect::<Vec<_>>();
    assert_eq!(
        rel[4],
        record(&result, "IFCSPACE", 15).split_once('=').unwrap().0
    );
    assert_eq!(
        rel[5],
        record(&result, "IFCROOF", 9).split_once('=').unwrap().0
    );
    let geometry = fields(&result, rel[6], "IFCCONNECTIONSURFACEGEOMETRY");
    let (surface, related) = geometry.split_once(',').unwrap();
    assert_eq!(related, "$");
    let surface = fields(&result, surface, "IFCCURVEBOUNDEDPLANE");
    let parts = surface.split(',').collect::<Vec<_>>();
    assert_eq!(parts[2], "()");
    let plane = fields(&result, parts[0], "IFCPLANE");
    let pose = fields(&result, plane, "IFCAXIS2PLACEMENT3D");
    let pose = pose.split(',').collect::<Vec<_>>();
    assert_eq!(
        fields(&result, pose[0], "IFCCARTESIANPOINT"),
        "(6.5,0.0,2.75)"
    );
    assert_eq!(fields(&result, pose[2], "IFCDIRECTION"), "(0.0,1.0,0.0)");
    let ring = fields(&result, parts[1], "IFCINDEXEDPOLYCURVE");
    let (vertices, flags) = ring.split_once(',').unwrap();
    assert_eq!(flags, "$,.F.");
    assert_eq!(
        fields(&result, vertices, "IFCCARTESIANPOINTLIST2D"),
        "((0.0,0.0),(4.5,0.0),(4.5,6.5),(0.0,6.5),(0.0,0.0)),('first','second','third','fourth','closure')"
    );
    assert_eq!(result.matches("=IFCINDEXEDPOLYCURVE(").count(), 1);
    assert_eq!(result.matches("=IFCCURVEBOUNDEDPLANE(").count(), 1);
    assert!(record(&result, "IFCRELSPACEBOUNDARY1STLEVEL", 42).contains(",$,.PHYSICAL."));
}

#[test]
fn omitted_indexed_connection_and_null_flags_keep_their_own_slots() {
    let mut input = indexed_ceiling();
    resource(&mut input, "ceiling-ring")["Segments"] = Value::Null;
    resource(&mut input, "ceiling-ring")["SelfIntersect"] = Value::Null;
    let native = wire(&input).unwrap();
    let ring = native
        .lines()
        .find(|line| line.contains("=IFCINDEXEDPOLYCURVE("))
        .unwrap();
    assert!(ring.ends_with(",$,$);"), "{ring}");
    for explicit_null in [false, true] {
        let rel = &mut input["space_boundaries"][1];
        if explicit_null {
            rel["connection_geometry_ref"] = Value::Null;
        } else {
            rel.as_object_mut()
                .unwrap()
                .remove("connection_geometry_ref");
        }
        let unbound = wire(&input).unwrap();
        assert!(record(&unbound, "IFCRELSPACEBOUNDARY1STLEVEL", 41).contains(",$,.PHYSICAL."));
        assert!(unbound.contains(ring));
    }
}

#[test]
fn indexed_outer_region_checks_exact_closure_crossings_and_precision() {
    let original = indexed_ceiling();
    for (points, msg) in [
        (
            json!([[0, 0], [4.5, 0], [4.5, 6.5], [0, 6.5], [1, 0]]),
            "must explicitly close",
        ),
        (
            json!([[0, 0], [4.5, 6.5], [4.5, 0], [0, 6.5], [0, 0]]),
            "self-intersecting planar outline",
        ),
        (
            json!([
                [0, 0],
                [0.000000001, 0],
                [4.5, 0],
                [4.5, 6.5],
                [0, 6.5],
                [0, 0]
            ]),
            "coincide at IFC context precision",
        ),
    ] {
        let mut input = original.clone();
        let tags = (0..points.as_array().unwrap().len())
            .map(|i| format!("v{i}"))
            .collect::<Vec<_>>();
        resource(&mut input, "ceiling-points")["TagList"] = json!(tags);
        resource(&mut input, "ceiling-points")["CoordList"] = points;
        rejects(&input, &[".OuterBoundary.Points.CoordList", msg]);
    }
}

#[test]
fn indexed_outer_region_does_not_accept_arcs_true_flag_or_inner_rings() {
    let original = indexed_ceiling();
    for (key, attr, value, path, msg) in [
        (
            "ceiling-ring",
            "Segments",
            json!([{"as":"IfcArcIndex","value":[1,2,3]},{"as":"IfcLineIndex","value":[3,4,1]}]),
            ".OuterBoundary.Segments",
            "only authored straight IfcLineIndex",
        ),
        (
            "ceiling-ring",
            "SelfIntersect",
            json!(true),
            ".OuterBoundary.SelfIntersect",
            "indexed outer boundary cannot declare SelfIntersect true",
        ),
        (
            "circular-plane-patch",
            "InnerBoundaries",
            json!([{"ref":"space-boundary-circle"}]),
            ".InnerBoundaries",
            "indexed plane requires an explicit empty",
        ),
    ] {
        let mut input = original.clone();
        resource(&mut input, key)[attr] = value;
        rejects(&input, &[path, msg]);
    }
}

fn line_groups(groups: &[&[u32]]) -> Value {
    Value::Array(
        groups
            .iter()
            .map(|indices| json!({"as":"IfcLineIndex","value":indices}))
            .collect(),
    )
}

fn explicitly_indexed_ceiling() -> Value {
    let mut input = indexed_ceiling();
    let bank = resource(&mut input, "ceiling-points");
    bank["CoordList"] = json!([[4.5, 6.5], [90, 92], [0, 6.5], [0, 0], [4.5, 0]]);
    bank["TagList"] = json!(["opposite", "unused", "far", "start", "near"]);
    resource(&mut input, "ceiling-ring")["Segments"] = line_groups(&[&[4, 5, 1], &[1, 3, 4]]);
    input
}

#[test]
fn attaches_shuffled_explicit_indices_on_the_existing_first_level_boundary() {
    let mut input = explicitly_indexed_ceiling();
    for flag in [false, true] {
        if flag {
            resource(&mut input, "ceiling-ring")["SelfIntersect"] = Value::Null;
        }
        let result = wire(&input).unwrap();
        let link = record(&result, "IFCRELSPACEBOUNDARY1STLEVEL", 41);
        let rel = link
            .split_once('(')
            .unwrap()
            .1
            .split(',')
            .collect::<Vec<_>>();
        assert_eq!(
            rel[4],
            record(&result, "IFCSPACE", 15).split_once('=').unwrap().0
        );
        assert_eq!(
            rel[5],
            record(&result, "IFCROOF", 9).split_once('=').unwrap().0
        );
        let geo = fields(&result, rel[6], "IFCCONNECTIONSURFACEGEOMETRY");
        let (surface_id, related) = geo.split_once(',').unwrap();
        assert_eq!(related, "$");
        let surface = fields(&result, surface_id, "IFCCURVEBOUNDEDPLANE");
        let parts = surface.split(',').collect::<Vec<_>>();
        assert_eq!(parts[2], "()");
        let ring = fields(&result, parts[1], "IFCINDEXEDPOLYCURVE");
        let (vertices, segments) = ring.split_once(',').unwrap();
        let expected = if flag { "$" } else { ".F." };
        assert_eq!(
            segments,
            format!("(IFCLINEINDEX((4,5,1)),IFCLINEINDEX((1,3,4))),{expected}")
        );
        assert_eq!(
            fields(&result, vertices, "IFCCARTESIANPOINTLIST2D"),
            "((4.5,6.5),(90.0,92.0),(0.0,6.5),(0.0,0.0),(4.5,0.0)),('opposite','unused','far','start','near')"
        );
        assert_eq!(result.matches("=IFCCURVEBOUNDEDPLANE(").count(), 1);
        assert_eq!(result.matches("=IFCINDEXEDPOLYCURVE(").count(), 1);
        assert!(record(&result, "IFCRELSPACEBOUNDARY1STLEVEL", 42).contains(",$,.PHYSICAL."));
    }
}

#[test]
fn scoped_explicit_traversal_rejects_invalid_indices_and_precision() {
    for (groups, reason) in [
        (line_groups(&[&[4, 5, 1], &[3, 4]]), "start index differs"),
        (line_groups(&[&[4, 5, 1], &[1, 3]]), "final index"),
        (
            line_groups(&[&[4, 6, 1], &[1, 3, 4]]),
            "indices must be between 1 and 5",
        ),
        (
            line_groups(&[&[4, 1, 5], &[5, 3, 4]]),
            "self-intersecting planar outline",
        ),
    ] {
        let mut input = explicitly_indexed_ceiling();
        resource(&mut input, "ceiling-ring")["Segments"] = groups;
        let error = wire(&input).unwrap_err();
        assert!(
            error.contains(".OuterBoundary") && error.to_ascii_lowercase().contains(reason),
            "{error}"
        );
    }
    let mut input = explicitly_indexed_ceiling();
    resource(&mut input, "ceiling-points")["CoordList"][4] = json!([0.000000001, 0]);
    rejects(
        &input,
        &[
            ".OuterBoundary.Segments",
            "coincide at IFC context precision",
        ],
    );
}

#[test]
fn raw_unattached_explicit_groups_keep_their_exact_tokens() {
    let mut input = explicitly_indexed_ceiling();
    input["space_boundaries"][1]["connection_geometry_ref"] = Value::Null;
    let result = wire(&input).unwrap();
    assert!(record(&result, "IFCRELSPACEBOUNDARY1STLEVEL", 41).contains(",$,.PHYSICAL."));
    assert!(result
        .lines()
        .any(|row| row.contains("=IFCINDEXEDPOLYCURVE(")
            && row.ends_with(",(IFCLINEINDEX((4,5,1)),IFCLINEINDEX((1,3,4))),.F.);")));
}

#[test]
fn explicit_attachment_retains_exact_decimal_checks() {
    let mut input = explicitly_indexed_ceiling();
    let old = r#""CoordList":[[4.5,6.5],[90,92]"#;
    let attached = input.to_string();
    assert_eq!(attached.matches(old).count(), 1);
    input["space_boundaries"][1]["connection_geometry_ref"] = Value::Null;
    let unbound = input.to_string();
    assert_eq!(unbound.matches(old).count(), 1);
    for changed in [
        r#""CoordList":[[4.5000000000000000001,6.5],[90,92]"#,
        r#""CoordList":[[4.5,6.5],[90.00000000000000001,92]"#,
    ] {
        let error = wire_text(&attached.replace(old, changed)).unwrap_err();
        assert!(
            error.contains("CoordList") && error.contains("without changing its value"),
            "{error}"
        );
        assert!(wire_text(&unbound.replace(old, changed)).is_ok());
    }
}

#[test]
fn indexed_attachment_rejects_lost_decimal_precision_without_changing_unbound_records() {
    let original = indexed_ceiling();
    for (key, attribute, value, old, replaced) in [
        (
            "ceiling-points",
            "CoordList",
            json!([[11.125, 0], [14.5, 0], [14.5, 6.5], [0, 6.5], [11.125, 0]]),
            "11.125",
            "11.1250000000000000000001",
        ),
        (
            "circle-plane-origin",
            "Coordinates",
            json!([21.125, 0, 2.75]),
            "21.125",
            "21.1250000000000000000001",
        ),
        (
            "circle-plane-x",
            "DirectionRatios",
            json!([0, 17.625, 0]),
            "17.625",
            "17.6250000000000000000001",
        ),
    ] {
        let mut input = original.clone();
        resource(&mut input, key)[attribute] = value;
        let payload = input.to_string().replace(old, replaced);
        let err = wire_text(&payload).unwrap_err();
        assert!(
            err.contains(attribute) && err.contains("without changing its value"),
            "{err}"
        );
        input["space_boundaries"][1]["connection_geometry_ref"] = Value::Null;
        assert!(wire_text(&input.to_string().replace(old, replaced)).is_ok());
    }
}

fn plain_ceiling() -> Value {
    let mut m = indexed_ceiling();
    resource(&mut m, "circular-plane-patch")["OuterBoundary"] = json!({"ref":"plain-ceiling-ring"});
    let rows = m["ifc_records"].as_array_mut().unwrap();
    for (key, coordinates) in [
        ("plain-a", [0.0, 0.0]),
        ("plain-b", [4.5, 0.0]),
        ("plain-c", [4.5, 6.5]),
        ("plain-d", [0.0, 6.5]),
    ] {
        rows.push(json!({"key":key,"entity":"IfcCartesianPoint",
                         "fields":{"Coordinates":coordinates}}));
    }
    rows.push(json!({"key":"plain-ceiling-ring","entity":"IfcPolyline",
        "fields":{"Points":[{"ref":"plain-a"},{"ref":"plain-b"},{"ref":"plain-c"},
                            {"ref":"plain-d"},{"ref":"plain-a"}]}}));
    m
}

#[test]
fn attaches_the_exact_plain_polyline_and_reuses_its_first_point() {
    let m = plain_ceiling();
    let result = wire(&m).expect("existing closed ceiling ring");
    let boundary = record(&result, "IFCRELSPACEBOUNDARY1STLEVEL", 41);
    let at = boundary.split_once('(').unwrap().1.split(',').nth(6).unwrap();
    let geometry = fields(&result, at, "IFCCONNECTIONSURFACEGEOMETRY");
    let (surface, related) = geometry.split_once(',').unwrap();
    assert_eq!(related, "$");
    let surface = fields(&result, surface, "IFCCURVEBOUNDEDPLANE");
    let cell = surface.split(',').collect::<Vec<_>>();
    assert_eq!(cell[2], "()");
    let ring = fields(&result, cell[1], "IFCPOLYLINE");
    let points = ring.trim_matches(['(', ')']).split(',').collect::<Vec<_>>();
    assert_eq!(points.len(), 5);
    assert_eq!(points[0], points[4]);
    assert_eq!(fields(&result, points[2], "IFCCARTESIANPOINT"), "(4.5,6.5)");
}

#[test]
fn applies_existing_closed_polygon_checks_to_the_plain_first_level_ring() {
    let mut m = plain_ceiling();
    resource(&mut m, "plain-ceiling-ring")["Points"][4] = json!({"ref":"plain-b"});
    rejects(&m, &["OuterBoundary", "must explicitly close"]);
    let mut m = plain_ceiling();
    resource(&mut m, "plain-ceiling-ring")["Points"][1] = json!({"ref":"plain-a"});
    rejects(&m, &["OuterBoundary", "coincident consecutive"]);
}
