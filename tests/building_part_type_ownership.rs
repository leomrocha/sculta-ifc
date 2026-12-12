use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const SCRIPT: &str = "units(\"m\")\n\
panel_a=box(1,.125,.75,z0=0)|move(1,-.125,1.25)\n\
panel_b=box(.75,.125,.75,z0=0)|move(3,-.125,1.25)\n";
const PART: &str = "IfcBuildingElementPart";
const TYPE: &str = "IfcBuildingElementPartType";
const LABEL: &str = "Author selected panel family";
const OBJECT_LABEL: &str = "Author specified panel";

fn guid(n: u32) -> String {
    format!("0x{n:020}")
}

fn authored() -> Value {
    json!({
        "project":{"id":guid(1),"name":"Synthetic wall parts"},
        "objects":[
            {"id":guid(2),"ifc_class":"IfcBuilding"},
            {"id":guid(3),"ifc_class":"IfcBuildingStorey"},
            {"id":guid(4),"ifc_class":"IfcWall","placement":{"origin":[0,0,0],"rotation_deg":0}},
            {"id":guid(5),"ifc_class":PART,"tag":"PANEL-A","select":{"kind":"part","name":"panel_a"}},
            {"id":guid(6),"ifc_class":PART,"select":{"kind":"part","name":"panel_b"}}
        ],
        "relationships":[
            {"kind":"aggregates","id":guid(10),"relating_id":guid(1),"related_ids":[guid(2)]},
            {"kind":"aggregates","id":guid(11),"relating_id":guid(2),"related_ids":[guid(3)]},
            {"kind":"contains","id":guid(12),"relating_id":guid(3),"related_ids":[guid(4)]},
            {"kind":"aggregates","id":guid(13),"relating_id":guid(4),"related_ids":[guid(5),guid(6)]}
        ],
        "types":[{"id":guid(20),"name":"Synthetic part family","tag":"PREFAB-X",
            "ifc_class":TYPE,"predefined_type":"PRECASTPANEL",
            "occurrence_ids":[guid(5),guid(6)],"relationship_id":guid(21)}]
    })
}

fn write(data: &Value, source: &str) -> Result<String, String> {
    let script = format!("{source}# sculta-ifc:begin v1\n# {data}\n# sculta-ifc:end\n");
    let input = parse_model_data(&script).map_err(|e| e.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &script).map_err(|e| e.to_string())?;
    export_scene_ifc_with_data(&scene, &input, "parts.ifc")
        .map(|wire| String::from_utf8(wire).unwrap())
        .map_err(|e| e.to_string())
}

fn anchored<'a>(wire: &'a str, class: &str, n: u32) -> (&'a str, &'a str) {
    let p = format!("={class}('{}',", guid(n));
    let mut rows = wire.lines().filter(|line| line.contains(&p));
    let line = rows.next().unwrap_or_else(|| panic!("missing {p}"));
    assert!(rows.next().is_none());
    (line.split_once('=').unwrap().0, line)
}

fn raw_link(rel: u32, class_ref: &str, objects: &[u32]) -> Value {
    json!({"entity":"IfcRelDefinesByType","fields":{
        "GlobalId":guid(rel),
        "RelatedObjects":objects.iter().map(|n| json!({"ref":guid(*n)})).collect::<Vec<_>>(),
        "RelatingType":{"ref":class_ref}
    }})
}

fn raw_type(class: &str, value: &str) -> Value {
    json!({"entity":class,"key":"synthetic-part-type","fields":{
        "GlobalId":guid(20),"Name":"Synthetic part family","Tag":"PREFAB-X","PredefinedType":value
    }})
}

fn detach(row: &mut Value) {
    let map = row.as_object_mut().unwrap();
    map.remove("occurrence_ids");
    map.remove("relationship_id");
}

fn select_type_route(input: &mut Value, route: &str, label: &str) {
    if route == "mixed-raw-type" {
        input["types"] = json!([]);
        input["ifc_records"] = json!([
            raw_type(TYPE, label),
            raw_link(21, "synthetic-part-type", &[5, 6])
        ]);
    } else if route == "mixed-native-type" {
        detach(&mut input["types"][0]);
        input["types"][0]["predefined_type"] = json!(label);
        input["ifc_records"] = json!([raw_link(21, &guid(20), &[5, 6])]);
    } else {
        input["types"][0]["predefined_type"] = json!(label);
    }
}

fn rejects(meta: &Value, markers: &[&str]) {
    let reason = write(meta, SCRIPT).unwrap_err();
    assert!(
        markers.iter().all(|m| reason.contains(m)),
        "{markers:?}: {reason}"
    );
}

#[test]
fn keeps_explicit_undefined_type_and_occurrence_classifications_separate() {
    for route in ["native", "mixed-raw-type", "mixed-native-type"] {
        let mut m = authored();
        select_type_route(&mut m, route, "NOTDEFINED");
        m["objects"][3]["predefined_type"] = json!("PRECASTPANEL");
        m["objects"][4]["predefined_type"] = json!("USERDEFINED");
        m["objects"][4]["object_type"] = json!(OBJECT_LABEL);
        let wire = write(&m, SCRIPT).unwrap();
        let (a, ar) = anchored(&wire, "IFCBUILDINGELEMENTPART", 5);
        let (b, br) = anchored(&wire, "IFCBUILDINGELEMENTPART", 6);
        let (typ, tr) = anchored(&wire, "IFCBUILDINGELEMENTPARTTYPE", 20);
        let (wall, _) = anchored(&wire, "IFCWALL", 4);
        assert!(ar.ends_with(",'PANEL-A',.PRECASTPANEL.);"), "{route}: {ar}");
        assert!(br.contains("'Author specified panel'") && br.ends_with(",.USERDEFINED.);"));
        assert!(
            tr.ends_with(",'PREFAB-X',$,.NOTDEFINED.);"),
            "{route}: {tr}"
        );
        assert!(anchored(&wire, "IFCRELDEFINESBYTYPE", 21)
            .1
            .ends_with(&format!(",({a},{b}),{typ});")));
        assert!(anchored(&wire, "IFCRELAGGREGATES", 13)
            .1
            .ends_with(&format!(",{wall},({a},{b}));")));
        assert_eq!(wire.matches("=IFCPRODUCTDEFINITIONSHAPE(").count(), 2);
    }
}

#[test]
fn accepts_authored_type_enum_including_type_custom_label() {
    for label in [
        "APRON",
        "ARMOURUNIT",
        "INSULATION",
        "PRECASTPANEL",
        "SAFETYCAGE",
        "USERDEFINED",
        "NOTDEFINED",
    ] {
        let mut m = authored();
        m["objects"][3]["predefined_type"] = Value::Null;
        m["types"][0]["predefined_type"] = json!(label);
        if label == "USERDEFINED" {
            m["types"][0]["element_type"] = json!(LABEL);
        }
        let wire = write(&m, SCRIPT).unwrap();
        assert!(anchored(&wire, "IFCBUILDINGELEMENTPART", 5)
            .1
            .ends_with(",'PANEL-A',$);"));
        let tr = anchored(&wire, "IFCBUILDINGELEMENTPARTTYPE", 20).1;
        assert!(tr.ends_with(&format!(",.{label}.);")));
        assert_eq!(
            tr.split(',').nth(8),
            Some(if label == "USERDEFINED" {
                "'Author selected panel family'"
            } else {
                "$"
            })
        );
    }
}

#[test]
fn no_invented_type_and_no_conflicting_classification_on_native_parts() {
    for assigned in [false, true] {
        let mut m = authored();
        if !assigned {
            detach(&mut m["types"][0]);
        }
        m["types"][0]
            .as_object_mut()
            .unwrap()
            .remove("predefined_type");
        rejects(
            &m,
            &[
                "types[0].predefined_type",
                "required for IfcBuildingElementPartType",
            ],
        );
        m["types"][0]["predefined_type"] = Value::Null;
        rejects(
            &m,
            &[
                "types[0].predefined_type",
                "required for IfcBuildingElementPartType",
            ],
        );
    }
    for route in ["native", "mixed-raw-type", "mixed-native-type"] {
        let mut m = authored();
        select_type_route(&mut m, route, "PRECASTPANEL");
        for occurrence in ["PRECASTPANEL", "INSULATION", "NOTDEFINED"] {
            m["objects"][3]["predefined_type"] = json!(occurrence);
            rejects(
                &m,
                &[
                    "occurrence predefined_type",
                    "explicit NOTDEFINED",
                    "4.1.6.1",
                ],
            );
        }
    }
}

#[test]
fn correct_mixed_type_identity_and_single_assignment_are_checked() {
    let mut m = authored();
    m["types"] = json!([]);
    m["ifc_records"] = json!([
        raw_type("IfcMemberType", "RAFTER"),
        raw_link(21, "synthetic-part-type", &[5, 6])
    ]);
    rejects(
        &m,
        &[
            "fields.RelatingType",
            "IfcBuildingElementPartType",
            "IfcMemberType",
        ],
    );
    let mut m = authored();
    m["ifc_records"] = json!([raw_link(22, &guid(20), &[5])]);
    rejects(
        &m,
        &["fields.RelatedObjects[0]", "IsTypedBy allows at most one"],
    );
}

#[test]
fn untyped_occurrence_and_userdefined_requirements_stay_independent() {
    let mut m = authored();
    m["types"][0]["predefined_type"] = json!("USERDEFINED");
    rejects(&m, &["USERDEFINED", "element_type"]);
    m["types"] = json!([]);
    m["objects"][3]["predefined_type"] = json!("USERDEFINED");
    rejects(&m, &["IfcBuildingElementPart: PredefinedType USERDEFINED requires ObjectType"]);
    m["objects"][3]["object_type"] = json!(OBJECT_LABEL);
    let wire = write(&m, SCRIPT).unwrap();
    assert!(anchored(&wire, "IFCBUILDINGELEMENTPART", 5)
        .1
        .ends_with(",.USERDEFINED.);"));
    assert!(anchored(&wire, "IFCBUILDINGELEMENTPART", 6)
        .1
        .ends_with(",$);"));
    assert!(!wire.contains("=IFCBUILDINGELEMENTPARTTYPE("));
}

#[test]
fn raw_only_authoring_keeps_its_existing_scope() {
    let m = json!({"ifc_records":[
        {"entity":PART,"key":"raw-part","fields":{"GlobalId":guid(5),"Name":"Standalone raw fixture","PredefinedType":"INSULATION"}},
        raw_type(TYPE,"PRECASTPANEL"),
        {"entity":"IfcRelDefinesByType","fields":{"GlobalId":guid(21),"RelatedObjects":[{"ref":"raw-part"}],"RelatingType":{"ref":"synthetic-part-type"}}}
    ]});
    let wire = write(&m, "units(\"m\")\n").unwrap();
    assert!(anchored(&wire, "IFCBUILDINGELEMENTPART", 5)
        .1
        .ends_with(",.INSULATION.);"));
    assert!(anchored(&wire, "IFCBUILDINGELEMENTPARTTYPE", 20)
        .1
        .ends_with(",.PRECASTPANEL.);"));
}
