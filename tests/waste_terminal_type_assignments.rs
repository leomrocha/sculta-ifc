use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FIRST: &str = "0W00000000000000000001";
const SECOND: &str = "0w00000000000000000001";
const TYPE: &str = "0W00000000000000000002";
const REL: &str = "0W00000000000000000003";

fn export(metadata: &Value) -> Result<String, String> {
    let source = format!(
        "units(\"mm\")\na=box(42,31,20,at=(15,5,50))\n# sculta-ifc:begin v1\n# {metadata}\n# sculta-ifc:end\n"
    );
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let ifc =
        export_scene_ifc_with_data(&scene, &model, "drain.ifc").map_err(|why| why.to_string())?;
    String::from_utf8(ifc).map_err(|why| why.to_string())
}

fn row<'a>(spf: &'a str, guid: &str, ty: &str) -> (&'a str, &'a str) {
    let token = format!("={ty}('{guid}',");
    spf.lines()
        .find_map(|line| line.split_once(&token))
        .unwrap_or_else(|| panic!("missing {token}"))
}

fn mixed_binding() -> Value {
    json!({
        "entity":"IfcRelDefinesByType","fields":{
            "GlobalId":REL,"RelatedObjects":[{"ref":FIRST}],"RelatingType":{"ref":TYPE}
        }
    })
}

#[test]
fn emits_typed_and_untyped_waste_terminals_without_new_products_or_relationships() {
    let spf = export(&json!({
        "objects":[
            {"id":FIRST,"ifc_class":"IfcWasteTerminal","select":{"kind":"part","name":"a"}},
            {"id":SECOND,"ifc_class":"IfcWasteTerminal","predefined_type":"FLOORWASTE"}
        ],
        "types":[{"id":TYPE,"name":"Authored type","ifc_class":"IfcWasteTerminalType","predefined_type":"ROOFDRAIN",
                  "occurrence_ids":[FIRST],"relationship_id":REL}]
    }))
    .unwrap();
    let (a, a_fields) = row(&spf, FIRST, "IFCWASTETERMINAL");
    let (_, b_fields) = row(&spf, SECOND, "IFCWASTETERMINAL");
    let (typ, typ_fields) = row(&spf, TYPE, "IFCWASTETERMINALTYPE");
    let (_, assignment) = row(&spf, REL, "IFCRELDEFINESBYTYPE");
    assert!(a_fields.ends_with(",$,$);"));
    assert!(b_fields.ends_with(",$,.FLOORWASTE.);"));
    assert!(typ_fields.ends_with(",$,.ROOFDRAIN.);"));
    assert_eq!(assignment, format!("$,$,$,({a}),{typ});"));
    assert_eq!(spf.matches("=IFCRELDEFINESBYTYPE(").count(), 1);
    for token in [
        "=IFCDISTRIBUTIONPORT(",
        "=IFCDISTRIBUTIONSYSTEM(",
        "=IFCRELCONNECTSPORTS(",
        "=IFCBUILDING(",
        "=IFCMATERIAL(",
        "=IFCELEMENTQUANTITY(",
    ] {
        assert!(!spf.contains(token), "invented {token}");
    }
}

#[test]
fn requires_enum_only_for_explicit_type() {
    let base = json!({"objects":[{"id":FIRST,"ifc_class":"IfcWasteTerminal"}]});
    let spf = export(&base).unwrap();
    assert!(row(&spf, FIRST, "IFCWASTETERMINAL").1.ends_with(",$,$);"));
    assert!(!spf.contains("=IFCWASTETERMINALTYPE("));
    for supplied in [false, true] {
        let mut data = base.clone();
        let mut t = json!({"id":TYPE,"name":"Authored type","ifc_class":"IfcWasteTerminalType"});
        if supplied {
            t["predefined_type"] = Value::Null;
        }
        data["types"] = json!([t]);
        assert!(export(&data)
            .unwrap_err()
            .contains("required for IfcWasteTerminalType"));
        data["types"][0]["predefined_type"] = json!("NOTDEFINED");
        assert!(row(&export(&data).unwrap(), TYPE, "IFCWASTETERMINALTYPE")
            .1
            .ends_with(",$,.NOTDEFINED.);"));
    }
}

#[test]
fn never_discards_an_occurrence_enum_on_a_native_or_mixed_type() {
    for label in ["ROOFDRAIN", "FLOORWASTE"] {
        let data = json!({
            "objects":[{"id":FIRST,"ifc_class":"IfcWasteTerminal","predefined_type":label}],
            "types":[{"id":TYPE,"name":"Authored type","ifc_class":"IfcWasteTerminalType","predefined_type":"ROOFDRAIN",
                      "occurrence_ids":[FIRST],"relationship_id":REL}]
        });
        for mixed in [false, true] {
            let mut probe = data.clone();
            if mixed {
                probe["types"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("occurrence_ids");
                probe["types"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("relationship_id");
                probe["ifc_records"] = json!([mixed_binding()]);
            }
            let err = export(&probe).unwrap_err();
            assert!(
                err.contains("must omit its occurrence predefined_type"),
                "{err}"
            );
            assert!(err.contains("7.6.3.9.D"), "{err}");
        }
    }
}

#[test]
fn mixed_binding_checks_exact_type_class_and_retains_authored_assignment() {
    let mut data = json!({
        "objects":[{"id":FIRST,"ifc_class":"IfcWasteTerminal","predefined_type":null}],
        "types":[{"id":TYPE,"name":"Authored type","ifc_class":"IfcValveType","predefined_type":"ISOLATING"}],
        "ifc_records":[mixed_binding()]
    });
    let err = export(&data).unwrap_err();
    assert!(
        err.contains("RelatingType") && err.contains("expected IfcWasteTerminalType"),
        "{err}"
    );
    data["types"][0]["ifc_class"] = json!("IfcWasteTerminalType");
    data["types"][0]["predefined_type"] = json!("ROOFDRAIN");
    let spf = export(&data).unwrap();
    let (occ, _) = row(&spf, FIRST, "IFCWASTETERMINAL");
    let (ty, _) = row(&spf, TYPE, "IFCWASTETERMINALTYPE");
    assert_eq!(
        row(&spf, REL, "IFCRELDEFINESBYTYPE").1,
        format!("$,$,$,({occ}),{ty});")
    );
}

#[test]
fn userdefined_labels_belong_to_their_authored_record() {
    let mut data = json!({
        "objects":[{"id":FIRST,"ifc_class":"IfcWasteTerminal","predefined_type":"USERDEFINED"}],
        "types":[{"id":TYPE,"name":"Authored type","ifc_class":"IfcWasteTerminalType","predefined_type":"USERDEFINED",
                  "element_type":"Authored kind"}]
    });
    assert!(export(&data)
        .unwrap_err()
        .contains("PredefinedType USERDEFINED requires ObjectType"));
    data["objects"][0]["object_type"] = json!("Authored instance");
    let spf = export(&data).unwrap();
    assert!(row(&spf, FIRST, "IFCWASTETERMINAL")
        .1
        .contains("'Authored instance'"));
    assert!(row(&spf, TYPE, "IFCWASTETERMINALTYPE")
        .1
        .ends_with(",'Authored kind',.USERDEFINED.);"));
    data["types"][0]["element_type"] = Value::Null;
    assert!(export(&data).unwrap_err().contains("element_type"));
}
