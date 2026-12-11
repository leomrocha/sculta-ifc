use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const BOILER: &str = "0B00000000000000000001";
const BURNER: &str = "0B00000000000000000002";
const TYPE: &str = "0B00000000000000000003";
const BIND: &str = "0B00000000000000000004";
const AGG: &str = "0B00000000000000000005";
const SPARE: &str = "0b00000000000000000002";

fn base() -> Value {
    json!({
        "objects":[
            {"id":BOILER,"ifc_class":"IfcBoiler","select":{"kind":"part","name":"host"}},
            {"id":BURNER,"ifc_class":"IfcBurner","select":{"kind":"part","name":"component"},
             "placement":{"origin":[9,7,5],"rotation_deg":90}}
        ],
        "relationships":[{"id":AGG,"kind":"aggregates","relating_id":BOILER,"related_ids":[BURNER]}]
    })
}

fn with_type(meta: &mut Value) {
    meta["types"] = json!([{"id":TYPE,"ifc_class":"IfcBurnerType","name":"Authored burner type",
                          "predefined_type":"NOTDEFINED","relationship_id":BIND,"occurrence_ids":[BURNER]}]);
}

fn export(meta: &Value) -> Result<String, String> {
    let source=format!("units(\"mm\")\nhost=box(56,40,28)\ncomponent=box(16,12,10,at=(9,7,5))\n# sculta-ifc:begin v1\n# {meta}\n# sculta-ifc:end\n");
    let info = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let file =
        export_scene_ifc_with_data(&scene, &info, "burner.ifc").map_err(|why| why.to_string())?;
    String::from_utf8(file).map_err(|why| why.to_string())
}

fn row<'a>(spf: &'a str, guid: &str, ty: &str) -> (&'a str, &'a str) {
    let prefix = format!("={ty}('{guid}',");
    spf.lines()
        .find_map(|line| line.split_once(&prefix))
        .unwrap_or_else(|| panic!("missing {prefix}"))
}

fn mixed() -> Value {
    json!({"entity":"IfcRelDefinesByType","fields":{
        "GlobalId":BIND,"RelatedObjects":[{"ref":BURNER}],"RelatingType":{"ref":TYPE}
    }})
}

#[test]
fn emits_typed_burner_as_exact_authored_boiler_child_and_preserves_body() {
    let mut data = base();
    with_type(&mut data);
    let spf = export(&data).unwrap();
    let (parent, _) = row(&spf, BOILER, "IFCBOILER");
    let (component, fields) = row(&spf, BURNER, "IFCBURNER");
    let (ty, ty_args) = row(&spf, TYPE, "IFCBURNERTYPE");
    assert!(fields.ends_with(",$,$);"));
    let pos: Vec<_> = fields.split(',').collect();
    assert!(
        pos[4].starts_with('#') && pos[5].starts_with('#'),
        "{fields}"
    );
    assert!(ty_args.ends_with(",$,.NOTDEFINED.);"));
    assert_eq!(
        row(&spf, AGG, "IFCRELAGGREGATES").1,
        format!("$,$,$,{parent},({component}));")
    );
    assert_eq!(
        row(&spf, BIND, "IFCRELDEFINESBYTYPE").1,
        format!("$,$,$,({component}),{ty});")
    );
    for token in [
        "=IFCMATERIAL(",
        "=IFCRELCONNECTSPORTS(",
        "=IFCDISTRIBUTIONPORT(",
        "=IFCDISTRIBUTIONSYSTEM(",
    ] {
        assert!(!spf.contains(token), "invented {token}");
    }
}

#[test]
fn standalone_without_enum_or_body_has_no_type_or_boiler_required() {
    let mut data = json!({"objects":[{"id":SPARE,"ifc_class":"IfcBurner"}]});
    let body = export(&data).unwrap();
    assert!(row(&body, SPARE, "IFCBURNER").1.ends_with(",$,$,$,$);"));
    assert!(!body.contains("=IFCBURNERTYPE("));
    assert!(!body.contains("=IFCBOILER("));
    assert!(!body.contains("=IFCRELAGGREGATES("));
    data["objects"][0]["predefined_type"] = json!("NOTDEFINED");
    let explicit = export(&data).unwrap();
    assert!(row(&explicit, SPARE, "IFCBURNER")
        .1
        .ends_with(",$,.NOTDEFINED.);"));
}

#[test]
fn native_and_mixed_assignments_reject_authored_dual_classification() {
    let mut data = base();
    with_type(&mut data);
    for value in ["NOTDEFINED", "USERDEFINED"] {
        data["objects"][1]["predefined_type"] = json!(value);
        data["objects"][1]["object_type"] = json!("Authored instance label");
        for raw in [false, true] {
            let mut probe = data.clone();
            if raw {
                probe["types"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("occurrence_ids");
                probe["types"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("relationship_id");
                probe["ifc_records"] = json!([mixed()]);
            }
            let err = export(&probe).unwrap_err();
            assert!(
                err.contains("must omit its occurrence predefined_type")
                    && err.contains("7.5.3.9.D"),
                "{err}"
            );
        }
    }
}

#[test]
fn native_type_enum_is_preserved_and_required_when_type_is_authored() {
    let mut data = base();
    with_type(&mut data);
    let ty = &mut data["types"][0];
    ty.as_object_mut().unwrap().remove("predefined_type");
    assert!(export(&data)
        .unwrap_err()
        .contains("required for IfcBurnerType"));
    data["types"][0]["predefined_type"] = Value::Null;
    assert!(export(&data)
        .unwrap_err()
        .contains("required for IfcBurnerType"));
    data["types"][0]["predefined_type"] = json!("USERDEFINED");
    assert!(export(&data).unwrap_err().contains("element_type"));
    data["types"][0]["element_type"] = json!("Authored type label");
    assert!(row(&export(&data).unwrap(), TYPE, "IFCBURNERTYPE")
        .1
        .ends_with(",'Authored type label',.USERDEFINED.);"));
}

#[test]
fn occurrence_userdefined_requires_its_own_label_and_rejects_foreign_enum() {
    let mut data = base();
    data["objects"][1]["predefined_type"] = json!("USERDEFINED");
    assert!(export(&data)
        .unwrap_err()
        .contains("PredefinedType USERDEFINED requires ObjectType"));
    data["objects"][1]["object_type"] = json!("Authored component slot");
    assert!(row(&export(&data).unwrap(), BURNER, "IFCBURNER")
        .1
        .ends_with(",$,.USERDEFINED.);"));
    data["objects"][1]["predefined_type"] = json!("STEAM");
    assert!(export(&data)
        .unwrap_err()
        .contains("invalid PredefinedType"));
}

#[test]
fn schema_driven_assignment_targets_exact_burner_type() {
    let mut data = base();
    data["types"] = json!([{"id":TYPE,"ifc_class":"IfcBoilerType","name":"Authored wrong class","predefined_type":"WATER"}]);
    data["ifc_records"] = json!([mixed()]);
    assert!(export(&data)
        .unwrap_err()
        .contains("expected IfcBurnerType"));
    data["types"][0]["ifc_class"] = json!("IfcBurnerType");
    data["types"][0]["predefined_type"] = json!("NOTDEFINED");
    let emitted = export(&data).unwrap();
    let (p, _) = row(&emitted, BURNER, "IFCBURNER");
    let (t, _) = row(&emitted, TYPE, "IFCBURNERTYPE");
    assert_eq!(
        row(&emitted, BIND, "IFCRELDEFINESBYTYPE").1,
        format!("$,$,$,({p}),{t});")
    );
}
