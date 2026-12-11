use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/type-layer-set/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";

fn guid(n: u32) -> String {
    format!("0R{n:020}")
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

fn source(data: &Value) -> String {
    format!("{}{START}# {data}\n{END}\n", fixture().0)
}

fn export(data: &Value) -> Result<String, String> {
    let input = source(data);
    let meta = parse_model_data(&input).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &input).map_err(|why| why.to_string())?;
    let bytes =
        export_scene_ifc_with_data(&scene, &meta, "layers.ifc").map_err(|why| why.to_string())?;
    Ok(String::from_utf8(bytes).unwrap())
}

fn record<'a>(wire: &'a str, cls: &str, n: u32) -> (&'a str, &'a str) {
    let head = format!("={cls}('{}',", guid(n));
    let line = wire.lines().find(|line| line.contains(&head)).unwrap();
    (line.split_once('=').unwrap().0, line)
}

fn rejects(data: &Value, message: &str) {
    let err = export(data).unwrap_err();
    assert!(err.contains(message), "wanted {message}; got {err}");
}

#[test]
fn emits_one_explicit_type_set_and_preserves_the_direct_occurrence_override() {
    let (_, meta) = fixture();
    let wire = export(&meta).unwrap();
    let (typ, _) = record(&wire, "IFCWALLTYPE", 30);
    let (other, _) = record(&wire, "IFCWALL", 6);
    let (_, set_rel) = record(&wire, "IFCRELASSOCIATESMATERIAL", 34);
    let (_, override_rel) = record(&wire, "IFCRELASSOCIATESMATERIAL", 35);
    let set = wire
        .lines()
        .find(|line| line.contains("=IFCMATERIALLAYERSET("))
        .unwrap();
    let set_id = set.split_once('=').unwrap().0;
    assert!(
        set_rel.ends_with(&format!(",({typ}),{set_id});")),
        "{set_rel}"
    );
    assert!(
        override_rel.contains(&format!(",({other}),")),
        "{override_rel}"
    );
    assert!(set.contains("'Authored common wall layers; occurrence material stays separate.'"));
    assert_eq!(wire.matches("=IFCRELASSOCIATESMATERIAL(").count(), 2);
    assert_eq!(wire.matches("=IFCMATERIALLAYERSET(").count(), 1);
    assert_eq!(wire.matches("=IFCMATERIALLAYER(").count(), 3);
    assert_eq!(wire.matches("'Body','Tessellation'").count(), 3);
    assert!(!wire.contains("=IFCMATERIALLAYERSETUSAGE("));
}

#[test]
fn keeps_existing_occurrence_layer_set_and_explicit_null_type_id() {
    let (_, mut meta) = fixture();
    meta["layer_assignments"][0]["type_id"] = Value::Null;
    meta["layer_assignments"][0]["element_id"] = json!(guid(5));
    let wire = export(&meta).unwrap();
    let (wall, _) = record(&wire, "IFCWALL", 5);
    let (_, set_rel) = record(&wire, "IFCRELASSOCIATESMATERIAL", 34);
    assert!(set_rel.contains(&format!(",({wall}),")), "{set_rel}");
    assert_eq!(wire.matches("=IFCMATERIALLAYERSET(").count(), 1);
    assert_eq!(wire.matches("=IFCRELASSOCIATESMATERIAL(").count(), 2);
}

#[test]
fn rejects_both_or_no_authored_endpoint() {
    let (_, mut meta) = fixture();
    meta["layer_assignments"][0]["element_id"] = json!(guid(5));
    rejects(&meta, "supply exactly one of element_id or type_id");
    meta["layer_assignments"][0]["element_id"] = Value::Null;
    meta["layer_assignments"][0]["type_id"] = Value::Null;
    rejects(&meta, "supply exactly one of element_id or type_id");
}

#[test]
fn rejects_unknown_or_non_element_native_type() {
    let (_, mut meta) = fixture();
    meta["layer_assignments"][0]["type_id"] = json!(guid(42));
    rejects(&meta, "unknown authored type");
    meta["types"].as_array_mut().unwrap().push(json!({
        "id": guid(40), "ifc_class":"IfcSpaceType", "name":"Separate room type", "predefined_type":"SPACE"
    }));
    meta["layer_assignments"][0]["type_id"] = json!(guid(40));
    rejects(
        &meta,
        "has class IfcSpaceType; expected an authored IfcElementType",
    );
}

#[test]
fn never_converts_type_layers_to_positioned_usage_or_edge_offsets() {
    for (field, value) in [
        ("axis", json!("AXIS2")),
        ("sense", json!("POSITIVE")),
        ("offset", json!(0.0)),
        ("wall_axis", json!([0, 4])),
        ("reference_extent", json!(4.0)),
    ] {
        let (_, mut meta) = fixture();
        meta["layer_assignments"][0][field] = value;
        rejects(
            &meta,
            &format!("{field}: type_id accepts only an unpositioned"),
        );
    }
    let (_, mut meta) = fixture();
    meta["layer_assignments"][0]["layers"][0]["offsets"] =
        json!({"direction":"AXIS3","values":[-0.125,0.25]});
    rejects(
        &meta,
        "offsets: type_id accepts only ordinary unpositioned layers",
    );
}
