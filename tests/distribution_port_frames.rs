use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const PORT: &str = "0X00000000000000000001";
const HOST: &str = "0X00000000000000000002";
const NEST: &str = "0X00000000000000000003";
const SECOND: &str = "0x00000000000000000002";

fn base() -> Value {
    json!({
        "objects": [
            {"id":PORT,"ifc_class":"IfcDistributionPort","predefined_type":"PIPE",
             "port_frame":{"host_id":HOST,"origin":[3,4,5],"axis":[2,0,0],"ref_direction":[0.5,4,0]}},
            {"id":HOST,"ifc_class":"IfcPipeSegment","predefined_type":"RIGIDSEGMENT",
             "placement":{"origin":[40,30,20],"rotation_deg":90}}
        ],
        "relationships": [
            {"id":NEST,"kind":"nests","relating_id":HOST,"related_ids":[PORT]}
        ]
    })
}

fn export(meta: &Value) -> Result<String, String> {
    let source = format!("units(\"mm\")\n# sculta-ifc:begin v1\n# {meta}\n# sculta-ifc:end\n");
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let file = export_scene_ifc_with_data(&scene, &model, "port-frame.ifc")
        .map_err(|why| why.to_string())?;
    String::from_utf8(file).map_err(|why| why.to_string())
}

fn row<'a>(spf: &'a str, guid: &str, ty: &str) -> &'a str {
    let prefix = format!("={ty}('{guid}',");
    spf.lines()
        .find(|line| line.contains(&prefix))
        .unwrap_or_else(|| panic!("missing {prefix}"))
}

fn by_ref<'a>(spf: &'a str, id: &str, ty: &str) -> &'a str {
    let prefix = format!("{id}={ty}(");
    spf.lines()
        .find_map(|line| {
            line.strip_prefix(&prefix)
                .and_then(|v| v.strip_suffix(");"))
        })
        .unwrap_or_else(|| panic!("missing {prefix}"))
}

fn placement(product: &str) -> &str {
    product.split(',').nth(5).expect("IfcProduct placement")
}

#[test]
fn emits_port_axes_relative_to_the_placed_authored_host_even_in_reverse_input_order() {
    let mut data = base();
    for _ in 0..2 {
        let file = export(&data).unwrap();
        let host_id = placement(row(&file, HOST, "IFCPIPESEGMENT"));
        let port_id = placement(row(&file, PORT, "IFCDISTRIBUTIONPORT"));
        let args = by_ref(&file, port_id, "IFCLOCALPLACEMENT");
        let (reference, local_axes) = args.split_once(',').unwrap();
        assert_eq!(reference, host_id);
        let refs: Vec<_> = by_ref(&file, local_axes, "IFCAXIS2PLACEMENT3D")
            .split(',')
            .collect();
        assert_eq!(by_ref(&file, refs[0], "IFCCARTESIANPOINT"), "(3.0,4.0,5.0)");
        assert_eq!(by_ref(&file, refs[1], "IFCDIRECTION"), "(1.0,0.0,0.0)");
        assert_eq!(by_ref(&file, refs[2], "IFCDIRECTION"), "(0.125,1.0,0.0)");
        assert_eq!(file.matches("=IFCRELNESTS(").count(), 1);
        assert!(!file.contains("=IFCRELCONNECTSPORTS("));
        assert!(!file.contains("=IFCRELASSIGNSTOGROUP("));
        assert!(!file.contains("=IFCSHAPEREPRESENTATION("));
        data["objects"].as_array_mut().unwrap().reverse();
    }
}

#[test]
fn omitted_or_null_axis_pair_leaves_ifc_axes_unset() {
    let mut data = base();
    for axis in ["axis", "ref_direction"] {
        data["objects"][0]["port_frame"]
            .as_object_mut()
            .unwrap()
            .remove(axis);
    }
    for with_null in [false, true] {
        if with_null {
            data["objects"][0]["port_frame"]["axis"] = Value::Null;
            data["objects"][0]["port_frame"]["ref_direction"] = Value::Null;
        }
        let spf = export(&data).unwrap();
        let port = placement(row(&spf, PORT, "IFCDISTRIBUTIONPORT"));
        let local = by_ref(&spf, port, "IFCLOCALPLACEMENT")
            .split_once(',')
            .unwrap()
            .1;
        assert!(by_ref(&spf, local, "IFCAXIS2PLACEMENT3D").ends_with(",$,$"));
    }
}

#[test]
fn accepts_bounded_directions_across_large_and_small_scales() {
    let mut data = base();
    data["objects"][0]["port_frame"]["axis"] = json!([1.7e308, 0.0, 0.0]);
    data["objects"][0]["port_frame"]["ref_direction"] = json!([0.0, 1e-300, 0.0]);
    let spf = export(&data).unwrap();
    let port = placement(row(&spf, PORT, "IFCDISTRIBUTIONPORT"));
    let local = by_ref(&spf, port, "IFCLOCALPLACEMENT")
        .split_once(',')
        .unwrap()
        .1;
    let refs: Vec<_> = by_ref(&spf, local, "IFCAXIS2PLACEMENT3D")
        .split(',')
        .collect();
    assert_eq!(by_ref(&spf, refs[1], "IFCDIRECTION"), "(1.0,0.0,0.0)");
    assert_eq!(by_ref(&spf, refs[2], "IFCDIRECTION"), "(0.0,1.0,0.0)");
}

#[test]
fn rejects_partial_zero_and_parallel_directions() {
    for (field, input, why) in [
        ("axis", Value::Null, "supply both axis and ref_direction"),
        (
            "ref_direction",
            Value::Null,
            "supply both axis and ref_direction",
        ),
        ("axis", json!([0, 0, 0]), "axis must be finite and nonzero"),
        (
            "ref_direction",
            json!([0, 0, 0]),
            "ref_direction must be finite and nonzero",
        ),
        (
            "ref_direction",
            json!([-2, 0, 0]),
            "axis and ref_direction must not be parallel",
        ),
    ] {
        let mut data = base();
        data["objects"][0]["port_frame"][field] = input;
        let err = export(&data).unwrap_err();
        assert!(err.contains(why), "{err}");
    }
}

#[test]
fn rejects_nonexistent_wrong_unplaced_or_unauthored_hosts() {
    let mut data = base();
    data["objects"][0]["port_frame"]["host_id"] = json!(SECOND);
    assert!(export(&data)
        .unwrap_err()
        .contains("is not an authored occurrence"));
    let mut data = base();
    data["objects"][1]["ifc_class"] = json!("IfcWall");
    data["objects"][1]
        .as_object_mut()
        .unwrap()
        .remove("predefined_type");
    assert!(export(&data)
        .unwrap_err()
        .contains("must be an IfcDistributionElement occurrence"));
    let mut data = base();
    data["objects"][1]
        .as_object_mut()
        .unwrap()
        .remove("placement");
    assert!(export(&data)
        .unwrap_err()
        .contains("has no existing placement"));
    let mut data = base();
    data.as_object_mut().unwrap().remove("relationships");
    assert!(export(&data)
        .unwrap_err()
        .contains("requires an authored nests relationship"));
}

#[test]
fn prevents_conflicting_placements_and_unsupported_children_without_touching_legacy() {
    let mut data = base();
    data["objects"][0]["placement"] = json!({"origin":[0,0,0]});
    assert!(export(&data)
        .unwrap_err()
        .contains("port_frame conflicts with placement"));
    data["objects"][0]
        .as_object_mut()
        .unwrap()
        .remove("port_frame");
    assert!(export(&data).is_ok());

    let mut data = base();
    data["objects"].as_array_mut().unwrap().push(json!({
        "id":SECOND,"ifc_class":"IfcDistributionPort","placement":{"origin":[1,2,3]}
    }));
    data["relationships"].as_array_mut().unwrap().push(json!({
        "kind":"nests","relating_id":PORT,"related_ids":[SECOND]
    }));
    assert!(export(&data)
        .unwrap_err()
        .contains("port_frame does not support placement children"));
}
