use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const SPACE: &str = "0000000000000000000001";
const WALL: &str = "0000000000000000000002";
const BOUNDARY: &str = "0000000000000000000003";

fn spec(with_space: bool, related: Option<Value>) -> Value {
    let mut b = json!({
        "id": BOUNDARY, "space_id": SPACE, "element_id": WALL,
        "kind": "PHYSICAL", "exposure": "EXTERNAL",
    });
    if with_space {
        b["polygon"] = json!([[2, 0, 0], [2, 1, 0], [2, 1, 3], [2, 0, 3]]);
        b["normal"] = json!([1, 0, 0]);
    }
    if let Some(related) = related {
        b["surface_on_related_element"] = related;
    }
    json!({
        "objects": [
            {"id":SPACE, "ifc_class":"IfcSpace", "select":{"kind":"part","name":"room"}},
            {"id":WALL, "ifc_class":"IfcWall", "select":{"kind":"part","name":"wall"}},
        ],
        "space_boundaries": [b],
    })
}

fn related() -> Value {
    json!({"polygon":[[0,0.2,0],[1,0.2,0],[1,0.2,3],[0,0.2,3]],"normal":[0,-1,0]})
}

fn export(doc: Value) -> Result<String, String> {
    let script = "units(\"m\")\nroom=box(4,2,3,z0=0)\nwall=box(0.2,2,3,z0=0)\n";
    let annotation = serde_json::to_string_pretty(&doc).unwrap();
    let source = format!(
        "{script}# sculta-ifc:begin v1\n{}\n# sculta-ifc:end\n",
        annotation
            .lines()
            .map(|line| format!("# {line}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    let data = parse_model_data(&source).map_err(|e| e.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|e| e.to_string())?;
    let bytes =
        export_scene_ifc_with_data(&scene, &data, "boundary.ifc").map_err(|e| e.to_string())?;
    String::from_utf8(bytes).map_err(|e| e.to_string())
}

#[test]
fn writes_two_distinct_surfaces_in_the_original_ifc_connection() {
    let text = export(spec(true, Some(related()))).unwrap();
    let row = text
        .lines()
        .find(|line| line.contains("=IFCCONNECTIONSURFACEGEOMETRY("))
        .unwrap();
    let (_, args) = row.split_once("IFCCONNECTIONSURFACEGEOMETRY(").unwrap();
    let (a, b) = args.trim_end_matches(");").split_once(',').unwrap();
    assert_ne!(a, b);
    for id in [a, b] {
        assert!(
            text.contains(&format!("{id}=IFCCURVEBOUNDEDPLANE(")),
            "{id}"
        );
    }
    assert!(text.contains("IFCCARTESIANPOINT((2.0,0.0,0.0))"));
    assert!(text.contains("IFCCARTESIANPOINT((0.0,0.2,0.0))"));
}

#[test]
fn omission_or_null_does_not_infer_a_related_surface() {
    for optional in [None, Some(Value::Null)] {
        let text = export(spec(true, optional)).unwrap();
        let row = text
            .lines()
            .find(|line| line.contains("=IFCCONNECTIONSURFACEGEOMETRY("))
            .unwrap();
        assert!(row.ends_with(",$);"));
        assert_eq!(text.matches("IFCCURVEBOUNDEDPLANE(").count(), 1);
    }
    let text = export(spec(false, None)).unwrap();
    assert!(!text.contains("IFCCONNECTIONSURFACEGEOMETRY("));
}

#[test]
fn a_related_surface_requires_the_space_surface_and_a_valid_plane() {
    let bad = export(spec(false, Some(related()))).unwrap_err();
    assert!(
        bad.contains("surface_on_related_element requires the space-local polygon"),
        "{bad}"
    );

    let mut short = related();
    short["polygon"].as_array_mut().unwrap().truncate(2);
    let bad = export(spec(true, Some(short))).unwrap_err();
    assert!(
        bad.contains("surface_on_related_element.polygon requires at least three points"),
        "{bad}"
    );

    let mut nonplanar = related();
    nonplanar["polygon"][2][1] = json!(0.3);
    let bad = export(spec(true, Some(nonplanar))).unwrap_err();
    assert!(
        bad.contains(
            "surface_on_related_element: points cannot be encoded on the authored IFC plane"
        ),
        "{bad}"
    );
}

const OTHER_SPACE: &str = "0000000000000000000004";
const OTHER_BOUNDARY: &str = "0000000000000000000005";

fn existing_second_level_surface() -> Value {
    let mut model = spec(false, None);
    model["objects"].as_array_mut().unwrap().push(json!({
        "id":OTHER_SPACE,"ifc_class":"IfcSpace","placement":{"origin":[2.2,0,0],"rotation_deg":180}
    }));
    model["space_boundaries"] = json!([
        {"id":BOUNDARY,"space_id":SPACE,"element_id":WALL,"kind":"PHYSICAL",
         "exposure":"INTERNAL","level":"second","level_type":"2a","corresponding_id":OTHER_BOUNDARY,
         "connection_geometry_ref":{"ref":"connection"}},
        {"id":OTHER_BOUNDARY,"space_id":OTHER_SPACE,"element_id":WALL,"kind":"PHYSICAL",
         "exposure":"INTERNAL","level":"second","level_type":"2a","corresponding_id":BOUNDARY}
    ]);
    model["ifc_records"] = json!([
        {"key":"origin","entity":"IfcCartesianPoint","fields":{"Coordinates":[2,0,0]}},
        {"key":"axis","entity":"IfcDirection","fields":{"DirectionRatios":[1,0,0]}},
        {"key":"dir","entity":"IfcDirection","fields":{"DirectionRatios":[0,1,0]}},
        {"key":"pose","entity":"IfcAxis2Placement3D","fields":{
            "Location":{"ref":"origin"},"Axis":{"ref":"axis"},"RefDirection":{"ref":"dir"}}},
        {"key":"plane","entity":"IfcPlane","fields":{"Position":{"ref":"pose"}}},
        {"key":"a","entity":"IfcCartesianPoint","fields":{"Coordinates":[0,0]}},
        {"key":"b","entity":"IfcCartesianPoint","fields":{"Coordinates":[1,0]}},
        {"key":"c","entity":"IfcCartesianPoint","fields":{"Coordinates":[1,3]}},
        {"key":"d","entity":"IfcCartesianPoint","fields":{"Coordinates":[0,3]}},
        {"key":"ring","entity":"IfcPolyline","fields":{
            "Points":[{"ref":"a"},{"ref":"b"},{"ref":"c"},{"ref":"d"},{"ref":"a"}]}},
        {"key":"surface","entity":"IfcCurveBoundedPlane","fields":{
            "BasisSurface":{"ref":"plane"},"OuterBoundary":{"ref":"ring"},"InnerBoundaries":[]}},
        {"key":"connection","entity":"IfcConnectionSurfaceGeometry","fields":{
            "SurfaceOnRelatingElement":{"ref":"surface"}}}
    ]);
    model
}

fn raw_fields<'a>(model: &'a mut Value, key: &str) -> &'a mut Value {
    &mut model["ifc_records"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|record| record["key"] == key)
        .unwrap()["fields"]
}

fn step_row<'a>(wire: &'a str, id: &str, cls: &str) -> (&'a str, Vec<&'a str>) {
    let token = format!("={cls}('{id}',");
    let (row, fields) = wire
        .lines()
        .find_map(|line| line.split_once(&token))
        .unwrap();
    (row, fields.trim_end_matches(");").split(',').collect())
}

#[test]
fn second_level_attachment_reuses_the_existing_space_side_and_keeps_the_authored_counterpart() {
    let model = existing_second_level_surface();
    let wire = export(model).unwrap();
    let (a, a_fields) = step_row(&wire, BOUNDARY, "IFCRELSPACEBOUNDARY2NDLEVEL");
    let (b, b_fields) = step_row(&wire, OTHER_BOUNDARY, "IFCRELSPACEBOUNDARY2NDLEVEL");
    assert_eq!(a_fields[9], b);
    assert_eq!(b_fields[9], a);
    assert_eq!(a_fields[2], "'2a'");
    assert_eq!(b_fields[5], "$");
    assert_eq!(a_fields[3], step_row(&wire, SPACE, "IFCSPACE").0);
    assert_eq!(a_fields[4], step_row(&wire, WALL, "IFCWALL").0);
    let relation = wire
        .lines()
        .find(|line| line.starts_with(&format!("{}=IFCCONNECTIONSURFACEGEOMETRY(", a_fields[5])))
        .unwrap();
    let tail = relation.split_once('(').unwrap().1;
    let (surface, absent) = tail.split_once(',').unwrap();
    assert_eq!(absent, "$);");
    assert!(wire.contains(&format!("{surface}=IFCCURVEBOUNDEDPLANE(")));
    assert_eq!(wire.matches("=IFCPOLYLINE(").count(), 1);
    assert_eq!(wire.matches("=IFCCURVEBOUNDEDPLANE(").count(), 1);
}

#[test]
fn second_level_logical_omission_keeps_both_counterparts_and_the_unbound_surface() {
    for optional in [None, Some(Value::Null)] {
        let mut model = existing_second_level_surface();
        if let Some(value) = optional {
            model["space_boundaries"][0]["connection_geometry_ref"] = value;
        } else {
            model["space_boundaries"][0]
                .as_object_mut()
                .unwrap()
                .remove("connection_geometry_ref");
        }
        let wire = export(model).unwrap();
        let (_, a_fields) = step_row(&wire, BOUNDARY, "IFCRELSPACEBOUNDARY2NDLEVEL");
        let (b, b_fields) = step_row(&wire, OTHER_BOUNDARY, "IFCRELSPACEBOUNDARY2NDLEVEL");
        assert_eq!(a_fields[5], "$");
        assert_eq!(b_fields[5], "$");
        assert_eq!(a_fields[9], b);
        assert_eq!(wire.matches("=IFCCURVEBOUNDEDPLANE(").count(), 1);
    }
}

#[test]
fn second_level_attachment_rejects_nonplanar_outer_rings_and_nonspace_roles() {
    let base = existing_second_level_surface();
    for (key, attr, value, path, msg) in [
        (
            "ring",
            "Points",
            json!([{"ref":"a"},{"ref":"b"},{"ref":"c"},{"ref":"d"}]),
            ".OuterBoundary.Points",
            "must explicitly close",
        ),
        (
            "ring",
            "Points",
            json!([{"ref":"a"},{"ref":"c"},{"ref":"b"},{"ref":"d"},{"ref":"a"}]),
            ".OuterBoundary.Points",
            "self-intersecting planar outline",
        ),
        (
            "a",
            "Coordinates",
            json!([0, 0, 0]),
            ".OuterBoundary.Points",
            "exactly two finite coordinates",
        ),
        (
            "surface",
            "InnerBoundaries",
            json!([{"ref":"ring"}]),
            ".InnerBoundaries",
            "requires an explicit empty",
        ),
        (
            "connection",
            "SurfaceOnRelatedElement",
            json!({"ref":"surface"}),
            ".SurfaceOnRelatedElement",
            "only the authored relating space-side",
        ),
    ] {
        let mut input = base.clone();
        raw_fields(&mut input, key)[attr] = value;
        let err = export(input).unwrap_err();
        assert!(err.contains(path) && err.contains(msg), "{err}");
    }
    let mut conflict = base;
    conflict["space_boundaries"][0]["surface_on_related_element"] = related();
    let err = export(conflict).unwrap_err();
    assert!(
        err.contains("connection_geometry_ref cannot combine"),
        "{err}"
    );
}

fn add_void_ring(model: &mut Value, key: &str, uv: [[f64; 2]; 4]) {
    let rec = model["ifc_records"].as_array_mut().unwrap();
    let keys = (0..4).map(|i| format!("{key}-{i}")).collect::<Vec<_>>();
    for (point, coords) in keys.iter().zip(uv) {
        rec.push(json!({"key":point,"entity":"IfcCartesianPoint","fields":{"Coordinates":coords}}));
    }
    rec.push(json!({"key":key,"entity":"IfcPolyline","fields":{
        "Points": keys.iter().chain(keys.first()).map(|point| json!({"ref":point})).collect::<Vec<_>>()
    }}));
}

fn first_level_voids() -> Value {
    let mut model = existing_second_level_surface();
    model["space_boundaries"].as_array_mut().unwrap().pop();
    let row = model["space_boundaries"][0].as_object_mut().unwrap();
    row.insert("level".to_owned(), json!("first"));
    row.remove("level_type");
    row.remove("corresponding_id");
    add_void_ring(
        &mut model,
        "hole-a",
        [[0.25, 0.5], [0.25, 1.0], [0.75, 1.0], [0.75, 0.5]],
    );
    add_void_ring(
        &mut model,
        "hole-b",
        [[0.25, 1.5], [0.25, 2.0], [0.75, 2.0], [0.75, 1.5]],
    );
    raw_fields(&mut model, "surface")["InnerBoundaries"] =
        json!([{"ref":"hole-a"},{"ref":"hole-b"}]);
    model
}

fn entity_row<'a>(wire: &'a str, id: &str, kind: &str) -> &'a str {
    let prefix = format!("{id}={kind}(");
    wire.lines()
        .find_map(|line| line.strip_prefix(&prefix))
        .unwrap()
        .strip_suffix(");")
        .unwrap()
}

fn attached_voids(wire: &str) -> Vec<Vec<&str>> {
    attached_voids_for_level(wire, "IFCRELSPACEBOUNDARY1STLEVEL")
}

fn attached_voids_for_level<'a>(wire: &'a str, class: &str) -> Vec<Vec<&'a str>> {
    let (_, relation) = step_row(wire, BOUNDARY, class);
    assert_eq!(relation[8], "$");
    let pair = entity_row(wire, relation[5], "IFCCONNECTIONSURFACEGEOMETRY");
    let (surface, related) = pair.split_once(',').unwrap();
    assert_eq!(related, "$");
    let plane = entity_row(wire, surface, "IFCCURVEBOUNDEDPLANE");
    let holes = plane
        .splitn(3, ',')
        .nth(2)
        .unwrap()
        .trim_matches(['(', ')']);
    holes
        .split(',')
        .filter(|id| !id.is_empty())
        .map(|id| {
            let curve = entity_row(wire, id, "IFCPOLYLINE");
            let points = curve
                .trim_matches(['(', ')'])
                .split(',')
                .collect::<Vec<_>>();
            assert_eq!(points.first(), points.last());
            points
                .into_iter()
                .map(|point| entity_row(wire, point, "IFCCARTESIANPOINT"))
                .collect()
        })
        .collect()
}

#[test]
fn first_level_plane_keeps_exact_authored_hole_resources_with_no_implied_related_side() {
    let mut model = first_level_voids();
    let native = export(model.clone()).unwrap();
    let authored = attached_voids(&native);
    assert_eq!(
        authored,
        vec![
            vec![
                "(0.25,0.5)",
                "(0.25,1.0)",
                "(0.75,1.0)",
                "(0.75,0.5)",
                "(0.25,0.5)"
            ],
            vec![
                "(0.25,1.5)",
                "(0.25,2.0)",
                "(0.75,2.0)",
                "(0.75,1.5)",
                "(0.25,1.5)"
            ]
        ]
    );
    model["space_boundaries"].as_array_mut().unwrap().clear();
    model["ifc_records"].as_array_mut().unwrap().push(json!({
        "entity":"IfcRelSpaceBoundary1stLevel","fields":{
            "GlobalId":BOUNDARY,"Name":"1stLevel","RelatingSpace":{"ref":SPACE},
            "RelatedBuildingElement":{"ref":WALL},"ConnectionGeometry":{"ref":"connection"},
            "PhysicalOrVirtualBoundary":"PHYSICAL","InternalOrExternalBoundary":"INTERNAL"
        }
    }));
    let raw = export(model).unwrap();
    assert_eq!(attached_voids(&raw), authored);
    assert_eq!(
        native.matches("=IFCPOLYGONALFACESET").count(),
        raw.matches("=IFCPOLYGONALFACESET").count()
    );
}

#[test]
fn first_level_empty_and_reordered_holes_are_not_inferred_or_reordered() {
    let mut model = first_level_voids();
    let before = export(model.clone()).unwrap();
    raw_fields(&mut model, "surface")["InnerBoundaries"]
        .as_array_mut()
        .unwrap()
        .reverse();
    raw_fields(&mut model, "hole-a")["Points"]
        .as_array_mut()
        .unwrap()
        .reverse();
    let after = export(model.clone()).unwrap();
    let mut expected = attached_voids(&before);
    expected[0].reverse();
    expected.reverse();
    assert_eq!(attached_voids(&after), expected);
    raw_fields(&mut model, "surface")["InnerBoundaries"] = json!([]);
    let empty = export(model).unwrap();
    assert!(attached_voids(&empty).is_empty());
    assert_eq!(
        before.matches("=IFCPOLYLINE(").count(),
        empty.matches("=IFCPOLYLINE(").count()
    );
}

#[test]
fn first_level_refuses_outside_contact_overlap_and_nested_rings() {
    let base = first_level_voids();
    for data in [
        [
            ("hole-a-0", json!([0.0, 0.5])),
            ("hole-a-1", json!([0.0, 1.0])),
            ("hole-a-2", json!([0.5, 1.0])),
            ("hole-a-3", json!([0.5, 0.5])),
        ],
        [
            ("hole-a-0", json!([1.25, 0.5])),
            ("hole-a-1", json!([1.25, 1.0])),
            ("hole-a-2", json!([1.75, 1.0])),
            ("hole-a-3", json!([1.75, 0.5])),
        ],
    ] {
        let mut model = base.clone();
        for (key, point) in data {
            raw_fields(&mut model, key)["Coordinates"] = point;
        }
        let why = export(model).unwrap_err();
        assert!(
            why.contains(".InnerBoundaries[0]") && why.contains("within the outer curve"),
            "{why}"
        );
    }
    for (key, points) in [
        (
            "overlap",
            [[0.5, 0.75], [0.5, 1.25], [0.875, 1.25], [0.875, 0.75]],
        ),
        (
            "inner-contact",
            [[0.5, 1.0], [0.5, 1.25], [0.875, 1.25], [0.875, 1.0]],
        ),
        (
            "inner-nest",
            [
                [0.375, 0.625],
                [0.375, 0.875],
                [0.625, 0.875],
                [0.625, 0.625],
            ],
        ),
    ] {
        let mut model = base.clone();
        add_void_ring(&mut model, key, points);
        raw_fields(&mut model, "surface")["InnerBoundaries"] =
            json!([{"ref":"hole-a"},{"ref":key}]);
        let why = export(model).unwrap_err();
        assert!(
            why.contains(".InnerBoundaries[1]") && why.contains("must not cross, touch"),
            "{why}"
        );
    }
}

#[test]
fn first_level_refuses_unclosed_wrong_rank_and_rounded_inner_coordinates() {
    let mut open = first_level_voids();
    raw_fields(&mut open, "hole-a")["Points"]
        .as_array_mut()
        .unwrap()
        .pop();
    let why = export(open).unwrap_err();
    assert!(
        why.contains(".InnerBoundaries[0].Points") && why.contains("must explicitly close"),
        "{why}"
    );
    let mut rank = first_level_voids();
    raw_fields(&mut rank, "hole-a-0")["Coordinates"] = json!([0.25, 0.5, 0.0]);
    let why = export(rank).unwrap_err();
    assert!(
        why.contains(".InnerBoundaries[0].Points")
            && why.contains("exactly two finite coordinates"),
        "{why}"
    );
    let mut precision = first_level_voids();
    raw_fields(&mut precision, "hole-a-0")["Coordinates"][0] = json!("B193_EXACT_MARKER");
    let data = serde_json::to_string(&precision)
        .unwrap()
        .replace("\"B193_EXACT_MARKER\"", "0.25000000000000000001");
    let source = format!("units(\"m\")\nroom=box(4,2,3,z0=0)\nwall=box(0.2,2,3,z0=0)\n# sculta-ifc:begin v1\n# {data}\n# sculta-ifc:end\n");
    let why = parse_model_data(&source).unwrap_err().to_string();
    assert!(
        why.contains("fields.Coordinates")
            && why.contains("cannot be written without changing its value"),
        "{why}"
    );
}


const SECOND_LEVEL_RELATION: &str = "IFCRELSPACEBOUNDARY2NDLEVEL";

fn standalone_second_level_voids() -> Value {
    let mut model = first_level_voids();
    model["space_boundaries"][0]["level"] = json!("second");
    model
}

#[test]
fn standalone_second_level_preserves_exact_inner_references_order_and_winding() {
    let mut model = standalone_second_level_voids();
    let native = export(model.clone()).unwrap();
    let (_, rel) = step_row(&native, BOUNDARY, SECOND_LEVEL_RELATION);
    assert_eq!(&rel[8..], &["$", "$"]);
    assert_eq!(rel[1], "'2ndLevel'");
    let mut first = model.clone();
    first["space_boundaries"][0]["level"] = json!("first");
    let first_wire = export(first).unwrap();
    let authored = attached_voids(&first_wire);
    assert_eq!(attached_voids_for_level(&native, SECOND_LEVEL_RELATION), authored);

    raw_fields(&mut model, "surface")["InnerBoundaries"]
        .as_array_mut()
        .unwrap()
        .reverse();
    raw_fields(&mut model, "hole-a")["Points"]
        .as_array_mut()
        .unwrap()
        .reverse();
    let reordered = export(model.clone()).unwrap();
    let mut expected = authored;
    expected[0].reverse();
    expected.reverse();
    assert_eq!(
        attached_voids_for_level(&reordered, SECOND_LEVEL_RELATION),
        expected
    );

    model["space_boundaries"].as_array_mut().unwrap().clear();
    model["ifc_records"].as_array_mut().unwrap().push(json!({
        "entity":"IfcRelSpaceBoundary2ndLevel","fields":{
            "GlobalId":BOUNDARY,"Name":"2ndLevel","RelatingSpace":{"ref":SPACE},
            "RelatedBuildingElement":{"ref":WALL},"ConnectionGeometry":{"ref":"connection"},
            "PhysicalOrVirtualBoundary":"PHYSICAL","InternalOrExternalBoundary":"INTERNAL"
        }
    }));
    let raw = export(model).unwrap();
    assert_eq!(
        attached_voids_for_level(&raw, SECOND_LEVEL_RELATION),
        expected
    );
    assert_eq!(
        native.matches("=IFCPOLYGONALFACESET(").count(),
        raw.matches("=IFCPOLYGONALFACESET(").count()
    );
}

#[test]
fn second_level_inner_ring_route_refuses_existing_incoming_and_outgoing_links() {
    let base = standalone_second_level_voids();
    for field in ["parent_boundary_id", "corresponding_id"] {
        for is_incoming in [true, false] {
            let mut model = base.clone();
            model["space_boundaries"].as_array_mut().unwrap().push(json!({
                "id":OTHER_BOUNDARY,"space_id":SPACE,"element_id":WALL,
                "kind":"PHYSICAL","exposure":"INTERNAL","level":"second"
            }));
            let (index, related) = if is_incoming {
                (1, BOUNDARY)
            } else {
                (0, OTHER_BOUNDARY)
            };
            model["space_boundaries"][index][field] = json!(related);
            let why = export(model).unwrap_err();
            assert!(
                why.contains(".InnerBoundaries") && why.contains("boundary is standalone"),
                "{why}"
            );
        }
    }
}

#[test]
fn second_level_inner_ring_route_checks_the_authored_straight_region() {
    let base = standalone_second_level_voids();
    for (key, field, value, path, marker) in [
        (
            "hole-a",
            "Points",
            json!([{"ref":"hole-a-0"},{"ref":"hole-a-1"},{"ref":"hole-a-2"},{"ref":"hole-a-3"}]),
            ".InnerBoundaries[0].Points",
            "must explicitly close",
        ),
        (
            "hole-a-0",
            "Coordinates",
            json!([0.25, 0.5, 0.0]),
            ".InnerBoundaries[0].Points",
            "exactly two finite coordinates",
        ),
        (
            "surface",
            "InnerBoundaries",
            json!([{"ref":"hole-a"},{"ref":"hole-a"}]),
            ".InnerBoundaries[1]",
            "must not cross, touch",
        ),
        (
            "surface",
            "InnerBoundaries",
            json!([{"ref":"plane"}]),
            ".InnerBoundaries[0]",
            "expected authored IfcPolyline",
        ),
    ] {
        let mut model = base.clone();
        raw_fields(&mut model, key)[field] = value;
        let why = export(model).unwrap_err();
        assert!(why.contains(path) && why.contains(marker), "{why}");
    }
    let mut contacts = base.clone();
    raw_fields(&mut contacts, "hole-a-0")["Coordinates"] = json!([0.0, 0.5]);
    raw_fields(&mut contacts, "hole-a-1")["Coordinates"] = json!([0.0, 1.0]);
    let why = export(contacts).unwrap_err();
    assert!(
        why.contains(".InnerBoundaries[0]") && why.contains("within the outer curve"),
        "{why}"
    );

    let mut wrong_outer = base;
    wrong_outer["ifc_records"].as_array_mut().unwrap().extend([
        json!({"entity":"IfcCartesianPointList2D","key":"outer-bank","fields":{
            "CoordList":[[0,0],[1,0],[1,3],[0,3],[0,0]]
        }}),
        json!({"entity":"IfcIndexedPolyCurve","key":"outer-indexed","fields":{
            "Points":{"ref":"outer-bank"}
        }}),
    ]);
    raw_fields(&mut wrong_outer, "surface")["OuterBoundary"] = json!({"ref":"outer-indexed"});
    let why = export(wrong_outer).unwrap_err();
    assert!(
        why.contains(".OuterBoundary") && why.contains("expected authored IfcPolyline"),
        "{why}"
    );
}

#[test]
fn second_level_selected_inner_coordinates_keep_their_exact_decimal_values() {
    let mut model = standalone_second_level_voids();
    raw_fields(&mut model, "hole-a-0")["Coordinates"][0] = json!("B213_EXACT_DECIMAL");
    let input = |doc: &Value, authored: &str| {
        let value = doc.to_string().replace("\"B213_EXACT_DECIMAL\"", authored);
        format!("# sculta-ifc:begin v1\n# {value}\n# sculta-ifc:end\n")
    };
    for literal in ["0.250000000000000001", "1e-400"] {
        let error = parse_model_data(&input(&model, literal)).unwrap_err();
        assert!(
            error.message.contains(".fields.Coordinates[0]")
                && error.message.contains("without changing its value"),
            "{error}"
        );
    }
    assert!(parse_model_data(&input(&model, "250e-3")).is_ok());
    model["space_boundaries"][0]["connection_geometry_ref"] = Value::Null;
    assert!(parse_model_data(&input(&model, "0.250000000000000001")).is_ok());
}
