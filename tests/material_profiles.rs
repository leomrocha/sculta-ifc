use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

const BEAM: &str = "0000000000000000000091";
const COLUMN: &str = "0000000000000000000092";
const SLAB: &str = "0000000000000000000093";
const TYPE: &str = "0000000000000000000094";
const PROFILE_REL: &str = "0000000000000000000095";
const PROFILE_TYPE_REL: &str = "0000000000000000000096";

const SCRIPT: &str = r#"
units("mm")
beam = box(220, 3700, 141)
column = box(400, 480, 2500) | move(5000, 0, 0)
slab = box(1700, 1400, 40) | move(-3000, 0, 0)
"#;

fn with_data(data: &Value) -> String {
    let json = serde_json::to_string_pretty(data).expect("encode fixture JSON");
    let comments: String = json.lines().map(|line| format!("# {line}\n")).collect();
    format!("{SCRIPT}\n# sculta-ifc:begin v1\n{comments}# sculta-ifc:end\n")
}

fn authored() -> Value {
    json!({
        "objects": [
            {"select":{"kind":"part","name":"beam"},"id":BEAM,"ifc_class":"IfcBeam"},
            {"select":{"kind":"part","name":"column"},"id":COLUMN,"ifc_class":"IfcColumn"},
            {"select":{"kind":"part","name":"slab"},"id":SLAB,"ifc_class":"IfcSlab"}
        ],
        "types": [{"id":TYPE,"ifc_class":"IfcBeamType","name":"Beam geometry type","predefined_type":"BEAM","occurrence_ids":[BEAM]}],
        "ifc_records": [
            {"key":"offset","entity":"IfcCartesianPoint","fields":{"Coordinates":[140.0,0.0]}},
            {"key":"frame","entity":"IfcAxis2Placement2D","fields":{"Location":{"ref":"offset"}}},
            {"key":"round","entity":"IfcCircleProfileDef","fields":{"ProfileType":"AREA","ProfileName":"Authored circle","Position":{"ref":"frame"},"Radius":19.2}},
            {"key":"rect","entity":"IfcRectangleProfileDef","fields":{"ProfileType":"AREA","ProfileName":"Authored rectangle","XDim":220.0,"YDim":141.0}},
            {"key":"compound","entity":"IfcCompositeProfileDef","fields":{"ProfileType":"AREA","ProfileName":"Authored composite","Profiles":[{"ref":"rect"},{"ref":"round"}]}}
        ],
        "materials": [{"key":"plate","name":"Authored plate", "mass_density_kg_m3":7812.0}],
        "layer_assignments":[{"element_id":SLAB,"layers":[{"material_key":"plate","thickness":40.0}]}],
        "material_constituent_sets":[{"name":"Type roles","object_ids":[TYPE],"constituents":[{"material_key":"plate"}]}],
        "material_profile_sets":[{
            "name":"Occurrence profile", "description":"Authored set description",
            "relationship_id":PROFILE_REL,"object_ids":[BEAM],"composite_profile":{"ref":"compound"},
            "profiles":[
                {"profile":{"ref":"round"},"name":"First","priority":0},
                {"profile":{"ref":"rect"},"material_key":"plate","name":"Second","description":"Author's section","priority":100,"category":"Body"}
            ]
        },{
            "name":"Type profile","relationship_id":PROFILE_TYPE_REL,"object_ids":[TYPE],
            "profiles":[{"profile":{"ref":"round"}}]
        },{
            "profiles":[{"profile":{"ref":"rect"},"name":""}],"object_ids":[]
        }]
    })
}

fn export(source: &str) -> String {
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, source).expect("evaluate profile fixture");
    let data = parse_model_data(source).expect("parse profile fixture");
    let bytes =
        export_scene_ifc_with_data(&scene, &data, "profiles.ifc").expect("export profile fixture");
    String::from_utf8(bytes).expect("IFC writer produced UTF-8")
}

fn row<'a>(file: &'a str, expected: &str) -> &'a str {
    file.lines()
        .find_map(|line| {
            let (id, value) = line.split_once('=')?;
            value.contains(expected).then_some(id)
        })
        .unwrap_or_else(|| panic!("missing STEP row containing {expected}"))
}

#[test]
fn exports_ordered_profiles_with_existing_resource_ids_and_explicit_targets() {
    let mut data = authored();
    let text = export(&with_data(&data));
    assert_eq!(text.matches("IFCMATERIAL(").count(), 1);
    assert!(!text.contains("IFCSPACE("));
    assert_eq!(text.matches("IFCMATERIALPROFILE(").count(), 4);
    assert_eq!(text.matches("IFCMATERIALPROFILESET(").count(), 3);
    assert_eq!(text.matches("IFCCIRCLEPROFILEDEF(").count(), 1);
    assert_eq!(text.matches("IFCRECTANGLEPROFILEDEF(").count(), 1);
    assert_eq!(text.matches("IFCCOMPOSITEPROFILEDEF(").count(), 1);
    assert_eq!(text.matches("IFCRELASSOCIATESMATERIAL(").count(), 4);
    let material = row(&text, "IFCMATERIAL('Authored plate',$,$)");
    let rectangle = row(
        &text,
        "IFCRECTANGLEPROFILEDEF(.AREA.,'Authored rectangle',$,220.0,141.0)",
    );
    let circle = row(&text, "IFCCIRCLEPROFILEDEF(.AREA.,'Authored circle',");
    let composite = row(
        &text,
        &format!("IFCCOMPOSITEPROFILEDEF(.AREA.,'Authored composite',({rectangle},{circle}),$)"),
    );
    let first = row(
        &text,
        &format!("IFCMATERIALPROFILE('First',$,$,{circle},0,$)"),
    );
    let second = row(
        &text,
        &format!(
            "IFCMATERIALPROFILE('Second','Author''s section',{material},{rectangle},100,'Body')"
        ),
    );
    let reusable_profile = row(&text, &format!("IFCMATERIALPROFILE($,$,$,{circle},$,$)"));
    let unattached_profile = row(
        &text,
        &format!("IFCMATERIALPROFILE('',$,$,{rectangle},$,$)"),
    );
    let set = row(&text, &format!("IFCMATERIALPROFILESET('Occurrence profile','Authored set description',({first},{second}),{composite})"));
    let type_set = row(
        &text,
        &format!("IFCMATERIALPROFILESET('Type profile',$,({reusable_profile}),$)"),
    );
    let beam = row(&text, &format!("IFCBEAM('{BEAM}',"));
    let beam_type = row(&text, &format!("IFCBEAMTYPE('{TYPE}',"));
    let column = row(&text, &format!("IFCCOLUMN('{COLUMN}',"));
    for expected in [
        format!("IFCMATERIALPROFILESET($,$,({unattached_profile}),$)"),
        format!("IFCRELASSOCIATESMATERIAL('{PROFILE_REL}',$,$,$,({beam}),{set})"),
        format!("IFCRELASSOCIATESMATERIAL('{PROFILE_TYPE_REL}',$,$,$,({beam_type}),{type_set})"),
        format!("IFCMATERIALLAYER({material},40.0,"),
        format!("IFCMATERIALCONSTITUENT($,$,{material},$,$)"),
    ] {
        assert!(text.contains(&expected), "missing {expected}");
    }
    assert!(text
        .lines()
        .filter(|r| r.contains("IFCRELASSOCIATESMATERIAL("))
        .all(|r| !r.contains(&format!("({column}),"))));
    assert!(!text.contains("IFCMATERIALPROFILESETUSAGE"));

    data.as_object_mut()
        .expect("model data object")
        .remove("material_profile_sets");
    let baseline = export(&with_data(&data));
    assert!(!baseline.contains("IFCMATERIALPROFILE"));
    let geometry = |text: &str| {
        text.lines()
            .filter(|r| {
                [
                    "IFCLOCALPLACEMENT",
                    "IFCCARTESIANPOINTLIST3D",
                    "IFCINDEXEDPOLYGONALFACE",
                    "IFCPOLYGONALFACESET",
                    "IFCPRODUCTDEFINITIONSHAPE",
                    "IFCSHAPEREPRESENTATION",
                ]
                .iter()
                .any(|tag| r.contains(tag))
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(geometry(&text), geometry(&baseline));
}

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "sculta-ifc-profiles-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).expect("create isolated fixture directory");
        Self(path)
    }

    fn reject(&self, data: &Value, message: &str) {
        let input = self.0.join("source.sculta");
        let output = self.0.join("result.ifc");
        std::fs::write(&input, with_data(data)).expect("write profile fixture");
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
fn rejects_invalid_profiles_before_creating_a_file() {
    let scratch = Scratch::new();
    for (set, fragment) in [
        (json!({"profiles":[]}), ".profiles"),
        (json!({"profiles":[{}]}), "missing field `profile`"),
        (
            json!({"profiles":[{"profile":{"ref":"missing"}}]}),
            "unknown authored IFC record reference",
        ),
        (
            json!({"profiles":[{"profile":{"ref":"offset"}}]}),
            "expected IfcProfileDef",
        ),
        (
            json!({"profiles":[{"profile":{"ref":"rect"}}],"composite_profile":{"ref":"round"}}),
            "expected IfcCompositeProfileDef",
        ),
        (
            json!({"profiles":[{"profile":{"ref":"rect"},"priority":-1}]}),
            "IfcMaterialProfile.NormalizedPriority",
        ),
        (
            json!({"profiles":[{"profile":{"ref":"rect"},"priority":101}]}),
            "IfcMaterialProfile.NormalizedPriority",
        ),
        (
            json!({"profiles":[{"profile":{"ref":"rect"},"priority":0.5}]}),
            "expected i64",
        ),
        (
            json!({"profiles":[{"profile":{"ref":"rect"},"material_key":"absent"}]}),
            ".material_key",
        ),
        (
            json!({"profiles":[{"profile":{"ref":"rect"}}],"object_ids":[BEAM,BEAM]}),
            "duplicate target",
        ),
        (
            json!({"profiles":[{"profile":{"ref":"rect"}}],"relationship_id":PROFILE_REL}),
            ".relationship_id",
        ),
    ] {
        let mut data = authored();
        data["material_profile_sets"] = json!([set]);
        scratch.reject(&data, fragment);
    }
}

#[test]
fn checks_inherited_material_association_limit_across_native_modes() {
    let scratch = Scratch::new();
    for (field, values) in [
        (
            "material_assignments",
            json!([{"element_id":BEAM,"material_key":"plate"}]),
        ),
        (
            "layer_assignments",
            json!([{"element_id":BEAM,"layers":[{"thickness":9.0}]}]),
        ),
        ("material_constituent_sets", json!([{"object_ids":[BEAM]}])),
        (
            "material_profile_sets",
            json!([
                {"object_ids":[BEAM],"profiles":[{"profile":{"ref":"rect"}}]},
                {"object_ids":[BEAM],"profiles":[{"profile":{"ref":"round"}}]}
            ]),
        ),
    ] {
        let mut data = authored();
        data[field] = values;
        scratch.reject(&data, "IfcBuiltElement.MaxOneMaterialAssociation");
    }
}
