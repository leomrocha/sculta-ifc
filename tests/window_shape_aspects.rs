use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/window-shape-aspects/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";

fn guid(n: u32) -> String {
    format!("0D{:020}", n + 100)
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

fn object(m: &mut Value, n: u32) -> &mut Value {
    let key = guid(n);
    m["objects"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["id"].as_str() == Some(key.as_str()))
        .unwrap()
}

fn record<'a>(m: &'a mut Value, key: &str) -> &'a mut Value {
    m["ifc_records"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["key"].as_str() == Some(key))
        .unwrap()
}

fn export(data: Value) -> Result<String, String> {
    let (scene, _) = fixture();
    let source = format!("{scene}{START}# {data}\n{END}\n");
    let metadata = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let out = export_scene_ifc_with_data(&scene, &metadata, "window.ifc")
        .map_err(|why| why.to_string())?;
    Ok(String::from_utf8(out).unwrap())
}

fn window_definition(wire: &str) -> &str {
    let token = format!("=IFCWINDOW('{}',", guid(5));
    let fields = wire
        .lines()
        .find_map(|line| line.split_once(&token))
        .unwrap()
        .1;
    fields.split(',').nth(5).unwrap()
}

fn aspect_fields<'a>(wire: &'a str, label: &str) -> &'a str {
    let marker = format!(",'{label}',");
    wire.lines()
        .find(|line| line.contains("=IFCSHAPEASPECT(") && line.contains(&marker))
        .unwrap()
}

fn rejects(data: Value, field: &str, detail: &str) {
    let reason = export(data).unwrap_err();
    assert!(
        reason.contains(field) && reason.contains(detail),
        "wanted {field:?} / {detail:?}; got {reason}"
    );
}

#[test]
fn attaches_exact_existing_aspects_only_to_the_authored_window_definition() {
    let (_, mut meta) = fixture();
    let bound = export(meta.clone()).unwrap();
    let pds = window_definition(&bound);
    assert!(pds.starts_with('#'));
    assert!(aspect_fields(&bound, "Glazing").ends_with(&format!(",.T.,{pds});")));
    assert!(aspect_fields(&bound, "Frame").ends_with(&format!(",.U.,{pds});")));
    assert_eq!(bound.matches("=IFCSHAPEASPECT(").count(), 2);

    object(&mut meta, 5)
        .as_object_mut()
        .unwrap()
        .remove("shape_aspects");
    let unbound = export(meta).unwrap();
    assert_eq!(window_definition(&unbound), pds);
    let definition = |text: &str| {
        text.lines()
            .find(|line| line.starts_with(&format!("{pds}=IFCPRODUCTDEFINITIONSHAPE(")))
            .unwrap()
            .to_owned()
    };
    assert_eq!(definition(&bound), definition(&unbound));
    for label in ["Glazing", "Frame"] {
        let attached = aspect_fields(&bound, label);
        let before = format!(
            "{},$);",
            attached.strip_suffix(&format!(",{pds});")).unwrap()
        );
        assert_eq!(before, aspect_fields(&unbound, label));
    }
    assert!(bound.contains("=IFCMATERIALCONSTITUENTSET("));
    assert!(!bound.contains("=IFCOPENINGELEMENT("));
}

#[test]
fn null_and_empty_lists_preserve_unowned_raw_records_without_generating_an_owner() {
    let (_, mut meta) = fixture();
    for omission in [json!([]), Value::Null] {
        object(&mut meta, 5)["shape_aspects"] = omission;
        let wire = export(meta.clone()).unwrap();
        assert_eq!(wire.matches("=IFCSHAPEASPECT(").count(), 2);
        assert!(aspect_fields(&wire, "Glazing").ends_with(",.T.,$);"));
        assert!(aspect_fields(&wire, "Frame").ends_with(",.U.,$);"));
    }
}

#[test]
fn rejects_an_existing_owner_wrong_class_and_no_existing_pds() {
    let (_, mut meta) = fixture();
    record(&mut meta, "glass-a-aspect")["fields"]["PartOfProductDefinitionShape"] =
        json!({"ref":"explicit-existing-owner"});
    rejects(
        meta,
        "shape_aspects[0].ref",
        "already has an authored PartOfProductDefinitionShape",
    );

    let (_, mut meta) = fixture();
    object(&mut meta, 5)["shape_aspects"] = json!([{"ref":"glass-a-rep"}]);
    rejects(
        meta,
        "shape_aspects[0].ref",
        "expected authored IfcShapeAspect",
    );

    let (_, mut meta) = fixture();
    meta["objects"].as_array_mut().unwrap().push(json!({
        "id":guid(6),"ifc_class":"IfcCovering","name":"Unmodelled fixture trim",
        "shape_aspects":[{"ref":"glass-a-aspect"}]
    }));
    rejects(
        meta,
        "shape_aspects",
        "requires an existing IfcProductDefinitionShape",
    );
}

#[test]
fn refuses_a_second_owner_in_the_same_list_or_on_another_product() {
    let (_, mut meta) = fixture();
    object(&mut meta, 5)["shape_aspects"] =
        json!([{"ref":"glass-a-aspect"},{"ref":"glass-a-aspect"}]);
    rejects(meta, "shape_aspects[1].ref", "already attached");

    let (_, mut meta) = fixture();
    object(&mut meta, 4)["shape_aspects"] = json!([{"ref":"glass-a-aspect"}]);
    rejects(meta, "shape_aspects[0].ref", "already attached");
}

#[test]
fn scoped_wr11_rejects_another_aspect_product_representation_or_map_owner() {
    for competing_shape in [
        json!({"entity":"IfcShapeAspect","key":"second-aspect","fields":{
            "ShapeRepresentations":[{"ref":"glass-a-rep"}],"ProductDefinitional":true
        }}),
        json!({"entity":"IfcProductDefinitionShape","key":"second-definition","fields":{
            "Representations":[{"ref":"glass-a-rep"}]
        }}),
        json!({"entity":"IfcRepresentationMap","key":"second-map","fields":{
            "MappingOrigin":{"ref":"axis"},"MappedRepresentation":{"ref":"glass-a-rep"}
        }}),
    ] {
        let (_, mut meta) = fixture();
        meta["ifc_records"]
            .as_array_mut()
            .unwrap()
            .push(competing_shape);
        rejects(meta, "IfcShapeModel.WR11", "glass-a-rep");
    }
}
