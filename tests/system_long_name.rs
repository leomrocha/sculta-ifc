use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const SYSTEM: &str = "0V00000000000000000001";
const SPACE: &str = "0V00000000000000000002";
const SERVICE: &str = "0V00000000000000000003";
const DUCT: &str = "0V00000000000000000004";
const TERMINAL: &str = "0v00000000000000000004";
const ASSIGNMENT: &str = "0V00000000000000000005";

fn fixture() -> Value {
    json!({
        "objects": [
            {"id": SPACE, "ifc_class": "IfcSpace"},
            {"id": DUCT, "ifc_class": "IfcDuctSegment", "predefined_type": "RIGIDSEGMENT"},
            {"id": TERMINAL, "ifc_class": "IfcAirTerminal", "predefined_type": "GRILLE"}
        ],
        "systems": [{
            "id": SYSTEM, "name": "Authored ventilation", "predefined_type": "VENTILATION",
            "services": [{"relationship_id": SERVICE, "spatial_id": SPACE}]
        }]
    })
}

fn export(model: &Value) -> Result<String, String> {
    let source = format!("units(\"mm\")\n# sculta-ifc:begin v1\n# {model}\n# sculta-ifc:end\n");
    let data = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let bytes =
        export_scene_ifc_with_data(&scene, &data, "system.ifc").map_err(|why| why.to_string())?;
    String::from_utf8(bytes).map_err(|why| why.to_string())
}

fn row<'a>(spf: &'a str, guid: &str, typ: &str) -> (&'a str, &'a str) {
    let token = format!("={typ}('{guid}',");
    spf.lines()
        .find_map(|line| line.split_once(&token))
        .unwrap_or_else(|| panic!("missing {token}"))
}

#[test]
fn omitted_null_and_empty_are_encoded_as_authored() {
    let mut model = fixture();
    for (value, wanted) in [
        (None, "$"),
        (Some(Value::Null), "$"),
        (Some(json!("")), "''"),
    ] {
        if let Some(value) = value {
            model["systems"][0]["long_name"] = value;
        }
        let spf = export(&model).unwrap();
        let (_, attrs) = row(&spf, SYSTEM, "IFCDISTRIBUTIONSYSTEM");
        assert_eq!(
            attrs,
            format!("$,'Authored ventilation',$,$,{wanted},.VENTILATION.);")
        );
        assert!(!spf.contains("=IFCRELASSIGNSTOGROUP("));
    }
}

#[test]
fn literal_label_escaping_keeps_other_system_fields_and_relationships() {
    let mut model = fixture();
    model["systems"][0]["member_ids"] = json!([TERMINAL, DUCT]);
    model["systems"][0]["assignment_id"] = json!(ASSIGNMENT);
    let baseline = export(&model).unwrap();
    model["systems"][0]["long_name"] = json!("  Ω's circuit \\ ;😃\n ");
    let named = export(&model).unwrap();
    assert_eq!(
        row(&named, SYSTEM, "IFCDISTRIBUTIONSYSTEM").1,
        r"$,'Authored ventilation',$,$,'  \X2\03A9\X0\''s circuit \\ ;\X4\0001F603\X0\\X\0A ',.VENTILATION.);"
    );
    for (id, kind) in [
        (ASSIGNMENT, "IFCRELASSIGNSTOGROUP"),
        (SERVICE, "IFCRELREFERENCEDINSPATIALSTRUCTURE"),
        (DUCT, "IFCDUCTSEGMENT"),
        (TERMINAL, "IFCAIRTERMINAL"),
    ] {
        assert_eq!(row(&named, id, kind), row(&baseline, id, kind));
    }
}

#[test]
fn label_width_counts_unicode_characters_instead_of_encoded_bytes() {
    let mut model = fixture();
    model["systems"][0]["long_name"] = json!("😃".repeat(255));
    let named = export(&model).unwrap();
    assert_eq!(
        row(&named, SYSTEM, "IFCDISTRIBUTIONSYSTEM")
            .1
            .matches(r"\X4\0001F603\X0\")
            .count(),
        255
    );
    model["systems"][0]["long_name"] = json!("😃".repeat(256));
    let why = export(&model).unwrap_err();
    assert!(
        why.contains("systems[].long_name: IfcLabel allows at most 255 characters"),
        "{why}"
    );
}
