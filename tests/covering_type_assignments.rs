use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/house-coverings/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const ROOM: &str = "0F00000000000000000004";
const WALL: &str = "0F00000000000000000005";
const CLADDING: &str = "0F00000000000000000006";
const CEILING: &str = "0F00000000000000000007";
const TRIM: &str = "0F00000000000000000008";
const TYPE: &str = "0F00000000000000000025";
const UNUSED: &str = "0F00000000000000000029";
const CONTAINS: &str = "0F00000000000000000018";
const DECOMPOSES: &str = "0F00000000000000000020";
const REFERENCES: &str = "0F00000000000000000021";
const TYPE_LINK: &str = "0F00000000000000000026";
const LAYERS: &str = "0F00000000000000000032";

fn metadata() -> Value {
    let (_, tail) = MODEL.split_once(START).unwrap();
    let annotated = tail.split_once("# sculta-ifc:end").unwrap().0;
    let text = annotated
        .lines()
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    serde_json::from_str(&text).unwrap()
}

fn export(metadata: &Value) -> Result<String, String> {
    let (script, _) = MODEL.split_once(START).unwrap();
    let source = format!("{script}{START}# {metadata}\n# sculta-ifc:end\n");
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let contents = export_scene_ifc_with_data(&scene, &model, "house-coverings.ifc")
        .map_err(|why| why.to_string())?;
    String::from_utf8(contents).map_err(|why| why.to_string())
}

fn row<'a>(spf: &'a str, guid: &str, class: &str) -> (&'a str, &'a str) {
    let token = format!("={class}('{guid}',");
    spf.lines()
        .find_map(|line| line.split_once(&token))
        .unwrap_or_else(|| panic!("missing {token}"))
}

fn raw_binding(product: &str, ty: &str) -> Value {
    json!({"entity":"IfcRelDefinesByType","fields":{
        "RelatedObjects":[{"ref":product}],"RelatingType":{"ref":ty}
    }})
}

#[test]
fn modern_authored_finishes_preserve_each_relationship_without_adding_legacy_links() {
    let spf = export(&metadata()).unwrap();
    let (room, _) = row(&spf, ROOM, "IFCSPACE");
    let (wall, _) = row(&spf, WALL, "IFCWALL");
    let (cladding, cladding_fields) = row(&spf, CLADDING, "IFCCOVERING");
    let (ceiling, ceiling_fields) = row(&spf, CEILING, "IFCCOVERING");
    let (_, trim_fields) = row(&spf, TRIM, "IFCCOVERING");
    let (ty, ty_fields) = row(&spf, TYPE, "IFCCOVERINGTYPE");
    assert!(cladding_fields.ends_with(",'CL-1',$);"));
    assert!(ceiling_fields.ends_with(",'CE-1',.CEILING.);"));
    assert_eq!(trim_fields, "$,'Standalone trim',$,$,$,$,$,$);");
    assert!(ty_fields.ends_with(",$,.CLADDING.);"));
    assert_eq!(
        row(&spf, CONTAINS, "IFCRELCONTAINEDINSPATIALSTRUCTURE").1,
        format!("$,$,$,({ceiling}),{room});")
    );
    assert_eq!(
        row(&spf, DECOMPOSES, "IFCRELAGGREGATES").1,
        format!("$,$,$,{wall},({cladding}));")
    );
    assert_eq!(
        row(&spf, REFERENCES, "IFCRELREFERENCEDINSPATIALSTRUCTURE").1,
        format!("$,$,$,({cladding}),{room});")
    );
    assert_eq!(
        row(&spf, TYPE_LINK, "IFCRELDEFINESBYTYPE").1,
        format!("$,$,$,({cladding}),{ty});")
    );
    assert!(row(&spf, LAYERS, "IFCRELASSOCIATESMATERIAL")
        .1
        .starts_with(&format!("$,$,$,({cladding}),")));
    assert_eq!(spf.matches("=IFCCOVERING(").count(), 3);
    assert_eq!(spf.matches("=IFCMATERIALLAYERSET(").count(), 1);
    assert!(!spf.contains("=IFCMATERIALLAYERSETUSAGE("));
    assert!(!spf.contains("=IFCRELCOVERS"));
    assert!(!spf.contains("=IFCRELVOIDSELEMENT("));
}

#[test]
fn released_labels_and_optional_untyped_occurrences_are_kept() {
    let m = metadata();
    for label in [
        "CEILING",
        "CLADDING",
        "COPING",
        "FLOORING",
        "INSULATION",
        "MEMBRANE",
        "MOLDING",
        "ROOFING",
        "SKIRTINGBOARD",
        "SLEEVING",
        "TOPPING",
        "WRAPPING",
        "USERDEFINED",
        "NOTDEFINED",
    ] {
        let mut v = m.clone();
        v["types"][1]["predefined_type"] = json!(label);
        v["objects"][6]["predefined_type"] = json!(label);
        if label == "USERDEFINED" {
            v["objects"][6]["object_type"] = json!("authored trim detail");
        } else {
            v["types"][1]
                .as_object_mut()
                .unwrap()
                .remove("element_type");
        }
        let spf = export(&v).unwrap();
        let token = format!(",.{label}.);");
        assert!(row(&spf, UNUSED, "IFCCOVERINGTYPE").1.ends_with(&token));
        assert!(row(&spf, TRIM, "IFCCOVERING").1.ends_with(&token));
    }
    let mut standalone = m;
    standalone.as_object_mut().unwrap().remove("types");
    standalone["objects"][4]["predefined_type"] = Value::Null;
    let spf = export(&standalone).unwrap();
    assert!(row(&spf, CLADDING, "IFCCOVERING").1.ends_with(",$);"));
    assert!(!spf.contains("=IFCCOVERINGTYPE("));
    assert!(!spf.contains("=IFCRELDEFINESBYTYPE("));
}

#[test]
fn explicitly_authored_types_require_an_enum_without_defaulting() {
    let m = metadata();
    for bad in [None, Some(Value::Null), Some(json!("UNPROVIDED"))] {
        let mut v = m.clone();
        if let Some(value) = bad {
            v["types"][0]["predefined_type"] = value;
        } else {
            v["types"][0]
                .as_object_mut()
                .unwrap()
                .remove("predefined_type");
        }
        let err = export(&v).unwrap_err();
        assert!(err.contains("types[0].predefined_type"), "{err}");
    }
    let mut v = m;
    v["types"][1]
        .as_object_mut()
        .unwrap()
        .remove("element_type");
    assert!(export(&v).unwrap_err().contains("element_type"));
}

#[test]
fn rejects_second_enum_wrong_type_or_duplicate_binding() {
    let mut m = metadata();
    m["objects"][4]["predefined_type"] = json!("ROOFING");
    let error = export(&m).unwrap_err();
    assert!(
        error.contains("6.1.3.12.H") && error.contains("must omit"),
        "{error}"
    );

    m["objects"][4]["predefined_type"] = Value::Null;
    m["types"][0]["occurrence_ids"] = json!([WALL]);
    assert!(export(&m).unwrap_err().contains("expected IfcCovering"));

    m["types"][0]["occurrence_ids"] = json!([CLADDING]);
    m["ifc_records"] = json!([
        {"key":"wrong","entity":"IfcBeamType","fields":{"PredefinedType":"BEAM"}},
        raw_binding(TRIM,"wrong")
    ]);
    let error = export(&m).unwrap_err();
    assert!(
        error.contains("fields.RelatingType") && error.contains("expected IfcCoveringType"),
        "{error}"
    );

    m["ifc_records"] = json!([raw_binding(CLADDING, TYPE)]);
    assert!(export(&m).unwrap_err().contains("already has a type"));
}

#[test]
fn compatible_raw_type_assignments_and_explicit_legacy_records_keep_their_route() {
    let mut m = metadata();
    m["ifc_records"] = json!([
        {"key":"trim-type","entity":"IfcCoveringType","fields":{"Name":"Explicit trim type","PredefinedType":"SKIRTINGBOARD"}},
        raw_binding(TRIM,"trim-type"),
        {"entity":"IfcRelCoversSpaces","fields":{
            "RelatingSpace":{"ref":ROOM},"RelatedCoverings":[{"ref":TRIM}]
        }}
    ]);
    let spf = export(&m).unwrap();
    assert_eq!(spf.matches("=IFCCOVERINGTYPE(").count(), 3);
    assert_eq!(spf.matches("=IFCRELDEFINESBYTYPE(").count(), 2);
    assert_eq!(spf.matches("=IFCRELCOVERSSPACES(").count(), 1);
    assert!(!spf.contains("=IFCRELCOVERSBLDGELEMENTS("));
    m["objects"][6]["predefined_type"] = json!("MOLDING");
    let err = export(&m).unwrap_err();
    assert!(
        err.contains("fields.RelatedObjects[0]") && err.contains("must omit"),
        "{err}"
    );
}
