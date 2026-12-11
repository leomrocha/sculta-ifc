use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const ROOM: &str = "0K00000000000000000004";
const ZONE: &str = "0K00000000000000000006";
const REFERENCE: &str = "0K00000000000000000015";
const ROOM_SET: &str = "0K00000000000000000021";
const ROOM_LINK: &str = "0K00000000000000000022";
const ZONE_SET: &str = "0K00000000000000000023";
const ZONE_LINK: &str = "0K00000000000000000024";

fn atom(kind: &str, value: impl Into<Value>) -> Value {
    json!({"type":kind,"value":value.into()})
}

fn property(name: &str, value: Value, unit: Value) -> Value {
    json!({"kind":"single","name":name,"value":value,"unit":unit})
}

fn scene(room: Value, zone: Value) -> Value {
    json!({
        "objects":[{"id":ROOM,"ifc_class":"IfcSpace","select":{"kind":"part","name":"room"}}],
        "zones":[{"id":ZONE,"name":"Authored thermal group","predefined_type":"THERMAL",
                  "space_ids":[ROOM],"reference_id":REFERENCE}],
        "property_sets":[
            {"id":ROOM_SET,"relationship_id":ROOM_LINK,"name":"Pset_ThermalLoad","object_ids":[ROOM],
             "properties":[room]},
            {"id":ZONE_SET,"relationship_id":ZONE_LINK,"name":"Pset_ThermalLoad","object_ids":[ZONE],
             "properties":[zone]}
        ]
    })
}

fn export(data: &Value) -> Result<String, String> {
    export_json(&data.to_string())
}

fn export_json(data: &str) -> Result<String, String> {
    let source = format!(
        "units(\"mm\")\nroom=box(2400,3000,2500,at=(1800,2200,1250))\n# sculta-ifc:begin v1\n# {data}\n# sculta-ifc:end\n"
    );
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "authored-room-heatflux.ifc")
        .map(|wire| String::from_utf8(wire).expect("IFC writer UTF-8 output"))
        .map_err(|why| why.to_string())
}

fn exact_id<'a>(wire: &'a str, prefix: &str) -> &'a str {
    let mut matching = wire.lines().filter_map(|line| {
        let (id, value) = line.split_once('=')?;
        value.starts_with(prefix).then_some(id)
    });
    let id = matching.next().expect("expected one matching IFC row");
    assert!(matching.next().is_none(), "multiple rows for {prefix}");
    id
}

#[test]
fn room_and_existing_zone_keep_their_own_typed_values_and_units() {
    let data = scene(
        property(
            "LightingLoadIntensity",
            atom("heat_flux_density", 4.125),
            json!("W/m²"),
        ),
        property(
            "ReceptacleLoadIntensity",
            atom("heat_flux_density", 1.875),
            Value::Null,
        ),
    );
    let wire = export(&data).expect("authored heat flux on room and zone");
    let watt = exact_id(&wire, "IFCSIUNIT(*,.POWERUNIT.,$,.WATT.)");
    let metre = exact_id(&wire, "IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.)");
    let watt_factor = exact_id(&wire, &format!("IFCDERIVEDUNITELEMENT({watt},1)"));
    let metre_factor = exact_id(&wire, &format!("IFCDERIVEDUNITELEMENT({metre},-2)"));
    let flux = exact_id(
        &wire,
        &format!("IFCDERIVEDUNIT(({watt_factor},{metre_factor}),.HEATFLUXDENSITYUNIT."),
    );
    assert!(wire.contains(&format!(
        "IFCPROPERTYSINGLEVALUE('LightingLoadIntensity',$,IFCHEATFLUXDENSITYMEASURE(4.125),{flux});"
    )));
    assert!(wire.contains(
        "IFCPROPERTYSINGLEVALUE('ReceptacleLoadIntensity',$,IFCHEATFLUXDENSITYMEASURE(1.875),$);"
    ));
    for (entity, id) in [
        ("IFCSPACE", ROOM),
        ("IFCSPATIALZONE", ZONE),
        ("IFCRELREFERENCEDINSPATIALSTRUCTURE", REFERENCE),
        ("IFCRELDEFINESBYPROPERTIES", ROOM_LINK),
        ("IFCRELDEFINESBYPROPERTIES", ZONE_LINK),
    ] {
        assert!(wire.contains(&format!("={entity}('{id}',")));
    }
}

#[test]
fn an_empty_value_unset_unit_and_legacy_real_are_preserved() {
    let absent = property("LightingLoadIntensity", Value::Null, Value::Null);
    let legacy = property("ReceptacleLoadIntensity", atom("real", 1.875), Value::Null);
    let wire = export(&scene(absent.clone(), legacy)).expect("base absent and Real properties");
    assert!(wire.contains("IFCPROPERTYSINGLEVALUE('LightingLoadIntensity',$,$,$);"));
    assert!(wire.contains("IFCPROPERTYSINGLEVALUE('ReceptacleLoadIntensity',$,IFCREAL(1.875),$);"));
    assert!(!wire.contains("IFCHEATFLUXDENSITYMEASURE("));
    assert!(!wire.contains(".HEATFLUXDENSITYUNIT."));
    let unit_only = property("LightingLoadIntensity", Value::Null, json!("W/m2"));
    let wire = export(&scene(unit_only, absent)).expect("explicit unit with no value");
    assert_eq!(wire.matches(".HEATFLUXDENSITYUNIT.").count(), 1);
    assert!(!wire.contains("IFCHEATFLUXDENSITYMEASURE("));
}

#[test]
fn heat_flux_density_keeps_power_and_transmittance_roles_distinct() {
    let mut data = scene(
        property(
            "LightingLoadIntensity",
            atom("heat_flux_density", 4.125),
            json!("W/m2"),
        ),
        property(
            "ReceptacleLoadIntensity",
            atom("heat_flux_density", 1.875),
            json!("W/m^2"),
        ),
    );
    data["property_sets"][0]["properties"]
        .as_array_mut()
        .expect("occurrence properties")
        .extend([
            property("TotalCoolingLoad", atom("power", 4.125), json!("W")),
            property(
                "AuthoredTransmittance",
                atom("thermal_transmittance", 4.125),
                json!("W/(m2*K)"),
            ),
        ]);
    let wire = export(&data).expect("independent typed units");
    assert_eq!(wire.matches(".HEATFLUXDENSITYUNIT.").count(), 1);
    assert_eq!(wire.matches(".THERMALTRANSMITTANCEUNIT.").count(), 1);
    assert_eq!(wire.matches("IFCPOWERMEASURE(4.125)").count(), 1);
    assert_eq!(
        wire.matches("IFCTHERMALTRANSMITTANCEMEASURE(4.125)")
            .count(),
        1
    );
}

#[test]
fn incompatible_units_cannot_cast_a_different_ifc_measure() {
    let empty = property("ReceptacleLoadIntensity", Value::Null, Value::Null);
    for (tag, unit, expected) in [
        ("heat_flux_density", "W", "IFCHEATFLUXDENSITYMEASURE"),
        ("heat_flux_density", "W/(m2*K)", "IFCHEATFLUXDENSITYMEASURE"),
        ("power", "W/m²", "IFCPOWERMEASURE"),
        ("real", "W/m2", "IFCREAL"),
    ] {
        let bad = property("LightingLoadIntensity", atom(tag, 1.0), json!(unit));
        let why = export(&scene(bad, empty.clone())).expect_err("wrong dimensions");
        assert!(
            why.contains("explicit unit does not match") && why.contains(expected),
            "{why}"
        );
    }
}

#[test]
fn exact_reconciliation_retains_signed_and_large_authored_reals() {
    let data = scene(
        property(
            "LightingLoadIntensity",
            atom("heat_flux_density", -4.125),
            json!("W/m2"),
        ),
        property(
            "ReceptacleLoadIntensity",
            atom("heat_flux_density", 9_007_199_254_740_993_i64),
            Value::Null,
        ),
    );
    let json = data.to_string();
    let wire = export_json(&json).expect("authored signed REAL and full integer must survive");
    assert!(wire.contains("IFCHEATFLUXDENSITYMEASURE(9007199254740993.0)"));
    assert!(wire.contains("IFCHEATFLUXDENSITYMEASURE(-4.125)"));
    let lossy = json.replace("-4.125", "-4.1250000000000000000000001");
    assert_ne!(lossy, json);
    assert!(export_json(&lossy)
        .expect_err("lossy rounding is refused")
        .contains("authored decimal cannot be written without changing its value"));
}

#[test]
fn compiled_schema_and_discovery_fragment_expose_the_same_heat_flux_authoring() {
    let schema: Value = serde_json::from_str(sculta_ifc::model_data::model_data_schema())
        .expect("compiled authoring schema");
    let fragment: Value = serde_json::from_str(include_str!("../schema/wide-properties-v1.json"))
        .expect("discovery authoring fragment");
    for key in ["widePropertyUnit", "widePropertyValue"] {
        assert_eq!(schema["$defs"][key], fragment["$defs"][key], "{key}");
    }
    let units = schema["$defs"]["widePropertyUnit"]["enum"]
        .as_array()
        .expect("authoring unit enum");
    for spelling in ["W/m2", "W/m²", "W/m^2"] {
        assert!(units.contains(&json!(spelling)));
    }
    assert!(schema["$defs"]["widePropertyValue"]["oneOf"]
        .as_array()
        .expect("authoring value variants")
        .iter()
        .any(|shape| shape["properties"]["type"]["const"] == "heat_flux_density"));
}
