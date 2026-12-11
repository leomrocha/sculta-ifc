use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FIRST: &str = "1p00000000000000000001";
const SECOND: &str = "1p00000000000000000002";
const TYPE: &str = "1p00000000000000000003";
const BINDING: &str = "1p00000000000000000004";
const STOCK: &str = "1p00000000000000000007";
const RAIL_A: &str = "1p00000000000000000009";
const RAIL_B: &str = "1p00000000000000000010";
const CLIP_A: &str = "1p00000000000000000011";
const CLIP_B: &str = "1p00000000000000000012";
const AGG_A: &str = "1p00000000000000000021";
const AGG_B: &str = "1p00000000000000000022";

const SCRIPT: &str = r#"
units("mm")
skid_stock=box(460,220,35,z0=0)
inst(skid_stock,at=[(1320,2860,2430),(3750,5470,2540)],rot=[(0,0,90),(0,0,90)],name="skid",group="mechanical/skids")
rail_a=box(220,20,20,at=(1320,2860,2450))
rail_b=box(220,20,20,at=(3750,5470,2560))
clip_a=box(12,10,10,at=(1340,2860,2450))
clip_b=box(12,10,10,at=(3770,5470,2560))
"#;

fn data() -> Value {
    json!({
        "objects":[
            {"id":FIRST,"ifc_class":"IfcElementAssembly","name":"Authored skid A","assembly_place":"FACTORY",
             "select":{"kind":"instance","name":"skid_0","group":"mechanical/skids"},
             "placement":{"origin":[1320,2860,2430],"rotation_deg":90}},
            {"id":SECOND,"ifc_class":"IfcElementAssembly","name":"Authored skid B","assembly_place":"FACTORY",
             "select":{"kind":"instance","name":"skid_1","group":"mechanical/skids"},
             "placement":{"origin":[3750,5470,2540],"rotation_deg":90}},
            {"id":STOCK,"ifc_class":"IfcBuildingElementProxy","name":"Retained stock",
             "select":{"kind":"part","name":"skid_stock"}},
            {"id":RAIL_A,"ifc_class":"IfcMember","select":{"kind":"part","name":"rail_a"}},
            {"id":RAIL_B,"ifc_class":"IfcMember","select":{"kind":"part","name":"rail_b"}},
            {"id":CLIP_A,"ifc_class":"IfcDiscreteAccessory","select":{"kind":"part","name":"clip_a"}},
            {"id":CLIP_B,"ifc_class":"IfcDiscreteAccessory","select":{"kind":"part","name":"clip_b"}}
        ],
        "types":[{"id":TYPE,"ifc_class":"IfcElementAssemblyType","name":"Authored skid type",
                  "predefined_type":"ACCESSORY_ASSEMBLY","occurrence_ids":[FIRST,SECOND],"relationship_id":BINDING,
                  "body_map_from_occurrence":FIRST}],
        "relationships":[
            {"kind":"aggregates","id":AGG_A,"relating_id":FIRST,"related_ids":[RAIL_A,CLIP_A]},
            {"kind":"aggregates","id":AGG_B,"relating_id":SECOND,"related_ids":[RAIL_B,CLIP_B]}
        ],
        "property_sets":[{"name":"Authored skid type record","object_ids":[TYPE],
            "properties":[{"kind":"single","name":"Identifier","value":{"type":"label","value":"author"}}]}]
    })
}

fn export(model: &Value, script: &str) -> Result<String, String> {
    let source = format!("{script}\n# sculta-ifc:begin v1\n# {model}\n# sculta-ifc:end\n");
    let metadata = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &metadata, "assembly.ifc")
        .map(|wire| String::from_utf8(wire).expect("IFC writer UTF-8 output"))
        .map_err(|why| why.to_string())
}

fn row<'a>(wire: &'a str, token: &str, guid: &str) -> &'a str {
    let marker = format!("={token}('{guid}',");
    let mut matched = wire.lines().filter(|row| row.contains(&marker));
    let found = matched.next().expect("authored IFC root");
    assert!(matched.next().is_none(), "{marker}");
    found
}

fn fields(wire: &str) -> Vec<&str> {
    row(wire, "IFCELEMENTASSEMBLYTYPE", TYPE)
        .split(',')
        .collect()
}

fn stable_geometry_and_links(wire: &str) -> Vec<&str> {
    wire.lines()
        .filter(|r| {
            let Some((_, data)) = r.split_once('=') else {
                return false;
            };
            [
                "IFCCARTESIANPOINT",
                "IFCDIRECTION",
                "IFCAXIS2PLACEMENT",
                "IFCLOCALPLACEMENT",
                "IFCPRODUCTDEFINITIONSHAPE",
                "IFCSHAPEREPRESENTATION",
                "IFCPOLYGONALFACESET",
                "IFCREPRESENTATIONMAP",
                "IFCMAPPEDITEM",
            ]
            .iter()
            .any(|token| data.starts_with(token))
                || [AGG_A, AGG_B, BINDING].iter().any(|id| data.contains(id))
        })
        .collect()
}

#[test]
fn attaches_the_exact_map_and_retains_authored_part_decomposition() {
    let wire = export(&data(), SCRIPT).expect("attach one existing assembly map");
    let fields = fields(&wire);
    let id = fields[6].trim_matches(['(', ')']);
    assert!(id.starts_with('#'));
    assert!(wire.contains(&format!("{id}=IFCREPRESENTATIONMAP(")));
    assert_eq!(wire.matches("=IFCREPRESENTATIONMAP(").count(), 1);
    assert_eq!(wire.matches(&format!("=IFCMAPPEDITEM({id},")).count(), 2);
    for (a, agg, rail, clip) in [
        (FIRST, AGG_A, RAIL_A, CLIP_A),
        (SECOND, AGG_B, RAIL_B, CLIP_B),
    ] {
        let assembly = row(&wire, "IFCELEMENTASSEMBLY", a);
        let id = assembly.split_once('=').unwrap().0;
        assert!(assembly.ends_with(",.FACTORY.,$);"));
        let rail_id = row(&wire, "IFCMEMBER", rail).split_once('=').unwrap().0;
        let clip_id = row(&wire, "IFCDISCRETEACCESSORY", clip)
            .split_once('=')
            .unwrap()
            .0;
        assert!(row(&wire, "IFCRELAGGREGATES", agg)
            .ends_with(&format!(",{id},({rail_id},{clip_id}));")));
    }
    assert!(wire.contains("IFCLABEL('author')"));
    assert!(fields[9].ends_with(".ACCESSORY_ASSEMBLY.);"));
}

#[test]
fn omission_and_null_keep_type_empty_and_geometry_and_links_identical() {
    let mut m = data();
    let mapped = export(&m, SCRIPT).expect("authored request");
    m["types"][0]["body_map_from_occurrence"] = Value::Null;
    let null = export(&m, SCRIPT).expect("no attachment");
    m["types"][0]
        .as_object_mut()
        .unwrap()
        .remove("body_map_from_occurrence");
    let missing = export(&m, SCRIPT).expect("no attachment");
    for legacy in [&null, &missing] {
        assert_eq!(fields(legacy)[6], "$");
        assert_eq!(
            stable_geometry_and_links(&mapped),
            stable_geometry_and_links(legacy)
        );
        let current = fields(&mapped);
        let old = fields(legacy);
        for i in [0, 1, 2, 3, 4, 5, 7, 8, 9] {
            assert_eq!(current[i], old[i], "type field {i}");
        }
    }
}

#[test]
fn validates_one_assigned_map_and_refuses_unassigned_or_direct_sources() {
    let mut m = data();
    m["types"][0]["occurrence_ids"] = json!([FIRST]);
    let mapped = export(&m, SCRIPT).expect("one assigned member with mapped Body");
    assert!(fields(&mapped)[6].starts_with("(#"));

    let mut m = data();
    m["types"][0]["body_map_from_occurrence"] = json!(STOCK);
    let error = export(&m, SCRIPT).unwrap_err();
    assert!(
        error.contains("must be an authored member of occurrence_ids"),
        "{error}"
    );

    let mut m = data();
    m["objects"][0]["select"] = json!({"kind":"part","name":"direct_skid"});
    let direct = format!("{SCRIPT}\ndirect_skid=box(220,460,35,at=(1320,2860,2447.5))");
    let error = export(&m, &direct).unwrap_err();
    assert!(error.contains("no existing native mapped Body"), "{error}");
}

#[test]
fn does_not_coalesce_equal_dimensions_on_distinct_or_rotated_maps() {
    let mut m = data();
    m["objects"][1]["select"]["name"] = json!("alternate");
    let distinct = format!(
        "{SCRIPT}\nalternate_stock=box(460,220,35,z0=0)\ninst(alternate_stock,at=[(3750,5470,2540)],rot=[(0,0,90)],name=\"alternate\",group=\"mechanical/skids\")"
    );
    let error = export(&m, &distinct).unwrap_err();
    assert!(error.contains("same native Body map"), "{error}");

    let mut m = data();
    m["objects"][1]["placement"]["rotation_deg"] = json!(0);
    let rotated = SCRIPT.replace("(0,0,90),(0,0,90)", "(0,0,90),(0,0,0)");
    let error = export(&m, &rotated).unwrap_err();
    assert!(error.contains("same native Body map"), "{error}");
}

#[test]
fn discovery_changes_only_the_existing_map_class_scope() {
    let schema: Value = serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let rule = &schema["$defs"]["typeAssignment"]["allOf"][0];
    let pattern = rule["then"]["properties"]["ifc_class"]["pattern"]
        .as_str()
        .unwrap();
    assert!(pattern.contains("|[Ee][Ll][Ee][Mm][Ee][Nn][Tt][Aa][Ss][Ss][Ee][Mm][Bb][Ll][Yy]"));
    assert!(!pattern.contains("[Pp][Uu][Mm][Pp]"));
}
