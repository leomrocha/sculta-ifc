use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

const WIN: &str = "0000000000000000000071";
const WIN_UNTARGETED: &str = "0000000000000000000072";
const SLAB: &str = "0000000000000000000073";
const TYPE: &str = "0000000000000000000074";
const OCCURRENCE_REL: &str = "0000000000000000000075";
const TYPE_REL: &str = "0000000000000000000076";
const SECOND_REL: &str = "0000000000000000000077";

const SCRIPT: &str = r#"
units("mm")
window_a = box(1000, 100, 1100)
window_b = box(1200, 100, 1100) | move(3000, 0, 0)
slab = box(1000, 1000, 30) | move(-3000, 0, 0)
"#;

fn model(data: &Value) -> String {
    let json = serde_json::to_string_pretty(data).expect("write fixture JSON");
    let payload: String = json.lines().map(|line| format!("# {line}\n")).collect();
    format!("{SCRIPT}\n# sculta-ifc:begin v1\n{payload}# sculta-ifc:end\n")
}

fn authored() -> Value {
    json!({
        "objects": [
            {"select":{"kind":"part","name":"window_a"},"id":WIN,"ifc_class":"IfcWindow"},
            {"select":{"kind":"part","name":"window_b"},"id":WIN_UNTARGETED,"ifc_class":"IfcWindow"},
            {"select":{"kind":"part","name":"slab"},"id":SLAB,"ifc_class":"IfcSlab"}
        ],
        "types": [{
            "id":TYPE,"ifc_class":"IfcWindowType","name":"Author's window type",
            "predefined_type":"WINDOW","operation_type":"SINGLE_PANEL","occurrence_ids":[WIN]
        }],
        "materials": [{
            "key":"glass","name":"Author's glass","description":"Glass description","category":"Glazing",
            "mass_density_kg_m3":2500.0
        },{
            "key":"metal","name":"Author's frame","description":"Frame description","category":"Metal"
        }],
        "layer_assignments":[{
            "element_id":SLAB,"layers":[{"material_key":"glass","kind":"SOLID","thickness":30.0}]
        }],
        "material_constituent_sets":[{
            "name":"Window roles","description":"What the author's window contains","relationship_id":OCCURRENCE_REL,
            "object_ids":[WIN], "constituents":[
                {"material_key":"glass","name":"Glazing","description":"Inner pane","fraction":0.21,"category":"Pane"},
                {"material_key":"metal","name":"Frame","description":"Off-centre frame","fraction":0.59,"category":"Framing"},
                {"material_key":"glass","name":"Glazing","description":"Outer pane"}
            ]
        },{
            "name":"Type roles","relationship_id":TYPE_REL,"object_ids":[TYPE],
            "constituents":[{"material_key":"metal","name":"Frame","fraction":0.0}]
        },{
            "name":"Separate authored association","relationship_id":SECOND_REL,"object_ids":[TYPE],
            "constituents":[{"material_key":"glass","name":"Contact material","fraction":1.0}]
        }]
    })
}

fn export(source: &str) -> String {
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, source).expect("evaluate constituent fixture");
    let data = parse_model_data(source).expect("parse constituent fixture");
    let bytes = export_scene_ifc_with_data(&scene, &data, "authored.ifc")
        .expect("export constituent fixture");
    String::from_utf8(bytes).expect("IFC writer produced UTF-8")
}

fn row<'a>(file: &'a str, expected: &str) -> (&'a str, &'a str) {
    file.lines()
        .find_map(|line| {
            let (id, value) = line.split_once('=')?;
            value.contains(expected).then_some((id, value))
        })
        .unwrap_or_else(|| panic!("missing STEP row containing {expected}"))
}

#[test]
fn material_identity_roles_and_explicit_targets_survive_together() {
    let data = authored();
    let text = export(&model(&data));
    assert_eq!(text.matches("IFCMATERIAL(").count(), 2);
    assert_eq!(text.matches("IFCMATERIALCONSTITUENT(").count(), 5);
    assert_eq!(text.matches("IFCMATERIALCONSTITUENTSET(").count(), 3);
    assert_eq!(text.matches("IFCRELASSOCIATESMATERIAL(").count(), 4);
    let glass = row(
        &text,
        "IFCMATERIAL('Author''s glass','Glass description','Glazing')",
    )
    .0;
    let metal = row(
        &text,
        "IFCMATERIAL('Author''s frame','Frame description','Metal')",
    )
    .0;
    let element = row(&text, &format!("IFCWINDOW('{WIN}',")).0;
    let untargeted = row(&text, &format!("IFCWINDOW('{WIN_UNTARGETED}',")).0;
    let reusable = row(&text, &format!("IFCWINDOWTYPE('{TYPE}',")).0;
    let occurrence = row(&text, "IFCMATERIALCONSTITUENTSET('Window roles',").0;
    let type_definition = row(&text, "IFCMATERIALCONSTITUENTSET('Type roles',").0;
    let second_definition = row(
        &text,
        "IFCMATERIALCONSTITUENTSET('Separate authored association',",
    )
    .0;
    assert!(text.contains(&format!("IFCMATERIALLAYER({glass},30.0,")));
    assert!(text.contains("IFCMATERIALPROPERTIES('Pset_MaterialCommon',$,("));
    for expected in [
        format!("IFCMATERIALCONSTITUENT('Glazing','Inner pane',{glass},0.21,'Pane')"),
        format!("IFCMATERIALCONSTITUENT('Frame','Off-centre frame',{metal},0.59,'Framing')"),
        format!("IFCMATERIALCONSTITUENT('Glazing','Outer pane',{glass},$,$)"),
        format!("IFCMATERIALCONSTITUENT('Frame',$,{metal},0.0,$)"),
        format!("IFCMATERIALCONSTITUENT('Contact material',$,{glass},1.0,$)"),
        format!("IFCRELASSOCIATESMATERIAL('{OCCURRENCE_REL}',$,$,$,({element}),{occurrence})"),
        format!("IFCRELASSOCIATESMATERIAL('{TYPE_REL}',$,$,$,({reusable}),{type_definition})"),
        format!("IFCRELASSOCIATESMATERIAL('{SECOND_REL}',$,$,$,({reusable}),{second_definition})"),
    ] {
        assert!(text.contains(&expected), "{expected}");
    }
    assert!(text
        .lines()
        .filter(|line| line.contains("IFCRELASSOCIATESMATERIAL("))
        .all(|r| !r.contains(&format!("({untargeted}),"))));
    assert!(!text.contains("IFCWALL("));
    assert!(!text.contains("IFCSITE("));
    assert!(!text.contains("IFCMATERIALLAYERSETUSAGE("));

    let mut uncoated = data;
    uncoated
        .as_object_mut()
        .expect("authored object")
        .remove("material_constituent_sets");
    let ordinary = export(&model(&uncoated));
    let geometry = |text: &str| {
        text.lines()
            .filter(|line| {
                [
                    "IFCAXIS2PLACEMENT",
                    "IFCLOCALPLACEMENT",
                    "IFCCARTESIANPOINT",
                    "IFCINDEXEDPOLYGONALFACE",
                    "IFCPOLYGONALFACESET",
                    "IFCPRODUCTDEFINITIONSHAPE",
                    "IFCSHAPEREPRESENTATION",
                ]
                .iter()
                .any(|tag| line.contains(tag))
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(geometry(&text), geometry(&ordinary));
}

#[test]
fn absent_fields_and_no_target_create_no_defaults_or_associations() {
    let data = json!({
        "materials":[{"key":"m","name":"M"}],
        "material_constituent_sets":[
            {},
            {"constituents":null,"object_ids":[]},
            {"name":"", "description":"", "constituents":[{"material_key":"m","name":"","category":""}]}
        ]
    });
    let text = export(&model(&data));
    let material = row(&text, "IFCMATERIAL('M',$,$)").0;
    assert_eq!(text.matches("IFCMATERIALCONSTITUENTSET($,$,$)").count(), 2);
    assert!(text.contains(&format!("IFCMATERIALCONSTITUENT('',$,{material},$,'')")));
    assert!(!text.contains("IFCRELASSOCIATESMATERIAL("));
    assert!(!export(SCRIPT).contains("IFCMATERIAL"));
}

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "sculta-ifc-material-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).expect("create isolated temporary fixture directory");
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn invalid_constituent_input_creates_no_ifc_file() {
    let scratch = Scratch::new();
    let input = scratch.0.join("model.sculta");
    let output = scratch.0.join("output.ifc");
    for (set, fragment) in [
        (json!({"constituents":[]}), "constituents"),
        (
            json!({"constituents":[{"material_key":"unknown"}]}),
            "unknown",
        ),
        (
            json!({"constituents":[{"material_key":"glass","fraction":0.0-0.01}]}),
            "fraction",
        ),
        (
            json!({"constituents":[{"material_key":"glass","fraction":1.01}]}),
            "fraction",
        ),
        (
            json!({"object_ids":["0000000000000000000099"]}),
            "object_ids",
        ),
        (json!({"object_ids":[WIN,WIN]}), "object_ids"),
        (json!({"relationship_id":OCCURRENCE_REL}), "relationship_id"),
        (json!({"name":"x".repeat(256)}), "name"),
    ] {
        let mut data = authored();
        data["material_constituent_sets"] = json!([set]);
        std::fs::write(&input, model(&data)).expect("write constituent input");
        let run = Command::new(env!("CARGO_BIN_EXE_sculta-ifc"))
            .arg("export")
            .arg("--script")
            .arg(&input)
            .arg("--out")
            .arg(&output)
            .output()
            .expect("start the whole-model IFC CLI");
        let error = String::from_utf8_lossy(&run.stderr);
        assert!(
            !run.status.success(),
            "invalid {fragment} exported successfully"
        );
        assert!(
            error.contains(fragment),
            "expected {fragment:?} in {error:?}"
        );
        assert!(
            !output.exists(),
            "invalid {fragment} created a partial file"
        );
    }
}

#[test]
fn built_element_material_cardinality_is_inherited_but_not_applied_to_element_types() {
    let scratch = Scratch::new();
    let input = scratch.0.join("model.sculta");
    let output = scratch.0.join("output.ifc");
    let original = authored();
    let mut duplicate_constituent = original.clone();
    duplicate_constituent["material_constituent_sets"][2]["object_ids"] = json!([WIN]);
    let mut direct_and_constituent = original.clone();
    direct_and_constituent["material_assignments"] =
        json!([{"element_id":WIN,"material_key":"glass"}]);
    let mut layer_and_constituent = original;
    layer_and_constituent["material_constituent_sets"][2]["object_ids"] = json!([SLAB]);
    for data in [
        duplicate_constituent,
        direct_and_constituent,
        layer_and_constituent,
    ] {
        std::fs::write(&input, model(&data)).expect("write IFC cardinality fixture");
        let run = Command::new(env!("CARGO_BIN_EXE_sculta-ifc"))
            .arg("export")
            .arg("--script")
            .arg(&input)
            .arg("--out")
            .arg(&output)
            .output()
            .expect("start the whole-model IFC CLI");
        let error = String::from_utf8_lossy(&run.stderr);
        assert!(
            !run.status.success(),
            "multiple material associations to a built element exported"
        );
        assert!(
            error.contains("IfcBuiltElement.MaxOneMaterialAssociation"),
            "{error}"
        );
        assert!(
            !output.exists(),
            "an invalid association wrote a partial file"
        );
    }
}
