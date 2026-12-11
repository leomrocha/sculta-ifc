use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};

const SLAB: &str = include_str!("fixtures/quantity_metadata/slab-methods.sculta");

fn export(source: &str) -> Result<String, String> {
    let data = parse_model_data(source).map_err(|error| error.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, source).map_err(|error| error.to_string())?;
    let output = export_scene_ifc_with_data(&scene, &data, "slab-methods.ifc")
        .map_err(|error| error.to_string())?;
    String::from_utf8(output).map_err(|error| error.to_string())
}

fn assert_has(text: &str, part: &str) {
    assert!(text.contains(part), "missing STEP literal {part}");
}

fn assert_net_volume(text: &str) {
    let value: f64 = text
        .lines()
        .find_map(|line| line.split_once("=IFCQUANTITYVOLUME('NetVolume',$,$,"))
        .expect("find NetVolume IFC quantity record")
        .1
        .strip_suffix(",$);")
        .expect("NetVolume retains missing Formula")
        .parse()
        .expect("parse the NetVolume value");
    assert!((value - 1.2).abs() < 1e-12, "{value}");
}

#[test]
fn slab_quantities_keep_method_formulas_and_sparse_values() {
    let text = export(SLAB).expect("export author quantities on the slab and slab type");
    assert_has(
        &text,
        r"=IFCELEMENTQUANTITY('0000000000000000000030',$,'Qto_SlabBaseQuantities',$,'  Bilan de l''\X2\00E9\X0\t\X2\00E9\X0\  ',(",
    );
    assert_has(
        &text,
        r"=IFCQUANTITYLENGTH('Width',$,$,200.0,'width is l''\X2\00E9\X0\paisseur');",
    );
    assert_has(&text, "=IFCQUANTITYAREA('NetArea',$,$,6.0,'6 / 0');");
    assert_net_volume(&text);
    assert_has(
        &text,
        "=IFCELEMENTQUANTITY('0000000000000000000040',$,'SlabTrialMeasurements',$,$,(",
    );
    assert_has(&text, ",250.0,'');");
    assert_has(&text, ",180.0,'   ');");
    assert_has(&text, "=IFCQUANTITYCOUNT('PanelCount',$,$,7,'count / 0');");
    assert_has(&text, ",8.5,'  author estimate  ');");
    assert_has(&text, ",2.5,'t_start - t_end');");
    assert_has(
        &text,
        "=IFCQUANTITYNUMBER('ScoreDelta',$,$,-2.25,'the literal is not a number');",
    );
    assert_has(&text, "=IFCQUANTITYNUMBER('UnsetTrialFormula',$,$,0.0,$);");
    for (guid, assignments) in [("0000000000000000000030", 1), ("0000000000000000000040", 0)] {
        let record = format!("=IFCELEMENTQUANTITY('{guid}'");
        let step_id = text
            .lines()
            .find_map(|line| line.split_once(&record))
            .expect("find the quantity set by its GUID")
            .0;
        let target = format!(",{step_id});");
        assert_eq!(
            text.lines()
                .filter(
                    |line| line.contains("=IFCRELDEFINESBYPROPERTIES(") && line.ends_with(&target)
                )
                .count(),
            assignments
        );
    }
    assert_eq!(text.matches("=IFCQUANTITY").count(), 11);
    assert_eq!(text.matches("=IFCBUILDINGELEMENTPROXY(").count(), 1);
    assert!(!text.contains("'GrossArea'"));
    assert!(!text.contains("'GrossVolume'"));
}

#[test]
fn omitting_quantity_metadata_does_not_infer_quantities_from_geometry() {
    let plain = SLAB
        .split_once("# sculta-ifc:begin")
        .expect("fixture contains an optional IFC block")
        .0;
    let text = export(plain).expect("export scene without any IFC annotations");
    assert_eq!(text.matches("=IFCBUILDINGELEMENTPROXY(").count(), 2);
    for token in ["=IFCELEMENTQUANTITY(", "=IFCQUANTITY", "=IFCWALL("] {
        assert!(!text.contains(token), "unexpected {token}");
    }
}

#[test]
fn method_and_formula_have_independent_ifc_label_limits() {
    let acceptable = "é".repeat(255);
    let source = SLAB
        .replacen("  Bilan de l'été  ", &acceptable, 1)
        .replacen("6 / 0", &acceptable, 1);
    let data = parse_model_data(&source).expect("accept 255 Unicode characters in each label");
    let qto = &data.quantities[0];
    assert_eq!(
        qto.method_of_measurement.as_deref(),
        Some(acceptable.as_str())
    );
    assert_eq!(
        qto.quantities[1].formula.as_deref(),
        Some(acceptable.as_str())
    );
    let too_long = "é".repeat(256);
    for (needle, location) in [
        ("  Bilan de l'été  ", "quantities[0].method_of_measurement"),
        ("6 / 0", "quantities[0].quantities[1].formula"),
    ] {
        let invalid = SLAB.replacen(needle, &too_long, 1);
        let error = parse_model_data(&invalid)
            .expect_err("reject more than 255 Unicode characters in each label")
            .to_string();
        assert!(error.contains(location), "{error}");
        assert!(
            error.contains("IfcLabel allows at most 255 characters"),
            "{error}"
        );
    }
}

#[test]
fn metres_scene_and_explicit_units_keep_the_same_physical_quantities() {
    let metres = SLAB
        .replacen("units(\"mm\")", "units(\"m\")", 1)
        .replacen("box(3000, 2000, 200)", "box(3, 2, 0.2)", 1)
        .replacen("box(100, 100, 100)", "box(0.1, 0.1, 0.1)", 1)
        .replacen("\"value\":200", "\"value\":0.2", 1)
        .replacen("\"value\":6000000", "\"value\":6", 1)
        .replacen("\"value\":1200000000", "\"value\":1.2", 1);
    let mm_ifc = export(SLAB).expect("export mm slab");
    let m_ifc = export(&metres).expect("export the same physical slab in metres");
    assert_has(&mm_ifc, "=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);");
    assert_has(&m_ifc, "=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);");
    assert_has(&mm_ifc, "=IFCQUANTITYLENGTH('Width',$,$,200.0,");
    assert_has(&m_ifc, "=IFCQUANTITYLENGTH('Width',$,$,0.2,");
    for text in [&mm_ifc, &m_ifc] {
        assert_has(text, "=IFCQUANTITYAREA('NetArea',$,$,6.0,");
        assert_net_volume(text);
        assert_has(text, r",150.0,'literal: x\\y');");
    }
}
