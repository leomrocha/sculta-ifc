use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const SLAB: &str = "0000000000000000006001";
const OUTER: [[f64; 2]; 7] = [
    [0.0, 0.0],
    [8.0, 0.0],
    [8.0, 8.0],
    [6.0, 8.0],
    [6.0, 6.0],
    [0.0, 6.0],
    [0.0, 0.0],
];

fn rect(x: f64, y: f64, width: f64, height: f64) -> [[f64; 2]; 5] {
    [
        [x, y],
        [x + width, y],
        [x + width, y + height],
        [x, y + height],
        [x, y],
    ]
}

fn authored(unit_scale: f64, outer: &[[f64; 2]], inner: &[&[[f64; 2]]]) -> Value {
    let mut records = vec![
        json!({"entity":"IfcExtrudedAreaSolid","key":"slab-sweep","fields":{
            "SweptArea":{"ref":"profile"},"ExtrudedDirection":{"ref":"up"},"Depth":0.25/unit_scale}}),
        json!({"entity":"IfcArbitraryProfileDefWithVoids","key":"profile","fields":{
            "ProfileType":"AREA","ProfileName":"Floor plan section","OuterCurve":{"ref":"ring-0"},
            "InnerCurves":(1..=inner.len()).map(|i|json!({"ref":format!("ring-{i}")})).collect::<Vec<_>>()}}),
        json!({"entity":"IfcDirection","key":"up","fields":{"DirectionRatios":[0,0,1]}}),
    ];
    for (i, ring) in std::iter::once(outer)
        .chain(inner.iter().copied())
        .enumerate()
    {
        let mut refs = Vec::new();
        for (j, point) in ring.iter().enumerate() {
            let key = format!("ring-{i}-point-{j}");
            refs.push(json!({"ref":key}));
            records.push(json!({"entity":"IfcCartesianPoint","key":key,"fields":{
                "Coordinates":point.map(|x|x/unit_scale)}}));
        }
        records.push(
            json!({"entity":"IfcPolyline","key":format!("ring-{i}"),"fields":{"Points":refs}}),
        );
    }
    json!({
        "objects":[{"select":{"kind":"part","name":"slab"},"id":SLAB,"ifc_class":"IfcSlab",
            "reference_swept_solid":{"ref":"slab-sweep"}}],
        "curve_representations":[{"element_id":SLAB,"identifier":"Axis","curves":[
            {"kind":"IfcPolyline","points":[[0,0,0],[1,0,0]]}]}],
        "ifc_records":records
    })
}

fn source(unit: &str, data: &Value) -> String {
    format!(
        "units(\"{unit}\")\nslab=box(8,8,1)\n# sculta-ifc:begin v1\n# {data}\n# sculta-ifc:end\n"
    )
}

fn export(source: &str) -> Result<String, String> {
    let data = parse_model_data(source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &data, "voided-slab.ifc")
        .map(|wire| String::from_utf8(wire).unwrap())
        .map_err(|why| why.to_string())
}

#[test]
fn attaches_one_or_more_simple_polygon_holes_without_requiring_any_occurrence_opening() {
    let h1 = rect(1.0, 1.0, 2.0, 2.0);
    let mut h2 = rect(4.0, 2.0, 1.0, 2.0);
    h2.reverse();
    let mut outer = OUTER;
    outer.reverse();
    for holes in [&[&h1[..]][..], &[&h2[..], &h1[..]][..]] {
        let wire = export(&source("m", &authored(1.0, &outer, holes))).unwrap();
        assert_eq!(wire.matches("=IFCARBITRARYPROFILEDEFWITHVOIDS(").count(), 1);
        assert_eq!(wire.matches("=IFCEXTRUDEDAREASOLID(").count(), 1);
        assert_eq!(wire.matches("'Reference','SweptSolid'").count(), 1);
        assert!(wire.contains("'Body','Tessellation'"));
        assert!(wire.contains("'Axis'"));
        assert!(!wire.contains("=IFCOPENINGELEMENT("));
        assert!(!wire.contains("=IFCRELVOIDSELEMENT("));
    }
}

#[test]
fn rejects_empty_open_crossing_nested_and_touching_inner_curves_only_for_attachment() {
    let h1 = rect(1.0, 1.0, 3.0, 3.0);
    let h2 = rect(2.0, 2.0, 1.0, 1.0);
    let outer_touch = rect(0.0, 1.0, 1.0, 1.0);
    let pair_touch = rect(4.0, 1.0, 1.0, 1.0);
    let pair_cross = rect(3.0, 3.0, 2.0, 2.0);
    // All four vertices are inside the L; an edge crosses outside at the notch.
    let crosses_notch = [[5.0, 5.0], [7.0, 7.5], [7.5, 6.0], [6.5, 5.0], [5.0, 5.0]];
    for (holes, reason) in [
        (&[][..], "at least one authored inner curve"),
        (&[&h1[..4]][..], "must explicitly close"),
        (
            &[&outer_touch[..]][..],
            "inner curve must lie within the outer curve",
        ),
        (
            &[&crosses_notch[..]][..],
            "inner curve must lie within the outer curve",
        ),
        (&[&h1[..], &h2[..]][..], "inner curves must not cross"),
        (&[&h2[..], &h1[..]][..], "inner curves must not cross"),
        (
            &[&h1[..], &pair_touch[..]][..],
            "inner curves must not cross",
        ),
        (
            &[&h1[..], &pair_cross[..]][..],
            "inner curves must not cross",
        ),
    ] {
        let why = export(&source("m", &authored(1.0, &OUTER, holes))).unwrap_err();
        assert!(
            why.contains("SweptArea.InnerCurves") && why.contains(reason),
            "{why}"
        );
    }
    let mut raw = authored(1.0, &OUTER, &[&outer_touch]);
    raw["objects"][0]["reference_swept_solid"] = Value::Null;
    let result = export(&source("m", &raw)).unwrap();
    assert!(result.contains("=IFCARBITRARYPROFILEDEFWITHVOIDS("));
    assert!(!result.contains("'Reference','SweptSolid'"));
}

#[test]
fn geometric_precision_is_the_same_in_metres_and_millimetres() {
    for (unit, per_metre, small, large) in [("m", 1.0, 1e-9, 1e-7), ("mm", 1_000.0, 1e-6, 1e-4)] {
        let outer = OUTER.map(|p| p.map(|x| x * per_metre));
        let shifted = outer.map(|[x, y]| [x - 4.0 * per_metre, y]);
        let h1 = rect(-per_metre, per_metre, per_metre, per_metre);
        for (gap, accepted) in [(small, false), (large, true)] {
            // Supply the gap directly in project units. Adding it to large
            // f64 coordinates in the fixture could create a different decimal.
            let near = [
                [gap, per_metre],
                [per_metre, per_metre],
                [per_metre, 2.0 * per_metre],
                [gap, 2.0 * per_metre],
                [gap, per_metre],
            ];
            for (outline, holes) in [
                (&outer, &[&near[..]][..]),
                (&shifted, &[&h1[..], &near[..]][..]),
            ] {
                let export = export(&source(unit, &authored(1.0, outline, holes)));
                assert_eq!(export.is_ok(), accepted, "{unit} {gap}: {export:?}");
                if let Err(why) = export {
                    assert!(why.contains("IFC context precision"), "{unit} {gap}: {why}");
                }
            }
        }
    }
}

#[test]
fn checks_nested_exact_point_decimals_without_changing_raw_records() {
    let inner = [
        [1.125, 1.25],
        [2.0, 1.0],
        [2.0, 2.0],
        [1.0, 2.0],
        [1.125, 1.25],
    ];
    let mut data = authored(1.0, &OUTER, &[&inner]);
    let old = "[1.125,1.25]";
    let input = source("m", &data);
    assert_eq!(input.matches(old).count(), 2);
    let bad = input.replacen(old, "[1.125000000000000001,1.25]", 1);
    let why = export(&bad).unwrap_err();
    assert!(
        why.contains(".fields.Coordinates[0]: authored decimal"),
        "{why}"
    );
    data["objects"][0]["reference_swept_solid"] = Value::Null;
    let raw = source("m", &data).replacen(old, "[1.125000000000000001,1.25]", 1);
    assert!(export(&raw)
        .unwrap()
        .contains("=IFCARBITRARYPROFILEDEFWITHVOIDS("));
}

const INDEXED_HOUSE: &str = include_str!("fixtures/indexed-void-profile/model.sculta");

fn indexed_row(wire: &str, name: &str) -> String {
    let line = wire
        .lines()
        .find(|row| row.contains(name))
        .unwrap_or_else(|| panic!("missing {name} row"));
    line.split_once('=').unwrap().0.to_owned()
}

fn put_indexed(data: &mut Value, hole: usize, points: &[[f64; 2]], flag: Option<Value>) {
    let rows = data["ifc_records"].as_array_mut().unwrap();
    let curve_key = format!("ring-{hole}");
    let list_key = format!("{curve_key}-list");
    let tags = (0..points.len())
        .map(|i| format!("edge-{i}"))
        .collect::<Vec<_>>();
    rows.push(json!({"entity":"IfcCartesianPointList2D","key":list_key,
        "fields":{"CoordList":points,"TagList":tags}}));
    let curve = rows.iter_mut().find(|row| row["key"] == curve_key).unwrap();
    *curve = json!({"entity":"IfcIndexedPolyCurve","key":curve_key,
        "fields":{"Points":{"ref":list_key}}});
    if let Some(flag) = flag {
        curve["fields"]["SelfIntersect"] = flag;
    }
}

fn indexed_mut<'a>(data: &'a mut Value, key: &str) -> &'a mut Value {
    data["ifc_records"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["key"] == key)
        .unwrap()
}

#[test]
fn attaches_the_exact_mixed_hole_house_without_another_cut() {
    let wire = export(INDEXED_HOUSE).unwrap();
    let list = indexed_row(
        &wire,
        "=IFCCARTESIANPOINTLIST2D(((0.0,-2.0),(0.5,-2.0),(0.5,-2.25),(0.0,-2.25),(0.0,-2.0))",
    );
    let indexed = indexed_row(&wire, &format!("=IFCINDEXEDPOLYCURVE({list},$,.F.)"));
    let profile = wire
        .lines()
        .find(|row| row.contains("=IFCARBITRARYPROFILEDEFWITHVOIDS("))
        .unwrap();
    assert!(profile.ends_with(&format!(",{indexed}));")), "{profile}");
    assert_eq!(wire.matches("'Reference','SweptSolid'").count(), 2);
    assert_eq!(wire.matches("=IFCRELVOIDSELEMENT(").count(), 3);
    assert_eq!(wire.matches("=IFCRELFILLSELEMENT(").count(), 2);
    assert_eq!(wire.matches("'Axis','Curve3D'").count(), 1);
    assert!(wire.contains("IFCSLAB('0h00000000000000000004',"));
    assert!(wire.contains("'fermeture'"));
}

#[test]
fn supports_multiple_indexed_inner_curves_across_units_and_keeps_flags() {
    for (unit, scale) in [("m", 1.0), ("mm", 1_000.0)] {
        let scale_points =
            |p: &[[f64; 2]]| p.iter().map(|xy| xy.map(|v| v * scale)).collect::<Vec<_>>();
        let outer = scale_points(&OUTER);
        let a = scale_points(&rect(1.0, 1.0, 2.0, 2.0));
        let mut b = scale_points(&rect(4.0, 2.0, 1.0, 1.0));
        b.reverse();
        let mut data = authored(scale.recip(), &outer, &[&a, &b]);
        put_indexed(&mut data, 1, &a, None);
        put_indexed(&mut data, 2, &b, Some(Value::Null));
        indexed_mut(&mut data, "ring-2")["fields"]["Segments"] = Value::Null;
        let wire = export(&source(unit, &data)).unwrap();
        assert_eq!(wire.matches("=IFCINDEXEDPOLYCURVE(").count(), 2);
        let optional = wire.lines().filter(|r| r.contains("=IFCINDEXEDPOLYCURVE("));
        assert!(optional.into_iter().all(|r| r.ends_with(",$,$);")));
        assert!(wire.contains("'Reference','SweptSolid'"));
        assert!(!wire.contains("=IFCOPENINGELEMENT("));
        assert!(!wire.contains("=IFCRELVOIDSELEMENT("));
    }
}

#[test]
fn rejects_wrong_geometry_at_the_new_role_only() {
    let a = rect(1.0, 1.0, 2.0, 2.0);
    let b = rect(4.0, 2.0, 1.0, 1.0);
    let mut good = authored(1.0, &OUTER, &[&a, &b]);
    put_indexed(&mut good, 2, &b, Some(json!(false)));
    for (key, field, value, reason) in [
        (
            "ring-2",
            "Segments",
            json!([{"as":"IfcLineIndex","value":[1,2,3,4,5]}]),
            "indexed inner void requires omitted or null Segments",
        ),
        (
            "ring-2",
            "SelfIntersect",
            json!(true),
            "cannot declare SelfIntersect true",
        ),
        (
            "ring-2-list",
            "CoordList",
            json!(b[..4]),
            "must explicitly close",
        ),
        (
            "ring-2-list",
            "CoordList",
            json!([
                [4., 2.],
                [4.000000001, 2.],
                [5., 2.],
                [5., 3.],
                [4., 3.],
                [4., 2.]
            ]),
            "consecutive indexed inner void points coincide",
        ),
        (
            "ring-2-list",
            "CoordList",
            json!([[4., 2.], [5., 3.], [4., 3.], [5., 2.], [4., 2.]]),
            "self-intersecting planar outline",
        ),
        (
            "ring-2-list",
            "CoordList",
            json!([[0., 2.], [1., 2.], [1., 3.], [0., 3.], [0., 2.]]),
            "inner curve must lie within",
        ),
        (
            "ring-2-list",
            "CoordList",
            json!([[3., 2.], [4., 2.], [4., 3.], [3., 3.], [3., 2.]]),
            "inner curves must not cross",
        ),
        (
            "ring-2-list",
            "CoordList",
            json!([
                [1.25, 1.25],
                [1.5, 1.25],
                [1.5, 1.5],
                [1.25, 1.5],
                [1.25, 1.25]
            ]),
            "inner curves must not cross",
        ),
    ] {
        let mut bad = good.clone();
        indexed_mut(&mut bad, key)["fields"][field] = value;
        let error = export(&source("m", &bad)).unwrap_err();
        assert!(
            error.contains("SweptArea.InnerCurves[1]") && error.contains(reason),
            "{error}"
        );
    }
    let mut bad = good.clone();
    let points = indexed_mut(&mut bad, "ring-2-list");
    points["entity"] = json!("IfcCartesianPointList3D");
    points["fields"]["CoordList"] = json!(b.map(|[x, y]| [x, y, 0.0]));
    let error = export(&source("m", &bad)).unwrap_err();
    assert!(
        error.contains("SweptArea.InnerCurves[1].Points")
            && error.contains("IfcCartesianPointList2D"),
        "{error}"
    );
}

#[test]
fn keeps_raw_explicit_segments_and_refuses_a_typed_indexed_outer_loop() {
    let a = rect(1.0, 1.0, 2.0, 2.0);
    let mut raw = authored(1.0, &OUTER, &[&a]);
    put_indexed(&mut raw, 1, &a, None);
    indexed_mut(&mut raw, "ring-1")["fields"]["Segments"] =
        json!([{"as":"IfcLineIndex","value":[1,2,3,4,1]}]);
    raw["objects"][0]["reference_swept_solid"] = Value::Null;
    let wire = export(&source("m", &raw)).unwrap();
    assert!(wire.contains("IFCLINEINDEX((1,2,3,4,1))"));
    assert!(!wire.contains("'Reference','SweptSolid'"));

    let mut outer = authored(1.0, &OUTER, &[&a]);
    put_indexed(&mut outer, 0, &OUTER, None);
    let error = export(&source("m", &outer)).unwrap_err();
    assert!(
        error.contains("SweptArea.OuterCurve") && error.contains("expected authored IfcPolyline"),
        "{error}"
    );
}

#[test]
fn refuses_a_changed_decimal_only_for_the_typed_new_points() {
    let needle = "[0.5,-2.25]";
    let lossy = "[0.5000000000000000000000001,-2.25]";
    assert_eq!(INDEXED_HOUSE.matches(needle).count(), 1);
    let changed = INDEXED_HOUSE.replace(needle, lossy);
    let error = export(&changed).unwrap_err();
    assert!(
        error.contains("CoordList[2][0]")
            && error.contains("authored decimal cannot be written without changing its value"),
        "{error}"
    );
    let legacy_raw = changed.replace(",\"reference_swept_solid\":{\"ref\":\"floor-sweep\"}", "");
    let wire = export(&legacy_raw).unwrap();
    assert_eq!(wire.matches("'Reference','SweptSolid'").count(), 1);
    assert!(wire.contains("=IFCINDEXEDPOLYCURVE("));
}
