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

fn selector(n: u32, include_empty_layers: bool) -> Value {
    let (link, sense, offset, extent, axis) = match n {
        5 => (36, "POSITIVE", -0.125, json!(3), json!([-2, 2])),
        6 => (37, "NEGATIVE", 0.125, Value::Null, Value::Null),
        _ => panic!("test fixture wall"),
    };
    let mut row = json!({
        "element_id":guid(n),
        "from_type_id":guid(30),
        "association_id":guid(link),
        "axis":"AXIS2",
        "sense":sense,
        "offset":offset,
        "reference_extent":extent,
        "wall_axis":axis
    });
    if include_empty_layers {
        row["layers"] = json!([]);
    }
    row
}

fn add_selector(data: &mut Value, row: Value) {
    data["layer_assignments"].as_array_mut().unwrap().push(row);
}

fn step_row<'a>(wire: &'a str, id: &str) -> &'a str {
    let pref = format!("{id}=");
    wire.lines().find(|line| line.starts_with(&pref)).unwrap()
}

fn exact_type_stack(wire: &str) -> &str {
    let mut sets = wire
        .lines()
        .filter(|line| line.contains("=IFCMATERIALLAYERSET("));
    let set = sets.next().expect("existing type set");
    assert!(sets.next().is_none(), "{wire}");
    let set_id = set.split_once('=').unwrap().0;
    let (wall_type, _) = record(wire, "IFCWALLTYPE", 30);
    let (_, assoc) = record(wire, "IFCRELASSOCIATESMATERIAL", 34);
    assert!(
        assoc.ends_with(&format!(",({wall_type}),{set_id});")),
        "{assoc}"
    );
    assert!(set.contains("'Authored common wall layers; occurrence material stays separate.'"));
    assert_eq!(wire.matches("=IFCMATERIALLAYER(").count(), 3);
    set_id
}

fn exact_usage<'a>(
    wire: &'a str,
    n: u32,
    typ: &str,
    sense: &str,
    offset: &str,
    extent: &str,
) -> &'a str {
    let (wall, _) = record(wire, "IFCWALL", n);
    let link = match n {
        5 => 36,
        6 => 37,
        _ => panic!("test fixture wall"),
    };
    let (_, assoc) = record(wire, "IFCRELASSOCIATESMATERIAL", link);
    let owner = format!(",({wall}),");
    let assoc_to = assoc.split_once(&owner).unwrap().1.trim_end_matches(");");
    let usage = step_row(wire, assoc_to);
    assert!(
        usage.ends_with(&format!(
            "=IFCMATERIALLAYERSETUSAGE({typ},.AXIS2.,.{sense}.,{offset},{extent});"
        )),
        "{usage}"
    );
    assoc_to
}

#[test]
fn reuses_exact_type_set_for_two_positioned_walls_in_any_assignment_order() {
    for order in [[0, 1, 2], [1, 0, 2], [2, 1, 0]] {
        let (_, mut meta) = fixture();
        meta["material_assignments"] = json!([]);
        let rows = [
            meta["layer_assignments"][0].clone(),
            selector(5, true),
            selector(6, false),
        ];
        meta["layer_assignments"] = json!(order.map(|index| rows[index].clone()));
        let wire = export(&meta).unwrap();
        let typ = exact_type_stack(&wire);
        let first = exact_usage(&wire, 5, typ, "POSITIVE", "-0.125", "3.0");
        let second = exact_usage(&wire, 6, typ, "NEGATIVE", "0.125", "$");
        assert_ne!(first, second);
        assert_eq!(wire.matches("=IFCMATERIALLAYERSETUSAGE(").count(), 2);
        assert_eq!(wire.matches("=IFCRELASSOCIATESMATERIAL(").count(), 3);
        assert_eq!(wire.matches("'Axis','Curve2D'").count(), 2);
        assert_eq!(wire.matches("'Body','SweptSolid'").count(), 2);
        assert_eq!(wire.matches("'Body','Tessellation'").count(), 1);
    }
}

#[test]
fn positioned_wall_reuses_type_set_and_preserves_other_occurrence_direct_override() {
    let (_, mut meta) = fixture();
    add_selector(&mut meta, selector(5, false));
    let wire = export(&meta).unwrap();
    let typ = exact_type_stack(&wire);
    let usage = exact_usage(&wire, 5, typ, "POSITIVE", "-0.125", "3.0");
    let (other, _) = record(&wire, "IFCWALL", 6);
    let (_, override_assoc) = record(&wire, "IFCRELASSOCIATESMATERIAL", 35);
    let source = override_assoc
        .split_once(&format!(",({other}),"))
        .unwrap()
        .1
        .trim_end_matches(");");
    assert_ne!(source, usage);
    assert!(step_row(&wire, source).ends_with("=IFCMATERIAL('Authored direct override',$,$);"));
    assert_eq!(wire.matches("=IFCMATERIALLAYERSETUSAGE(").count(), 1);
    assert_eq!(wire.matches("=IFCRELASSOCIATESMATERIAL(").count(), 3);
    assert_eq!(wire.matches("'Axis','Curve2D'").count(), 1);
    assert_eq!(wire.matches("'Body','SweptSolid'").count(), 1);
    assert_eq!(wire.matches("'Body','Tessellation'").count(), 2);
}

#[test]
fn only_the_selector_path_can_omit_or_empty_literal_layers() {
    for absent in [false, true] {
        let (_, mut meta) = fixture();
        if absent {
            meta["layer_assignments"][0]
                .as_object_mut()
                .unwrap()
                .remove("layers");
        } else {
            meta["layer_assignments"][0]["layers"] = json!([]);
        }
        rejects(&meta, "layers");
    }
    let (_, mut explicit_null) = fixture();
    explicit_null["layer_assignments"][0]["from_type_id"] = Value::Null;
    let wire = export(&explicit_null).unwrap();
    assert_eq!(wire.matches("=IFCMATERIALLAYERSET(").count(), 1);
    assert!(!wire.contains("=IFCMATERIALLAYERSETUSAGE("));
}

#[test]
fn rejects_missing_wrong_ambiguous_or_mismatched_selector_sources() {
    let selected = || {
        let (_, mut meta) = fixture();
        add_selector(&mut meta, selector(5, false));
        meta
    };
    let mut missing = selected();
    missing["layer_assignments"][1]["from_type_id"] = json!(guid(40));
    rejects(&missing, "from_type_id");

    let mut missing_stack = selected();
    missing_stack["layer_assignments"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    rejects(&missing_stack, "from_type_id");

    let mut wrong_class = selected();
    wrong_class["types"].as_array_mut().unwrap().push(json!({
        "id":guid(40),"ifc_class":"IfcSlabType","name":"Independent slab type","predefined_type":"FLOOR"
    }));
    wrong_class["layer_assignments"][1]["from_type_id"] = json!(guid(40));
    rejects(&wrong_class, "IfcWallType");

    let mut unassigned = selected();
    unassigned["types"].as_array_mut().unwrap().push(json!({
        "id":guid(40),"ifc_class":"IfcWallType","name":"Unassigned alternate wall type","predefined_type":"SOLIDWALL"
    }));
    unassigned["layer_assignments"][1]["from_type_id"] = json!(guid(40));
    let mut alternate = unassigned["layer_assignments"][0].clone();
    alternate["type_id"] = json!(guid(40));
    alternate["association_id"] = json!(guid(41));
    add_selector(&mut unassigned, alternate);
    rejects(&unassigned, "from_type_id");

    let mut duplicate = selected();
    let mut copied_set = duplicate["layer_assignments"][0].clone();
    copied_set["association_id"] = json!(guid(38));
    add_selector(&mut duplicate, copied_set);
    rejects(&duplicate, "from_type_id");

    let mut mismatch = selected();
    mismatch["layer_assignments"][0]["layers"][1]["thickness"] = json!(0.25);
    rejects(&mismatch, "do not fit the swept body");
}

#[test]
fn rejects_conflicting_supplied_occurrence_fields_and_direct_material() {
    let (_, mut initial) = fixture();
    add_selector(&mut initial, selector(5, false));
    for (field, value, why) in [
        ("axis", json!("AXIS3"), "AXIS2"),
        ("offset", Value::Null, "offset"),
        ("layers", json!([{"thickness":0.25}]), "layers"),
        ("name", json!("Conflicting independent set name"), "name"),
        (
            "description",
            json!("Conflicting independent set description"),
            "description",
        ),
        ("type_id", json!(guid(30)), "element_id"),
    ] {
        let mut data = initial.clone();
        data["layer_assignments"][1][field] = value;
        rejects(&data, why);
    }
    let (_, mut selected_with_direct) = fixture();
    add_selector(&mut selected_with_direct, selector(6, true));
    rejects(
        &selected_with_direct,
        "only one physical material assignment",
    );
}

#[test]
fn rejects_raw_overlap_only_for_selected_wall_and_source_type() {
    let (_, mut initial) = fixture();
    add_selector(&mut initial, selector(5, true));
    for target in [5, 30] {
        let mut meta = initial.clone();
        meta["ifc_records"] = json!([
            {"entity":"IfcMaterial","key":"raw-other-mat","fields":{"Name":"Unrelated raw material"}},
            {"entity":"IfcRelAssociatesMaterial","fields":{
                "GlobalId":guid(40),"RelatedObjects":[{"ref":guid(target)}],
                "RelatingMaterial":{"ref":"raw-other-mat"}
            }}
        ]);
        rejects(&meta, "RelatedObjects");
    }
    let mut competing_type = initial.clone();
    competing_type["ifc_records"] = json!([{"entity":"IfcRelDefinesByType","fields":{
        "GlobalId":guid(40),"RelatedObjects":[{"ref":guid(5)}],"RelatingType":{"ref":guid(30)}
    }}]);
    rejects(&competing_type, "RelatedObjects");

    let mut separate = initial;
    separate["ifc_records"] = json!([
        {"entity":"IfcMaterial","key":"raw-floor-mat","fields":{"Name":"Authored independent floor material"}},
        {"entity":"IfcRelAssociatesMaterial","fields":{
            "GlobalId":guid(40),"RelatedObjects":[{"ref":guid(7)}],
            "RelatingMaterial":{"ref":"raw-floor-mat"}
        }}
    ]);
    let wire = export(&separate).unwrap();
    let typ = exact_type_stack(&wire);
    exact_usage(&wire, 5, typ, "POSITIVE", "-0.125", "3.0");
    let (floor, _) = record(&wire, "IFCSLAB", 7);
    let (_, floor_assoc) = record(&wire, "IFCRELASSOCIATESMATERIAL", 40);
    assert!(
        floor_assoc.contains(&format!(",({floor}),")),
        "{floor_assoc}"
    );
}
