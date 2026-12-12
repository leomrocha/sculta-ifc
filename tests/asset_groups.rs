use sculta_core::Scene;
use sculta_ifc::{
    export_scene_ifc_with_data,
    model_data::{model_data_schema, parse_model_data},
};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const HOUSE: &str = include_str!("fixtures/pitched-roof/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";
const ASSET: u32 = 61;
const PEER: u32 = 62;
const LINK: u32 = 63;
const SECOND_LINK: u32 = 64;

fn guid(n: u32) -> String {
    format!("0r{n:020}")
}

fn seed() -> (&'static str, Value) {
    let (script, annotation) = HOUSE.split_once(START).unwrap();
    let payload = annotation
        .split_once(END)
        .unwrap()
        .0
        .lines()
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    (script, serde_json::from_str(&payload).unwrap())
}

fn raw_data(meta: &mut Value) -> &mut Vec<Value> {
    meta["ifc_records"].as_array_mut().unwrap()
}

fn rows(meta: &mut Value) -> &mut Vec<Value> {
    meta["relationships"].as_array_mut().unwrap()
}

fn assets() -> Value {
    let (_, mut value) = seed();
    raw_data(&mut value).extend([
        json!({"entity":"IfcOrganization","key":"owner","fields":{
            "Identification":"Synthetic-ID","Name":"Fictional owner"
        }}),
        json!({"entity":"IfcAsset","key":"rooflight", "fields":{
            "GlobalId":guid(ASSET), "Name":"Maintenance asset",
            "Identification":"REF-01","Owner":{"ref":"owner"},"IncorporationDate":"2026-09-17"
        }}),
        json!({"entity":"IfcAsset","key":"same-name-peer","fields":{
            "GlobalId":guid(PEER),"Name":"Maintenance asset",
            "Identification":"REF-02","Owner":{"ref":"owner"}
        }}),
    ]);
    value
}

fn link(id: u32, target: u32, children: &[u32]) -> Value {
    json!({"kind":"groups","id":guid(id),"relating_id":guid(target),
           "related_ids":children.iter().copied().map(guid).collect::<Vec<_>>()})
}

fn raw_link(id: u32, target: &str, children: &[u32]) -> Value {
    json!({"entity":"IfcRelAssignsToGroup","fields":{
        "GlobalId":guid(id),"RelatingGroup":{"ref":target},
        "RelatedObjects":children.iter().map(|&n|json!({"ref":guid(n)})).collect::<Vec<_>>()
    }})
}

fn run(meta: &Value) -> Result<String, String> {
    let input = format!("{}{START}# {meta}\n{END}\n", seed().0);
    let parsed = parse_model_data(&input).map_err(|error| error.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &input).map_err(|error| error.to_string())?;
    let bytes = export_scene_ifc_with_data(&scene, &parsed, "asset-groups.ifc")
        .map_err(|error| error.to_string())?;
    Ok(String::from_utf8(bytes).unwrap())
}

fn record<'a>(wire: &'a str, class: &str, id: u32) -> (&'a str, &'a str) {
    let marker = format!("={class}('{}',", guid(id));
    let mut matches = wire.lines().filter(|line| line.contains(&marker));
    let result = matches.next().unwrap_or_else(|| panic!("missing {marker}"));
    assert!(matches.next().is_none(), "duplicate {marker}");
    (result.split_once('=').unwrap().0, result)
}

fn compare_pair(wire: &str, id: u32, asset: u32, members: &[(&str, u32)]) {
    let (asset_id, _) = record(wire, "IFCASSET", asset);
    let (_, actual) = record(wire, "IFCRELASSIGNSTOGROUP", id);
    let members = members
        .iter()
        .map(|(class, n)| record(wire, class, *n).0)
        .collect::<Vec<_>>()
        .join(",");
    assert!(
        actual.ends_with(&format!(",({members}),$,{asset_id});")),
        "{actual}"
    );
}

fn reject(meta: &Value, terms: &[&str]) {
    let error = run(meta).unwrap_err();
    assert!(
        terms.iter().all(|term| error.contains(term)),
        "expected {terms:?}; got {error}"
    );
}

#[test]
fn groups_exact_existing_roof_and_skylight_under_the_authored_asset() {
    let mut native = assets();
    rows(&mut native).push(link(LINK, ASSET, &[4, 9]));
    raw_data(&mut native).reverse();
    let native = run(&native).unwrap();

    let mut raw = assets();
    raw_data(&mut raw).push(raw_link(LINK, "rooflight", &[4, 9]));
    let raw = run(&raw).unwrap();
    for wire in [&native, &raw] {
        compare_pair(wire, LINK, ASSET, &[("IFCROOF", 4), ("IFCWINDOW", 9)]);
        assert_eq!(wire.matches("=IFCASSET(").count(), 2);
        assert_eq!(wire.matches("=IFCRELASSIGNSTOGROUP(").count(), 1);
        assert!(record(wire, "IFCASSET", ASSET).1.contains("'REF-01'"));
        assert!(record(wire, "IFCASSET", ASSET)
            .1
            .ends_with(",$,$,'2026-09-17',$);"));
        assert!(record(wire, "IFCASSET", PEER).1.contains("'REF-02'"));
        assert!(!wire.contains("=IFCCOSTVALUE("));
        assert!(wire.contains("=IFCORGANIZATION('Synthetic-ID','Fictional owner',$,$,$);"));
    }

    let before = run(&seed().1).unwrap();
    for (class, id) in [
        ("IFCBUILDING", 2),
        ("IFCBUILDINGSTOREY", 3),
        ("IFCROOF", 4),
        ("IFCSLAB", 5),
        ("IFCOPENINGELEMENT", 8),
        ("IFCWINDOW", 9),
        ("IFCSPACE", 10),
        ("IFCRELAGGREGATES", 25),
        ("IFCRELVOIDSELEMENT", 26),
        ("IFCRELFILLSELEMENT", 27),
    ] {
        assert_eq!(record(&native, class, id), record(&before, class, id));
        assert_eq!(record(&native, class, id), record(&raw, class, id));
    }
}

#[test]
fn preserves_multiple_memberships_and_released_object_definitions() {
    let mut meta = assets();
    meta["types"] = json!([{
        "id":guid(30),"ifc_class":"IfcWindowType","name":"Existing unassigned window type",
        "predefined_type":"WINDOW","operation_type":"SINGLE_PANEL"
    }]);
    rows(&mut meta).push(link(LINK, ASSET, &[4, 9, 10, 30]));
    raw_data(&mut meta).push(raw_link(SECOND_LINK, "same-name-peer", &[9]));
    let wire = run(&meta).unwrap();
    compare_pair(
        &wire,
        LINK,
        ASSET,
        &[
            ("IFCROOF", 4),
            ("IFCWINDOW", 9),
            ("IFCSPACE", 10),
            ("IFCWINDOWTYPE", 30),
        ],
    );
    compare_pair(&wire, SECOND_LINK, PEER, &[("IFCWINDOW", 9)]);
}

#[test]
fn keeps_unassigned_assets_and_the_existing_native_group_path() {
    let mut meta = assets();
    let absent = run(&meta).unwrap();
    assert_eq!(absent.matches("=IFCASSET(").count(), 2);
    assert!(!absent.contains("=IFCRELASSIGNSTOGROUP("));

    meta["objects"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":guid(70),"ifc_class":"IfcGroup","name":"Existing group"}));
    rows(&mut meta).push(link(LINK, 70, &[10, 9]));
    let with_resources = run(&meta).unwrap();
    let mut legacy = meta;
    raw_data(&mut legacy)
        .retain(|r| !matches!(r["entity"].as_str(), Some("IfcAsset" | "IfcOrganization")));
    let original = run(&legacy).unwrap();
    assert_eq!(
        record(&with_resources, "IFCRELASSIGNSTOGROUP", LINK),
        record(&original, "IFCRELASSIGNSTOGROUP", LINK)
    );
}

#[test]
fn preserves_native_relationship_scope_and_refuses_bad_keys_and_members() {
    for bad_target in [
        guid(90),
        guid(4),
        "rooflight".into(),
        guid(ASSET).replace("0r", "0R"),
    ] {
        let mut meta = assets();
        // Keep the member distinct from the test parent so this case
        // exercises parent-class validation rather than self-link rejection.
        let mut row = link(LINK, ASSET, &[9]);
        row["relating_id"] = json!(bad_target);
        rows(&mut meta).push(row);
        let expected = if bad_target == guid(4) {
            "requires an IfcGroup parent"
        } else {
            ".relating_id references unknown identifier"
        };
        reject(&meta, &[expected]);
    }
    for (members, reason) in [
        (vec![], "cannot be empty"),
        (vec![9, 9], "repeats"),
        (vec![90], "references unknown identifier"),
        (vec![ASSET], "references unknown identifier"),
    ] {
        let mut meta = assets();
        rows(&mut meta).push(link(LINK, ASSET, &members));
        reject(&meta, &[".related_ids", reason]);
    }
    let mut non_asset = assets();
    raw_data(&mut non_asset).push(json!({
        "entity":"IfcGroup","fields":{"GlobalId":guid(90),"Name":"Other exact class"}
    }));
    rows(&mut non_asset).push(link(LINK, 90, &[9]));
    reject(&non_asset, &[".relating_id references unknown identifier"]);

    let mut raw_member = assets();
    raw_data(&mut raw_member).push(json!({
        "entity":"IfcBuildingElementProxy","fields":{"GlobalId":guid(80),"Name":"Existing raw member"}
    }));
    rows(&mut raw_member).push(link(LINK, ASSET, &[80]));
    reject(
        &raw_member,
        &[".related_ids", "references unknown identifier"],
    );

    let mut duplicate_root = assets();
    rows(&mut duplicate_root).push(link(LINK, ASSET, &[9]));
    raw_data(&mut duplicate_root).push(raw_link(LINK, "same-name-peer", &[9]));
    reject(&duplicate_root, &["duplicates GlobalId", &guid(LINK)]);
}

#[test]
fn asset_group_remains_discoverable_without_a_new_relationship_kind() {
    let schema: Value = serde_json::from_str(model_data_schema()).unwrap();
    let rule = &schema["$defs"]["relationship"];
    let description = rule["description"].as_str().unwrap();
    assert!(description.contains("existing IfcAsset in ifc_records"));
    assert!(description.contains("existing native IfcObjectDefinition"));
    assert!(rule["properties"]["kind"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .any(|kind| kind == "groups"));
}
