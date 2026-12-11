use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/pitched-roof/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";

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

fn source(meta: &Value) -> String {
    format!("{}{START}# {meta}\n{END}\n", fixture().0)
}

fn write(input: &str) -> Result<String, String> {
    let metadata = parse_model_data(input).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, input).map_err(|why| why.to_string())?;
    let result =
        export_scene_ifc_with_data(&scene, &metadata, "roof.ifc").map_err(|why| why.to_string())?;
    Ok(String::from_utf8(result).unwrap())
}

fn explicit() -> Value {
    let (_, mut meta) = fixture();
    let records = meta["ifc_records"].as_array_mut().unwrap();
    records.retain(|row| {
        let key = row["key"].as_str().unwrap();
        key != "panel-perimeter" && !key.starts_with("perimeter-p")
    });
    records.extend([
        json!({"entity":"IfcCartesianPointList2D","key":"panel-coords","fields":{
            "CoordList":[[4.375,2.875],[0,-2.875],[0,2.875],[4.375,-2.875],[15,11]],
            "TagList":["north ridge","south eave","north eave","south ridge","unreferenced witness"]
        }}),
        json!({"entity":"IfcIndexedPolyCurve","key":"panel-perimeter","fields":{
            "Points":{"ref":"panel-coords"},"SelfIntersect":false,"Segments":[
                {"as":"IfcLineIndex","value":[2,4,1]},{"as":"IfcLineIndex","value":[1,3,2]}
            ]
        }}),
    ]);
    meta
}

fn fields<'a>(meta: &'a mut Value, key: &str) -> &'a mut Value {
    &mut meta["ifc_records"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["key"] == key)
        .unwrap()["fields"]
}

fn detach(meta: &mut Value) {
    for row in meta["objects"].as_array_mut().unwrap() {
        row.as_object_mut().unwrap().remove("reference_swept_solid");
    }
}

fn refuses(text: &str, field: &str, reason: &str) {
    let actual = write(text).unwrap_err();
    assert!(
        actual.contains(field) && actual.contains(reason),
        "wanted {field} / {reason}; got {actual}"
    );
}

#[test]
fn attaches_both_roof_references_without_copying_the_authored_profile_or_opening() {
    let meta = explicit();
    let wire = write(&source(&meta)).unwrap();
    assert_eq!(wire.matches("=IFCARBITRARYCLOSEDPROFILEDEF(").count(), 1);
    assert_eq!(wire.matches("=IFCINDEXEDPOLYCURVE(").count(), 1);
    assert_eq!(wire.matches("'Reference','SweptSolid'").count(), 2);
    assert_eq!(wire.matches("'Body','Tessellation'").count(), 6);
    assert_eq!(wire.matches("=IFCRELVOIDSELEMENT(").count(), 1);
    assert_eq!(wire.matches("=IFCRELFILLSELEMENT(").count(), 1);
    assert_eq!(wire.matches("=IFCMATERIALLAYERSET(").count(), 2);
    assert!(!wire.contains("'Axis'"));
    let indexed = wire
        .lines()
        .find(|line| line.contains("=IFCINDEXEDPOLYCURVE("))
        .unwrap();
    assert!(
        indexed.ends_with(",(IFCLINEINDEX((2,4,1)),IFCLINEINDEX((1,3,2))),.F.);"),
        "{indexed}"
    );
    let coords = wire
        .lines()
        .find(|line| line.contains("=IFCCARTESIANPOINTLIST2D("))
        .unwrap();
    assert!(
        coords.contains("((4.375,2.875),(0.0,-2.875),(0.0,2.875),(4.375,-2.875),(15.0,11.0))"),
        "{coords}"
    );
    assert!(coords.contains(
        "('north ridge','south eave','north eave','south ridge','unreferenced witness')"
    ));
}

#[test]
fn preserves_single_segment_reverse_winding_without_inventing_a_flag() {
    let mut meta = explicit();
    let p = fields(&mut meta, "panel-perimeter")
        .as_object_mut()
        .unwrap();
    p.remove("SelfIntersect");
    p.insert(
        "Segments".into(),
        json!([{"as":"IfcLineIndex","value":[2,3,1,4,2]}]),
    );
    let wire = write(&source(&meta)).unwrap();
    let indexed = wire
        .lines()
        .find(|line| line.contains("=IFCINDEXEDPOLYCURVE("))
        .unwrap();
    assert!(
        indexed.ends_with(",(IFCLINEINDEX((2,3,1,4,2))),$);"),
        "{indexed}"
    );
    assert_eq!(wire.matches("'Reference','SweptSolid'").count(), 2);
}

#[test]
fn rejects_disconnected_out_of_range_open_crossing_and_repeated_traversals() {
    for (steps, field, reason) in [
        (
            json!([{"as":"IfcLineIndex","value":[2,4,1]},{"as":"IfcLineIndex","value":[4,3,2]}]),
            "OuterCurve.Segments",
            "start index differs from preceding end index",
        ),
        (
            json!([{"as":"IfcLineIndex","value":[2,4,6]},{"as":"IfcLineIndex","value":[6,3,2]}]),
            "OuterCurve.Segments",
            "indices must be between 1 and 5",
        ),
        (
            json!([{"as":"IfcLineIndex","value":[2,4,1]},{"as":"IfcLineIndex","value":[1,3,5]}]),
            "OuterCurve.Segments",
            "final index must equal its first index to close",
        ),
        (
            json!([{"as":"IfcLineIndex","value":[2,1,4]},{"as":"IfcLineIndex","value":[4,3,2]}]),
            "CoordList",
            "self-intersecting planar outline",
        ),
        (
            json!([{"as":"IfcLineIndex","value":[2,4,4,1]},{"as":"IfcLineIndex","value":[1,3,2]}]),
            "CoordList[3]",
            "coincident consecutive authored polygon points",
        ),
    ] {
        let mut meta = explicit();
        fields(&mut meta, "panel-perimeter")["Segments"] = steps;
        refuses(&source(&meta), field, reason);
    }
}

#[test]
fn separates_the_raw_multi_arc_route_from_the_bounded_typed_attachment() {
    let mut meta = explicit();
    for index in 0..2 {
        fields(&mut meta, "panel-perimeter")["Segments"][index]["as"] = json!("IfcArcIndex");
    }
    refuses(
        &source(&meta),
        "OuterCurve.Segments[1]",
        "accepts only one authored IfcArcIndex",
    );
    detach(&mut meta);
    let raw = write(&source(&meta)).unwrap();
    assert!(raw.contains("IFCARCINDEX((2,4,1)),IFCARCINDEX((1,3,2))"));
    assert!(!raw.contains("'Reference','SweptSolid'"));
}

#[test]
fn checks_exact_source_precision_of_even_the_unused_attached_coordinate() {
    let mut meta = explicit();
    let input = source(&meta);
    assert_eq!(input.matches("[15,11]").count(), 1);
    let alternate = input.replace("[15,11]", "[150e-1,11]");
    let wire = write(&alternate).unwrap();
    assert!(wire.contains("(15.0,11.0)"));
    let inexact = input.replace("[15,11]", "[15.000000000000000001,11]");
    refuses(&inexact, ".fields.CoordList[4][0]", "authored decimal");
    detach(&mut meta);
    let raw = source(&meta).replace("[15,11]", "[15.000000000000000001,11]");
    let wire = write(&raw).expect("raw-only precision behavior shall not change");
    assert!(wire.contains("(15.0,11.0)"));
    assert!(!wire.contains("'Reference','SweptSolid'"));
}
