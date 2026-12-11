use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const ROOF: &str = include_str!("fixtures/pitched-roof/model.sculta");
const WALL: &str = include_str!("fixtures/material-layer-edge-offsets/facade.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";
const LAYER_NOTE: &str = "Inner layer observation; separate from assembly.";
const WALL_TEXT: &str = "Positioned entrance façade / séquence d'assemblage.";

fn fixture(template: &str) -> (&str, Value) {
    let (scene, meta) = template.split_once(START).unwrap();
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

fn source(scene: &str, meta: &Value) -> String {
    format!("{scene}{START}# {meta}\n{END}\n")
}

fn write(scene: &str, meta: &Value) -> String {
    let input = source(scene, meta);
    let meta = parse_model_data(&input).expect("fixture metadata");
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &input).expect("fixture geometry");
    let bytes = export_scene_ifc_with_data(&scene, &meta, "set.ifc").expect("IFC export");
    String::from_utf8(bytes).unwrap()
}

fn generated_root_id(value: &str) -> bool {
    value.len() == 22
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$'))
        && !["0r", "0X"].into_iter().any(|prefix| {
            value
                .strip_prefix(prefix)
                .is_some_and(|tail| tail.bytes().all(|b| b.is_ascii_digit()))
        })
}

fn data(wire: &str) -> Vec<String> {
    wire.split_once("\nDATA;\n")
        .unwrap()
        .1
        .lines()
        .map(|line| {
            let quoted = line.split_once("('").and_then(|(head, raw)| {
                raw.split_once('\'')
                    .map(|(value, tail)| (head, value, tail))
            });
            if let Some((head, _, tail)) = quoted.filter(|(_, value, _)| generated_root_id(value)) {
                return format!("{head}('<GENERATED>'{tail}");
            }
            line.to_owned()
        })
        .collect()
}

fn compare_only_set_text(given: &str, prior: &str, descriptions: &[&str]) {
    let new = data(given);
    let old = data(prior);
    assert_eq!(new.len(), old.len());
    let mut sets = 0;
    for (after, before) in new.iter().zip(old) {
        if before.contains("=IFCMATERIALLAYERSET(") {
            let prefix = before.strip_suffix("$);").expect("unused Description slot");
            let expected = format!("{prefix}{});", descriptions[sets]);
            assert_eq!(after, &expected, "only new set text may differ");
            sets += 1;
        } else {
            assert_eq!(after, &before, "unrelated STEP data changed");
        }
    }
    assert_eq!(sets, descriptions.len());
}

#[test]
fn writes_long_unicode_and_empty_roof_stack_text_without_touching_layers_or_skylight() {
    let (scene, mut meta) = fixture(ROOF);
    for (i, row) in meta["layer_assignments"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        row["association_id"] = json!(format!("0r{:020}", i + 32));
        row["layers"][0]["description"] = json!(LAYER_NOTE);
    }
    let old = write(scene, &meta);
    let note = "West roof assembly / séquence d'étanchéité. ".to_owned()
        + &"Authored stack note; not a layer note. ".repeat(7);
    assert!(note.chars().count() > 255);
    meta["layer_assignments"][0]["description"] = json!(note);
    meta["layer_assignments"][1]["description"] = json!("");
    let authored = write(scene, &meta);
    let expected = r"'West roof assembly / s\X2\00E9\X0\quence d''\X2\00E9\X0\tanch\X2\00E9\X0\it\X2\00E9\X0\. ".to_owned()
        + &"Authored stack note; not a layer note. ".repeat(7) + "'";
    compare_only_set_text(&authored, &old, &[&expected, "''"]);
    assert_eq!(
        authored
            .matches("'Inner layer observation; separate from assembly.'")
            .count(),
        2
    );
    assert_eq!(authored.matches("=IFCRELVOIDSELEMENT(").count(), 1);
    assert_eq!(authored.matches("=IFCRELFILLSELEMENT(").count(), 1);
}

#[test]
fn positioned_usage_and_its_existing_offset_layer_keep_the_old_wire_values() {
    let (scene, mut meta) = fixture(WALL);
    let old = write(scene, &meta);
    meta["layer_assignments"][0]["description"] = json!(WALL_TEXT);
    let authored = write(scene, &meta);
    compare_only_set_text(
        &authored,
        &old,
        &[r"'Positioned entrance fa\X2\00E7\X0\ade / s\X2\00E9\X0\quence d''assemblage.'"],
    );
    assert_eq!(authored.matches("=IFCMATERIALLAYERSETUSAGE(").count(), 1);
    assert_eq!(authored.matches("=IFCMATERIALLAYERWITHOFFSETS(").count(), 1);
    assert!(authored.contains("'Axis','Curve2D'"));
}

#[test]
fn omitted_and_null_group_text_remain_unset_in_both_association_routes() {
    for template in [ROOF, WALL] {
        let (scene, mut meta) = fixture(template);
        let old = write(scene, &meta);
        for row in meta["layer_assignments"].as_array_mut().unwrap() {
            row["description"] = Value::Null;
        }
        let authored = write(scene, &meta);
        assert_eq!(data(&old), data(&authored));
        assert!(authored
            .lines()
            .filter(|l| l.contains("=IFCMATERIALLAYERSET("))
            .all(|l| l.ends_with(",$);")));
    }
}

#[test]
fn a_new_set_description_accepts_only_text_or_null() {
    for invalid in [json!(false), json!(9), json!({"text":"No coercion"})] {
        let (scene, mut meta) = fixture(ROOF);
        meta["layer_assignments"][0]["description"] = invalid;
        let error = parse_model_data(&source(scene, &meta))
            .unwrap_err()
            .to_string();
        assert!(error.contains("expected a string"), "{error}");
    }
}
