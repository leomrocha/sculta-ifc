use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const OCC: &str = "IfcDistributionChamberElement";
const TY: &str = "IfcDistributionChamberElementType";
const A: &str = "0J00000000000000000001";
const B: &str = "0J00000000000000000002";
const T: &str = "0J00000000000000000003";
const R: &str = "0J00000000000000000004";
const R2: &str = "0J00000000000000000005";
const ENUM: [&str; 10] = [
    "FORMEDDUCT",
    "INSPECTIONCHAMBER",
    "INSPECTIONPIT",
    "MANHOLE",
    "METERCHAMBER",
    "SUMP",
    "TRENCH",
    "VALVECHAMBER",
    "USERDEFINED",
    "NOTDEFINED",
];

fn export(metadata: &Value) -> Result<String, String> {
    let source = format!(
        "units(\"mm\")\nchamber=box(440,360,280,at=(30,15,0))\n# sculta-ifc:begin v1\n# {metadata}\n# sculta-ifc:end\n"
    );
    let data = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let ifc =
        export_scene_ifc_with_data(&scene, &data, "chamber.ifc").map_err(|why| why.to_string())?;
    String::from_utf8(ifc).map_err(|why| why.to_string())
}

fn row<'a>(spf: &'a str, class: &str, guid: &str) -> (&'a str, &'a str) {
    let token = format!("={}('{guid}',", class.to_ascii_uppercase());
    spf.lines()
        .find_map(|line| line.split_once(&token))
        .unwrap_or_else(|| panic!("missing {token}"))
}

fn native() -> Value {
    json!({
        "objects":[
            {"id":A,"name":"Authored inspection chamber","ifc_class":OCC,
             "select":{"kind":"part","name":"chamber"},"placement":{"origin":[30,15,0]}},
            {"id":B,"name":"Standalone sump","ifc_class":OCC,"predefined_type":"SUMP"}
        ],
        "types":[{"id":T,"name":"Authored chamber type","ifc_class":TY,
                  "predefined_type":"INSPECTIONCHAMBER","occurrence_ids":[A],"relationship_id":R}]
    })
}

fn raw_type(kind: &str, label: &str) -> Value {
    json!({"entity":kind,"key":"authored-type","fields":{
        "GlobalId":T,"Name":"Authored chamber type","PredefinedType":label
    }})
}

fn binding(id: &str, member: &str, target: &str) -> Value {
    json!({"entity":"IfcRelDefinesByType","fields":{
        "GlobalId":id,"RelatedObjects":[{"ref":member}],"RelatingType":{"ref":target}
    }})
}

#[test]
fn retains_exact_exported_chamber_and_separate_occurrence_enum() {
    let mut data = native();
    data["objects"][0]["predefined_type"] = Value::Null;
    data["types"][0]["ifc_class"] = json!("IfcDistributionChamberElementtYpE");
    let wire = export(&data).unwrap();
    let (chamber, fields) = row(&wire, OCC, A);
    let (_, sump) = row(&wire, OCC, B);
    let (type_id, type_fields) = row(&wire, TY, T);
    let (_, assignment) = row(&wire, "IfcRelDefinesByType", R);
    assert!(fields.ends_with(",$,$);"), "{fields}");
    assert!(sump.ends_with(",.SUMP.);"), "{sump}");
    assert!(
        type_fields.ends_with(",.INSPECTIONCHAMBER.);"),
        "{type_fields}"
    );
    assert_eq!(assignment, format!("$,$,$,({chamber}),{type_id});"));
    assert_eq!(wire.matches("=IFCRELDEFINESBYTYPE(").count(), 1);
    for extra in ["IFCMATERIAL", "IFCDISTRIBUTIONPORT", "IFCDISTRIBUTIONSYSTEM"] {
        assert!(!wire.contains(&format!("={extra}(")), "invented {extra}");
    }
    let property_sets: Vec<_> = wire
        .lines()
        .filter(|line| line.contains("=IFCPROPERTYSET("))
        .collect();
    assert_eq!(property_sets.len(), 3);
    for name in [
        "ScultaSourceIdentity",
        "ScultaSourceAppearance",
        "ScultaSourceGeometry",
    ] {
        let marker = format!(",$,'{name}',$,");
        let matches: Vec<_> = property_sets
            .iter()
            .filter(|line| line.contains(&marker))
            .collect();
        assert_eq!(matches.len(), 1, "{name}");
        let (property_set, _) = matches[0].split_once('=').unwrap();
        let relationship_end = format!(",({chamber}),{property_set});");
        let owners = wire
            .lines()
            .filter(|line| {
                line.contains("=IFCRELDEFINESBYPROPERTIES(") && line.ends_with(&relationship_end)
            })
            .count();
        assert_eq!(owners, 1, "{name} must remain linked to the modeled chamber");
    }
}

#[test]
fn preserves_all_released_values_and_never_inserts_a_type_value() {
    let mut d = native();
    d["types"][0]
        .as_object_mut()
        .unwrap()
        .remove("occurrence_ids");
    d["types"][0]
        .as_object_mut()
        .unwrap()
        .remove("relationship_id");
    for label in ENUM {
        let mut probe = d.clone();
        probe["objects"][0]["predefined_type"] = json!(label);
        probe["types"][0]["predefined_type"] = json!(label);
        if label == "USERDEFINED" {
            probe["objects"][0]["object_type"] = json!("Authored occurrence label");
            probe["types"][0]["element_type"] = json!("Authored type label");
        }
        let wire = export(&probe).unwrap();
        for (class, guid) in [(OCC, A), (TY, T)] {
            assert!(row(&wire, class, guid)
                .1
                .ends_with(&format!(",.{label}.);")));
        }
        assert!(!wire.contains("=IFCRELDEFINESBYTYPE("));
    }
    for explicit_null in [false, true] {
        d["types"][0]
            .as_object_mut()
            .unwrap()
            .remove("predefined_type");
        if explicit_null {
            d["types"][0]["predefined_type"] = Value::Null;
        }
        let why = export(&d).unwrap_err();
        assert!(
            why.contains("required for IfcDistributionChamberElementType"),
            "{why}"
        );
    }
}

#[test]
fn rejects_equal_or_conflicting_values_through_three_binding_paths() {
    for explicit in ["INSPECTIONCHAMBER", "SUMP"] {
        let mut data = native();
        data["objects"][0]["predefined_type"] = json!(explicit);
        for route in 0..3 {
            let mut probe = data.clone();
            if route == 1 {
                probe["types"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("occurrence_ids");
                probe["types"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("relationship_id");
                probe["ifc_records"] = json!([binding(R, A, T)]);
            } else if route == 2 {
                probe["types"] = json!([]);
                probe["ifc_records"] = json!([
                    raw_type(TY, "INSPECTIONCHAMBER"),
                    binding(R, A, "authored-type")
                ]);
            }
            let why = export(&probe).unwrap_err();
            assert!(
                why.contains("must omit its occurrence predefined_type"),
                "{why}"
            );
            assert!(why.contains("6.2.3.1.D"), "{why}");
        }
    }
}

#[test]
fn checks_type_identity_and_duplicate_mixed_bindings() {
    let mut data = native();
    data["ifc_records"] = json!([binding(R2, A, T)]);
    let why = export(&data).unwrap_err();
    assert!(
        why.contains("already has a type") && why.contains("IsTypedBy"),
        "{why}"
    );

    data["types"] = json!([]);
    data["ifc_records"] = json!([
        raw_type("IfcValveType", "ISOLATING"),
        binding(R, A, "authored-type")
    ]);
    let why = export(&data).unwrap_err();
    assert!(
        why.contains("RelatingType") && why.contains("expected IfcDistributionChamberElementType"),
        "{why}"
    );
    data["ifc_records"][0] = raw_type(TY, "INSPECTIONCHAMBER");
    let wire = export(&data).unwrap();
    let (chamber, fields) = row(&wire, OCC, A);
    let (type_id, _) = row(&wire, TY, T);
    assert!(fields.ends_with(",$,$);"));
    assert_eq!(
        row(&wire, "IfcRelDefinesByType", R).1,
        format!("$,$,$,({chamber}),{type_id});")
    );
}

#[test]
fn requires_userdefined_labels_only_on_their_own_records() {
    let mut d = native();
    d["types"] = json!([{"id":T,"name":"Type","ifc_class":TY,
                         "predefined_type":"USERDEFINED","element_type":"Exact type label"}]);
    d["objects"][0]["predefined_type"] = json!("USERDEFINED");
    let why = export(&d).unwrap_err();
    assert!(
        why.contains("PredefinedType USERDEFINED requires ObjectType"),
        "{why}"
    );
    d["objects"][0]["object_type"] = json!("Exact occurrence label");
    let wire = export(&d).unwrap();
    assert!(row(&wire, OCC, A).1.contains("'Exact occurrence label'"));
    assert!(row(&wire, TY, T)
        .1
        .ends_with(",'Exact type label',.USERDEFINED.);"));
    d["types"][0]["element_type"] = Value::Null;
    let why = export(&d).unwrap_err();
    assert!(why.contains("element_type"), "{why}");
}

#[test]
fn retains_pure_raw_classification_fields() {
    let mut d = native();
    d["types"] = json!([]);
    d["ifc_records"] = json!([
        {"entity":OCC,"key":"raw-chamber","fields":{"GlobalId":"0J00000000000000000006",
          "PredefinedType":"SUMP"}},
        raw_type(TY, "INSPECTIONCHAMBER"),
        binding(R, "raw-chamber", "authored-type")
    ]);
    let wire = export(&d).unwrap();
    assert!(row(&wire, OCC, "0J00000000000000000006")
        .1
        .ends_with(",.SUMP.);"));
    assert!(row(&wire, TY, T).1.ends_with(",.INSPECTIONCHAMBER.);"));
}

#[test]
fn keeps_compiled_schema_and_type_catalog_in_sync() {
    let schema: Value =
        serde_json::from_str(sculta_ifc::model_data::model_data_schema()).expect("compiled schema");
    let catalog: Value =
        serde_json::from_str(include_str!("../schema/wide-occurrences-v1.json")).expect("catalog");
    let descriptor = &catalog["types"][TY]["predefined_type"];
    assert_eq!(descriptor["enum"], json!(ENUM));
    assert_eq!(descriptor["requiredInIfc"], true);
    assert_eq!(descriptor["requiredInModelData"], true);
    assert_eq!(
        schema["$defs"]["distributionChamberTypeLabel"]["enum"],
        json!(ENUM)
    );
    assert!(schema["$defs"]["object"]["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .any(|condition| {
            condition["if"]["properties"]["ifc_class"]["const"] == OCC
                && condition["then"]["properties"]["predefined_type"]["anyOf"][0]["$ref"]
                    == "#/$defs/distributionChamberTypeLabel"
        }));
    assert!(schema["$defs"]["typeAssignment"]["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .any(|condition| {
            condition["then"]["required"] == json!(["predefined_type"])
                && condition["then"]["properties"]["predefined_type"]["$ref"]
                    == "#/$defs/distributionChamberTypeLabel"
        }));
}
