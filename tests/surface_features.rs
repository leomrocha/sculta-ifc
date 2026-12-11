use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const A: &str = "0000000000000000000011";
const B: &str = "0000000000000000000012";
const MARK: &str = "0000000000000000000013";
const TREATMENT: &str = "0000000000000000000014";
const STOREY: &str = "0000000000000000000015";
const LINK: &str = "0000000000000000000020";

fn model() -> Value {
    json!({
        "objects": [
            {"id":A,"ifc_class":"IfcPlate","select":{"kind":"part","name":"plate_a"}},
            {"id":B,"ifc_class":"IfcPlate","select":{"kind":"part","name":"plate_b"}},
            {"id":MARK,"ifc_class":"IfcSurfaceFeature","predefined_type":"MARK",
             "tag":"LOC-01","select":{"kind":"part","name":"mark"}},
            {"id":TREATMENT,"ifc_class":"IfcSurfaceFeature","predefined_type":"TREATMENT"},
            {"id":STOREY,"ifc_class":"IfcBuildingStorey"}
        ],
        "relationships": [
            {"kind":"contains","relating_id":STOREY,"related_ids":[A,B]},
            {"id":LINK,"kind":"adheres_to","relating_id":A,"related_ids":[TREATMENT,MARK]}
        ]
    })
}

fn write(meta: Value) -> Result<String, String> {
    let source = format!(
        "units(\"mm\")\nplate_a=box(80,40,5,z0=0)\nplate_b=box(80,40,5,z0=0) | move(100,0,0)\nmark=box(12,6,0.5,z0=5)\n# sculta-ifc:begin v1\n# {}\n# sculta-ifc:end\n",
        serde_json::to_string(&meta).unwrap(),
    );
    let data = parse_model_data(&source).map_err(|e| e.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|e| e.to_string())?;
    let b = export_scene_ifc_with_data(&scene, &data, "surface-feature.ifc")
        .map_err(|e| e.to_string())?;
    String::from_utf8(b).map_err(|e| e.to_string())
}

fn record<'a>(spf: &'a str, guid: &str, typ: &str) -> (&'a str, &'a str) {
    let prefix = format!("={typ}('{guid}',");
    spf.lines()
        .find_map(|line| line.split_once(&prefix))
        .unwrap_or_else(|| panic!("missing {prefix}"))
}

#[test]
fn emits_native_one_to_many_adherence_with_exact_authored_roles() {
    let spf = write(model()).unwrap();
    let (a, _) = record(&spf, A, "IFCPLATE");
    let (b, _) = record(&spf, B, "IFCPLATE");
    let (m, mark) = record(&spf, MARK, "IFCSURFACEFEATURE");
    let (t, treatment) = record(&spf, TREATMENT, "IFCSURFACEFEATURE");
    let (_, relation) = record(&spf, LINK, "IFCRELADHERESTOELEMENT");
    assert!(mark.ends_with(",'LOC-01',.MARK.);"));
    assert_eq!(treatment, "$,$,$,$,$,$,$,.TREATMENT.);");
    assert_eq!(relation, format!("$,$,$,{a},({t},{m}));"));
    let contain = spf
        .lines()
        .find(|line| line.contains("=IFCRELCONTAINEDINSPATIALSTRUCTURE("))
        .unwrap();
    assert!(contain.contains(&format!("({a},{b})")));
    assert!(!spf.contains("=IFCRELPROJECTSELEMENT("));
    assert!(!spf.contains("=IFCBOOLEANRESULT("));
}

#[test]
fn ordinary_models_still_create_no_surface_feature_entities() {
    let mut m = model();
    m["relationships"].as_array_mut().unwrap().pop();
    m["objects"][2]["ifc_class"] = json!("IfcBuildingElementProxy");
    m["objects"][2]
        .as_object_mut()
        .unwrap()
        .remove("predefined_type");
    m["objects"].as_array_mut().unwrap().remove(3);
    let spf = write(m).unwrap();
    assert!(!spf.contains("=IFCSURFACEFEATURE("));
    assert!(!spf.contains("=IFCRELADHERESTOELEMENT("));
    record(&spf, MARK, "IFCBUILDINGELEMENTPROXY");
}

#[test]
fn refuses_orphans_wrong_classes_containment_and_multiple_hosts() {
    let mut m = model();
    m["relationships"].as_array_mut().unwrap().pop();
    assert!(write(m).unwrap_err().contains("one link in relationships"));
    let mut m = model();
    m["relationships"][1]["relating_id"] = json!(STOREY);
    assert!(write(m).unwrap_err().contains("an IfcElement is required"));
    let mut m = model();
    m["relationships"][1]["related_ids"] = json!([B]);
    assert!(write(m)
        .unwrap_err()
        .contains("requires ifc_class IfcSurfaceFeature"));
    let mut m = model();
    m["relationships"][0]["related_ids"] = json!([A, B, MARK]);
    assert!(write(m)
        .unwrap_err()
        .contains("IfcFeatureElement.NotContained"));
    let mut m = model();
    m["relationships"]
        .as_array_mut()
        .unwrap()
        .push(json!({"kind":"adheres_to","relating_id":B,"related_ids":[MARK]}));
    assert!(write(m)
        .unwrap_err()
        .contains("a second parent of the same kind"));
}

#[test]
fn refuses_cycles_and_raw_records_that_conflict_with_native_constraints() {
    let mut m = model();
    m["relationships"][1]["relating_id"] = json!(MARK);
    m["relationships"][1]["related_ids"] = json!([TREATMENT]);
    m["relationships"]
        .as_array_mut()
        .unwrap()
        .push(json!({"kind":"adheres_to","relating_id":TREATMENT,"related_ids":[MARK]}));
    assert!(write(m)
        .unwrap_err()
        .contains("decomposition relationship contains a cycle"));
    for (entity, field, key) in [
        (
            "IfcRelAdheresToElement",
            "RelatedSurfaceFeatures",
            "RelatingElement",
        ),
        (
            "IfcRelContainedInSpatialStructure",
            "RelatedElements",
            "RelatingStructure",
        ),
    ] {
        let mut m = model();
        let mut record = json!({"entity":entity,"fields":{}});
        record["fields"][field] = json!([{"ref":MARK}]);
        record["fields"][key] =
            json!({"ref":if entity == "IfcRelAdheresToElement" {B} else {STOREY}});
        m["ifc_records"] = json!([record]);
        assert!(write(m)
            .unwrap_err()
            .contains("conflicts with a native surface feature"));
    }
}
