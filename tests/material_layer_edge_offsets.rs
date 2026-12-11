use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

fn source() -> (&'static str, Value) {
    let source = include_str!("fixtures/material-layer-edge-offsets/facade.sculta");
    let (geometry, annotation) = source.split_once("# sculta-ifc:begin v1\n").unwrap();
    let json = annotation
        .lines()
        .take_while(|line| *line != "# sculta-ifc:end")
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    (geometry, serde_json::from_str(&json).unwrap())
}

fn output(data: Value) -> Result<String, String> {
    let (geometry, _) = source();
    let source = format!("{geometry}# sculta-ifc:begin v1\n# {data}\n# sculta-ifc:end\n");
    let data = parse_model_data(&source).map_err(|error| error.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|error| error.to_string())?;
    String::from_utf8(
        export_scene_ifc_with_data(&scene, &data, "facade-layer-offsets.ifc")
            .map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())
}

fn strip_fields(spf: &str, remove_semantic_change: bool) -> String {
    spf.lines()
        .filter(|line| !line.starts_with("FILE_NAME("))
        .filter(|line| {
            !remove_semantic_change
                || ![
                    "=IFCMATERIALLAYER(",
                    "=IFCMATERIALLAYERWITHOFFSETS(",
                    "=IFCMATERIALLAYERSETUSAGE(",
                ]
                .iter()
                .any(|token| line.contains(token))
        })
        .map(|line| {
            if let Some((head, tail)) = line.split_once("('") {
                if let Some((id, fields)) = tail.split_once("',") {
                    let generated = [
                        "=IFCPROPERTYSET",
                        "=IFCRELDEFINESBYPROPERTIES",
                        "=IFCRELDECLARES",
                    ]
                    .iter()
                    .any(|kind| head.ends_with(kind));
                    if generated && id.len() == 22 {
                        return format!("{head}('<generated>',{fields}");
                    }
                }
            }
            line.into()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn legacy(mut data: Value) -> Value {
    let usage = data["layer_assignments"][0].as_object_mut().unwrap();
    usage.remove("reference_extent");
    usage.get_mut("layers").unwrap()[0]
        .as_object_mut()
        .unwrap()
        .remove("offsets");
    data
}

#[test]
fn emits_one_offset_layer_and_preserves_every_other_record() {
    let (_, meta) = source();
    let spf = output(meta.clone()).unwrap();
    let old = output(legacy(meta)).unwrap();
    let offset = spf
        .lines()
        .find(|line| line.contains("=IFCMATERIALLAYERWITHOFFSETS("))
        .unwrap();
    assert!(
        offset.ends_with(",0.0625,.F.,'External cladding',$,$,$,.AXIS3.,(-0.125,0.25));"),
        "{offset}"
    );
    assert!(spf.contains("0.125,.F.,'Core',$,$,$);"));
    assert!(spf.contains("($,0.0625,.U.,'Air gap',$,$,$);"));
    assert!(spf.contains(",.AXIS2.,.POSITIVE.,-0.125,2.5);"));
    assert_eq!(spf.matches("=IFCMATERIALLAYERWITHOFFSETS(").count(), 1);
    assert_eq!(spf.matches("=IFCMATERIALLAYER(").count(), 2);
    assert_eq!(strip_fields(&spf, true), strip_fields(&old, true));
}

#[test]
fn null_absence_and_reference_extent_without_offsets_keep_ordinary_layers() {
    let (_, meta) = source();
    let old = legacy(meta);
    let ordinary = output(old.clone()).unwrap();
    let mut null = old.clone();
    null["layer_assignments"][0]["reference_extent"] = Value::Null;
    null["layer_assignments"][0]["layers"][0]["offsets"] = Value::Null;
    assert_eq!(
        strip_fields(&output(null).unwrap(), false),
        strip_fields(&ordinary, false)
    );

    let mut metadata = old;
    metadata["layer_assignments"][0]["reference_extent"] = json!(2.5);
    let extent = output(metadata).unwrap();
    assert!(extent.contains(",.AXIS2.,.POSITIVE.,-0.125,2.5);"));
    assert!(!extent.contains("=IFCMATERIALLAYERWITHOFFSETS("));
    assert_eq!(extent.matches("=IFCMATERIALLAYER(").count(), 3);
}

#[test]
fn preserves_multiple_explicit_edge_slots_and_does_not_infer_sense() {
    let (_, mut meta) = source();
    let layers = meta["layer_assignments"][0]["layers"]
        .as_array_mut()
        .unwrap();
    layers[0]["offsets"] = json!({"direction":"AXIS1","values":[0,0.25]});
    layers[1]["offsets"] = json!({"direction":"AXIS3","values":[0,-0.0625]});
    let text = output(meta).unwrap();
    assert!(text.contains("'External cladding',$,$,$,.AXIS1.,(0.0,0.25));"));
    assert!(text.contains("'Core',$,$,$,.AXIS3.,(0.0,-0.0625));"));
    assert_eq!(text.matches("=IFCMATERIALLAYERWITHOFFSETS(").count(), 2);
    assert_eq!(text.matches("=IFCMATERIALLAYER(").count(), 1);
}

#[test]
fn positioned_slab_can_write_offsets_along_another_axis() {
    let (_, mut meta) = source();
    let assignment = &mut meta["layer_assignments"][0];
    assignment["element_id"] = json!("0X00000000000000000005");
    assignment["axis"] = json!("AXIS3");
    assignment["offset"] = json!(0);
    assignment["wall_axis"] = Value::Null;
    assignment["layers"][1]["thickness"] = json!(0.0625);
    assignment["layers"].as_array_mut().unwrap().pop();
    assignment["layers"][0]["offsets"] = json!({"direction":"AXIS1","values":[-0.0625,0]});
    let text = output(meta).unwrap();
    assert!(text.contains(",.AXIS3.,.POSITIVE.,0.0,2.5);"));
    assert!(text.contains("'External cladding',$,$,$,.AXIS1.,(-0.0625,0.0));"));
    assert_eq!(text.matches("=IFCMATERIALLAYERWITHOFFSETS(").count(), 1);
    assert_eq!(text.matches("=IFCRELASSOCIATESMATERIAL(").count(), 1);
}

#[test]
fn rejects_unrepresentable_pairings_without_applying_them_to_geometry() {
    let (_, meta) = source();
    for (field, value, why) in [
        (
            "reference_extent",
            Value::Null,
            "requires layer_assignments[0].reference_extent",
        ),
        (
            "reference_extent",
            json!(0),
            "layer_assignments[0].reference_extent: IfcPositiveLengthMeasure",
        ),
        (
            "reference_extent",
            json!(-1),
            "layer_assignments[0].reference_extent: IfcPositiveLengthMeasure",
        ),
    ] {
        let mut case = meta.clone();
        case["layer_assignments"][0][field] = value;
        let error = output(case).unwrap_err();
        assert!(error.contains(why), "{error}: expected {why}");
    }
    let mut same = meta.clone();
    same["layer_assignments"][0]["layers"][0]["offsets"]["direction"] = json!("AXIS2");
    let error = output(same).unwrap_err();
    assert!(
        error.contains("layer_assignments[0].layers[0].offsets.direction"),
        "{error}"
    );
    assert!(
        error.contains("must differ from LayerSetDirection"),
        "{error}"
    );

    let mut wrong_count = meta.clone();
    wrong_count["layer_assignments"][0]["layers"][0]["offsets"]["values"] = json!([0, 1, 2]);
    assert!(output(wrong_count)
        .unwrap_err()
        .contains("invalid annotation JSON"));

    let mut missing_usage = meta;
    let assignment = missing_usage["layer_assignments"][0]
        .as_object_mut()
        .unwrap();
    for field in ["axis", "sense", "offset", "wall_axis", "reference_extent"] {
        assignment.remove(field);
    }
    let error = output(missing_usage).unwrap_err();
    assert!(
        error.contains("layer_assignments[0].layers[0].offsets"),
        "{error}"
    );
    assert!(
        error.contains("requires explicitly authored layer set usage"),
        "{error}"
    );
}
