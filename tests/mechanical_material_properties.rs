use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

const BEAM: &str = "0000000000000000000211";
const SLAB: &str = "0000000000000000000212";
const DIRECT: &str = "0000000000000000000213";
const LAYER: &str = "0000000000000000000214";
const TENDON: &str = "0000000000000000000215";
const STANDARD: &str = "Pset_MaterialMechanical";

const SCENE: &str = r#"
units("mm")
beam = box(220, 310, 2200, z0=0) | rot(0,0,90) | move(2100, -180, 95)
slab = box(1600, 1100, 120, z0=0) | move(-1200, 900, 0)
spare = box(110, 125, 140, z0=0) | move(0, -2400, 0)
"#;

fn script(data: &Value) -> String {
    let json = serde_json::to_string_pretty(data).expect("encode model annotations");
    let comment: String = json.lines().map(|line| format!("# {line}\n")).collect();
    format!("{SCENE}\n# sculta-ifc:begin v1\n{comment}# sculta-ifc:end\n")
}

fn member(name: &str, ty: &str, value: f64, unit: Option<&str>) -> Value {
    json!({"kind":"single","name":name,"value":{"type":ty,"value":value},"unit":unit})
}

fn model(properties: Vec<Value>) -> Value {
    json!({
        "objects": [
            {"select":{"kind":"part","name":"beam"}, "id":BEAM, "ifc_class":"IfcBeam",
             "placement":{"origin":[2100,-180,95],"rotation_deg":90}},
            {"select":{"kind":"part","name":"slab"}, "id":SLAB, "ifc_class":"IfcSlab"}
        ],
        "materials":[{
            "key":"shared","name":"Synthetic shared material","mass_density_kg_m3":618.5,
            "property_sets":[{"name":STANDARD,"description":"Author's synthetic inputs","properties":properties}]
        }, {"key":"separate","name":"Synthetic unassociated material"}],
        "material_assignments":[{"element_id":BEAM,"material_key":"shared","association_id":DIRECT}],
        "layer_assignments":[{"element_id":SLAB,"association_id":LAYER,"layers":[
            {"material_key":"shared","thickness":115},{"kind":"AIR_GAP","thickness":5}
        ]}]
    })
}

fn export(data: &Value) -> String {
    let source = script(data);
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).expect("evaluate synthetic geometry");
    let data = parse_model_data(&source).expect("parse material mechanical properties");
    let bytes = export_scene_ifc_with_data(&scene, &data, "mechanical-material.ifc")
        .expect("export the full scene and authored properties");
    String::from_utf8(bytes).expect("Part 21 writer produces UTF-8 bytes")
}

fn row<'a>(file: &'a str, expected: &str) -> &'a str {
    let matches: Vec<_> = file
        .lines()
        .filter_map(|line| {
            let (id, value) = line.split_once('=')?;
            value.starts_with(expected).then_some(id)
        })
        .collect();
    assert_eq!(
        matches.len(),
        1,
        "want one STEP row starting with {expected}"
    );
    matches[0]
}

fn geometry(file: &str) -> Vec<&str> {
    const TYPES: &[&str] = &[
        "IFCAXIS2PLACEMENT",
        "IFCCARTESIANPOINT",
        "IFCDIRECTION(",
        "IFCLOCALPLACEMENT(",
        "IFCINDEXEDPOLYGONALFACE(",
        "IFCPOLYGONALFACESET(",
        "IFCPRODUCTDEFINITIONSHAPE(",
        "IFCSHAPEREPRESENTATION(",
        "IFCREPRESENTATIONMAP(",
        "IFCMAPPEDITEM(",
    ];
    file.lines()
        .filter(|line| {
            line.split_once('=')
                .is_some_and(|(_, fields)| TYPES.iter().any(|kind| fields.starts_with(kind)))
        })
        .collect()
}

fn with_authored_prestress(data: &mut Value) {
    data["objects"]
        .as_array_mut()
        .expect("model objects")
        .push(json!({
            "select":{"kind":"part","name":"spare"},"id":TENDON,"ifc_class":"IfcTendon",
            "predefined_type":"STRAND","attributes":{"PreStress":123456789.0}
        }));
}

fn project_units(file: &str) -> Vec<&str> {
    let tail = file
        .lines()
        .find_map(|line| {
            line.split_once("=IFCUNITASSIGNMENT((")
                .map(|(_, tail)| tail)
        })
        .expect("one project unit assignment");
    tail.strip_suffix("));")
        .expect("close IFC unit list")
        .split(',')
        .collect()
}

#[test]
fn mechanical_facts_keep_exact_nominal_units_and_original_material_links() {
    let mut data = model(vec![
        member(
            "YoungModulus",
            "modulus_of_elasticity",
            209_000.,
            Some("MPa"),
        ),
        member(
            "ShearModulus",
            "modulus_of_elasticity",
            81_250.,
            Some("MPa"),
        ),
        member("PoissonRatio", "positive_ratio", 0.32, None),
    ]);
    let file = export(&data);
    let unit = row(&file, "IFCSIUNIT(*,.PRESSUREUNIT.,.MEGA.,.PASCAL.)");
    let length = row(&file, "IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.)");
    assert_ne!(unit, length);
    let young = row(&file, &format!("IFCPROPERTYSINGLEVALUE('YoungModulus',$,IFCMODULUSOFELASTICITYMEASURE(209000.0),{unit})"));
    let shear = row(&file, &format!("IFCPROPERTYSINGLEVALUE('ShearModulus',$,IFCMODULUSOFELASTICITYMEASURE(81250.0),{unit})"));
    let poisson = row(
        &file,
        "IFCPROPERTYSINGLEVALUE('PoissonRatio',$,IFCPOSITIVERATIOMEASURE(0.32),$)",
    );
    let material = row(&file, "IFCMATERIAL('Synthetic shared material',$,$)");
    row(&file, &format!("IFCMATERIALPROPERTIES('{STANDARD}','Author''s synthetic inputs',({young},{shear},{poisson}),{material})"));
    let beam = row(&file, &format!("IFCBEAM('{BEAM}',"));
    let slab = row(&file, &format!("IFCSLAB('{SLAB}',"));
    let physical = row(&file, &format!("IFCMATERIALLAYER({material},115.0,"));
    let air = row(&file, "IFCMATERIALLAYER($,5.0,.U.,");
    let layers = row(
        &file,
        &format!("IFCMATERIALLAYERSET(({physical},{air}),$,$)"),
    );
    row(
        &file,
        &format!("IFCRELASSOCIATESMATERIAL('{DIRECT}',$,$,$,({beam}),{material})"),
    );
    row(
        &file,
        &format!("IFCRELASSOCIATESMATERIAL('{LAYER}',$,$,$,({slab}),{layers})"),
    );
    assert_eq!(file.matches("IFCMATERIAL(").count(), 2);
    assert_eq!(file.matches("IFCRELASSOCIATESMATERIAL(").count(), 2);
    assert_eq!(file.matches("IFCPOLYGONALFACESET(").count(), 3);
    assert_eq!(
        file.matches("IFCMATERIALPROPERTIES('Pset_MaterialCommon',")
            .count(),
        1
    );
    assert!(!file.contains("IFCPRESSUREMEASURE("));
    assert!(!file
        .lines()
        .any(|line| line.contains("=IFCPROPERTYSET(") && line.contains(STANDARD)));

    data["materials"][0]
        .as_object_mut()
        .expect("material record")
        .remove("property_sets");
    let previous_path = export(&data);
    assert!(!previous_path.contains(STANDARD));
    assert_eq!(geometry(&file), geometry(&previous_path));
}

#[test]
fn mechanical_encodings_preserve_sign_omission_and_unit_scale_without_suitability_rules() {
    let mut data = model(vec![
        member("YoungModulus", "modulus_of_elasticity", 0., None),
        member("ShearModulus", "modulus_of_elasticity", -12., Some("Pa")),
        member("PoissonRatio", "positive_ratio", 1.125, None),
    ]);
    let file = export(&data);
    let pascal = row(&file, "IFCSIUNIT(*,.PRESSUREUNIT.,$,.PASCAL.)");
    row(
        &file,
        "IFCPROPERTYSINGLEVALUE('YoungModulus',$,IFCMODULUSOFELASTICITYMEASURE(0.0),$)",
    );
    row(&file, &format!("IFCPROPERTYSINGLEVALUE('ShearModulus',$,IFCMODULUSOFELASTICITYMEASURE(-12.0),{pascal})"));
    row(
        &file,
        "IFCPROPERTYSINGLEVALUE('PoissonRatio',$,IFCPOSITIVERATIOMEASURE(1.125),$)",
    );
    assert!(!file.contains(".MODULUSOFELASTICITYUNIT."));
    assert!(!file.contains(".SHEARMODULUSUNIT."));

    data["materials"][0]["property_sets"][0]["properties"] = json!([
        {"kind":"single","name":"YoungModulus","value":null,"unit":"kPa"},
        {"kind":"single","name":"PoissonRatio","value":null},
        {"kind":"single","name":"DynamicViscosity"},
        {"kind":"single","name":"ThermalExpansionCoefficient","value":null,"unit":null}
    ]);
    let file = export(&data);
    let kilopascal = row(&file, "IFCSIUNIT(*,.PRESSUREUNIT.,.KILO.,.PASCAL.)");
    row(
        &file,
        &format!("IFCPROPERTYSINGLEVALUE('YoungModulus',$,$,{kilopascal})"),
    );
    row(&file, "IFCPROPERTYSINGLEVALUE('PoissonRatio',$,$,$)");
    row(&file, "IFCPROPERTYSINGLEVALUE('DynamicViscosity',$,$,$)");
    row(
        &file,
        "IFCPROPERTYSINGLEVALUE('ThermalExpansionCoefficient',$,$,$)",
    );
    assert!(!file.contains("'ShearModulus'"));
    let assignment = file
        .lines()
        .find(|line| line.contains("=IFCUNITASSIGNMENT("))
        .expect("project unit assignment");
    assert!(
        !assignment.contains(&format!("{kilopascal},"))
            && !assignment.contains(&format!("{kilopascal})"))
    );
}

#[test]
fn canonical_checks_do_not_apply_to_custom_or_case_varied_groups() {
    let items = vec![
        member("YoungModulus", "pressure", 75.5, Some("kPa")),
        member("DynamicViscosity", "real", 1.75, None),
    ];
    let mut data = model(items.clone());
    data["materials"][0]["property_sets"][0]["name"] = json!("Custom material test");
    data["materials"][1]["property_sets"] =
        json!([{"name":"pset_materialmechanical","properties":items}]);
    let file = export(&data);
    let unit = row(&file, "IFCSIUNIT(*,.PRESSUREUNIT.,.KILO.,.PASCAL.)");
    assert_eq!(
        file.matches(&format!(
            "IFCPROPERTYSINGLEVALUE('YoungModulus',$,IFCPRESSUREMEASURE(75.5),{unit})"
        ))
        .count(),
        2
    );
    assert_eq!(
        file.matches("IFCPROPERTYSINGLEVALUE('DynamicViscosity',$,IFCREAL(1.75),$)")
            .count(),
        2
    );
    assert!(!file.contains(STANDARD));
}

#[test]
fn explicit_pa_modulus_reuses_project_pascal_and_preserves_distinct_prefixed_units() {
    let mut data = model(vec![
        member(
            "YoungModulus",
            "modulus_of_elasticity",
            209_000_000_000.,
            Some("Pa"),
        ),
        member(
            "ShearModulus",
            "modulus_of_elasticity",
            81_250_000.,
            Some("kPa"),
        ),
    ]);
    with_authored_prestress(&mut data);
    data["materials"][1]["property_sets"] = json!([{"name":STANDARD,"properties":[
        member("YoungModulus", "modulus_of_elasticity", 178_000., Some("MPa")),
        member("ShearModulus", "modulus_of_elasticity", 68.5, None),
    ]}]);
    data["materials"][0]["property_sets"].as_array_mut().expect("authored property sets").push(json!({
        "name":"Synthetic pressure independent of modulus", "properties":[member("StoredPressure", "pressure", 70.5, Some("Pa"))]
    }));
    let file = export(&data);
    let pa = row(&file, "IFCSIUNIT(*,.PRESSUREUNIT.,$,.PASCAL.)");
    let kpa = row(&file, "IFCSIUNIT(*,.PRESSUREUNIT.,.KILO.,.PASCAL.)");
    let mpa = row(&file, "IFCSIUNIT(*,.PRESSUREUNIT.,.MEGA.,.PASCAL.)");
    assert!(pa != kpa && pa != mpa && kpa != mpa);
    let assignment = project_units(&file);
    assert!(assignment.contains(&pa));
    assert!(!assignment.contains(&kpa) && !assignment.contains(&mpa));
    row(&file, &format!("IFCPROPERTYSINGLEVALUE('YoungModulus',$,IFCMODULUSOFELASTICITYMEASURE(209000000000.0),{pa})"));
    row(&file, &format!("IFCPROPERTYSINGLEVALUE('ShearModulus',$,IFCMODULUSOFELASTICITYMEASURE(81250000.0),{kpa})"));
    row(&file, &format!("IFCPROPERTYSINGLEVALUE('YoungModulus',$,IFCMODULUSOFELASTICITYMEASURE(178000.0),{mpa})"));
    row(
        &file,
        "IFCPROPERTYSINGLEVALUE('ShearModulus',$,IFCMODULUSOFELASTICITYMEASURE(68.5),$)",
    );
    row(
        &file,
        &format!("IFCPROPERTYSINGLEVALUE('StoredPressure',$,IFCPRESSUREMEASURE(70.5),{pa})"),
    );
    assert!(file
        .lines()
        .any(|line| line.contains(&format!("IFCTENDON('{TENDON}',"))
            && line.contains(",123456789.0,")));
    assert!(!file.contains(".MODULUSOFELASTICITYUNIT."));
    assert!(!file.contains(".SHEARMODULUSUNIT."));

    data["materials"][0]["property_sets"][0] = json!({
        "name":"Legacy pressure only", "properties":[member("LegacyPressure", "pressure", 89.5, Some("Pa"))]
    });
    data["materials"][1]["property_sets"] = Value::Null;
    let legacy = export(&data);
    let old_pa: Vec<_> = legacy
        .lines()
        .filter_map(|line| {
            let (id, value) = line.split_once('=')?;
            value
                .starts_with("IFCSIUNIT(*,.PRESSUREUNIT.,$,.PASCAL.)")
                .then_some(id)
        })
        .collect();
    // Both records already existed in the B14-only path. Keep that wire path
    // until the model supplies the new explicit-Pa modulus form.
    assert_eq!(old_pa.len(), 2);
    assert!(project_units(&legacy).contains(&old_pa[0]));
    assert!(!project_units(&legacy).contains(&old_pa[1]));
    row(
        &legacy,
        &format!(
            "IFCPROPERTYSINGLEVALUE('LegacyPressure',$,IFCPRESSUREMEASURE(89.5),{})",
            old_pa[1]
        ),
    );
    assert_eq!(geometry(&file), geometry(&legacy));
}

#[test]
fn canonical_modulus_unit_reuses_project_pascal_without_inventing_a_value() {
    let mut data = model(vec![
        json!({"kind":"single","name":"YoungModulus","value":null,"unit":"Pa"}),
        json!({"kind":"single","name":"ShearModulus","unit":"Pa"}),
    ]);
    with_authored_prestress(&mut data);
    let file = export(&data);
    let pa = row(&file, "IFCSIUNIT(*,.PRESSUREUNIT.,$,.PASCAL.)");
    assert!(project_units(&file).contains(&pa));
    for member in ["YoungModulus", "ShearModulus"] {
        row(
            &file,
            &format!("IFCPROPERTYSINGLEVALUE('{member}',$,$,{pa})"),
        );
    }
    assert!(!file.contains("IFCMODULUSOFELASTICITYMEASURE("));

    data["materials"][0]["property_sets"][0]["properties"][0]["unit"] = Value::Null;
    let omitted = export(&data);
    let pa = row(&omitted, "IFCSIUNIT(*,.PRESSUREUNIT.,$,.PASCAL.)");
    row(&omitted, "IFCPROPERTYSINGLEVALUE('YoungModulus',$,$,$)");
    row(
        &omitted,
        &format!("IFCPROPERTYSINGLEVALUE('ShearModulus',$,$,{pa})"),
    );
    assert_eq!(geometry(&file), geometry(&omitted));
}

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "sculta-mechanical-material-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).expect("create isolated fixture directory");
        Self(path)
    }

    fn reject(&self, source: &str, fragments: &[&str]) {
        let input = self.0.join("source.sculta");
        let output = self.0.join("result.ifc");
        std::fs::write(&input, source).expect("write the synthetic negative fixture");
        let result = Command::new(env!("CARGO_BIN_EXE_sculta-ifc"))
            .arg("export")
            .arg("--script")
            .arg(input)
            .arg("--out")
            .arg(&output)
            .output()
            .expect("start the whole-model IFC CLI");
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(!result.status.success(), "invalid {fragments:?} exported");
        for fragment in fragments {
            assert!(
                error.contains(fragment),
                "expected {fragment:?} in {error:?}"
            );
        }
        assert!(!output.exists(), "invalid {fragments:?} wrote IFC output");
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn wrong_nominals_units_and_unavailable_members_fail_before_ifc_publication() {
    let scratch = Scratch::new();
    let path = "materials[0].property_sets[0].properties[0]";
    for (field, fragment) in [
        (
            member("YoungModulus", "pressure", 209_000., Some("MPa")),
            "IfcModulusOfElasticityMeasure",
        ),
        (
            member("ShearModulus", "pressure", 81_250., Some("MPa")),
            "IfcModulusOfElasticityMeasure",
        ),
        (
            member("YoungModulus", "real", 209_000., None),
            "IfcModulusOfElasticityMeasure",
        ),
        (
            member("ShearModulus", "modulus_of_elasticity", 81_250., Some("m")),
            "unit",
        ),
        (
            json!({"kind":"single","name":"YoungModulus","value":null,"unit":"degC"}),
            "unit",
        ),
        (
            member("PoissonRatio", "ratio", 0.32, None),
            "IfcPositiveRatioMeasure",
        ),
        (
            member("PoissonRatio", "normalised_ratio", 0.32, None),
            "IfcPositiveRatioMeasure",
        ),
        (
            member("PoissonRatio", "positive_ratio", 0., None),
            "IfcPositiveRatioMeasure.WR1",
        ),
        (
            member("PoissonRatio", "positive_ratio", -0.2, None),
            "IfcPositiveRatioMeasure.WR1",
        ),
        (
            member("PoissonRatio", "positive_ratio", 0.32, Some("Pa")),
            "unit",
        ),
        (
            member("DynamicViscosity", "real", 1.75, None),
            "IfcDynamicViscosityMeasure",
        ),
        (
            member("ThermalExpansionCoefficient", "real", 0.003, None),
            "IfcThermalExpansionCoefficientMeasure",
        ),
        (
            json!({"kind":"single","name":"DynamicViscosity","value":null,"unit":"Pa"}),
            "IfcDynamicViscosityMeasure",
        ),
        (
            json!({"kind":"single","name":"ThermalExpansionCoefficient","unit":"K"}),
            "IfcThermalExpansionCoefficientMeasure",
        ),
    ] {
        scratch.reject(&script(&model(vec![field])), &[path, fragment]);
    }

    let duplicate = member(
        "YoungModulus",
        "modulus_of_elasticity",
        200_000.,
        Some("MPa"),
    );
    scratch.reject(
        &script(&model(vec![duplicate.clone(), duplicate])),
        &[
            "materials[0].property_sets[0].properties[1].name",
            "materials[0].property_sets[0].properties[0].name",
        ],
    );
}
