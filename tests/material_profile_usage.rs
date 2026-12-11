use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

const BEAM_A: &str = "0000000000000000000101";
const BEAM_B: &str = "0000000000000000000102";
const COLUMN: &str = "0000000000000000000103";
const TYPE: &str = "0000000000000000000104";
const TYPE_REL: &str = "0000000000000000000105";
const USE_A: &str = "0000000000000000000106";
const USE_B: &str = "0000000000000000000107";
const PORT: &str = "0000000000000000000108";

fn script(unit: &str, data: &Value) -> String {
    let json = serde_json::to_string_pretty(data).expect("encode model annotations");
    let comments: String = json.lines().map(|line| format!("# {line}\n")).collect();
    format!(
        r#"units("{unit}")
beam_a = box(0.7, 0.6, 8)
beam_b = box(0.8, 0.7, 12) | move(2, 0, 0)
column = box(0.5, 0.4, 4) | move(-2, 0, 0)
# sculta-ifc:begin v1
{comments}# sculta-ifc:end
"#
    )
}

fn authored(offsets: [f64; 2], extents: [f64; 2], cardinal: i64) -> Value {
    json!({
        "objects": [
            {"select":{"kind":"part","name":"beam_a"},"id":BEAM_A,"ifc_class":"IfcBeam"},
            {"select":{"kind":"part","name":"beam_b"},"id":BEAM_B,"ifc_class":"IfcBeam"},
            {"select":{"kind":"part","name":"column"},"id":COLUMN,"ifc_class":"IfcColumn"}
        ],
        "types": [{"id":TYPE,"ifc_class":"IfcBeamType","name":"Reusable beam","predefined_type":"BEAM","occurrence_ids":[BEAM_A,BEAM_B]}],
        "ifc_records": [
            {"key":"circle","entity":"IfcCircleProfileDef","fields":{"ProfileType":"AREA","ProfileName":"Authored circle","Radius":0.125}},
            {"key":"rect","entity":"IfcRectangleProfileDef","fields":{"ProfileType":"AREA","ProfileName":"Authored rectangle","XDim":0.5,"YDim":0.3}}
        ],
        "material_profile_sets":[{
            "name":"Shared section","object_ids":[TYPE],"relationship_id":TYPE_REL,
            "profiles":[{"profile":{"ref":"rect"},"offset_values":offsets},{"profile":{"ref":"circle"}}],
            "usages":[
                {"object_ids":[BEAM_A],"relationship_id":USE_A,"cardinal_point":cardinal,"reference_extent":extents[0]},
                {"object_ids":[BEAM_B],"relationship_id":USE_B,"reference_extent":extents[1]}
            ]
        },{
            "name":"Default-free usage","profiles":[{"profile":{"ref":"rect"}}],
            "usages":[{"object_ids":[COLUMN]}]
        },{
            "name":"Plain offset set","profiles":[{"profile":{"ref":"rect"},"offset_values":[0.0,0.0]}],"usages":null
        }]
    })
}

fn export(source: &str) -> String {
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, source).expect("evaluate IFC usage fixture");
    let data = parse_model_data(source).expect("parse IFC usage fixture");
    let output =
        export_scene_ifc_with_data(&scene, &data, "usage.ifc").expect("export IFC usage fixture");
    String::from_utf8(output).expect("Part 21 writer uses UTF-8 ASCII subset")
}

fn line<'a>(file: &'a str, expected: &str) -> (&'a str, &'a str) {
    file.lines()
        .find_map(|line| {
            let (id, value) = line.split_once('=')?;
            value.starts_with(expected).then_some((id, value))
        })
        .unwrap_or_else(|| panic!("missing STEP row starting with {expected}"))
}

fn geometry(file: &str) -> String {
    file.lines()
        .filter(|row| {
            [
                "IFCLOCALPLACEMENT",
                "IFCCARTESIANPOINTLIST3D",
                "IFCCARTESIANPOINT(",
                "IFCINDEXEDPOLYGONALFACE",
                "IFCPOLYGONALFACESET",
                "IFCPRODUCTDEFINITIONSHAPE",
                "IFCSHAPEREPRESENTATION",
                "IFCREPRESENTATIONMAP",
                "IFCMAPPEDITEM",
            ]
            .iter()
            .any(|tag| row.contains(tag))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn assert_near(actual: f64, expected: f64) {
    assert!((actual - expected).abs() <= 1e-12, "{actual} != {expected}");
}

#[test]
fn seeded_usage_offsets_keep_order_units_targets_and_existing_geometry() {
    let mut seed = 0xA85D_6079_u64;
    for (unit, multiplier, prefix) in [("m", 1.0, "$"), ("mm", 1.0, ".MILLI."), ("ft", 0.3048, "$")]
    {
        for iteration in 0..4 {
            let mut draw = |range| {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                ((seed >> 33) % range + 1) as f64 / 256.0
            };
            let sign = if iteration % 2 == 0 { -1.0 } else { 1.0 };
            let offsets = [sign * draw(100), -sign * draw(100)];
            let extents = [8.0, 12.0];
            let cardinal = if iteration == 0 {
                i64::MAX
            } else {
                42 + iteration
            };
            let mut data = authored(offsets, extents, cardinal);
            let output = export(&script(unit, &data));
            assert!(output.contains(&format!("IFCSIUNIT(*,.LENGTHUNIT.,{prefix},.METRE.)")));
            assert_eq!(output.matches("IFCMATERIALPROFILEWITHOFFSETS(").count(), 2);
            assert_eq!(output.matches("IFCMATERIALPROFILE(").count(), 2);
            assert_eq!(output.matches("IFCMATERIALPROFILESET(").count(), 3);
            assert_eq!(output.matches("IFCMATERIALPROFILESETUSAGE(").count(), 3);
            assert_eq!(output.matches("IFCRELASSOCIATESMATERIAL(").count(), 4);
            assert!(!output.contains("IFCMATERIAL("));
            assert!(!output.contains("IFCMATERIALPROFILESETUSAGETAPERING("));
            assert_eq!(
                output
                    .matches("IFCRECTANGLEPROFILEDEF(.AREA.,'Authored rectangle',$,0.5,0.3)")
                    .count(),
                1
            );
            let (rect, _) = line(&output, "IFCRECTANGLEPROFILEDEF(");
            let (member, stored) = line(
                &output,
                &format!("IFCMATERIALPROFILEWITHOFFSETS($,$,$,{rect},$,$,"),
            );
            let pair = stored
                .trim_end_matches(");")
                .rsplit_once(",(")
                .expect("find fixed lower and upper offset pair")
                .1;
            let (first, second) = pair
                .trim_end_matches(')')
                .split_once(',')
                .expect("two offsets");
            assert_near(
                first.parse::<f64>().expect("read lower IFC offset"),
                offsets[0] * multiplier,
            );
            assert_near(
                second.parse::<f64>().expect("read upper IFC offset"),
                offsets[1] * multiplier,
            );
            let (circle, _) = line(&output, "IFCCIRCLEPROFILEDEF(");
            let (second_member, _) =
                line(&output, &format!("IFCMATERIALPROFILE($,$,$,{circle},$,$)"));
            let (shared, _) = line(
                &output,
                &format!("IFCMATERIALPROFILESET('Shared section',$,({member},{second_member}),$)"),
            );
            let (plain_usage_set, _) = line(&output, "IFCMATERIALPROFILESET('Default-free usage',");
            let (usage_a, usage_a_row) = line(
                &output,
                &format!("IFCMATERIALPROFILESETUSAGE({shared},{cardinal},"),
            );
            let (usage_b, usage_b_row) =
                line(&output, &format!("IFCMATERIALPROFILESETUSAGE({shared},$,"));
            let (default_free, _) = line(
                &output,
                &format!("IFCMATERIALPROFILESETUSAGE({plain_usage_set},$,$)"),
            );
            for (record, extent) in [(usage_a_row, extents[0]), (usage_b_row, extents[1])] {
                let number = record
                    .trim_end_matches(");")
                    .rsplit_once(',')
                    .expect("read ReferenceExtent")
                    .1;
                assert_near(
                    number.parse::<f64>().expect("read extended length"),
                    extent * multiplier,
                );
            }
            let (beam_a, _) = line(&output, &format!("IFCBEAM('{BEAM_A}',"));
            let (beam_b, _) = line(&output, &format!("IFCBEAM('{BEAM_B}',"));
            let (reusable, _) = line(&output, &format!("IFCBEAMTYPE('{TYPE}',"));
            let (column, _) = line(&output, &format!("IFCCOLUMN('{COLUMN}',"));
            for expected in [
                format!("IFCRELASSOCIATESMATERIAL('{TYPE_REL}',$,$,$,({reusable}),{shared})"),
                format!("IFCRELASSOCIATESMATERIAL('{USE_A}',$,$,$,({beam_a}),{usage_a})"),
                format!("IFCRELASSOCIATESMATERIAL('{USE_B}',$,$,$,({beam_b}),{usage_b})"),
                format!(",$,$,$,({column}),{default_free})"),
                format!("IFCMATERIALPROFILEWITHOFFSETS($,$,$,{rect},$,$,(0.0,0.0))"),
            ] {
                assert!(output.contains(&expected), "missing {expected}");
            }
            let sets = data["material_profile_sets"]
                .as_array_mut()
                .expect("fixture profile sets");
            for (i, set) in sets.iter_mut().enumerate() {
                let object = set.as_object_mut().expect("fixture profile set");
                match i {
                    0 => {
                        object.remove("usages");
                    }
                    1 => {
                        object.insert("usages".into(), json!([]));
                    }
                    _ => {}
                }
            }
            let baseline = export(&script(unit, &data));
            assert!(!baseline.contains("IFCMATERIALPROFILESETUSAGE("));
            assert_eq!(
                baseline.matches("IFCMATERIALPROFILEWITHOFFSETS(").count(),
                2
            );
            assert_eq!(geometry(&output), geometry(&baseline));
        }
    }
}

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "sculta-ifc-profile-usage-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).expect("create isolated fixture directory");
        Self(path)
    }

    fn reject(&self, unit: &str, data: &Value, message: &str) {
        let input = self.0.join("source.sculta");
        let output = self.0.join("result.ifc");
        std::fs::write(&input, script(unit, data)).expect("write usage fixture");
        let result = Command::new(env!("CARGO_BIN_EXE_sculta-ifc"))
            .arg("export")
            .arg("--script")
            .arg(input)
            .arg("--out")
            .arg(&output)
            .output()
            .expect("start the whole-model IFC CLI");
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(!result.status.success(), "invalid {message} exported");
        assert!(error.contains(message), "expected {message:?} in {error:?}");
        assert!(!output.exists(), "invalid {message} wrote an IFC file");
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn rejects_invalid_usage_and_offsets_without_publishing_a_file() {
    let scratch = Scratch::new();
    let base = authored([-0.25, 0.125], [8.0, 12.0], 42);
    for (usage, fragment) in [
        (json!({}), "IfcMaterialUsageDefinition.AssociatedTo"),
        (
            json!({"object_ids":[]}),
            "IfcMaterialUsageDefinition.AssociatedTo",
        ),
        (json!({"object_ids":[BEAM_A]}), ".reference_extent"),
        (
            json!({"object_ids":[BEAM_A], "cardinal_point":0,"reference_extent":8.0}),
            "IfcCardinalPointReference.GreaterThanZero",
        ),
        (
            json!({"object_ids":[BEAM_A], "cardinal_point":-2,"reference_extent":8.0}),
            "IfcCardinalPointReference.GreaterThanZero",
        ),
        (
            json!({"object_ids":[BEAM_A], "cardinal_point":0.5,"reference_extent":8.0}),
            "expected i64",
        ),
        (
            json!({"object_ids":[BEAM_A], "reference_extent":0.0}),
            "IfcPositiveLengthMeasure",
        ),
        (
            json!({"object_ids":[BEAM_A], "reference_extent":-5.0}),
            "IfcPositiveLengthMeasure",
        ),
        (
            json!({"object_ids":[TYPE], "reference_extent":8.0}),
            "reusable type",
        ),
        (
            json!({"object_ids":[BEAM_A,BEAM_A], "reference_extent":8.0}),
            "duplicate target",
        ),
        (
            json!({"object_ids":["0000000000000000000999"], "reference_extent":8.0}),
            "unknown authored occurrence",
        ),
    ] {
        let mut data = base.clone();
        data["material_profile_sets"][0]["usages"] = json!([usage]);
        scratch.reject("m", &data, fragment);
    }
    for bad_pair in [json!([0.0]), json!([1.0, 2.0, 3.0]), json!(["text", 1.0])] {
        let mut data = base.clone();
        data["material_profile_sets"][0]["profiles"][0]["offset_values"] = bad_pair;
        scratch.reject("m", &data, "model data");
    }
    let mut port = base.clone();
    port["objects"]
        .as_array_mut()
        .expect("fixture objects")
        .push(json!({"id":PORT,"ifc_class":"IfcDistributionPort","port_flow_direction":"SOURCE"}));
    port["material_profile_sets"][0]["usages"][0]["object_ids"] = json!([PORT]);
    scratch.reject(
        "m",
        &port,
        "IfcMaterialProfileSetUsage requires an IfcElement or IfcStructuralMember occurrence",
    );
    let mut tiny = base;
    tiny["material_profile_sets"][0]["profiles"][0]["offset_values"][0] = json!(f64::from_bits(1));
    scratch.reject(
        "ft",
        &tiny,
        "cannot be preserved in the declared IFC length unit",
    );
}

#[test]
fn rejects_native_material_cardinality_conflicts_in_both_writer_orders() {
    let scratch = Scratch::new();
    let mut data = authored([-0.1, 0.2], [8.0, 12.0], 42);
    data["material_profile_sets"][0]["object_ids"] = json!([BEAM_A]);
    scratch.reject("m", &data, "IfcBuiltElement.MaxOneMaterialAssociation");
    data["material_profile_sets"][0]["object_ids"] = json!([TYPE]);
    data["material_profile_sets"][1]["object_ids"] = json!([BEAM_A]);
    scratch.reject("m", &data, "IfcBuiltElement.MaxOneMaterialAssociation");
    data["material_profile_sets"][1]["object_ids"] = json!([]);
    data["material_profile_sets"][0]["usages"][1]["object_ids"] = json!([BEAM_A]);
    scratch.reject("m", &data, "IfcBuiltElement.MaxOneMaterialAssociation");
    data["material_profile_sets"][0]["usages"][1]["object_ids"] = json!([BEAM_B]);
    data["material_constituent_sets"] = json!([{"object_ids":[BEAM_A]}]);
    scratch.reject("m", &data, "IfcBuiltElement.MaxOneMaterialAssociation");
    data["material_constituent_sets"] = json!([]);
    data["layer_assignments"] = json!([{"element_id":BEAM_A,"layers":[{"thickness":0.2}]}]);
    scratch.reject("m", &data, "IfcBuiltElement.MaxOneMaterialAssociation");
    data["layer_assignments"] = json!([]);
    data["materials"] = json!([{"key":"m","name":"Authored material"}]);
    data["material_assignments"] = json!([{"element_id":BEAM_A,"material_key":"m"}]);
    scratch.reject("m", &data, "IfcBuiltElement.MaxOneMaterialAssociation");
}
