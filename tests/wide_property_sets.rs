use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};

const MODEL: &str = include_str!("fixtures/wide_properties/authored-sets.sculta");

fn export(src: &str) -> Result<String, String> {
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, src).map_err(|why| why.to_string())?;
    let data = parse_model_data(src).map_err(|why| why.to_string())?;
    let bytes = export_scene_ifc_with_data(&scene, &data, "authored-sets.ifc")
        .map_err(|why| why.to_string())?;
    String::from_utf8(bytes).map_err(|why| why.to_string())
}

#[test]
fn emits_real_ifc_property_records_with_order_units_and_typed_attachment() {
    let text = export(MODEL).unwrap();
    for token in [
        "IFCPROPERTYSET('0000000000000000000100',$,'Pset_SlabCommon','An authored set',(",
        "IFCRELDEFINESBYPROPERTIES('0000000000000000000101'",
        "IFCPROPERTYSINGLEVALUE('IsExternal',$,IFCBOOLEAN(.F.),$)",
        "IFCPROPERTYSINGLEVALUE('Reviewed',$,IFCLOGICAL(.U.),$)",
        "IFCPROPERTYSINGLEVALUE('Count',$,IFCCOUNTMEASURE(7),$)",
        "IFCPROPERTYSINGLEVALUE('Batch',$,IFCINTEGER(-9),$)",
        "IFCPROPERTYLISTVALUE('NominalProfile',$,(IFCLENGTHMEASURE(8.0),IFCLENGTHMEASURE(24.0),IFCLENGTHMEASURE(12.0)),",
        "IFCPROPERTYBOUNDEDVALUE('PressureRange',$,IFCPRESSUREMEASURE(30.0),IFCPRESSUREMEASURE(15.0),",
        "IFCPROPERTYENUMERATION('InspectionChoice',(IFCLABEL('PASS'),IFCLABEL('REVIEW'),IFCLABEL('N/A')),$)",
        "IFCPROPERTYENUMERATEDVALUE('Result',$,(IFCLABEL('PASS')),",
        "IFCCOMPLEXPROPERTY('Attachment',$,'ReviewGroup',(",
        "IFCMEASUREWITHUNIT(IFCENERGYMEASURE(3600000.0),",
        ".THERMODYNAMICTEMPERATUREUNIT.,$,.DEGREE_CELSIUS.",
        ".USERDEFINED.,'Thermal conductivity',$",
    ] {
        assert!(text.contains(token), "missing {token}");
    }
    assert_eq!(text.matches("=IFCPROPERTYENUMERATION(").count(), 1);
    let id_of = |needle: &str| {
        text.lines()
            .find(|record| record.contains(needle))
            .and_then(|record| record.split_once('='))
            .map(|pair| pair.0)
            .unwrap_or_else(|| panic!("missing {needle}"))
    };
    let mixed = id_of("IFCPROPERTYSET('0000000000000000000100'");
    let type_only = id_of("IFCPROPERTYSET('0000000000000000000300'");
    let type_object = text
        .lines()
        .find(|line| line.contains("=IFCSLABTYPE("))
        .unwrap();
    assert!(type_object.contains(&format!("({mixed},{type_only})")));
    assert!(!text
        .lines()
        .any(|line| line.contains("=IFCRELDEFINESBYPROPERTIES(")
            && line.ends_with(&format!(",{type_only});"))));
    assert!(!text.contains("=IFCMATERIAL("));
}

#[test]
fn rejects_empty_or_heterogeneous_lists_and_a_mismatched_unit() {
    for (old, new, diagnostic) in [
        ("{\"type\":\"length\",\"value\":24}", "{\"type\":\"area\",\"value\":24}", "NominalProfile"),
        ("\"unit\":\"kPa\"", "\"unit\":\"kg\"", "PressureRange"),
        ("[{\"type\":\"length\",\"value\":8},{\"type\":\"length\",\"value\":24},{\"type\":\"length\",\"value\":12}]", "[]", "IFC LIST cannot be empty"),
        ("\"type\":\"normalised_ratio\",\"value\":0.95", "\"type\":\"normalised_ratio\",\"value\":1.95", "IFCNORMALISEDRATIOMEASURE domain"),
    ] {
        let q = MODEL.replacen(old, new, 1);
        assert!(export(&q).unwrap_err().contains(diagnostic), "{diagnostic}");
    }
}

#[test]
fn rejects_unspecified_enumeration_value_and_conflicting_reuse() {
    let q = MODEL.replacen(
        "\"values\":[{\"type\":\"label\",\"value\":\"REVIEW\"}]",
        "\"values\":[{\"type\":\"label\",\"value\":\"BAD\"}]",
        1,
    );
    let error = export(&q).unwrap_err();
    assert!(
        error.contains("selected value is not an authored enumeration choice"),
        "{error}"
    );

    let p = MODEL.rfind("\"value\":\"N/A\"").unwrap();
    let mut q = MODEL.to_string();
    q.replace_range(p..p + "\"value\":\"N/A\"".len(), "\"value\":\"OTHER\"");
    let error = export(&q).unwrap_err();
    assert!(
        error.contains("conflicting enumeration definitions"),
        "{error}"
    );
}

#[test]
fn validates_type_names_across_property_and_quantity_assignments() {
    let q = MODEL.replacen(
        "#   \"property_sets\":[",
        "#   \"quantities\":[{\"name\":\"TypeOnlyNotes\",\"object_ids\":[\"0000000000000000000030\"],\"quantities\":[{\"name\":\"Slots\",\"kind\":\"count\",\"value\":2}]}],\n#   \"property_sets\":[",
        1,
    );
    let error = export(&q).unwrap_err();
    assert!(
        error.contains("repeats property set 'TypeOnlyNotes'"),
        "{error}"
    );
}

#[test]
fn extended_type_attributes_keep_units_and_reject_unknown_fields() {
    let input = MODEL
        .replace("IfcSlab", "IfcMechanicalFastener")
        .replace("\"predefined_type\":\"FLOOR\"", "\"predefined_type\":\"BOLT\",\"attributes\":{\"NominalDiameter\":0.5,\"NominalLength\":1.5}");
    let input = format!("units(\"ft\")\n{input}");
    let text = export(&input).unwrap();
    let record = text
        .lines()
        .find(|line| line.contains("=IFCMECHANICALFASTENERTYPE("))
        .unwrap();
    assert!(
        record.ends_with(",.BOLT.,0.1524,0.45720000000000005);"),
        "{record}"
    );
    let rejected = input.replacen("\"NominalDiameter\":", "\"InventedField\":", 1);
    let error = export(&rejected).unwrap_err();
    assert!(error.contains("InventedField"), "{error}");
}

#[test]
fn reinforcement_bending_parameters_require_an_authored_shape_code() {
    for (class, predefined) in [
        ("IfcReinforcingBar", "MAIN"),
        ("IfcReinforcingMesh", "NOTDEFINED"),
    ] {
        let authored = MODEL
            .replace("IfcSlab", class)
            .replace("Pset_SlabCommon", "ReinforcementExample")
            .replace(
                "\"predefined_type\":\"FLOOR\"",
                &format!("\"predefined_type\":\"{predefined}\",\"attributes\":{{\"BendingParameters\":[{{\"length\":0.4}},{{\"angle\":1.5}}]}}"),
            );
        let diagnostic = format!("{class}Type.BendingShapeCodeProvided");
        for absent in [
            authored.clone(),
            authored.replacen(
                "\"attributes\":{",
                "\"attributes\":{\"BendingShapeCode\":null,",
                1,
            ),
        ] {
            let error = export(&absent).unwrap_err();
            assert!(error.contains("attributes.BendingShapeCode"), "{error}");
            assert!(error.contains(&diagnostic), "{error}");
        }
        let complete = authored.replacen(
            "\"attributes\":{",
            "\"attributes\":{\"BendingShapeCode\":\"S-11\",",
            1,
        );
        let text = export(&complete).unwrap();
        assert!(
            text.lines().any(|line| {
                line.contains(&format!("={}TYPE(", class.to_ascii_uppercase()))
                    && line.ends_with(",'S-11',(IFCLENGTHMEASURE(0.4),IFCPLANEANGLEMEASURE(1.5)));")
            }),
            "{class}"
        );
    }
}

#[test]
fn an_unassigned_reusable_type_does_not_invent_an_assignment() {
    for ids in ["", ",\"occurrence_ids\":[]"] {
        let input = MODEL.replacen(
            ",\"occurrence_ids\":[\"0000000000000000000010\",\"0000000000000000000020\"]",
            ids,
            1,
        );
        let text = export(&input).unwrap();
        assert!(text.contains("=IFCSLABTYPE('0000000000000000000030'"));
        assert_eq!(text.matches("=IFCSLAB(").count(), 2);
        assert!(!text.contains("=IFCRELDEFINESBYTYPE("));
    }
}
