use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/furnished-room/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const CHAIRS: [&str; 2] = ["0G00000000000000000005", "0g00000000000000000005"];
const TABLE: &str = "0G00000000000000000007";
const RACK: &str = "0G00000000000000000008";
const ROOM: &str = "0G00000000000000000004";
const CONTAINS: &str = "0G00000000000000000018";
const CHAIR_TYPE: &str = "0G00000000000000000025";
const CHAIR_RELATIONSHIP: &str = "0G00000000000000000026";
const TABLE_TYPE: &str = "0G00000000000000000027";
const TABLE_RELATIONSHIP: &str = "0G00000000000000000028";
const LOOSE_TYPE: &str = "0G00000000000000000029";
const MATERIAL_ASSIGNMENT: &str = "0G00000000000000000032";

fn parts() -> (&'static str, Value) {
    let (script, tail) = MODEL.split_once(START).unwrap();
    let annotated = tail.split_once("# sculta-ifc:end").unwrap().0;
    let metadata = annotated
        .lines()
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    (script, serde_json::from_str(&metadata).unwrap())
}

fn output(metadata: &Value) -> Result<String, String> {
    let (script, _) = parts();
    let source = format!("{script}{START}# {metadata}\n# sculta-ifc:end\n");
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let contents = export_scene_ifc_with_data(&scene, &model, "furniture.ifc")
        .map_err(|why| why.to_string())?;
    String::from_utf8(contents).map_err(|why| why.to_string())
}

fn record<'a>(spf: &'a str, guid: &str, class: &str) -> (&'a str, &'a str) {
    let token = format!("={class}('{guid}',");
    spf.lines()
        .find_map(|line| line.split_once(&token))
        .unwrap_or_else(|| panic!("missing {token}"))
}

fn field_outputs(spf: &str) -> [[&str; 2]; 3] {
    [CHAIR_TYPE, TABLE_TYPE, LOOSE_TYPE].map(|id| {
        let (_, fields) = record(spf, id, "IFCFURNITURETYPE");
        let fields = fields
            .trim_end_matches(");")
            .rsplitn(3, ',')
            .collect::<Vec<_>>();
        [fields[1], fields[0]]
    })
}

fn raw_binding(product: &str, ty: &str) -> Value {
    json!({"entity":"IfcRelDefinesByType","fields":{
        "RelatedObjects":[{"ref":product}], "RelatingType":{"ref":ty}
    }})
}

fn raw_type(id: &str, name: &str, classification: Value) -> Value {
    json!({"key":"furniture","entity":"IfcFurnitureType","fields":{
        "GlobalId":id,"Name":name,"AssemblyPlace":"SITE","PredefinedType":classification
    }})
}

fn objects<'a>(metadata: &'a mut Value, id: &str) -> &'a mut Value {
    metadata["objects"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["id"] == id)
        .unwrap()
}

fn appended(metadata: &mut Value, record: Value) {
    metadata["ifc_records"].as_array_mut().unwrap().push(record);
}

#[test]
fn room_exports_authored_furniture_type_assignments_and_leaves_existing_body_and_reference() {
    let (_, m) = parts();
    let spf = output(&m).unwrap();
    assert_eq!(
        field_outputs(&spf),
        [
            [".FACTORY.", ".CHAIR."],
            [".SITE.", "$"],
            [".NOTDEFINED.", ".USERDEFINED."]
        ]
    );
    let (a, a_row) = record(&spf, CHAIRS[0], "IFCFURNITURE");
    let (b, b_row) = record(&spf, CHAIRS[1], "IFCFURNITURE");
    let (table, table_row) = record(&spf, TABLE, "IFCFURNITURE");
    let (rack, rack_row) = record(&spf, RACK, "IFCFURNITURE");
    let (room, _) = record(&spf, ROOM, "IFCSPACE");
    let (chairs, _) = record(&spf, CHAIR_TYPE, "IFCFURNITURETYPE");
    let (table_type, _) = record(&spf, TABLE_TYPE, "IFCFURNITURETYPE");
    let (_, contains) = record(&spf, CONTAINS, "IFCRELCONTAINEDINSPATIALSTRUCTURE");
    let (_, chair_type_link) = record(&spf, CHAIR_RELATIONSHIP, "IFCRELDEFINESBYTYPE");
    let (_, table_type_link) = record(&spf, TABLE_RELATIONSHIP, "IFCRELDEFINESBYTYPE");
    let (_, material) = record(&spf, MATERIAL_ASSIGNMENT, "IFCRELASSOCIATESMATERIAL");
    assert_eq!(chair_type_link, format!("$,$,$,({a},{b}),{chairs});"));
    assert_eq!(table_type_link, format!("$,$,$,({table}),{table_type});"));
    assert_eq!(contains, format!("$,$,$,({a},{b},{table},{rack}),{room});"));
    assert!(a_row.ends_with(",'A-1',$);"));
    assert!(b_row.ends_with(",'A-2',$);"));
    assert!(table_row.ends_with(",'T-1',.TABLE.);"));
    assert!(rack_row.ends_with(",'S-1',.SHELF.);"));
    assert!(material.starts_with(&format!("$,$,$,({rack}),")));
    assert_eq!(spf.matches("=IFCFURNITURE(").count(), 4);
    assert_eq!(spf.matches("=IFCRELDEFINESBYTYPE(").count(), 2);
    assert_eq!(spf.matches("=IFCEXTRUDEDAREASOLID(").count(), 1);
    assert!(!spf.contains("=IFCREPRESENTATIONMAP("));
}

#[test]
fn every_released_type_enum_and_assembly_label_stays_in_its_step_slot() {
    for assembly in ["FACTORY", "SITE", "NOTDEFINED"] {
        for classification in [
            None,
            Some("BED"),
            Some("CHAIR"),
            Some("DESK"),
            Some("FILECABINET"),
            Some("SHELF"),
            Some("SOFA"),
            Some("TABLE"),
            Some("TECHNICALCABINET"),
            Some("USERDEFINED"),
            Some("NOTDEFINED"),
        ] {
            let (_, mut m) = parts();
            m["types"][2]["attributes"]["AssemblyPlace"] = json!(assembly);
            m["types"][2]["predefined_type"] = json!(classification);
            if classification != Some("USERDEFINED") {
                m["types"][2]
                    .as_object_mut()
                    .unwrap()
                    .remove("element_type");
            }
            let spf = output(&m).unwrap();
            let (_, trailing) = record(&spf, LOOSE_TYPE, "IFCFURNITURETYPE");
            let enum_token = classification
                .map(|label| format!(".{label}."))
                .unwrap_or_else(|| "$".into());
            assert!(trailing.ends_with(&format!(",.{assembly}.,{enum_token});")));
        }
    }
}

#[test]
fn no_default_and_no_unsupported_native_type_fields() {
    let (_, m) = parts();
    for (field, value) in [
        ("attributes", json!({})),
        ("attributes", json!({"AssemblyPlace":null})),
        ("attributes", json!({"AssemblyPlace":"WORKSHOP"})),
        ("attributes", json!({"AssemblyPlace":122})),
        ("attributes", json!({"AssemblyPlace":"factory"})),
        (
            "attributes",
            json!({"AssemblyPlace":"SITE","GuessedAge":22}),
        ),
        ("predefined_type", json!("BEDROOM")),
        ("predefined_type", json!("")),
        ("element_type", Value::Null),
        ("body_map_from_occurrence", json!(CHAIRS[0])),
    ] {
        let mut bad = m.clone();
        bad["types"][2][field] = value;
        let err = output(&bad).unwrap_err();
        assert!(
            err.contains(field) || (field == "predefined_type" && err.contains("PredefinedType")),
            "{field}: {err}"
        );
    }
    let mut bad = m.clone();
    bad["types"][0]["occurrence_ids"] = json!([ROOM]);
    assert!(output(&bad).unwrap_err().contains("expected IfcFurniture"));
}

#[test]
fn native_and_raw_binding_share_optional_enum_ownership_without_copying_values() {
    let (_, mut m) = parts();
    m["types"][1]["predefined_type"] = Value::Null;
    let spf = output(&m).unwrap();
    assert_eq!(field_outputs(&spf)[1], [".SITE.", "$"]);
    assert!(record(&spf, TABLE, "IFCFURNITURE").1.ends_with(".TABLE.);"));
    let mut conflict = m.clone();
    conflict["types"][1]["predefined_type"] = json!("NOTDEFINED");
    let err = output(&conflict).unwrap_err();
    assert!(
        err.contains("types[1].occurrence_ids") && err.contains("that defines PredefinedType"),
        "{err}"
    );

    // Valid raw relationship to a native unassigned type without a type enum.
    m["types"][1]["occurrence_ids"] = json!([]);
    m["types"][1]
        .as_object_mut()
        .unwrap()
        .remove("relationship_id");
    appended(&mut m, raw_binding(TABLE, TABLE_TYPE));
    let spf = output(&m).unwrap();
    assert_eq!(field_outputs(&spf)[1], [".SITE.", "$"]);
    assert!(record(&spf, TABLE, "IFCFURNITURE").1.ends_with(".TABLE.);"));
    m["types"][1]["predefined_type"] = json!("SOFA");
    assert!(output(&m).unwrap_err().contains("RelatedObjects[0]"));

    // Valid raw type alias with the optional classification null or omitted.
    m["types"].as_array_mut().unwrap().remove(1);
    m["ifc_records"].as_array_mut().unwrap().pop();
    appended(&mut m, raw_type(TABLE_TYPE, "Raw table type", Value::Null));
    appended(&mut m, raw_binding(TABLE, "furniture"));
    let spf = output(&m).unwrap();
    assert!(record(&spf, TABLE_TYPE, "IFCFURNITURETYPE")
        .1
        .ends_with(".SITE.,$);"));
    assert!(record(&spf, TABLE, "IFCFURNITURE").1.ends_with(".TABLE.);"));
    m["ifc_records"][7]["fields"]
        .as_object_mut()
        .unwrap()
        .remove("PredefinedType");
    assert!(output(&m).is_ok());
    m["ifc_records"][7]["fields"]["PredefinedType"] = json!("TABLE");
    assert!(output(&m)
        .unwrap_err()
        .contains("must omit its occurrence predefined_type"));
    objects(&mut m, TABLE)["predefined_type"] = Value::Null;
    assert!(output(&m).is_ok());
}

#[test]
fn wrong_raw_type_and_duplicate_mixed_assignments_are_reported() {
    let (_, mut m) = parts();
    appended(
        &mut m,
        json!({"key":"wrong","entity":"IfcBeamType","fields":{"PredefinedType":"BEAM"}}),
    );
    appended(&mut m, raw_binding(RACK, "wrong"));
    let err = output(&m).unwrap_err();
    assert!(
        err.contains("fields.RelatingType") && err.contains("expected IfcFurnitureType"),
        "{err}"
    );

    m["ifc_records"].as_array_mut().unwrap().truncate(7);
    appended(&mut m, raw_binding(CHAIRS[1], CHAIR_TYPE));
    let err = output(&m).unwrap_err();
    assert!(
        err.contains("already has a type") && err.contains(CHAIRS[1]),
        "{err}"
    );
}
