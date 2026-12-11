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
fn omitted_and_empty_members_emit_only_the_authored_spatial_service() {
    let mut model = fixture();
    for present in [false, true] {
        if present {
            model["systems"][0]["member_ids"] = json!([]);
            model["systems"][0]["assignment_id"] = Value::Null;
        }
        let spf = export(&model).unwrap();
        let (system, attrs) = row(&spf, SYSTEM, "IFCDISTRIBUTIONSYSTEM");
        let (space, _) = row(&spf, SPACE, "IFCSPACE");
        assert_eq!(attrs, "$,'Authored ventilation',$,$,$,.VENTILATION.);");
        assert_eq!(
            row(&spf, SERVICE, "IFCRELREFERENCEDINSPATIALSTRUCTURE").1,
            format!("$,$,$,({system}),{space});")
        );
        assert!(!spf.contains("=IFCRELASSIGNSTOGROUP("));
        assert!(!spf.contains("=IFCDISTRIBUTIONPORT("));
        assert!(!spf.contains("=IFCRELCONNECTSPORTS("));
    }
}

#[test]
fn authored_members_are_kept_in_order_with_their_exact_case_sensitive_ids() {
    let mut model = fixture();
    model["systems"][0]["member_ids"] = json!([TERMINAL, DUCT]);
    model["systems"][0]["assignment_id"] = json!(ASSIGNMENT);
    let spf = export(&model).unwrap();
    let (system, _) = row(&spf, SYSTEM, "IFCDISTRIBUTIONSYSTEM");
    let (duct, _) = row(&spf, DUCT, "IFCDUCTSEGMENT");
    let (terminal, _) = row(&spf, TERMINAL, "IFCAIRTERMINAL");
    assert_eq!(
        row(&spf, ASSIGNMENT, "IFCRELASSIGNSTOGROUP").1,
        format!("$,$,$,({terminal},{duct}),$,{system});")
    );
}

#[test]
fn assignment_without_members_is_rejected_for_omitted_and_empty_lists() {
    let mut model = fixture();
    model["systems"][0]["assignment_id"] = json!(ASSIGNMENT);
    for present in [false, true] {
        if present {
            model["systems"][0]["member_ids"] = json!([]);
        }
        let why = export(&model).unwrap_err();
        assert!(
            why.contains("assignment_id: no authored assignment members"),
            "{why}"
        );
    }
}
