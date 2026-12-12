use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const SEED: &str = include_str!("fixtures/two-room-envelope/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Curve {
    Plain,
    Implicit,
    ImplicitNull,
    Explicit,
}

fn id(n: usize) -> String {
    format!("0e{n:020}")
}

fn slot(n: usize, field: &str) -> String {
    format!("indexed-proof-{n}-{field}")
}

fn reference(name: &str) -> Value {
    json!({"ref":name})
}

fn raw(n: usize, key: &str, entity: &str, fields: Value) -> Value {
    json!({"key":slot(n,key),"entity":entity,"fields":fields})
}

fn ring(ordinal: usize) -> [[f64; 2]; 5] {
    let (h, w) = if ordinal < 2 {
        (2.75, 6.0)
    } else {
        (1.125, 1.25)
    };
    let [du, dv] = [[0.0, 0.0], [0.25, 0.125], [0.0, 0.0], [0.125, 0.25]][ordinal];
    [[0.0, 0.0], [h, 0.0], [h, w], [0.0, w], [0.0, 0.0]].map(|[u, v]| [u - du, v - dv])
}

fn tags(n: usize, explicit: bool) -> Vec<String> {
    let labels = if explicit {
        ["C", "A", "D", "B", "unused"]
    } else {
        ["A", "B", "C", "D", "close"]
    };
    labels.map(|label| format!("{n}-{label}")).to_vec()
}

fn groups(a: &[usize], b: &[usize]) -> Value {
    json!([{"as":"IfcLineIndex","value":a},{"as":"IfcLineIndex","value":b}])
}

fn fixture(curves: [Curve; 4]) -> (&'static str, Value) {
    let (scene, payload) = SEED.split_once(START).unwrap();
    let json = payload
        .split_once(END)
        .unwrap()
        .0
        .lines()
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    let mut data: Value = serde_json::from_str(&json).unwrap();
    for (ordinal, curve) in curves.into_iter().enumerate() {
        let n = ordinal + 31;
        let at = |key| reference(&slot(n, key));
        let object = data["space_boundaries"][ordinal].as_object_mut().unwrap();
        assert_eq!(object["id"], id(n));
        for field in ["polygon", "normal", "surface_on_related_element"] {
            object.remove(field);
        }
        object.insert("connection_geometry_ref".into(), at("connection"));
        let origin = [
            [0.0, 3.0, 0.0],
            [0.125, 3.0, 0.25],
            [2.375, 3.0, 0.875],
            [2.625, 3.0, 1.0],
        ][ordinal];
        let mut raw_rows = vec![
            raw(
                n,
                "origin",
                "IfcCartesianPoint",
                json!({"Coordinates":origin}),
            ),
            raw(
                n,
                "axis",
                "IfcDirection",
                json!({"DirectionRatios":[0,1,0]}),
            ),
            raw(n, "x", "IfcDirection", json!({"DirectionRatios":[0,0,1]})),
            raw(
                n,
                "pose",
                "IfcAxis2Placement3D",
                json!({"Location":at("origin"),"Axis":at("axis"),"RefDirection":at("x")}),
            ),
            raw(n, "plane", "IfcPlane", json!({"Position":at("pose")})),
        ];
        let uv = ring(ordinal);
        if curve == Curve::Plain {
            for (i, point) in uv[..4].iter().enumerate() {
                raw_rows.push(raw(
                    n,
                    &format!("uv{i}"),
                    "IfcCartesianPoint",
                    json!({"Coordinates":point}),
                ));
            }
            raw_rows.push(raw(
                n,
                "curve",
                "IfcPolyline",
                json!({
                    "Points":[at("uv0"),at("uv1"),at("uv2"),at("uv3"),at("uv0")]
                }),
            ));
        } else {
            let explicit = curve == Curve::Explicit;
            let bank = if explicit {
                [uv[2], uv[0], uv[3], uv[1], [20.0, 19.0]]
            } else {
                uv
            };
            let mut fields = json!({"Points":at("bank")});
            if explicit {
                fields["Segments"] = groups(&[2, 4, 1], &[1, 3, 2]);
                fields["SelfIntersect"] = json!(false);
            } else if curve == Curve::ImplicitNull {
                fields["Segments"] = Value::Null;
                fields["SelfIntersect"] = json!(false);
            }
            raw_rows.extend([
                raw(
                    n,
                    "bank",
                    "IfcCartesianPointList2D",
                    json!({"CoordList":bank,"TagList":tags(n,explicit)}),
                ),
                raw(n, "curve", "IfcIndexedPolyCurve", fields),
            ]);
        }
        raw_rows.extend([
            raw(
                n,
                "surface",
                "IfcCurveBoundedPlane",
                json!({
                    "BasisSurface":at("plane"),"OuterBoundary":at("curve"),"InnerBoundaries":[]
                }),
            ),
            raw(
                n,
                "connection",
                "IfcConnectionSurfaceGeometry",
                json!({"SurfaceOnRelatingElement":at("surface")}),
            ),
        ]);
        if !data["ifc_records"].is_array() {
            data["ifc_records"] = json!([]);
        }
        data["ifc_records"].as_array_mut().unwrap().extend(raw_rows);
    }
    (scene, data)
}

fn fields<'a>(data: &'a mut Value, n: usize, key: &str) -> &'a mut Value {
    let wanted = slot(n, key);
    &mut data["ifc_records"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|r| r["key"] == wanted)
        .unwrap()["fields"]
}

fn script(scene: &str, data: &Value) -> String {
    format!("{scene}{START}# {data}\n{END}\n")
}

fn write(source: &str) -> Result<String, String> {
    let meta = parse_model_data(source).map_err(|e| e.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, source).map_err(|e| e.to_string())?;
    export_scene_ifc_with_data(&scene, &meta, "indexed-second-level.ifc")
        .map(|wire| String::from_utf8(wire).expect("IFC writer UTF-8 output"))
        .map_err(|e| e.to_string())
}

fn object<'a>(wire: &'a str, kind: &str, n: usize) -> (&'a str, &'a str) {
    let marker = format!("={kind}('{}',", id(n));
    wire.lines()
        .find_map(|line| line.split_once(&marker))
        .expect("authored root row")
}

fn entity<'a>(wire: &'a str, id: &str, kind: &str) -> &'a str {
    let start = format!("{id}={kind}(");
    wire.lines()
        .find_map(|l| l.strip_prefix(&start))
        .expect("authored resource row")
        .strip_suffix(");")
        .unwrap()
}

fn rejects(scene: &str, data: &Value, attributes: &[&str]) {
    let found = write(&script(scene, data)).expect_err("refuse invalid authored boundary");
    assert!(
        attributes.iter().all(|text| found.contains(text)),
        "want {attributes:?}; found {found}"
    );
}

#[test]
fn indexed_room_faces_use_exact_uv_bank_tags_segments_and_existing_pair_links() {
    let (scene, data) = fixture([
        Curve::Explicit,
        Curve::ImplicitNull,
        Curve::Implicit,
        Curve::Plain,
    ]);
    let wire = write(&script(scene, &data)).unwrap();
    let guid_step = |kind, n| object(&wire, kind, n).0;
    let roots = [
        ("IFCSPACE", 4),
        ("IFCSPACE", 5),
        ("IFCWALL", 6),
        ("IFCWINDOW", 8),
    ];
    let [south, north, wall, window] = roots.map(|(k, n)| guid_step(k, n));
    let steps = [31, 32, 33, 34].map(|n| guid_step("IFCRELSPACEBOUNDARY2NDLEVEL", n));
    let origins = [
        "(0.0,3.0,0.0)",
        "(0.125,3.0,0.25)",
        "(2.375,3.0,0.875)",
        "(2.625,3.0,1.0)",
    ];
    for (i, (room, element, sibling, parent)) in [
        (south, wall, steps[1], "$"),
        (north, wall, steps[0], "$"),
        (south, window, steps[3], steps[0]),
        (north, window, steps[2], steps[1]),
    ]
    .into_iter()
    .enumerate()
    {
        let n = i + 31;
        let (_, tail) = object(&wire, "IFCRELSPACEBOUNDARY2NDLEVEL", n);
        let values = tail.trim_end_matches(");").split(',').collect::<Vec<_>>();
        assert_eq!(&values[3..5], &[room, element]);
        assert_eq!(&values[6..], &[".PHYSICAL.", ".INTERNAL.", parent, sibling]);
        let slot = entity(&wire, values[5], "IFCCONNECTIONSURFACEGEOMETRY");
        let (surface, unwritten) = slot.split_once(',').unwrap();
        assert_eq!(unwritten, "$");
        let written = entity(&wire, surface, "IFCCURVEBOUNDEDPLANE")
            .split(',')
            .collect::<Vec<_>>();
        assert_eq!(written[2], "()");
        let plane = entity(&wire, written[0], "IFCPLANE");
        let placement = entity(&wire, plane, "IFCAXIS2PLACEMENT3D")
            .split(',')
            .collect::<Vec<_>>();
        assert_eq!(entity(&wire, placement[0], "IFCCARTESIANPOINT"), origins[i]);
        assert_eq!(entity(&wire, placement[1], "IFCDIRECTION"), "(0.0,1.0,0.0)");
        assert_eq!(entity(&wire, placement[2], "IFCDIRECTION"), "(0.0,0.0,1.0)");
        if i == 3 {
            assert!(entity(&wire, written[1], "IFCPOLYLINE").starts_with("(#"));
            continue;
        }
        let indexed = entity(&wire, written[1], "IFCINDEXEDPOLYCURVE");
        let (bank, segments_and_flag) = indexed.split_once(',').unwrap();
        let stored = entity(&wire, bank, "IFCCARTESIANPOINTLIST2D");
        let expected_tags = tags(n, i == 0)
            .iter()
            .map(|s| format!("'{s}'"))
            .collect::<Vec<_>>()
            .join(",");
        assert!(stored.ends_with(&format!(",({expected_tags})")), "{stored}");
        assert_eq!(
            segments_and_flag,
            [
                "(IFCLINEINDEX((2,4,1)),IFCLINEINDEX((1,3,2))),.F.",
                "$,.F.",
                "$,$"
            ][i]
        );
        if i == 0 {
            assert_eq!(
                stored.split_once(",('").unwrap().0,
                "((2.75,6.0),(0.0,0.0),(0.0,6.0),(2.75,0.0),(20.0,19.0))"
            );
        }
    }
    assert_eq!(wire.matches("=IFCRELSPACEBOUNDARY2NDLEVEL(").count(), 4);
    assert_eq!(wire.matches("=IFCRELVOIDSELEMENT(").count(), 1);
    assert_eq!(wire.matches("=IFCRELFILLSELEMENT(").count(), 1);
    assert_eq!(wire.matches("=IFCMATERIALLAYERSETUSAGE(").count(), 1);
}

#[test]
fn first_level_preserves_the_bank_and_authored_explicit_line_groups() {
    let (scene, mut data) = fixture([Curve::Implicit; 4]);
    for face in data["space_boundaries"].as_array_mut().unwrap() {
        let boundary = face.as_object_mut().unwrap();
        boundary.insert("level".into(), json!("first"));
        boundary.remove("level_type");
        boundary.remove("corresponding_id");
    }
    let first = write(&script(scene, &data)).unwrap();
    assert_eq!(first.matches("=IFCRELSPACEBOUNDARY1STLEVEL(").count(), 4);
    assert_eq!(first.matches("=IFCINDEXEDPOLYCURVE(").count(), 4);
    let selected = |wire: &str| {
        let (_, boundary) = object(wire, "IFCRELSPACEBOUNDARY1STLEVEL", 31);
        let conn_id = boundary.split(',').nth(5).unwrap();
        let conn = entity(wire, conn_id, "IFCCONNECTIONSURFACEGEOMETRY");
        let (surface, related) = conn.split_once(',').unwrap();
        assert_eq!(related, "$");
        let surface = entity(wire, surface, "IFCCURVEBOUNDEDPLANE");
        let slots = surface.split(',').collect::<Vec<_>>();
        assert_eq!(slots[2], "()");
        let plane = entity(wire, slots[0], "IFCPLANE");
        let (points, segments) = entity(wire, slots[1], "IFCINDEXEDPOLYCURVE")
            .split_once(',')
            .unwrap();
        let bank = entity(wire, points, "IFCCARTESIANPOINTLIST2D");
        (plane.to_string(), bank.to_string(), segments.to_string())
    };
    let original = selected(&first);
    assert_eq!(original.2, "$,$");
    fields(&mut data, 31, "curve")["Segments"] = groups(&[1, 2, 3], &[3, 4, 1]);
    let second = write(&script(scene, &data)).unwrap();
    assert_eq!(second.matches("=IFCRELSPACEBOUNDARY1STLEVEL(").count(), 4);
    assert_eq!(second.matches("=IFCINDEXEDPOLYCURVE(").count(), 4);
    let explicit = selected(&second);
    assert_eq!(explicit.0, original.0);
    assert_eq!(explicit.1, original.1);
    assert_eq!(explicit.2, "(IFCLINEINDEX((1,2,3)),IFCLINEINDEX((3,4,1))),$");
}

#[test]
fn indexed_room_faces_reject_open_crossing_and_misindexed_authoring() {
    let (scene, base) = fixture([Curve::Explicit; 4]);
    for (key, segments, path, why) in [
        (
            "same_coordinates_wrong_final_index",
            groups(&[2, 4, 1], &[1, 3, 5]),
            "Segments",
            "final index must equal",
        ),
        (
            "discontinuous",
            groups(&[2, 4, 1], &[3, 1, 2]),
            "Segments",
            "start index differs",
        ),
        (
            "out_of_range",
            groups(&[2, 4, 6], &[6, 3, 2]),
            "Segments",
            "indices must be between",
        ),
        (
            "short_group",
            groups(&[2], &[2, 4, 1, 3, 2]),
            "Segments",
            "at least two indices",
        ),
        (
            "crossing",
            groups(&[2, 1, 4], &[4, 3, 2]),
            "OuterBoundary.Points",
            "self-intersecting",
        ),
        (
            "arc",
            json!([{"as":"IfcArcIndex","value":[2,4,1]},{"as":"IfcLineIndex","value":[1,3,2]}]),
            "Segments",
            "IfcLineIndex",
        ),
    ] {
        let mut data = base.clone();
        fields(&mut data, 31, "curve")["Segments"] = segments;
        if key == "same_coordinates_wrong_final_index" {
            fields(&mut data, 31, "bank")["CoordList"][4] = json!([0, 0]);
        }
        rejects(scene, &data, &[path, why]);
    }
    let (scene, mut implicit) = fixture([Curve::Implicit; 4]);
    fields(&mut implicit, 31, "bank")["CoordList"][4] = json!([0.0, 0.5]);
    rejects(scene, &implicit, &["OuterBoundary.Points", "close"]);
}

#[test]
fn indexed_room_faces_refuse_nonregional_flags_and_unresolvable_adjacent_edges() {
    for curve in [Curve::Implicit, Curve::Explicit] {
        let (scene, base) = fixture([curve; 4]);
        let mut flagged = base.clone();
        fields(&mut flagged, 31, "curve")["SelfIntersect"] = json!(true);
        rejects(scene, &flagged, &["OuterBoundary.SelfIntersect", "true"]);
        let mut close = base.clone();
        let point = if curve == Curve::Explicit { 3 } else { 1 };
        fields(&mut close, 31, "bank")["CoordList"][point] = json!([1e-9, 0.0]);
        let edge_path = if curve == Curve::Explicit {
            "OuterBoundary.Segments"
        } else {
            "OuterBoundary.Points"
        };
        rejects(scene, &close, &[edge_path, "precision"]);
        let mut bad_rank = base.clone();
        fields(&mut bad_rank, 31, "bank")["CoordList"][0] = json!([2.75, 6.0, 0.0]);
        rejects(
            scene,
            &bad_rank,
            &["OuterBoundary.Points", "two finite coordinates"],
        );
        let mut other_side = base;
        fields(&mut other_side, 31, "connection")["SurfaceOnRelatedElement"] =
            reference(&slot(31, "surface"));
        rejects(
            scene,
            &other_side,
            &[
                "SurfaceOnRelatedElement",
                "only the authored relating space-side",
            ],
        );
    }
}

#[test]
fn selected_indexed_boundary_keeps_exact_source_decimal_contract() {
    let (scene, mut data) = fixture([Curve::Explicit; 4]);
    let loss = |text: String| {
        let modified = text.replacen(
            "\"CoordList\":[[2.75",
            "\"CoordList\":[[2.750000000000000000001",
            1,
        );
        assert_ne!(text, modified);
        modified
    };
    let source = loss(script(scene, &data));
    let error = parse_model_data(&source).unwrap_err().to_string();
    assert!(
        error.contains("fields.CoordList") && error.contains("without changing its value"),
        "{error}"
    );
    data["space_boundaries"][0]
        .as_object_mut()
        .unwrap()
        .remove("connection_geometry_ref");
    let unbound = write(&loss(script(scene, &data)))
        .expect("unbound raw resource retains its original contract");
    assert_eq!(unbound.matches("=IFCINDEXEDPOLYCURVE(").count(), 4);
}
