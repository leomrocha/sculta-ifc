use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const FIXTURE: &str = include_str!("fixtures/realized-contact-loops/connection.sculta");
const BEGIN: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";
const RELATION: &str = "0C00000000000000000020";
const INTERFERENCE: &str = "0C00000000000000000021";
const POINT: &str = "0C00000000000000000022";
const CURVE: &str = "0C00000000000000000023";
const SURFACE: &str = "0C00000000000000000024";
const RELATING: &str = "0C00000000000000000004";
const RELATED: &str = "0C00000000000000000005";
const REALIZER: &str = "0C00000000000000000006";
const VOLUME_FIELD: &str = "connection_volume_ref";
const ALIAS: &str = "contact-volume";
const DESCRIPTION: &str = "Explicit local-frame contact volume for this mounting joint";

fn reference(key: &str) -> Value {
    json!({"ref": key})
}

fn record(key: &str, class: &str, fields: Value) -> Value {
    json!({"key": key, "entity": class, "fields": fields})
}

fn fixture(dual: bool) -> (String, Value, Value) {
    let (script, data) = FIXTURE.split_once(BEGIN).unwrap();
    let comment = data
        .split_once(END)
        .unwrap()
        .0
        .lines()
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    let mut data: Value = serde_json::from_str(&comment).unwrap();
    let relation = data["realizing_element_connections"][0]
        .as_object_mut()
        .unwrap();
    assert_eq!(relation["id"], RELATION);
    let surface = relation.remove("connection_surface_geometry").unwrap();
    relation.insert("description".to_owned(), json!(DESCRIPTION));
    let plate = data["objects"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|obj| obj["id"] == RELATED)
        .unwrap();
    assert_eq!(plate["placement"]["origin"], json!([0, 0, 0.25]));
    plate["placement"]["origin"][2] = json!(0.125);
    let mark = "plate=box(2,2,.25,z0=0) | move(1,1,.25)";
    assert_eq!(script.matches(mark).count(), 1);
    let script = script.replacen(mark, "plate=box(2,2,.25,z0=0) | move(1,1,.125)", 1);

    let mut volume = json!({"VolumeOnRelatingElement": reference("a-contact-solid")});
    if dual {
        volume["VolumeOnRelatedElement"] = reference("b-contact-solid");
    }
    let solid = |position: &str| {
        json!({
            "SweptArea": reference("contact-profile"),
            "Position": reference(position),
            "ExtrudedDirection": reference("direction"),
            "Depth": 0.125,
        })
    };
    data["ifc_records"] = json!([
        record(
            "contact-profile",
            "IfcRectangleProfileDef",
            json!({"ProfileType": "AREA", "XDim": 0.375, "YDim": 0.25}),
        ),
        record(
            "direction",
            "IfcDirection",
            json!({"DirectionRatios": [0, 0, 1]}),
        ),
        record(
            "a-contact-origin",
            "IfcCartesianPoint",
            json!({"Coordinates": [0.5, 0.375, 0.125]}),
        ),
        record(
            "a-contact-frame",
            "IfcAxis2Placement3D",
            json!({"Location": reference("a-contact-origin")}),
        ),
        record(
            "a-contact-solid",
            "IfcExtrudedAreaSolid",
            solid("a-contact-frame"),
        ),
        record(
            "b-contact-origin",
            "IfcCartesianPoint",
            json!({"Coordinates": [0.5, 0.375, 0]}),
        ),
        record(
            "b-contact-frame",
            "IfcAxis2Placement3D",
            json!({"Location": reference("b-contact-origin")}),
        ),
        record(
            "b-contact-solid",
            "IfcExtrudedAreaSolid",
            solid("b-contact-frame"),
        ),
        record(ALIAS, "IfcConnectionVolumeGeometry", volume),
    ]);
    (script, data, surface)
}

fn export(script: &str, data: &Value) -> Result<String, String> {
    let source = format!("{script}{BEGIN}# {data}\n{END}\n");
    let metadata = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let output = export_scene_ifc_with_data(&scene, &metadata, "realized-volume.ifc")
        .map_err(|why| why.to_string())?;
    Ok(String::from_utf8(output).unwrap())
}

fn row<'a>(wire: &'a str, marker: &str) -> (&'a str, &'a str) {
    let mut matches = wire.lines().filter_map(|line| line.split_once(marker));
    let result = matches.next().unwrap_or_else(|| panic!("missing {marker}"));
    assert!(matches.next().is_none(), "duplicate {marker}");
    result
}

fn root_row<'a>(wire: &'a str, class: &str, id: &str) -> (&'a str, &'a str) {
    row(wire, &format!("={class}('{id}',"))
}

fn step(id: &str) -> u64 {
    id.strip_prefix('#').unwrap().parse().unwrap()
}

fn relation_wire<'a>(wire: &'a str, id: &str, name: &str, geometry: &str) -> &'a str {
    let (a, _) = root_row(wire, "IFCSLAB", RELATING);
    let (b, _) = root_row(wire, "IFCPLATE", RELATED);
    let (pin, _) = root_row(wire, "IFCMECHANICALFASTENER", REALIZER);
    let (id, tail) = root_row(wire, "IFCRELCONNECTSWITHREALIZINGELEMENTS", id);
    assert_eq!(
        tail,
        format!("$,'{name}','{DESCRIPTION}',{geometry},{a},{b},({pin}),'Author contact');")
    );
    id
}

fn spf_records(wire: &str) -> BTreeMap<u64, String> {
    let data = wire.split_once("\nDATA;\n").unwrap().1;
    data.lines()
        .take_while(|line| *line != "ENDSEC;")
        .map(|line| {
            let (id, args) = line.split_once('=').unwrap();
            let mut args = args.to_owned();
            if let Some((class, fields)) = args.split_once("('") {
                if matches!(
                    class,
                    "IFCPROPERTYSET" | "IFCRELDEFINESBYPROPERTIES" | "IFCRELDECLARES"
                ) {
                    let (_, after_guid) = fields.split_once('\'').unwrap();
                    args = format!("{class}('<generated>'{after_guid}");
                }
            }
            (step(id), args)
        })
        .collect()
}

fn assert_one_field_delta(omitted: &str, supplied: &str, relation_step: &str, volume: &str) {
    let mut before = spf_records(omitted);
    let with = spf_records(supplied);
    let index = step(relation_step);
    let old = before.get_mut(&index).unwrap();
    let needle = format!("'{DESCRIPTION}',$,");
    assert!(old.contains(&needle));
    *old = old.replacen(&needle, &format!("'{DESCRIPTION}',{volume},"), 1);
    assert_eq!(before, with);
}

fn existing_volume(wire: &str, dual: bool) -> &str {
    let (volume, slots) = row(wire, "=IFCCONNECTIONVOLUMEGEOMETRY(");
    let (a_origin, _) = row(wire, "=IFCCARTESIANPOINT((0.5,0.375,0.125));");
    let (b_origin, _) = row(wire, "=IFCCARTESIANPOINT((0.5,0.375,0.0));");
    let (a_frame, _) = row(wire, &format!("=IFCAXIS2PLACEMENT3D({a_origin},$,$);"));
    let (b_frame, _) = row(wire, &format!("=IFCAXIS2PLACEMENT3D({b_origin},$,$);"));
    let (profile, _) = row(wire, "=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,0.375,0.25);");
    let solid = |frame: &str| {
        let marker = format!("=IFCEXTRUDEDAREASOLID({profile},{frame},");
        let (id, suffix) = row(wire, &marker);
        let (direction, depth) = suffix.split_once(',').unwrap();
        assert_eq!(depth, "0.125);");
        assert!(wire.contains(&format!("{direction}=IFCDIRECTION((0.0,0.0,1.0));")));
        id
    };
    let a = solid(a_frame);
    let b = solid(b_frame);
    assert_ne!(a, b);
    assert_eq!(slots, format!("{a},{});", if dual { b } else { "$" }));
    assert_eq!(wire.matches("=IFCEXTRUDEDAREASOLID(").count(), 2);
    assert!(!wire.contains("=IFCMATERIAL("));
    volume
}

#[test]
fn attaches_the_exact_authored_dual_or_unilateral_volume_with_one_field_delta() {
    for dual in [false, true] {
        let (script, mut data, _) = fixture(dual);
        let omitted = export(&script, &data).unwrap();
        relation_wire(&omitted, RELATION, "Authored pin connection", "$");
        data["realizing_element_connections"][0][VOLUME_FIELD] = reference(ALIAS);
        let attached = export(&script, &data).unwrap();
        let volume = existing_volume(&attached, dual);
        let relationship = relation_wire(&attached, RELATION, "Authored pin connection", volume);
        assert_one_field_delta(&omitted, &attached, relationship, volume);
    }
}

#[test]
fn omitted_and_null_keep_the_existing_volume_unattached() {
    let (script, mut data, _) = fixture(true);
    let omitted = export(&script, &data).unwrap();
    data["realizing_element_connections"][0][VOLUME_FIELD] = Value::Null;
    let null = export(&script, &data).unwrap();
    assert_eq!(spf_records(&omitted), spf_records(&null));
    relation_wire(&null, RELATION, "Authored pin connection", "$");
    existing_volume(&null, true);
}

#[test]
fn mixed_geometry_keeps_legacy_fields_and_authored_step_allocation() {
    let (script, mut data, mut surface) = fixture(true);
    let r = data["realizing_element_connections"][0].clone();
    let mut point = r.clone();
    point["id"] = json!(POINT);
    point["name"] = json!("Authored point control");
    point["connection_geometry"] = json!({
        "point_on_relating_element": [0.5, 0.375, 0.125],
        "point_on_related_element": [0.5, 0.375, 0],
    });
    point[VOLUME_FIELD] = Value::Null;

    let mut curve = r.clone();
    curve["id"] = json!(CURVE);
    curve["name"] = json!("Authored curve control");
    curve["connection_curve_geometry"] = json!({
        "curve_on_relating_element": [[0.3125, 0.375, 0.125], [0.6875, 0.375, 0.125]],
        "curve_on_related_element": [[0.3125, 0.375, 0], [0.6875, 0.375, 0]],
    });
    let side = &mut surface["surface_on_relating_element"];
    for point in side["polygon"].as_array_mut().unwrap() {
        point[2] = json!(0.125);
    }
    for inner in side["inner_boundaries"].as_array_mut().unwrap() {
        for point in inner.as_array_mut().unwrap() {
            point[2] = json!(0.125);
        }
    }
    let mut planar = r.clone();
    planar["id"] = json!(SURFACE);
    planar["name"] = json!("Authored surface control");
    planar["connection_surface_geometry"] = surface;
    data["realizing_element_connections"] = json!([point, r, curve, planar]);

    let omitted = export(&script, &data).unwrap();
    data["realizing_element_connections"][1][VOLUME_FIELD] = reference(ALIAS);
    let attached = export(&script, &data).unwrap();
    let (p, _) = row(&attached, "=IFCCONNECTIONPOINTGEOMETRY(");
    let (c, _) = row(&attached, "=IFCCONNECTIONCURVEGEOMETRY(");
    let (s, _) = row(&attached, "=IFCCONNECTIONSURFACEGEOMETRY(");
    let (v, _) = row(&attached, "=IFCCONNECTIONVOLUMEGEOMETRY(");
    let r = relation_wire(&attached, RELATION, "Authored pin connection", v);
    let order = [
        relation_wire(&attached, POINT, "Authored point control", p),
        r,
        relation_wire(&attached, CURVE, "Authored curve control", c),
        relation_wire(&attached, SURFACE, "Authored surface control", s),
    ];
    assert!(order.windows(2).all(|pair| step(pair[0]) < step(pair[1])));
    assert_eq!(attached.matches("=IFCCURVEBOUNDEDPLANE(").count(), 2);
    assert_one_field_delta(&omitted, &attached, r, v);
}

#[test]
fn rejects_competing_point_surface_and_curve_and_wrong_alias_or_solid_classes() {
    let (script, mut data, surface) = fixture(true);
    data["realizing_element_connections"][0][VOLUME_FIELD] = reference(ALIAS);
    for (field, value) in [
        (
            "connection_geometry",
            json!({"point_on_relating_element": [0.5, 0.375, 0.125]}),
        ),
        ("connection_surface_geometry", surface),
        (
            "connection_curve_geometry",
            json!({"curve_on_relating_element": [[0.3125, 0.375, 0.125], [0.6875, 0.375, 0.125]]}),
        ),
    ] {
        let mut mixed = data.clone();
        mixed["realizing_element_connections"][0][field] = value;
        let err = export(&script, &mixed).unwrap_err();
        assert!(
            err.contains("realizing_element_connections[0].connection_volume_ref")
                && err.contains("mutually exclusive"),
            "{err}"
        );
    }
    for (key, detail) in [
        ("Contact-volume", "unknown authored IFC record reference"),
        ("direction", "has IFC class IfcDirection; expected authored"),
        (RELATING, "has IFC class IfcSlab; expected authored"),
    ] {
        let mut wrong = data.clone();
        wrong["realizing_element_connections"][0][VOLUME_FIELD] = reference(key);
        let err = export(&script, &wrong).unwrap_err();
        assert!(
            err.contains("realizing_element_connections[0].connection_volume_ref")
                && err.contains("IfcConnectionVolumeGeometry")
                && err.contains(detail),
            "{err}"
        );
    }
    let volume = &mut data["ifc_records"][8]["fields"];
    volume["VolumeOnRelatedElement"] = reference("direction");
    assert!(export(&script, &data)
        .unwrap_err()
        .contains("VolumeOnRelatedElement"));
    let volume = data["ifc_records"][8]["fields"].as_object_mut().unwrap();
    volume.remove("VolumeOnRelatedElement");
    volume.remove("VolumeOnRelatingElement");
    assert!(export(&script, &data)
        .unwrap_err()
        .contains("VolumeOnRelatingElement"));
}

#[test]
fn raw_and_existing_interference_use_their_own_authored_geometry_slots() {
    let (script, mut data, _) = fixture(true);
    data["element_interferences"] = json!([{
        "id": INTERFERENCE,
        "relating_id": RELATING,
        "related_id": RELATED,
        "implied_order": "unknown",
        "interference_volume_ref": reference(ALIAS),
    }]);
    let native = export(&script, &data).unwrap();
    relation_wire(&native, RELATION, "Authored pin connection", "$");
    data.as_object_mut()
        .unwrap()
        .remove("realizing_element_connections");
    data["ifc_records"].as_array_mut().unwrap().push(record(
        "raw-realization",
        "IfcRelConnectsWithRealizingElements",
        json!({
            "GlobalId": RELATION,
            "Name": "Authored pin connection",
            "Description": DESCRIPTION,
            "ConnectionGeometry": reference(ALIAS),
            "RelatingElement": reference(RELATING),
            "RelatedElement": reference(RELATED),
            "RealizingElements": [reference(REALIZER)],
            "ConnectionType": "Author contact",
        }),
    ));
    let raw = export(&script, &data).unwrap();
    let raw_volume = existing_volume(&raw, true);
    relation_wire(&raw, RELATION, "Authored pin connection", raw_volume);
    for wire in [&native, &raw] {
        let volume = existing_volume(wire, true);
        let (a, _) = root_row(wire, "IFCSLAB", RELATING);
        let (b, _) = root_row(wire, "IFCPLATE", RELATED);
        let (_, interference) = root_row(wire, "IFCRELINTERFERESELEMENTS", INTERFERENCE);
        assert_eq!(interference, format!("$,$,$,{a},{b},{volume},$,.U.,$);"));
        assert_eq!(
            wire.matches("=IFCRELCONNECTSWITHREALIZINGELEMENTS(")
                .count(),
            1
        );
    }
}

#[test]
fn compiled_schema_keeps_volume_optional_and_interference_uses_its_own_field() {
    let schema: Value = serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let forms = &schema["$defs"]["realizingElementConnection"];
    assert_eq!(forms["additionalProperties"], false);
    let keys = forms["required"].as_array().unwrap();
    assert!(!keys.iter().any(|name| name == VOLUME_FIELD));
    assert_eq!(
        forms["properties"][VOLUME_FIELD]["anyOf"],
        json!([
            {"$ref": "#/$defs/widePropertyReferenceTarget"},
            {"type": "null"},
        ])
    );
    let groups = forms["not"]["anyOf"].as_array().unwrap();
    for field in [
        "connection_geometry",
        "connection_surface_geometry",
        "connection_curve_geometry",
    ] {
        let pair = groups
            .iter()
            .find(|group| group["required"] == json!([field, VOLUME_FIELD]))
            .unwrap();
        assert_eq!(pair["properties"][field]["type"], "object");
        assert_eq!(pair["properties"][VOLUME_FIELD]["type"], "object");
    }
    assert_eq!(
        schema["$defs"]["elementConnection"]["properties"][VOLUME_FIELD]["anyOf"],
        forms["properties"][VOLUME_FIELD]["anyOf"]
    );
    let interference = &schema["$defs"]["elementInterference"]["properties"];
    assert!(interference.get("interference_volume_ref").is_some());
    assert!(interference.get(VOLUME_FIELD).is_none());
}

const DIRECT: &str = "0C00000000000000000270";
const DIRECT_POINT: &str = "0C00000000000000000271";
const DIRECT_CURVE: &str = "0C00000000000000000272";
const DIRECT_SURFACE: &str = "0C00000000000000000273";
const DIRECT_RAW: &str = "0C00000000000000000274";

fn direct_duct_fixture(dual: bool) -> (String, Value, Value) {
    let (script, mut data, surface) = fixture(dual);
    let objects = data["objects"].as_array_mut().unwrap();
    for (guid, class, name) in [
        (RELATING, "IfcDuctSegment", "Authored duct segment"),
        (RELATED, "IfcDiscreteAccessory", "Authored duct support"),
    ] {
        let obj = objects.iter_mut().find(|row| row["id"] == guid).unwrap();
        obj["ifc_class"] = json!(class);
        obj["name"] = json!(name);
    }
    data["element_connections"] = json!([{
        "id":DIRECT,"relating_id":RELATING,"related_id":RELATED,
        "name":"Authored duct contact","description":DESCRIPTION
    }]);
    (script, data, surface)
}

fn direct_wire<'a>(wire: &'a str, guid: &str, name: &str, geometry: &str) -> &'a str {
    let (a, _) = root_row(wire, "IFCDUCTSEGMENT", RELATING);
    let (b, _) = root_row(wire, "IFCDISCRETEACCESSORY", RELATED);
    let (id, tail) = root_row(wire, "IFCRELCONNECTSELEMENTS", guid);
    assert_eq!(
        tail,
        format!("$,'{name}','{DESCRIPTION}',{geometry},{a},{b});")
    );
    id
}

#[test]
fn direct_duct_volume_only_reuses_the_required_and_optional_local_solids() {
    for dual in [false, true] {
        let (script, mut data, _) = direct_duct_fixture(dual);
        data.as_object_mut()
            .unwrap()
            .remove("realizing_element_connections");
        let omitted = export(&script, &data).unwrap();
        data["element_connections"][0][VOLUME_FIELD] = Value::Null;
        let null = export(&script, &data).unwrap();
        assert_eq!(spf_records(&omitted), spf_records(&null));
        direct_wire(&omitted, DIRECT, "Authored duct contact", "$");
        data["element_connections"][0][VOLUME_FIELD] = reference(ALIAS);
        let attached = export(&script, &data).unwrap();
        let volume = existing_volume(&attached, dual);
        let id = direct_wire(&attached, DIRECT, "Authored duct contact", volume);
        assert_one_field_delta(&omitted, &attached, id, volume);
        assert_eq!(attached.matches("=IFCRELCONNECTSELEMENTS(").count(), 1);
        assert!(!attached.contains("=IFCRELCONNECTSWITHREALIZINGELEMENTS("));
    }
}

#[test]
fn direct_volume_keeps_order_and_all_existing_relation_scopes() {
    let (script, mut data, mut surface) = direct_duct_fixture(true);
    let mut point = data["element_connections"][0].clone();
    point["id"] = json!(DIRECT_POINT);
    point["name"] = json!("Authored direct point");
    point["connection_point_geometry"] = json!({"point_on_relating_element":[0.375,0.75,0.125]});
    let mut curve = data["element_connections"][0].clone();
    curve["id"] = json!(DIRECT_CURVE);
    curve["name"] = json!("Authored direct curve");
    curve["connection_curve_geometry"] =
        json!({"curve_on_relating_element":[[0.3125,0.375,0.125],[0.6875,0.375,0.125]]});
    let side = &mut surface["surface_on_relating_element"];
    for point in side["polygon"].as_array_mut().unwrap() {
        point[2] = json!(0.125);
    }
    for inner in side["inner_boundaries"].as_array_mut().unwrap() {
        for point in inner.as_array_mut().unwrap() {
            point[2] = json!(0.125);
        }
    }
    let mut planar = data["element_connections"][0].clone();
    planar["id"] = json!(DIRECT_SURFACE);
    planar["name"] = json!("Authored direct surface");
    planar["connection_geometry"] = surface;
    let direct = data["element_connections"][0].clone();
    data["element_connections"] = json!([point, direct, curve, planar]);
    data["realizing_element_connections"][0][VOLUME_FIELD] = reference(ALIAS);
    data["element_interferences"] = json!([{
        "id":INTERFERENCE,"relating_id":RELATING,"related_id":RELATED,
        "implied_order":"unknown","interference_volume_ref":reference(ALIAS)
    }]);
    data["ifc_records"].as_array_mut().unwrap().push(record(
        "another-direct",
        "IfcRelConnectsElements",
        json!({"GlobalId":DIRECT_RAW,"Name":"Separately authored direct",
            "Description":DESCRIPTION,"RelatingElement":reference(RELATING),
            "RelatedElement":reference(RELATED),"ConnectionGeometry":reference(ALIAS)}),
    ));
    let omitted = export(&script, &data).unwrap();
    data["element_connections"][1][VOLUME_FIELD] = reference(ALIAS);
    let attached = export(&script, &data).unwrap();
    let volume = existing_volume(&attached, true);
    let (point, _) = row(&attached, "=IFCCONNECTIONPOINTGEOMETRY(");
    let (curve, _) = row(&attached, "=IFCCONNECTIONCURVEGEOMETRY(");
    let (surface, _) = row(&attached, "=IFCCONNECTIONSURFACEGEOMETRY(");
    let id = direct_wire(&attached, DIRECT, "Authored duct contact", volume);
    let order = [
        direct_wire(&attached, DIRECT_POINT, "Authored direct point", point),
        id,
        direct_wire(&attached, DIRECT_CURVE, "Authored direct curve", curve),
        direct_wire(
            &attached,
            DIRECT_SURFACE,
            "Authored direct surface",
            surface,
        ),
    ];
    assert!(order.windows(2).all(|pair| step(pair[0]) < step(pair[1])));
    assert_eq!(attached.matches("=IFCRELCONNECTSELEMENTS(").count(), 5);
    assert_eq!(
        attached
            .matches("=IFCRELCONNECTSWITHREALIZINGELEMENTS(")
            .count(),
        1
    );
    assert_eq!(attached.matches("=IFCRELINTERFERESELEMENTS(").count(), 1);
    direct_wire(&attached, DIRECT_RAW, "Separately authored direct", volume);
    assert_one_field_delta(&omitted, &attached, id, volume);
}

#[test]
fn direct_volume_refuses_the_wrong_fields_aliases_and_endpoint_roles() {
    let (script, mut data, surface) = direct_duct_fixture(true);
    data["element_connections"][0][VOLUME_FIELD] = reference(ALIAS);
    for (field, value) in [
        (
            "connection_point_geometry",
            json!({"point_on_relating_element":[0.5,0.375,0.125]}),
        ),
        (
            "connection_curve_geometry",
            json!({"curve_on_relating_element":[[0.3125,0.375,0.125],[0.6875,0.375,0.125]]}),
        ),
        ("connection_geometry", surface),
    ] {
        let mut wrong = data.clone();
        wrong["element_connections"][0][field] = value;
        let err = export(&script, &wrong).unwrap_err();
        assert!(
            err.contains("element_connections[0].connection_volume_ref")
                && err.contains("mutually exclusive"),
            "{err}"
        );
    }
    for (key, reason) in [
        (" ", "must not be blank"),
        ("Contact-volume", "unknown authored IFC record reference"),
        ("direction", "has IFC class IfcDirection; expected authored"),
        (RELATING, "has IFC class IfcDuctSegment; expected authored"),
    ] {
        let mut wrong = data.clone();
        wrong["element_connections"][0][VOLUME_FIELD] = reference(key);
        let err = export(&script, &wrong).unwrap_err();
        assert!(
            err.contains("element_connections[0].connection_volume_ref") && err.contains(reason),
            "{err}"
        );
    }
    let mut wrong = data.clone();
    wrong["ifc_records"][8]["fields"]["VolumeOnRelatedElement"] = reference("direction");
    assert!(export(&script, &wrong)
        .unwrap_err()
        .contains("VolumeOnRelatedElement"));
    let mut wrong = data.clone();
    wrong["ifc_records"][8]["fields"]
        .as_object_mut()
        .unwrap()
        .remove("VolumeOnRelatingElement");
    assert!(export(&script, &wrong)
        .unwrap_err()
        .contains("VolumeOnRelatingElement"));
    data["element_connections"][0]["related_id"] = json!(RELATING);
    assert!(export(&script, &data)
        .unwrap_err()
        .contains("IfcRelConnectsElements.NoSelfReference"));
}

#[test]
fn compiled_direct_schema_adds_the_optional_volume_and_three_pair_exclusions() {
    let schema: Value = serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let direct = &schema["$defs"]["elementConnection"];
    let keys = direct["required"].as_array().unwrap();
    assert!(!keys.iter().any(|key| key == VOLUME_FIELD));
    assert_eq!(
        direct["properties"][VOLUME_FIELD]["anyOf"],
        json!([{"$ref":"#/$defs/widePropertyReferenceTarget"},{"type":"null"}])
    );
    let pairs = direct["not"]["anyOf"].as_array().unwrap();
    assert_eq!(pairs.len(), 6);
    for field in [
        "connection_geometry",
        "connection_curve_geometry",
        "connection_point_geometry",
    ] {
        let pair = pairs
            .iter()
            .find(|p| p["required"] == json!([field, VOLUME_FIELD]))
            .unwrap();
        assert_eq!(pair["properties"][VOLUME_FIELD]["type"], "object");
        assert_eq!(pair["properties"][field]["type"], "object");
    }
}
