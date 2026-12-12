use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const FIRST: &str = "1q00000000000000000001";
const SECOND: &str = "1q00000000000000000004";
const STOCK: &str = "1q00000000000000000005";
const TYPE: &str = "1q00000000000000000051";
const TYPING: &str = "1q00000000000000000052";
const FIELD: &str = "body_map_from_occurrence";

const SCRIPT: &str = r#"
units("mm")
bend_stock=box(56,15,12,z0=0)
inst(bend_stock,at=[(70,30,-5),(70,30,16)],rot=[(0,0,90),(0,0,90)],name="elbow",group="plumbing/bends")
"#;

fn model() -> Value {
    json!({
        "objects":[
            {"id":FIRST,"ifc_class":"IfcPipeFitting","name":"Authored pipe bend A",
             "select":{"kind":"instance","name":"elbow_0","group":"plumbing/bends"},
             "placement":{"origin":[70,30,-5],"rotation_deg":90}},
            {"id":SECOND,"ifc_class":"IfcPipeFitting","name":"Authored pipe bend B",
             "select":{"kind":"instance","name":"elbow_1","group":"plumbing/bends"},
             "placement":{"origin":[70,30,16],"rotation_deg":90}},
            {"id":STOCK,"ifc_class":"IfcBuildingElementProxy","name":"Retained stock",
             "select":{"kind":"part","name":"bend_stock"}},
        ],
        "types":[{
            "id":TYPE,"ifc_class":"IfcPipeFittingType","name":"Authored bend type",
            "predefined_type":"BEND","occurrence_ids":[FIRST,SECOND],"relationship_id":TYPING,
            "body_map_from_occurrence":FIRST
        }]
    })
}

fn export(data: Value, script: &str) -> Result<String, String> {
    let source = format!("{script}\n# sculta-ifc:begin v1\n# {data}\n# sculta-ifc:end\n");
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let wire = export_scene_ifc_with_data(&scene, &model, "pipe-fitting-type-map.ifc")
        .map_err(|why| why.to_string())?;
    Ok(String::from_utf8(wire).expect("IFC writer UTF-8 output"))
}

fn type_map(file: &str) -> &str {
    file.lines()
        .find(|row| row.contains(&format!("=IFCPIPEFITTINGTYPE('{TYPE}',")))
        // The known fixture type name contains no STEP delimiters.
        .and_then(|row| row.split(',').nth(6))
        .expect("one pipe-fitting type RepresentationMaps field")
}

fn geometry(file: &str) -> Vec<&str> {
    file.lines()
        .filter(|row| {
            row.split_once('=').is_some_and(|(_, fields)| {
                [
                    "IFCCARTESIANPOINT",
                    "IFCAXIS2PLACEMENT",
                    "IFCLOCALPLACEMENT",
                    "IFCPRODUCTDEFINITIONSHAPE",
                    "IFCSHAPEREPRESENTATION",
                    "IFCREPRESENTATIONMAP",
                    "IFCMAPPEDITEM",
                    "IFCCARTESIANTRANSFORMATIONOPERATOR3D",
                    "IFCPOLYLINE",
                    "IFCPOLYGONALFACESET",
                ]
                .iter()
                .any(|entity| fields.starts_with(entity))
            })
        })
        .collect()
}

#[test]
fn attaches_the_same_existing_map_to_the_type_without_moving_occurrences() {
    let actual = export(model(), SCRIPT).expect("native pipe-fitting type Body map");
    let map = type_map(&actual).trim_matches(['(', ')']);
    assert!(map.starts_with('#'));
    assert!(actual.contains(&format!("{map}=IFCREPRESENTATIONMAP(")));
    assert_eq!(actual.matches("=IFCREPRESENTATIONMAP(").count(), 1);
    assert_eq!(actual.matches(&format!("=IFCMAPPEDITEM({map},")).count(), 2);

    for (class, id) in [
        ("IFCPIPEFITTING", FIRST),
        ("IFCPIPEFITTING", SECOND),
        ("IFCBUILDINGELEMENTPROXY", STOCK),
        ("IFCRELDEFINESBYTYPE", TYPING),
    ] {
        assert!(actual.contains(&format!("={class}('{id}',")));
    }
    let mut second = model();
    second["types"][0][FIELD] = json!(SECOND);
    second["types"][0]["ifc_class"] = json!("IfcPIPEFITTINGTYPE");
    let second_actual = export(second, SCRIPT).expect("same shared map from either member");
    assert_eq!(type_map(&actual), type_map(&second_actual));
    assert_eq!(geometry(&actual), geometry(&second_actual));

    let mut unrequested = model();
    unrequested["types"][0][FIELD] = Value::Null;
    let null = export(unrequested.clone(), SCRIPT).expect("null type map");
    unrequested["types"][0]
        .as_object_mut()
        .expect("type record")
        .remove(FIELD);
    let omitted = export(unrequested, SCRIPT).expect("omitted type map");
    for variant in [null, omitted] {
        assert_eq!(type_map(&variant), "$");
        assert_eq!(geometry(&actual), geometry(&variant));
    }
}

#[test]
fn separate_equal_sized_stock_or_nonidentical_local_points_cannot_be_substituted() {
    let independent_stock = format!(
        "{SCRIPT}\nother_stock=box(56,15,12,z0=0)\ninst(other_stock,at=[(70,30,16)],rot=(0,0,90),name=\"other_elbow\",group=\"plumbing/bends\")"
    );
    let mut independent = model();
    independent["objects"][1]["select"]["name"] = json!("other_elbow");
    let local_residual = SCRIPT.replace("(70,30,16)", "(145,92,16)");
    let mut moved = model();
    moved["objects"][1]["placement"]["origin"] = json!([145, 92, 16]);
    for (fixture, script) in [(independent, independent_stock), (moved, local_residual)] {
        let error = export(fixture, &script).expect_err("not the exact same native Body map");
        assert!(
            error.contains(FIELD) && error.contains("same native Body map"),
            "{error}"
        );
    }
}

#[test]
fn the_map_source_must_be_an_assigned_occurrence_that_already_has_a_map() {
    let mut wrong_target = model();
    wrong_target["types"][0][FIELD] = json!(STOCK);
    let error = export(wrong_target, SCRIPT).expect_err("stock is not an assigned fitting");
    assert!(
        error.contains(FIELD) && error.contains("authored member"),
        "{error}"
    );

    let mut direct = model();
    direct["objects"][0]["select"] = json!({"kind":"part","name":"fitting_a"});
    let script = format!("{SCRIPT}\nfitting_a=box(56,15,12,z0=0)");
    let error = export(direct, &script).expect_err("direct part has no native Body map");
    assert!(
        error.contains(FIELD) && error.contains("no existing native mapped Body"),
        "{error}"
    );
}

fn duct_model() -> Value {
    let mut data = model();
    data["types"][0]["ifc_class"] = json!("IfcDuctFittingType");
    data["types"][0]["name"] = json!("Authored duct bend type");
    data["objects"][0]["name"] = json!("Authored duct bend A");
    data["objects"][1]["name"] = json!("Authored duct bend B");
    for object in &mut data["objects"].as_array_mut().expect("objects")[..2] {
        object["ifc_class"] = json!("IfcDuctFitting");
    }
    let objects = data["objects"].as_array_mut().expect("objects");
    for index in [2, 3] {
        objects.push(json!({"id":gid(index),"ifc_class":"IfcDuctSegment"}));
    }
    for (index, direction, origin) in [
        (11, "SINK", [54, 18, -4]),
        (12, "SOURCE", [78, 35, -4]),
        (13, "SOURCE", [53, 18, -4]),
        (14, "SINK", [79, 35, -4]),
        (15, "SINK", [76, 26, 22]),
        (16, "SOURCE", [85, 39, 24]),
    ] {
        objects.push(json!({
            "id":gid(index),"ifc_class":"IfcDistributionPort",
            "predefined_type":"DUCT","port_flow_direction":direction,
            "port_system_type":"VENTILATION","placement":{"origin":origin}
        }));
    }
    data["relationships"] = json!([
        {"kind":"nests","id":gid(21),"relating_id":FIRST,"related_ids":[gid(11),gid(12)]},
        {"kind":"nests","id":gid(22),"relating_id":gid(2),"related_ids":[gid(13)]},
        {"kind":"nests","id":gid(23),"relating_id":gid(3),"related_ids":[gid(14)]},
        {"kind":"nests","id":gid(28),"relating_id":SECOND,"related_ids":[gid(15),gid(16)]}
    ]);
    data["port_connections"] = json!([
        {"id":gid(31),"relating_port_id":gid(13),"related_port_id":gid(11)},
        {"id":gid(32),"relating_port_id":gid(12),"related_port_id":gid(14)}
    ]);
    data["systems"] = json!([{
        "id":gid(41),"name":"Authored ventilation branch","predefined_type":"VENTILATION",
        "member_ids":[gid(3),FIRST,gid(2),SECOND],"assignment_id":gid(42)
    }]);
    data["curve_representations"] = json!([{
        "element_id":FIRST,"identifier":"Axis",
        "curves":[{"kind":"IfcPolyline","points":[[-1,0,0],[2,0,0]]}]
    }]);
    data
}

fn gid(index: u8) -> String {
    format!("1q{index:020}")
}

fn authored_row<'a>(file: &'a str, class: &str, guid: &str) -> &'a str {
    let prefix = format!("={class}('{guid}',");
    file.lines()
        .find(|row| row.contains(&prefix))
        .unwrap_or_else(|| panic!("missing {class} {guid}"))
}

fn step_id(row: &str) -> &str {
    row.split_once('=').expect("STEP entity instance").0
}

fn duct_type_wire(file: &str) -> (&str, &str) {
    duct_type_wire_for(file, "IFCDUCTFITTINGTYPE")
}

fn duct_type_wire_for<'a>(file: &'a str, class: &str) -> (&'a str, &'a str) {
    let row = authored_row(file, class, TYPE);
    // This fixture's type name has no STEP delimiters.
    let map = row.split(',').nth(6).expect("type RepresentationMaps");
    (row, map)
}

fn duct_graph(file: &str) -> Vec<&str> {
    duct_graph_for(file, "IFCDUCTFITTING", "IFCDUCTFITTINGTYPE")
}

fn duct_graph_for<'a>(file: &'a str, occurrence: &str, ty: &str) -> Vec<&'a str> {
    let mut rows = vec![
        authored_row(file, occurrence, FIRST),
        authored_row(file, occurrence, SECOND),
        authored_row(file, "IFCDUCTSEGMENT", &gid(2)),
        authored_row(file, "IFCDUCTSEGMENT", &gid(3)),
        authored_row(file, "IFCBUILDINGELEMENTPROXY", STOCK),
        authored_row(file, "IFCRELDEFINESBYTYPE", TYPING),
        authored_row(file, "IFCDISTRIBUTIONSYSTEM", &gid(41)),
        authored_row(file, "IFCRELASSIGNSTOGROUP", &gid(42)),
    ];
    let type_id = step_id(duct_type_wire_for(file, ty).0);
    let first_id = step_id(rows[0]);
    let second_id = step_id(rows[1]);
    let upstream_id = step_id(rows[2]);
    let downstream_id = step_id(rows[3]);
    let system_id = step_id(rows[6]);
    assert!(rows[0].ends_with(",$,$);") && rows[1].ends_with(",$,$);"));
    assert!(rows[5].ends_with(&format!(",({first_id},{second_id}),{type_id});")));
    assert!(rows[6].ends_with(",.VENTILATION.);"));
    assert!(rows[7].ends_with(&format!(
        ",({downstream_id},{first_id},{upstream_id},{second_id}),$,{system_id});"
    )));

    let ports: Vec<_> = (11..=16)
        .map(|index| authored_row(file, "IFCDISTRIBUTIONPORT", &gid(index)))
        .collect();
    for (row, direction) in ports
        .iter()
        .zip(["SINK", "SOURCE", "SOURCE", "SINK", "SINK", "SOURCE"])
    {
        assert!(row.ends_with(&format!(",.{direction}.,.DUCT.,.VENTILATION.);")));
    }
    assert_eq!(file.matches("=IFCDISTRIBUTIONPORT(").count(), 6);

    for (index, relating, related) in [(31, 2, 0), (32, 1, 3)] {
        let row = authored_row(file, "IFCRELCONNECTSPORTS", &gid(index));
        let relating = step_id(ports[relating]);
        let related = step_id(ports[related]);
        assert!(row.ends_with(&format!(",{relating},{related},$);")));
        rows.push(row);
    }
    assert_eq!(file.matches("=IFCRELCONNECTSPORTS(").count(), 2);

    for (index, host, port_indices) in [
        (21, first_id, &[0, 1][..]),
        (22, upstream_id, &[2][..]),
        (23, downstream_id, &[3][..]),
        (28, second_id, &[4, 5][..]),
    ] {
        let related = port_indices
            .iter()
            .map(|&i| step_id(ports[i]))
            .collect::<Vec<_>>()
            .join(",");
        let row = authored_row(file, "IFCRELNESTS", &gid(index));
        assert!(row.ends_with(&format!(",{host},({related}));")));
        rows.push(row);
    }
    rows.extend(ports);
    rows
}

#[test]
fn duct_type_reuses_the_existing_body_map_and_changes_only_the_type_field() {
    let duct = duct_model();
    let first = export(duct.clone(), SCRIPT).expect("first assigned duct shares the map");
    let (type_row, map_list) = duct_type_wire(&first);
    let map = map_list.trim_matches(['(', ')']);
    assert!(map.starts_with('#'));
    assert_eq!(map_list, format!("({map})"));
    assert!(type_row.ends_with(",.BEND.);"));
    assert!(first.contains(&format!("{map}=IFCREPRESENTATIONMAP(")));
    assert_eq!(first.matches("=IFCREPRESENTATIONMAP(").count(), 1);
    assert_eq!(first.matches(&format!("=IFCMAPPEDITEM({map},")).count(), 2);
    assert_eq!(
        first
            .matches("=IFCCARTESIANTRANSFORMATIONOPERATOR3D(")
            .count(),
        2
    );
    assert_eq!(first.matches(",'Axis','Curve3D',").count(), 1);
    assert_eq!(first.matches("=IFCPOLYLINE(").count(), 1);
    assert!(first.contains("=IFCCARTESIANPOINT((-1.0,0.0,0.0));"));
    assert!(first.contains("=IFCCARTESIANPOINT((2.0,0.0,0.0));"));

    let mut second = duct.clone();
    second["types"][0][FIELD] = json!(SECOND);
    second["types"][0]["ifc_class"] = json!("IfcDUCTFITTINGTYPE");
    let second = export(second, SCRIPT).expect("second assigned duct shares the same map");
    assert_eq!(duct_type_wire(&second), (type_row, map_list));
    assert_eq!(geometry(&first), geometry(&second));
    assert_eq!(duct_graph(&first), duct_graph(&second));

    let mut unset = duct;
    unset["types"][0][FIELD] = Value::Null;
    let null = export(unset.clone(), SCRIPT).expect("null type map request");
    unset["types"][0]
        .as_object_mut()
        .expect("type record")
        .remove(FIELD);
    let omitted = export(unset, SCRIPT).expect("omitted type map request");
    for variant in [null, omitted] {
        let (row, field) = duct_type_wire(&variant);
        assert_eq!(field, "$");
        assert_eq!(type_row.replacen(&format!(",{map_list},"), ",$,", 1), row);
        assert_eq!(geometry(&first), geometry(&variant));
        assert_eq!(duct_graph(&first), duct_graph(&variant));
    }
}

#[test]
fn duct_type_refuses_distinct_existing_maps_and_nonmembers() {
    let needle = "(70,30,16)";
    let separate_stock = format!(
        "{SCRIPT}\nother_stock=box(56,15,12,z0=0)\ninst(other_stock,at=[{needle}],rot=(0,0,90),name=\"other_elbow\",group=\"plumbing/bends\")"
    );
    let mut separate = duct_model();
    separate["objects"][1]["select"]["name"] = json!("other_elbow");

    let offset = SCRIPT.replace(needle, "(145,92,16)");
    let mut moved = duct_model();
    moved["objects"][1]["placement"]["origin"] = json!([145, 92, 16]);
    for (data, script) in [(separate, separate_stock), (moved, offset)] {
        let error = export(data, &script).expect_err("distinct native map identities");
        assert!(
            error.contains(FIELD) && error.contains("same native Body map"),
            "{error}"
        );
    }

    let mut unassigned = duct_model();
    unassigned["types"][0][FIELD] = json!(STOCK);
    let error = export(unassigned, SCRIPT).expect_err("source is not an assigned duct");
    assert!(
        error.contains(FIELD) && error.contains("authored member"),
        "{error}"
    );

    let mut direct = duct_model();
    direct["objects"][0]["select"] = json!({"kind":"part","name":"fitting_a"});
    let direct_script = format!("{SCRIPT}\nfitting_a=box(56,15,12,z0=0)");
    let error = export(direct, &direct_script).expect_err("direct part has no mapped Body");
    assert!(
        error.contains(FIELD) && error.contains("no existing native mapped Body"),
        "{error}"
    );
}

fn duct_segment_model() -> Value {
    let mut data = duct_model();
    data["types"][0]["ifc_class"] = json!("IfcDuctSegmentType");
    data["types"][0]["name"] = json!("Authored straight duct type");
    data["types"][0]["predefined_type"] = json!("RIGIDSEGMENT");
    for (object, name) in data["objects"].as_array_mut().unwrap()[..2]
        .iter_mut()
        .zip(["Authored duct segment A", "Authored duct segment B"])
    {
        object["ifc_class"] = json!("IfcDuctSegment");
        object["name"] = json!(name);
    }
    data["project"] = json!({"id":gid(7),"name":"Authored ventilation project"});
    data["objects"].as_array_mut().unwrap().extend([
        json!({"id":gid(6),"ifc_class":"IfcSpace","name":"Authored served room"}),
        json!({"id":gid(8),"ifc_class":"IfcBuilding","name":"Authored building"}),
        json!({"id":gid(9),"ifc_class":"IfcBuildingStorey","name":"Authored storey"}),
    ]);
    data["relationships"].as_array_mut().unwrap().extend([
        json!({"kind":"aggregates","id":gid(44),"relating_id":gid(7),"related_ids":[gid(8)]}),
        json!({"kind":"aggregates","id":gid(45),"relating_id":gid(8),"related_ids":[gid(9)]}),
        json!({"kind":"aggregates","id":gid(46),"relating_id":gid(9),"related_ids":[gid(6)]}),
    ]);
    data["systems"][0]["services"] = json!([{"spatial_id":gid(6),"relationship_id":gid(43)}]);
    data
}

#[test]
fn duct_segment_type_references_only_the_existing_shared_map() {
    let data = duct_segment_model();
    let first = export(data.clone(), SCRIPT).expect("explicit existing native Body map");
    let (row, list) = duct_type_wire_for(&first, "IFCDUCTSEGMENTTYPE");
    let id = list.trim_matches(['(', ')']);
    assert!(id.starts_with('#'));
    assert_eq!(list, format!("({id})"));
    assert!(row.ends_with(",.RIGIDSEGMENT.);"));
    assert_eq!(first.matches("=IFCREPRESENTATIONMAP(").count(), 1);
    assert_eq!(first.matches(&format!("=IFCMAPPEDITEM({id},")).count(), 2);
    assert_eq!(first.matches(",'Axis','Curve3D',").count(), 1);
    let space = step_id(authored_row(&first, "IFCSPACE", &gid(6)));
    let system = step_id(authored_row(&first, "IFCDISTRIBUTIONSYSTEM", &gid(41)));
    let service = authored_row(&first, "IFCRELREFERENCEDINSPATIALSTRUCTURE", &gid(43));
    assert!(service.ends_with(&format!(",({system}),{space});")));

    let graph = duct_graph_for(&first, "IFCDUCTSEGMENT", "IFCDUCTSEGMENTTYPE");
    let mut second = data.clone();
    second["types"][0][FIELD] = json!(SECOND);
    second["types"][0]["ifc_class"] = json!("IfcDuCtSeGmEnTtYpE");
    let second = export(second, SCRIPT).expect("matched type class and same shared map");
    assert_eq!(
        duct_type_wire_for(&second, "IFCDUCTSEGMENTTYPE"),
        (row, list)
    );
    assert_eq!(geometry(&first), geometry(&second));
    assert_eq!(
        graph,
        duct_graph_for(&second, "IFCDUCTSEGMENT", "IFCDUCTSEGMENTTYPE")
    );

    let mut omitted = data.clone();
    omitted["types"][0].as_object_mut().unwrap().remove(FIELD);
    let mut null = data;
    null["types"][0][FIELD] = Value::Null;
    for control in [omitted, null] {
        let wire = export(control, SCRIPT).expect("unset map field");
        let (unset, field) = duct_type_wire_for(&wire, "IFCDUCTSEGMENTTYPE");
        assert_eq!(field, "$");
        assert_eq!(row.replacen(&format!(",{list},"), ",$,", 1), unset);
        assert_eq!(geometry(&first), geometry(&wire));
        assert_eq!(
            graph,
            duct_graph_for(&wire, "IFCDUCTSEGMENT", "IFCDUCTSEGMENTTYPE")
        );
        assert_eq!(
            service,
            authored_row(&wire, "IFCRELREFERENCEDINSPATIALSTRUCTURE", &gid(43))
        );
    }
}

#[test]
fn equal_duct_meshes_do_not_substitute_for_a_shared_map_identity() {
    let script = format!(
        "{SCRIPT}other_stock=box(56,15,12,z0=0)\ninst(other_stock,at=[(70,30,16)],rot=(0,0,90),name=\"other_segment\",group=\"plumbing/bends\")"
    );
    let mut data = duct_segment_model();
    data["objects"][1]["select"]["name"] = json!("other_segment");
    let error = export(data.clone(), &script).unwrap_err();
    assert!(
        error.contains(FIELD) && error.contains("same native Body map"),
        "{error}"
    );
    data["types"][0][FIELD] = Value::Null;
    let wire = export(data, &script).expect("no type map request");
    assert_eq!(duct_type_wire_for(&wire, "IFCDUCTSEGMENTTYPE").1, "$");
    // Selecting other_segment does not remove elbow_1 from the scene. The
    // unselected instance keeps its separate map in the whole-model export.
    assert_eq!(wire.matches("=IFCREPRESENTATIONMAP(").count(), 3);
}

fn pipe_segment_model() -> Value {
    let mut segment = model();
    segment["types"][0]["ifc_class"] = json!("IfcPipeSegmentType");
    segment["types"][0]["name"] = json!("Authored pipe segment type");
    segment["types"][0]["predefined_type"] = json!("RIGIDSEGMENT");
    for (object, name) in segment["objects"].as_array_mut().unwrap()[..2]
        .iter_mut()
        .zip(["Authored pipe segment A", "Authored pipe segment B"])
    {
        object["ifc_class"] = json!("IfcPipeSegment");
        object["name"] = json!(name);
    }
    segment
}

#[test]
fn pipe_segment_type_reuses_the_existing_map_of_its_exact_assigned_instances() {
    let mut data = pipe_segment_model();
    let wire = export(data.clone(), SCRIPT).expect("existing shared pipe Body map");
    let (typed, list) = duct_type_wire_for(&wire, "IFCPIPESEGMENTTYPE");
    let map = list.trim_matches(['(', ')']);
    assert!(map.starts_with('#'));
    assert_eq!(list, format!("({map})"));
    assert!(typed.ends_with(",.RIGIDSEGMENT.);"));
    assert_eq!(wire.matches("=IFCREPRESENTATIONMAP(").count(), 1);
    assert_eq!(wire.matches(&format!("=IFCMAPPEDITEM({map},")).count(), 2);

    data["types"][0][FIELD] = json!(SECOND);
    data["types"][0]["ifc_class"] = json!("IfcPiPeSeGmEnTtYpE");
    let second = export(data.clone(), SCRIPT).expect("same map from the second pipe segment");
    assert_eq!(
        duct_type_wire_for(&second, "IFCPIPESEGMENTTYPE"),
        (typed, list)
    );
    assert_eq!(geometry(&wire), geometry(&second));

    data["types"][0][FIELD] = Value::Null;
    let null = export(data.clone(), SCRIPT).expect("explicitly absent type map");
    data["types"][0].as_object_mut().unwrap().remove(FIELD);
    let omitted = export(data, SCRIPT).expect("no type map selector");
    for control in [null, omitted] {
        let (unbound, field) = duct_type_wire_for(&control, "IFCPIPESEGMENTTYPE");
        assert_eq!(field, "$");
        assert_eq!(unbound, typed.replacen(&format!(",{list},"), ",$,", 1));
        assert_eq!(geometry(&wire), geometry(&control));
        for (class, id) in [
            ("IFCPIPESEGMENT", FIRST),
            ("IFCPIPESEGMENT", SECOND),
            ("IFCRELDEFINESBYTYPE", TYPING),
            ("IFCBUILDINGELEMENTPROXY", STOCK),
        ] {
            assert_eq!(
                authored_row(&wire, class, id),
                authored_row(&control, class, id)
            );
        }
    }
}

#[test]
fn pipe_segment_type_refuses_wrong_member_map_identity_or_body_kind() {
    let mut models = Vec::new();

    let mut data = pipe_segment_model();
    data["types"][0][FIELD] = json!(STOCK);
    models.push((data, SCRIPT.to_owned(), "authored member"));

    let mut data = pipe_segment_model();
    data["objects"][1]["ifc_class"] = json!("IfcDuctSegment");
    models.push((data, SCRIPT.to_owned(), "IfcPipeSegment"));

    let mut data = pipe_segment_model();
    data["objects"][1]["select"]["name"] = json!("other_segment");
    let same_dimensions = format!(
        "{SCRIPT}other_stock=box(56,15,12,z0=0)\ninst(other_stock,at=[(70,30,16)],rot=(0,0,90),name=\"other_segment\",group=\"plumbing/bends\")"
    );
    models.push((data, same_dimensions, "same native Body map"));

    let mut data = pipe_segment_model();
    data["objects"][0]["select"] = json!({"kind":"part","name":"direct_segment"});
    models.push((
        data,
        format!("{SCRIPT}direct_segment=box(56,15,12,z0=0)"),
        "no existing native mapped Body",
    ));

    for (model, script, reason) in models {
        let error = export(model, &script).unwrap_err();
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn raw_duct_map_still_reuses_the_authored_representation_reference() {
    let source = json!({"ifc_records":[
        {"entity":"IfcCartesianPoint","key":"zero","fields":{"Coordinates":[0,0,0]}},
        {"entity":"IfcAxis2Placement3D","key":"origin","fields":{"Location":{"ref":"zero"}}},
        {"entity":"IfcGeometricRepresentationContext","key":"ctx","fields":{
            "ContextIdentifier":"Model","ContextType":"Model","CoordinateSpaceDimension":3,
            "WorldCoordinateSystem":{"ref":"origin"}
        }},
        {"entity":"IfcCartesianPointList3D","key":"points","fields":{
            "CoordList":[[0,0,0],[56,0,0],[0,15,0],[0,0,12]]
        }},
        {"entity":"IfcTriangulatedFaceSet","key":"solid","fields":{
            "Coordinates":{"ref":"points"},"Closed":true,
            "CoordIndex":[[1,3,2],[1,2,4],[2,3,4],[1,4,3]]
        }},
        {"entity":"IfcShapeRepresentation","key":"mapped-body","fields":{
            "ContextOfItems":{"ref":"ctx"},"RepresentationIdentifier":"Body",
            "RepresentationType":"Tessellation","Items":[{"ref":"solid"}]
        }},
        {"entity":"IfcRepresentationMap","key":"body-map","fields":{
            "MappingOrigin":{"ref":"origin"},"MappedRepresentation":{"ref":"mapped-body"}
        }},
        {"entity":"IfcCartesianTransformationOperator3D","key":"identity","fields":{
            "LocalOrigin":{"ref":"zero"}
        }},
        {"entity":"IfcMappedItem","key":"use-a","fields":{
            "MappingSource":{"ref":"body-map"},"MappingTarget":{"ref":"identity"}
        }},
        {"entity":"IfcMappedItem","key":"use-b","fields":{
            "MappingSource":{"ref":"body-map"},"MappingTarget":{"ref":"identity"}
        }},
        {"entity":"IfcShapeRepresentation","key":"body-a","fields":{
            "ContextOfItems":{"ref":"ctx"},"RepresentationIdentifier":"Body",
            "RepresentationType":"MappedRepresentation","Items":[{"ref":"use-a"}]
        }},
        {"entity":"IfcShapeRepresentation","key":"body-b","fields":{
            "ContextOfItems":{"ref":"ctx"},"RepresentationIdentifier":"Body",
            "RepresentationType":"MappedRepresentation","Items":[{"ref":"use-b"}]
        }},
        {"entity":"IfcProductDefinitionShape","key":"shape-a","fields":{
            "Representations":[{"ref":"body-a"}]
        }},
        {"entity":"IfcProductDefinitionShape","key":"shape-b","fields":{
            "Representations":[{"ref":"body-b"}]
        }},
        {"entity":"IfcLocalPlacement","key":"pose-a","fields":{
            "RelativePlacement":{"ref":"origin"}
        }},
        {"entity":"IfcCartesianPoint","key":"second-origin","fields":{"Coordinates":[0,0,21]}},
        {"entity":"IfcAxis2Placement3D","key":"second-frame","fields":{
            "Location":{"ref":"second-origin"}
        }},
        {"entity":"IfcLocalPlacement","key":"pose-b","fields":{
            "RelativePlacement":{"ref":"second-frame"}
        }},
        {"entity":"IfcDuctFitting","key":"duct-a","fields":{
            "GlobalId":FIRST,"ObjectPlacement":{"ref":"pose-a"},"Representation":{"ref":"shape-a"}
        }},
        {"entity":"IfcDuctFitting","key":"duct-b","fields":{
            "GlobalId":SECOND,"ObjectPlacement":{"ref":"pose-b"},"Representation":{"ref":"shape-b"}
        }},
        {"entity":"IfcDuctFittingType","key":"duct-type","fields":{
            "GlobalId":TYPE,"PredefinedType":"BEND","RepresentationMaps":[{"ref":"body-map"}]
        }},
        {"entity":"IfcRelDefinesByType","key":"bind","fields":{
            "GlobalId":TYPING,"RelatedObjects":[{"ref":"duct-a"},{"ref":"duct-b"}],
            "RelatingType":{"ref":"duct-type"}
        }}
    ]});
    let file = export(source, r#"units("mm")"#).expect("unchanged pure raw duct map route");
    let (type_row, map_list) = duct_type_wire(&file);
    let map = map_list.trim_matches(['(', ')']);
    assert_eq!(map_list, format!("({map})"));
    assert!(map.starts_with('#'));
    assert!(file.contains(&format!("{map}=IFCREPRESENTATIONMAP(")));
    assert_eq!(file.matches("=IFCREPRESENTATIONMAP(").count(), 1);
    assert_eq!(file.matches(&format!("=IFCMAPPEDITEM({map},")).count(), 2);

    let a = step_id(authored_row(&file, "IFCDUCTFITTING", FIRST));
    let b = step_id(authored_row(&file, "IFCDUCTFITTING", SECOND));
    let t = step_id(type_row);
    assert!(
        authored_row(&file, "IFCRELDEFINESBYTYPE", TYPING).ends_with(&format!(",({a},{b}),{t});"))
    );
}

fn heat_exchanger_model() -> Value {
    let mut data = duct_segment_model();
    data["types"][0]["ifc_class"] = json!("IfcHeatExchangerType");
    data["types"][0]["name"] = json!("Authored exchanger stock type");
    data["types"][0]["predefined_type"] = json!("PLATE");
    data["types"][0]["tag"] = json!("HX-STOCK-01");
    for (index, name) in [(0, "Authored exchanger A"), (1, "Authored exchanger B")] {
        data["objects"][index]["ifc_class"] = json!("IfcHeatExchanger");
        data["objects"][index]["name"] = json!(name);
    }
    data
}

#[test]
fn heat_exchanger_type_attaches_only_the_existing_body_map() {
    let mut data = heat_exchanger_model();
    let first = export(data.clone(), SCRIPT).expect("existing exchanger Body map");
    let (type_row, map_list) = duct_type_wire_for(&first, "IFCHEATEXCHANGERTYPE");
    let map = map_list.trim_matches(['(', ')']);
    assert!(map.starts_with('#'));
    assert_eq!(map_list, format!("({map})"));
    assert!(type_row.ends_with(",'HX-STOCK-01',$,.PLATE.);"));
    assert_eq!(first.matches("=IFCREPRESENTATIONMAP(").count(), 1);
    assert_eq!(first.matches(&format!("=IFCMAPPEDITEM({map},")).count(), 2);
    assert_eq!(first.matches(",'Axis','Curve3D',").count(), 1);

    let graph = duct_graph_for(&first, "IFCHEATEXCHANGER", "IFCHEATEXCHANGERTYPE");
    data["types"][0][FIELD] = json!(SECOND);
    data["types"][0]["ifc_class"] = json!("IfcHeAtExChAnGeRtYpE");
    let second = export(data.clone(), SCRIPT).expect("second member already uses the same map");
    assert_eq!(
        duct_type_wire_for(&second, "IFCHEATEXCHANGERTYPE"),
        (type_row, map_list)
    );
    assert_eq!(geometry(&first), geometry(&second));

    for explicit_null in [true, false] {
        if explicit_null {
            data["types"][0][FIELD] = Value::Null;
        } else {
            data["types"][0].as_object_mut().unwrap().remove(FIELD);
        }
        let other = export(data.clone(), SCRIPT).expect("type map not requested");
        let (omitted, field) = duct_type_wire_for(&other, "IFCHEATEXCHANGERTYPE");
        assert_eq!(field, "$");
        assert_eq!(
            type_row.replacen(&format!(",{map_list},"), ",$,", 1),
            omitted
        );
        assert_eq!(geometry(&first), geometry(&other));
        assert_eq!(
            graph,
            duct_graph_for(&other, "IFCHEATEXCHANGER", "IFCHEATEXCHANGERTYPE")
        );
        assert_eq!(
            authored_row(&first, "IFCRELREFERENCEDINSPATIALSTRUCTURE", &gid(43)),
            authored_row(&other, "IFCRELREFERENCEDINSPATIALSTRUCTURE", &gid(43))
        );
    }
}

#[test]
fn heat_exchanger_type_cannot_choose_a_distinct_unassigned_or_unmapped_body() {
    let distinct_script = format!(
        "{SCRIPT}other_stock=box(56,15,12,z0=0)\ninst(other_stock,at=[(70,30,16)],rot=(0,0,90),name=\"other_exchanger\",group=\"plumbing/bends\")"
    );
    let mut distinct = heat_exchanger_model();
    distinct["objects"][1]["select"]["name"] = json!("other_exchanger");
    let why = export(distinct.clone(), &distinct_script).unwrap_err();
    assert!(
        why.contains(FIELD) && why.contains("same native Body map"),
        "{why}"
    );
    distinct["types"][0][FIELD] = Value::Null;
    let wire = export(distinct, &distinct_script).expect("both separate maps are preserved");
    assert_eq!(duct_type_wire_for(&wire, "IFCHEATEXCHANGERTYPE").1, "$");
    assert_eq!(wire.matches("=IFCREPRESENTATIONMAP(").count(), 3);

    let mut omitted = heat_exchanger_model();
    omitted["types"][0][FIELD] = json!(STOCK);
    let why = export(omitted, SCRIPT).unwrap_err();
    assert!(
        why.contains(FIELD) && why.contains("authored member"),
        "{why}"
    );

    let mut direct = heat_exchanger_model();
    direct["objects"][0]["select"] = json!({"kind":"part","name":"direct_exchanger"});
    let direct_script = format!("{SCRIPT}\ndirect_exchanger=box(56,15,12,z0=0)");
    let why = export(direct, &direct_script).unwrap_err();
    assert!(
        why.contains(FIELD) && why.contains("no existing native mapped Body"),
        "{why}"
    );
}

#[test]
fn heat_exchanger_map_needs_an_exact_selected_member_and_does_not_add_filter_map_scope() {
    let mut single = heat_exchanger_model();
    single["types"][0]["occurrence_ids"] = json!([FIRST]);
    let wire = export(single, SCRIPT).expect("single already mapped exchanger");
    let (typ, map) = duct_type_wire_for(&wire, "IFCHEATEXCHANGERTYPE");
    assert!(map.starts_with("(#") && map.ends_with(')'));
    let first = step_id(authored_row(&wire, "IFCHEATEXCHANGER", FIRST));
    let type_id = step_id(typ);
    assert!(authored_row(&wire, "IFCRELDEFINESBYTYPE", TYPING)
        .ends_with(&format!(",({first}),{type_id});")));

    let mut other = heat_exchanger_model();
    for n in [0, 1] {
        other["objects"][n]["ifc_class"] = json!("IfcFilter");
    }
    other["types"][0]["ifc_class"] = json!("IfcFilterType");
    other["types"][0]["predefined_type"] = json!("WATERFILTER");
    let why = export(other.clone(), SCRIPT).unwrap_err();
    assert!(
        why.contains(FIELD) && why.contains("support this Body map binding"),
        "{why}"
    );
    other["types"][0][FIELD] = Value::Null;
    let wire = export(other, SCRIPT).expect("ordinary authored filter type");
    assert_eq!(duct_type_wire_for(&wire, "IFCFILTERTYPE").1, "$");
}

fn flow_meter_mapping_model() -> Value {
    let mut data = heat_exchanger_model();
    data["types"][0]["ifc_class"] = json!("IfcFlowMeterType");
    data["types"][0]["name"] = json!("Authored water meter stock type");
    data["types"][0]["predefined_type"] = json!("WATERMETER");
    data["types"][0]["tag"] = json!("WM-STOCK-01");
    for object in data["objects"].as_array_mut().unwrap() {
        match object["id"].as_str() {
            Some(FIRST) | Some(SECOND) => {
                object["ifc_class"] = json!("IfcFlowMeter");
                object["name"] = json!("Authored water meter");
            }
            _ if object["ifc_class"] == "IfcDuctSegment" => {
                object["ifc_class"] = json!("IfcPipeSegment");
            }
            _ if object["ifc_class"] == "IfcDistributionPort" => {
                object["predefined_type"] = json!("PIPE");
                object["port_system_type"] = json!("DOMESTICCOLDWATER");
            }
            _ => {}
        }
    }
    data["systems"][0]["name"] = json!("Authored cold-water branch");
    data["systems"][0]["predefined_type"] = json!("DOMESTICCOLDWATER");
    let enumeration: Vec<_> = [
        "COMPOUND",
        "INFERENTIAL",
        "PISTON",
        "OTHER",
        "NOTKNOWN",
        "UNSET",
    ]
    .into_iter()
    .map(|value| json!({"type":"label","value":value}))
    .collect();
    data["property_sets"] = json!([{
        "id":gid(61),"name":"Pset_FlowMeterTypeWaterMeter","object_ids":[TYPE],
        "properties":[
            {"kind":"enumerated","name":"Type","values":[{"type":"label","value":"INFERENTIAL"}],
             "enumeration":{"name":"PEnum_WaterMeterType","values":enumeration}},
            {"kind":"single","name":"MaximumFlowRate",
             "value":{"type":"volumetric_flow_rate","value":4.125},"unit":"m3/h"}
        ]
    }]);
    data
}

fn meter_graph(wire: &str) -> Vec<std::borrow::Cow<'_, str>> {
    use std::borrow::Cow;

    // The script declares these paths, but their IFC group GlobalIds are allocated.
    let scene_groups: Vec<_> = wire
        .lines()
        .filter_map(|line| {
            let (id, fields) = line.split_once('=')?;
            let (_, tail) = fields.strip_prefix("IFCGROUP('")?.split_once("',")?;
            matches!(tail, "$,'plumbing',$,$);" | "$,'plumbing/bends',$,$);").then_some(id)
        })
        .collect();
    assert_eq!(scene_groups.len(), 2);

    wire.lines()
        .filter(|line| {
            [
                "=IFCFLOWMETER(",
                "=IFCPIPESEGMENT(",
                "=IFCPROPERTYSET(",
                "=IFCPROPERTYENUMERATEDVALUE(",
                "=IFCPROPERTYENUMERATION(",
                "=IFCPROPERTYSINGLEVALUE(",
                "=IFCDERIVEDUNIT",
                "=IFCMEASUREWITHUNIT(",
                "=IFCCONVERSIONBASEDUNIT(",
                "=IFCDISTRIBUTIONPORT(",
                "=IFCDISTRIBUTIONSYSTEM(",
                "=IFCRELDEFINESBYTYPE(",
                "=IFCRELNESTS(",
                "=IFCRELASSIGNSTOGROUP(",
                "=IFCRELCONNECTSPORTS(",
                "=IFCRELREFERENCEDINSPATIALSTRUCTURE(",
            ]
            .iter()
            .any(|prefix| line.contains(prefix))
        })
        .map(|line| {
            // Retain these IFC rows, their STEP IDs and every reference. Only the
            // allocated GlobalId of a source Pset or scene-path group link varies.
            let mut generated = false;
            if let Some((_, record)) = line.split_once('=') {
                if let Some((_, tail)) = record
                    .strip_prefix("IFCPROPERTYSET('")
                    .and_then(|fields| fields.split_once("',"))
                {
                    generated = [
                        "$,'ScultaSourceIdentity',$,(",
                        "$,'ScultaSourceAppearance',$,(",
                        "$,'ScultaSourceGeometry',$,(",
                    ]
                    .iter()
                    .any(|prefix| tail.starts_with(prefix));
                } else if record.starts_with("IFCRELASSIGNSTOGROUP('") {
                    generated = line
                        .strip_suffix(");")
                        .and_then(|row| row.rsplit_once(','))
                        .is_some_and(|(_, group)| scene_groups.contains(&group));
                }
            }
            if generated {
                let (head, args) = line.split_once("('").unwrap();
                let (guid, rest) = args.split_once("',").unwrap();
                assert_eq!(guid.len(), 22);
                assert!(matches!(guid.as_bytes()[0], b'0'..=b'3'));
                assert!(guid
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$')));
                Cow::Owned(format!("{head}('<generated IFC GlobalId>',{rest}"))
            } else {
                Cow::Borrowed(line)
            }
        })
        .collect()
}

#[test]
fn flow_meter_type_map_changes_only_the_requested_type_field() {
    let mut data = flow_meter_mapping_model();
    let first = export(data.clone(), SCRIPT).expect("shared water meter Body map");
    let (row, maps) = duct_type_wire_for(&first, "IFCFLOWMETERTYPE");
    let map = maps.trim_matches(['(', ')']);
    assert!(map.starts_with('#'));
    assert_eq!(maps, format!("({map})"));
    assert!(row.ends_with(",'WM-STOCK-01',$,.WATERMETER.);"));
    assert_eq!(first.matches("=IFCREPRESENTATIONMAP(").count(), 1);
    assert_eq!(first.matches(&format!("=IFCMAPPEDITEM({map},")).count(), 2);

    let pset = step_id(authored_row(&first, "IFCPROPERTYSET", &gid(61)));
    assert_eq!(row.split(',').nth(5).unwrap(), format!("({pset})"));
    assert!(first.contains("IFCLABEL('INFERENTIAL')"));
    assert!(first.contains("IFCVOLUMETRICFLOWRATEMEASURE(4.125)"));
    assert!(first.contains("IFCTIMEMEASURE(3600.0)"));
    assert!(first.contains(".VOLUMETRICFLOWRATEUNIT."));
    assert_eq!(first.matches("=IFCDISTRIBUTIONPORT(").count(), 6);
    assert_eq!(first.matches("=IFCRELCONNECTSPORTS(").count(), 2);

    data["types"][0][FIELD] = json!(SECOND);
    data["types"][0]["ifc_class"] = json!("IfcFlOwMeTeRtYpE");
    let second = export(data.clone(), SCRIPT).expect("other member uses the same map");
    assert_eq!(duct_type_wire_for(&second, "IFCFLOWMETERTYPE"), (row, maps));
    assert_eq!(meter_graph(&second), meter_graph(&first));
    for null in [true, false] {
        if null {
            data["types"][0][FIELD] = Value::Null;
        } else {
            data["types"][0].as_object_mut().unwrap().remove(FIELD);
        }
        let unchanged = export(data.clone(), SCRIPT).expect("meter data without a type map");
        let (old_row, old_map) = duct_type_wire_for(&unchanged, "IFCFLOWMETERTYPE");
        assert_eq!(old_map, "$");
        assert_eq!(row.replacen(&format!(",{maps},"), ",$,", 1), old_row);
        assert_eq!(geometry(&unchanged), geometry(&first));
        assert_eq!(meter_graph(&unchanged), meter_graph(&first));
    }
}

#[test]
fn flow_meter_map_does_not_merge_equal_maps_or_select_unassigned_stock() {
    let distinct_script = format!(
        "{SCRIPT}other_stock=box(56,15,12,z0=0)\ninst(other_stock,at=[(70,30,16)],rot=(0,0,90),name=\"other_meter\",group=\"plumbing/bends\")"
    );
    let mut distinct = flow_meter_mapping_model();
    distinct["objects"][1]["select"]["name"] = json!("other_meter");
    let why = export(distinct.clone(), &distinct_script).unwrap_err();
    assert!(
        why.contains(FIELD) && why.contains("same native Body map"),
        "{why}"
    );
    distinct["types"][0][FIELD] = Value::Null;
    let retained = export(distinct, &distinct_script).expect("separate maps are retained");
    assert_eq!(duct_type_wire_for(&retained, "IFCFLOWMETERTYPE").1, "$");
    assert_eq!(retained.matches("=IFCREPRESENTATIONMAP(").count(), 3);

    let mut wrong = flow_meter_mapping_model();
    wrong["types"][0][FIELD] = json!(STOCK);
    let why = export(wrong, SCRIPT).unwrap_err();
    assert!(
        why.contains(FIELD) && why.contains("authored member"),
        "{why}"
    );
}

#[test]
fn flow_meter_map_preserves_type_enum_ownership() {
    let mut data = flow_meter_mapping_model();
    data["objects"][0]["predefined_type"] = json!("WATERMETER");
    let why = export(data, SCRIPT).unwrap_err();
    assert!(
        why.contains("7.5.3.41.D") && why.contains("must omit its occurrence predefined_type"),
        "{why}"
    );
}

const HX_ENUMS: [&str; 5] = [
    "PLATE",
    "SHELLANDTUBE",
    "TURNOUTHEATING",
    "USERDEFINED",
    "NOTDEFINED",
];

fn unbind_heat_exchanger_type(data: &mut Value) {
    let type_row = data["types"][0].as_object_mut().unwrap();
    for field in [FIELD, "occurrence_ids", "relationship_id"] {
        type_row.remove(field);
    }
}

fn exchanger_type_link(id: &str, target: &str, members: &[&str]) -> Value {
    let endpoints: Vec<_> = members.iter().map(|member| json!({"ref":member})).collect();
    json!({"entity":"IfcRelDefinesByType","fields":{
        "GlobalId":id,"RelatedObjects":endpoints,"RelatingType":{"ref":target}
    }})
}

fn exchanger_raw_type(class: &str, value: &str) -> Value {
    json!({"key":"authored-exchanger-type","entity":class,"fields":{
        "GlobalId":TYPE,"Name":"Authored exchanger stock type",
        "Tag":"HX-STOCK-01","PredefinedType":value
    }})
}

fn heat_exchanger_mixed(raw_type: bool, class: &str, value: &str) -> Value {
    let mut data = heat_exchanger_model();
    unbind_heat_exchanger_type(&mut data);
    if raw_type {
        data["types"] = json!([]);
        data["ifc_records"] = json!([
            exchanger_raw_type(class, value),
            exchanger_type_link(TYPING, "authored-exchanger-type", &[FIRST, SECOND])
        ]);
    } else {
        data["types"][0]["ifc_class"] = json!(class);
        data["types"][0]["predefined_type"] = json!(value);
        data["ifc_records"] = json!([exchanger_type_link(TYPING, TYPE, &[FIRST, SECOND])]);
    }
    data
}

#[test]
fn heat_exchanger_type_uses_only_authored_notdefined_and_retains_mapped_network() {
    let mut data = heat_exchanger_model();
    let plate = export(data.clone(), SCRIPT).expect("authored PLATE type");
    data["types"][0]["predefined_type"] = json!("NOTDEFINED");
    data["objects"][0]["predefined_type"] = Value::Null;
    let explicit = export(data.clone(), SCRIPT).expect("authored NOTDEFINED type");
    assert_eq!(
        duct_type_wire_for(&plate, "IFCHEATEXCHANGERTYPE")
            .0
            .replacen(",.PLATE.);", ",.NOTDEFINED.);", 1),
        duct_type_wire_for(&explicit, "IFCHEATEXCHANGERTYPE").0
    );
    assert_eq!(geometry(&plate), geometry(&explicit));
    assert_eq!(
        duct_graph_for(&plate, "IFCHEATEXCHANGER", "IFCHEATEXCHANGERTYPE"),
        duct_graph_for(&explicit, "IFCHEATEXCHANGER", "IFCHEATEXCHANGERTYPE")
    );
    assert_eq!(
        authored_row(&plate, "IFCRELREFERENCEDINSPATIALSTRUCTURE", &gid(43)),
        authored_row(&explicit, "IFCRELREFERENCEDINSPATIALSTRUCTURE", &gid(43))
    );
    for assigned in [true, false] {
        let mut base = data.clone();
        if !assigned {
            unbind_heat_exchanger_type(&mut base);
        }
        for explicit_null in [false, true] {
            let mut probe = base.clone();
            probe["types"][0]
                .as_object_mut()
                .unwrap()
                .remove("predefined_type");
            if explicit_null {
                probe["types"][0]["predefined_type"] = Value::Null;
            }
            let why = export(probe, SCRIPT).unwrap_err();
            assert!(
                why.contains("types[0].predefined_type")
                    && why.contains("required for IfcHeatExchangerType"),
                "{why}"
            );
        }
    }
}

#[test]
fn heat_exchanger_retains_the_five_released_labels_in_their_separate_scopes() {
    let mut base = heat_exchanger_model();
    unbind_heat_exchanger_type(&mut base);
    let unclassified = export(base.clone(), SCRIPT).unwrap();
    assert!(authored_row(&unclassified, "IFCHEATEXCHANGER", FIRST).ends_with(",$,$);"));
    for label in HX_ENUMS {
        let mut data = base.clone();
        data["objects"][0]["predefined_type"] = json!(label);
        data["types"][0]["predefined_type"] = json!(label);
        if label == "USERDEFINED" {
            data["objects"][0]["object_type"] = json!("Authored occurrence label");
            data["types"][0]["element_type"] = json!("Authored type label");
        }
        let wire = export(data, SCRIPT).unwrap();
        let occ = authored_row(&wire, "IFCHEATEXCHANGER", FIRST);
        let typ = authored_row(&wire, "IFCHEATEXCHANGERTYPE", TYPE);
        assert!(occ.ends_with(&format!(",.{label}.);")));
        assert!(typ.ends_with(&format!(",.{label}.);")));
        if label == "USERDEFINED" {
            assert!(
                occ.contains("'Authored occurrence label'")
                    && !occ.contains("'Authored type label'")
            );
            assert!(
                typ.contains("'Authored type label'")
                    && !typ.contains("'Authored occurrence label'")
            );
        }
        assert!(!wire.contains("=IFCRELDEFINESBYTYPE("));
        assert_eq!(geometry(&unclassified), geometry(&wire));
    }
    for (field, value, wanted) in [
        ("objects", "USERDEFINED", "ObjectType"),
        ("types", "USERDEFINED", "element_type"),
        ("objects", "WATER", "PredefinedType"),
        ("types", "WATER", "predefined_type"),
    ] {
        let mut data = base.clone();
        data[field][0]["predefined_type"] = json!(value);
        let why = export(data, SCRIPT).unwrap_err();
        assert!(why.contains(wanted), "{why}");
    }
}

#[test]
fn heat_exchanger_rejects_duplicate_classification_on_native_and_mixed_assignments() {
    for (type_value, occurrence_value) in [
        ("PLATE", "PLATE"),
        ("PLATE", "SHELLANDTUBE"),
        ("NOTDEFINED", "SHELLANDTUBE"),
    ] {
        let mut direct = heat_exchanger_model();
        direct["types"][0]["predefined_type"] = json!(type_value);
        for mut data in [
            direct,
            heat_exchanger_mixed(false, "IfcHeatExchangerType", type_value),
            heat_exchanger_mixed(true, "IfcHeatExchangerType", type_value),
        ] {
            data["objects"][0]["predefined_type"] = json!(occurrence_value);
            let why = export(data, SCRIPT).unwrap_err();
            assert!(
                why.contains("7.5.3.43.D")
                    && why.contains("must omit its occurrence predefined_type"),
                "{why}"
            );
        }
    }
}

#[test]
fn heat_exchanger_accepts_matching_mixed_type_and_refuses_wrong_type_and_second_link() {
    for raw_type in [false, true] {
        let valid = export(
            heat_exchanger_mixed(raw_type, "IfcHeatExchangerType", "PLATE"),
            SCRIPT,
        )
        .expect("matching mixed type");
        let (typ, field) = duct_type_wire_for(&valid, "IFCHEATEXCHANGERTYPE");
        assert!(typ.ends_with(",'HX-STOCK-01',$,.PLATE.);"));
        assert_eq!(field, "$");
        duct_graph_for(&valid, "IFCHEATEXCHANGER", "IFCHEATEXCHANGERTYPE");
        let why = export(
            heat_exchanger_mixed(raw_type, "IfcBoilerType", "WATER"),
            SCRIPT,
        )
        .unwrap_err();
        assert!(
            why.contains("fields.RelatingType") && why.contains("expected IfcHeatExchangerType"),
            "{why}"
        );
    }

    let mut direct_wrong = heat_exchanger_model();
    direct_wrong["types"][0]
        .as_object_mut()
        .unwrap()
        .remove(FIELD);
    direct_wrong["types"][0]["ifc_class"] = json!("IfcBoilerType");
    direct_wrong["types"][0]["predefined_type"] = json!("WATER");
    let why = export(direct_wrong, SCRIPT).unwrap_err();
    assert!(why.contains("expected IfcBoiler"), "{why}");

    let mut duplicate = heat_exchanger_model();
    duplicate["ifc_records"] = json!([exchanger_type_link(&gid(64), TYPE, &[FIRST])]);
    let why = export(duplicate, SCRIPT).unwrap_err();
    assert!(
        why.contains("already has a type") && why.contains("IsTypedBy"),
        "{why}"
    );
}

#[test]
fn heat_exchanger_preserves_plain_authored_records_and_catalog_contract() {
    let raw = json!({"ifc_records":[
        {"entity":"IfcHeatExchanger","key":"pair","fields":{"GlobalId":FIRST,"Name":"Typed exchanger"}},
        {"entity":"IfcHeatExchanger","fields":{"GlobalId":SECOND,"PredefinedType":"TURNOUTHEATING"}},
        exchanger_raw_type("IfcHeatExchangerType", "PLATE"),
        exchanger_type_link(TYPING, "authored-exchanger-type", &["pair"])
    ]});
    let wire = export(raw, "units(\"mm\")").unwrap();
    assert!(authored_row(&wire, "IFCHEATEXCHANGER", FIRST).ends_with(",$,$);"));
    assert!(authored_row(&wire, "IFCHEATEXCHANGER", SECOND).ends_with(",.TURNOUTHEATING.);"));
    assert!(authored_row(&wire, "IFCHEATEXCHANGERTYPE", TYPE).ends_with(",.PLATE.);"));
    assert_eq!(wire.matches("=IFCRELDEFINESBYTYPE(").count(), 1);

    let schema: Value = serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let catalog: Value =
        serde_json::from_str(include_str!("../schema/wide-occurrences-v1.json")).unwrap();
    assert_eq!(
        schema["$defs"]["heatExchangerTypeLabel"]["enum"],
        json!(HX_ENUMS)
    );
    assert_eq!(
        catalog["occurrences"]["IfcHeatExchanger"]["predefined_type"],
        json!({"enum":HX_ENUMS,"required":false})
    );
    assert_eq!(
        catalog["types"]["IfcHeatExchangerType"]["predefined_type"],
        json!({"enum":HX_ENUMS,"requiredInIfc":true,"requiredInModelData":true})
    );
    assert_eq!(
        catalog["types"]["IfcHeatExchangerType"]["occurrence"],
        "IfcHeatExchanger"
    );
    assert!(schema["$defs"]["typeAssignment"]["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| {
            row["then"]["required"] == json!(["predefined_type"])
                && row["then"]["properties"]["predefined_type"]["$ref"]
                    == "#/$defs/heatExchangerTypeLabel"
        }));
}

fn filter_model() -> Value {
    let mut data = heat_exchanger_model();
    for i in [0, 1] {
        data["objects"][i]["ifc_class"] = json!("IfcFilter");
    }
    let ty = data["types"][0].as_object_mut().unwrap();
    ty.remove(FIELD);
    ty.insert("ifc_class".into(), json!("IfcFilterType"));
    ty.insert("predefined_type".into(), json!("WATERFILTER"));
    data
}

fn filter_mixed(raw: bool, class: &str, value: &str) -> Value {
    let mut data = filter_model();
    unbind_heat_exchanger_type(&mut data);
    let rel = exchanger_type_link(TYPING, TYPE, &[FIRST, SECOND]);
    if raw {
        data["types"] = json!([]);
        data["ifc_records"] = json!([exchanger_raw_type(class, value), rel]);
    } else {
        data["types"][0]["ifc_class"] = json!(class);
        data["types"][0]["predefined_type"] = json!(value);
        data["ifc_records"] = json!([rel]);
    }
    data
}

#[test]
fn filter_type_needs_an_authored_enum_and_explicit_notdefined_preserves_the_network() {
    let base = filter_model();
    let water = export(base.clone(), SCRIPT).unwrap();
    let mut data = base.clone();
    data["objects"][0]["predefined_type"] = Value::Null;
    data["types"][0]["predefined_type"] = json!("NOTDEFINED");
    let explicit = export(data, SCRIPT).unwrap();
    assert_eq!(
        duct_type_wire_for(&water, "IFCFILTERTYPE").0.replacen(
            ",.WATERFILTER.);",
            ",.NOTDEFINED.);",
            1
        ),
        duct_type_wire_for(&explicit, "IFCFILTERTYPE").0
    );
    assert_eq!(geometry(&water), geometry(&explicit));
    assert_eq!(
        duct_graph_for(&water, "IFCFILTER", "IFCFILTERTYPE"),
        duct_graph_for(&explicit, "IFCFILTER", "IFCFILTERTYPE")
    );
    for assigned in [true, false] {
        for null in [true, false] {
            let mut probe = base.clone();
            if !assigned {
                unbind_heat_exchanger_type(&mut probe);
            }
            probe["types"][0]
                .as_object_mut()
                .unwrap()
                .remove("predefined_type");
            if null {
                probe["types"][0]["predefined_type"] = Value::Null;
            }
            let err = export(probe, SCRIPT).unwrap_err();
            assert!(
                err.contains("types[0].predefined_type")
                    && err.contains("required for IfcFilterType"),
                "{err}"
            );
        }
    }
}

#[test]
fn filter_preserves_all_released_enum_values_in_their_authored_slots() {
    let labels = [
        "AIRPARTICLEFILTER",
        "COMPRESSEDAIRFILTER",
        "ODORFILTER",
        "OILFILTER",
        "STRAINER",
        "WATERFILTER",
        "USERDEFINED",
        "NOTDEFINED",
    ];
    let mut base = filter_model();
    unbind_heat_exchanger_type(&mut base);
    let omitted = export(base.clone(), SCRIPT).unwrap();
    base["objects"][0]["predefined_type"] = Value::Null;
    let null = export(base.clone(), SCRIPT).unwrap();
    assert_eq!(
        authored_row(&omitted, "IFCFILTER", FIRST),
        authored_row(&null, "IFCFILTER", FIRST)
    );
    assert!(authored_row(&null, "IFCFILTER", FIRST).ends_with(",$,$);"));
    for value in labels {
        let mut data = base.clone();
        data["objects"][0]["predefined_type"] = json!(value);
        data["types"][0]["predefined_type"] = json!(value);
        if value == "USERDEFINED" {
            data["objects"][0]["object_type"] = json!("Authored occurrence label");
            data["types"][0]["element_type"] = json!("Authored type label");
        }
        let wire = export(data, SCRIPT).unwrap();
        let occ = authored_row(&wire, "IFCFILTER", FIRST);
        let ty = authored_row(&wire, "IFCFILTERTYPE", TYPE);
        assert!(occ.ends_with(&format!(",.{value}.);")) && ty.ends_with(&format!(",.{value}.);")));
        if value == "USERDEFINED" {
            assert!(occ.contains("'Authored occurrence label'"));
            assert!(ty.contains("'Authored type label'"));
        }
        assert!(!wire.contains("=IFCRELDEFINESBYTYPE("));
        assert_eq!(geometry(&wire), geometry(&omitted));
    }
    for (row, value, token) in [
        ("objects", "USERDEFINED", "ObjectType"),
        ("types", "USERDEFINED", "element_type"),
        ("objects", "WATER", "PredefinedType"),
        ("types", "WATER", "predefined_type"),
    ] {
        let mut data = base.clone();
        data[row][0]["predefined_type"] = json!(value);
        let err = export(data, SCRIPT).unwrap_err();
        assert!(err.contains(token), "{err}");
    }
    let schema: Value = serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    assert_eq!(schema["$defs"]["filterTypeLabel"]["enum"], json!(labels));
    let catalog: Value =
        serde_json::from_str(include_str!("../schema/wide-occurrences-v1.json")).unwrap();
    assert_eq!(
        catalog["occurrences"]["IfcFilter"]["predefined_type"],
        json!({"enum": labels, "required": false})
    );
    assert_eq!(
        catalog["types"]["IfcFilterType"]["predefined_type"],
        json!({"enum": labels, "requiredInIfc": true, "requiredInModelData": true})
    );
}

#[test]
fn filter_ownership_is_enforced_for_native_and_mixed_type_assignments() {
    for (ty, occurrence) in [
        ("WATERFILTER", "WATERFILTER"),
        ("WATERFILTER", "STRAINER"),
        ("NOTDEFINED", "STRAINER"),
    ] {
        let mut native = filter_model();
        native["types"][0]["predefined_type"] = json!(ty);
        for mut data in [
            native,
            filter_mixed(false, "IfcFilterType", ty),
            filter_mixed(true, "IfcFilterType", ty),
        ] {
            data["objects"][0]["predefined_type"] = json!(occurrence);
            let err = export(data, SCRIPT).unwrap_err();
            assert!(
                err.contains("7.5.3.39.D")
                    && err.contains("must omit its occurrence predefined_type"),
                "{err}"
            );
        }
    }
    let native = export(filter_model(), SCRIPT).unwrap();
    for raw in [false, true] {
        let wire = export(filter_mixed(raw, "IfcFilterType", "WATERFILTER"), SCRIPT).unwrap();
        assert_eq!(duct_type_wire_for(&wire, "IFCFILTERTYPE").1, "$");
        assert_eq!(geometry(&wire), geometry(&native));
        duct_graph_for(&wire, "IFCFILTER", "IFCFILTERTYPE");
        let err = export(filter_mixed(raw, "IfcBoilerType", "WATER"), SCRIPT).unwrap_err();
        assert!(
            err.contains("fields.RelatingType") && err.contains("expected IfcFilterType"),
            "{err}"
        );
    }
    let mut duplicate = filter_model();
    duplicate["ifc_records"] = json!([exchanger_type_link(&gid(64), TYPE, &[FIRST])]);
    let err = export(duplicate, SCRIPT).unwrap_err();
    assert!(
        err.contains("already has a type") && err.contains("IsTypedBy"),
        "{err}"
    );
}
