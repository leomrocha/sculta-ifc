use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FIRST: &str = "1y00000000000000000001";
const SECOND: &str = "1y00000000000000000002";
const TYPE: &str = "1y00000000000000000003";
const TYPING: &str = "1y00000000000000000004";
const STOCK: &str = "1y00000000000000000007";

const SCRIPT: &str = r#"
units("mm")
outlet_stock=box(460,220,35,z0=0)
inst(outlet_stock,at=[(1320,2860,2430),(3750,5470,2540)],rot=[(0,0,90),(0,0,90)],name="diffuser",group="hvac/outlets")
"#;

fn model() -> Value {
    json!({
        "objects":[
            {"id":FIRST,"ifc_class":"IfcAirTerminal","name":"Authored diffuser A",
             "select":{"kind":"instance","name":"diffuser_0","group":"hvac/outlets"},
             "placement":{"origin":[1320,2860,2430],"rotation_deg":90}},
            {"id":SECOND,"ifc_class":"IfcAirTerminal","name":"Authored diffuser B",
             "select":{"kind":"instance","name":"diffuser_1","group":"hvac/outlets"},
             "placement":{"origin":[3750,5470,2540],"rotation_deg":90}},
            {"id":STOCK,"ifc_class":"IfcBuildingElementProxy","name":"Retained stock",
             "select":{"kind":"part","name":"outlet_stock"}}
        ],
        "types":[{"id":TYPE,"ifc_class":"IfcAirTerminalType","name":"Diffuser type",
                  "predefined_type":"DIFFUSER","occurrence_ids":[FIRST,SECOND],"relationship_id":TYPING,
                  "body_map_from_occurrence":FIRST}],
        "property_sets":[{"name":"Authored diffuser type record","object_ids":[TYPE],
            "properties":[{"kind":"single","name":"Identifier","value":{"type":"label","value":"author"}}]}]
    })
}

fn export(data: Value, script: &str) -> Result<String, String> {
    let source = format!("{script}\n# sculta-ifc:begin v1\n# {data}\n# sculta-ifc:end\n");
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "diffuser-type-map.ifc")
        .map(|wire| String::from_utf8(wire).expect("IFC writer UTF-8 output"))
        .map_err(|why| why.to_string())
}

fn type_map(file: &str) -> &str {
    let prefix = format!("=IFCAIRTERMINALTYPE('{TYPE}',");
    file.lines()
        .find(|row| row.contains(&prefix))
        .and_then(|row| row.split(',').nth(6))
        .expect("one diffuser type with RepresentationMaps field")
}

fn geometry(file: &str) -> Vec<&str> {
    file.lines()
        .filter(|line| {
            [
                "IFCAXIS2PLACEMENT",
                "IFCCARTESIANPOINT",
                "IFCLOCALPLACEMENT",
                "IFCPRODUCTDEFINITIONSHAPE",
                "IFCSHAPEREPRESENTATION",
                "IFCREPRESENTATIONMAP",
                "IFCMAPPEDITEM",
                "IFCPOLYGONALFACESET",
            ]
            .iter()
            .any(|entity| {
                line.split_once('=')
                    .is_some_and(|(_, fields)| fields.starts_with(entity))
            })
        })
        .collect()
}

#[test]
fn only_the_explicit_type_attachment_changes_for_two_authored_diffusers() {
    let mapped = export(model(), SCRIPT).expect("attach one existing diffuser Body map");
    let map = type_map(&mapped).trim_matches(['(', ')']);
    assert!(map.starts_with('#'));
    assert!(mapped.contains(&format!("{map}=IFCREPRESENTATIONMAP(")));
    assert_eq!(mapped.matches("=IFCREPRESENTATIONMAP(").count(), 1);
    assert_eq!(mapped.matches(&format!("=IFCMAPPEDITEM({map},")).count(), 2);
    for (kind, id) in [
        ("IFCAIRTERMINAL", FIRST),
        ("IFCAIRTERMINAL", SECOND),
        ("IFCBUILDINGELEMENTPROXY", STOCK),
        ("IFCRELDEFINESBYTYPE", TYPING),
    ] {
        assert!(mapped.contains(&format!("={kind}('{id}',")));
    }
    assert!(mapped.contains("IFCLABEL('author')"));

    let mut legacy = model();
    legacy["types"][0]["body_map_from_occurrence"] = Value::Null;
    let null = export(legacy.clone(), SCRIPT).expect("explicit null does not request binding");
    legacy["types"][0]
        .as_object_mut()
        .expect("type record")
        .remove("body_map_from_occurrence");
    let omitted = export(legacy, SCRIPT).expect("current no-type-map behavior");
    for variant in [&null, &omitted] {
        assert_eq!(type_map(variant), "$");
        assert_eq!(geometry(&mapped), geometry(variant));
    }
}

#[test]
fn equal_size_distinct_stock_does_not_replace_an_authored_diffuser_body() {
    let mut data = model();
    data["objects"][1]["select"]["name"] = json!("alternate_diffuser");
    let script = format!(
        "{SCRIPT}\nother_stock=box(460,220,35,z0=0)\ninst(other_stock,at=[(3750,5470,2540)],rot=(0,0,90),name=\"alternate_diffuser\",group=\"hvac/outlets\")"
    );
    let error = export(data, &script).expect_err("separate stock has its own existing map");
    assert!(
        error.contains("body_map_from_occurrence") && error.contains("same native Body map"),
        "{error}"
    );
}

#[test]
fn different_native_frames_are_not_rebuilt_or_merged() {
    let source = SCRIPT.replace("(0,0,90),(0,0,90)", "(0,0,90),(0,0,0)");
    let mut data = model();
    data["objects"][1]["placement"]["rotation_deg"] = json!(0);
    let error = export(data.clone(), &source).expect_err("separate frames use separate maps");
    assert!(error.contains("same native Body map"), "{error}");
    data["types"][0]["body_map_from_occurrence"] = Value::Null;
    let valid = export(data, &source).expect("no map was requested");
    assert_eq!(type_map(&valid), "$");
    assert_eq!(valid.matches("=IFCREPRESENTATIONMAP(").count(), 2);
}

#[test]
fn direct_and_unequal_bodies_stay_direct_without_a_request() {
    let mut data = model();
    for (i, selector) in ["diffuser_a", "diffuser_b"].iter().enumerate() {
        data["objects"][i]["select"] = json!({"kind":"part","name":selector});
    }
    let script = r#"
units("mm")
outlet_stock=box(460,220,35,z0=0)
diffuser_a=box(220,460,35,at=(1320,2860,2447.5))
diffuser_b=box(220,472,35,at=(3750,5470,2557.5))
"#;
    let error = export(data.clone(), script).expect_err("a direct Body supplies no map");
    assert!(error.contains("no existing native mapped Body"), "{error}");
    data["types"][0]["body_map_from_occurrence"] = Value::Null;
    let current = export(data, script).expect("do not coalesce direct Bodies");
    assert_eq!(type_map(&current), "$");
    assert_eq!(current.matches("=IFCREPRESENTATIONMAP(").count(), 0);
}

#[test]
fn nonmember_and_nonmapped_sources_remain_refused() {
    let mut data = model();
    data["types"][0]["body_map_from_occurrence"] = json!(STOCK);
    let error = export(data.clone(), SCRIPT).expect_err("stock must be an authored type member");
    assert!(
        error.contains("must be an authored member of occurrence_ids"),
        "{error}"
    );
    data["types"][0]["occurrence_ids"] = json!([FIRST, SECOND, STOCK]);
    data["objects"][2]["ifc_class"] = json!("IfcAirTerminal");
    let error = export(data, SCRIPT).expect_err("stock is a direct Body, not a map");
    assert!(error.contains("no existing native mapped Body"), "{error}");
}

#[test]
fn compiled_schema_matches_the_narrow_new_type_scope() {
    let schema: Value = serde_json::from_str(sculta_ifc::model_data::model_data_schema())
        .expect("compiled authoring schema");
    let body_rule = &schema["$defs"]["typeAssignment"]["allOf"][0];
    let pattern = body_rule["then"]["properties"]["ifc_class"]["pattern"]
        .as_str()
        .expect("type Body-map binding scope");
    assert!(pattern.contains("|[Aa][Ii][Rr][Tt][Ee][Rr][Mm][Ii][Nn][Aa][Ll]|"));
    assert!(!pattern.contains("[Pp][Uu][Mm][Pp]"));
}

const LABELS: &[&str] = &[
    "DIFFUSER",
    "GRILLE",
    "LOUVRE",
    "REGISTER",
    "USERDEFINED",
    "NOTDEFINED",
];
const RAW_TYPE: &str = "1y00000000000000000008";
const RAW_ASSIGNMENT: &str = "1y00000000000000000009";

fn classified_row<'a>(wire: &'a str, class: &str, id: &str) -> &'a str {
    let edge = format!("={class}('{id}',");
    let mut rows = wire.lines().filter(|line| line.contains(&edge));
    let row = rows.next().expect("the exact authored IFC record");
    assert!(rows.next().is_none(), "{edge}");
    row
}

fn raw_binding(class: &str, label: &str) -> Value {
    json!([
        {"entity":class,"key":"terminal-type",
         "fields":{"GlobalId":RAW_TYPE,"Name":"Authored IFC type","PredefinedType":label}},
        {"entity":"IfcRelDefinesByType","fields":{"GlobalId":RAW_ASSIGNMENT,
         "RelatedObjects":[{"ref":FIRST}],"RelatingType":{"ref":"terminal-type"}}}
    ])
}

#[test]
fn all_six_labels_stay_on_their_authored_terminal_or_type() {
    for label in LABELS {
        let mut untyped = model();
        untyped["types"] = json!([]);
        untyped["property_sets"] = json!([]);
        untyped["objects"][0]["predefined_type"] = json!(label);
        if *label == "USERDEFINED" {
            untyped["objects"][0]["object_type"] = json!("Authored occurrence label");
        }
        let occurrence_file = export(untyped, SCRIPT).expect("authored untyped terminal");
        let occurrence = classified_row(&occurrence_file, "IFCAIRTERMINAL", FIRST);
        assert!(occurrence.ends_with(&format!(",.{label}.);")));
        assert!(classified_row(&occurrence_file, "IFCAIRTERMINAL", SECOND).ends_with(",$);"));
        assert!(!occurrence_file.contains("=IFCRELDEFINESBYTYPE("));

        let mut typed = model();
        typed["objects"][0]["predefined_type"] = Value::Null;
        typed["types"][0]["predefined_type"] = json!(label);
        if *label == "USERDEFINED" {
            typed["types"][0]["element_type"] = json!("Authored type label");
        }
        let typed_file = export(typed, SCRIPT).expect("authored terminal type");
        assert!(
            classified_row(&typed_file, "IFCAIRTERMINAL", FIRST).ends_with(",$);"),
            "{label}"
        );
        let type_row = classified_row(&typed_file, "IFCAIRTERMINALTYPE", TYPE);
        assert!(type_row.ends_with(&format!(",.{label}.);")));
        assert_eq!(geometry(&typed_file), geometry(&occurrence_file));
        assert!(typed_file.contains("IFCLABEL('author')"));
        if *label == "USERDEFINED" {
            assert!(occurrence.contains("'Authored occurrence label'"));
            assert!(type_row.contains("'Authored type label'"));
        }
    }
}

#[test]
fn standalone_type_is_allowed_and_no_optional_occurrence_enum_is_invented() {
    for explicit_null in [false, true] {
        let mut m = model();
        let data = &mut m["types"][0];
        data["occurrence_ids"] = json!([]);
        data["relationship_id"] = Value::Null;
        data["body_map_from_occurrence"] = Value::Null;
        data["predefined_type"] = json!("NOTDEFINED");
        if explicit_null {
            m["objects"][0]["predefined_type"] = Value::Null;
        }
        let wire = export(m, SCRIPT).expect("standalone authored type");
        assert!(classified_row(&wire, "IFCAIRTERMINAL", FIRST).ends_with(",$);"));
        assert!(classified_row(&wire, "IFCAIRTERMINALTYPE", TYPE).ends_with(",.NOTDEFINED.);"));
        assert!(!wire.contains("=IFCRELDEFINESBYTYPE("));
    }
}

#[test]
fn enum_conflicts_report_the_released_table_with_native_and_schema_driven_types() {
    for label in ["DIFFUSER", "GRILLE"] {
        for raw in [false, true] {
            let mut m = model();
            m["objects"][0]["predefined_type"] = json!(label);
            if raw {
                m["types"] = json!([]);
                m["property_sets"] = json!([]);
                m["ifc_records"] = raw_binding("IfcAirTerminalType", "DIFFUSER");
            }
            let why = export(m, SCRIPT).expect_err("supplied enum appears in two records");
            assert!(why.contains("7.5.3.1.D") && why.contains(FIRST), "{why}");
        }
    }
}

#[test]
fn missing_enum_wrong_type_and_duplicate_binding_have_separate_errors() {
    for explicit_null in [false, true] {
        let mut m = model();
        let ty = &mut m["types"][0];
        if explicit_null {
            ty["predefined_type"] = Value::Null;
        } else {
            ty.as_object_mut().unwrap().remove("predefined_type");
        }
        let why = export(m, SCRIPT).unwrap_err();
        assert!(why.contains("required for IfcAirTerminalType"), "{why}");
    }
    let mut m = model();
    m["types"] = json!([]);
    m["property_sets"] = json!([]);
    m["ifc_records"] = raw_binding("IfcAirTerminalBoxType", "CONSTANTFLOW");
    let why = export(m, SCRIPT).unwrap_err();
    assert!(
        why.contains("RelatingType") && why.contains("IfcAirTerminalType"),
        "{why}"
    );

    let mut m = model();
    m["ifc_records"] = raw_binding("IfcAirTerminalType", "DIFFUSER");
    let why = export(m, SCRIPT).unwrap_err();
    assert!(
        why.contains("already has a type") && why.contains(FIRST),
        "{why}"
    );
}

#[test]
fn userdefined_labels_are_required_on_the_correct_records() {
    let mut m = model();
    m["types"][0]["predefined_type"] = json!("USERDEFINED");
    let why = export(m, SCRIPT).unwrap_err();
    assert!(why.contains("element_type"), "{why}");
    let mut m = model();
    m["types"] = json!([]);
    m["property_sets"] = json!([]);
    m["objects"][0]["predefined_type"] = json!("USERDEFINED");
    let why = export(m, SCRIPT).unwrap_err();
    assert!(why.contains("USERDEFINED requires ObjectType"), "{why}");
}

#[test]
fn valid_schema_driven_relationship_preserves_native_and_pure_raw_routes() {
    let mut m = model();
    m["types"] = json!([]);
    m["property_sets"] = json!([]);
    m["ifc_records"] = raw_binding("IfcAirTerminalType", "REGISTER");
    let wire = export(m, SCRIPT).expect("schema-driven assignment to a native air terminal");
    let native_row = classified_row(&wire, "IFCAIRTERMINAL", FIRST);
    assert!(native_row.ends_with(",$);"));
    assert!(classified_row(&wire, "IFCAIRTERMINALTYPE", RAW_TYPE).ends_with(",.REGISTER.);"));

    let mut rows = raw_binding("IfcAirTerminalType", "DIFFUSER");
    rows.as_array_mut().unwrap().insert(
        0,
        json!({"entity":"IfcAirTerminal","key":FIRST,
               "fields":{"GlobalId":FIRST,"Name":"Authored raw diffuser"}}),
    );
    let raw = export(json!({"ifc_records":rows}), "units(\"mm\")").expect("pure raw graph");
    assert!(classified_row(&raw, "IFCAIRTERMINAL", FIRST).ends_with(",$);"));
    assert!(classified_row(&raw, "IFCAIRTERMINALTYPE", RAW_TYPE).ends_with(",.DIFFUSER.);"));
    assert!(raw.contains("=IFCRELDEFINESBYTYPE("));
}

#[test]
fn discovery_limits_the_six_labels_to_air_terminals_and_their_types() {
    let schema: Value = serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let defs = &schema["$defs"];
    assert_eq!(defs["airTerminalTypeLabel"]["enum"], json!(LABELS));
    let occurrence = defs["object"]["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["if"]["properties"]["ifc_class"]["const"] == "IfcAirTerminal")
        .unwrap();
    assert_eq!(
        occurrence["then"]["properties"]["predefined_type"]["anyOf"][1]["type"],
        "null"
    );
    let typed = defs["typeAssignment"]["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| {
            c["then"]["properties"]["predefined_type"]["$ref"] == "#/$defs/airTerminalTypeLabel"
        })
        .unwrap();
    assert_eq!(typed["then"]["required"], json!(["predefined_type"]));
}
