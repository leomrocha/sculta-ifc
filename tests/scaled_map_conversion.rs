use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/scaled-house-coordinates/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";

fn metadata() -> Value {
    let (_, tail) = MODEL.split_once(START).unwrap();
    let annotated = tail.split_once("# sculta-ifc:end").unwrap().0;
    let text = annotated
        .lines()
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    serde_json::from_str(&text).unwrap()
}

fn run(metadata: &Value) -> Result<String, String> {
    let (script, _) = MODEL.split_once(START).unwrap();
    let source = format!("{script}{START}# {metadata}\n# sculta-ifc:end\n");
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let contents =
        export_scene_ifc_with_data(&scene, &model, "house.ifc").map_err(|why| why.to_string())?;
    String::from_utf8(contents).map_err(|why| why.to_string())
}

fn row<'a>(spf: &'a str, entity: &str) -> &'a str {
    let token = format!("={entity}(");
    let mut rows = spf.lines().filter_map(|line| line.split_once(&token));
    let found = rows.next().expect("expected one IFC record");
    assert!(rows.next().is_none(), "{entity} repeated");
    found.1
}

fn frames_and_shapes(spf: &str) -> Vec<&str> {
    spf.lines()
        .filter(|line| {
            [
                "IFCBUILDING(",
                "IFCBUILDINGSTOREY(",
                "IFCSPACE(",
                "IFCWALL(",
                "IFCLOCALPLACEMENT(",
                "IFCSHAPEREPRESENTATION(",
                "IFCCARTESIANPOINTLIST3D(",
                "IFCPOLYGONALFACESET(",
                "IFCRELAGGREGATES(",
                "IFCRELCONTAINEDINSPATIALSTRUCTURE(",
                "IFCRELREFERENCEDINSPATIALSTRUCTURE(",
                "IFCGEOMETRICREPRESENTATIONCONTEXT(",
            ]
            .iter()
            .any(|entity| line.contains(entity))
        })
        .collect()
}

#[test]
fn scaled_wire_adds_only_three_authored_factors_to_the_existing_operation() {
    let mut m = metadata();
    let scaled = run(&m).unwrap();
    m["georeferencing"]["map_conversion"]
        .as_object_mut()
        .unwrap()
        .remove("axis_factors");
    let ordinary = run(&m).unwrap();
    let from = row(&ordinary, "IFCMAPCONVERSION");
    assert!(from.ends_with(",1234.0,2345.0,56.25,0.6,0.8,1.0);"));
    let to = row(&scaled, "IFCMAPCONVERSIONSCALED");
    assert_eq!(
        to,
        format!("{},1.125,0.75,1.375);", from.trim_end_matches(");"))
    );
    assert!(!scaled.contains("=IFCMAPCONVERSION("));
    assert_eq!(frames_and_shapes(&scaled), frames_and_shapes(&ordinary));
    assert_eq!(
        row(&scaled, "IFCPROJECTEDCRS"),
        row(&ordinary, "IFCPROJECTEDCRS")
    );
}

#[test]
fn null_and_omission_preserve_ordinary_conversion_without_forcing_a_crs() {
    let mut m = metadata();
    m["georeferencing"]["map_conversion"]["axis_factors"] = Value::Null;
    let null = run(&m).unwrap();
    m["georeferencing"]["map_conversion"]
        .as_object_mut()
        .unwrap()
        .remove("axis_factors");
    let omitted = run(&m).unwrap();
    assert_eq!(
        row(&null, "IFCMAPCONVERSION"),
        row(&omitted, "IFCMAPCONVERSION")
    );
    assert_eq!(frames_and_shapes(&null), frames_and_shapes(&omitted));
    m.as_object_mut().unwrap().remove("georeferencing");
    let without = run(&m).unwrap();
    assert!(!without.contains("=IFCMAPCONVERSION"));
    assert!(!without.contains("=IFCPROJECTEDCRS("));
    assert_eq!(frames_and_shapes(&without), frames_and_shapes(&omitted));
}

#[test]
fn finite_signed_and_identity_factors_keep_their_ifc_values() {
    let m = metadata();
    for (factors, expected) in [
        (json!([-1.25, 0, 0.5]), ",-1.25,0.0,0.5);"),
        (json!([1, 1, 1]), ",1.0,1.0,1.0);"),
    ] {
        let mut v = m.clone();
        let data = &mut v["georeferencing"]["map_conversion"];
        data["axis_factors"] = factors;
        data["scale"] = Value::Null;
        let output = run(&v).unwrap();
        let entity = row(&output, "IFCMAPCONVERSIONSCALED");
        assert!(
            entity.ends_with(&format!(",0.6,0.8,${expected}")),
            "{entity}"
        );
    }
}

#[test]
fn rejects_partial_extra_non_numeric_and_non_finite_authored_factors() {
    let m = metadata();
    for bad in [
        json!([]),
        json!([1., 2.]),
        json!([1., 2., 3., 4.]),
        json!([1., "two", 3.]),
        json!([1., null, 3.]),
        json!({"x":1., "y":2., "z":3.}),
    ] {
        let mut v = m.clone();
        v["georeferencing"]["map_conversion"]["axis_factors"] = bad;
        let error = run(&v).unwrap_err();
        assert!(
            error.contains("georeferencing.map_conversion.axis_factors"),
            "{error}"
        );
    }

    let mut typed = parse_model_data(MODEL).unwrap();
    typed
        .georeferencing
        .as_mut()
        .unwrap()
        .map_conversion
        .axis_factors = Some([1.0, f64::INFINITY, 2.0]);
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, MODEL).unwrap();
    let why = export_scene_ifc_with_data(&scene, &typed, "house.ifc").unwrap_err();
    assert!(why
        .to_string()
        .contains("georeferencing.map_conversion.axis_factors"));
}
