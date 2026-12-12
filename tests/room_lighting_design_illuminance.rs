use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const HOUSE: &str = include_str!("fixtures/house-coverings/model.sculta");
const PROJECT: &str = "0F00000000000000000001";
const ROOM: &str = "0F00000000000000000004";
const WALL: &str = "0F00000000000000000005";
const CLADDING: &str = "0F00000000000000000006";
const CEILING: &str = "0F00000000000000000007";
const CONTAINMENT: &str = "0F00000000000000000018";
const DECOMPOSITION: &str = "0F00000000000000000020";
const ROOM_REFERENCE: &str = "0F00000000000000000021";
const SET: &str = "0F00000000000000000041";
const LINK: &str = "0F00000000000000000042";
const SET_NAME: &str = "Pset_SpaceLightingDesign";
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";

fn fixture() -> (&'static str, Value) {
    let (scene, meta) = HOUSE.split_once(START).unwrap();
    let payload = meta
        .split_once(END)
        .unwrap()
        .0
        .lines()
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    (scene, serde_json::from_str(&payload).unwrap())
}

fn native_light(kind: &str, value: Value, unit: Option<&str>) -> Value {
    let mut illuminated =
        json!({"kind":"single","name":"Illuminance","specification":"Author's input"});
    illuminated["value"] = if value.is_null() {
        value
    } else {
        json!({"type":kind,"value":value})
    };
    if let Some(unit) = unit {
        illuminated["unit"] = json!(unit);
    }
    illuminated
}

fn selected(data: &mut Value, illuminated: Value, requires_artificial: bool) {
    data["property_sets"] = json!([{"id":SET,"relationship_id":LINK,"name":SET_NAME,"object_ids":[ROOM],
       "properties":[illuminated,{"kind":"single","name":"ArtificialLighting",
            "value":{"type":"boolean","value":requires_artificial}}]}]);
}

fn full_script(scene: &str, data: &Value) -> String {
    format!("{scene}{START}# {data}\n{END}\n")
}

fn read_out(source: &str) -> Result<String, String> {
    let meta = parse_model_data(source).map_err(|why| why.to_string())?;
    let mut s = Scene::new();
    eval_script_typed(&mut s, Dialect::Pipe, source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&s, &meta, "room-illuminance.ifc")
        .map(|wire| String::from_utf8(wire).expect("IFC writer UTF-8 output"))
        .map_err(|why| why.to_string())
}

fn root<'a>(wire: &'a str, kind: &str, guid: &str) -> (&'a str, &'a str) {
    let mark = format!("={kind}('{guid}',");
    let mut found = wire.lines().filter_map(|line| line.split_once(&mark));
    let row = found.next().expect("written authored root");
    assert!(found.next().is_none(), "duplicate root {guid}");
    row
}

fn property<'a>(wire: &'a str, name: &str) -> (&'a str, &'a str) {
    let mark = format!("=IFCPROPERTYSINGLEVALUE('{name}',");
    let mut found = wire.lines().filter_map(|line| line.split_once(&mark));
    let row = found.next().expect("written authored property");
    assert!(found.next().is_none(), "duplicate property {name}");
    row
}

fn local_lux<'a>(wire: &'a str, prefix: &str) -> &'a str {
    let value = format!("IFCSIUNIT(*,.ILLUMINANCEUNIT.,{prefix},.LUX.);");
    let mut rows = wire.lines().filter_map(|line| {
        let (id, values) = line.split_once('=')?;
        (values == value).then_some(id)
    });
    let local = rows.next().expect("property-local named SI unit");
    assert!(rows.next().is_none(), "unit must not be duplicated");
    let (_, project) = root(wire, "IFCPROJECT", PROJECT);
    let assignment = project.trim_end_matches(");").rsplit(',').next().unwrap();
    let stem = format!("{assignment}=IFCUNITASSIGNMENT((");
    let units = wire
        .lines()
        .find_map(|line| line.strip_prefix(&stem))
        .unwrap()
        .strip_suffix("));")
        .unwrap()
        .split(',')
        .collect::<Vec<_>>();
    assert!(!units.contains(&local), "inferred illuminance project unit");
    local
}

#[test]
fn authored_lux_and_kilolux_keep_distinct_property_units_and_room_assignment() {
    let (scene, original) = fixture();
    let baseline = read_out(&full_script(scene, &original)).unwrap();
    for (value, unit, prefix, requires_artificial) in
        [(375.125, "lx", "$", false), (0.4375, "klx", ".KILO.", true)]
    {
        let mut data = original.clone();
        selected(
            &mut data,
            native_light("illuminance", json!(value), Some(unit)),
            requires_artificial,
        );
        let wire = read_out(&full_script(scene, &data)).expect("native typed illuminance");
        let local = local_lux(&wire, prefix);
        let (nominal, fields) = property(&wire, "Illuminance");
        assert_eq!(
            fields,
            format!("'Author''s input',IFCILLUMINANCEMEASURE({value}),{local});")
        );
        let (boolean, fields) = property(&wire, "ArtificialLighting");
        let flag = if requires_artificial { ".T." } else { ".F." };
        assert_eq!(fields, format!("$,IFCBOOLEAN({flag}),$);"));
        let (set, set_tail) = root(&wire, "IFCPROPERTYSET", SET);
        assert!(set_tail.contains(&format!("'{SET_NAME}'")));
        assert!(
            set_tail.contains(&format!("({nominal},{boolean})"))
                || set_tail.contains(&format!("({boolean},{nominal})"))
        );
        let (room, _) = root(&wire, "IFCSPACE", ROOM);
        assert_eq!(
            root(&wire, "IFCRELDEFINESBYPROPERTIES", LINK).1,
            format!("$,$,$,({room}),{set});")
        );
        for (kind, id) in [
            ("IFCSPACE", ROOM),
            ("IFCWALL", WALL),
            ("IFCCOVERING", CLADDING),
            ("IFCCOVERING", CEILING),
            ("IFCRELCONTAINEDINSPATIALSTRUCTURE", CONTAINMENT),
            ("IFCRELAGGREGATES", DECOMPOSITION),
            ("IFCRELREFERENCEDINSPATIALSTRUCTURE", ROOM_REFERENCE),
        ] {
            assert_eq!(root(&wire, kind, id), root(&baseline, kind, id));
        }
    }
}

#[test]
fn omitted_and_null_slots_do_not_invent_a_measure_light_unit_or_boolean() {
    let (scene, original) = fixture();
    for null in [false, true] {
        let mut data = original.clone();
        let mut lamp = native_light("illuminance", Value::Null, None);
        if null {
            lamp["unit"] = Value::Null;
        } else {
            lamp.as_object_mut().unwrap().remove("value");
        }
        selected(&mut data, lamp, false);
        data["property_sets"][0]["properties"]
            .as_array_mut()
            .unwrap()
            .pop();
        let wire = read_out(&full_script(scene, &data)).unwrap();
        assert_eq!(property(&wire, "Illuminance").1, "'Author''s input',$,$);");
        assert!(!wire.contains("IFCILLUMINANCEMEASURE("));
        assert!(!wire.contains(".ILLUMINANCEUNIT."));
        assert!(!wire.contains("'ArtificialLighting'"));
    }
    let mut data = original.clone();
    selected(
        &mut data,
        native_light("illuminance", Value::Null, Some("lx")),
        false,
    );
    let wire = read_out(&full_script(scene, &data)).unwrap();
    assert_eq!(
        property(&wire, "Illuminance").1,
        format!("'Author''s input',$,{});", local_lux(&wire, "$"))
    );
    assert!(!wire.contains("IFCILLUMINANCEMEASURE("));

    let mut data = original;
    selected(
        &mut data,
        native_light("illuminance", json!(375.125), None),
        false,
    );
    data["property_sets"][0]["properties"][0]["unit"] = Value::Null;
    let wire = read_out(&full_script(scene, &data)).unwrap();
    assert_eq!(
        property(&wire, "Illuminance").1,
        "'Author''s input',IFCILLUMINANCEMEASURE(375.125),$);"
    );
    assert!(!wire.contains(".ILLUMINANCEUNIT."));
}

#[test]
fn typed_and_legacy_real_values_cannot_take_a_unit_from_another_role() {
    let (scene, base) = fixture();
    for (ty, unit, token) in [
        ("illuminance", "W", "IFCILLUMINANCEMEASURE"),
        ("illuminance", "W/m2", "IFCILLUMINANCEMEASURE"),
        ("illuminance", "m2", "IFCILLUMINANCEMEASURE"),
        ("power", "lx", "IFCPOWERMEASURE"),
        ("real", "klx", "IFCREAL"),
    ] {
        let mut data = base.clone();
        selected(
            &mut data,
            native_light(ty, json!(375.125), Some(unit)),
            false,
        );
        let error = read_out(&full_script(scene, &data))
            .expect_err("incompatible unit must not cast the value");
        assert!(
            error.contains("explicit unit does not match") && error.contains(token),
            "{error}"
        );
    }
    let mut legacy = base;
    selected(
        &mut legacy,
        native_light("real", json!(375.125), None),
        true,
    );
    let wire =
        read_out(&full_script(scene, &legacy)).expect("explicit generic IFC real remains generic");
    assert_eq!(
        property(&wire, "Illuminance").1,
        "'Author''s input',IFCREAL(375.125),$);"
    );
    assert_eq!(
        property(&wire, "ArtificialLighting").1,
        "$,IFCBOOLEAN(.T.),$);"
    );
    assert!(!wire.contains("IFCILLUMINANCEMEASURE("));
    assert!(!wire.contains(".ILLUMINANCEUNIT."));
}

#[test]
fn illuminance_real_preserves_zero_signed_and_large_tokens_without_a_design_rule() {
    let (scene, base) = fixture();
    for (value, token) in [
        (json!(0), "0.0"),
        (json!(-1.125), "-1.125"),
        (json!(9_007_199_254_740_993_i64), "9007199254740993.0"),
    ] {
        let mut data = base.clone();
        selected(&mut data, native_light("illuminance", value, None), false);
        let source = full_script(scene, &data);
        let wire = read_out(&source).expect("exact authored signed IFC REAL");
        assert_eq!(
            property(&wire, "Illuminance").1,
            format!("'Author''s input',IFCILLUMINANCEMEASURE({token}),$);")
        );
        if token == "-1.125" {
            let lossy =
                source.replacen("\"value\":-1.125", "\"value\":-1.125000000000000000001", 1);
            assert_ne!(source, lossy);
            let error = parse_model_data(&lossy).unwrap_err().to_string();
            assert!(
                error.contains("property_sets[0].properties[0].value")
                    && error.contains("without changing its value"),
                "{error}"
            );
        }
    }
}

#[test]
fn raw_illuminance_graph_keeps_the_existing_measure_and_named_unit() {
    let (scene, mut data) = fixture();
    data["ifc_records"] = json!([
        {"entity":"IfcSIUnit","key":"lux","fields":{"UnitType":"ILLUMINANCEUNIT","Name":"LUX","Prefix":"KILO"}},
        {"entity":"IfcPropertySingleValue","key":"light","fields":{"Name":"Illuminance",
            "NominalValue":{"as":"IfcIlluminanceMeasure","value":0.4375},"Unit":{"ref":"lux"}}},
        {"entity":"IfcPropertySet","key":"design","fields":{"GlobalId":SET,"Name":SET_NAME,"HasProperties":[{"ref":"light"}]}},
        {"entity":"IfcRelDefinesByProperties","fields":{"GlobalId":LINK,
            "RelatedObjects":[{"ref":ROOM}],"RelatingPropertyDefinition":{"ref":"design"}}},
    ]);
    let wire = read_out(&full_script(scene, &data)).expect("existing raw route");
    assert_eq!(
        property(&wire, "Illuminance").1,
        format!(
            "$,IFCILLUMINANCEMEASURE(0.4375),{});",
            local_lux(&wire, ".KILO.")
        )
    );
    assert!(!wire.contains("'ArtificialLighting'"));
    let (room, _) = root(&wire, "IFCSPACE", ROOM);
    let (set, _) = root(&wire, "IFCPROPERTYSET", SET);
    assert_eq!(
        root(&wire, "IFCRELDEFINESBYPROPERTIES", LINK).1,
        format!("$,$,$,({room}),{set});")
    );
}
