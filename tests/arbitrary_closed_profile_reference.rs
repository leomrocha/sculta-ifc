use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const SLAB: &str = "0N00000000000000000001";

fn authored() -> Value {
    let points = [
        [0.125, -0.25],
        [4.125, -0.25],
        [4.125, 1.75],
        [1.625, 1.75],
        [1.625, 3.75],
        [0.125, 3.75],
        [0.125, -0.25],
    ];
    let refs = (0..points.len())
        .map(|i| json!({"ref":format!("pt-{i}")}))
        .collect::<Vec<_>>();
    let mut records = vec![
        json!({"entity":"IfcExtrudedAreaSolid","key":"sweep",
            "fields":{"SweptArea":{"ref":"profile"},"ExtrudedDirection":{"ref":"up"},"Depth":0.25}}),
        json!({"entity":"IfcArbitraryClosedProfileDef","key":"profile",
            "fields":{"ProfileName":"Authored L slab","ProfileType":"AREA","OuterCurve":{"ref":"line"}}}),
        json!({"entity":"IfcPolyline","key":"line","fields":{"Points":refs}}),
        json!({"entity":"IfcDirection","key":"up","fields":{"DirectionRatios":[0,0,1]}}),
    ];
    records.extend(points.into_iter().enumerate().map(|(i, point)| {
        json!({"entity":"IfcCartesianPoint","key":format!("pt-{i}"),"fields":{"Coordinates":point}})
    }));
    json!({
        "objects":[{"select":{"kind":"part","name":"slab"},"id":SLAB,"ifc_class":"IfcSlab",
            "placement":{"origin":[0.75,-1.25,2.0],"rotation_deg":90},
            "reference_swept_solid":{"ref":"sweep"}}],
        "curve_representations":[{"element_id":SLAB,"identifier":"Axis","curves":[
            {"kind":"IfcPolyline","points":[[-1,0,0],[2,0,0]]}]}],
        "ifc_records":records
    })
}

fn source(metadata: &Value) -> String {
    format!(
        "units(\"m\")\nslab=box(7,6,0.4)\n# sculta-ifc:begin v1\n# {metadata}\n# sculta-ifc:end\n"
    )
}

fn export(source: &str) -> Result<String, String> {
    let model = parse_model_data(source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, source).map_err(|why| why.to_string())?;
    let bytes =
        export_scene_ifc_with_data(&scene, &model, "slab.ifc").map_err(|why| why.to_string())?;
    String::from_utf8(bytes).map_err(|why| why.to_string())
}

#[test]
fn attaches_existing_l_polygon_in_either_authored_winding() {
    for reverse in [false, true] {
        let mut input = authored();
        if reverse {
            input["ifc_records"][2]["fields"]["Points"]
                .as_array_mut()
                .unwrap()
                .reverse();
        }
        let ifc = export(&source(&input)).unwrap();
        assert_eq!(ifc.matches("=IFCARBITRARYCLOSEDPROFILEDEF(").count(), 1);
        assert_eq!(ifc.matches("=IFCEXTRUDEDAREASOLID(").count(), 1);
        assert_eq!(ifc.matches("'Reference','SweptSolid'").count(), 1);
        assert!(ifc.contains("'Body','Tessellation'"));
        assert!(ifc.contains("'Axis'"));
    }
}

#[test]
fn rejects_bad_closure_dimensionality_topology_and_profile_kind_only_when_attached() {
    for (change, expected) in [
        ("open", "must explicitly close"),
        ("repeat", "coincident consecutive authored polygon points"),
        ("3d", "expected exactly two finite coordinates"),
        ("cross", "self-intersecting planar outline"),
        ("curve", "SweptArea.ProfileType"),
    ] {
        let mut input = authored();
        match change {
            "open" => input["ifc_records"][10]["fields"]["Coordinates"] = json!([0.125, -0.5]),
            "repeat" => input["ifc_records"][5]["fields"]["Coordinates"] = json!([0.125, -0.25]),
            "3d" => input["ifc_records"][5]["fields"]["Coordinates"] = json!([4.125, -0.25, 0.0]),
            "cross" => input["ifc_records"][2]["fields"]["Points"]
                .as_array_mut()
                .unwrap()
                .swap(2, 4),
            "curve" => input["ifc_records"][1]["fields"]["ProfileType"] = json!("CURVE"),
            _ => unreachable!(),
        }
        let reason = export(&source(&input)).unwrap_err();
        assert!(reason.contains(expected), "{change}: {reason}");
    }

    let mut input = authored();
    input["objects"][0]
        .as_object_mut()
        .unwrap()
        .remove("reference_swept_solid");
    input["ifc_records"][10]["fields"]["Coordinates"] = json!([0.125, -0.5]);
    let ifc = export(&source(&input)).unwrap();
    assert!(ifc.contains("=IFCARBITRARYCLOSEDPROFILEDEF("));
    assert!(!ifc.contains("'Reference','SweptSolid'"));
}

#[test]
fn fails_inexact_coordinates_only_in_the_explicitly_linked_graph() {
    let input = authored();
    let full = source(&input);
    let literal = "[4.125,-0.25]";
    assert_eq!(full.matches(literal).count(), 1);
    let shifted = full.replace(literal, "[4.125000000000000001,-0.25]");
    let reason = export(&shifted).unwrap_err();
    assert!(
        reason.contains("ifc_records[5].fields.Coordinates[0]: authored decimal"),
        "{reason}"
    );
}
