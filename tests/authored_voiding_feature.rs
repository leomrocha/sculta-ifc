use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

fn source() -> (&'static str, Value) {
    let source = include_str!("fixtures/authored-voiding-feature/porch.sculta");
    let (geometry, annotation) = source.split_once("# sculta-ifc:begin v1\n").unwrap();
    let json = annotation
        .lines()
        .take_while(|line| *line != "# sculta-ifc:end")
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    (geometry, serde_json::from_str(&json).unwrap())
}

fn output(data: Value) -> Result<String, String> {
    output_with_geometry(data, source().0)
}

fn output_with_geometry(data: Value, geometry: &str) -> Result<String, String> {
    let source = format!("{geometry}# sculta-ifc:begin v1\n# {data}\n# sculta-ifc:end\n");
    let data = parse_model_data(&source).map_err(|error| error.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|error| error.to_string())?;
    String::from_utf8(
        export_scene_ifc_with_data(&scene, &data, "authored-voiding-feature.ifc")
            .map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())
}

fn guid(n: u32) -> String {
    format!("0N{n:020}")
}

fn record<'a>(spf: &'a str, n: u32, kind: &str) -> (&'a str, &'a str) {
    let prefix = format!("={kind}('{}',", guid(n));
    spf.lines()
        .find_map(|line| line.split_once(&prefix))
        .unwrap_or_else(|| panic!("missing {prefix}"))
}

#[test]
fn emits_one_authored_notch_with_its_existing_host_and_body() {
    let (_, model) = source();
    let spf = output(model).unwrap();
    let (beam, _) = record(&spf, 4, "IFCBEAM");
    let (feature, fields) = record(&spf, 5, "IFCVOIDINGFEATURE");
    let (column, _) = record(&spf, 6, "IFCCOLUMN");
    let (storey, _) = record(&spf, 3, "IFCBUILDINGSTOREY");
    assert!(fields.ends_with(",$,.NOTCH.);"));
    assert_eq!(
        record(&spf, 20, "IFCRELVOIDSELEMENT").1,
        format!("$,$,$,{beam},{feature});")
    );
    assert_eq!(
        record(&spf, 17, "IFCRELCONTAINEDINSPATIALSTRUCTURE").1,
        format!("$,$,$,({beam},{column}),{storey});")
    );
    assert_eq!(spf.matches("=IFCRELVOIDSELEMENT(").count(), 1);
    assert_eq!(spf.matches(",'Body','Tessellation',").count(), 3);
    assert!(!spf.contains("=IFCRELFILLSELEMENT("));
    assert!(!spf.contains("=IFCOPENINGELEMENT("));
}

#[test]
fn reference_mode_keeps_the_supplied_pre_cut_host() {
    let (geometry, mut model) = source();
    let geometry = geometry.replace(
        "beam=box(4,.5,.5,z0=0) | move(2,1,2.5)",
        "beam=box(4,.5,.5,z0=0) | move(2,1,2.5) | cut(box(1,.75,.5,z0=0) | move(2,1,2.75))",
    );
    model["openings"][0]["mode"] = json!("REFERENCE");
    let spf = output_with_geometry(model, &geometry).unwrap();
    let (beam, _) = record(&spf, 4, "IFCBEAM");
    let (feature, _) = record(&spf, 5, "IFCVOIDINGFEATURE");
    assert!(spf.contains(",'Reference','Tessellation',"));
    assert_eq!(spf.matches(",'Body','Tessellation',").count(), 2);
    assert_eq!(
        record(&spf, 20, "IFCRELVOIDSELEMENT").1,
        format!("$,$,$,{beam},{feature});")
    );
}

#[test]
fn retains_omitted_and_user_defined_feature_types() {
    let (_, model) = source();
    let mut omitted = model.clone();
    omitted["objects"][4]["predefined_type"] = Value::Null;
    let spf = output(omitted).unwrap();
    assert!(record(&spf, 5, "IFCVOIDINGFEATURE").1.ends_with(",$,$);"));

    let mut explicit = model;
    explicit["objects"][4]["predefined_type"] = json!("USERDEFINED");
    let e = output(explicit.clone()).unwrap_err();
    assert!(e.contains("USERDEFINED requires ObjectType"), "{e}");
    explicit["objects"][4]["object_type"] = json!("Authored service recess");
    let spf = output(explicit).unwrap();
    let (_, fields) = record(&spf, 5, "IFCVOIDINGFEATURE");
    assert!(fields.contains("'Authored service recess'"));
    assert!(fields.ends_with(".USERDEFINED.);"));
}

#[test]
fn refuses_missing_or_duplicate_host_and_invalid_native_roles() {
    let (_, model) = source();
    let mut missing = model.clone();
    missing["openings"] = json!([]);
    assert!(output(missing)
        .unwrap_err()
        .contains("requires its authored host relationship"));

    let mut double = model.clone();
    double["openings"].as_array_mut().unwrap().push(json!({
        "id":guid(5),"host_id":guid(6),"mode":"BODY","voids_id":guid(21)
    }));
    assert!(output(double)
        .unwrap_err()
        .contains("an opening requires one distinct host"));

    for field in ["filling", "fillings"] {
        let mut fill = model.clone();
        let link = json!({"id":guid(6),"fills_id":guid(21)});
        fill["openings"][0][field] = if field == "filling" {
            link
        } else {
            json!([link])
        };
        let e = output(fill).unwrap_err();
        assert!(
            e.contains("IfcRelFillsElement.RelatingOpeningElement requires IfcOpeningElement"),
            "{e}"
        );
    }

    let mut cont = model.clone();
    cont["relationships"][2]["related_ids"]
        .as_array_mut()
        .unwrap()
        .push(json!(guid(5)));
    assert!(output(cont)
        .unwrap_err()
        .contains("IfcFeatureElement.NotContained"));

    let mut host = model.clone();
    host["objects"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":guid(7),"ifc_class":"IfcOpeningElement"}));
    host["openings"].as_array_mut().unwrap().push(json!({
        "id":guid(7),"host_id":guid(5),"mode":"BODY","voids_id":guid(21)
    }));
    assert!(output(host)
        .unwrap_err()
        .contains("IfcFeatureElementSubtraction.HasNoSubtraction"));

    let mut target = model;
    target["objects"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":guid(7),"ifc_class":"IfcOpeningElement"}));
    target["openings"].as_array_mut().unwrap().push(json!({
        "id":guid(7),"host_id":guid(4),"mode":"BODY","voids_id":guid(21),
        "fillings":[{"id":guid(5),"fills_id":guid(22)}]
    }));
    assert!(output(target)
        .unwrap_err()
        .contains("IfcFeatureElementSubtraction.IsNotFilling"));
}

#[test]
fn refuses_only_raw_role_conflicts_involving_this_native_feature() {
    let (_, model) = source();
    for (name,fields,why) in [
        ("IfcRelVoidsElement",json!({
            "RelatingBuildingElement":{"ref":guid(4)},"RelatedOpeningElement":{"ref":guid(5)}
        }),"fields.RelatedOpeningElement: native feature must have one authored voids relationship"),
        ("IfcRelVoidsElement",json!({
            "RelatingBuildingElement":{"ref":guid(5)},"RelatedOpeningElement":{"ref":guid(5)}
        }),"fields.RelatingBuildingElement: IfcFeatureElementSubtraction.HasNoSubtraction"),
        ("IfcRelFillsElement",json!({
            "RelatingOpeningElement":{"ref":guid(5)},"RelatedBuildingElement":{"ref":guid(6)}
        }),"fields.RelatingOpeningElement: IfcRelFillsElement.RelatingOpeningElement requires IfcOpeningElement"),
        ("IfcRelContainedInSpatialStructure",json!({
            "RelatingStructure":{"ref":guid(3)},"RelatedElements":[{"ref":guid(5)}]
        }),"fields.RelatedElements: IfcFeatureElement.NotContained"),
    ] {
        let mut one=model.clone();
        one["ifc_records"]=json!([{"entity":name,"fields":fields}]);
        let error=output(one).unwrap_err();
        assert!(error.contains(why),"{error}: expected {why}");
    }
}
