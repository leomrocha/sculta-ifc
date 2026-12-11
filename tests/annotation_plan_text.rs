use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/annotation-fill-area/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";
const LABEL: &str = "Cuisine \"Est\" — étage 0 / O'Brien";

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

fn row<'a>(meta: &'a mut Value, key: &str) -> &'a mut Value {
    meta["ifc_records"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["key"] == key)
        .unwrap()
}

fn label(meta: &mut Value) {
    meta["objects"][5]["annotation_text_ref"] = json!({"ref":"label-resource"});
    meta["ifc_records"].as_array_mut().unwrap().extend([
        json!({"key":"label-origin","entity":"IfcCartesianPoint","fields":{"Coordinates":[0.75,1.25]}}),
        json!({"key":"label-direction","entity":"IfcDirection","fields":{"DirectionRatios":[0.0,1.0]}}),
        json!({"key":"label-frame","entity":"IfcAxis2Placement2D","fields":{
            "Location":{"ref":"label-origin"},"RefDirection":{"ref":"label-direction"}}}),
        json!({"key":"label-box","entity":"IfcPlanarExtent","fields":{"SizeInX":2.5,"SizeInY":0.375}}),
        json!({"key":"label-resource","entity":"IfcTextLiteralWithExtent","fields":{
            "Literal":LABEL,"Placement":{"ref":"label-frame"},"Path":"RIGHT",
            "Extent":{"ref":"label-box"},"BoxAlignment":"bottom-left"}}),
    ]);
}

fn source(meta: &Value) -> String {
    format!("{}{START}# {meta}\n{END}\n", fixture().0)
}

fn source_write(input: &str) -> Result<String, String> {
    let meta = parse_model_data(input).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, input).map_err(|why| why.to_string())?;
    let bytes =
        export_scene_ifc_with_data(&scene, &meta, "plan.ifc").map_err(|why| why.to_string())?;
    Ok(String::from_utf8(bytes).unwrap())
}

fn write(meta: &Value) -> String {
    source_write(&source(meta)).unwrap()
}

fn line<'a>(wire: &'a str, class: &str, term: &str) -> (&'a str, &'a str) {
    let pattern = format!("={class}(");
    let line = wire
        .lines()
        .find(|line| line.contains(&pattern) && line.contains(term))
        .unwrap();
    (line.split_once('=').unwrap().0, line)
}

fn remove_fill(meta: &mut Value) {
    meta["objects"][5]
        .as_object_mut()
        .unwrap()
        .remove("annotation_fill_area_ref");
}

fn reject(meta: &Value, terms: &[&str]) {
    let error = source_write(&source(meta)).unwrap_err();
    assert!(
        terms.iter().all(|text| error.contains(text)),
        "wanted {terms:?}; got {error}"
    );
}

#[test]
fn attaches_the_exact_label_with_the_existing_fill_in_one_plan_shape() {
    let (_, mut meta) = fixture();
    label(&mut meta);
    let wire = write(&meta);
    let (text, row) = line(&wire, "IFCTEXTLITERALWITHEXTENT", "O''Brien");
    let (extent, _) = line(&wire, "IFCPLANAREXTENT", "(2.5,0.375)");
    assert!(
        row.ends_with(&format!(",.RIGHT.,{extent},'bottom-left');")),
        "{row}"
    );
    let (fill, _) = line(&wire, "IFCANNOTATIONFILLAREA", "");
    let (plan, _) = line(&wire, "IFCGEOMETRICREPRESENTATIONCONTEXT", "'Plan',2");
    let (ctx, row) = line(
        &wire,
        "IFCGEOMETRICREPRESENTATIONSUBCONTEXT",
        "'Annotation','Plan'",
    );
    assert!(
        row.ends_with(&format!(",{plan},$,.PLAN_VIEW.,$);")),
        "{row}"
    );
    let (shape, row) = line(
        &wire,
        "IFCSHAPEREPRESENTATION",
        "'Annotation','Annotation2D'",
    );
    assert!(
        row.ends_with(&format!(
            "({ctx},'Annotation','Annotation2D',({fill},{text}));"
        )),
        "{row}"
    );
    let (definition, _) = line(&wire, "IFCPRODUCTDEFINITIONSHAPE", &format!("({shape})"));
    let (_, annotation) = line(&wire, "IFCANNOTATION", "0Y00000000000000000008");
    assert!(
        annotation.ends_with(&format!(",{definition},.SYMBOL.);")),
        "{annotation}"
    );
    assert_eq!(wire.matches("'Annotation','Annotation2D'").count(), 1);
    assert_eq!(wire.matches("=IFCTEXTLITERALWITHEXTENT(").count(), 1);
    assert_eq!(wire.matches("=IFCANNOTATIONFILLAREA(").count(), 1);
    assert_eq!(wire.matches("'Body','Tessellation'").count(), 3);
    assert!(wire.contains("'FootPrint','GeometricCurveSet'"));
    assert!(!wire.contains("=IFCTEXTSTYLE("));
    assert!(!wire.contains("=IFCRELVOIDSELEMENT("));
}

#[test]
fn attaches_text_without_fill_footprint_default_direction_or_implicit_style() {
    let (_, mut meta) = fixture();
    label(&mut meta);
    remove_fill(&mut meta);
    meta.as_object_mut()
        .unwrap()
        .remove("curve_representations");
    row(&mut meta, "label-frame")["fields"]["RefDirection"] = Value::Null;
    row(&mut meta, "label-box")["fields"]["SizeInX"] = json!(0);
    row(&mut meta, "label-resource")["fields"]["Literal"] = json!("");
    meta["presentation_layers"] =
        json!([{"name":"Drawing layer","product_ids":["0Y00000000000000000008"]}]);
    let wire = write(&meta);
    let (label_point, _) = line(&wire, "IFCCARTESIANPOINT", "(0.75,1.25)");
    let (frame, _) = line(&wire, "IFCAXIS2PLACEMENT2D", &format!("({label_point},$)"));
    let (text, _) = line(
        &wire,
        "IFCTEXTLITERALWITHEXTENT",
        &format!("('',{frame},.RIGHT."),
    );
    let (shape, row) = line(
        &wire,
        "IFCSHAPEREPRESENTATION",
        "'Annotation','Annotation2D'",
    );
    assert!(row.ends_with(&format!(",({text}));")), "{row}");
    let (_, layer) = line(&wire, "IFCPRESENTATIONLAYERASSIGNMENT", "'Drawing layer'");
    assert!(
        layer.ends_with(&format!(",$,({shape}),$);")),
        "{layer}"
    );
    assert_eq!(
        wire.matches("=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Plan',2")
            .count(),
        1
    );
    assert!(!wire.contains("'FootPrint','GeometricCurveSet'"));
    assert!(!wire.contains("=IFCTEXTSTYLE("));
}

#[test]
fn null_and_omission_keep_unassigned_raw_labels_and_old_fill_routes() {
    let (_, mut input) = fixture();
    label(&mut input);
    let mut omitted = input.clone();
    omitted["objects"][5]
        .as_object_mut()
        .unwrap()
        .remove("annotation_text_ref");
    input["objects"][5]["annotation_text_ref"] = Value::Null;
    for fill in [true, false] {
        let mut a = input.clone();
        let mut b = omitted.clone();
        if !fill {
            for m in [&mut a, &mut b] {
                remove_fill(m);
                m.as_object_mut().unwrap().remove("curve_representations");
            }
        }
        let a = write(&a);
        let b = write(&b);
        for class in [
            "IFCANNOTATION",
            "IFCTEXTLITERALWITHEXTENT",
            "IFCANNOTATIONFILLAREA",
        ] {
            assert_eq!(line(&a, class, ""), line(&b, class, ""));
        }
        assert_eq!(
            a.matches("'Annotation','Annotation2D'").count(),
            usize::from(fill)
        );
        if !fill {
            assert!(!a.contains("=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Plan',2"));
        }
    }
}

#[test]
fn retains_all_released_alignment_and_direction_values() {
    let alignments = [
        "top-left",
        "top-middle",
        "top-right",
        "middle-left",
        "center",
        "middle-right",
        "bottom-left",
        "bottom-middle",
        "bottom-right",
    ];
    let paths = ["DOWN", "LEFT", "RIGHT", "UP"];
    let (_, mut meta) = fixture();
    label(&mut meta);
    for (i, align) in alignments.into_iter().enumerate() {
        let path = paths[i % paths.len()];
        row(&mut meta, "label-resource")["fields"]["BoxAlignment"] = json!(align);
        row(&mut meta, "label-resource")["fields"]["Path"] = json!(path);
        let wire = write(&meta);
        let (_, text) = line(&wire, "IFCTEXTLITERALWITHEXTENT", "");
        assert!(
            text.contains(&format!(",.{path}.,")) && text.ends_with(&format!(",'{align}');")),
            "{text}"
        );
    }
}

#[test]
fn rejects_wrong_or_unpositioned_native_targets_and_incompatible_resources() {
    let (_, mut original) = fixture();
    label(&mut original);
    remove_fill(&mut original);
    for (field, value, reason) in [
        (
            "placement",
            Value::Null,
            "requires an authored annotation placement",
        ),
        (
            "ifc_class",
            json!("IfcSlab"),
            "requires an authored IfcAnnotation",
        ),
        (
            "annotation_text_ref",
            json!({"ref":"missing-label"}),
            "unknown authored IFC record",
        ),
        (
            "annotation_text_ref",
            json!({"ref":"drawing-fill"}),
            "expected authored IfcTextLiteralWithExtent",
        ),
        (
            "annotation_text_ref",
            json!({"ref":" "}),
            "must not be blank",
        ),
    ] {
        let mut meta = original.clone();
        meta["objects"][5][field] = value;
        reject(&meta, &["annotation_text_ref", reason]);
    }
    let mut raw = original.clone();
    let old = row(&mut raw, "label-resource");
    old["entity"] = json!("IfcTextLiteral");
    let fields = old["fields"].as_object_mut().unwrap();
    fields.remove("Extent");
    fields.remove("BoxAlignment");
    reject(
        &raw,
        &[
            "annotation_text_ref",
            "expected authored IfcTextLiteralWithExtent",
        ],
    );
    raw["objects"][5]["annotation_text_ref"] = Value::Null;
    assert!(write(&raw).contains("=IFCTEXTLITERAL("));
}

#[test]
fn rejects_released_box_alignment_extent_and_planar_placement_violations() {
    let (_, mut original) = fixture();
    label(&mut original);
    for (key, field, value, reason) in [
        (
            "label-resource",
            "BoxAlignment",
            json!("TOP-LEFT"),
            "IfcBoxAlignment.WR1",
        ),
        (
            "label-resource",
            "BoxAlignment",
            Value::Null,
            "IfcBoxAlignment.WR1",
        ),
        (
            "label-resource",
            "Placement",
            json!({"ref":"label-origin"}),
            "IfcAxis2Placement2D",
        ),
        (
            "label-origin",
            "Coordinates",
            json!([0.75, 1.25, 0]),
            "2D IfcCartesianPoint",
        ),
        (
            "label-direction",
            "DirectionRatios",
            json!([0, 1, 0]),
            "2 finite IfcDirection ratios",
        ),
        (
            "label-direction",
            "DirectionRatios",
            json!([0, 0]),
            "MagnitudeGreaterZero",
        ),
    ] {
        let mut meta = original.clone();
        row(&mut meta, key)["fields"][field] = value;
        reject(&meta, &["annotation_text_ref", reason]);
    }
    let box_row = row(&mut original, "label-box");
    box_row["entity"] = json!("IfcPlanarBox");
    box_row["fields"]["Placement"] = json!({"ref":"label-frame"});
    reject(
        &original,
        &[
            "annotation_text_ref.Extent",
            "expected authored IfcPlanarExtent",
        ],
    );
}

#[test]
fn rejects_rounded_authored_decimal_in_each_attached_text_number_family_only() {
    let (_, mut meta) = fixture();
    label(&mut meta);
    for (token, changed, field) in [
        (
            "[0.75,1.25]",
            "[0.75000000000000001,1.25]",
            ".Coordinates[0]",
        ),
        (
            "[0.0,1.0]",
            "[0.0000000000000000001,1.00000000000000001]",
            ".DirectionRatios[1]",
        ),
        (
            "\"SizeInY\":0.375",
            "\"SizeInY\":0.37500000000000001",
            ".SizeInY",
        ),
    ] {
        let exact = source(&meta);
        let input = exact.replacen(token, changed, 1);
        assert_ne!(input, exact);
        let error = source_write(&input).unwrap_err();
        assert!(
            error.contains(field)
                && error.contains("authored decimal cannot be written without changing its value"),
            "{error}"
        );
        let legacy = input.replace(
            "\"annotation_text_ref\":{\"ref\":\"label-resource\"}",
            "\"annotation_text_ref\":null",
        );
        assert_ne!(legacy, input);
        assert!(source_write(&legacy)
            .unwrap()
            .contains("=IFCTEXTLITERALWITHEXTENT("));
    }
}
