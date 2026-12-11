use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};

const SITE_AND_SYSTEM: &str = include_str!("fixtures/whole_semantics/site-and-system.sculta");

fn export(script: &str) -> Result<String, String> {
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, script).map_err(|error| error.to_string())?;
    let data = parse_model_data(script).map_err(|error| error.to_string())?;
    let bytes = export_scene_ifc_with_data(&scene, &data, "site-and-system.ifc")
        .map_err(|error| error.to_string())?;
    String::from_utf8(bytes).map_err(|error| error.to_string())
}

#[test]
fn standard_export_preserves_authored_georeferencing_quantities_types_and_system_links() {
    let text = export(SITE_AND_SYSTEM).expect("export the authored site-and-system fixture");
    for token in [
        "=IFCFAN(",
        "=IFCDUCTSEGMENT(",
        "=IFCWALLTYPE(",
        "=IFCRELDEFINESBYTYPE(",
        "=IFCCLASSIFICATIONREFERENCE(",
        "=IFCRELASSOCIATESCLASSIFICATION(",
        "=IFCELEMENTQUANTITY(",
        "=IFCQUANTITYLENGTH('Width',$,$,0.1524,$);",
        "=IFCQUANTITYCOUNT('FastenerCount',$,$,7,$);",
        "=IFCQUANTITYNUMBER('PressureRatio',$,$,0.85,$);",
        "=IFCPROJECTEDCRS('EPSG:2154'",
        ",550000.0,6820000.0,110.0,0.8,0.6,1.0);",
        "=IFCDISTRIBUTIONSYSTEM(",
        "=IFCRELREFERENCEDINSPATIALSTRUCTURE(",
        "=IFCRELCONNECTSPORTS(",
    ] {
        assert!(text.contains(token), "missing {token}");
    }
    assert_eq!(text.matches("=IFCDISTRIBUTIONPORT(").count(), 2);
    assert!(!text.contains("=IFCRELSERVICESBUILDINGS("));
    assert!(!text.contains("=IFCBUILDING("));
    assert!(!text.contains("=IFCBUILDINGSTOREY("));
}

#[test]
fn seeded_quantities_and_projected_coordinates_preserve_units() {
    // Both source units and authored values vary; expected factors are
    // independently fixed from the unit definitions, not the exporter.
    let mut random = 0x159c_4be2_5128_ad73_u64;
    for (unit, metres) in [
        ("m", 1.0_f64),
        ("mm", 0.001),
        ("ft", 0.3048),
        ("in", 0.0254),
    ] {
        for _ in 0..4 {
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            let volume = (random % 4000 + 1) as f64 / 8.0;
            let eastings = (random % 300_000 + 20_000) as f64 / 8.0;
            let input = SITE_AND_SYSTEM
                .replacen("units(\"ft\")", &format!("units(\"{unit}\")"), 1)
                .replacen("\"value\":36", &format!("\"value\":{volume}"), 1)
                .replacen(
                    "\"eastings\":550000",
                    &format!("\"eastings\":{eastings}"),
                    1,
                )
                .replacen("\"scale\":0.3048", &format!("\"scale\":{metres}"), 1);
            let text = export(&input).expect("export the seeded quantity fixture");
            let quantity = text
                .lines()
                .find_map(|line| line.split_once("=IFCQUANTITYVOLUME('NetVolume',$,$,"))
                .expect("find the seeded IFCQUANTITYVOLUME record")
                .1;
            let actual_volume: f64 = quantity
                .split(',')
                .next()
                .expect("find the IFC quantity value")
                .parse()
                .expect("parse the IFC volume value");
            assert!((actual_volume - volume * metres.powi(3)).abs() < 1e-10);
            let coordinates = text
                .lines()
                .find_map(|line| line.split_once("=IFCMAPCONVERSION("))
                .expect("find the IFCMAPCONVERSION record")
                .1;
            let values = coordinates
                .trim_end_matches(");")
                .split(',')
                .collect::<Vec<_>>();
            let actual_eastings: f64 = values[2]
                .parse()
                .expect("parse the map conversion eastings");
            let scale: f64 = values[7].parse().expect("parse the map conversion scale");
            assert_eq!(actual_eastings, eastings);
            let scene_basis = if matches!(unit, "ft" | "in") {
                metres
            } else {
                1.0
            };
            assert!((scale * scene_basis - metres).abs() < 1e-14);
        }
    }
}

#[test]
fn fractional_count_cannot_masquerade_as_ifc_integer() {
    let input = SITE_AND_SYSTEM.replacen("\"value\":7}", "\"value\":7.5}", 1);
    let error = export(&input).unwrap_err();
    assert!(error.contains("FastenerCount"), "{error}");
    assert!(error.contains("integer"), "{error}");
}

#[test]
fn omitted_distribution_system_name_stays_omitted() {
    let input = SITE_AND_SYSTEM.replacen(",\"name\":\"Supply air\"", "", 1);
    let text = export(&input).expect("export the system without an authored name");
    assert!(
        text.contains("=IFCDISTRIBUTIONSYSTEM('0000000000000000000200',$,$,$,$,$,.VENTILATION.);"),
        "{text}"
    );
}

#[test]
fn one_port_cannot_connect_to_two_targets() {
    let input = SITE_AND_SYSTEM.replacen(
        "\"related_port_id\":\"0000000000000000000060\"}]",
        "\"related_port_id\":\"0000000000000000000060\"},{\"relating_port_id\":\"0000000000000000000050\",\"related_port_id\":\"0000000000000000000061\"}]",
        1,
    ).replacen(
        "\"port_flow_direction\":\"SINK\"}\n#   ],",
        "\"port_flow_direction\":\"SINK\"},{\"id\":\"0000000000000000000061\",\"ifc_class\":\"IfcDistributionPort\",\"name\":\"Branch inlet\"}\n#   ],",
        1,
    );
    let error = export(&input).unwrap_err();
    assert!(error.contains("ConnectedTo"), "{error}");
}
