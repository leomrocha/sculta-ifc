use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

const ROOF: &str = "0000000000000000000191";
const BRACE: &str = "0000000000000000000192";
const LAYER_REL: &str = "0000000000000000000193";
const DIRECT_REL: &str = "0000000000000000000194";

const SCENE: &str = r#"
units("mm")
roof = box(2200, 1150, 150, z0=0)
brace = box(350, 100, 80, z0=0) | move(2600, 0, 0)
spare = box(300, 240, 60, z0=0) | move(-3000, 0, 0)
"#;

fn script(data: &Value) -> String {
    let json = serde_json::to_string_pretty(data).expect("encode model annotations");
    let comments: String = json.lines().map(|line| format!("# {line}\n")).collect();
    format!("{SCENE}\n# sculta-ifc:begin v1\n{comments}# sculta-ifc:end\n")
}

fn with_properties() -> Value {
    json!({
        "objects": [
            {"select":{"kind":"part","name":"roof"},"id":ROOF,"ifc_class":"IfcRoof"},
            {"select":{"kind":"part","name":"brace"},"id":BRACE,"ifc_class":"IfcBeam"}
        ],
        "materials":[{
            "key":"board","name":"Authored board stock","mass_density_kg_m3":481.5,
            "thermal_conductivity_w_m_k":0.119,"specific_heat_capacity_j_kg_k":1425,
            "property_sets":[
                {"name":"Pset_MaterialCommon","description":"Supplier's sample","properties":[
                    {"kind":"single","name":"Porosity","specification":"Volume fraction","value":{"type":"normalised_ratio","value":0.125}}
                ]},
                {"name":"Pset_MaterialThermal","description":"Author's notes","properties":[
                    {"kind":"single","name":"BoilingPoint","value":{"type":"thermodynamic_temperature","value":373.35},"unit":"K"},
                    {"kind":"single","name":"FreezingPoint","value":{"type":"thermodynamic_temperature","value":-8.5},"unit":"degC"}
                ]}
            ]
        }, {"key":"membrane","name":"Authored membrane"}],
        "layer_assignments":[{"element_id":ROOF,"association_id":LAYER_REL,"layers":[
            {"material_key":"board","name":"Board","thickness":120},
            {"material_key":"membrane","name":"Membrane","thickness":0},
            {"name":"Cavity","kind":"AIR_GAP","thickness":30}
        ]}],
        "material_assignments":[{"element_id":BRACE,"material_key":"board","association_id":DIRECT_REL}]
    })
}

fn export(data: &Value) -> String {
    let source = script(data);
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source)
        .expect("evaluate material property fixture");
    let data = parse_model_data(&source).expect("parse material property fixture");
    let bytes = export_scene_ifc_with_data(&scene, &data, "material-properties.ifc")
        .expect("export material property fixture");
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

fn lines_matching<'a>(file: &'a str, names: &[&str]) -> Vec<&'a str> {
    file.lines()
        .filter(|line| {
            line.split_once('=')
                .is_some_and(|(_, fields)| names.iter().any(|name| fields.starts_with(name)))
        })
        .collect()
}

#[test]
fn new_capacity_unit_shares_exact_project_factors_and_native_record() {
    for native in [false, true] {
        let mut data = with_properties();
        data["property_sets"] = json!([{
            "name":"Measurements",
            "object_ids":[BRACE],
            "properties":[{
                "kind":"single","name":"AuthoredCapacity",
                "value":{"type":"isothermal_moisture_capacity","value":-0.125},
                "unit":"m³/kg"
            }]
        }]);
        if native {
            data["materials"][0]["property_sets"]
                .as_array_mut()
                .unwrap()
                .push(json!({
                    "name":"Pset_MaterialHygroscopic",
                    "properties":[{
                        "kind":"single","name":"IsothermalMoistureCapacity",
                        "value":{"type":"isothermal_moisture_capacity","value":0.25},
                        "unit":"m^3/kg"
                    }]
                }));
        }
        let file = export(&data);
        let volume = row(&file, "IFCSIUNIT(*,.VOLUMEUNIT.,$,.CUBIC_METRE.)");
        let kg = row(&file, "IFCSIUNIT(*,.MASSUNIT.,.KILO.,.GRAM.)");
        assert_eq!(file.matches(".ISOTHERMALMOISTURECAPACITYUNIT.").count(), 1);
        let derived = file
            .lines()
            .find(|line| line.contains(".ISOTHERMALMOISTURECAPACITYUNIT."))
            .unwrap();
        let (capacity, elements) = derived.split_once("=IFCDERIVEDUNIT((").unwrap();
        let (elements, _) = elements
            .split_once("),.ISOTHERMALMOISTURECAPACITYUNIT.,$")
            .unwrap();
        let (volume_factor, mass_factor) = elements.split_once(',').unwrap();
        assert!(file
            .lines()
            .any(|line| line == format!("{volume_factor}=IFCDERIVEDUNITELEMENT({volume},1);")));
        assert!(file
            .lines()
            .any(|line| line == format!("{mass_factor}=IFCDERIVEDUNITELEMENT({kg},-1);")));
        row(&file, &format!("IFCPROPERTYSINGLEVALUE('AuthoredCapacity',$,IFCISOTHERMALMOISTURECAPACITYMEASURE(-0.125),{capacity})"));
        if native {
            row(&file, &format!("IFCPROPERTYSINGLEVALUE('IsothermalMoistureCapacity',$,IFCISOTHERMALMOISTURECAPACITYMEASURE(0.25),{capacity})"));
        }
        let project_units = lines_matching(&file, &["IFCUNITASSIGNMENT("]);
        assert_eq!(project_units.len(), 1);
        let assigned = project_units[0]
            .split_once("IFCUNITASSIGNMENT((")
            .unwrap()
            .1
            .strip_suffix("));")
            .unwrap()
            .split(',')
            .collect::<Vec<_>>();
        assert!(assigned.contains(&volume));
        assert!(!assigned.contains(&capacity));
    }
}

#[test]
fn augments_the_exact_material_through_layer_and_direct_associations() {
    let data = with_properties();
    let file = export(&data);
    let board = row(&file, "IFCMATERIAL('Authored board stock',$,$)");
    let membrane = row(&file, "IFCMATERIAL('Authored membrane',$,$)");
    assert_eq!(file.matches("IFCMATERIAL(").count(), 2);
    assert_eq!(file.matches("IFCMATERIALPROPERTIES(").count(), 2);
    assert_eq!(file.matches("IFCRELASSOCIATESMATERIAL(").count(), 2);
    let density = row(
        &file,
        "IFCPROPERTYSINGLEVALUE('MassDensity',$,IFCMASSDENSITYMEASURE(481.5),#",
    );
    let porosity = row(
        &file,
        "IFCPROPERTYSINGLEVALUE('Porosity','Volume fraction',IFCNORMALISEDRATIOMEASURE(0.125),$)",
    );
    let conductivity = row(
        &file,
        "IFCPROPERTYSINGLEVALUE('ThermalConductivity',$,IFCTHERMALCONDUCTIVITYMEASURE(0.119),#",
    );
    let capacity = row(
        &file,
        "IFCPROPERTYSINGLEVALUE('SpecificHeatCapacity',$,IFCSPECIFICHEATCAPACITYMEASURE(1425.0),#",
    );
    let kelvin = row(
        &file,
        "IFCSIUNIT(*,.THERMODYNAMICTEMPERATUREUNIT.,$,.KELVIN.)",
    );
    let celsius = row(
        &file,
        "IFCSIUNIT(*,.THERMODYNAMICTEMPERATUREUNIT.,$,.DEGREE_CELSIUS.)",
    );
    let boiling = row(&file, &format!("IFCPROPERTYSINGLEVALUE('BoilingPoint',$,IFCTHERMODYNAMICTEMPERATUREMEASURE(373.35),{kelvin})"));
    let freezing = row(&file, &format!("IFCPROPERTYSINGLEVALUE('FreezingPoint',$,IFCTHERMODYNAMICTEMPERATUREMEASURE(-8.5),{celsius})"));
    row(&file, &format!("IFCMATERIALPROPERTIES('Pset_MaterialCommon','Supplier''s sample',({density},{porosity}),{board})"));
    row(&file, &format!("IFCMATERIALPROPERTIES('Pset_MaterialThermal','Author''s notes',({conductivity},{capacity},{boiling},{freezing}),{board})"));

    let board_layer = row(&file, &format!("IFCMATERIALLAYER({board},120.0,$,'Board'"));
    let membrane_layer = row(
        &file,
        &format!("IFCMATERIALLAYER({membrane},0.0,$,'Membrane'"),
    );
    let cavity = row(&file, "IFCMATERIALLAYER($,30.0,.U.,'Cavity'");
    let layers = row(
        &file,
        &format!("IFCMATERIALLAYERSET(({board_layer},{membrane_layer},{cavity}),$,$)"),
    );
    let roof = row(&file, &format!("IFCROOF('{ROOF}',"));
    let brace = row(&file, &format!("IFCBEAM('{BRACE}',"));
    row(
        &file,
        &format!("IFCRELASSOCIATESMATERIAL('{LAYER_REL}',$,$,$,({roof}),{layers})"),
    );
    row(
        &file,
        &format!("IFCRELASSOCIATESMATERIAL('{DIRECT_REL}',$,$,$,({brace}),{board})"),
    );
    assert!(!file
        .lines()
        .any(|line| line.contains("=IFCPROPERTYSET(") && line.contains(",'Pset_Material")));

    let mut legacy = data;
    legacy["materials"][0]
        .as_object_mut()
        .expect("board record")
        .remove("property_sets");
    let baseline = export(&legacy);
    let shape_types = [
        "IFCLOCALPLACEMENT(",
        "IFCCARTESIANPOINTLIST3D(",
        "IFCINDEXEDPOLYGONALFACE(",
        "IFCPOLYGONALFACESET(",
        "IFCPRODUCTDEFINITIONSHAPE(",
        "IFCSHAPEREPRESENTATION(",
    ];
    assert_eq!(
        lines_matching(&file, &shape_types),
        lines_matching(&baseline, &shape_types)
    );
    assert_eq!(baseline.matches("IFCMATERIALPROPERTIES(").count(), 2);
    assert!(!baseline.contains("IFCTHERMODYNAMICTEMPERATUREMEASURE("));
}

#[test]
fn dedicated_and_explicit_conductivity_share_the_exact_si_unit() {
    let mut data = with_properties();
    data["materials"][0]["mass_density_kg_m3"] = Value::Null;
    data["materials"][0]["specific_heat_capacity_j_kg_k"] = Value::Null;
    data["materials"][0]["property_sets"] = Value::Null;
    data["materials"][1]["property_sets"] = json!([
        {"name":"Pset_MaterialThermal","properties":[{
            "kind":"single","name":"ThermalConductivity",
            "value":{"type":"thermal_conductivity","value":0.354},"unit":"W/(m*K)"
        }]}
    ]);
    let file = export(&data);
    // The source is in mm, but W/(m*K) still uses one unprefixed metre.
    row(&file, "IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.)");
    let m = row(&file, "IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.)");
    let w = row(&file, "IFCSIUNIT(*,.POWERUNIT.,$,.WATT.)");
    let k = row(
        &file,
        "IFCSIUNIT(*,.THERMODYNAMICTEMPERATUREUNIT.,$,.KELVIN.)",
    );
    let metre = row(&file, &format!("IFCDERIVEDUNITELEMENT({m},-1);"));
    let watt = row(&file, &format!("IFCDERIVEDUNITELEMENT({w},1);"));
    let kelvin = row(&file, &format!("IFCDERIVEDUNITELEMENT({k},-1);"));
    let unit = row(
        &file,
        &format!("IFCDERIVEDUNIT(({watt},{metre},{kelvin}),.USERDEFINED.,'ThermalConductivity',$)"),
    );
    assert_eq!(file.matches("IFCDERIVEDUNIT(").count(), 1);
    let board = row(&file, "IFCMATERIAL('Authored board stock',$,$)");
    let membrane = row(&file, "IFCMATERIAL('Authored membrane',$,$)");
    for (value, material) in [("0.119", board), ("0.354", membrane)] {
        let property = row(&file, &format!("IFCPROPERTYSINGLEVALUE('ThermalConductivity',$,IFCTHERMALCONDUCTIVITYMEASURE({value}),{unit})"));
        row(
            &file,
            &format!("IFCMATERIALPROPERTIES('Pset_MaterialThermal',$,({property}),{material})"),
        );
    }
}

#[test]
fn optional_data_stays_unset_and_named_scopes_stay_exact() {
    let mut data = with_properties();
    data["materials"][0]["property_sets"] = json!([
        {"name":"Pset_MaterialCommon","properties":[{"kind":"single","name":"Porosity","value":{"type":"normalised_ratio","value":0}}]},
        {"name":"Pset_MaterialThermal","properties":[
            {"kind":"single","name":"BoilingPoint","value":{"type":"thermodynamic_temperature","value":0}},
            {"kind":"single","name":"FreezingPoint","value":null,"unit":null}
        ]},
        {"name":null,"description":"Author's first unnamed set","properties":[{"kind":"single","name":"Marker"}]},
        {"description":"Second unnamed set","properties":[{"kind":"single","name":"Marker","specification":"","value":{"type":"text","value":""}}]},
        {"name":"","description":"","properties":[{"kind":"single","name":"Exact empty set name"}]},
        {"name":"pset_materialcommon","properties":[{"kind":"single","name":"Case-sensitive group"}]}
    ]);
    data["materials"][1]["property_sets"] = json!([
        {"name":"Pset_MaterialCommon","properties":[{"kind":"single","name":"Porosity","value":{"type":"normalised_ratio","value":1}}]}
    ]);
    let file = export(&data);
    assert_eq!(file.matches("IFCMATERIALPROPERTIES(").count(), 7);
    assert_eq!(
        file.matches("IFCMATERIALPROPERTIES('Pset_MaterialCommon',")
            .count(),
        2
    );
    assert_eq!(
        file.matches("IFCMATERIALPROPERTIES('Pset_MaterialThermal',")
            .count(),
        1
    );
    for expected in [
        "IFCMATERIALPROPERTIES($,'Author''s first unnamed set',",
        "IFCMATERIALPROPERTIES($,'Second unnamed set',",
        "IFCMATERIALPROPERTIES('','',",
        "IFCMATERIALPROPERTIES('pset_materialcommon',$,",
        "IFCPROPERTYSINGLEVALUE('Porosity',$,IFCNORMALISEDRATIOMEASURE(0.0),$)",
        "IFCPROPERTYSINGLEVALUE('Porosity',$,IFCNORMALISEDRATIOMEASURE(1.0),$)",
        "IFCPROPERTYSINGLEVALUE('BoilingPoint',$,IFCTHERMODYNAMICTEMPERATUREMEASURE(0.0),$)",
        "IFCPROPERTYSINGLEVALUE('FreezingPoint',$,$,$)",
        "IFCPROPERTYSINGLEVALUE('Marker','',IFCTEXT(''),$)",
    ] {
        assert!(file.contains(expected), "missing {expected}");
    }
    assert!(!file.contains(".DEGREE_CELSIUS."));

    let mut legacy = with_properties();
    legacy["materials"][0]
        .as_object_mut()
        .expect("board record")
        .remove("property_sets");
    let absent = export(&legacy);
    for no_data in [Value::Null, json!([])] {
        legacy["materials"][0]["property_sets"] = no_data;
        let unchanged = export(&legacy);
        let material_types = [
            "IFCMATERIAL(",
            "IFCMATERIALPROPERTIES(",
            "IFCMATERIALLAYER(",
            "IFCMATERIALLAYERSET(",
            "IFCSIUNIT(",
            "IFCDERIVEDUNIT(",
        ];
        assert_eq!(
            lines_matching(&absent, &material_types),
            lines_matching(&unchanged, &material_types)
        );
    }
}

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "sculta-ifc-material-props-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).expect("create isolated fixture directory");
        Self(path)
    }

    fn reject(&self, sets: Value, fragments: &[&str]) {
        let input = self.0.join("source.sculta");
        let output = self.0.join("result.ifc");
        let mut data = with_properties();
        data["materials"][0]["property_sets"] = sets;
        std::fs::write(&input, script(&data)).expect("write material property fixture");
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
        assert!(!output.exists(), "invalid {fragments:?} wrote an IFC file");
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn duplicate_set_or_dedicated_member_reports_both_sources_and_no_file() {
    let scratch = Scratch::new();
    for (name, member, builtin) in [
        ("Pset_MaterialCommon", "MassDensity", "mass_density_kg_m3"),
        (
            "Pset_MaterialThermal",
            "ThermalConductivity",
            "thermal_conductivity_w_m_k",
        ),
        (
            "Pset_MaterialThermal",
            "SpecificHeatCapacity",
            "specific_heat_capacity_j_kg_k",
        ),
    ] {
        scratch.reject(
            json!([{ "name": name, "properties":[{"kind":"single","name":member}]}]),
            &[
                "materials[0].property_sets[0].properties[0].name",
                "duplicate member",
                &format!("materials[0].{builtin}"),
            ],
        );
    }
    for name in ["Set named twice", ""] {
        let set = json!({"name":name,"properties":[{"kind":"single","name":"One"}]});
        scratch.reject(
            json!([set.clone(), set]),
            &[
                "materials[0].property_sets[1].name",
                "duplicate authored material set name",
                "materials[0].property_sets[0].name",
            ],
        );
    }
    scratch.reject(
        json!([{"properties":[{"kind":"single","name":"One"},{"kind":"single","name":"One"}]}]),
        &["property_sets[0].properties[1]", "duplicate"],
    );
}

#[test]
fn invalid_standard_members_or_input_structure_do_not_publish() {
    let scratch = Scratch::new();
    for (set, fragment) in [
        (json!({"properties":[]}), "empty"),
        (
            json!({"properties":[{"kind":"single","name":"One","extra":true}]}),
            "unknown field",
        ),
        (
            json!({"name":"Named","properties":[{"kind":"list","name":"One"}]}),
            "single",
        ),
        (
            json!({"name":"x".repeat(256),"properties":[{"kind":"single","name":"One"}]}),
            ".name",
        ),
        (
            json!({"name":"Pset_MaterialCommon","properties":[{"kind":"single","name":"Porosity","value":{"type":"real","value":0.125}}]}),
            "Porosity",
        ),
        (
            json!({"name":"Pset_MaterialCommon","properties":[{"kind":"single","name":"Porosity","value":{"type":"normalised_ratio","value":1.1}}]}),
            "Porosity",
        ),
        (
            json!({"name":"Pset_MaterialCommon","properties":[{"kind":"single","name":"Porosity","unit":"m"}]}),
            "Porosity",
        ),
        (
            json!({"name":"Pset_MaterialThermal","properties":[{"kind":"single","name":"BoilingPoint","value":{"type":"real","value":6.8}}]}),
            "BoilingPoint",
        ),
        (
            json!({"name":"Pset_MaterialThermal","properties":[{"kind":"single","name":"FreezingPoint","value":{"type":"thermodynamic_temperature","value":8.5},"unit":"m"}]}),
            "FreezingPoint",
        ),
    ] {
        scratch.reject(json!([set]), &[fragment]);
    }
}
