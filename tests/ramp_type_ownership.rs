use sculta_core::Scene;
use sculta_ifc::{
    export_scene_ifc_with_data,
    model_data::{model_data_schema, parse_model_data},
};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const RAMP: &str = "0R00000000000000000201";
const UNASSIGNED_RAMP: &str = "0R00000000000000000202";
const TYPE: &str = "0R00000000000000000203";
const LINK: &str = "0R00000000000000000204";
const OTHER_LINK: &str = "0R00000000000000000205";
const SCENE: &str = "units(\"m\")\n\
ramp=box(3,1,.125,z0=0)|move(1.5,0,0)|rot(0,-10,0)|move(0,2,.25)\n\
other=box(2,.75,.125,z0=0)|move(1,0,0)|rot(0,-10,0)|move(5,8,.25)\n";

fn model() -> Value {
    json!({
        "objects":[
            {"id":RAMP,"ifc_class":"IfcRamp","select":{"kind":"part","name":"ramp"},"tag":"RUN-A"},
            {"id":UNASSIGNED_RAMP,"ifc_class":"IfcRamp","select":{"kind":"part","name":"other"},
             "tag":"RUN-B","predefined_type":"STRAIGHT_RUN_RAMP"}
        ],
        "types":[{"id":TYPE,"ifc_class":"IfcRampType","name":"Authored ramp type",
                  "predefined_type":"STRAIGHT_RUN_RAMP","occurrence_ids":[RAMP],"relationship_id":LINK}]
    })
}

fn reference(id: &str, type_alias: &str) -> Value {
    json!({"entity":"IfcRelDefinesByType","fields":{
        "GlobalId":id,"RelatedObjects":[{"ref":RAMP}],"RelatingType":{"ref":type_alias}
    }})
}

fn use_raw(data: &mut Value, correct_class: bool) {
    data["types"] = json!([]);
    let (class, value) = if correct_class {
        ("IfcRampType", "STRAIGHT_RUN_RAMP")
    } else {
        ("IfcRailingType", "HANDRAIL")
    };
    data["ifc_records"] = json!([
        {"entity":class,"key":"ramp-type","fields":{"GlobalId":TYPE,"Name":"Authored ramp type","PredefinedType":value}},
        reference(LINK,"ramp-type")
    ]);
}

fn export(meta: &Value) -> Result<String, String> {
    let source = format!("{SCENE}# sculta-ifc:begin v1\n# {meta}\n# sculta-ifc:end\n");
    let input = parse_model_data(&source).map_err(|e| e.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|e| e.to_string())?;
    export_scene_ifc_with_data(&scene, &input, "ramp-ownership.ifc")
        .map(|o| String::from_utf8(o).unwrap())
        .map_err(|e| e.to_string())
}

fn rooted<'a>(wire: &'a str, cls: &str, guid: &str) -> (&'a str, &'a str) {
    let needle = format!("={cls}('{guid}',");
    let mut rows = wire.lines().filter(|l| l.contains(&needle));
    let row = rows.next().unwrap_or_else(|| panic!("missing {needle}"));
    assert!(rows.next().is_none(), "duplicate {needle}");
    (row.split_once('=').unwrap().0, row)
}

#[test]
fn authored_ramp_type_uses_exact_ownership_with_native_or_schema_records() {
    for path in ["native", "raw-type", "raw-link-to-native-type"] {
        let mut input = model();
        input["objects"][0]["predefined_type"] = Value::Null;
        if path == "raw-type" {
            use_raw(&mut input, true);
        } else if path == "raw-link-to-native-type" {
            let row = input["types"][0].as_object_mut().unwrap();
            row.remove("relationship_id");
            row.remove("occurrence_ids");
            input["ifc_records"] = json!([reference(LINK, TYPE)]);
        }
        let wire = export(&input).unwrap();
        let (member, occ) = rooted(&wire, "IFCRAMP", RAMP);
        let (t, ty) = rooted(&wire, "IFCRAMPTYPE", TYPE);
        assert!(occ.ends_with(",'RUN-A',$);"), "{path}: {occ}");
        assert!(ty.ends_with(",.STRAIGHT_RUN_RAMP.);"), "{path}: {ty}");
        assert!(rooted(&wire, "IFCRAMP", UNASSIGNED_RAMP)
            .1
            .ends_with(",'RUN-B',.STRAIGHT_RUN_RAMP.);"));
        assert!(rooted(&wire, "IFCRELDEFINESBYTYPE", LINK)
            .1
            .ends_with(&format!(",({member}),{t});")));
        assert_eq!(wire.matches("=IFCPRODUCTDEFINITIONSHAPE(").count(), 2);
    }
}

#[test]
fn untyped_ramps_and_explicit_ramp_type_enums_remain_authored() {
    let mut input = model();
    input["types"] = json!([]);
    let opt = export(&input).unwrap();
    assert!(rooted(&opt, "IFCRAMP", RAMP).1.ends_with(",'RUN-A',$);"));
    input["objects"][0]["predefined_type"] = json!("USERDEFINED");
    input["objects"][0]["object_type"] = json!("Authored surface form");
    let custom = export(&input).unwrap();
    assert!(rooted(&custom, "IFCRAMP", RAMP)
        .1
        .ends_with(",'RUN-A',.USERDEFINED.);"));
    assert!(!custom.contains("=IFCRAMPTYPE("));
    let schema: Value = serde_json::from_str(model_data_schema()).unwrap();
    let actual = schema["$defs"]["rampTypeLabel"]["enum"].as_array().unwrap();
    let enums = [
        "HALF_TURN_RAMP",
        "QUARTER_TURN_RAMP",
        "SPIRAL_RAMP",
        "STRAIGHT_RUN_RAMP",
        "TWO_QUARTER_TURN_RAMP",
        "TWO_STRAIGHT_RUN_RAMP",
        "USERDEFINED",
        "NOTDEFINED",
    ];
    assert_eq!(*actual, json!(enums).as_array().unwrap().to_vec());
    for value in enums {
        let mut input = model();
        input["types"][0]["predefined_type"] = json!(value);
        if value == "USERDEFINED" {
            input["types"][0]["element_type"] = json!("Authored ramp family");
        }
        let wire = export(&input).unwrap();
        assert!(rooted(&wire, "IFCRAMPTYPE", TYPE)
            .1
            .ends_with(&format!(",.{value}.);")));
        assert!(rooted(&wire, "IFCRAMP", RAMP).1.ends_with(",'RUN-A',$);"));
    }
}

#[test]
fn scoped_conflicts_and_unsupported_types_have_exact_diagnostics() {
    for raw in [false, true] {
        for label in ["STRAIGHT_RUN_RAMP", "HALF_TURN_RAMP", "NOTDEFINED"] {
            let mut input = model();
            if raw {
                use_raw(&mut input, true);
            }
            input["objects"][0]["predefined_type"] = json!(label);
            let e = export(&input).unwrap_err();
            assert!(
                e.contains("occurrence predefined_type") && e.contains("6.1.3.24.E"),
                "{e}"
            );
        }
    }
    let mut input = model();
    input["types"][0]
        .as_object_mut()
        .unwrap()
        .remove("predefined_type");
    assert!(export(&input)
        .unwrap_err()
        .contains("required for IfcRampType"));
    input["types"][0]["predefined_type"] = Value::Null;
    assert!(export(&input)
        .unwrap_err()
        .contains("required for IfcRampType"));
    input["types"][0]
        .as_object_mut()
        .unwrap()
        .remove("occurrence_ids");
    input["types"][0]
        .as_object_mut()
        .unwrap()
        .remove("relationship_id");
    assert!(export(&input)
        .unwrap_err()
        .contains("required for IfcRampType"));

    let mut wrong = model();
    use_raw(&mut wrong, false);
    let e = export(&wrong).unwrap_err();
    assert!(
        e.contains("fields.RelatingType")
            && e.contains("IfcRampType")
            && e.contains("IfcRailingType"),
        "{e}"
    );

    let mut dup = model();
    dup["ifc_records"] = json!([reference(OTHER_LINK, TYPE)]);
    let e = export(&dup).unwrap_err();
    assert!(
        e.contains("fields.RelatedObjects[0]") && e.contains("IsTypedBy allows at most one"),
        "{e}"
    );
}

#[test]
fn pure_schema_record_route_keeps_authored_enum_slots() {
    let input = json!({"ifc_records":[
        {"entity":"IfcRamp","key":"raw-ramp","fields":{"GlobalId":RAMP,"Name":"Authored raw ramp","PredefinedType":"STRAIGHT_RUN_RAMP"}},
        {"entity":"IfcRampType","key":"raw-type","fields":{"GlobalId":TYPE,"Name":"Authored raw family","PredefinedType":"STRAIGHT_RUN_RAMP"}},
        {"entity":"IfcRelDefinesByType","fields":{"GlobalId":LINK,"RelatedObjects":[{"ref":"raw-ramp"}],"RelatingType":{"ref":"raw-type"}}}
    ]});
    let wire = export(&input).unwrap();
    assert!(rooted(&wire, "IFCRAMP", RAMP)
        .1
        .ends_with(",.STRAIGHT_RUN_RAMP.);"));
    assert!(rooted(&wire, "IFCRAMPTYPE", TYPE)
        .1
        .ends_with(",.STRAIGHT_RUN_RAMP.);"));
}
