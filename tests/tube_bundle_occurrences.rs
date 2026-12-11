use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const COIL: &str = "0G00000000000000000001";
const BUNDLE: &str = "0G00000000000000000002";
const TYPE: &str = "0G00000000000000000003";
const BINDING: &str = "0G00000000000000000004";
const ASSEMBLY: &str = "0G00000000000000000005";
const SPARE: &str = "0G00000000000000000006";

fn data() -> Value {
    json!({
        "objects":[
            {"id":COIL,"ifc_class":"IfcCoil","select":{"kind":"part","name":"coil"},
             "predefined_type":"WATERHEATINGCOIL","placement":{"origin":[180,80,40],"rotation_deg":90}},
            {"id":BUNDLE,"ifc_class":"IfcTubeBundle","select":{"kind":"part","name":"bundle"},
             "placement":{"origin":[200,95,47],"rotation_deg":90}},
            {"id":SPARE,"ifc_class":"IfcTubeBundle","name":"Authored spare"}
        ],
        "types":[{"id":TYPE,"ifc_class":"IfcTubeBundleType","name":"Authored type",
                  "predefined_type":"FINNED","occurrence_ids":[BUNDLE],"relationship_id":BINDING}],
        "relationships":[{"id":ASSEMBLY,"kind":"aggregates","relating_id":COIL,"related_ids":[BUNDLE]}]
    })
}

fn export(model: Value) -> Result<String, String> {
    let source = format!(
        "units(\"mm\")\ncoil=box(128,64,48,z0=0) | rot(0,0,90) | move(180,80,40)\nbundle=box(24,18,12,z0=0) | rot(0,0,90) | move(200,95,47)\n# sculta-ifc:begin v1\n# {}\n# sculta-ifc:end\n",
        serde_json::to_string(&model).expect("serialize synthetic input")
    );
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "tube-bundle-exchange.ifc")
        .map(|wire| String::from_utf8(wire).expect("IFC writer UTF-8 output"))
        .map_err(|why| why.to_string())
}

fn row<'a>(wire: &'a str, prefix: &str) -> &'a str {
    let mut matches = wire.lines().filter(|line| {
        line.split_once('=')
            .is_some_and(|(_, rhs)| rhs.starts_with(prefix))
    });
    let found = matches.next().expect("expected one IFC row");
    assert!(matches.next().is_none(), "multiple rows for {prefix}");
    found
}

fn raw_binding(class: &str, enum_value: &str) -> Value {
    json!([
        {"key":"external-type","entity":class,"fields":{
            "GlobalId":TYPE,"Name":"Authored external type","PredefinedType":enum_value}},
        {"entity":"IfcRelDefinesByType","fields":{
            "GlobalId":BINDING,"RelatingType":{"ref":"external-type"},"RelatedObjects":[{"ref":BUNDLE}]}}
    ])
}

#[test]
fn emits_the_original_bodies_exact_assembly_and_authored_type() {
    let wire = export(data()).expect("export existing assembly");
    let coil = row(&wire, &format!("IFCCOIL('{COIL}',"))
        .split('=')
        .next()
        .unwrap();
    let bundle = row(&wire, &format!("IFCTUBEBUNDLE('{BUNDLE}',"));
    let bundle_id = bundle.split('=').next().unwrap();
    let declared = row(&wire, &format!("IFCTUBEBUNDLETYPE('{TYPE}',"));
    let type_id = declared.split('=').next().unwrap();
    assert!(declared.ends_with(",.FINNED.);"));
    assert!(bundle.ends_with(",$);"));
    assert!(wire.contains(&format!(
        "IFCRELAGGREGATES('{ASSEMBLY}',$,$,$,{coil},({bundle_id}));"
    )));
    assert!(wire.contains(&format!(
        "IFCRELDEFINESBYTYPE('{BINDING}',$,$,$,({bundle_id}),{type_id});"
    )));
    assert_eq!(wire.matches("=IFCTUBEBUNDLE(").count(), 2);
    assert_eq!(wire.matches("=IFCPRODUCTDEFINITIONSHAPE(").count(), 2);
    assert!(!wire.contains("=IFCDISTRIBUTIONPORT("));
    assert!(!wire.contains("=IFCRELFLOWCONTROLELEMENTS("));
}

#[test]
fn preserves_the_entire_released_type_and_occurrence_enum_domain() {
    for label in ["FINNED", "USERDEFINED", "NOTDEFINED"] {
        let mut model = data();
        model["objects"][2]["predefined_type"] = json!(label);
        model["types"][0]["predefined_type"] = json!(label);
        if label == "USERDEFINED" {
            model["objects"][2]["object_type"] = json!("Authored occurrence label");
            model["types"][0]["element_type"] = json!("Authored type label");
        }
        let wire = export(model).expect("published occurrence/type enum");
        assert!(
            row(&wire, &format!("IFCTUBEBUNDLE('{SPARE}',")).ends_with(&format!(",.{label}.);"))
        );
        assert!(
            row(&wire, &format!("IFCTUBEBUNDLETYPE('{TYPE}',")).ends_with(&format!(",.{label}.);"))
        );
    }
}

#[test]
fn no_type_or_occurrence_enum_is_generated_when_omitted() {
    let mut model = data();
    model["types"] = json!([]);
    model["objects"][1]["predefined_type"] = Value::Null;
    let wire = export(model).expect("untyped occurrence still exports");
    assert!(row(&wire, &format!("IFCTUBEBUNDLE('{BUNDLE}',")).ends_with(",$);"));
    assert!(!wire.contains("=IFCTUBEBUNDLETYPE("));
    assert!(!wire.contains("=IFCRELDEFINESBYTYPE("));
}

#[test]
fn already_authored_type_owns_predefined_type_without_silent_copy_or_drop() {
    for label in ["FINNED", "NOTDEFINED"] {
        let mut model = data();
        model["objects"][1]["predefined_type"] = json!(label);
        let why = export(model).expect_err("reject dual authored enum");
        assert!(
            why.contains("7.5.3.59.D") && why.contains("predefined_type"),
            "{why}"
        );
    }
    let mut model = data();
    model["types"][0]["ifc_class"] = json!("IfcCoilType");
    model["types"][0]["predefined_type"] = json!("WATERHEATINGCOIL");
    let why = export(model).expect_err("wrong native type");
    assert!(why.contains("is IfcTubeBundle; expected IfcCoil"), "{why}");
}

#[test]
fn validates_mandatory_type_enum_and_conditional_user_labels() {
    let mut miss = data();
    miss["types"][0]
        .as_object_mut()
        .unwrap()
        .remove("predefined_type");
    assert!(export(miss)
        .expect_err("type enum must be authored")
        .contains("required for IfcTubeBundleType"));
    let mut sparse = data();
    sparse["objects"][2]["predefined_type"] = json!("USERDEFINED");
    assert!(export(sparse)
        .expect_err("occurrence needs object type")
        .contains("PredefinedType USERDEFINED requires ObjectType"));
    let mut defined = data();
    defined["types"][0]["predefined_type"] = json!("USERDEFINED");
    assert!(export(defined)
        .expect_err("type needs element type")
        .contains("element_type"));
}

#[test]
fn scoped_type_binding_also_accepts_and_checks_exact_raw_authored_assignments() {
    let mut model = data();
    model["types"] = json!([]);
    model["ifc_records"] = raw_binding("IfcTubeBundleType", "FINNED");
    let wire = export(model.clone()).expect("explicit raw typed bundle");
    assert!(row(&wire, &format!("IFCTUBEBUNDLETYPE('{TYPE}',")).ends_with(",.FINNED.);"));
    assert!(row(&wire, &format!("IFCTUBEBUNDLE('{BUNDLE}',")).ends_with(",$);"));
    let mut dual = model.clone();
    dual["objects"][1]["predefined_type"] = json!("FINNED");
    assert!(export(dual)
        .expect_err("raw type also owns enum")
        .contains("7.5.3.59.D"));
    model["ifc_records"] = raw_binding("IfcCoilType", "WATERHEATINGCOIL");
    assert!(export(model)
        .expect_err("wrong raw type")
        .contains("IfcTubeBundleType"));
}

#[test]
fn compiled_schema_exposes_exact_classes_and_enum() {
    let v: Value =
        serde_json::from_str(sculta_ifc::model_data::model_data_schema()).expect("compiled schema");
    assert_eq!(
        v["$defs"]["tubeBundleTypeLabel"]["enum"],
        json!(["FINNED", "USERDEFINED", "NOTDEFINED"])
    );
    assert!(v["$defs"]["object"]["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .any(|value| value["if"]["properties"]["ifc_class"]["const"] == "IfcTubeBundle"));
    assert!(v["$defs"]["typeAssignment"]["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .any(
            |value| value["then"]["properties"]["predefined_type"]["$ref"]
                == "#/$defs/tubeBundleTypeLabel"
        ));
}
