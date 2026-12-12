use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const DUCT: &str = "1q00000000000000000002";
const SYSTEM: &str = "1q00000000000000000041";
const ASSOCIATION: &str = "1q00000000000000000048";
const PSET: &str = "Pset_DistributionSystemTypeVentilation";

fn data(property: Value) -> Value {
    json!({
        "objects":[{"select":{"kind":"part","name":"duct"},"id":DUCT,"ifc_class":"IfcDuctSegment"}],
        "systems":[{"id":SYSTEM,"name":"Supply branch","predefined_type":"VENTILATION","member_ids":[DUCT],"assignment_id":"1q00000000000000000042"}],
        "materials":[
            {"key":"sealant-a","name":"Authored seam compound","description":"Applied to joints","category":"sealant"},
            {"key":"sealant-b","name":"Authored seam compound","description":"Stock for another branch","category":"sealant"}
        ],
        "material_assignments":[{"element_id":DUCT,"material_key":"sealant-a","association_id":ASSOCIATION}],
        "property_sets":[{"id":"1q00000000000000000043","relationship_id":"1q00000000000000000044","name":PSET,"object_ids":[SYSTEM],"properties":[
            {"kind":"single","name":"DesignName","value":{"type":"label","value":"Supply"}}, property
        ]}]
    })
}

fn member(key: &str) -> Value {
    json!({
        "kind":"material_reference","name":"DuctSealant",
        "specification":"Joint's sealant","usage_name":" supply seam ","material_key":key
    })
}

fn run(data: &Value) -> Result<String, String> {
    let source =
        format!("units(\"m\")\nduct = box(4, 0.5, 0.5)\n# sculta-ifc:begin v1\n# {data}\n# sculta-ifc:end\n");
    let metadata = parse_model_data(&source).map_err(|e| e.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|e| e.to_string())?;
    export_scene_ifc_with_data(&scene, &metadata, "duct-sealant.ifc")
        .map_err(|e| e.to_string())
        .map(|bytes| String::from_utf8(bytes).unwrap())
}

fn row<'a>(wire: &'a str, head: &str) -> (&'a str, &'a str) {
    let mut rows = wire.lines().filter_map(|line| {
        let (id, fields) = line.split_once('=')?;
        fields.starts_with(head).then_some((id, fields))
    });
    let found = rows.next().unwrap_or_else(|| panic!("missing {head}"));
    assert!(rows.next().is_none(), "duplicate {head}");
    found
}

#[test]
fn uses_exact_existing_material_id_on_system_property_and_duct_association() {
    let wire = run(&data(member("sealant-a"))).unwrap();
    let (material, _) = row(
        &wire,
        "IFCMATERIAL('Authored seam compound','Applied to joints','sealant')",
    );
    let (decoy, _) = row(
        &wire,
        "IFCMATERIAL('Authored seam compound','Stock for another branch','sealant')",
    );
    assert_ne!(material, decoy);
    assert_eq!(wire.matches("=IFCMATERIAL(").count(), 2);

    let (property, _) = row(
        &wire,
        &format!(
        "IFCPROPERTYREFERENCEVALUE('DuctSealant','Joint''s sealant',' supply seam ',{material});"
    ),
    );
    let (duct, _) = row(&wire, &format!("IFCDUCTSEGMENT('{DUCT}',"));
    row(
        &wire,
        &format!("IFCRELASSOCIATESMATERIAL('{ASSOCIATION}',$,$,$,({duct}),{material});"),
    );
    let (design, _) = row(
        &wire,
        "IFCPROPERTYSINGLEVALUE('DesignName',$,IFCLABEL('Supply'),$)",
    );
    let (pset, _) = row(
        &wire,
        &format!("IFCPROPERTYSET('1q00000000000000000043',$,'{PSET}',$,({design},{property}));"),
    );
    let (system, _) = row(&wire, &format!("IFCDISTRIBUTIONSYSTEM('{SYSTEM}',"));
    row(
        &wire,
        &format!("IFCRELDEFINESBYPROPERTIES('1q00000000000000000044',$,$,$,({system}),{pset});"),
    );

    let mut no_assignment = data(member("sealant-a"));
    no_assignment
        .as_object_mut()
        .unwrap()
        .remove("material_assignments");
    let wire = run(&no_assignment).unwrap();
    assert!(!wire.contains("=IFCRELASSOCIATESMATERIAL("));
    assert!(wire.contains("=IFCPROPERTYREFERENCEVALUE('DuctSealant',"));
    assert_eq!(wire.matches("=IFCMATERIAL(").count(), 2);
}

#[test]
fn keeps_unset_and_existing_record_routes_independent() {
    let raw = json!({
        "kind":"reference","name":"DuctSealant",
        "property_reference":{"ref":"sealant-a"}
    });
    let mut model = data(raw);
    assert!(run(&model)
        .unwrap_err()
        .contains("unresolved IFC record reference"));
    model["ifc_records"] = json!([{
        "key":"sealant-a","entity":"IfcMaterial","fields":{"Name":"Separate record route"}
    }]);
    let wire = run(&model).unwrap();
    let (raw_id, _) = row(&wire, "IFCMATERIAL('Separate record route',$,$)");
    row(
        &wire,
        &format!("IFCPROPERTYREFERENCEVALUE('DuctSealant',$,$,{raw_id});"),
    );

    model["property_sets"][0]["properties"][1] = member("sealant-a");
    let wire = run(&model).unwrap();
    let (native_id, _) = row(
        &wire,
        "IFCMATERIAL('Authored seam compound','Applied to joints','sealant')",
    );
    row(
        &wire,
        &format!(
        "IFCPROPERTYREFERENCEVALUE('DuctSealant','Joint''s sealant',' supply seam ',{native_id});"
    ),
    );
    assert_ne!(native_id, raw_id);

    for reference in [
        json!({"kind":"reference","name":"DuctSealant"}),
        json!({"kind":"reference","name":"DuctSealant","property_reference":null}),
    ] {
        let wire = run(&data(reference)).unwrap();
        row(&wire, "IFCPROPERTYREFERENCEVALUE('DuctSealant',$,$,$);");
    }
    let mut omitted = data(member("sealant-a"));
    omitted["property_sets"][0]["properties"]
        .as_array_mut()
        .unwrap()
        .pop();
    let wire = run(&omitted).unwrap();
    assert!(!wire.contains("DuctSealant"));
    assert_eq!(wire.matches("=IFCMATERIAL(").count(), 2);
}

#[test]
fn refuses_unavailable_or_ambiguous_native_selector_without_reinterpreting_records() {
    for (key, reason) in [
        ("   ", "nonblank authored material key"),
        ("Sealant-a", "unknown authored material 'Sealant-a'"),
        ("raw-only", "unknown authored material 'raw-only'"),
    ] {
        let mut model = data(member(key));
        model["ifc_records"] = json!([{
            "key":"raw-only","entity":"IfcMaterial","fields":{"Name":"Record alias only"}
        }]);
        let why = run(&model).unwrap_err();
        assert!(why.contains(reason), "{why}");
    }

    let mut wrong = data(member("sealant-a"));
    let second = wrong["materials"][0].clone();
    wrong["materials"].as_array_mut().unwrap().push(second);
    assert!(run(&wrong).unwrap_err().contains("duplicate material key"));

    let mut wrong = data(member("sealant-a"));
    wrong["property_sets"][0]["properties"]
        .as_array_mut()
        .unwrap()
        .push(json!({"kind":"reference","name":"DuctSealant","property_reference":null}));
    assert!(run(&wrong).unwrap_err().contains("duplicate property name"));

    let mut mixed = member("sealant-a");
    mixed["property_reference"] = json!({"ref":"sealant-a"});
    assert!(run(&data(mixed)).unwrap_err().contains("unknown field"));

    for wrong in [
        json!({"kind":"reference","name":"DuctSealant","material_key":"sealant-a"}),
        json!({"kind":"material_reference","name":"DuctSealant"}),
        json!({"kind":"material_reference","name":"DuctSealant","material_key":null}),
    ] {
        assert!(run(&data(wrong)).is_err());
    }
}

#[test]
fn applies_only_to_the_exact_published_top_level_property_and_system_kind() {
    let scope_error = "only for top-level Pset_DistributionSystemTypeVentilation.DuctSealant";
    let mut wrong = data(member("sealant-a"));
    wrong["systems"][0]["predefined_type"] = json!("EXHAUST");
    assert!(run(&wrong).unwrap_err().contains(scope_error));

    let mut wrong = data(member("sealant-a"));
    wrong["property_sets"][0]["object_ids"] = json!([SYSTEM, DUCT]);
    assert!(run(&wrong).unwrap_err().contains(scope_error));

    let mut wrong = data(member("sealant-a"));
    wrong["property_sets"][0]["name"] = json!("CustomVentilation");
    assert!(run(&wrong).unwrap_err().contains(scope_error));

    let mut wrong_name = member("sealant-a");
    wrong_name["name"] = json!("Sealant");
    assert!(run(&data(wrong_name)).unwrap_err().contains(scope_error));

    let wrong = data(json!({
        "kind":"complex","name":"Shell","usage_name":"Authored",
        "properties":[member("sealant-a")]
    }));
    assert!(run(&wrong).unwrap_err().contains(scope_error));
}

#[test]
fn compiled_schema_keeps_native_selector_separate_from_record_aliases() {
    let schema: Value = serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let variants = schema["$defs"]["wideProperty"]["oneOf"].as_array().unwrap();
    let native = variants
        .iter()
        .find(|v| v["properties"]["kind"]["const"] == "material_reference")
        .unwrap();
    assert_eq!(native["properties"]["name"]["const"], "DuctSealant");
    assert_eq!(native["required"], json!(["kind", "name", "material_key"]));
    assert_eq!(native["additionalProperties"], false);
    assert!(native["properties"].get("property_reference").is_none());
    assert!(native["properties"].get("unit").is_none());
    assert!(native["properties"].get("value").is_none());
    let raw = &schema["$defs"]["widePropertyReferenceTarget"];
    assert_eq!(raw["required"], json!(["ref"]));
    assert!(raw["properties"].get("material_key").is_none());
}
