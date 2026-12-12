use sculta_core::Scene;
use sculta_ifc::{
    export_scene_ifc_with_data,
    model_data::{model_data_schema, parse_model_data},
};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/faceted-curved-room-boundary/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";

fn gid(n: u32) -> String {
    format!("0X{n:020}")
}

fn fixture() -> (&'static str, Value) {
    let (scene, meta) = MODEL.split_once(START).unwrap();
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

fn row(meta: &mut Value) -> &mut Value {
    meta["space_boundaries"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|b| b["id"] == gid(32))
        .unwrap()
}

fn raw<'a>(meta: &'a mut Value, key: &str) -> &'a mut Value {
    &mut meta["ifc_records"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|r| r["key"] == key)
        .unwrap()["fields"]
}

fn wire(meta: &Value) -> Result<String, String> {
    let input = format!("{}{START}# {meta}\n{END}\n", fixture().0);
    let parsed = parse_model_data(&input).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &input).map_err(|why| why.to_string())?;
    let bytes = export_scene_ifc_with_data(&scene, &parsed, "faceted-room.ifc")
        .map_err(|why| why.to_string())?;
    Ok(String::from_utf8(bytes).unwrap())
}

fn record<'a>(wire: &'a str, marker: &str) -> (&'a str, &'a str) {
    let row = wire
        .lines()
        .find(|line| line.contains(marker))
        .unwrap_or_else(|| panic!("missing {marker}"));
    (row.split_once('=').unwrap().0, row)
}

fn rejects(meta: &Value, terms: &[&str]) {
    let error = wire(meta).unwrap_err();
    assert!(
        terms.iter().all(|term| error.contains(term)),
        "wanted {terms:?}; got {error}"
    );
}

#[test]
fn existing_faceted_resource_is_attached_to_the_original_first_level_boundary() {
    let (_, input) = fixture();
    let out = wire(&input).unwrap();
    let (faceted, _) = record(&out, "=IFCFACEBASEDSURFACEMODEL(");
    let (connection, _) = record(
        &out,
        &format!("=IFCCONNECTIONSURFACEGEOMETRY({faceted},$);"),
    );
    let (room, _) = record(&out, &format!("=IFCSPACE('{}',", gid(4)));
    let (wall, _) = record(&out, &format!("=IFCWALL('{}',", gid(5)));
    let (_, first) = record(
        &out,
        &format!("=IFCRELSPACEBOUNDARY1STLEVEL('{}',", gid(32)),
    );
    assert!(
        first.ends_with(&format!(
            ",{room},{wall},{connection},.PHYSICAL.,.EXTERNAL.,$);"
        )),
        "{first}"
    );
    let (_, second) = record(
        &out,
        &format!("=IFCRELSPACEBOUNDARY2NDLEVEL('{}',", gid(33)),
    );
    assert!(second.ends_with(",.PHYSICAL.,.EXTERNAL.,$,$);"), "{second}");
    assert_eq!(out.matches("=IFCFACEBASEDSURFACEMODEL(").count(), 1);
    assert_eq!(out.matches("=IFCSURFACEOFLINEAREXTRUSION(").count(), 1);
    assert_eq!(out.matches("=IFCCURVEBOUNDEDPLANE(").count(), 1);
    assert_eq!(out.matches("=IFCPOLYGONALFACESET(").count(), 4);
    assert!(!out.contains("=IFCTRIANGULATEDFACESET("));
    assert!(!out.contains("=IFCOPENINGELEMENT(") && !out.contains("=IFCRELVOIDSELEMENT("));
}

#[test]
fn retains_explicit_face_order_and_exact_shared_point_identity() {
    let (_, mut input) = fixture();
    raw(&mut input, "faceted-space-face-set")["CfsFaces"]
        .as_array_mut()
        .unwrap()
        .reverse();
    let out = wire(&input).unwrap();
    let faces = out
        .lines()
        .filter(|x| x.contains("=IFCFACE(("))
        .map(|line| line.split_once('=').unwrap().0)
        .collect::<Vec<_>>();
    assert_eq!(faces.len(), 2);
    let loops = out
        .lines()
        .filter_map(|line| {
            line.split_once("=IFCPOLYLOOP((").map(|(_, tail)| {
                tail.strip_suffix("));")
                    .unwrap()
                    .split(',')
                    .collect::<Vec<_>>()
            })
        })
        .collect::<Vec<_>>();
    assert_eq!(loops.len(), 2);
    assert_eq!(loops[0][1], loops[1][0]);
    assert_eq!(loops[0][2], loops[1][3]);
    let (_, set) = record(&out, "=IFCCONNECTEDFACESET(");
    assert!(
        set.ends_with(&format!("(({},{}));", faces[1], faces[0])),
        "{set}"
    );
}

#[test]
fn existing_extruded_logical_and_raw_paths_still_export_independently() {
    let (_, original) = fixture();
    let mut input = original.clone();
    row(&mut input)["connection_geometry_ref"] = json!({"ref":"curved-interface"});
    let out = wire(&input).unwrap();
    let (extrusion, _) = record(&out, "=IFCSURFACEOFLINEAREXTRUSION(");
    let (old_conn, _) = record(
        &out,
        &format!("=IFCCONNECTIONSURFACEGEOMETRY({extrusion},$);"),
    );
    let (_, first) = record(
        &out,
        &format!("=IFCRELSPACEBOUNDARY1STLEVEL('{}',", gid(32)),
    );
    assert!(
        first.ends_with(&format!(",{old_conn},.PHYSICAL.,.EXTERNAL.,$);")),
        "{first}"
    );
    for nil in [None, Some(Value::Null)] {
        let mut input = original.clone();
        if let Some(value) = nil {
            row(&mut input)["connection_geometry_ref"] = value;
        } else {
            row(&mut input)
                .as_object_mut()
                .unwrap()
                .remove("connection_geometry_ref");
        }
        let out = wire(&input).unwrap();
        let (_, first) = record(
            &out,
            &format!("=IFCRELSPACEBOUNDARY1STLEVEL('{}',", gid(32)),
        );
        assert!(first.ends_with(",$,.PHYSICAL.,.EXTERNAL.,$);"), "{first}");
        assert_eq!(out.matches("=IFCFACEBASEDSURFACEMODEL(").count(), 1);
    }
    let mut input = original;
    input["space_boundaries"]
        .as_array_mut()
        .unwrap()
        .retain(|row| row["id"] != gid(32));
    input["ifc_records"].as_array_mut().unwrap().push(json!({
        "entity":"IfcRelSpaceBoundary1stLevel","fields":{
            "GlobalId":gid(32),"Name":"1stLevel","RelatingSpace":{"ref":gid(4)},
            "RelatedBuildingElement":{"ref":gid(5)},"ConnectionGeometry":{"ref":"faceted-interface"},
            "PhysicalOrVirtualBoundary":"PHYSICAL","InternalOrExternalBoundary":"EXTERNAL"
        }
    }));
    let out = wire(&input).unwrap();
    let (faceted, _) = record(&out, "=IFCFACEBASEDSURFACEMODEL(");
    let (connection, _) = record(
        &out,
        &format!("=IFCCONNECTIONSURFACEGEOMETRY({faceted},$);"),
    );
    let (_, first) = record(
        &out,
        &format!("=IFCRELSPACEBOUNDARY1STLEVEL('{}',", gid(32)),
    );
    assert!(first.ends_with(&format!(",{connection},.PHYSICAL.,.EXTERNAL.,$);")));
}

#[test]
fn refuses_nonphysical_nonfirst_or_combined_generated_geometry_on_the_new_path() {
    let (_, original) = fixture();
    let mut input = original.clone();
    row(&mut input)["kind"] = json!("NOTDEFINED");
    rejects(
        &input,
        &[
            ".SurfaceOnRelatingElement",
            "requires a PHYSICAL first-level",
        ],
    );
    let mut input = original.clone();
    row(&mut input)["level"] = json!("second");
    rejects(
        &input,
        &["connection_geometry_ref", "requires explicit level: first"],
    );
    let mut input = original;
    row(&mut input)["polygon"] = json!([[0, 0, 0], [1, 0, 0], [1, 0, 1]]);
    rejects(
        &input,
        &["connection_geometry_ref", "cannot combine with polygon"],
    );
}

#[test]
fn rejects_authored_element_side_unknown_alias_and_wrong_class_without_fallback() {
    let (_, original) = fixture();
    let mut input = original.clone();
    raw(&mut input, "faceted-interface")["SurfaceOnRelatedElement"] =
        json!({"ref":"authored-faceted-space-side"});
    rejects(
        &input,
        &[
            ".SurfaceOnRelatedElement",
            "only the authored relating space-side",
        ],
    );
    let mut input = original.clone();
    row(&mut input)["connection_geometry_ref"] = json!({"ref":"unknown"});
    rejects(
        &input,
        &["connection_geometry_ref", "unknown authored IFC record"],
    );
    let mut input = original;
    raw(&mut input, "faceted-interface")["SurfaceOnRelatingElement"] =
        json!({"ref":"faceted-space-face-set"});
    rejects(
        &input,
        &[
            ".SurfaceOnRelatingElement",
            "IfcConnectedFaceSet",
            "IfcFaceBasedSurfaceModel",
        ],
    );
}

#[test]
fn typed_path_still_requires_an_encodable_raw_face_graph() {
    let (_, original) = fixture();
    let mut input = original.clone();
    raw(&mut input, "authored-faceted-space-side")["FbsmFaces"] = json!([]);
    rejects(&input, &["FbsmFaces"]);
    let mut input = original.clone();
    raw(&mut input, "faceted-space-face-set")["CfsFaces"] = json!([{"ref":"facet-ring-0"}]);
    rejects(&input, &["CfsFaces", "IfcPolyLoop", "IfcFace"]);
    let mut input = original;
    raw(&mut input, "facet-ring-0")["Polygon"] =
        json!([{"ref":"facet-point-0"},{"ref":"facet-point-1"}]);
    rejects(&input, &["Polygon"]);
}

#[test]
fn compiled_schema_describes_the_explicit_first_level_faceted_route() {
    let parsed: Value = serde_json::from_str(model_data_schema()).unwrap();
    let field = &parsed["$defs"]["spaceBoundary"]["properties"]["connection_geometry_ref"];
    let descr = field["description"].as_str().unwrap();
    assert!(
        descr.contains("IfcSurfaceOfLinearExtrusion")
            && descr.contains("For first level")
            && descr.contains("IfcFaceBasedSurfaceModel for a PHYSICAL boundary")
            && descr.contains("Leave the related-element side omitted or null")
    );
    assert_eq!(field["anyOf"][1]["type"], "null");
}
