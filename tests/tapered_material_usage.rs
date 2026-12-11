use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/tapered-material-usage/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";

fn guid(n: u32) -> String {
    format!("0V{n:020}")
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

fn write(meta: &Value) -> Result<String, String> {
    let input = format!("{}{START}# {meta}\n{END}\n", fixture().0);
    let meta = parse_model_data(&input).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &input).map_err(|why| why.to_string())?;
    let result =
        export_scene_ifc_with_data(&scene, &meta, "taper.ifc").map_err(|why| why.to_string())?;
    Ok(String::from_utf8(result).unwrap())
}

fn usage(meta: &mut Value) -> &mut Value {
    &mut meta["material_profile_sets"][0]["usages"][0]
}

fn record<'a>(wire: &'a str, class: &str, needle: &str) -> (&'a str, &'a str) {
    let marker = format!("={class}(");
    let line = wire
        .lines()
        .find(|line| line.contains(&marker) && line.contains(needle))
        .unwrap();
    (line.split_once('=').unwrap().0, line)
}

fn check_usage(wire: &str, expected_end: &str) {
    let (start, _) = record(
        wire,
        "IFCMATERIALPROFILESET",
        "'start material profile set'",
    );
    let (end, _) = record(wire, "IFCMATERIALPROFILESET", expected_end);
    let (placed, line) = record(wire, "IFCMATERIALPROFILESETUSAGETAPERING", "");
    assert!(
        line.ends_with(&format!("({start},5,3.0,{end},3);")),
        "{line}"
    );
    let (column, _) = record(wire, "IFCCOLUMN", &guid(4));
    let (_, relation) = record(wire, "IFCRELASSOCIATESMATERIAL", &guid(39));
    assert!(
        relation.ends_with(&format!("({column}),{placed});")),
        "{relation}"
    );
    assert_eq!(wire.matches("=IFCMATERIALPROFILESET(").count(), 2);
    assert_eq!(
        wire.matches("=IFCMATERIALPROFILESETUSAGETAPERING(").count(),
        1
    );
    assert_eq!(wire.matches("=IFCMATERIAL(").count(), 1);
    assert_eq!(wire.matches("=IFCEXTRUDEDAREASOLIDTAPERED(").count(), 1);
}

fn rejects(meta: &Value, terms: &[&str]) {
    let error = write(meta).unwrap_err();
    assert!(
        terms.iter().all(|term| error.contains(term)),
        "wanted {terms:?}; got {error}"
    );
}

#[test]
fn forward_and_backward_keys_preserve_roles_and_exact_reused_profile_sets() {
    let (_, mut meta) = fixture();
    check_usage(&write(&meta).unwrap(), "'end material profile set'");
    meta["material_profile_sets"]
        .as_array_mut()
        .unwrap()
        .swap(0, 1);
    check_usage(&write(&meta).unwrap(), "'end material profile set'");
}

#[test]
fn allows_same_set_and_keeps_independent_null_placement_fields() {
    let (_, mut meta) = fixture();
    usage(&mut meta)["end_profile_set_key"] = json!("start-set");
    check_usage(&write(&meta).unwrap(), "'start material profile set'");
    usage(&mut meta)
        .as_object_mut()
        .unwrap()
        .remove("reference_extent");
    usage(&mut meta)["cardinal_point"] = Value::Null;
    usage(&mut meta)["cardinal_end_point"] = Value::Null;
    let wire = write(&meta).unwrap();
    let (start, _) = record(
        &wire,
        "IFCMATERIALPROFILESET",
        "'start material profile set'",
    );
    let (_, line) = record(&wire, "IFCMATERIALPROFILESETUSAGETAPERING", "");
    assert!(
        line.ends_with(&format!("({start},$,$,{start},$);")),
        "{line}"
    );
    usage(&mut meta)["cardinal_end_point"] = json!(20);
    assert!(record(
        &write(&meta).unwrap(),
        "IFCMATERIALPROFILESETUSAGETAPERING",
        ""
    )
    .1
    .ends_with(",20);"));
}

#[test]
fn old_plain_and_omitted_routes_write_only_the_requested_data() {
    let (_, mut meta) = fixture();
    usage(&mut meta)["end_profile_set_key"] = Value::Null;
    usage(&mut meta)["cardinal_end_point"] = Value::Null;
    let wire = write(&meta).unwrap();
    let (start, _) = record(
        &wire,
        "IFCMATERIALPROFILESET",
        "'start material profile set'",
    );
    assert!(record(&wire, "IFCMATERIALPROFILESETUSAGE", "")
        .1
        .ends_with(&format!("({start},5,3.0);")));
    assert!(!wire.contains("=IFCMATERIALPROFILESETUSAGETAPERING("));
    meta["material_profile_sets"][0]["usages"] = json!([]);
    let wire = write(&meta).unwrap();
    assert!(!wire.contains("=IFCMATERIALPROFILESETUSAGE("));
    assert!(!wire.contains("=IFCRELASSOCIATESMATERIAL("));
    assert_eq!(wire.matches("=IFCMATERIALPROFILESET(").count(), 2);
}

#[test]
fn extent_is_required_by_start_offsets_only() {
    let (_, mut meta) = fixture();
    usage(&mut meta)["reference_extent"] = Value::Null;
    meta["material_profile_sets"][1]["profiles"][0]["offset_values"] = json!([-0.25, 0.125]);
    let wire = write(&meta).unwrap();
    assert!(wire.contains("(-0.25,0.125)"));
    let (_, line) = record(&wire, "IFCMATERIALPROFILESETUSAGETAPERING", "");
    let (start, _) = record(
        &wire,
        "IFCMATERIALPROFILESET",
        "'start material profile set'",
    );
    let (end, _) = record(&wire, "IFCMATERIALPROFILESET", "'end material profile set'");
    assert!(line.ends_with(&format!("({start},5,$,{end},3);")));
    meta["material_profile_sets"][0]["profiles"][0]["offset_values"] = json!([-0.125, 0.25]);
    rejects(&meta, &["reference_extent", "offsets"]);
}

#[test]
fn invalid_local_references_and_end_cardinal_are_not_silently_discarded() {
    let (_, mut meta) = fixture();
    usage(&mut meta)["end_profile_set_key"] = json!("End-set");
    rejects(
        &meta,
        &["end_profile_set_key", "unknown authored profile set"],
    );
    usage(&mut meta)["end_profile_set_key"] = Value::Null;
    rejects(
        &meta,
        &["cardinal_end_point", "requires end_profile_set_key"],
    );
    usage(&mut meta)["end_profile_set_key"] = json!("end-set");
    usage(&mut meta)["cardinal_end_point"] = json!(0);
    rejects(&meta, &["cardinal_end_point", "positive integer"]);
    usage(&mut meta)["cardinal_end_point"] = json!(3);
    meta["material_profile_sets"][0]["key"] = json!("end-set");
    rejects(&meta, &["material_profile_sets[1].key", "duplicate"]);
    meta["material_profile_sets"][0]["key"] = json!(" ");
    rejects(&meta, &["material_profile_sets[0].key", "nonblank"]);
}

#[test]
fn plain_and_tapered_usages_keep_their_own_existing_targets() {
    let (_, mut meta) = fixture();
    meta["ifc_records"].as_array_mut().unwrap().push(json!({
        "key":"cap-section","entity":"IfcRectangleProfileDef",
        "fields":{"ProfileType":"AREA","ProfileName":"Cap rectangle","XDim":0.5,"YDim":0.25}
    }));
    meta["material_profile_sets"].as_array_mut().unwrap().push(json!({
        "name":"cap material profile set",
        "profiles":[{"name":"cap authored section","material_key":"section-material","profile":{"ref":"cap-section"}}],
        "usages":[{"object_ids":[guid(5)],"relationship_id":guid(40),"cardinal_point":5,"reference_extent":3.0}]
    }));
    let wire = write(&meta).unwrap();
    for (product_n, product_class, relation_n, usage_class) in [
        (4, "IFCCOLUMN", 39, "IFCMATERIALPROFILESETUSAGETAPERING"),
        (5, "IFCBEAM", 40, "IFCMATERIALPROFILESETUSAGE"),
    ] {
        let (target, _) = record(&wire, product_class, &guid(product_n));
        let (placed, _) = record(&wire, usage_class, "");
        let (_, relation) = record(&wire, "IFCRELASSOCIATESMATERIAL", &guid(relation_n));
        assert!(
            relation.ends_with(&format!("({target}),{placed});")),
            "{relation}"
        );
    }
}
