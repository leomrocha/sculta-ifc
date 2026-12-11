use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/indexed-outline-reference/model.sculta");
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

fn record<'a>(m: &'a mut Value, key: &str) -> &'a mut Value {
    m["ifc_records"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["key"].as_str() == Some(key))
        .unwrap()
}

fn source(data: &Value) -> String {
    let (scene, _) = fixture();
    format!("{scene}{START}# {data}\n{END}\n")
}

fn write(input: &str) -> Result<String, String> {
    let metadata = parse_model_data(input).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, input).map_err(|why| why.to_string())?;
    let out =
        export_scene_ifc_with_data(&scene, &metadata, "slab.ifc").map_err(|why| why.to_string())?;
    Ok(String::from_utf8(out).unwrap())
}

fn refuses(data: Value, field: &str, detail: &str) {
    let reason = write(&source(&data)).unwrap_err();
    assert!(
        reason.contains(field) && reason.contains(detail),
        "wanted {field:?} / {detail:?}; got {reason}"
    );
}

#[test]
fn emits_exact_existing_indexed_profile_with_separate_axis_body_and_reference() {
    let (_, mut meta) = fixture();
    record(&mut meta, "outline-points")["fields"]["TagList"] =
        json!(["start", "p1", "p2", "p3", "p4", "p5", "finish"]);
    let text = write(&source(&meta)).unwrap();
    assert_eq!(text.matches("=IFCINDEXEDPOLYCURVE(").count(), 1);
    let list = text
        .lines()
        .find(|line| line.contains("=IFCCARTESIANPOINTLIST2D("))
        .unwrap();
    assert!(list.contains("((0.125,-0.25),(4.125,-0.25),(4.125,1.75),(1.625,1.75),(1.625,3.75),(0.125,3.75),(0.125,-0.25))"));
    assert!(list.contains("('start','p1','p2','p3','p4','p5','finish')"));
    assert!(text
        .lines()
        .find(|line| line.contains("=IFCINDEXEDPOLYCURVE("))
        .unwrap()
        .ends_with(",$,.F.);"));
    assert!(text.contains("'Reference','SweptSolid'"));
    assert!(text.contains("'Body','Tessellation'"));
    assert!(text.contains("'Axis'"));
    assert!(!text.contains("=IFCOPENINGELEMENT("));
}

#[test]
fn absent_and_null_flags_are_not_invented_for_an_indexed_outline() {
    for flag in [None, Some(Value::Null)] {
        let (_, mut meta) = fixture();
        let fields = record(&mut meta, "outline")["fields"]
            .as_object_mut()
            .unwrap();
        fields.insert("Segments".into(), Value::Null);
        match flag {
            Some(value) => {
                fields.insert("SelfIntersect".into(), value);
            }
            None => {
                fields.remove("SelfIntersect");
            }
        }
        let text = write(&source(&meta)).unwrap();
        assert!(text
            .lines()
            .find(|line| line.contains("=IFCINDEXEDPOLYCURVE("))
            .unwrap()
            .ends_with(",$,$);"));
        assert!(text.contains("'Reference','SweptSolid'"));
    }
}

#[test]
fn refuses_open_duplicate_crossed_and_non_2d_indexed_outlines() {
    for (mode, field, reason) in [
        ("open", "CoordList", "must explicitly close"),
        (
            "repeat",
            "CoordList[2]",
            "coincident consecutive authored polygon points",
        ),
        ("cross", "CoordList", "self-intersecting planar outline"),
        (
            "class-3d",
            "OuterCurve.Points",
            "expected authored IfcCartesianPointList2D",
        ),
        (
            "dimension",
            "CoordList[2]",
            "expected exactly two finite coordinates",
        ),
    ] {
        let (_, mut meta) = fixture();
        let list = record(&mut meta, "outline-points");
        if mode == "class-3d" {
            list["entity"] = json!("IfcCartesianPointList3D");
        } else {
            let points = list["fields"]["CoordList"].as_array_mut().unwrap();
            match mode {
                "open" => {
                    points.pop();
                }
                "repeat" => {
                    points.insert(2, points[1].clone());
                }
                "cross" => points.swap(2, 4),
                "dimension" => {
                    points[2] = json!([4.125, 1.75, 0.0]);
                }
                _ => unreachable!(),
            }
        }
        refuses(meta, field, reason);
    }
}

#[test]
fn preserves_the_raw_route_but_refuses_equal_coordinates_with_different_closing_indices() {
    let (_, mut meta) = fixture();
    record(&mut meta, "outline")["fields"]["Segments"] = json!([
        {"as":"IfcLineIndex","value":[1,2]},
        {"as":"IfcLineIndex","value":[2,3]},
        {"as":"IfcLineIndex","value":[3,4]},
        {"as":"IfcLineIndex","value":[4,5]},
        {"as":"IfcLineIndex","value":[5,6]},
        {"as":"IfcLineIndex","value":[6,7]}
    ]);
    refuses(
        meta.clone(),
        "OuterCurve.Segments",
        "final index must equal its first index to close",
    );
    let slab = meta["objects"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|o| o["ifc_class"] == "IfcSlab")
        .unwrap();
    slab.as_object_mut()
        .unwrap()
        .remove("reference_swept_solid");
    let raw = write(&source(&meta)).unwrap();
    assert!(raw.contains("IFCLINEINDEX((1,2))"));
    assert!(raw.contains("=IFCINDEXEDPOLYCURVE("));
    assert!(!raw.contains("'Reference','SweptSolid'"));
}

#[test]
fn applies_source_decimal_precision_to_only_the_explicitly_linked_coordinates() {
    let (_, meta) = fixture();
    let text = source(&meta);
    let original = "[4.125,-0.25]";
    assert_eq!(text.matches(original).count(), 1);
    let exact = text.replace(original, "[4125e-3,-25e-2]");
    let wire = write(&exact).unwrap();
    let rendered = wire
        .lines()
        .find(|line| line.contains("=IFCCARTESIANPOINTLIST2D("))
        .unwrap();
    assert!(rendered.contains("(4.125,-0.25)"));
    let inexact = text.replace(original, "[4.125000000000000001,-0.25]");
    let reason = write(&inexact).unwrap_err();
    assert!(
        reason.contains("ifc_records[0].fields.CoordList[1][0]: authored decimal"),
        "{reason}"
    );

    let (_, mut meta) = fixture();
    record(&mut meta, "profile")["entity"] = json!("IfcArbitraryProfileDefWithVoids");
    refuses(meta, "OuterCurve", "expected authored IfcPolyline");
}
