use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};

const MIXED: &str = include_str!("fixtures/schema_records/native-and-graph.sculta");

fn export(src: &str) -> Result<String, String> {
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, src).map_err(|why| why.to_string())?;
    let data = parse_model_data(src).map_err(|why| why.to_string())?;
    let bytes = export_scene_ifc_with_data(&scene, &data, "native-and-graph.ifc")
        .map_err(|why| why.to_string())?;
    String::from_utf8(bytes).map_err(|why| why.to_string())
}

fn wrap(rows: &str) -> String {
    format!("plate = box(2, 1, 0.1)\n# sculta-ifc:begin v1\n# {{\"ifc_records\":{rows}}}\n# sculta-ifc:end\n")
}

fn line<'a>(text: &'a str, needle: &str) -> &'a str {
    text.lines()
        .find(|row| row.contains(needle))
        .unwrap_or_else(|| panic!("missing {needle}"))
}

fn id<'a>(text: &'a str, needle: &str) -> &'a str {
    line(text, needle)
        .split_once('=')
        .expect("fixture has a STEP assignment")
        .0
}

#[test]
fn emits_typed_forward_and_backward_graph_refs_to_native_scene() {
    let text = export(MIXED).expect("synthetic native and authored scene exports");
    let plate = id(&text, "=IFCSLAB('0000000000000000000010'");
    let project = id(&text, "=IFCPROJECT('0000000000000000000011'");
    let ty = id(&text, "=IFCSLABTYPE('0000000000000000000012'");
    let pset = id(&text, "=IFCPROPERTYSET('0000000000000000000020'");
    let label = id(&text, "=IFCPROPERTYSINGLEVALUE('Authored label'");
    let group = id(&text, "=IFCGROUP('0000000000000000000040'");
    assert!(text.contains(&format!(
        "=IFCPROPERTYSET('0000000000000000000020',$,'AuthorRecordProbe',$,({label}));"
    )));
    assert!(text
        .lines()
        .any(|row| row.contains("=IFCRELDEFINESBYPROPERTIES(")
            && row.ends_with(&format!(",({plate}),{pset});"))));
    assert!(line(&text, "=IFCRELASSIGNSTOGROUP(").ends_with(&format!(",({plate}),$,{group});")));
    assert!(text
        .lines()
        .any(|row| row.contains("=IFCRELDECLARES(")
            && row.ends_with(&format!(",{project},({group}));"))));
    assert!(text.contains("=IFCCARTESIANPOINT((3.0,2.0,1.0));"));
    assert!(text.contains("=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);"));
    assert!(text.contains("=IFCMEASUREWITHUNIT(IFCLENGTHMEASURE(12.5),"));
    assert!(line(&text, "=IFCRELDEFINESBYTYPE(").ends_with(&format!(",({plate}),{ty});")));
    assert_eq!(text.matches("=IFCPROJECT(").count(), 1);
    assert_eq!(text.matches("=IFCSLAB(").count(), 1);
}

#[test]
fn refuses_silent_replacement_or_missing_and_illegal_fields() {
    for (records, diagnostic) in [
        (
            r#"[{"entity":"IfcPoint","fields":{}}]"#,
            "abstract IFC entity",
        ),
        (r#"[{"entity":"IfcProject","fields":{}}]"#, "one IfcProject"),
        (
            r#"[{"entity":"ifccartesianpoint","fields":{"Coordinates":[1,2]}}]"#,
            "case-sensitive",
        ),
        (
            r#"[{"entity":"IfcCartesianPoint","fields":{}}]"#,
            "fields.Coordinates: required IFC attribute",
        ),
        (
            r#"[{"entity":"IfcCartesianPoint","fields":{"Coordinates":[1,2],"MadeUp":"value"}}]"#,
            "fields.MadeUp: not an explicit",
        ),
        (
            r#"[{"entity":"IfcSIUnit","fields":{"Dimensions":null,"UnitType":"LENGTHUNIT","Name":"METRE"}}]"#,
            "fields.Dimensions: omit the derived",
        ),
        (
            r#"[{"entity":"IfcGroup","fields":{"GlobalId":null}}]"#,
            "fields.GlobalId: required IFC attribute",
        ),
        (
            r#"[{"entity":"IfcGroup","fields":{"Name":"first","Name":"duplicate"}}]"#,
            "duplicate key",
        ),
        (
            r#"[{"key":" ","entity":"IfcGroup","fields":{"Name":"no alias"}}]"#,
            "expected a nonblank record key",
        ),
        (
            r#"[{"key":"dup","entity":"IfcGroup","fields":{"Name":"first"}},{"key":"dup","entity":"IfcGroup","fields":{"Name":"second"}}]"#,
            "duplicate record reference alias",
        ),
    ] {
        let why = export(&wrap(records)).unwrap_err();
        assert!(why.contains(diagnostic), "expected {diagnostic}: {why}");
    }
    let collision = MIXED.replacen("\"key\":\"point\"", "\"key\":\"0000000000000000000010\"", 1);
    let why = export(&collision).unwrap_err();
    assert!(why.contains("belongs to a native IFC record"), "{why}");
}

#[test]
fn rejects_dangling_and_wrong_subtype_references() {
    for bad in ["missing", "point"] {
        let source = MIXED.replacen(
            "\"RelatingGroup\":{\"ref\":\"0000000000000000000040\"}",
            &format!("\"RelatingGroup\":{{\"ref\":\"{bad}\"}}"),
            1,
        );
        let why = export(&source).unwrap_err();
        assert!(why.contains("RelatingGroup"), "{why}");
        assert!(
            why.contains(bad) || why.contains("IfcCartesianPoint"),
            "{why}"
        );
    }
}

#[test]
fn aliases_to_the_same_record_do_not_create_two_set_members() {
    let source = MIXED
        .replacen(
            "\"key\":\"0000000000000000000040\"",
            "\"key\":\"second-group-ref\"",
            1,
        )
        .replacen(
            "\"RelatedDefinitions\":[{\"ref\":\"0000000000000000000040\"}]",
            "\"RelatedDefinitions\":[{\"ref\":\"0000000000000000000040\"},{\"ref\":\"second-group-ref\"}]",
            1,
        );
    let why = export(&source).unwrap_err();
    assert!(why.contains("RelatedDefinitions"), "{why}");
    assert!(why.contains("duplicate") || why.contains("UNIQUE"), "{why}");
}
