use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const DOOR: &str = "0000000000000000000Pa1";
const DOOR_TYPE: &str = "0000000000000000000Pa2";
const PLATE: &str = "0000000000000000000pA1";
const PLATE_TYPE: &str = "0000000000000000000pA2";
const WALL: &str = "0000000000000000000Pa3";
const PSET: &str = "0000000000000000000Pa4";
const NAME: &str = "Pset_DoorPanelProperties";
const OP: &str = "PEnum_DoorPanelOperationEnum";
const POS: &str = "PEnum_DoorPanelPositionEnum";
const OPERATIONS: [&str; 11] = [
    "DOUBLE_ACTING",
    "FIXEDPANEL",
    "FOLDING",
    "REVOLVING",
    "ROLLINGUP",
    "SLIDING",
    "SWINGING",
    "OTHER",
    "NOTKNOWN",
    "UNSET",
    "NOTDEFINED",
];
const POSITIONS: [&str; 6] = ["LEFT", "MIDDLE", "RIGHT", "OTHER", "NOTKNOWN", "UNSET"];

fn label(value: &str) -> Value {
    json!({"type":"label","value":value})
}

fn enum_member<const N: usize>(
    name: &str,
    domain: &str,
    choices: [&str; N],
    values: Value,
) -> Value {
    json!({
        "kind":"enumerated","name":name,"values":values,
        "enumeration":{"name":domain,"values":choices.into_iter().map(label).collect::<Vec<_>>()}
    })
}

fn model() -> Value {
    json!({
        "objects":[
            {"id":DOOR,"ifc_class":"IfcDoor","select":{"kind":"part","name":"door"}},
            {"id":PLATE,"ifc_class":"IfcPlate","select":{"kind":"part","name":"panel"}},
            {"id":WALL,"ifc_class":"IfcWall","select":{"kind":"part","name":"wall"}}
        ],
        "types":[
            {"id":DOOR_TYPE,"ifc_class":"IfcDoorType","predefined_type":"NOTDEFINED","operation_type":"SINGLE_SWING_LEFT",
             "name":"Door A","occurrence_ids":[DOOR]},
            {"id":PLATE_TYPE,"ifc_class":"IfcPlateType","name":"Plate A","occurrence_ids":[PLATE]}
        ],
        "property_sets":[
            {"id":PSET,"name":NAME,"object_ids":[DOOR_TYPE,PLATE_TYPE,DOOR,PLATE],
             "properties":[
                {"kind":"single","name":"PanelDepth","value":{"type":"positive_length","value":0.5},"unit":"ft"},
                {"kind":"single","name":"PanelWidth","value":{"type":"normalised_ratio","value":0.45}},
                enum_member("PanelOperation",OP,OPERATIONS,json!([label("SWINGING"),label("FIXEDPANEL")])),
                enum_member("PanelPosition",POS,POSITIONS,json!([label("MIDDLE")])),
                {"kind":"single","name":"PanelLabel","value":label("authored")}
             ]}
        ]
    })
}

fn export(data: Value) -> Result<String, String> {
    let source = format!(
        "units(\"mm\")\ndoor=box(900,40,2100)\npanel=box(430,30,1900)|move(2000,0,0)\nwall=box(3600,200,2700)|move(3400,0,0)\n# sculta-ifc:begin v1\n# {}\n# sculta-ifc:end\n",
        serde_json::to_string(&data).unwrap()
    );
    let meta = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let out = export_scene_ifc_with_data(&scene, &meta, "door-panel.ifc")
        .map_err(|why| why.to_string())?;
    String::from_utf8(out).map_err(|why| why.to_string())
}

#[test]
fn attaches_panel_set_to_exact_occurrences_and_types_with_published_legacy_free_wire_forms() {
    let text = export(model()).unwrap();
    let row_id = |entity, guid| {
        let start = format!("={entity}('{guid}',");
        text.lines()
            .find_map(|line| line.split_once(&start).map(|p| p.0))
            .unwrap()
    };
    let pset = row_id("IFCPROPERTYSET", PSET);
    for (entity, guid) in [("IFCDOORTYPE", DOOR_TYPE), ("IFCPLATETYPE", PLATE_TYPE)] {
        let needle = format!("{}=", row_id(entity, guid));
        assert!(text
            .lines()
            .any(|line| line.starts_with(&needle) && line.contains(&format!("({pset})"))));
    }
    let related = [row_id("IFCDOOR", DOOR), row_id("IFCPLATE", PLATE)];
    let relation = text
        .lines()
        .find(|line| {
            line.contains("=IFCRELDEFINESBYPROPERTIES(") && line.ends_with(&format!(",{pset});"))
        })
        .unwrap();
    assert!(related.iter().all(|id| relation.contains(id)));
    assert!(text.contains("IFCPROPERTYSINGLEVALUE('PanelDepth',$,IFCPOSITIVELENGTHMEASURE(0.5),#"));
    assert!(
        text.contains("IFCPROPERTYSINGLEVALUE('PanelWidth',$,IFCNORMALISEDRATIOMEASURE(0.45),$)")
    );
    assert!(text.contains("IFCPROPERTYENUMERATEDVALUE('PanelOperation',$,(IFCLABEL('SWINGING'),IFCLABEL('FIXEDPANEL')),#"));
    assert!(text.contains("IFCPROPERTYENUMERATEDVALUE('PanelPosition',$,(IFCLABEL('MIDDLE')),#"));
    assert!(text.contains("IFCPROPERTYSINGLEVALUE('PanelLabel',$,IFCLABEL('authored'),$)"));
    assert!(!text.contains("=IFCDOORPANELPROPERTIES("));
}

#[test]
fn omission_and_authored_enum_definition_order_remain_unchanged() {
    let mut data = model();
    let props = data["property_sets"][0]["properties"]
        .as_array_mut()
        .unwrap();
    props.remove(1);
    props[0]["value"] = Value::Null;
    props[1]["values"] = Value::Null;
    props[1]["enumeration"]["values"]
        .as_array_mut()
        .unwrap()
        .reverse();
    let text = export(data).unwrap();
    assert!(text.contains("IFCPROPERTYSINGLEVALUE('PanelDepth',$,$,#"));
    assert!(text.contains("IFCPROPERTYENUMERATEDVALUE('PanelOperation',$,$,#"));
    assert!(text.contains("IFCPROPERTYENUMERATION('PEnum_DoorPanelOperationEnum',(IFCLABEL('NOTDEFINED'),IFCLABEL('UNSET')"));
    assert!(!text.contains("IFCPROPERTYSINGLEVALUE('PanelWidth'"));
}

#[test]
fn rejects_known_wrong_panel_measure_forms_value_types_and_units() {
    let mut data = model();
    data["property_sets"][0]["properties"][0] = json!({"kind":"list","name":"PanelDepth","values":[{"type":"positive_length","value":0.5}]});
    assert!(export(data)
        .unwrap_err()
        .contains("requires IfcPropertySingleValue"));
    let mut data = model();
    data["property_sets"][0]["properties"][0]["value"] = Value::Null;
    data["property_sets"][0]["properties"][0]["unit"] = json!("kg");
    assert!(export(data)
        .unwrap_err()
        .contains("explicit unit does not match IfcPositiveLengthMeasure"));
    let mut data = model();
    data["property_sets"][0]["properties"][1]["value"]["type"] = json!("ratio");
    assert!(export(data)
        .unwrap_err()
        .contains("requires IfcNormalisedRatioMeasure"));
    let mut data = model();
    data["property_sets"][0]["properties"][1]["value"] = Value::Null;
    data["property_sets"][0]["properties"][1]["unit"] = json!("m");
    assert!(export(data)
        .unwrap_err()
        .contains("explicit unit does not match IfcNormalisedRatioMeasure"));
}

#[test]
fn rejects_wrong_panel_enumerations_and_scopes_without_changing_other_sets() {
    let mut data = model();
    data["property_sets"][0]["properties"][2] =
        json!({"kind":"single","name":"PanelOperation","value":label("SWINGING")});
    assert!(export(data.clone())
        .unwrap_err()
        .contains("requires IfcPropertyEnumeratedValue"));
    data["property_sets"][0]["name"] = json!("CustomPanelData");
    assert!(export(data)
        .unwrap()
        .contains("IFCPROPERTYSINGLEVALUE('PanelOperation',$,IFCLABEL('SWINGING'),$)"));

    let mut data = model();
    data["property_sets"][0]["properties"][2]["enumeration"]["name"] = json!("MyOperation");
    assert!(export(data)
        .unwrap_err()
        .contains("enumeration.name: requires PEnum_DoorPanelOperationEnum"));
    let mut data = model();
    data["property_sets"][0]["properties"][2]["enumeration"]["values"][0]["value"] =
        json!("SPINNING");
    assert!(export(data)
        .unwrap_err()
        .contains("missing [\"DOUBLE_ACTING\"]; extra [\"SPINNING\"]"));
    let mut data = model();
    data["property_sets"][0]["properties"][3]["values"] = Value::Null;
    data["property_sets"][0]["properties"][3]["enumeration"]["values"] =
        json!(POSITIONS.map(|text| json!({"type":"text","value":text})));
    assert!(export(data)
        .unwrap_err()
        .contains("PEnum_DoorPanelPositionEnum requires IfcLabel"));
    let mut data = model();
    data["property_sets"][0]["properties"][3]["enumeration"]["values"] = json!([label("MIDDLE")]);
    assert!(export(data)
        .unwrap_err()
        .contains("requires the released domain"));
    let mut data = model();
    data["property_sets"][0]["object_ids"] = json!([WALL]);
    assert!(export(data)
        .unwrap_err()
        .contains("released applicability: IfcDoor, IfcPlate, IfcDoorType, IfcPlateType"));
}
