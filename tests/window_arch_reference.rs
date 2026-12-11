use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const HOUSE: &str = include_str!("fixtures/combined-house/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";
const WINDOW: &str = "0h00000000000000000013";

fn fixture() -> (&'static str, Value) {
    let (scene, meta) = HOUSE.split_once(START).unwrap();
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

fn window(meta: &mut Value) -> &mut Value {
    meta["objects"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|obj| obj["id"] == WINDOW)
        .unwrap()
}

fn fields<'a>(meta: &'a mut Value, key: &str) -> &'a mut Value {
    &mut meta["ifc_records"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["key"] == key)
        .unwrap()["fields"]
}

fn setup() -> Value {
    let (_, mut meta) = fixture();
    window(&mut meta)["reference_swept_solid"] = json!({"ref":"window-arch-solid"});
    meta["ifc_records"].as_array_mut().unwrap().extend([
        json!({"key":"window-arch-points","entity":"IfcCartesianPointList2D","fields":{
            "CoordList":[[3.0,9.0],[0.625,0.625],[-0.625,0.0],[0.0,1.25],[0.625,0.0],[-0.625,0.625]],
            "TagList":["unreferenced witness","right spring","lower left","authored crown","lower right","left spring"]
        }}),
        json!({"key":"window-arch-curve","entity":"IfcIndexedPolyCurve","fields":{
            "Points":{"ref":"window-arch-points"},"SelfIntersect":false,"Segments":[
                {"as":"IfcArcIndex","value":[2,4,6]},{"as":"IfcLineIndex","value":[6,3,5,2]}
            ]
        }}),
        json!({"key":"window-arch-profile","entity":"IfcArbitraryClosedProfileDef","fields":{
            "ProfileType":"AREA","ProfileName":"Authored ground-floor window arch","OuterCurve":{"ref":"window-arch-curve"}
        }}),
        json!({"key":"window-arch-start","entity":"IfcCartesianPoint","fields":{"Coordinates":[0.0,0.0625,0.0]}}),
        json!({"key":"window-arch-plane-z","entity":"IfcDirection","fields":{"DirectionRatios":[0,-1,0]}}),
        json!({"key":"window-arch-plane-x","entity":"IfcDirection","fields":{"DirectionRatios":[1,0,0]}}),
        json!({"key":"window-arch-frame","entity":"IfcAxis2Placement3D","fields":{
            "Location":{"ref":"window-arch-start"},"Axis":{"ref":"window-arch-plane-z"},"RefDirection":{"ref":"window-arch-plane-x"}
        }}),
        json!({"key":"window-arch-direction","entity":"IfcDirection","fields":{"DirectionRatios":[0,0,1]}}),
        json!({"key":"window-arch-solid","entity":"IfcExtrudedAreaSolid","fields":{
            "SweptArea":{"ref":"window-arch-profile"},"Position":{"ref":"window-arch-frame"},
            "ExtrudedDirection":{"ref":"window-arch-direction"},"Depth":0.125
        }}),
    ]);
    meta
}

fn input(meta: &Value) -> String {
    format!("{}{START}# {meta}\n{END}\n", fixture().0)
}

fn export(source: &str) -> Result<String, String> {
    let model = parse_model_data(source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, source).map_err(|why| why.to_string())?;
    let wire =
        export_scene_ifc_with_data(&scene, &model, "window.ifc").map_err(|why| why.to_string())?;
    Ok(String::from_utf8(wire).unwrap())
}

fn write(meta: &Value) -> String {
    export(&input(meta)).unwrap()
}

fn reject(meta: &Value, terms: &[&str]) {
    let error = export(&input(meta)).unwrap_err();
    assert!(
        terms.iter().all(|term| error.contains(term)),
        "wanted {terms:?}; got {error}"
    );
}

fn arc_row(wire: &str) -> &str {
    wire.lines()
        .find(|line| line.contains("=IFCINDEXEDPOLYCURVE("))
        .unwrap()
}

#[test]
fn attaches_the_exact_analytic_section_to_the_existing_native_window() {
    let wire = write(&setup());
    assert!(arc_row(&wire).ends_with(",(IFCARCINDEX((2,4,6)),IFCLINEINDEX((6,3,5,2))),.F.);"));
    let points = wire
        .lines()
        .find(|line| line.contains("=IFCCARTESIANPOINTLIST2D("))
        .unwrap();
    assert!(points
        .contains("((3.0,9.0),(0.625,0.625),(-0.625,0.0),(0.0,1.25),(0.625,0.0),(-0.625,0.625))"));
    assert!(points.contains("('unreferenced witness','right spring','lower left','authored crown','lower right','left spring')"));
    assert_eq!(wire.matches("'Reference','SweptSolid'").count(), 3);
    assert_eq!(wire.matches("=IFCARCINDEX(").count(), 0);
    assert_eq!(wire.matches("IFCARCINDEX((").count(), 1);
    assert_eq!(wire.matches("=IFCRELVOIDSELEMENT(").count(), 3);
    assert_eq!(wire.matches("=IFCRELFILLSELEMENT(").count(), 2);
    assert!(wire.contains(&format!("=IFCWINDOW('{WINDOW}',")));
}

#[test]
fn preserves_the_authored_cyclic_order_reverse_winding_and_absent_flag() {
    let mut meta = setup();
    let curve = fields(&mut meta, "window-arch-curve")
        .as_object_mut()
        .unwrap();
    curve.remove("SelfIntersect");
    curve.insert(
        "Segments".into(),
        json!([
            {"as":"IfcLineIndex","value":[2,5]},
            {"as":"IfcLineIndex","value":[5,3,6]},
            {"as":"IfcArcIndex","value":[6,4,2]}
        ]),
    );
    let wire = write(&meta);
    assert!(arc_row(&wire)
        .ends_with(",(IFCLINEINDEX((2,5)),IFCLINEINDEX((5,3,6)),IFCARCINDEX((6,4,2))),$);"));
}

#[test]
fn supports_an_explicit_direct_chord_and_a_noncentral_on_arc_point() {
    let mut meta = setup();
    fields(&mut meta, "window-arch-points")["CoordList"][3] = json!([0.125, 1.375]);
    fields(&mut meta, "window-arch-curve")["Segments"][1]["value"] = json!([6, 2]);
    fields(&mut meta, "window-arch-curve")["SelfIntersect"] = Value::Null;
    let wire = write(&meta);
    assert!(arc_row(&wire).ends_with(",(IFCARCINDEX((2,4,6)),IFCLINEINDEX((6,2))),$);"));
    assert!(wire.contains("(0.125,1.375)"));
}

#[test]
fn checks_exact_positive_indices_arc_arity_continuity_and_explicit_closure() {
    for (steps, reason) in [
        (
            json!([{"as":"IfcArcIndex","value":[2,4]},{"as":"IfcLineIndex","value":[6,3,5,2]}]),
            "IfcArcIndex requires three one-based indices",
        ),
        (
            json!([{"as":"IfcArcIndex","value":[2,4,0]},{"as":"IfcLineIndex","value":[0,3,5,2]}]),
            "indices must be between 1 and 6",
        ),
        (
            json!([{"as":"IfcArcIndex","value":[2,4,7]},{"as":"IfcLineIndex","value":[7,3,5,2]}]),
            "indices must be between 1 and 6",
        ),
        (
            json!([{"as":"IfcArcIndex","value":[2,4,6]},{"as":"IfcLineIndex","value":[5,3,2]}]),
            "start index differs from preceding end index",
        ),
        (
            json!([{"as":"IfcArcIndex","value":[2,4,6]},{"as":"IfcLineIndex","value":[6,3,5]}]),
            "final index must equal its first index to close",
        ),
        (
            json!([{"as":"IfcArcIndex","value":[2,4,6]}]),
            "requires an authored straight return",
        ),
        (
            json!([{"as":"IfcArcIndex","value":[2,4,6]},{"as":"IfcArcIndex","value":[6,3,2]}]),
            "accepts only one authored IfcArcIndex",
        ),
    ] {
        let mut meta = setup();
        fields(&mut meta, "window-arch-curve")["Segments"] = steps;
        reject(&meta, &["OuterCurve.Segments", reason]);
    }
    let mut different_index = setup();
    let p = fields(&mut different_index, "window-arch-points");
    p["CoordList"][0] = json!([0.625, 0.625]);
    fields(&mut different_index, "window-arch-curve")["Segments"][1]["value"] = json!([6, 3, 5, 1]);
    reject(
        &different_index,
        &[
            "OuterCurve.Segments",
            "final index must equal its first index to close",
        ],
    );
}

#[test]
fn rejects_a_degenerate_arc_wrong_side_return_and_contradictory_true_flag() {
    for point in [
        json!([0.0, 0.625]),
        json!([0.625, 0.625]),
        json!([0.0, 0.625000001]),
    ] {
        let mut meta = setup();
        fields(&mut meta, "window-arch-points")["CoordList"][3] = point;
        reject(
            &meta,
            &["OuterCurve.Segments[0]", "coincident or collinear"],
        );
    }
    for point in [json!([-0.5, 1.0]), json!([-0.5, 0.624999999])] {
        let mut meta = setup();
        fields(&mut meta, "window-arch-points")["CoordList"][2] = point;
        reject(
            &meta,
            &["OuterCurve.Segments", "opposite side of the arc chord"],
        );
    }
    let mut flag = setup();
    fields(&mut flag, "window-arch-curve")["SelfIntersect"] = json!(true);
    reject(
        &flag,
        &[
            "OuterCurve.SelfIntersect",
            "cannot declare SelfIntersect true",
        ],
    );
}

#[test]
fn rejects_a_straight_return_that_crosses_itself_even_when_separated_from_the_arc() {
    let mut meta = setup();
    let p = fields(&mut meta, "window-arch-points");
    p["CoordList"].as_array_mut().unwrap().extend([
        json!([0.5, 0.125]),
        json!([-0.5, 0.125]),
        json!([0.5, 0.5]),
    ]);
    p["TagList"]
        .as_array_mut()
        .unwrap()
        .extend([json!("a"), json!("b"), json!("c")]);
    fields(&mut meta, "window-arch-curve")["Segments"][1]["value"] = json!([6, 7, 8, 9, 2]);
    reject(
        &meta,
        &["OuterCurve.Segments", "self-intersecting planar outline"],
    );
}

#[test]
fn protects_linked_exact_numeric_pose_depth_and_unused_point_without_changing_raw_policy() {
    let meta = setup();
    for (needle, changed, field) in [
        ("[3.0,9.0]", "[3.00000000000000001,9.0]", ".CoordList[0][0]"),
        (
            "[0.0,0.0625,0.0]",
            "[0.0,0.062500000000000001,0.0]",
            ".Coordinates[1]",
        ),
        (
            "\"Depth\":0.125",
            "\"Depth\":0.125000000000000001",
            ".Depth",
        ),
        (
            "[0,0,1]",
            "[0,0,1.00000000000000001]",
            ".DirectionRatios[2]",
        ),
    ] {
        let mut source = input(&meta);
        let index = source.rfind(needle).unwrap();
        source.replace_range(index..index + needle.len(), changed);
        let why = export(&source).unwrap_err();
        assert!(
            why.contains(field)
                && why.contains("authored decimal cannot be written without changing its value"),
            "{why}"
        );
        let raw = source.replace(
            "\"reference_swept_solid\":{\"ref\":\"window-arch-solid\"}",
            "\"reference_swept_solid\":null",
        );
        assert_ne!(raw, source);
        let admitted = export(&raw).unwrap();
        assert!(arc_row(&admitted).contains("IFCARCINDEX((2,4,6))"));
        assert_eq!(admitted.matches("'Reference','SweptSolid'").count(), 2);
    }
}
