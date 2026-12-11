use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const A: &str = "0H00000000000000000001";
const B: &str = "0h00000000000000000001";
const SPACE: &str = "0H00000000000000000002";
const INTERFERENCE: &str = "0H00000000000000000003";

fn relation(order: &str) -> Value {
    json!({"id": INTERFERENCE, "relating_id": A, "related_id": B, "implied_order": order})
}

fn export(relations: &[Value]) -> Result<String, String> {
    let data = json!({
        "objects": [
            {"id": A, "ifc_class": "IfcPlate", "select": {"kind": "part", "name": "a"}},
            {"id": B, "ifc_class": "IfcPlate", "select": {"kind": "part", "name": "b"}},
            {"id": SPACE, "ifc_class": "IfcSpace"}
        ],
        "element_interferences": relations,
    });
    let source = format!(
        "units(\"mm\")\na=box(70,50,5,z0=0)\nb=box(60,40,9,z0=3) | move(12,5,0)\n# sculta-ifc:begin v1\n# {}\n# sculta-ifc:end\n",
        serde_json::to_string(&data).unwrap(),
    );
    let data = parse_model_data(&source).map_err(|e| e.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|e| e.to_string())?;
    let bytes =
        export_scene_ifc_with_data(&scene, &data, "interference.ifc").map_err(|e| e.to_string())?;
    String::from_utf8(bytes).map_err(|e| e.to_string())
}

fn find<'a>(spf: &'a str, guid: &str, typ: &str) -> (&'a str, &'a str) {
    let prefix = format!("={typ}('{guid}',");
    spf.lines()
        .find_map(|line| line.split_once(&prefix))
        .unwrap_or_else(|| panic!("missing {prefix}"))
}

#[test]
fn native_interference_preserves_all_logical_states_and_exact_roles() {
    for (order, token) in [("true", ".T."), ("false", ".F."), ("unknown", ".U.")] {
        let mut r = relation(order);
        r["interference_type"] = json!("Author's clash Ω");
        let spf = export(&[r]).unwrap();
        let (a, _) = find(&spf, A, "IFCPLATE");
        let (b, _) = find(&spf, B, "IFCPLATE");
        let (_, actual) = find(&spf, INTERFERENCE, "IFCRELINTERFERESELEMENTS");
        assert_eq!(
            actual,
            format!(r"$,$,$,{a},{b},$,'Author''s clash \X2\03A9\X0\',{token},$);")
        );
    }
}

#[test]
fn native_interference_surfaces_are_optional_and_use_the_correct_wire_slot() {
    let mut r = relation("false");
    for related in [false, true] {
        r["interference_geometry"] = json!({"surface_on_relating_element": {
            "polygon": [[1,2,4],[12,2,4],[12,13,4],[1,13,4]], "normal":[0,0,1]
        }});
        if related {
            r["interference_geometry"]["surface_on_related_element"] = json!({
                "polygon": [[-11,-3,1],[0,-3,1],[0,8,1],[-11,8,1]], "normal":[0,0,1]
            });
        }
        let spf = export(&[r.clone()]).unwrap();
        let (a, _) = find(&spf, A, "IFCPLATE");
        let (b, _) = find(&spf, B, "IFCPLATE");
        let (surface, fields) = spf
            .lines()
            .find_map(|line| line.split_once("=IFCCONNECTIONSURFACEGEOMETRY("))
            .unwrap();
        assert_eq!(fields.ends_with(",$);"), !related);
        assert_eq!(
            spf.matches("=IFCCURVEBOUNDEDPLANE(").count(),
            if related { 2 } else { 1 }
        );
        let (_, actual) = find(&spf, INTERFERENCE, "IFCRELINTERFERESELEMENTS");
        assert_eq!(actual, format!("$,$,$,{a},{b},{surface},$,.F.,$);"));
        assert!(!spf.contains("=IFCBOOLEANRESULT("));
    }
}

#[test]
fn ordinary_overlapping_models_do_not_gain_interference_records() {
    assert!(!export(&[]).unwrap().contains("=IFCRELINTERFERESELEMENTS("));
}

#[test]
fn malformed_interference_roles_identifiers_and_order_are_refused() {
    let mut r = relation("unknown");
    r["related_id"] = json!(A);
    assert!(export(&[r])
        .unwrap_err()
        .contains("IfcRelInterferesElements.NoSelfReference"));
    let mut r = relation("unknown");
    r["related_id"] = json!(SPACE);
    let reason = export(&[r]).unwrap_err();
    assert!(
        reason.contains("element_interferences[0].relating_id")
            && reason.contains("requires an existing IfcSpatialElement"),
        "{reason}"
    );
    let mut r = relation("unknown");
    r["interference_type"] = json!("Ω".repeat(256));
    assert!(export(&[r])
        .unwrap_err()
        .contains("IfcIdentifier allows at most 255 characters"));
    let mut r = relation("unknown");
    r.as_object_mut().unwrap().remove("implied_order");
    assert!(export(&[r])
        .unwrap_err()
        .contains("missing field `implied_order`"));
    assert!(export(&[relation("maybe")])
        .unwrap_err()
        .contains("unknown variant `maybe`"));
}

fn volume_records(related: bool) -> Vec<Value> {
    let mut records = vec![
        json!({"key":"profile","entity":"IfcRectangleProfileDef","fields":{"ProfileType":"AREA","XDim":8,"YDim":4}}),
        json!({"key":"direction","entity":"IfcDirection","fields":{"DirectionRatios":[0,0,1]}}),
        json!({"key":"relating-volume","entity":"IfcExtrudedAreaSolid","fields":{
            "SweptArea":{"ref":"profile"},"ExtrudedDirection":{"ref":"direction"},"Depth":8}}),
        json!({"key":"overlap","entity":"IfcConnectionVolumeGeometry","fields":{
            "VolumeOnRelatingElement":{"ref":"relating-volume"}}}),
    ];
    if related {
        records[3]["fields"]["VolumeOnRelatedElement"] = json!({"ref":"related-volume"});
        records.push(
            json!({"key":"related-volume","entity":"IfcExtrudedAreaSolid","fields":{
            "SweptArea":{"ref":"profile"},"ExtrudedDirection":{"ref":"direction"},"Depth":8}}),
        );
    }
    records
}

fn export_volume(relations: &[Value], raw: Vec<Value>) -> Result<String, String> {
    let data = json!({
        "objects":[
            {"id":A,"ifc_class":"IfcDuctSegment","select":{"kind":"part","name":"a"}},
            {"id":B,"ifc_class":"IfcSlab","select":{"kind":"part","name":"b"}},
            {"id":SPACE,"ifc_class":"IfcSpace"},
            {"id":"0H00000000000000000004","ifc_class":"IfcSpace"}
        ],
        "element_interferences":relations,
        "ifc_records":raw,
    });
    let text = format!("units(\"mm\")\na=box(64,48,32)\nb=box(40,32,8)\n# sculta-ifc:begin v1\n# {data}\n# sculta-ifc:end\n");
    let m = parse_model_data(&text).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &text).map_err(|why| why.to_string())?;
    let data = export_scene_ifc_with_data(&scene, &m, "interference-volume.ifc")
        .map_err(|why| why.to_string())?;
    String::from_utf8(data).map_err(|why| why.to_string())
}

fn volume_relation(id: &str) -> Value {
    json!({"id":id,"relating_id":A,"related_id":B,"implied_order":"unknown",
           "interference_volume_ref":{"ref":"overlap"}})
}

fn row_for<'a>(out: &'a str, text: &str) -> (&'a str, &'a str) {
    let mut rows = out.lines().filter_map(|line| line.split_once(text));
    let row = rows.next().expect("authored STEP row");
    assert!(rows.next().is_none(), "{text}");
    row
}

#[test]
fn attaches_one_exact_existing_volume_with_an_optional_related_slot() {
    for related in [false, true] {
        let wire =
            export_volume(&[volume_relation(INTERFERENCE)], volume_records(related)).unwrap();
        let (volume, args) = row_for(&wire, "=IFCCONNECTIONVOLUMEGEOMETRY(");
        assert_eq!(args.ends_with(",$);"), !related);
        let (a, _) = find(&wire, A, "IFCDUCTSEGMENT");
        let (b, _) = find(&wire, B, "IFCSLAB");
        let (_, actual) = find(&wire, INTERFERENCE, "IFCRELINTERFERESELEMENTS");
        assert_eq!(actual, format!("$,$,$,{a},{b},{volume},$,.U.,$);"));
        assert_eq!(
            wire.matches("=IFCEXTRUDEDAREASOLID(").count(),
            if related { 2 } else { 1 }
        );
    }
}

#[test]
fn mixed_volume_surface_and_geometryless_relations_keep_authored_step_order() {
    let surface_id = "0H00000000000000000005";
    let geometryless_id = "0H00000000000000000006";
    let first = volume_relation(INTERFERENCE);
    let mut middle = relation("false");
    middle["id"] = json!(surface_id);
    middle["interference_geometry"] = json!({"surface_on_relating_element":{
        "polygon":[[1,2,4],[12,2,4],[12,13,4],[1,13,4]],"normal":[0,0,1]
    }});
    let mut last = relation("true");
    last["id"] = json!(geometryless_id);
    let wire = export_volume(&[first, middle, last], volume_records(true)).unwrap();
    let (a, _) = find(&wire, A, "IFCDUCTSEGMENT");
    let (b, _) = find(&wire, B, "IFCSLAB");
    let (volume, _) = row_for(&wire, "=IFCCONNECTIONVOLUMEGEOMETRY(");
    let (surface, _) = row_for(&wire, "=IFCCONNECTIONSURFACEGEOMETRY(");
    let mut ids = Vec::new();
    for (id, geometry, logical) in [
        (INTERFERENCE, volume, ".U."),
        (surface_id, surface, ".F."),
        (geometryless_id, "$", ".T."),
    ] {
        let (step, args) = find(&wire, id, "IFCRELINTERFERESELEMENTS");
        ids.push(step.trim_start_matches('#').parse::<u64>().unwrap());
        assert_eq!(args, format!("$,$,$,{a},{b},{geometry},$,{logical},$);"));
    }
    assert!(ids.windows(2).all(|p| p[0] < p[1]));
    assert_eq!(wire.matches("=IFCRELINTERFERESELEMENTS(").count(), 3);
}

#[test]
fn malformed_or_competing_volume_references_refuse_without_reinterpretation() {
    let mut r = volume_relation(INTERFERENCE);
    r["interference_volume_ref"]["ref"] = json!("direction");
    let why = export_volume(&[r], volume_records(false)).unwrap_err();
    assert!(
        why.contains("IfcConnectionVolumeGeometry") && why.contains("interference_volume_ref"),
        "{why}"
    );
    let mut r = volume_relation(INTERFERENCE);
    r["interference_volume_ref"]["ref"] = json!("missing");
    assert!(export_volume(&[r], volume_records(false))
        .unwrap_err()
        .contains("missing"));
    let mut missing = volume_records(false);
    missing[3]["fields"]
        .as_object_mut()
        .unwrap()
        .remove("VolumeOnRelatingElement");
    let why = export_volume(&[volume_relation(INTERFERENCE)], missing).unwrap_err();
    assert!(why.contains("VolumeOnRelatingElement"), "{why}");
    let mut wrong = volume_records(false);
    wrong[3]["fields"]["VolumeOnRelatedElement"] = json!({"ref":"direction"});
    let why = export_volume(&[volume_relation(INTERFERENCE)], wrong).unwrap_err();
    assert!(why.contains("VolumeOnRelatedElement"), "{why}");
    let mut r = volume_relation(INTERFERENCE);
    r["relating_id"] = json!(SPACE);
    r["related_id"] = json!("0H00000000000000000004");
    let why = export_volume(&[r], volume_records(false)).unwrap_err();
    assert!(why.contains("only two physical IfcElement"), "{why}");
    let mut r = volume_relation(INTERFERENCE);
    r["interference_geometry"] = json!({"surface_on_relating_element":{
        "polygon":[[1,2,4],[12,2,4],[12,13,4],[1,13,4]],"normal":[0,0,1]
    }});
    let why = export_volume(&[r], volume_records(false)).unwrap_err();
    assert!(why.contains("mutually exclusive"), "{why}");
}

#[test]
fn null_volume_does_not_attach_an_unrequested_raw_record() {
    let mut r = volume_relation(INTERFERENCE);
    r["interference_volume_ref"] = Value::Null;
    let wire = export_volume(&[r], volume_records(true)).unwrap();
    let (a, _) = find(&wire, A, "IFCDUCTSEGMENT");
    let (b, _) = find(&wire, B, "IFCSLAB");
    let (_, actual) = find(&wire, INTERFERENCE, "IFCRELINTERFERESELEMENTS");
    assert_eq!(actual, format!("$,$,$,{a},{b},$,$,.U.,$);"));
    row_for(&wire, "=IFCCONNECTIONVOLUMEGEOMETRY(");
}
