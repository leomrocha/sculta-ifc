use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

fn source() -> (&'static str, Value) {
    let source = include_str!("fixtures/material-layer-fields/facade.sculta");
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
        export_scene_ifc_with_data(&scene, &data, "authored-layer-fields.ifc")
            .map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())
}

fn legacy(mut data: Value, null: bool) -> Value {
    for layer in data["layer_assignments"][0]["layers"]
        .as_array_mut()
        .unwrap()
    {
        let layer = layer.as_object_mut().unwrap();
        for field in ["description", "category", "priority"] {
            if null {
                layer.insert(field.to_owned(), Value::Null);
            } else {
                layer.remove(field);
            }
        }
    }
    data
}

fn normalized(spf: &str, without_layer_rows: bool) -> String {
    spf.lines()
        .filter(|line| !line.starts_with("FILE_NAME("))
        .filter(|line| {
            !without_layer_rows
                || !["=IFCMATERIALLAYER(", "=IFCMATERIALLAYERWITHOFFSETS("]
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

#[test]
fn emits_authored_inherited_fields_and_preserves_every_other_record() {
    let (_, model) = source();
    let spf = output(model.clone()).unwrap();
    let before = output(legacy(model, false)).unwrap();
    let offset = spf
        .lines()
        .find(|line| line.contains("=IFCMATERIALLAYERWITHOFFSETS("))
        .unwrap();
    assert!(
        offset.contains("'External cladding','Facade finish / c"),
        "{offset}"
    );
    assert!(
        offset.ends_with(",'Outer finish',0,.AXIS3.,(-0.125,0.25));"),
        "{offset}"
    );
    assert!(spf.contains("'Core','Continuous panel core','LoadBearing',100);"));
    assert!(spf.contains("'Air gap',$,'Air gap',$);"));
    assert!(spf.contains(",.AXIS2.,.POSITIVE.,-0.125,2.5);"));
    assert_eq!(spf.matches("=IFCMATERIALLAYERWITHOFFSETS(").count(), 1);
    assert_eq!(spf.matches("=IFCMATERIALLAYER(").count(), 2);
    assert_eq!(normalized(&spf, true), normalized(&before, true));
}

#[test]
fn explicit_null_and_omission_keep_all_three_slots_unset() {
    let (_, model) = source();
    let omitted = output(legacy(model.clone(), false)).unwrap();
    let null = output(legacy(model, true)).unwrap();
    assert!(omitted.contains("'External cladding',$,$,$,.AXIS3.,(-0.125,0.25));"));
    assert!(omitted.contains("'Core',$,$,$);"));
    assert_eq!(normalized(&omitted, false), normalized(&null, false));
}

#[test]
fn literal_empty_and_unicode_category_keep_their_values() {
    let (_, mut model) = source();
    let layer = &mut model["layer_assignments"][0]["layers"][1];
    layer["description"] = json!("");
    layer["category"] = json!("");
    let spf = output(model.clone()).unwrap();
    assert!(spf.contains("'Core','','',100);"));
    model["layer_assignments"][0]["layers"][1]["category"] = json!("é".repeat(255));
    assert!(output(model.clone()).is_ok());
    model["layer_assignments"][0]["layers"][1]["category"] = json!("é".repeat(256));
    let err = output(model).unwrap_err();
    assert!(
        err.contains("layer_assignments[0].layers[1].category"),
        "{err}"
    );
    assert!(
        err.contains("IfcLabel allows at most 255 characters"),
        "{err}"
    );
}

#[test]
fn priority_bound_is_inclusive_and_non_integer_data_is_not_rounded() {
    let (_, model) = source();
    for (index, value) in [(0, -1), (0, 101), (1, -1), (1, 101)] {
        let mut bad = model.clone();
        bad["layer_assignments"][0]["layers"][index]["priority"] = json!(value);
        let err = output(bad).unwrap_err();
        assert!(
            err.contains(&format!("layer_assignments[0].layers[{index}].priority")),
            "{err}"
        );
        assert!(err.contains("IfcMaterialLayer.NormalizedPriority"), "{err}");
    }
    let mut bad = model;
    bad["layer_assignments"][0]["layers"][0]["priority"] = json!(2.5);
    assert!(output(bad).unwrap_err().contains("invalid annotation JSON"));
}

#[test]
fn schema_declares_literal_labels_and_integer_priority_bounds() {
    let schema: Value = serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let fields = &schema["$defs"]["layer"]["properties"];
    assert_eq!(fields["description"]["anyOf"][0]["type"], "string");
    assert_eq!(fields["category"]["anyOf"][0]["maxLength"], 255);
    assert_eq!(
        fields["priority"]["anyOf"][0],
        json!({"type":"integer","minimum":0,"maximum":100})
    );
    for name in ["description", "category", "priority"] {
        assert_eq!(fields[name]["anyOf"][1]["type"], "null");
    }
}
