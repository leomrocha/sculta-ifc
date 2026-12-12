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
    export_with_scene(scene, data)
}

fn export_with_scene(scene: &str, data: Value) -> Result<String, String> {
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
    let (scene, _) = fixture();
    rejects_in(scene, data, field, detail);
}

fn rejects_in(scene: &str, data: Value, field: &str, detail: &str) {
    let reason = export_with_scene(scene, data).unwrap_err();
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

const MAP_TYPE: u32 = 24;
const MAP_RELATION: u32 = 25;
const MAPPED_A: u32 = 7;
const MAPPED_B: u32 = 8;
const MAPPED_UNTYPED: u32 = 9;
const SHARED_ASPECTS: &str = "body_map_shape_aspects";

fn repeated_fixture() -> (String, Value) {
    let (scene, mut data) = fixture();
    let scene = format!(
        "{scene}window_stock=box(1.25,.125,1,z0=0)\n\
         inst(window_stock,at=[(4,.5,1),(8,.5,1),(12,.5,1)],name=\"repeat\",group=\"house/windows\")\n"
    );
    for (number, x, angle) in [
        (MAPPED_A, 4, 90),
        (MAPPED_B, 8, 90),
        (MAPPED_UNTYPED, 12, 90),
    ] {
        data["objects"].as_array_mut().unwrap().push(json!({
            "id":guid(number),"ifc_class":"IfcWindow","name":format!("Repeated window {number}"),
            "select":{"kind":"instance","name":format!("repeat_{}", number - MAPPED_A),"group":"house/windows"},
            "placement":{"origin":[x,0.5,1],"rotation_deg":angle},
            "overall_height":1.0,"overall_width":1.25
        }));
        data["relationships"][2]["related_ids"]
            .as_array_mut()
            .unwrap()
            .push(json!(guid(number)));
    }
    data["types"] = json!([{
        "id":guid(MAP_TYPE), "relationship_id":guid(MAP_RELATION), "name":"Repeated window type",
        "ifc_class":"IfcWindowType","predefined_type":"WINDOW","operation_type":"SINGLE_PANEL",
        "occurrence_ids":[guid(MAPPED_A),guid(MAPPED_B)],"body_map_from_occurrence":guid(MAPPED_B)
    }]);
    for label in ["glass", "frame"] {
        let mut rep = record(&mut data, &format!("{label}-a-rep")).clone();
        rep["key"] = json!(format!("map-{label}-rep"));
        data["ifc_records"].as_array_mut().unwrap().push(rep);
        let mut aspect = record(&mut data, &format!("{label}-a-aspect")).clone();
        aspect["key"] = json!(format!("map-{label}-aspect"));
        aspect["fields"]["Name"] = json!(format!("Map {label}"));
        aspect["fields"]["ShapeRepresentations"] = json!([{"ref":format!("map-{label}-rep")}]);
        data["ifc_records"].as_array_mut().unwrap().push(aspect);
    }
    (scene, data)
}

fn map_aliases() -> Value {
    json!([{"ref":"map-glass-aspect"},{"ref":"map-frame-aspect"}])
}

fn step_entity<'a>(wire: &'a str, id: &str, entity: &str) -> &'a str {
    let prefix = format!("{id}={entity}(");
    wire.lines()
        .find_map(|line| line.strip_prefix(&prefix))
        .unwrap()
        .strip_suffix(");")
        .unwrap()
}

fn step_root<'a>(wire: &'a str, entity: &str, n: u32) -> (String, &'a str) {
    let key = format!("={entity}('{}',", guid(n));
    let (id, fields) = wire.lines().find_map(|line| line.split_once(&key)).unwrap();
    (id.to_owned(), fields.strip_suffix(");").unwrap())
}

fn mapped_rep_source(wire: &str, n: u32) -> &str {
    let (_, fields) = step_root(wire, "IFCWINDOW", n);
    let pds = fields.split(',').nth(5).unwrap();
    let pds = step_entity(wire, pds, "IFCPRODUCTDEFINITIONSHAPE");
    let rep = pds
        .strip_prefix("$,$,(")
        .unwrap()
        .strip_suffix(')')
        .unwrap();
    let rep = step_entity(wire, rep, "IFCSHAPEREPRESENTATION");
    let item = rep
        .split_once(",'Body','MappedRepresentation',(")
        .unwrap()
        .1
        .strip_suffix(')')
        .unwrap();
    step_entity(wire, item, "IFCMAPPEDITEM")
        .split_once(',')
        .unwrap()
        .0
}

fn map_fields(wire: &str) -> &str {
    let (_, fields) = step_root(wire, "IFCWINDOWTYPE", MAP_TYPE);
    fields.split(',').nth(5).unwrap()
}

#[test]
fn attaches_only_authored_aspects_to_the_existing_window_map() {
    let (scene, mut data) = repeated_fixture();
    let baseline = export_with_scene(&scene, data.clone()).unwrap();
    data["types"][0][SHARED_ASPECTS] = map_aliases();
    let bound = export_with_scene(&scene, data).unwrap();
    let handle = map_fields(&bound).trim_matches(['(', ')']);
    assert!(handle.starts_with('#'));
    assert_eq!(map_fields(&bound), map_fields(&baseline));
    for key in [MAPPED_A, MAPPED_B, MAPPED_UNTYPED] {
        assert_eq!(mapped_rep_source(&bound, key), handle);
        assert_eq!(mapped_rep_source(&baseline, key), handle);
        assert_eq!(
            step_root(&baseline, "IFCWINDOW", key),
            step_root(&bound, "IFCWINDOW", key)
        );
    }
    assert_eq!(
        step_root(&baseline, "IFCRELDEFINESBYTYPE", MAP_RELATION),
        step_root(&bound, "IFCRELDEFINESBYTYPE", MAP_RELATION)
    );
    assert_eq!(
        step_entity(&baseline, handle, "IFCREPRESENTATIONMAP"),
        step_entity(&bound, handle, "IFCREPRESENTATIONMAP")
    );
    assert_eq!(
        baseline.matches("=IFCREPRESENTATIONMAP(").count(),
        bound.matches("=IFCREPRESENTATIONMAP(").count()
    );
    assert_eq!(
        baseline.matches("=IFCSHAPEASPECT(").count(),
        bound.matches("=IFCSHAPEASPECT(").count()
    );
    for (label, logical) in [("Map glass", ".T."), ("Map frame", ".U.")] {
        let attached = aspect_fields(&bound, label);
        assert!(attached.ends_with(&format!(",{logical},{handle});")));
        let unbound = format!(
            "{},$);",
            attached.strip_suffix(&format!(",{handle});")).unwrap()
        );
        assert_eq!(unbound, aspect_fields(&baseline, label));
    }
    for label in ["Glazing", "Frame"] {
        assert_eq!(
            aspect_fields(&baseline, label),
            aspect_fields(&bound, label)
        );
    }
}

#[test]
fn omitted_null_and_empty_leave_the_map_aspects_unbound() {
    let (scene, mut data) = repeated_fixture();
    let original = export_with_scene(&scene, data.clone()).unwrap();
    for value in [Value::Null, json!([])] {
        data["types"][0][SHARED_ASPECTS] = value;
        let candidate = export_with_scene(&scene, data.clone()).unwrap();
        for label in ["Map glass", "Map frame", "Glazing", "Frame"] {
            assert_eq!(
                aspect_fields(&original, label),
                aspect_fields(&candidate, label)
            );
        }
        assert_eq!(map_fields(&original), map_fields(&candidate));
    }
    data["types"][0]["ifc_class"] = json!("IfcDoorType");
    data["types"][0]["operation_type"] = json!("SINGLE_SWING_LEFT");
    data["types"][0]["predefined_type"] = json!("DOOR");
    for number in [MAPPED_A, MAPPED_B] {
        object(&mut data, number)["ifc_class"] = json!("IfcDoor");
    }
    let other_type = export_with_scene(&scene, data).unwrap();
    assert!(other_type.contains("=IFCDOORTYPE("));
    assert!(aspect_fields(&other_type, "Map glass").ends_with(",$);"));
}

#[test]
fn refuses_missing_or_incompatible_map_selectors_without_an_implicit_map() {
    let (scene, mut data) = repeated_fixture();
    data["types"][0][SHARED_ASPECTS] = map_aliases();
    let mut no_map = data.clone();
    no_map["types"][0]["body_map_from_occurrence"] = Value::Null;
    rejects_in(
        &scene,
        no_map,
        SHARED_ASPECTS,
        "requires body_map_from_occurrence",
    );
    let mut door_type = data.clone();
    door_type["types"][0]["ifc_class"] = json!("IfcDoorType");
    rejects_in(
        &scene,
        door_type,
        SHARED_ASPECTS,
        "requires a native IfcWindowType",
    );
    let mut untyped = data.clone();
    untyped["types"][0]["body_map_from_occurrence"] = json!(guid(MAPPED_UNTYPED));
    rejects_in(
        &scene,
        untyped,
        "body_map_from_occurrence",
        "authored member of occurrence_ids",
    );
    object(&mut data, 5)
        .as_object_mut()
        .unwrap()
        .remove("predefined_type");
    data["types"][0]["occurrence_ids"] = json!([guid(5)]);
    data["types"][0]["body_map_from_occurrence"] = json!(guid(5));
    rejects_in(
        &scene,
        data,
        "body_map_from_occurrence",
        "has no existing native mapped Body",
    );
}

#[test]
fn refuses_preclaimed_or_duplicate_aspect_without_replacing_either_owner() {
    let (scene, base) = repeated_fixture();
    for (aliases, diagnostic) in [
        (json!([{"ref":"glass-a-aspect"}]), "already attached"),
        (
            json!([{"ref":"map-glass-aspect"},{"ref":"map-glass-aspect"}]),
            "already attached",
        ),
        (
            json!([{"ref":"map-glass-rep"}]),
            "expected authored IfcShapeAspect",
        ),
        (
            json!([{"ref":"absent-aspect"}]),
            "unknown authored IFC record reference",
        ),
        (json!([{"ref":" \t "}]), "must not be blank"),
    ] {
        let mut data = base.clone();
        data["types"][0][SHARED_ASPECTS] = aliases;
        rejects_in(&scene, data, SHARED_ASPECTS, diagnostic);
    }
    let mut data = base;
    data["types"][0][SHARED_ASPECTS] = map_aliases();
    record(&mut data, "map-glass-aspect")["fields"]["PartOfProductDefinitionShape"] =
        json!({"ref":"explicit-owner"});
    rejects_in(
        &scene,
        data,
        SHARED_ASPECTS,
        "already has an authored PartOfProductDefinitionShape",
    );
}

#[test]
fn refuses_duplicate_shape_model_ownership_on_the_attached_map_path() {
    let (scene, mut data) = repeated_fixture();
    data["types"][0][SHARED_ASPECTS] = map_aliases();
    record(&mut data, "map-frame-aspect")["fields"]["ShapeRepresentations"] =
        json!([{"ref":"map-glass-rep"}]);
    rejects_in(
        &scene,
        data,
        "IfcShapeModel.WR11",
        "more than one shape-aspect owner",
    );
    let (scene, mut data) = repeated_fixture();
    data["types"][0][SHARED_ASPECTS] = map_aliases();
    data["ifc_records"].as_array_mut().unwrap().push(json!({
        "entity":"IfcRepresentationMap","key":"duplicate-map","fields":{
            "MappingOrigin":{"ref":"axis"},"MappedRepresentation":{"ref":"map-glass-rep"}
        }
    }));
    rejects_in(
        &scene,
        data,
        "IfcShapeModel.WR11",
        "already belongs to attached IfcShapeAspect",
    );
}
