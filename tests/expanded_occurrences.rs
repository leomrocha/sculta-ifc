//! Published IFC4X3_ADD2 occurrence fields that extend the initial building profile.

use serde_json::{json, Value};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

static SLOT: AtomicU64 = AtomicU64::new(0);

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "sculta-expanded-occurrences-{}-{}",
            std::process::id(),
            SLOT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).expect("create isolated export test directory");
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn export(source: &str, model: &Value) -> (Output, Option<String>) {
    let dir = Scratch::new();
    let path = dir.0.join("model.ifc");
    let payload = format!("{source}\n# sculta-ifc:begin v1\n# {model}\n# sculta-ifc:end\n");
    let mut child = Command::new(env!("CARGO_BIN_EXE_sculta-ifc"))
        .args(["export", "--script", "-", "--out"])
        .arg(&path)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start whole-model exporter");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(payload.as_bytes())
        .expect("write fixture authoring data");
    let output = child
        .wait_with_output()
        .expect("wait for whole-model exporter");
    let file = std::fs::read_to_string(path).ok();
    (output, file)
}

fn guid(n: u16) -> String {
    format!("{n:022}")
}

fn object(id: u16, node: &str, class: &str, kind: &str, attributes: Value) -> Value {
    let mut item = json!({
        "id": guid(id),"ifc_class":class,
        "predefined_type":kind,"attributes":attributes,
    });
    if !node.is_empty() {
        item["select"] = json!({"kind":"part","name":node});
    }
    item
}

fn result(output: Output, ifc: Option<String>) -> String {
    assert!(
        output.status.success(),
        "export failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    ifc.expect("read published IFC file")
}

fn row<'a>(text: &'a str, class: &str, id: u16) -> (&'a str, &'a str) {
    let signature = format!("={class}('{}',", guid(id));
    let line = text
        .lines()
        .find(|line| line.contains(&signature))
        .unwrap_or_else(|| {
            panic!(
                "missing independently expected {class} occurrence with id {}",
                guid(id)
            )
        });
    line.split_once('=').expect("SPF entity assignment")
}

fn approx(actual: &str, expected: f64) {
    let a: f64 = actual.parse().expect("IFC numeric value");
    assert!(
        (a - expected).abs() <= 1e-10 * expected.abs().max(1.0),
        "{a} != {expected}"
    );
}

#[test]
fn expanded_domains_preserve_occurrences_explicit_attributes_and_units() {
    let source = r#"units("ft")
steps = box(2, 4, 2)
pile = cyl(1, 8)
bearing = box(2, 2, 1)
tendon = cyl(0.1, 8)
rebar = cyl(0.05, 8)
pin = cyl(0.06, 0.6)
pavement = box(8, 8, 0.5)
rail = box(0.1, 8, 0.1)
luminaire = box(0.2, 1, 0.2)
cable = cyl(0.02, 4)
basin = box(1, 2, 1)
untyped = box(1, 2, 3)
"#;
    let model = json!({
        "objects": [
            object(1,"steps","IfcStairFlight","STRAIGHT",json!({
                "NumberOfRisers":4,"NumberOfTreads":3,"RiserHeight":0.5,"TreadLength":1.0
            })),
            object(2,"pile","IfcPile","BORED",json!({"ConstructionType":"CAST_IN_PLACE"})),
            object(3,"bearing","IfcBearing","POT",json!({})),
            object(4,"tendon","IfcTendon","STRAND",json!({
                "SteelGrade":"S'500","NominalDiameter":0.1,"CrossSectionArea":0.001,
                "TensionForce":200000.0,"PreStress":1600000000.0,"FrictionCoefficient":0.2,
                "AnchorageSlip":0.01,"MinCurvatureRadius":8.0
            })),
            object(5,"rebar","IfcReinforcingBar","MAIN",json!({
                "SteelGrade":"S500","NominalDiameter":0.05,"CrossSectionArea":0.0002,"BarLength":8.0,
                "BarSurface":"TEXTURED"
            })),
            object(6,"pin","IfcMechanicalFastener","BOLT",json!({
                "NominalDiameter":0.06,"NominalLength":0.6
            })),
            object(7,"pavement","IfcPavement","RIGID",json!({})),
            object(8,"rail","IfcRail","RAIL",json!({})),
            object(9,"luminaire","IfcLightFixture","POINTSOURCE",json!({})),
            object(10,"cable","IfcCableSegment","CABLESEGMENT",json!({})),
            object(11,"basin","IfcSanitaryTerminal","WASHHANDBASIN",json!({})),
            object(12,"","IfcBridgePart","DECK",json!({"UsageType":"LONGITUDINAL"})),
        ],
    });
    let text = result_from_pair(export(source, &model));
    let (_, stairs) = row(&text, "IFCSTAIRFLIGHT", 1);
    let stair_fields = stairs.trim_end_matches(");").split(',').collect::<Vec<_>>();
    assert_eq!(&stair_fields[8..10], ["4", "3"]);
    approx(stair_fields[10], 0.1524);
    approx(stair_fields[11], 0.3048);
    assert_eq!(stair_fields[12], ".STRAIGHT.");
    let (_, pile) = row(&text, "IFCPILE", 2);
    assert!(pile.ends_with(",.BORED.,.CAST_IN_PLACE.);"));
    let (_, tendon) = row(&text, "IFCTENDON", 4);
    let tendon_fields = tendon.trim_end_matches(");").split(',').collect::<Vec<_>>();
    assert_eq!(&tendon_fields[8..10], ["'S''500'", ".STRAND."]);
    approx(tendon_fields[10], 0.03048);
    approx(tendon_fields[11], 0.001);
    approx(tendon_fields[12], 200_000.0);
    approx(tendon_fields[13], 1_600_000_000.0);
    approx(tendon_fields[14], 0.2);
    approx(tendon_fields[15], 0.003048);
    approx(tendon_fields[16], 2.4384);
    let (_, bar) = row(&text, "IFCREINFORCINGBAR", 5);
    assert!(bar.ends_with(",.MAIN.,.TEXTURED.);"));

    for (class, id, label) in [
        ("IFCBEARING", 3, "POT"),
        ("IFCPAVEMENT", 7, "RIGID"),
        ("IFCRAIL", 8, "RAIL"),
        ("IFCLIGHTFIXTURE", 9, "POINTSOURCE"),
        ("IFCCABLESEGMENT", 10, "CABLESEGMENT"),
        ("IFCSANITARYTERMINAL", 11, "WASHHANDBASIN"),
    ] {
        let (_, object) = row(&text, class, id);
        assert!(object.ends_with(&format!(",.{label}.);")));
    }
    let (_, part) = row(&text, "IFCBRIDGEPART", 12);
    assert!(part.ends_with(",.LONGITUDINAL.,.DECK.);"));
    let (_, bolt) = row(&text, "IFCMECHANICALFASTENER", 6);
    let bolt_fields = bolt.trim_end_matches(");").split(',').collect::<Vec<_>>();
    approx(bolt_fields[8], 0.018288);
    approx(bolt_fields[9], 0.18288);
    assert_eq!(bolt_fields[10], ".BOLT.");
    assert_eq!(text.matches("=IFCBUILDINGELEMENTPROXY(").count(), 1);
    assert!(text.contains(",'untyped',"));
    assert!(!text.contains("=IFCBUILDING("));
    assert!(!text.contains("=IFCBUILDINGSTOREY("));
    assert!(!text.contains("=IFCSITE("));
    assert!(text.contains("=IFCSIUNIT(*,.FORCEUNIT.,$,.NEWTON.);"));
    assert!(text.contains("=IFCSIUNIT(*,.PRESSUREUNIT.,$,.PASCAL.);"));
}

fn result_from_pair((output, ifc): (Output, Option<String>)) -> String {
    result(output, ifc)
}

#[test]
fn supplemental_attributes_reject_exact_bad_fields_before_writing() {
    let cases = [
        (
            "IfcPile",
            "BORED",
            json!({"ConstructionType":"PRECAST_WOOD"}),
            "attributes.ConstructionType",
        ),
        (
            "IfcStairFlight",
            "STRAIGHT",
            json!({"NumberOfRisers":4.5}),
            "attributes.NumberOfRisers",
        ),
        (
            "IfcStairFlight",
            "STRAIGHT",
            json!({"NumberOfTreads":true}),
            "attributes.NumberOfTreads",
        ),
        (
            "IfcStairFlight",
            "STRAIGHT",
            json!({"TreadLength":0}),
            "attributes.TreadLength",
        ),
        (
            "IfcBearing",
            "POT",
            json!({"ConstructionType":"CAST_IN_PLACE"}),
            "attributes.ConstructionType",
        ),
        (
            "IfcTendon",
            "STRAND",
            json!({"FrictionCoefficient":1.1}),
            "attributes.FrictionCoefficient",
        ),
        (
            "IfcTendon",
            "STRAND",
            json!({"TensionForce":9007199254740993_u64}),
            "attributes.TensionForce",
        ),
        ("IfcBridgePart", "DECK", json!({}), "attributes.UsageType"),
    ];
    for (class, kind, attributes, field) in cases {
        let model = json!({"objects":[object(1,"part",class,kind,attributes)]});
        let (output, contents) = export("part = box(1,2,3)\n", &model);
        assert!(
            !output.status.success(),
            "invalid {class}.{field} was accepted"
        );
        assert!(contents.is_none(), "partial IFC was published");
        let text = String::from_utf8_lossy(&output.stderr);
        assert!(text.contains(class) && text.contains(field), "{text}");
    }
}

#[test]
fn reusable_extended_types_keep_exact_tail_and_link_only_authored_occurrences() {
    let source = r#"units("ft")
bolt_1 = cyl(0.06, 0.6)
bolt_2 = cyl(0.06, 0.6, at=(2,0,0))
rebar = cyl(0.05, 8)
"#;
    let model = json!({
        "objects":[
            object(1,"bolt_1","IfcMechanicalFastener","BOLT",json!({})),
            object(2,"bolt_2","IfcMechanicalFastener","BOLT",json!({})),
            object(3,"rebar","IfcReinforcingBar","MAIN",json!({})),
        ],
        "types":[
            {"id":guid(41),"relationship_id":guid(43),"name":"Bolt type",
             "ifc_class":"IfcMechanicalFastenerType","predefined_type":"BOLT",
             "occurrence_ids":[guid(1),guid(2)],
             "attributes":{"NominalDiameter":0.06,"NominalLength":0.6}},
            {"id":guid(42),"relationship_id":guid(44),"name":"Bar type",
             "ifc_class":"IfcReinforcingBarType","predefined_type":"MAIN",
             "occurrence_ids":[guid(3)],
             "attributes":{"NominalDiameter":0.05,"CrossSectionArea":0.0002,"BarLength":8.0,
                            "BarSurface":"TEXTURED","BendingShapeCode":"S1",
                            "BendingParameters":[{"length":2.0},{"angle":1.25}]}},
        ],
    });
    let text = result_from_pair(export(source, &model));
    let (b1, _) = row(&text, "IFCMECHANICALFASTENER", 1);
    let (b2, _) = row(&text, "IFCMECHANICALFASTENER", 2);
    let (bar, _) = row(&text, "IFCREINFORCINGBAR", 3);
    let (bolt_type, b) = row(&text, "IFCMECHANICALFASTENERTYPE", 41);
    let bolt_fields = b.trim_end_matches(");").split(',').collect::<Vec<_>>();
    assert_eq!(bolt_fields[9], ".BOLT.");
    approx(bolt_fields[10], 0.018288);
    approx(bolt_fields[11], 0.18288);
    let (bar_type, t) = row(&text, "IFCREINFORCINGBARTYPE", 42);
    assert!(t.ends_with(",.TEXTURED.,'S1',(IFCLENGTHMEASURE(0.6096),IFCPLANEANGLEMEASURE(1.25)));"));
    let (_, bolt_assignment) = row(&text, "IFCRELDEFINESBYTYPE", 43);
    let (_, bar_assignment) = row(&text, "IFCRELDEFINESBYTYPE", 44);
    assert!(bolt_assignment.ends_with(&format!(",({b1},{b2}),{bolt_type});")));
    assert!(bar_assignment.ends_with(&format!(",({bar}),{bar_type});")));
    assert!(text.contains("=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);"));
}

#[test]
fn explicit_ifc_referent_requires_standard_placement_and_invents_none() {
    let source = "units(\"m\")\n";
    let mut model = json!({"objects":[{
        "id":guid(1),"ifc_class":"IfcReferent","name":"Authored reference station"
    }]});
    let (missing, artifact) = export(source, &model);
    assert!(!missing.status.success());
    assert!(artifact.is_none());
    assert!(String::from_utf8_lossy(&missing.stderr)
        .contains("ObjectPlacement required by IfcPositioningElement.HasPlacement"));
    model["objects"][0]["placement"] = json!({"origin":[1.25,2.5,4.0]});
    let file = result_from_pair(export(source, &model));
    let (_, referent) = row(&file, "IFCREFERENT", 1);
    let args = referent
        .trim_end_matches(");")
        .split(',')
        .collect::<Vec<_>>();
    let placement = args[5];
    assert!(placement.starts_with('#'));
    assert!(file.contains(&format!("{placement}=IFCLOCALPLACEMENT(")));
    assert!(file.contains("IFCCARTESIANPOINT((1.25,2.5,4.0));"));
    assert!(!file.contains("=IFCBUILDINGELEMENTPROXY("));
}
