use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const A: &str = "0H00000000000000000001";
const B: &str = "0h00000000000000000001";
const SPACE: &str = "0H00000000000000000002";
const INTERFERENCE: &str = "0H00000000000000000003";

fn relation(order: &str) -> Value {
    json!({"id": INTERFERENCE, "relating_id": A, "related_id": B, "implied_order": order})
}

fn export(relations: &[Value]) -> Result<String, String> {
    let data = json!({
        "objects": [
            {"id": A, "ifc_class": "IfcPlate", "select": {"kind": "part", "name": "a"}},
            {"id": B, "ifc_class": "IfcPlate", "select": {"kind": "part", "name": "b"}},
            {"id": SPACE, "ifc_class": "IfcSpace"}
        ],
        "element_interferences": relations,
    });
    let source = format!(
        "units(\"mm\")\na=box(70,50,5,z0=0)\nb=box(60,40,9,z0=3) | move(12,5,0)\n# sculta-ifc:begin v1\n# {}\n# sculta-ifc:end\n",
        serde_json::to_string(&data).unwrap(),
    );
    let data = parse_model_data(&source).map_err(|e| e.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|e| e.to_string())?;
    let bytes =
        export_scene_ifc_with_data(&scene, &data, "interference.ifc").map_err(|e| e.to_string())?;
    String::from_utf8(bytes).map_err(|e| e.to_string())
}

fn find<'a>(spf: &'a str, guid: &str, typ: &str) -> (&'a str, &'a str) {
    let prefix = format!("={typ}('{guid}',");
    spf.lines()
        .find_map(|line| line.split_once(&prefix))
        .unwrap_or_else(|| panic!("missing {prefix}"))
}

#[test]
fn native_interference_preserves_all_logical_states_and_exact_roles() {
    for (order, token) in [("true", ".T."), ("false", ".F."), ("unknown", ".U.")] {
        let mut r = relation(order);
        r["interference_type"] = json!("Author's clash Ω");
        let spf = export(&[r]).unwrap();
        let (a, _) = find(&spf, A, "IFCPLATE");
        let (b, _) = find(&spf, B, "IFCPLATE");
        let (_, actual) = find(&spf, INTERFERENCE, "IFCRELINTERFERESELEMENTS");
        assert_eq!(
            actual,
            format!(r"$,$,$,{a},{b},$,'Author''s clash \X2\03A9\X0\',{token},$);")
        );
    }
}

#[test]
fn native_interference_surfaces_are_optional_and_use_the_correct_wire_slot() {
    let mut r = relation("false");
    for related in [false, true] {
        r["interference_geometry"] = json!({"surface_on_relating_element": {
            "polygon": [[1,2,4],[12,2,4],[12,13,4],[1,13,4]], "normal":[0,0,1]
        }});
        if related {
            r["interference_geometry"]["surface_on_related_element"] = json!({
                "polygon": [[-11,-3,1],[0,-3,1],[0,8,1],[-11,8,1]], "normal":[0,0,1]
            });
        }
        let spf = export(&[r.clone()]).unwrap();
        let (a, _) = find(&spf, A, "IFCPLATE");
        let (b, _) = find(&spf, B, "IFCPLATE");
        let (surface, fields) = spf
            .lines()
            .find_map(|line| line.split_once("=IFCCONNECTIONSURFACEGEOMETRY("))
            .unwrap();
        assert_eq!(fields.ends_with(",$);"), !related);
        assert_eq!(
            spf.matches("=IFCCURVEBOUNDEDPLANE(").count(),
            if related { 2 } else { 1 }
        );
        let (_, actual) = find(&spf, INTERFERENCE, "IFCRELINTERFERESELEMENTS");
        assert_eq!(actual, format!("$,$,$,{a},{b},{surface},$,.F.,$);"));
        assert!(!spf.contains("=IFCBOOLEANRESULT("));
    }
}

#[test]
fn ordinary_overlapping_models_do_not_gain_interference_records() {
    assert!(!export(&[]).unwrap().contains("=IFCRELINTERFERESELEMENTS("));
}

#[test]
fn malformed_interference_roles_identifiers_and_order_are_refused() {
    let mut r = relation("unknown");
    r["related_id"] = json!(A);
    assert!(export(&[r])
        .unwrap_err()
        .contains("IfcRelInterferesElements.NoSelfReference"));
    let mut r = relation("unknown");
    r["related_id"] = json!(SPACE);
    let reason = export(&[r]).unwrap_err();
    assert!(
        reason.contains("element_interferences[0].relating_id")
            && reason.contains("requires an existing IfcSpatialElement"),
        "{reason}"
    );
    let mut r = relation("unknown");
    r["interference_type"] = json!("Ω".repeat(256));
    assert!(export(&[r])
        .unwrap_err()
        .contains("IfcIdentifier allows at most 255 characters"));
    let mut r = relation("unknown");
    r.as_object_mut().unwrap().remove("implied_order");
    assert!(export(&[r])
        .unwrap_err()
        .contains("missing field `implied_order`"));
    assert!(export(&[relation("maybe")])
        .unwrap_err()
        .contains("unknown variant `maybe`"));
}
