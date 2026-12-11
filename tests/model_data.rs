use sculta_core::Scene;
use sculta_ifc::model_data::{
    model_data_schema, parse_model_data, ModelData, Occurrence, OccurrenceKind, RelationshipKind,
    ANNOTATION_BEGIN, ANNOTATION_END,
};
use sculta_lang::{eval_script, Dialect};
use serde_json::{json, Value};

const MODEL: &str = include_str!("fixtures/whole_model_data/model.sculta");
const PART: &str = "0000000000000000000001";
const INSTANCE: &str = "0000000000000000000002";

fn embedded(json: &Value) -> String {
    format!("{ANNOTATION_BEGIN}\n# {json}\n{ANNOTATION_END}\n")
}

fn read(value: Value) -> ModelData {
    parse_model_data(&embedded(&value)).expect("successful fixture result")
}

fn no(value: Value, expected: &str) {
    let found = parse_model_data(&embedded(&value)).expect_err("reject invalid fixture");
    assert!(
        found.to_string().contains(expected),
        "expected {expected:?}; got {found}"
    );
}

#[test]
fn no_block_does_not_invent_metadata() {
    let data = parse_model_data("plate = box(1, 2, 3) # ordinary comment\n")
        .expect("successful fixture result");
    assert!(data.project.is_none());
    assert!(data.true_north.is_none());
    assert!(data.objects.is_empty());
    assert!(data.relationships.is_empty());
    assert!(data.authored_ids().is_empty());
    assert!(read(json!({})).authored_ids().is_empty());
}

#[test]
fn real_pipe_lexer_preserves_geometry_and_every_inventory_slot() {
    let data = parse_model_data(MODEL).expect("successful fixture result");
    assert_eq!(
        data.project
            .as_ref()
            .expect("successful fixture result")
            .name
            .as_deref(),
        Some("Author's project, étage β")
    );
    assert_eq!(data.true_north, Some([1.0, 2.0]));
    assert_eq!(
        data.authored_ids(),
        [
            "0000000000000000000004",
            PART,
            INSTANCE,
            "0000000000000000000003"
        ]
    );

    let mut scene = Scene::new();
    let mut no_block = Scene::new();
    eval_script(&mut scene, Dialect::Pipe, MODEL).expect("successful fixture result");
    eval_script(
        &mut no_block,
        Dialect::Pipe,
        MODEL
            .split_once(ANNOTATION_BEGIN)
            .expect("successful fixture result")
            .0,
    )
    .expect("successful fixture result");

    let part_count = scene.part_names().len();
    let nodes: Vec<_> = scene.placed_nodes().collect();
    let plain: Vec<_> = no_block.placed_nodes().collect();
    assert_eq!(part_count, 2);
    assert_eq!(scene.total_instance_count(), 3);
    assert_eq!(nodes.len(), plain.len());
    for (a, b) in nodes.iter().zip(&plain) {
        assert_eq!((a.name, a.group, a.trs), (b.name, b.group, b.trs));
        assert_eq!(a.world_mesh().verts, b.world_mesh().verts);
    }

    let inventory: Vec<_> = nodes
        .iter()
        .enumerate()
        .map(|(index, node)| Occurrence {
            kind: if index < part_count {
                OccurrenceKind::Part
            } else {
                OccurrenceKind::Instance
            },
            name: node.name,
            group: node.group,
        })
        .collect();
    assert_eq!(inventory.iter().filter(|o| o.name == "pin_0").count(), 3);

    let matched = data
        .match_objects(&inventory)
        .expect("successful fixture result");
    assert_eq!(matched.len(), 5);
    assert_eq!(matched.iter().flatten().count(), 2);
    let at = |id| {
        matched
            .iter()
            .position(|entry| entry.and_then(|m| m.id.as_deref()) == Some(id))
            .expect("successful fixture result")
    };
    assert_eq!(inventory[at(PART)].kind, OccurrenceKind::Part);
    assert_eq!(inventory[at(INSTANCE)].kind, OccurrenceKind::Instance);
    assert_eq!(nodes[at(INSTANCE)].trs.translation, [7.0, 0.0, 0.0]);
    assert!(matched[inventory
        .iter()
        .position(|o| o.name == "unselected")
        .expect("successful fixture result")]
    .is_none());
}

#[test]
fn duplicate_names_need_context_and_stale_selectors_fail() {
    let inventory = [
        Occurrence {
            kind: OccurrenceKind::Part,
            name: "same",
            group: None,
        },
        Occurrence {
            kind: OccurrenceKind::Instance,
            name: "same",
            group: Some("left"),
        },
        Occurrence {
            kind: OccurrenceKind::Instance,
            name: "same",
            group: Some("right"),
        },
    ];
    let check = |selector, expect: &str| {
        let data = read(json!({"objects":[{"select":selector}]}));
        assert!(data
            .match_objects(&inventory)
            .expect_err("reject invalid fixture")
            .to_string()
            .contains(expect));
    };
    check(json!({"kind":"instance","name":"same"}), "ambiguous");
    check(json!({"kind":"part","name":"renamed"}), "matches no");
    check(
        json!({"kind":"instance","name":"same","group":"Left"}),
        "matches no",
    );
    check(
        json!({"kind":"instance","name":"same","group":"left","ordinal":1}),
        "matches no",
    );

    let group =
        read(json!({"objects":[{"select":{"kind":"instance","name":"same","group":"right"}}]}));
    let matches = group
        .match_objects(&inventory)
        .expect("successful fixture result");
    assert!(matches[0].is_none() && matches[1].is_none() && matches[2].is_some());

    let duplicate = read(json!({"objects":[
        {"select":{"kind":"instance","name":"same","group":"right"}},
        {"select":{"kind":"instance","name":"same","ordinal":1}}
    ]}));
    assert!(duplicate
        .match_objects(&inventory)
        .expect_err("reject invalid fixture")
        .to_string()
        .contains("more than once"));
}

#[test]
fn markers_are_sculta_line_comments_not_string_content() {
    let script =
        "thing = box(1, 3, 5) | mat(\"begin\n# sculta-ifc:begin v99\n# sculta-ifc:end\nend\")\n";
    assert!(parse_model_data(script)
        .expect("successful fixture result")
        .objects
        .is_empty());
    eval_script(&mut Scene::new(), Dialect::Pipe, script).expect("successful fixture result");
    let annotated = format!(
        "{}\t{ANNOTATION_BEGIN}\r\n  \t# {{}}\r\n \t{ANNOTATION_END}\r\n",
        script
    );
    parse_model_data(&annotated).expect("successful fixture result");
    eval_script(&mut Scene::new(), Dialect::Pipe, &annotated).expect("successful fixture result");
    assert!(
        parse_model_data("piece = box(1, 1, 1) # sculta-ifc:begin v99\n# ordinary")
            .expect("successful fixture result")
            .objects
            .is_empty()
    );
}

#[test]
fn malformed_block_reports_source_line_and_does_not_fall_back() {
    let tests = [
        ("# sculta-ifc:begin v2\n", 1, "unknown"),
        ("\n# sculta-ifc:end\n", 2, "unexpected"),
        ("\n# sculta-ifc:begin v1\n# {}\n", 2, "missing"),
        (
            "# sculta-ifc:begin v1\n{}\n# sculta-ifc:end",
            2,
            "must start",
        ),
        (
            "# sculta-ifc:begin v1\n# {broken}\n# sculta-ifc:end",
            2,
            "invalid annotation JSON",
        ),
        (
            "# sculta-ifc:begin v1\n# {}\n# sculta-ifc:end\n# sculta-ifc:begin v1",
            4,
            "only one",
        ),
        (
            "# sculta-ifc:begin v1\n# {\"foo\":null}\n# sculta-ifc:end",
            2,
            "unknown field",
        ),
        (
            "# sculta-ifc:begin v1\n# {\"objects\":[],\"objects\":[]}\n# sculta-ifc:end",
            2,
            "duplicate field",
        ),
    ];
    for (script, line, snippet) in tests {
        let error = parse_model_data(script).expect_err("reject invalid fixture");
        assert_eq!(error.line, Some(line), "{script}");
        assert!(error.to_string().contains(snippet), "{error}");
    }
}

#[test]
fn no_forced_ids_names_or_app_specific_zone_policy() {
    let value = json!({
        "objects":[{"id":PART,"ifc_class":"IfcSpace"},{"ifc_class":"IfcBuilding"}],
        "zones":[
          {"predefined_type":"THERMAL","space_ids":[PART]},
          {"id":null,"reference_id":null,"name":null,"predefined_type":"THERMAL","space_ids":[PART]}
        ],
        "relationships":[{"kind":"groups","relating_id":PART,"related_ids":[INSTANCE]}]
    });
    let mut valid = value.clone();
    valid["relationships"] = json!([]);
    let data = read(valid);
    assert_eq!(data.authored_ids(), [PART]);
    assert!(data
        .zones
        .iter()
        .all(|z| z.id.is_empty() && z.reference_id.is_empty() && z.name.is_empty()));
    assert!(data.objects.iter().all(|o| o.name.is_none()));
    no(value, "unknown identifier");
    no(json!({"objects":[{"id":PART}]}), "requires ifc_class");
    no(
        json!({"objects":[{"id":PART,"ifc_class":"IfcSpace"},{"id":PART,"ifc_class":"IfcWall"}]}),
        "duplicates GlobalId",
    );
    no(
        json!({"zones":[{"id":"","name":"A","predefined_type":"THERMAL","space_ids":[PART]}]}),
        "omit a technical GlobalId",
    );
}

#[test]
fn optional_source_units_physical_material_and_relationship_ids() {
    let data = read(json!({
        "project":{"id":PART},
        "objects":[{"select":{"kind":"part","name":"wall"},"id":INSTANCE,"ifc_class":"IfcWall"}],
        "relationships":[{"kind":"aggregates","relating_id":PART,"related_ids":[INSTANCE]}],
        "materials":[{"key":"membrane","name":"Author's membrane","thermal_conductivity_w_m_k":0.17}],
        "layer_assignments":[{
            "element_id":INSTANCE,
            "layers":[
              {"material_key":"membrane","kind":"SOLID","thickness":0},
              {"kind":"AIR_GAP","thickness":0.01}
            ]
        }],
        "element_thermal":[{"element_id":INSTANCE,"common":{"u_value_w_m2_k":0.5}}]
    }));
    assert_eq!(data.authored_ids(), [PART, INSTANCE]);
    assert_eq!(data.relationships[0].kind, RelationshipKind::Aggregates);
    assert!(data.relationships[0].id.is_none());
    assert_eq!(data.materials[0].thermal_conductivity_w_m_k, Some(0.17));
    let layer = &data.layer_assignments[0];
    assert!(layer.axis.is_none() && layer.sense.is_none() && layer.offset.is_none());
    assert_eq!(layer.layers[0].thickness, 0.0);
    assert!(layer.layers[1].material_key.is_none());
    let thermal = data.element_thermal[0]
        .common
        .as_ref()
        .expect("successful fixture result");
    assert!(thermal.pset_id.is_none());
    assert_eq!(thermal.u_value_w_m2_k, 0.5);
}

#[test]
fn material_real_measures_do_not_enforce_an_unwritten_ifc_sign_rule() {
    let source = read(json!({
        "objects":[{"id":PART,"ifc_class":"IfcWall"}],
        "materials":[{
            "key":"test","name":"Authored IFC test values","mass_density_kg_m3":0.0,
            "thermal_conductivity_w_m_k":-1.0,"specific_heat_capacity_j_kg_k":0.0
        }],
        "element_thermal":[{"element_id":PART,"common":{"u_value_w_m2_k":0.0}}]
    }));
    assert_eq!(source.materials[0].mass_density_kg_m3, Some(0.0));
    assert_eq!(source.materials[0].thermal_conductivity_w_m_k, Some(-1.0));
    assert_eq!(
        source.element_thermal[0]
            .common
            .as_ref()
            .expect("explicit U-value")
            .u_value_w_m2_k,
        0.0
    );
    no(
        json!({"objects":[{"id":PART,"ifc_class":"IfcWall"}],"quantities":[{
            "name":"Test","object_ids":[PART],"quantities":[{"name":"Panels","kind":"count","value":2.5}]
        }]}),
        "quantity 'Panels' requires an integer count",
    );
}

#[test]
fn future_sets_are_typed_and_authored_fields_do_not_disappear() {
    let port_a = "0000000000000000000003";
    let port_b = "0000000000000000000004";
    let relationship = "0000000000000000000005";
    let data = read(json!({
        "objects":[
          {"id":PART,"ifc_class":"IfcSpace"},
          {"id":INSTANCE,"ifc_class":"IfcWall"},
          {"id":port_a,"ifc_class":"IfcDistributionPort","port_flow_direction":"SOURCE"},
          {"id":port_b,"ifc_class":"IfcDistributionPort","port_flow_direction":"SINK"},
          {"ifc_class":"IfcSite","ref_latitude":[48,23,52,1],"ref_longitude":[0,-6,-2],"ref_elevation":-4.3}
        ],
        "relationships":[{"id":relationship,"kind":"nests","relating_id":INSTANCE,"related_ids":[port_a]}],
        "types":[{"ifc_class":"IfcWallType","name":"Wall type","predefined_type":"STANDARD","occurrence_ids":[INSTANCE]}],
        "classifications":[{"system":"Author classification","identification":"User-001","object_ids":[INSTANCE]}],
        "quantities":[{"name":"QTO","object_ids":[INSTANCE],"quantities":[{"name":"count","kind":"count","value":2}]}],
        "georeferencing":{"projected_crs":{"name":"EPSG:2154"},"map_conversion":{"eastings":123,"northings":456,"orthogonal_height":789,"scale":1.0}},
        "systems":[{"predefined_type":"HEATING","member_ids":[INSTANCE],"services":[{"spatial_id":PART}]}],
        "port_connections":[{"relating_port_id":port_a,"related_port_id":port_b}]
    }));
    assert_eq!(
        data.authored_ids(),
        [PART, INSTANCE, port_a, port_b, relationship]
    );
    assert_eq!(data.relationships[0].kind, RelationshipKind::Nests);
    assert_eq!(
        data.objects[4].ref_longitude.as_deref(),
        Some(&[0, -6, -2][..])
    );
    assert_eq!(data.systems[0].services[0].spatial_id, PART);
    assert!(data.systems[0].name.is_empty());
    assert_eq!(data.port_connections[0].relating_port_id, port_a);
    assert_eq!(data.classifications[0].identification, "User-001");
    assert_eq!(
        data.georeferencing
            .expect("successful fixture result")
            .map_conversion
            .eastings,
        123.0
    );
    no(json!({"true_north":[0,0]}), "nonzero");
    no(
        json!({"objects":[{"ifc_class":"IfcSite","ref_latitude":[48,-2,5]}]}),
        "consistent sign",
    );
    no(
        json!({"objects":[{"ifc_class":"IfcWindow","overall_height":0}]}),
        "positive",
    );
    no(
        json!({"objects":[{"ifc_class":"IfcWindow","user_defined_partitioning_type":"Special"}]}),
        "requires USERDEFINED",
    );
}

#[test]
fn public_schema_self_describes_only_opt_in_metadata() {
    let schema: Value =
        serde_json::from_str(model_data_schema()).expect("successful fixture result");
    assert_eq!(
        schema["$schema"],
        "https://json-schema.org/draft/2020-12/schema"
    );
    assert_eq!(schema["$id"], "urn:sculta:ifc:model-data:v1");
    assert_eq!(schema["x-sculta-ifc"]["ifc_schema"], "IFC4X3_ADD2");
    assert_eq!(schema["x-sculta-ifc"]["begin_marker"], ANNOTATION_BEGIN);
    assert_eq!(schema["x-sculta-ifc"]["end_marker"], ANNOTATION_END);
    assert_eq!(schema["x-sculta-ifc"]["inventory_filtered"], false);
    assert_eq!(schema["additionalProperties"], false);
    assert!(schema["required"].is_null());
    for field in [
        "objects",
        "relationships",
        "true_north",
        "materials",
        "material_assignments",
        "presentation_layers",
        "port_connections",
    ] {
        assert!(!schema["properties"][field].is_null(), "{field}");
    }
}
