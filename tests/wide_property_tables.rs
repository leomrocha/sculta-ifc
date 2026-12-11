use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FIXTURE: &str = include_str!("fixtures/wide_properties/authored-table.sculta");
const GEOMETRY: &str =
    "units(\"m\")\nslider = box(2, 1, 0.1)\nspare = box(1, 1, 0.1) | move(3, 0, 0)\n";
const OCCURRENCE: &str = "0000000000000000000010";
const PROPERTY_SET: &str = "0000000000000000000100";
const RELATIONSHIP: &str = "0000000000000000000101";

fn export(script: &str) -> Result<String, String> {
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, script).map_err(|why| why.to_string())?;
    let data = parse_model_data(script).map_err(|why| why.to_string())?;
    let bytes = export_scene_ifc_with_data(&scene, &data, "authored-table.ifc")
        .map_err(|why| why.to_string())?;
    String::from_utf8(bytes).map_err(|why| why.to_string())
}

fn source(properties: &[Value]) -> String {
    let extra = json!({
        "objects": [{ "select": {"kind": "part", "name": "slider"}, "id": OCCURRENCE }],
        "property_sets": [{"name":"AuthoredTables", "object_ids":[OCCURRENCE], "properties":properties}],
    });
    format!("{GEOMETRY}# sculta-ifc:begin v1\n# {extra}\n# sculta-ifc:end\n")
}

fn table() -> Value {
    json!({
        "kind":"table", "name":"Samples",
        "defining_values":[{"type":"time", "value":5}, {"type":"time", "value":0}, {"type":"time", "value":2}],
        "defined_values":[{"type":"length", "value":240}, {"type":"length", "value":0}, {"type":"length", "value":240}],
        "defining_unit":"s", "defined_unit":"mm",
    })
}

fn record<'a>(text: &'a str, needle: &str) -> (&'a str, &'a str) {
    text.lines()
        .find(|row| row.contains(needle))
        .and_then(|row| row.split_once('='))
        .unwrap_or_else(|| panic!("missing STEP record {needle}"))
}

fn expect_table_error(property: Value, fragments: &[&str]) {
    let why = export(&source(&[property])).expect_err("malformed table must refuse export");
    for fragment in fragments {
        assert!(why.contains(fragment), "missing {fragment:?} in {why:?}");
    }
}

#[test]
fn annex_linear_path_retains_columns_units_and_type_and_occurrence_assignments() {
    let text = export(FIXTURE).expect("export official LinearPath example");
    let (seconds, _) = record(&text, "IFCSIUNIT(*,.TIMEUNIT.,$,.SECOND.)");
    let (millimetres, _) = record(&text, "IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.)");
    let (property, row) = record(&text, "IFCPROPERTYTABLEVALUE('LinearPath'");
    assert_eq!(
        row,
        format!(
            concat!(
                "IFCPROPERTYTABLEVALUE('LinearPath','Measured movement',",
                "(IFCTIMEMEASURE(0.0),IFCTIMEMEASURE(2.0),IFCTIMEMEASURE(5.0)),",
                "(IFCLENGTHMEASURE(0.0),IFCLENGTHMEASURE(240.0),IFCLENGTHMEASURE(240.0)),",
                "' x(t) = driver''s log ',{},{},.LINEAR.);"
            ),
            seconds, millimetres
        )
    );
    let (set, row) = record(&text, &format!("IFCPROPERTYSET('{PROPERTY_SET}'"));
    assert!(row.ends_with(&format!(",({property}));")), "{row}");
    let (slider, _) = record(&text, &format!("IFCSLAB('{OCCURRENCE}'"));
    let (_, relation) = record(
        &text,
        &format!("IFCRELDEFINESBYPROPERTIES('{RELATIONSHIP}'"),
    );
    assert!(
        relation.ends_with(&format!(",({slider}),{set});")),
        "{relation}"
    );
    let (_, type_row) = record(&text, "IFCSLABTYPE(");
    assert!(type_row.contains(&format!(",({set}),")), "{type_row}");
    assert_eq!(text.matches("=IFCPROPERTYTABLEVALUE(").count(), 1);
    assert_eq!(text.matches("=IFCBUILDINGELEMENTPROXY(").count(), 1);
    assert_eq!(text.matches("=IFCSLAB(").count(), 1);
    assert!(!text.contains("=IFCWALL(") && !text.contains("=IFCSITE("));

    let no_annotations = export(GEOMETRY).expect("export geometry without authored properties");
    let points = |step: &str| {
        step.lines()
            .filter_map(|line| line.split_once('=').map(|pair| pair.1))
            .filter(|data| data.starts_with("IFCCARTESIANPOINTLIST3D("))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    assert_eq!(points(&text).len(), 2);
    assert_eq!(points(&text), points(&no_annotations));
    assert!(!no_annotations.contains("IFCPROPERTYTABLEVALUE("));
}

#[test]
fn unsorted_rows_repeated_outputs_and_only_one_explicit_unit_are_preserved() {
    let mut reversed = table();
    reversed["defining_unit"] = Value::Null;
    reversed["expression"] = json!("");
    let text = export(&source(&[reversed])).expect("export table in supplied row order");
    let (length, _) = record(&text, "IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.)");
    let (_, row) = record(&text, "IFCPROPERTYTABLEVALUE('Samples'");
    assert_eq!(
        row,
        format!(
            concat!(
                "IFCPROPERTYTABLEVALUE('Samples',$,",
                "(IFCTIMEMEASURE(5.0),IFCTIMEMEASURE(0.0),IFCTIMEMEASURE(2.0)),",
                "(IFCLENGTHMEASURE(240.0),IFCLENGTHMEASURE(0.0),IFCLENGTHMEASURE(240.0)),",
                "'',$,{},$);"
            ),
            length
        )
    );
    assert!(!text.contains(".TIMEUNIT.,$,.SECOND."));
}

#[test]
fn both_absent_columns_stay_absent_and_do_not_erase_metadata() {
    let properties = [
        json!({"kind":"table", "name":"NoValues"}),
        json!({"kind":"table", "name":"Pending", "defining_values":null,
            "expression":"not executed()", "defining_unit":"s", "defined_unit":"mm", "curve_interpolation":"NOTDEFINED"}),
    ];
    let text = export(&source(&properties)).expect("export both absent table states");
    let (time, _) = record(&text, "IFCSIUNIT(*,.TIMEUNIT.,$,.SECOND.)");
    let (length, _) = record(&text, "IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.)");
    assert!(text.contains("=IFCPROPERTYTABLEVALUE('NoValues',$,$,$,$,$,$,$);"));
    assert!(text.contains(&format!(
        "=IFCPROPERTYTABLEVALUE('Pending',$,$,$,'not executed()',{time},{length},.NOTDEFINED.);"
    )));
}

#[test]
fn table_accepts_only_the_four_exact_standard_interpolation_enum_values() {
    for token in ["LINEAR", "LOG_LINEAR", "LOG_LOG", "NOTDEFINED"] {
        let mut property = table();
        property["curve_interpolation"] = json!(token);
        let text = export(&source(&[property])).expect("approved IFC interpolation enum");
        let (_, row) = record(&text, "IFCPROPERTYTABLEVALUE('Samples'");
        assert!(row.ends_with(&format!(",.{token}.);")), "{row}");
    }
    let mut property = table();
    property["curve_interpolation"] = json!("log_linear");
    expect_table_error(property, &["unknown variant", "log_linear"]);
}

#[test]
fn missing_half_mismatched_counts_and_explicit_empty_lists_are_rejected() {
    let mut property = table();
    property["defined_values"] = Value::Null;
    expect_table_error(
        property,
        &["IfcPropertyTableValue.WR21", "both present or both absent"],
    );

    let mut property = table();
    property["defined_values"] = json!([{"type":"length", "value":0}]);
    expect_table_error(
        property,
        &["IfcPropertyTableValue.WR21", "equal lengths", "3 and 1"],
    );

    let mut property = table();
    property["defining_values"] = json!([]);
    property["defined_values"] = json!([]);
    expect_table_error(
        property,
        &[".defining_values", "an authored IFC LIST cannot be empty"],
    );
}

#[test]
fn column_types_and_defining_uniqueness_are_validated_independently() {
    for (field, rule, value) in [
        (
            "defining_values",
            "WR22",
            json!({"type":"length", "value":0}),
        ),
        (
            "defined_values",
            "WR23",
            json!({"type":"positive_length", "value":1}),
        ),
    ] {
        let mut property = table();
        property[field][1] = value;
        let path = format!(".{field}[1]");
        expect_table_error(property, &[rule, &path, "common IFC value type"]);
    }
    let mut property = table();
    property["defining_values"][2]["value"] = json!(-0.0);
    expect_table_error(
        property,
        &[
            ".defining_values[2]",
            "duplicates defining value at index 1",
        ],
    );
    let mut property = table();
    property["defining_unit"] = json!("mm");
    expect_table_error(
        property,
        &[
            ".defining_values[0]",
            "explicit unit does not match IFCTIMEMEASURE",
        ],
    );
    let mut property = table();
    property["defined_unit"] = json!("s");
    expect_table_error(
        property,
        &[
            ".defined_values[0]",
            "explicit unit does not match IFCLENGTHMEASURE",
        ],
    );
}

#[test]
fn fit_and_escape_expression_as_part21_text_without_evaluating_it() {
    let mut property = table();
    property["expression"] = json!("x');exec();\\\n");
    let text = export(&source(&[property.clone()])).expect("export literal expression");
    let (_, row) = record(&text, "IFCPROPERTYTABLEVALUE('Samples'");
    assert!(row.contains(r"'x'');exec();\\\X\0A'"), "{row}");

    property["expression"] = json!("a".repeat(32_767));
    assert!(export(&source(&[property.clone()])).is_ok());
    property["expression"] = json!("a".repeat(32_768));
    expect_table_error(property, &[".expression", "32769 encoded octets"]);
}
