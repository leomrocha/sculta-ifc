use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/curved-first-level-boundary/model.sculta");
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

fn curved(meta: &mut Value) -> &mut Value {
    &mut meta["space_boundaries"][1]
}

fn raw<'a>(meta: &'a mut Value, key: &str) -> &'a mut Value {
    &mut meta["ifc_records"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["key"] == key)
        .unwrap()["fields"]
}

fn write(meta: &Value) -> Result<String, String> {
    let input = format!("{}{START}# {meta}\n{END}\n", fixture().0);
    let meta = parse_model_data(&input).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &input).map_err(|why| why.to_string())?;
    let result =
        export_scene_ifc_with_data(&scene, &meta, "curve.ifc").map_err(|why| why.to_string())?;
    Ok(String::from_utf8(result).unwrap())
}

fn record<'a>(wire: &'a str, class: &str, needle: &str) -> (&'a str, &'a str) {
    let marker = format!("={class}(");
    let line = wire
        .lines()
        .find(|line| line.contains(&marker) && line.contains(needle))
        .unwrap();
    (line.split_once('=').unwrap().0, line)
}

fn rejects(meta: &Value, terms: &[&str]) {
    let error = write(meta).unwrap_err();
    assert!(
        terms.iter().all(|term| error.contains(term)),
        "wanted {terms:?}; got {error}"
    );
}

#[test]
fn links_exact_authored_curved_surface_and_preserves_a_separate_second_level() {
    let (_, mut meta) = fixture();
    raw(&mut meta, "curved-interface")["SurfaceOnRelatedElement"] = Value::Null;
    let wire = write(&meta).unwrap();
    let (surface, _) = record(&wire, "IFCSURFACEOFLINEAREXTRUSION", ",2.5);");
    let (connection, connection_line) = record(
        &wire,
        "IFCCONNECTIONSURFACEGEOMETRY",
        &format!("({surface},$);"),
    );
    let (space, _) = record(&wire, "IFCSPACE", &gid(4));
    let (wall, _) = record(&wire, "IFCWALL", &gid(5));
    let (_, boundary) = record(&wire, "IFCRELSPACEBOUNDARY1STLEVEL", &gid(32));
    assert!(
        boundary.ends_with(&format!(
            ",{space},{wall},{connection},.PHYSICAL.,.EXTERNAL.,$);"
        )),
        "{boundary} {connection_line}"
    );
    let (_, second) = record(&wire, "IFCRELSPACEBOUNDARY2NDLEVEL", &gid(33));
    assert!(second.ends_with(",.PHYSICAL.,.EXTERNAL.,$,$);"));
    assert_eq!(wire.matches("=IFCSURFACEOFLINEAREXTRUSION(").count(), 1);
    assert_eq!(wire.matches("=IFCCURVEBOUNDEDPLANE(").count(), 1);
    assert_eq!(wire.matches("=IFCCONNECTIONSURFACEGEOMETRY(").count(), 2);
    assert!(!wire.contains("=IFCRELVOIDSELEMENT("));
    assert!(!wire.contains("=IFCOPENINGELEMENT("));
}

#[test]
fn leaves_a_supplied_parent_link_intact_without_inventing_a_child_surface() {
    let (_, mut meta) = fixture();
    meta["objects"].as_array_mut().unwrap().push(json!({
        "id":gid(8),"ifc_class":"IfcWindow","name":"Authored separate window"
    }));
    meta["space_boundaries"].as_array_mut().unwrap().insert(
        0,
        json!({
            "id":gid(34),"space_id":gid(4),"element_id":gid(8),"level":"first",
            "kind":"PHYSICAL","exposure":"EXTERNAL","parent_boundary_id":gid(32)
        }),
    );
    let wire = write(&meta).unwrap();
    let (parent, _) = record(&wire, "IFCRELSPACEBOUNDARY1STLEVEL", &gid(32));
    let (win, _) = record(&wire, "IFCWINDOW", &gid(8));
    let (_, child) = record(&wire, "IFCRELSPACEBOUNDARY1STLEVEL", &gid(34));
    assert!(
        child.ends_with(&format!(",{win},$,.PHYSICAL.,.EXTERNAL.,{parent});")),
        "{child}"
    );
    assert!(!wire.contains("=IFCRELFILLSELEMENT("));
}

#[test]
fn null_and_absent_alias_leave_existing_logical_boundary_and_raw_resources_unattached() {
    for null in [false, true] {
        let (_, mut meta) = fixture();
        if null {
            curved(&mut meta)["connection_geometry_ref"] = Value::Null;
        } else {
            curved(&mut meta)
                .as_object_mut()
                .unwrap()
                .remove("connection_geometry_ref");
        }
        let wire = write(&meta).unwrap();
        let (_, boundary) = record(&wire, "IFCRELSPACEBOUNDARY1STLEVEL", &gid(32));
        assert!(boundary.ends_with(",$,.PHYSICAL.,.EXTERNAL.,$);"));
        assert_eq!(wire.matches("=IFCSURFACEOFLINEAREXTRUSION(").count(), 1);
        assert!(record(&wire, "IFCRELSPACEBOUNDARY2NDLEVEL", &gid(33))
            .1
            .contains("'2ndLevel'"));
    }
}

#[test]
fn alias_is_explicit_first_level_only_and_cannot_combine_with_generated_geometry() {
    for nonfirst in [Value::Null, json!("base"), json!("second")] {
        let (_, mut meta) = fixture();
        curved(&mut meta)["level"] = nonfirst;
        rejects(
            &meta,
            &["connection_geometry_ref", "requires explicit level: first"],
        );
    }
    for (field, value) in [
        ("polygon", json!([[0, 0, 0], [1, 0, 0], [1, 0, 1]])),
        ("normal", json!([0, 1, 0])),
        (
            "surface_on_related_element",
            json!({"polygon":[[0,0,0],[1,0,0],[1,0,1]]}),
        ),
    ] {
        let (_, mut meta) = fixture();
        curved(&mut meta)[field] = value;
        rejects(&meta, &["connection_geometry_ref", "cannot combine", field]);
    }
}

#[test]
fn reports_exact_resource_endpoint_type_and_field_errors_without_replacement() {
    let (_, mut meta) = fixture();
    curved(&mut meta)["connection_geometry_ref"]["ref"] = json!(" ");
    rejects(&meta, &["connection_geometry_ref.ref", "nonblank"]);
    curved(&mut meta)["connection_geometry_ref"]["ref"] = json!("unknown");
    rejects(
        &meta,
        &[
            "connection_geometry_ref",
            "unknown authored IFC record",
            "unknown",
        ],
    );
    curved(&mut meta)["connection_geometry_ref"]["ref"] = json!("curve-side");
    rejects(
        &meta,
        &[
            "connection_geometry_ref",
            "expected authored IfcConnectionSurfaceGeometry",
        ],
    );
    curved(&mut meta)["connection_geometry_ref"]["ref"] = json!("curved-interface");
    raw(&mut meta, "curved-interface")["SurfaceOnRelatedElement"] = json!({"ref":"curve-side"});
    rejects(
        &meta,
        &[
            "SurfaceOnRelatedElement",
            "only the authored relating space-side",
        ],
    );
    raw(&mut meta, "curved-interface")["SurfaceOnRelatedElement"] = Value::Null;
    raw(&mut meta, "curved-interface")["SurfaceOnRelatingElement"] = json!({"ref":"open-arc"});
    rejects(
        &meta,
        &[
            "SurfaceOnRelatingElement",
            "expected authored IfcSurfaceOfLinearExtrusion",
        ],
    );
}

#[test]
fn checks_released_required_curve_profile_and_positive_depth_in_selected_surface() {
    let (_, mut meta) = fixture();
    raw(&mut meta, "curve-side")["Depth"] = json!(0);
    rejects(
        &meta,
        &["SurfaceOnRelatingElement.Depth", "DepthGreaterZero"],
    );
    raw(&mut meta, "curve-side")["Depth"] = json!(2.5);
    raw(&mut meta, "open-arc")["ProfileType"] = json!("AREA");
    rejects(
        &meta,
        &["SweptCurve.ProfileType", "SweptCurveType requires CURVE"],
    );
}
