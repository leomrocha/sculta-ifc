use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const WINDOW: &str = "0U00000000000000000001";
const UNTYPED: &str = "0U00000000000000000002";
const TYPE: &str = "0U00000000000000000011";
const LINK: &str = "0U00000000000000000012";
const DUPLICATE_LINK: &str = "0U00000000000000000013";
const CUSTOM: &str = "Author's pane A";
const MODEL: &str =
    "units(\"mm\")\nskylight=box(875,750,63,z0=0)\nwindow=box(1050,80,800,z0=0)|move(3200,0,0)";

fn model() -> Value {
    json!({
        "objects": [
            {"id":WINDOW,"ifc_class":"IfcWindow","name":"Roof skylight",
             "select":{"kind":"part","name":"skylight"},"overall_height":875,"overall_width":750},
            {"id":UNTYPED,"ifc_class":"IfcWindow","name":"Wall window",
             "select":{"kind":"part","name":"window"},"predefined_type":"WINDOW",
             "window_partitioning_type":"DOUBLE_PANEL_VERTICAL"}
        ],
        "types": [{"id":TYPE,"ifc_class":"IfcWindowType","name":"Authored roof skylight type",
                   "predefined_type":"SKYLIGHT","operation_type":"SINGLE_PANEL",
                   "occurrence_ids":[WINDOW],"relationship_id":LINK}]
    })
}

fn raw_type(kind: &str) -> Value {
    let fields = if kind == "IfcWindowType" {
        json!({"GlobalId":TYPE,"Name":"Authored roof skylight type",
               "PredefinedType":"SKYLIGHT","PartitioningType":"SINGLE_PANEL"})
    } else {
        assert_eq!(kind, "IfcDoorType");
        json!({"GlobalId":TYPE,"Name":"Different authored type",
               "PredefinedType":"DOOR","OperationType":"SINGLE_SWING_LEFT"})
    };
    json!({"key":"authored-type","entity":kind,"fields":fields})
}

fn raw_link(id: &str, window: &str, ty: &str) -> Value {
    json!({"entity":"IfcRelDefinesByType","fields":{"GlobalId":id,
           "RelatingType":{"ref":ty},"RelatedObjects":[{"ref":window}]}})
}

fn bind_with_raw(data: &mut Value, kind: &str) {
    data["types"] = json!([]);
    data["ifc_records"] = json!([raw_type(kind), raw_link(LINK, WINDOW, "authored-type")]);
}

fn export(data: Value, script: &str) -> Result<String, String> {
    let source = format!("{script}\n# sculta-ifc:begin v1\n# {data}\n# sculta-ifc:end\n");
    let meta = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &meta, "window-type-ownership.ifc")
        .map(|bytes| String::from_utf8(bytes).expect("IFC writer UTF-8 output"))
        .map_err(|why| why.to_string())
}

fn row<'a>(wire: &'a str, kind: &str, id: &str) -> (&'a str, &'a str) {
    let marker = format!("={kind}('{id}',");
    let mut hits = wire.lines().filter_map(|line| line.split_once(&marker));
    let found = hits.next().expect("authored IFC row");
    assert!(hits.next().is_none(), "repeat {id}");
    found
}

#[test]
fn native_and_mixed_bindings_keep_the_exact_authored_window_type_and_occurrence_body() {
    for route in ["native", "raw-type", "raw-link-to-native-type"] {
        let mut input = model();
        input["objects"][0]["predefined_type"] = Value::Null;
        input["objects"][0]["window_partitioning_type"] = Value::Null;
        input["objects"][0]["user_defined_partitioning_type"] = Value::Null;
        if route == "raw-type" {
            bind_with_raw(&mut input, "IfcWindowType");
        } else if route == "raw-link-to-native-type" {
            input["types"][0]["occurrence_ids"] = json!([]);
            input["types"][0]
                .as_object_mut()
                .unwrap()
                .remove("relationship_id");
            input["ifc_records"] = json!([raw_link(LINK, WINDOW, TYPE)]);
        }
        let wire = export(input, MODEL).expect("matching authored window type");
        let (window, fields) = row(&wire, "IFCWINDOW", WINDOW);
        let (ty, type_fields) = row(&wire, "IFCWINDOWTYPE", TYPE);
        assert!(fields.ends_with(",875.0,750.0,$,$,$);"), "{fields}");
        assert!(
            type_fields.ends_with(",.SKYLIGHT.,.SINGLE_PANEL.,$,$);"),
            "{type_fields}"
        );
        assert!(row(&wire, "IFCRELDEFINESBYTYPE", LINK)
            .1
            .ends_with(&format!(",({window}),{ty});")));
        let untyped = row(&wire, "IFCWINDOW", UNTYPED).1;
        assert!(
            untyped.ends_with(",.WINDOW.,.DOUBLE_PANEL_VERTICAL.,$);"),
            "{untyped}"
        );
        assert_eq!(wire.matches("=IFCRELDEFINESBYTYPE(").count(), 1);
        assert_eq!(wire.matches("=IFCPRODUCTDEFINITIONSHAPE(").count(), 2);
    }
}

#[test]
fn untyped_native_window_preserves_optional_occurrence_data_and_custom_labels() {
    for state in [
        "omitted",
        "null",
        "custom-without-label",
        "custom-with-label",
    ] {
        let mut input = model();
        input["types"] = json!([]);
        let occurrence = &mut input["objects"][0];
        let expected = match state {
            "null" => {
                for field in [
                    "predefined_type",
                    "window_partitioning_type",
                    "user_defined_partitioning_type",
                ] {
                    occurrence[field] = Value::Null;
                }
                ",875.0,750.0,$,$,$);"
            }
            "custom-without-label" | "custom-with-label" => {
                occurrence["predefined_type"] = json!("USERDEFINED");
                occurrence["object_type"] = json!("Authored custom window");
                occurrence["window_partitioning_type"] = json!("USERDEFINED");
                if state == "custom-with-label" {
                    occurrence["user_defined_partitioning_type"] = json!(CUSTOM);
                    ",875.0,750.0,.USERDEFINED.,.USERDEFINED.,'Author''s pane A');"
                } else {
                    ",875.0,750.0,.USERDEFINED.,.USERDEFINED.,$);"
                }
            }
            _ => ",875.0,750.0,$,$,$);",
        };
        let wire = export(input, MODEL).expect("untyped native window");
        let fields = row(&wire, "IFCWINDOW", WINDOW).1;
        assert!(fields.ends_with(expected), "{state}: {fields}");
        if state.starts_with("custom") {
            assert!(fields.contains("'Authored custom window'"), "{fields}");
        }
        assert!(!wire.contains("=IFCRELDEFINESBYTYPE("));
        assert!(!wire.contains("=IFCWINDOWTYPE("));
    }
}

#[test]
fn equal_different_and_userdefined_occurrence_fields_cannot_coown_a_native_window() {
    for raw in [false, true] {
        for (field, explicit) in [
            ("predefined_type", "SKYLIGHT"),
            ("predefined_type", "WINDOW"),
            ("window_partitioning_type", "SINGLE_PANEL"),
            ("window_partitioning_type", "DOUBLE_PANEL_VERTICAL"),
            ("window_partitioning_type", "USERDEFINED"),
        ] {
            let mut input = model();
            if raw {
                bind_with_raw(&mut input, "IfcWindowType");
            }
            input["objects"][0][field] = json!(explicit);
            if explicit == "USERDEFINED" {
                input["objects"][0]["user_defined_partitioning_type"] = json!(CUSTOM);
            }
            let error =
                export(input, MODEL).expect_err("type-owned occurrence fields must stay unset");
            assert!(
                error.contains("6.1.3.44.L") && error.contains(WINDOW),
                "{error}"
            );
            assert!(error.contains(field), "{field}: {error}");
        }
    }
}

#[test]
fn each_window_type_enum_is_required_while_explicit_notdefined_is_valid() {
    for bound in [false, true] {
        for field in ["predefined_type", "operation_type"] {
            for null in [false, true] {
                let mut input = model();
                let ty = input["types"][0].as_object_mut().unwrap();
                if !bound {
                    ty.insert("occurrence_ids".into(), json!([]));
                    ty.remove("relationship_id");
                }
                if null {
                    ty.insert(field.into(), Value::Null);
                } else {
                    ty.remove(field);
                }
                let error = export(input, MODEL).expect_err("mandatory enum must not be generated");
                assert!(
                    error.contains(field) && error.contains("required"),
                    "{error}"
                );
            }
        }
    }
    let mut input = model();
    input["types"][0]["predefined_type"] = json!("NOTDEFINED");
    input["types"][0]["operation_type"] = json!("NOTDEFINED");
    let wire = export(input, MODEL).expect("explicit IFC enum, not absent");
    let fields = row(&wire, "IFCWINDOWTYPE", TYPE).1;
    assert!(
        fields.ends_with(",.NOTDEFINED.,.NOTDEFINED.,$,$);"),
        "{fields}"
    );
}

#[test]
fn window_type_partition_label_is_optional_and_precedence_is_independent() {
    for (precedence, wire_precedence) in [(None, "$"), (Some(true), ".T."), (Some(false), ".F.")] {
        for (custom, wire_label) in [(None, "$"), (Some(CUSTOM), "'Author''s pane A'")] {
            let mut input = model();
            input["types"][0]["operation_type"] = json!("USERDEFINED");
            if let Some(label) = custom {
                input["types"][0]["user_defined_operation_type"] = json!(label);
            }
            if let Some(value) = precedence {
                input["types"][0]["parameter_takes_precedence"] = json!(value);
            }
            let wire = export(input, MODEL).expect("optional partition label and precedence");
            let fields = row(&wire, "IFCWINDOWTYPE", TYPE).1;
            assert!(
                fields.ends_with(&format!(
                    ",.SKYLIGHT.,.USERDEFINED.,{wire_precedence},{wire_label});"
                )),
                "{fields}"
            );
            assert!(row(&wire, "IFCWINDOW", WINDOW)
                .1
                .ends_with(",875.0,750.0,$,$,$);"));
        }
    }
    let mut wrong_label = model();
    wrong_label["types"][0]["user_defined_operation_type"] = json!(CUSTOM);
    let error = export(wrong_label, MODEL).expect_err("label is only for a custom partition");
    assert!(
        error.contains("operation_type") && error.contains("USERDEFINED"),
        "{error}"
    );

    let mut missing_element_type = model();
    missing_element_type["types"][0]["predefined_type"] = json!("USERDEFINED");
    let error = export(missing_element_type, MODEL)
        .expect_err("USERDEFINED class needs its own ElementType");
    assert!(
        error.contains("element_type") && error.contains("USERDEFINED"),
        "{error}"
    );
}

#[test]
fn native_window_rejects_wrong_or_repeated_raw_type_bindings_without_touching_pure_raw() {
    let mut wrong = model();
    bind_with_raw(&mut wrong, "IfcDoorType");
    let error = export(wrong, MODEL).expect_err("a door type is not a window type");
    assert!(
        error.contains("RelatingType") && error.contains("IfcWindowType"),
        "{error}"
    );

    let mut repeated = model();
    repeated["ifc_records"] = json!([raw_link(DUPLICATE_LINK, WINDOW, TYPE)]);
    let error = export(repeated, MODEL).expect_err("a second binding to the same native window");
    assert!(
        error.contains("RelatedObjects") && error.contains("IsTypedBy"),
        "{error}"
    );

    let pure_raw = json!({"ifc_records":[
        {"entity":"IfcWindow","key":WINDOW,"fields":{"GlobalId":WINDOW,"Name":"Raw skylight",
         "PredefinedType":"SKYLIGHT","PartitioningType":"SINGLE_PANEL"}},
        raw_type("IfcWindowType"),
        raw_link(LINK,WINDOW,"authored-type")
    ]});
    let wire = export(pure_raw, "units(\"mm\")").expect("unchanged generic raw route");
    let (window, fields) = row(&wire, "IFCWINDOW", WINDOW);
    let (ty, type_fields) = row(&wire, "IFCWINDOWTYPE", TYPE);
    assert!(
        fields.ends_with(",.SKYLIGHT.,.SINGLE_PANEL.,$);"),
        "{fields}"
    );
    assert!(
        type_fields.ends_with(",.SKYLIGHT.,.SINGLE_PANEL.,$,$);"),
        "{type_fields}"
    );
    assert!(row(&wire, "IFCRELDEFINESBYTYPE", LINK)
        .1
        .ends_with(&format!(",({window}),{ty});")));
}

fn window_type_tag<'a>(wire: &'a str, type_id: &str) -> &'a str {
    row(wire, "IFCWINDOWTYPE", type_id)
        .1
        .split(',')
        .nth(6)
        .unwrap()
}

#[test]
fn authored_type_tag_matches_raw_window_type_and_stays_separate_from_instances() {
    let mut native = model();
    native["objects"][0]["tag"] = json!("INST-007");
    native["types"][0]["tag"] = json!("Série d'été\\🏠");
    let mut raw = native.clone();
    bind_with_raw(&mut raw, "IfcWindowType");
    raw["ifc_records"][0]["fields"]["Tag"] = json!("Série d'été\\🏠");
    let expected = concat!(
        r"'S\X2\00E9\X0\rie d''\X2\00E9\X0\t\X2\00E9\X0\",
        r"\\",
        r"\X4\0001F3E0\X0\'",
    );
    for input in [native, raw] {
        let out = export(input, MODEL).unwrap();
        assert_eq!(window_type_tag(&out, TYPE), expected);
        let (window, fields) = row(&out, "IFCWINDOW", WINDOW);
        let (ty, fields_type) = row(&out, "IFCWINDOWTYPE", TYPE);
        assert_eq!(fields.split(',').nth(6), Some("'INST-007'"));
        assert_eq!(
            row(&out, "IFCWINDOW", UNTYPED).1.split(',').nth(6),
            Some("$")
        );
        assert!(fields_type.ends_with(",.SKYLIGHT.,.SINGLE_PANEL.,$,$);"));
        assert!(row(&out, "IFCRELDEFINESBYTYPE", LINK)
            .1
            .ends_with(&format!(",({window}),{ty});")));
    }
}

#[test]
fn type_tags_preserve_omission_empty_whitespace_and_do_not_coalesce_types() {
    let mut input = model();
    let omitted = export(input.clone(), MODEL).unwrap();
    assert_eq!(window_type_tag(&omitted, TYPE), "$");
    for (tag, want) in [(Value::Null, "$"), (json!(""), "''"), (json!("  "), "'  '")] {
        input["types"][0]["tag"] = tag;
        let out = export(input.clone(), MODEL).unwrap();
        assert_eq!(window_type_tag(&out, TYPE), want);
    }
    const OTHER: &str = "0U00000000000000000014";
    input["types"][0]["tag"] = json!("FAMILY-01");
    input["types"].as_array_mut().unwrap().push(json!({
        "id":OTHER,"ifc_class":"IfcWindowType","name":"Unassigned distinct type",
        "predefined_type":"SKYLIGHT","operation_type":"SINGLE_PANEL","tag":"FAMILY-01"
    }));
    let out = export(input, MODEL).unwrap();
    assert_eq!(window_type_tag(&out, TYPE), "'FAMILY-01'");
    assert_eq!(window_type_tag(&out, OTHER), "'FAMILY-01'");
    assert_eq!(out.matches("=IFCRELDEFINESBYTYPE(").count(), 1);
}

#[test]
fn type_tag_uses_ifclabel_character_limit_and_rejects_the_wrong_json_kind() {
    let mut input = model();
    input["types"][0]["tag"] = json!("é".repeat(255));
    let out = export(input.clone(), MODEL).unwrap();
    assert_eq!(
        window_type_tag(&out, TYPE).matches(r"\X2\00E9\X0\").count(),
        255
    );
    input["types"][0]["tag"] = json!("é".repeat(256));
    let why = export(input.clone(), MODEL).unwrap_err();
    assert!(
        why.contains("types[0].tag") && why.contains("IfcLabel allows at most 255 characters"),
        "{why}"
    );
    input["types"][0]["tag"] = json!(17);
    let why = export(input, MODEL).unwrap_err();
    assert!(
        why.contains("invalid type") && why.contains("expected a string"),
        "{why}"
    );
}
