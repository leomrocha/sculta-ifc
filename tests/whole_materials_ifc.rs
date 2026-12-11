use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};

const MODEL: &str = r#"
units("mm")
roof = box(4000, 3000, 105)
covering = box(1000, 1000, 1) | move(0, 0, 4000)
glazing = box(1000, 1200, 60) | move(2500, 0, 4000)
# sculta-ifc:begin v1
# {
#   "objects": [
#     {"select": {"kind": "part", "name": "roof"}, "id": "0000000000000000000041", "ifc_class": "IfcRoof"},
#     {"select": {"kind": "part", "name": "covering"}, "id": "0000000000000000000042", "ifc_class": "IfcCovering"},
#     {"select": {"kind": "part", "name": "glazing"}, "id": "0000000000000000000043", "ifc_class": "IfcWindow"}
#   ],
#   "materials": [{
#     "key": "board", "name": "Authored board",
#     "mass_density_kg_m3": 450.0, "thermal_conductivity_w_m_k": 0.175,
#     "specific_heat_capacity_j_kg_k": 1400.0
#   }],
#   "material_assignments": [{"element_id": "0000000000000000000042", "material_key": "board"}],
#   "layer_assignments": [{
#     "element_id": "0000000000000000000041", "name": "Author's roof buildup",
#     "layers": [
#       {"material_key": "board", "thickness": 40.0, "kind": "SOLID", "name": "Board"},
#       {"thickness": 50.0, "kind": "AIR_GAP", "name": "Air gap"},
#       {"thickness": 0.0, "name": "Membrane"},
#       {"thickness": 15.0, "kind": "VENTILATED", "name": "Vented gap"}
#     ]
#   }],
#   "element_thermal": [
#     {"element_id": "0000000000000000000041", "common": {"u_value_w_m2_k": 0.226}},
#     {"element_id": "0000000000000000000043", "glazing": {
#       "shgc": 0.571, "visible_light_transmittance": 0.723, "solar_transmittance": 0.49
#     }}
#   ]
# }
# sculta-ifc:end
"#;

fn export(model: &str) -> String {
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, model).expect("evaluate material fixture");
    let data = parse_model_data(model).expect("parse authored material data");
    let bytes =
        export_scene_ifc_with_data(&scene, &data, "authored.ifc").expect("export material fixture");
    String::from_utf8(bytes).expect("IFC writer produced UTF-8")
}

#[test]
fn fully_authored_roof_cavity_and_optical_values_export_without_a_wall() {
    let text = export(MODEL);
    assert!(text.contains("FILE_SCHEMA(('IFC4X3_ADD2'))"));
    assert_eq!(text.matches("IFCROOF(").count(), 1);
    assert_eq!(text.matches("IFCCOVERING(").count(), 1);
    assert_eq!(text.matches("IFCWINDOW(").count(), 1);
    assert!(!text.contains("IFCWALL("));
    assert!(!text.contains("IFCBUILDING("));
    assert!(!text.contains("IFCBUILDINGSTOREY("));
    assert!(!text.contains("IFCSITE("));
    assert_eq!(text.matches("IFCMATERIAL(").count(), 1);
    assert_eq!(text.matches("IFCRELASSOCIATESMATERIAL(").count(), 2);
    assert!(text.contains("IFCMATERIALLAYER($,50.0,.U.,'Air gap'"));
    assert!(text.contains("IFCMATERIALLAYER($,0.0,$,'Membrane'"));
    assert!(text.contains("IFCMATERIALLAYER($,15.0,.T.,'Vented gap'"));
    assert!(text.contains("IFCMATERIALLAYERSET("));
    assert!(!text.contains("IFCMATERIALLAYERSETUSAGE("));
    for measure in [
        "IFCMASSDENSITYMEASURE(450.0)",
        "IFCSPECIFICHEATCAPACITYMEASURE(1400.0)",
        "IFCTHERMALCONDUCTIVITYMEASURE(0.175)",
        "'ThermalTransmittance',$,IFCTHERMALTRANSMITTANCEMEASURE(0.226)",
        "'SolarHeatGainTransmittance',$,IFCNORMALISEDRATIOMEASURE(0.571)",
        "'VisibleLightTransmittance',$,IFCNORMALISEDRATIOMEASURE(0.723)",
        "'SolarTransmittance',$,IFCNORMALISEDRATIOMEASURE(0.49)",
    ] {
        assert!(text.contains(measure), "{measure}");
    }
}

const POSITIONED_MODEL: &str = r#"
units("mm")
wall = box(2000, 300, 3000)
# sculta-ifc:begin v1
# {
#   "objects": [
#     {"select": {"kind": "part", "name": "wall"}, "id": "0000000000000000000044", "ifc_class": "IfcWall"}
#   ],
#   "materials": [{"key":"board","name":"Authored board"}],
#   "layer_assignments": [{
#     "element_id": "0000000000000000000044", "name": "Positioned stack",
#     "axis": "AXIS2", "sense": "NEGATIVE", "offset": 150.0,
#     "wall_axis":[-1000.0,1000.0],
#     "layers": [
#       {"material_key":"board","kind":"SOLID","thickness":250.0},
#       {"kind":"AIR_GAP","thickness":50.0},
#       {"thickness":0.0}
#     ]
#   }]
# }
# sculta-ifc:end
"#;

#[test]
fn explicitly_positioned_wall_material_selects_a_matching_swept_representation() {
    let output = export(POSITIONED_MODEL);
    assert_eq!(output.matches("IFCWALL(").count(), 1);
    assert_eq!(output.matches("IFCEXTRUDEDAREASOLID(").count(), 1);
    assert!(output.contains("'Body','SweptSolid'"));
    assert!(output.contains("'Axis','Curve2D'"));
    assert!(output.lines().any(|line| {
        line.contains("IFCMATERIALLAYERSETUSAGE(") && line.contains(",.AXIS2.,.NEGATIVE.,150.0,$)")
    }));
    assert!(output.contains("IFCMATERIALLAYER($,50.0,.U.,"));
    assert!(output.contains("IFCMATERIALLAYER($,0.0,$,"));
}

#[test]
fn a_material_assignment_cannot_fabricate_an_element_for_a_space() {
    let model = MODEL.replace("IfcCovering", "IfcSpace");
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &model)
        .expect("evaluate invalid association fixture");
    let data = parse_model_data(&model).expect("parse invalid association fixture");
    let error = export_scene_ifc_with_data(&scene, &data, "authored.ifc")
        .unwrap_err()
        .to_string();
    assert!(error.contains("0000000000000000000042"));
    assert!(error.contains("IfcSpace is not permitted by IfcRelAssociatesMaterial"));
}
