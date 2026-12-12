use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/shading-device-type-maps/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";
const LABELS: [&str; 5] = ["AWNING", "JALOUSIE", "SHUTTER", "USERDEFINED", "NOTDEFINED"];

fn id(n: u32) -> String {
    format!("0D{n:020}")
}

fn fixture() -> (&'static str, Value) {
    let (scene, meta) = MODEL.split_once(START).unwrap();
    let payload = meta
        .split_once(END)
        .unwrap()
        .0
        .lines()
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    (scene, serde_json::from_str(&payload).unwrap())
}

fn object(meta: &mut Value, n: u32) -> &mut Value {
    let key = id(n);
    meta["objects"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|ob| ob["id"].as_str() == Some(key.as_str()))
        .unwrap()
}

fn omit(record: &mut Value, key: &str) {
    record.as_object_mut().unwrap().remove(key);
}

fn link(n: u32, members: &[u32], type_ref: &str) -> Value {
    json!({"entity":"IfcRelDefinesByType","fields":{
        "GlobalId":id(n),
        "RelatedObjects":members.iter().map(|n| json!({"ref":id(*n)})).collect::<Vec<_>>(),
        "RelatingType":{"ref":type_ref}
    }})
}

fn raw_type(correct: bool) -> Value {
    let (class, classification) = if correct {
        ("IfcShadingDeviceType", "SHUTTER")
    } else {
        ("IfcBuildingElementProxyType", "NOTDEFINED")
    };
    json!({"entity":class,"key":"facade-type","fields":{
        "GlobalId":id(30),"Name":"Repeated shutter module","PredefinedType":classification
    }})
}

fn export(meta: &Value, with_scene: bool) -> Result<String, String> {
    let source = if with_scene {
        fixture().0
    } else {
        "units(\"m\")\n"
    };
    let source = format!("{source}{START}# {meta}\n{END}\n");
    let data = parse_model_data(&source).map_err(|e| e.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|e| e.to_string())?;
    export_scene_ifc_with_data(&scene, &data, "facade-ownership.ifc")
        .map(|o| String::from_utf8(o).unwrap())
        .map_err(|e| e.to_string())
}

fn row<'a>(output: &'a str, cls: &str, n: u32) -> (&'a str, &'a str) {
    let needle = format!("={cls}('{}',", id(n));
    let mut rows = output.lines().filter(|line| line.contains(&needle));
    let row = rows.next().unwrap_or_else(|| panic!("missing {needle}"));
    assert!(rows.next().is_none(), "duplicate {needle}");
    (row.split_once('=').unwrap().0, row)
}

fn verifies_assignment(output: &str, classification: &str, attached: bool) {
    let (a, ar) = row(output, "IFCSHADINGDEVICE", 7);
    let (b, br) = row(output, "IFCSHADINGDEVICE", 8);
    let (t, tr) = row(output, "IFCSHADINGDEVICETYPE", 30);
    assert!(ar.ends_with(",$);"));
    assert!(br.ends_with(",$);"));
    assert!(tr.ends_with(&format!(",.{classification}.);")));
    let slots = tr.split(',').collect::<Vec<_>>();
    assert_eq!(
        slots[8],
        if classification == "USERDEFINED" {
            "'Authored facade family'"
        } else {
            "$"
        }
    );
    assert!(row(output, "IFCRELDEFINESBYTYPE", 31)
        .1
        .ends_with(&format!(",({a},{b}),{t});")));
    assert!(row(output, "IFCSHADINGDEVICE", 9)
        .1
        .ends_with(",.AWNING.);"));
    assert!(row(output, "IFCSHADINGDEVICE", 10)
        .1
        .ends_with(",.SHUTTER.);"));
    assert_eq!(output.matches("=IFCREPRESENTATIONMAP(").count(), 1);
    let shapemap = output
        .lines()
        .find(|line| line.contains("=IFCREPRESENTATIONMAP("))
        .unwrap()
        .split_once('=')
        .unwrap()
        .0;
    assert_eq!(
        output
            .matches(&format!("=IFCMAPPEDITEM({shapemap},"))
            .count(),
        2
    );
    assert_eq!(
        slots[6],
        if attached {
            format!("({shapemap})")
        } else {
            "$".to_owned()
        }
    );
    assert!(!output.contains("=IFCRELVOIDS"));
    assert!(!output.contains("=IFCRELFILLS"));
}

fn refuses(input: &Value, markers: &[&str]) {
    let reason = export(input, true).unwrap_err();
    assert!(
        markers.iter().all(|v| reason.contains(v)),
        "{markers:?}: {reason}"
    );
}

#[test]
fn exact_shade_classification_and_existing_shared_map_survive() {
    for value in LABELS {
        let (_, mut meta) = fixture();
        meta["types"][0]["predefined_type"] = json!(value);
        if value == "USERDEFINED" {
            meta["types"][0]["element_type"] = json!("Authored facade family");
        }
        object(&mut meta, 8)["predefined_type"] = Value::Null;
        verifies_assignment(&export(&meta, true).unwrap(), value, true);
    }
}

#[test]
fn typed_shutter_mixed_native_and_raw_relations_do_not_create_a_type_map() {
    for native_type in [false, true] {
        let (_, mut meta) = fixture();
        if native_type {
            for name in [
                "occurrence_ids",
                "relationship_id",
                "body_map_from_occurrence",
            ] {
                omit(&mut meta["types"][0], name);
            }
            meta["ifc_records"] = json!([link(31, &[7, 8], &id(30))]);
        } else {
            meta["types"] = json!([]);
            meta["ifc_records"] = json!([raw_type(true), link(31, &[7, 8], "facade-type")]);
        }
        verifies_assignment(&export(&meta, true).unwrap(), "SHUTTER", false);
        object(&mut meta, 8)["predefined_type"] = json!("NOTDEFINED");
        refuses(&meta, &["occurrence predefined_type", "6.1.3.33.D"]);
    }
}

#[test]
fn type_enum_is_explicit_even_unassigned_and_dual_occurrence_enum_is_an_error() {
    for assigned in [false, true] {
        let (_, mut meta) = fixture();
        if !assigned {
            for name in [
                "occurrence_ids",
                "relationship_id",
                "body_map_from_occurrence",
            ] {
                omit(&mut meta["types"][0], name);
            }
        }
        omit(&mut meta["types"][0], "predefined_type");
        refuses(
            &meta,
            &[
                "types[0].predefined_type",
                "required for IfcShadingDeviceType",
            ],
        );
        meta["types"][0]["predefined_type"] = Value::Null;
        refuses(
            &meta,
            &[
                "types[0].predefined_type",
                "required for IfcShadingDeviceType",
            ],
        );
    }
    for value in ["SHUTTER", "JALOUSIE", "NOTDEFINED"] {
        let (_, mut meta) = fixture();
        object(&mut meta, 7)["predefined_type"] = json!(value);
        refuses(&meta, &["occurrence predefined_type", "6.1.3.33.D"]);
    }
    let (_, mut meta) = fixture();
    meta["types"][0]["predefined_type"] = json!("USERDEFINED");
    refuses(&meta, &["USERDEFINED", "element_type"]);
}

#[test]
fn wrong_type_and_mixed_duplicate_relation_refuse_without_changing_other_routes() {
    let (_, mut meta) = fixture();
    meta["ifc_records"] = json!([link(32, &[7], &id(30))]);
    refuses(
        &meta,
        &["fields.RelatedObjects[0]", "IsTypedBy allows at most one"],
    );

    meta["types"] = json!([]);
    meta["ifc_records"] = json!([raw_type(false), link(31, &[7, 8], "facade-type")]);
    refuses(
        &meta,
        &[
            "fields.RelatingType",
            "IfcShadingDeviceType",
            "IfcBuildingElementProxyType",
        ],
    );

    meta["ifc_records"] = json!([]);
    object(&mut meta, 7)["predefined_type"] = json!("USERDEFINED");
    refuses(&meta, &["IfcShadingDevice: PredefinedType USERDEFINED requires ObjectType"]);
    object(&mut meta, 7)["object_type"] = json!("Custom authored louver");
    let wire = export(&meta, true).unwrap();
    assert!(row(&wire, "IFCSHADINGDEVICE", 7)
        .1
        .ends_with(",.USERDEFINED.);"));
    assert!(row(&wire, "IFCSHADINGDEVICE", 8).1.ends_with(",$);"));
    assert!(!wire.contains("=IFCSHADINGDEVICETYPE("));
}

#[test]
fn pure_schema_record_authoring_keeps_its_existing_scope() {
    let mut raw = json!({"ifc_records":[
        {"entity":"IfcShadingDevice","key":"raw-shade","fields":{
            "GlobalId":id(7),"Name":"Exact standalone raw shade"
        }},
        raw_type(true),
        {"entity":"IfcRelDefinesByType","fields":{
            "GlobalId":id(31),"RelatedObjects":[{"ref":"raw-shade"}],"RelatingType":{"ref":"facade-type"}
        }}
    ]});
    for written in ["$", ".SHUTTER."] {
        if written != "$" {
            raw["ifc_records"][0]["fields"]["PredefinedType"] = json!("SHUTTER");
        }
        let wire = export(&raw, false).unwrap();
        assert!(row(&wire, "IFCSHADINGDEVICE", 7)
            .1
            .ends_with(&format!(",{written});")));
        assert!(row(&wire, "IFCSHADINGDEVICETYPE", 30)
            .1
            .ends_with(",.SHUTTER.);"));
    }
}
