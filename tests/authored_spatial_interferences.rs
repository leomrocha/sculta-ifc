use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FIRST: &str = "0q00000000000000000001";
const SECOND: &str = "0q00000000000000000002";
const ZONE: &str = "0q00000000000000000003";
const DUCT: &str = "0q00000000000000000004";
const BEAM: &str = "0q00000000000000000005";
const PHYSICAL: &str = "0q00000000000000000020";
const SPATIAL: &str = "0q00000000000000000021";

fn model() -> Value {
    json!({
        "objects":[
            {"id":FIRST,"ifc_class":"IfcSpace","select":{"kind":"part","name":"supply"},
             "placement":{"origin":[100,150,50]}},
            {"id":SECOND,"ifc_class":"IfcSpace","select":{"kind":"part","name":"maintenance"},
             "placement":{"origin":[125,150,50]}},
            {"id":ZONE,"ifc_class":"IfcSpatialZone","predefined_type":"INTERFERENCE",
             "select":{"kind":"part","name":"overlap"},"placement":{"origin":[116.5,150,50]}},
            {"id":DUCT,"ifc_class":"IfcDuctSegment"},
            {"id":BEAM,"ifc_class":"IfcBeam"}
        ],
        "element_interferences":[
            {"id":PHYSICAL,"relating_id":DUCT,"related_id":BEAM,"implied_order":"false"},
            {"id":SPATIAL,"relating_id":FIRST,"related_id":SECOND,"implied_order":"unknown",
             "interference_type":"Authored coordination","interference_space_id":ZONE}
        ]
    })
}

fn export(data: &Value) -> Result<String, String> {
    let source = format!(
        "units(\"mm\")\nsupply=box(80,48,32,at=(100,150,50))\nmaintenance=box(64,48,32,at=(125,150,50))\noverlap=box(47,48,32,at=(116.5,150,50))\n# sculta-ifc:begin v1\n# {data}\n# sculta-ifc:end\n"
    );
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "authored-spatial-interference.ifc")
        .map(|wire| String::from_utf8(wire).expect("IFC writer UTF-8 output"))
        .map_err(|why| why.to_string())
}

fn row<'a>(wire: &'a str, class: &str, guid: &str) -> &'a str {
    let token = format!("={class}('{guid}',");
    let mut rows = wire.lines().filter(|l| l.contains(&token));
    let found = rows.next().expect("expected authored IFC row");
    assert!(rows.next().is_none(), "duplicated {guid}");
    found
}

fn step(line: &str) -> &str {
    line.split('=').next().expect("STEP id")
}

#[test]
fn keeps_both_authored_paths_and_links_the_exact_zone() {
    let wire = export(&model()).expect("authored spatial and physical interference");
    let a = step(row(&wire, "IFCSPACE", FIRST));
    let b = step(row(&wire, "IFCSPACE", SECOND));
    let zone = row(&wire, "IFCSPATIALZONE", ZONE);
    let z = step(zone);
    let r = row(&wire, "IFCRELINTERFERESELEMENTS", SPATIAL);
    assert!(r.ends_with(&format!(",{a},{b},$,'Authored coordination',.U.,{z});")));
    assert!(zone.ends_with(",.INTERFERENCE.);"));
    let duct = step(row(&wire, "IFCDUCTSEGMENT", DUCT));
    let beam = step(row(&wire, "IFCBEAM", BEAM));
    let r = row(&wire, "IFCRELINTERFERESELEMENTS", PHYSICAL);
    assert!(r.ends_with(&format!(",{duct},{beam},$,$,.F.,$);")));
    assert_eq!(wire.matches("=IFCSPATIALZONE(").count(), 1);
    assert_eq!(wire.matches("=IFCPRODUCTDEFINITIONSHAPE(").count(), 3);
    assert!(!wire.contains("=IFCRELVOIDSELEMENT("));
}

#[test]
fn leaves_missing_and_null_space_reference_unset() {
    for null in [false, true] {
        let mut d = model();
        if null {
            d["element_interferences"][1]["interference_space_id"] = Value::Null;
        } else {
            d["element_interferences"][1]
                .as_object_mut()
                .unwrap()
                .remove("interference_space_id");
        }
        let wire = export(&d).expect("logical spatial link");
        assert!(row(&wire, "IFCRELINTERFERESELEMENTS", SPATIAL).ends_with(",.U.,$);"));
        assert_eq!(wire.matches("=IFCSPATIALZONE(").count(), 1);
    }
}

#[test]
fn can_reference_an_explicit_native_group_zone() {
    let mut d = model();
    let g = "0q00000000000000000006";
    d["zones"] = json!([{"id":g,"name":"Authored explicit group zone","predefined_type":"INTERFERENCE",
        "space_ids":[FIRST,SECOND],"reference_id":"0q00000000000000000007"}]);
    d["element_interferences"][1]["interference_space_id"] = json!(g);
    let wire = export(&d).expect("existing zone records are available");
    let z = step(row(&wire, "IFCSPATIALZONE", g));
    assert!(row(&wire, "IFCRELINTERFERESELEMENTS", SPATIAL).ends_with(&format!(",.U.,{z});")));
    assert!(wire.contains("=IFCRELREFERENCEDINSPATIALSTRUCTURE("));
}

#[test]
fn rejects_both_wrong_zone_class_and_absent_or_wrong_classification() {
    for (id, tag) in [
        (FIRST, json!("INTERFERENCE")),
        ("0q00000000000000000099", json!("INTERFERENCE")),
        (ZONE, json!("THERMAL")),
        (ZONE, Value::Null),
    ] {
        let mut d = model();
        d["element_interferences"][1]["interference_space_id"] = json!(id);
        d["objects"][2]["predefined_type"] = tag;
        let error = export(&d).expect_err("reject wrong reference without changing author data");
        assert!(
            error.contains("interference_space_id")
                && error.contains("IfcSpatialZone.INTERFERENCE"),
            "{error}"
        );
    }
}

#[test]
fn does_not_expand_mixed_roles_or_spatial_contact_geometry() {
    let mut d = model();
    d["element_interferences"][1]["related_id"] = json!(BEAM);
    let error = export(&d).expect_err("mixed endpoints are outside this native scope");
    assert!(
        error.contains("related_id") && error.contains("IfcSpatialElement"),
        "{error}"
    );
    let mut d = model();
    d["element_interferences"][0]["interference_space_id"] = json!(ZONE);
    let error = export(&d).expect_err("physical link has no interference space role");
    assert!(error.contains("only two spatial endpoints"), "{error}");
    let mut d = model();
    d["element_interferences"][1]["interference_geometry"] = json!({
        "surface_on_relating_element":{"polygon":[[0,0,0],[1,0,0],[0,1,0]]}
    });
    let error = export(&d).expect_err("spatial form does not consume physical contact geometry");
    assert!(
        error.contains("interference_geometry") && error.contains("native spatial interference"),
        "{error}"
    );
    let mut d = model();
    d["element_interferences"][1]["related_id"] = json!(FIRST);
    let error = export(&d).expect_err("no self-reference");
    assert!(error.contains("NoSelfReference"), "{error}");
}

#[test]
fn compiled_schema_exposes_only_optional_existing_zone_id() {
    let v: Value = serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let schema = &v["$defs"]["elementInterference"];
    assert_eq!(
        schema["required"],
        json!(["relating_id", "related_id", "implied_order"])
    );
    assert_eq!(
        schema["properties"]["interference_space_id"]["anyOf"],
        json!([{"$ref":"#/$defs/globalId"},{"type":"null"}])
    );
}
