use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const FIXTURE: &str = include_str!("fixtures/wide_properties/authored-reference.sculta");
const GEOMETRY: &str =
    "units(\"m\")\nplate = box(2, 1, 0.1)\nspare = box(1, 1, 0.1) | move(3, 0, 0)\n";
const OCCURRENCE: &str = "0000000000000000000010";

fn export(script: &str) -> Result<String, String> {
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, script).map_err(|why| why.to_string())?;
    let data = parse_model_data(script).map_err(|why| why.to_string())?;
    let bytes = export_scene_ifc_with_data(&scene, &data, "authored-reference.ifc")
        .map_err(|why| why.to_string())?;
    String::from_utf8(bytes).map_err(|why| why.to_string())
}

fn source(properties: &[Value], records: &[Value]) -> String {
    let extra = json!({
        "objects": [{ "select": {"kind": "part", "name": "plate"}, "id": OCCURRENCE }],
        "property_sets": [{"name":"AuthoredReferences", "object_ids":[OCCURRENCE], "properties":properties}],
        "ifc_records": records,
    });
    format!("{GEOMETRY}# sculta-ifc:begin v1\n# {extra}\n# sculta-ifc:end\n")
}

fn reference(link: Value) -> Value {
    json!({"kind":"reference", "name":"Reference", "property_reference":link})
}

fn record<'a>(text: &'a str, needle: &str) -> (&'a str, &'a str) {
    text.lines()
        .find(|row| row.contains(needle))
        .and_then(|row| row.split_once('='))
        .unwrap_or_else(|| panic!("missing STEP record {needle}"))
}

fn expect_error(script: &str, fragments: &[&str]) {
    let why = export(script).expect_err("malformed reference must refuse export");
    for fragment in fragments {
        assert!(why.contains(fragment), "missing {fragment:?} in {why:?}");
    }
}

#[test]
fn one_document_is_shared_by_native_and_nested_properties_and_raw_association() {
    let text = export(FIXTURE).expect("export official document property fixture");
    let (doc, record_doc) = record(&text, "IFCDOCUMENTREFERENCE(");
    assert_eq!(record_doc, "IFCDOCUMENTREFERENCE('manuals/transport-support.pdf','SUPPORT-001','Transport support',$,$);");
    assert_eq!(text.matches("=IFCDOCUMENTREFERENCE(").count(), 1);
    assert!(!text.contains("=IFCDOCUMENTINFORMATION("));
    let (property, row) = record(
        &text,
        "IFCPROPERTYREFERENCEVALUE('SupportDuringTransportDocReference'",
    );
    assert_eq!(row, format!("IFCPROPERTYREFERENCEVALUE('SupportDuringTransportDocReference',$,' Owner''s copy ',{doc});"));
    let (nested, row) = record(&text, "IFCPROPERTYREFERENCEVALUE('SharedManual'");
    assert_eq!(
        row,
        format!("IFCPROPERTYREFERENCEVALUE('SharedManual','Same authored document',$,{doc});")
    );
    let (_, complex) = record(&text, "IFCCOMPLEXPROPERTY('NestedReferences'");
    assert!(complex.ends_with(&format!(",({nested}));")), "{complex}");
    let (set, row) = record(&text, "IFCPROPERTYSET('0000000000000000000100'");
    assert!(row.contains("'Pset_PrecastConcreteElementGeneral'"));
    assert!(row.ends_with(&format!(",({property}));")), "{row}");
    let (plate, _) = record(&text, &format!("IFCSLAB('{OCCURRENCE}'"));
    let (_, association) = record(&text, "IFCRELASSOCIATESDOCUMENT('0000000000000000000200'");
    assert!(
        association.ends_with(&format!(",({plate}),{doc});")),
        "{association}"
    );
    let (_, pset_link) = record(&text, "IFCRELDEFINESBYPROPERTIES('0000000000000000000101'");
    assert!(
        pset_link.ends_with(&format!(",({plate}),{set});")),
        "{pset_link}"
    );
    assert_eq!(text.matches("=IFCBUILDINGELEMENTPROXY(").count(), 1);
    assert!(!text.contains("=IFCWALL(") && !text.contains("=IFCSITE("));

    let no_annotations = export(GEOMETRY).expect("export geometry without authored refs");
    let points = |step: &str| {
        step.lines()
            .filter_map(|line| line.split_once('=').map(|pair| pair.1))
            .filter(|data| data.starts_with("IFCCARTESIANPOINTLIST3D("))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    assert_eq!(points(&text).len(), 2);
    assert_eq!(points(&text), points(&no_annotations));
    assert!(!no_annotations.contains("IFCPROPERTYREFERENCEVALUE("));
}

#[test]
fn material_is_a_separate_valid_select_arm_with_a_type_only_property_set() {
    let text = export(FIXTURE).expect("export eligible material resource");
    let (material, _) = record(&text, "IFCMATERIAL('Witness material',$,$)");
    let (property, row) = record(&text, "IFCPROPERTYREFERENCEVALUE('MaterialWitness'");
    assert_eq!(
        row,
        format!("IFCPROPERTYREFERENCEVALUE('MaterialWitness',$,$,{material});")
    );
    let (set, row) = record(&text, "IFCPROPERTYSET('0000000000000000000120'");
    assert!(row.ends_with(&format!(",({property}));")), "{row}");
    let (_, slab_type) = record(&text, "IFCSLABTYPE('0000000000000000000030'");
    assert!(slab_type.contains(&format!(",({set}),")), "{slab_type}");
    assert!(!text
        .lines()
        .any(|line| line.contains("=IFCRELDEFINESBYPROPERTIES(")
            && line.ends_with(&format!(",{set});"))));
    assert_eq!(text.matches("=IFCMATERIAL(").count(), 1);
    assert!(!text.contains("=IFCRELASSOCIATESMATERIAL("));
}

#[test]
fn optional_usage_and_reference_write_unset_or_literal_without_inventing_resources() {
    let values = [
        json!({"kind":"reference", "name":"Omitted"}),
        json!({"kind":"reference", "name":"Null", "specification":null, "usage_name":null, "property_reference":null}),
        json!({"kind":"reference", "name":"Literal", "specification":"", "usage_name":"Guide\n revision 2"}),
    ];
    let text = export(&source(&values, &[])).expect("export unset reference slots");
    assert!(text.contains("=IFCPROPERTYREFERENCEVALUE('Omitted',$,$,$);"));
    assert!(text.contains("=IFCPROPERTYREFERENCEVALUE('Null',$,$,$);"));
    assert!(text.contains(r"=IFCPROPERTYREFERENCEVALUE('Literal','','Guide\X\0A revision 2',$);"));
    assert!(!text.contains("=IFCDOCUMENTREFERENCE(") && !text.contains("=IFCMATERIAL("));
}

#[test]
fn reference_accepts_only_an_exact_known_key_and_the_ifc_object_select() {
    let unrelated = json!({"key":"wrong", "entity":"IfcPropertyTableValue", "fields":{"Name":"Not the IfcTable entity"}});
    expect_error(
        &source(&[reference(json!({"ref":"wrong"}))], &[unrelated]),
        &[
            "property_sets[0].properties[0].property_reference",
            "IfcPropertyTableValue",
            "IfcObjectReferenceSelect",
        ],
    );
    expect_error(
        &source(&[reference(json!({"ref":OCCURRENCE}))], &[]),
        &[
            "property_reference",
            "IfcBuildingElementProxy",
            "IfcObjectReferenceSelect",
        ],
    );
    for key in [
        "Transport support",
        "manuals/transport-support.pdf",
        "Transport-doc",
    ] {
        let source = FIXTURE.replacen(r#""ref":"transport-doc""#, &format!(r#""ref":"{key}""#), 1);
        expect_error(&source, &["property_reference", "unresolved", key]);
    }
    let nested = FIXTURE.replacen(
        r#""name":"SharedManual","specification":"Same authored document","property_reference":{"ref":"transport-doc"}"#,
        r#""name":"SharedManual","specification":"Same authored document","property_reference":{"ref":"missing-doc"}"#,
        1,
    );
    expect_error(
        &nested,
        &[
            "property_sets[1].properties[0].properties[0].property_reference",
            "missing-doc",
        ],
    );
}

#[test]
fn strict_selector_and_text_validation_reject_malformed_input() {
    for wrong in [
        json!("transport-doc"),
        json!({}),
        json!({"ref":"transport-doc", "extra":"no"}),
        json!({"ref":null}),
        json!({"ref":false}),
    ] {
        expect_error(
            &source(&[reference(wrong)], &[]),
            &["invalid annotation JSON"],
        );
    }
    expect_error(
        &source(&[reference(json!({"ref":" \t "}))], &[]),
        &["property_reference.ref", "nonblank record key"],
    );
    let duplicate_selector = source(&[reference(json!({"ref":"transport-doc"}))], &[]).replace(
        r#""ref":"transport-doc""#,
        r#""ref":"transport-doc","ref":"duplicated""#,
    );
    expect_error(&duplicate_selector, &["duplicate field", "ref"]);
    let duplicate_property = source(&[reference(Value::Null)], &[]).replace(
        r#""property_reference":null"#,
        r#""property_reference":null,"property_reference":null"#,
    );
    expect_error(
        &duplicate_property,
        &["duplicate field", "property_reference"],
    );

    let long = json!({"kind":"reference", "name":"Literal", "usage_name":"a".repeat(32_768)});
    expect_error(
        &source(&[long], &[]),
        &["usage_name", "32769 encoded octets"],
    );
}

#[test]
fn registry_rejects_resource_key_collisions_without_resolving_by_guess() {
    let first = json!({"key":"shared", "entity":"IfcMaterial", "fields":{"Name":"First"}});
    let second = json!({"key":"shared", "entity":"IfcMaterial", "fields":{"Name":"Second"}});
    let property = reference(json!({"ref":"shared"}));
    expect_error(
        &source(&[property], &[first, second]),
        &["duplicate record reference alias", "shared"],
    );
    let collision = json!({"key":OCCURRENCE, "entity":"IfcMaterial", "fields":{"Name":"Witness"}});
    expect_error(
        &source(&[reference(json!({"ref":OCCURRENCE}))], &[collision]),
        &["reference alias", OCCURRENCE, "native IFC record"],
    );
}

#[test]
fn malformed_reference_cli_publishes_no_ifc() {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch");
    let file = std::env::temp_dir().join(format!(
        "sculta-reference-invalid-{}-{}.ifc",
        std::process::id(),
        seconds.as_nanos()
    ));
    let input = source(&[reference(json!({"ref":"absent"}))], &[]);
    let mut cli = Command::new(env!("CARGO_BIN_EXE_sculta-ifc"))
        .args(["export", "--script", "-", "--out"])
        .arg(&file)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start Sculta IFC CLI");
    cli.stdin
        .take()
        .expect("command input pipe")
        .write_all(input.as_bytes())
        .expect("provide source to CLI");
    let output = cli.wait_with_output().expect("collect CLI result");
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let diagnostic = String::from_utf8_lossy(&output.stderr);
    assert!(
        diagnostic.contains("property_reference") && diagnostic.contains("absent"),
        "{diagnostic}"
    );
    assert!(!file.exists(), "invalid reference published an IFC file");
}
