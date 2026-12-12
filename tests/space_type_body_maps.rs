use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const HOUSE: &str = include_str!("fixtures/two-room-envelope/model.sculta");
const BEGIN: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end\n";
const A: u32 = 41;
const B: u32 = 42;
const ROOM_TYPE: u32 = 43;
const TYPE_LINK: u32 = 44;
const DECOY: u32 = 47;
const SHAPELESS: u32 = 48;
const MAP: &str = "body_map_from_occurrence";

fn gid(n: u32) -> String {
    format!("0e{n:020}")
}

fn fixture() -> (String, Value) {
    let (scene, annotation) = HOUSE.split_once(BEGIN).unwrap();
    let (annotation, _) = annotation.split_once(END).unwrap();
    let text = annotation
        .lines()
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    let mut data: Value = serde_json::from_str(&text).unwrap();
    let scene = format!(
        "{scene}room_stock=box(2.5,3,2.75,z0=0)\n\
         other_room_stock=box(2.5,3,2.75,z0=0)\n\
         inst(room_stock,at=[(10,2,.25),(14,2,.25)],name=\"repeat_room\",group=\"house/repeated-rooms\")\n\
         inst(other_room_stock,at=[(18,2,.25)],name=\"independent_room\",group=\"house/independent-room\")\n"
    );
    for (n, x, select) in [
        (A, 10, Some(("repeat_room_0", "house/repeated-rooms"))),
        (B, 14, Some(("repeat_room_1", "house/repeated-rooms"))),
        (
            DECOY,
            18,
            Some(("independent_room", "house/independent-room")),
        ),
        (SHAPELESS, 22, None),
    ] {
        let mut row = json!({
            "id":gid(n),"ifc_class":"IfcSpace","name":format!("Room {n}"),
            "placement":{"origin":[x,2,0.25],"rotation_deg":90}
        });
        if let Some((name, group)) = select {
            row["select"] = json!({"kind":"instance","name":name,"group":group});
        }
        data["objects"].as_array_mut().unwrap().push(row);
        data["relationships"][2]["related_ids"]
            .as_array_mut()
            .unwrap()
            .push(json!(gid(n)));
    }
    data["objects"].as_array_mut().unwrap().push(json!({
        "id":gid(53),"ifc_class":"IfcZone","name":"Authored room group"
    }));
    data["relationships"].as_array_mut().unwrap().push(json!({
        "id":gid(54),"kind":"groups","relating_id":gid(53),"related_ids":[gid(A),gid(B),gid(4)]
    }));
    data["zones"] = json!([
        {"id":gid(49),"name":"Original light zone","predefined_type":"LIGHTING",
         "space_ids":[gid(4)],"reference_id":gid(50)},
        {"id":gid(51),"name":"Authored thermal zone","predefined_type":"THERMAL",
         "space_ids":[gid(A),gid(B)],"reference_id":gid(52)}
    ]);
    data["types"] = json!([{
        "id":gid(ROOM_TYPE),"relationship_id":gid(TYPE_LINK),"ifc_class":"IfcSpaceType",
        "name":"Repeated room type","long_name":"Authored shared room body family",
        "predefined_type":"SPACE","occurrence_ids":[gid(A),gid(B)],"body_map_from_occurrence":gid(A)
    }]);
    data["property_sets"] = json!([
        {"id":gid(55),"name":"Authored room type note","object_ids":[gid(ROOM_TYPE)],"properties":[
            {"kind":"single","name":"AuthorNote","value":{"type":"label","value":"Repeated model stock"}}
        ]},
        {"id":gid(56),"relationship_id":gid(57),"name":"Authored west room note","object_ids":[gid(A)],"properties":[
            {"kind":"single","name":"AuthorNote","value":{"type":"label","value":"Occurrence-specific note"}}
        ]}
    ]);
    (scene, data)
}

fn export(scene: &str, data: Value) -> Result<String, String> {
    let source = format!("{scene}{BEGIN}# {data}\n{END}");
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "room-type-map.ifc")
        .map(|wire| String::from_utf8(wire).expect("IFC writer UTF-8 output"))
        .map_err(|why| why.to_string())
}

fn rooted(file: &str, root: u32) -> &str {
    let token = format!("('{}',", gid(root));
    file.lines().find(|row| row.contains(&token)).unwrap()
}

fn type_map(file: &str) -> &str {
    rooted(file, ROOM_TYPE).split(',').nth(6).unwrap()
}

fn body_map_for_room(file: &str, n: u32) -> &str {
    let pds = rooted(file, n).split(',').nth(6).unwrap();
    let shape = file
        .lines()
        .find_map(|line| line.strip_prefix(&format!("{pds}=IFCPRODUCTDEFINITIONSHAPE($,$,(")))
        .unwrap()
        .strip_suffix("));")
        .unwrap();
    let prefix = format!("{shape}=IFCSHAPEREPRESENTATION(");
    let item = file
        .lines()
        .find_map(|line| line.strip_prefix(&prefix))
        .unwrap()
        .split_once(",'Body','MappedRepresentation',(")
        .unwrap()
        .1
        .strip_suffix("));")
        .unwrap();
    file.lines()
        .find_map(|line| line.strip_prefix(&format!("{item}=IFCMAPPEDITEM(")))
        .unwrap()
        .split_once(',')
        .unwrap()
        .0
}

fn geometry(file: &str) -> Vec<&str> {
    file.lines()
        .filter(|line| {
            [
                "IFCAXIS2PLACEMENT",
                "IFCAXIS2PLACEMENT3D",
                "IFCCARTESIANPOINT",
                "IFCLOCALPLACEMENT",
                "IFCPRODUCTDEFINITIONSHAPE",
                "IFCSHAPEREPRESENTATION",
                "IFCREPRESENTATIONMAP",
                "IFCMAPPEDITEM",
                "IFCINDEXEDPOLYGONALFACE",
                "IFCPOLYGONALFACESET",
                "IFCCURVEBOUNDEDPLANE",
                "IFCCONNECTIONSURFACEGEOMETRY",
            ]
            .iter()
            .any(|entity| {
                line.split_once('=')
                    .is_some_and(|(_, fields)| fields.starts_with(entity))
            })
        })
        .collect()
}

#[test]
fn only_the_room_type_representation_map_slot_changes() {
    let (scene, mut data) = fixture();
    let selected = export(&scene, data.clone()).expect("attach existing room Body map");
    let map = type_map(&selected).trim_matches(['(', ')']);
    assert!(map.starts_with('#'));
    assert_eq!(body_map_for_room(&selected, A), map);
    assert_eq!(body_map_for_room(&selected, B), map);
    assert_ne!(body_map_for_room(&selected, DECOY), map);
    assert_eq!(selected.matches("=IFCREPRESENTATIONMAP(").count(), 2);
    assert!(rooted(&selected, ROOM_TYPE).contains("=IFCSPACETYPE("));
    assert!(rooted(&selected, ROOM_TYPE).contains(",.SPACE."));
    assert!(rooted(&selected, TYPE_LINK).contains("=IFCRELDEFINESBYTYPE("));
    assert!(rooted(&selected, 23).contains("=IFCRELAGGREGATES("));
    assert!(rooted(&selected, 24).contains("=IFCRELCONTAINEDINSPATIALSTRUCTURE("));
    assert!(rooted(&selected, 52).contains("=IFCRELREFERENCEDINSPATIALSTRUCTURE("));
    assert!(rooted(&selected, 54).contains("=IFCRELASSIGNSTOGROUP("));
    assert!(selected.contains("IFCLABEL('Repeated model stock')"));
    assert!(selected.contains("IFCLABEL('Occurrence-specific note')"));

    data["types"][0][MAP] = json!(gid(B));
    let other = export(&scene, data.clone()).unwrap();
    assert_eq!(rooted(&other, ROOM_TYPE), rooted(&selected, ROOM_TYPE));
    data["types"][0][MAP] = Value::Null;
    let null = export(&scene, data.clone()).unwrap();
    data["types"][0].as_object_mut().unwrap().remove(MAP);
    let omitted = export(&scene, data).unwrap();
    for control in [&null, &omitted] {
        assert_eq!(type_map(control), "$");
        assert_eq!(geometry(control), geometry(&selected));
        for root in [
            3, 4, 5, 6, 7, 8, 23, 24, 25, 26, 31, 32, 33, 34, A, B, TYPE_LINK, DECOY, SHAPELESS,
            49, 50, 51, 52, 53, 54, 55, 56, 57,
        ] {
            assert_eq!(rooted(control, root), rooted(&selected, root), "{root}");
        }
    }
}

#[test]
fn one_assigned_room_does_not_type_other_uses_of_its_map() {
    let (scene, mut data) = fixture();
    data["types"][0]["occurrence_ids"] = json!([gid(A)]);
    let wire = export(&scene, data).unwrap();
    let a_step = rooted(&wire, A).split_once('=').unwrap().0;
    let b_step = rooted(&wire, B).split_once('=').unwrap().0;
    let relation = rooted(&wire, TYPE_LINK);
    assert!(relation.contains(&format!(",({a_step}),")));
    assert!(!relation.contains(&format!(",({a_step},{b_step}),")));
    assert_eq!(body_map_for_room(&wire, A), body_map_for_room(&wire, B));
}

#[test]
fn distinct_map_identity_is_required_only_for_an_explicit_request() {
    let (scene, mut data) = fixture();
    data["types"][0]["occurrence_ids"] = json!([gid(A), gid(B), gid(DECOY)]);
    let reason = export(&scene, data.clone()).unwrap_err();
    assert!(reason.contains(MAP) && reason.contains("must already use the same native Body map"));
    data["types"][0][MAP] = Value::Null;
    let wire = export(&scene, data).unwrap();
    assert_eq!(type_map(&wire), "$");
    assert_ne!(body_map_for_room(&wire, A), body_map_for_room(&wire, DECOY));
}

#[test]
fn refuses_unassigned_direct_and_shape_free_sources_without_building_maps() {
    let (scene, base) = fixture();
    for (scope, selected, reason) in [
        (
            vec![A, B],
            DECOY,
            "must be an authored member of occurrence_ids",
        ),
        (vec![4], 4, "has no existing native mapped Body"),
        (
            vec![SHAPELESS],
            SHAPELESS,
            "has no existing native mapped Body",
        ),
        (
            vec![A, B, SHAPELESS],
            A,
            "must already use the same native Body map",
        ),
    ] {
        let mut data = base.clone();
        data["types"][0]["occurrence_ids"] = json!(scope.into_iter().map(gid).collect::<Vec<_>>());
        data["types"][0][MAP] = json!(gid(selected));
        let why = export(&scene, data).unwrap_err();
        assert!(why.contains(MAP) && why.contains(reason), "{why}");
    }
}

#[test]
fn compiled_schema_includes_room_types_without_replacing_existing_map_classes() {
    let schema: Value = serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let pattern = schema["$defs"]["typeAssignment"]["allOf"][0]["then"]["properties"]["ifc_class"]
        ["pattern"]
        .as_str()
        .unwrap();
    let choices = pattern
        .split_once('(')
        .unwrap()
        .1
        .split_once(')')
        .unwrap()
        .0;
    assert!(choices
        .split('|')
        .any(|class| class == "[Ss][Pp][Aa][Cc][Ee]"));
    assert!(choices
        .split('|')
        .any(|class| class == "[Ss][Pp][Aa][Tt][Ii][Aa][Ll][Zz][Oo][Nn][Ee]"));
    assert!(!choices.split('|').any(|class| class == "[Pp][Uu][Mm][Pp]"));
}
