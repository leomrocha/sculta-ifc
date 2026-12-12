use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const COIL: &str = "0G00000000000000000001";
const BUNDLE: &str = "0G00000000000000000002";
const TYPE: &str = "0G00000000000000000003";
const BINDING: &str = "0G00000000000000000004";
const ASSEMBLY: &str = "0G00000000000000000005";
const SPARE: &str = "0G00000000000000000006";

fn data() -> Value {
    json!({
        "objects":[
            {"id":COIL,"ifc_class":"IfcCoil","select":{"kind":"part","name":"coil"},
             "predefined_type":"WATERHEATINGCOIL","placement":{"origin":[180,80,40],"rotation_deg":90}},
            {"id":BUNDLE,"ifc_class":"IfcTubeBundle","select":{"kind":"part","name":"bundle"},
             "placement":{"origin":[200,95,47],"rotation_deg":90}},
            {"id":SPARE,"ifc_class":"IfcTubeBundle","name":"Authored spare"}
        ],
        "types":[{"id":TYPE,"ifc_class":"IfcTubeBundleType","name":"Authored type",
                  "predefined_type":"FINNED","occurrence_ids":[BUNDLE],"relationship_id":BINDING}],
        "relationships":[{"id":ASSEMBLY,"kind":"aggregates","relating_id":COIL,"related_ids":[BUNDLE]}]
    })
}

fn export(model: Value) -> Result<String, String> {
    export_json(&serde_json::to_string(&model).expect("serialize synthetic input"))
}

fn export_json(model_json: &str) -> Result<String, String> {
    let source = format!(
        "units(\"mm\")\ncoil=box(128,64,48,z0=0) | rot(0,0,90) | move(180,80,40)\nbundle=box(24,18,12,z0=0) | rot(0,0,90) | move(200,95,47)\n# sculta-ifc:begin v1\n# {model_json}\n# sculta-ifc:end\n"
    );
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "tube-bundle-exchange.ifc")
        .map(|wire| String::from_utf8(wire).expect("IFC writer UTF-8 output"))
        .map_err(|why| why.to_string())
}

fn row<'a>(wire: &'a str, prefix: &str) -> &'a str {
    let mut matches = wire.lines().filter(|line| {
        line.split_once('=')
            .is_some_and(|(_, rhs)| rhs.starts_with(prefix))
    });
    let found = matches.next().expect("expected one IFC row");
    assert!(matches.next().is_none(), "multiple rows for {prefix}");
    found
}

fn raw_binding(class: &str, enum_value: &str) -> Value {
    json!([
        {"key":"external-type","entity":class,"fields":{
            "GlobalId":TYPE,"Name":"Authored external type","PredefinedType":enum_value}},
        {"entity":"IfcRelDefinesByType","fields":{
            "GlobalId":BINDING,"RelatingType":{"ref":"external-type"},"RelatedObjects":[{"ref":BUNDLE}]}}
    ])
}

#[test]
fn emits_the_original_bodies_exact_assembly_and_authored_type() {
    let wire = export(data()).expect("export existing assembly");
    let coil = row(&wire, &format!("IFCCOIL('{COIL}',"))
        .split('=')
        .next()
        .unwrap();
    let bundle = row(&wire, &format!("IFCTUBEBUNDLE('{BUNDLE}',"));
    let bundle_id = bundle.split('=').next().unwrap();
    let declared = row(&wire, &format!("IFCTUBEBUNDLETYPE('{TYPE}',"));
    let type_id = declared.split('=').next().unwrap();
    assert!(declared.ends_with(",.FINNED.);"));
    assert!(bundle.ends_with(",$);"));
    assert!(wire.contains(&format!(
        "IFCRELAGGREGATES('{ASSEMBLY}',$,$,$,{coil},({bundle_id}));"
    )));
    assert!(wire.contains(&format!(
        "IFCRELDEFINESBYTYPE('{BINDING}',$,$,$,({bundle_id}),{type_id});"
    )));
    assert_eq!(wire.matches("=IFCTUBEBUNDLE(").count(), 2);
    assert_eq!(wire.matches("=IFCPRODUCTDEFINITIONSHAPE(").count(), 2);
    assert!(!wire.contains("=IFCDISTRIBUTIONPORT("));
    assert!(!wire.contains("=IFCRELFLOWCONTROLELEMENTS("));
}

#[test]
fn preserves_the_entire_released_type_and_occurrence_enum_domain() {
    for label in ["FINNED", "USERDEFINED", "NOTDEFINED"] {
        let mut model = data();
        model["objects"][2]["predefined_type"] = json!(label);
        model["types"][0]["predefined_type"] = json!(label);
        if label == "USERDEFINED" {
            model["objects"][2]["object_type"] = json!("Authored occurrence label");
            model["types"][0]["element_type"] = json!("Authored type label");
        }
        let wire = export(model).expect("published occurrence/type enum");
        assert!(
            row(&wire, &format!("IFCTUBEBUNDLE('{SPARE}',")).ends_with(&format!(",.{label}.);"))
        );
        assert!(
            row(&wire, &format!("IFCTUBEBUNDLETYPE('{TYPE}',")).ends_with(&format!(",.{label}.);"))
        );
    }
}

#[test]
fn no_type_or_occurrence_enum_is_generated_when_omitted() {
    let mut model = data();
    model["types"] = json!([]);
    model["objects"][1]["predefined_type"] = Value::Null;
    let wire = export(model).expect("untyped occurrence still exports");
    assert!(row(&wire, &format!("IFCTUBEBUNDLE('{BUNDLE}',")).ends_with(",$);"));
    assert!(!wire.contains("=IFCTUBEBUNDLETYPE("));
    assert!(!wire.contains("=IFCRELDEFINESBYTYPE("));
}

#[test]
fn already_authored_type_owns_predefined_type_without_silent_copy_or_drop() {
    for label in ["FINNED", "NOTDEFINED"] {
        let mut model = data();
        model["objects"][1]["predefined_type"] = json!(label);
        let why = export(model).expect_err("reject dual authored enum");
        assert!(
            why.contains("7.5.3.59.D") && why.contains("predefined_type"),
            "{why}"
        );
    }
    let mut model = data();
    model["types"][0]["ifc_class"] = json!("IfcCoilType");
    model["types"][0]["predefined_type"] = json!("WATERHEATINGCOIL");
    let why = export(model).expect_err("wrong native type");
    assert!(why.contains("is IfcTubeBundle; expected IfcCoil"), "{why}");
}

#[test]
fn validates_mandatory_type_enum_and_conditional_user_labels() {
    let mut miss = data();
    miss["types"][0]
        .as_object_mut()
        .unwrap()
        .remove("predefined_type");
    assert!(export(miss)
        .expect_err("type enum must be authored")
        .contains("required for IfcTubeBundleType"));
    let mut sparse = data();
    sparse["objects"][2]["predefined_type"] = json!("USERDEFINED");
    assert!(export(sparse)
        .expect_err("occurrence needs object type")
        .contains("PredefinedType USERDEFINED requires ObjectType"));
    let mut defined = data();
    defined["types"][0]["predefined_type"] = json!("USERDEFINED");
    assert!(export(defined)
        .expect_err("type needs element type")
        .contains("element_type"));
}

#[test]
fn scoped_type_binding_also_accepts_and_checks_exact_raw_authored_assignments() {
    let mut model = data();
    model["types"] = json!([]);
    model["ifc_records"] = raw_binding("IfcTubeBundleType", "FINNED");
    let wire = export(model.clone()).expect("explicit raw typed bundle");
    assert!(row(&wire, &format!("IFCTUBEBUNDLETYPE('{TYPE}',")).ends_with(",.FINNED.);"));
    assert!(row(&wire, &format!("IFCTUBEBUNDLE('{BUNDLE}',")).ends_with(",$);"));
    let mut dual = model.clone();
    dual["objects"][1]["predefined_type"] = json!("FINNED");
    assert!(export(dual)
        .expect_err("raw type also owns enum")
        .contains("7.5.3.59.D"));
    model["ifc_records"] = raw_binding("IfcCoilType", "WATERHEATINGCOIL");
    assert!(export(model)
        .expect_err("wrong raw type")
        .contains("IfcTubeBundleType"));
}

#[test]
fn compiled_schema_exposes_exact_classes_and_enum() {
    let v: Value =
        serde_json::from_str(sculta_ifc::model_data::model_data_schema()).expect("compiled schema");
    assert_eq!(
        v["$defs"]["tubeBundleTypeLabel"]["enum"],
        json!(["FINNED", "USERDEFINED", "NOTDEFINED"])
    );
    assert!(v["$defs"]["object"]["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .any(|value| value["if"]["properties"]["ifc_class"]["const"] == "IfcTubeBundle"));
    assert!(v["$defs"]["typeAssignment"]["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .any(
            |value| value["then"]["properties"]["predefined_type"]["$ref"]
                == "#/$defs/tubeBundleTypeLabel"
        ));
}

const TYPE_FOULING_SET: &str = "0G00000000000000000007";
const BUNDLE_FOULING_SET: &str = "0G00000000000000000008";
const BUNDLE_FOULING_REL: &str = "0G00000000000000000009";

fn placed_property(value: Value, unit: Value) -> Value {
    json!({"kind":"single","name":"FoulingFactor","value":value,"unit":unit})
}

fn resistance(value: Value) -> Value {
    json!({"type":"thermal_resistance","value":value})
}

fn with_type_fouling(property: Value) -> Value {
    let mut model = data();
    model["property_sets"] = json!([{
        "id":TYPE_FOULING_SET,"name":"Pset_TubeBundleTypeCommon",
        "object_ids":[TYPE],"properties":[property]
    }]);
    model
}

fn step_id(line: &str) -> &str {
    line.split_once('=').expect("STEP entity").0
}

#[test]
fn writes_authored_fouling_values_on_the_type_and_occurrence_with_one_explicit_unit() {
    let mut model = with_type_fouling(placed_property(
        resistance(json!(0.000176125)),
        json!("m2*K/W"),
    ));
    model["property_sets"].as_array_mut().unwrap().push(json!({
        "id":BUNDLE_FOULING_SET,"relationship_id":BUNDLE_FOULING_REL,
        "name":"Pset_TubeBundleTypeCommon","object_ids":[BUNDLE],
        "properties":[placed_property(resistance(json!(0.000201875)),json!("m²·K/W"))]
    }));

    let wire = export(model).expect("authored tube bundle thermal resistance");
    let metre = step_id(row(&wire, "IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.)"));
    let kelvin = step_id(row(
        &wire,
        "IFCSIUNIT(*,.THERMODYNAMICTEMPERATUREUNIT.,$,.KELVIN.)",
    ));
    let watt = step_id(row(&wire, "IFCSIUNIT(*,.POWERUNIT.,$,.WATT.)"));
    let factors = [
        step_id(row(&wire, &format!("IFCDERIVEDUNITELEMENT({metre},2)"))),
        step_id(row(&wire, &format!("IFCDERIVEDUNITELEMENT({kelvin},1)"))),
        step_id(row(&wire, &format!("IFCDERIVEDUNITELEMENT({watt},-1)"))),
    ];
    let (unit, raw) = wire
        .lines()
        .find_map(|line| {
            line.split_once("=IFCDERIVEDUNIT((")
                .filter(|(_, fields)| fields.contains(",.THERMALRESISTANCEUNIT.,"))
        })
        .expect("dedicated thermal resistance unit");
    let (ids, role) = raw.split_once("),").unwrap();
    let ids: Vec<_> = ids.split(',').collect();
    assert_eq!(ids.len(), factors.len());
    assert!(factors.iter().all(|factor| ids.contains(factor)));
    assert_eq!(role, ".THERMALRESISTANCEUNIT.,$,$);");
    assert_eq!(wire.matches(",.THERMALRESISTANCEUNIT.,").count(), 1);
    let project_units = row(&wire, "IFCUNITASSIGNMENT((")
        .split_once("=IFCUNITASSIGNMENT((")
        .expect("project unit list")
        .1
        .trim_end_matches("));");
    assert!(!project_units.split(',').any(|id| id == unit));

    let type_value = step_id(row(
        &wire,
        &format!("IFCPROPERTYSINGLEVALUE('FoulingFactor',$,IFCTHERMALRESISTANCEMEASURE(0.000176125),{unit});"),
    ));
    let occurrence_value = step_id(row(
        &wire,
        &format!("IFCPROPERTYSINGLEVALUE('FoulingFactor',$,IFCTHERMALRESISTANCEMEASURE(0.000201875),{unit});"),
    ));
    let type_pset = step_id(row(
        &wire,
        &format!("IFCPROPERTYSET('{TYPE_FOULING_SET}',$,'Pset_TubeBundleTypeCommon',$,({type_value}));"),
    ));
    let bundle_pset = step_id(row(
        &wire,
        &format!("IFCPROPERTYSET('{BUNDLE_FOULING_SET}',$,'Pset_TubeBundleTypeCommon',$,({occurrence_value}));"),
    ));
    let coil = step_id(row(&wire, &format!("IFCCOIL('{COIL}',")));
    let bundle = step_id(row(&wire, &format!("IFCTUBEBUNDLE('{BUNDLE}',")));
    let typed = row(&wire, &format!("IFCTUBEBUNDLETYPE('{TYPE}',"));
    assert_eq!(typed.split(',').nth(5).unwrap(), format!("({type_pset})"));
    assert!(wire.contains(&format!(
        "IFCRELDEFINESBYPROPERTIES('{BUNDLE_FOULING_REL}',$,$,$,({bundle}),{bundle_pset});"
    )));
    assert!(!wire.lines().any(|line| {
        line.contains("=IFCRELDEFINESBYPROPERTIES(") && line.ends_with(&format!(",{type_pset});"))
    }));
    assert!(wire.contains(&format!("IFCRELAGGREGATES('{ASSEMBLY}',$,$,$,{coil},({bundle}));")));
    assert!(wire.contains(&format!(
        "IFCRELDEFINESBYTYPE('{BINDING}',$,$,$,({bundle}),{});",
        step_id(typed)
    )));
    assert_eq!(wire.matches("=IFCPRODUCTDEFINITIONSHAPE(").count(), 2);
    assert!(!wire.contains("=IFCMATERIAL("));
}

#[test]
fn preserves_unit_omission_null_real_and_conductivity_without_defaults() {
    let cases = [
        (Value::Null, "IFCPROPERTYSINGLEVALUE('FoulingFactor',$,$,$);"),
        (
            resistance(json!(0)),
            "IFCPROPERTYSINGLEVALUE('FoulingFactor',$,IFCTHERMALRESISTANCEMEASURE(0.0),$);",
        ),
        (
            json!({"type":"real","value":0.000176125}),
            "IFCPROPERTYSINGLEVALUE('FoulingFactor',$,IFCREAL(0.000176125),$);",
        ),
    ];
    for (value, expected) in cases {
        let null = placed_property(value, Value::Null);
        let mut omitted = null.clone();
        omitted.as_object_mut().unwrap().remove("unit");
        for property in [null, omitted] {
            let wire = export(with_type_fouling(property)).expect("authored optional property");
            assert!(wire.contains(expected));
            assert!(!wire.contains(",.THERMALRESISTANCEUNIT.,"));
        }
    }
    let mut absent = placed_property(Value::Null, Value::Null);
    absent.as_object_mut().unwrap().remove("value");
    absent.as_object_mut().unwrap().remove("unit");
    let wire = export(with_type_fouling(absent)).expect("authored empty property");
    assert!(wire.contains("IFCPROPERTYSINGLEVALUE('FoulingFactor',$,$,$);"));
    assert!(!wire.contains(",.THERMALRESISTANCEUNIT.,"));

    let authored_unit_only =
        export(with_type_fouling(placed_property(Value::Null, json!("m2*K/W"))))
            .expect("authored explicit unit with no nominal value");
    assert_eq!(authored_unit_only.matches(",.THERMALRESISTANCEUNIT.,").count(), 1);
    assert!(!authored_unit_only.contains("IFCTHERMALRESISTANCEMEASURE("));

    let wire = export(with_type_fouling(json!({
        "kind":"single","name":"ThermalConductivity",
        "value":{"type":"thermal_conductivity","value":0.024},"unit":"W/(m*K)"
    })))
    .expect("existing tube bundle conductivity");
    assert!(wire.contains("IFCTHERMALCONDUCTIVITYMEASURE(0.024)"));
    assert!(wire.contains(".USERDEFINED.,'Thermal conductivity',$);"));
    assert!(!wire.contains("IFCTHERMALRESISTANCEMEASURE("));
    assert!(!wire.contains(",.THERMALRESISTANCEUNIT.,"));
}

#[test]
fn keeps_exact_native_values_without_a_generic_sign_rule() {
    let mut model = with_type_fouling(placed_property(resistance(json!(0.000176125)), Value::Null));
    model["property_sets"][0]["name"] = json!("AuthoredThermalMeasureCheck");
    model["property_sets"][0]["properties"] = json!([
        {"kind":"single","name":"SignedResistance","value":resistance(json!(-0.000176125))},
        {"kind":"single","name":"ExactResistanceInteger","value":resistance(json!(9_007_199_254_740_993_u64))}
    ]);
    let wire = export(model).expect("IFC REAL has no generic sign restriction");
    assert!(wire.contains("IFCTHERMALRESISTANCEMEASURE(-0.000176125)"));
    assert!(wire.contains("IFCTHERMALRESISTANCEMEASURE(9007199254740993.0)"));
    assert!(!wire.contains(",.THERMALRESISTANCEUNIT.,"));
}

#[test]
fn rejects_reciprocal_units_and_unrepresentable_authored_decimals() {
    let reciprocal = with_type_fouling(placed_property(
        resistance(json!(0.000176125)),
        json!("W/(m2*K)"),
    ));
    let err = export(reciprocal).expect_err("transmittance is the reciprocal dimension");
    assert!(err.contains("explicit unit does not match IFCTHERMALRESISTANCEMEASURE"), "{err}");

    let precise = with_type_fouling(placed_property(resistance(json!(0.000176125)), Value::Null));
    let input = precise.to_string();
    assert_eq!(input.matches("0.000176125").count(), 1);
    let lost = input.replace("0.000176125", "0.0001761250000000000001");
    let err = export_json(&lost).expect_err("a lost decimal is not the authored value");
    assert!(err.contains("authored decimal cannot be written without changing its value"), "{err}");
}

#[test]
fn compiled_and_standalone_schema_admit_the_measure_and_explicit_unit_spellings() {
    for source in [
        sculta_ifc::model_data::model_data_schema(),
        include_str!("../schema/wide-properties-v1.json"),
    ] {
        let schema: Value = serde_json::from_str(source).expect("IFC property schema");
        let units = schema["$defs"]["widePropertyUnit"]["enum"]
            .as_array()
            .expect("unit enum");
        assert!(units.contains(&json!("m2*K/W")));
        assert!(units.contains(&json!("m²·K/W")));
        assert!(schema["$defs"]["widePropertyValue"]["oneOf"]
            .as_array()
            .expect("typed property branches")
            .iter()
            .any(|branch| branch["properties"]["type"]["const"] == "thermal_resistance"
                && branch["properties"]["value"]["type"] == "number"));
    }
}
