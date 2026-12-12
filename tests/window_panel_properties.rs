use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const SET: &str = "Pset_WindowPanelProperties";
const WINDOW: &str = "0000000000000000000Wa1";
const WINDOW_TYPE: &str = "0000000000000000000Wa2";
const PLATE: &str = "0000000000000000000wA1";
const PLATE_TYPE: &str = "0000000000000000000wA2";
const DOOR: &str = "0000000000000000000Wa3";
const PSET: &str = "0000000000000000000Wa4";
const OP: &str = "PEnum_WindowPanelOperationEnum";
const POS: &str = "PEnum_WindowPanelPositionEnum";
const OPERATIONS: &[&str] = &[
    "BOTTOMHUNG",
    "FIXEDCASEMENT",
    "OTHEROPERATION",
    "PIVOTHORIZONTAL",
    "PIVOTVERTICAL",
    "REMOVABLECASEMENT",
    "SIDEHUNGLEFTHAND",
    "SIDEHUNGRIGHTHAND",
    "SLIDINGHORIZONTAL",
    "SLIDINGVERTICAL",
    "TILTANDTURNLEFTHAND",
    "TILTANDTURNRIGHTHAND",
    "TOPHUNG",
    "OTHER",
    "NOTKNOWN",
    "UNSET",
];
const POSITIONS: &[&str] = &[
    "BOTTOM", "LEFT", "MIDDLE", "RIGHT", "TOP", "OTHER", "NOTKNOWN", "UNSET",
];

fn label(value: &str) -> Value {
    json!({"type":"label","value":value})
}

fn labels(values: &[&str]) -> Vec<Value> {
    values.iter().map(|value| label(value)).collect()
}

fn model() -> Value {
    json!({
        "objects":[
            {"id":WINDOW,"ifc_class":"IfcWindow","select":{"kind":"part","name":"window"}},
            {"id":PLATE,"ifc_class":"IfcPlate","select":{"kind":"part","name":"panel"}},
            {"id":DOOR,"ifc_class":"IfcDoor","select":{"kind":"part","name":"door"}}
        ],
        "types":[
            {"id":WINDOW_TYPE,"ifc_class":"IfcWindowType","predefined_type":"NOTDEFINED","operation_type":"SINGLE_PANEL",
             "name":"Window A","occurrence_ids":[WINDOW]},
            {"id":PLATE_TYPE,"ifc_class":"IfcPlateType","name":"Plate A","occurrence_ids":[PLATE]}
        ],
        "property_sets":[
            {"id":PSET,"name":SET,"object_ids":[WINDOW_TYPE,PLATE_TYPE,WINDOW,PLATE],
             "properties":[
                {"kind":"single","name":"FrameDepth","value":{"type":"positive_length","value":0.5},"unit":"ft"},
                {"kind":"single","name":"FrameThickness","value":{"type":"positive_length","value":38}},
                {"kind":"enumerated","name":"OperationType","values":labels(&["TOPHUNG","FIXEDCASEMENT"]),
                 "enumeration":{"name":OP,"values":labels(OPERATIONS)}},
                {"kind":"enumerated","name":"PanelPosition","values":labels(&["TOP"]),
                 "enumeration":{"name":POS,"values":labels(POSITIONS)}},
                {"kind":"single","name":"FrameNote","value":label("authored")}
             ]}
        ]
    })
}

fn export(data: Value) -> Result<String, String> {
    let source = format!(
        "units(\"mm\")\nwindow=box(900,40,1200)\npanel=box(430,30,920)|move(2000,0,0)\ndoor=box(800,45,2100)|move(3400,0,0)\n# sculta-ifc:begin v1\n# {}\n# sculta-ifc:end\n",
        serde_json::to_string(&data).unwrap()
    );
    let meta = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    let out = export_scene_ifc_with_data(&scene, &meta, "window-panel.ifc")
        .map_err(|why| why.to_string())?;
    String::from_utf8(out).map_err(|why| why.to_string())
}

#[test]
fn window_panel_set_preserves_four_members_and_all_four_target_classes() {
    let text = export(model()).unwrap();
    let row_id = |entity, guid| {
        let start = format!("={entity}('{guid}',");
        text.lines()
            .find_map(|line| line.split_once(&start).map(|p| p.0))
            .unwrap()
    };
    let pset = row_id("IFCPROPERTYSET", PSET);
    for (entity, guid) in [("IFCWINDOWTYPE", WINDOW_TYPE), ("IFCPLATETYPE", PLATE_TYPE)] {
        let needle = format!("{}=", row_id(entity, guid));
        assert!(text
            .lines()
            .any(|line| line.starts_with(&needle) && line.contains(&format!("({pset})"))));
    }
    let related = [row_id("IFCWINDOW", WINDOW), row_id("IFCPLATE", PLATE)];
    let relation = text
        .lines()
        .find(|line| {
            line.contains("=IFCRELDEFINESBYPROPERTIES(") && line.ends_with(&format!(",{pset});"))
        })
        .unwrap();
    assert!(related.iter().all(|id| relation.contains(id)));
    assert!(text.contains("IFCPROPERTYSINGLEVALUE('FrameDepth',$,IFCPOSITIVELENGTHMEASURE(0.5),#"));
    assert!(text
        .contains("IFCPROPERTYSINGLEVALUE('FrameThickness',$,IFCPOSITIVELENGTHMEASURE(38.0),$)"));
    assert!(text.contains("IFCPROPERTYENUMERATEDVALUE('OperationType',$,(IFCLABEL('TOPHUNG'),IFCLABEL('FIXEDCASEMENT')),#"));
    assert!(text.contains("IFCPROPERTYENUMERATEDVALUE('PanelPosition',$,(IFCLABEL('TOP')),#"));
    assert!(text.contains("IFCPROPERTYSINGLEVALUE('FrameNote',$,IFCLABEL('authored'),$)"));
    assert!(!text.contains("=IFCWINDOWPANELPROPERTIES("));
}

#[test]
fn window_panel_set_preserves_omitted_values_and_author_order() {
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
    assert!(text.contains("IFCPROPERTYSINGLEVALUE('FrameDepth',$,$,#"));
    assert!(text.contains("IFCPROPERTYENUMERATEDVALUE('OperationType',$,$,#"));
    assert!(text.contains("IFCPROPERTYENUMERATION('PEnum_WindowPanelOperationEnum',(IFCLABEL('UNSET'),IFCLABEL('NOTKNOWN')"));
    assert!(!text.contains("IFCPROPERTYSINGLEVALUE('FrameThickness'"));
}

#[test]
fn window_panel_set_rejects_wrong_member_forms_units_and_nominal_types() {
    let mut data = model();
    data["property_sets"][0]["properties"][0] = json!({"kind":"list","name":"FrameDepth","values":[{"type":"positive_length","value":0.5}]});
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
    data["property_sets"][0]["properties"][1]["value"]["type"] = json!("length");
    assert!(export(data)
        .unwrap_err()
        .contains("requires IfcPositiveLengthMeasure"));
    let mut data = model();
    data["property_sets"][0]["properties"][2] =
        json!({"kind":"single","name":"OperationType","value":label("TOPHUNG")});
    assert!(export(data.clone())
        .unwrap_err()
        .contains("requires IfcPropertyEnumeratedValue"));
    data["property_sets"][0]["name"] = json!("ProjectPanel");
    assert!(export(data)
        .unwrap()
        .contains("IFCPROPERTYSINGLEVALUE('OperationType',$,IFCLABEL('TOPHUNG'),$)"));
}

#[test]
fn window_panel_set_checks_its_own_enum_domains_and_its_own_applicability() {
    let mut data = model();
    data["property_sets"][0]["properties"][2]["enumeration"]["name"] =
        json!("PEnum_DoorPanelOperationEnum");
    assert!(export(data)
        .unwrap_err()
        .contains("enumeration.name: requires PEnum_WindowPanelOperationEnum"));
    let mut data = model();
    data["property_sets"][0]["properties"][2]["enumeration"]["values"][0]["value"] =
        json!("SWINGING");
    assert!(export(data)
        .unwrap_err()
        .contains("missing [\"BOTTOMHUNG\"]; extra [\"SWINGING\"]"));
    let mut data = model();
    data["property_sets"][0]["properties"][3]["values"] = Value::Null;
    data["property_sets"][0]["properties"][3]["enumeration"]["values"] = json!(POSITIONS
        .iter()
        .map(|x| json!({"type":"identifier","value":x}))
        .collect::<Vec<_>>());
    assert!(export(data)
        .unwrap_err()
        .contains("PEnum_WindowPanelPositionEnum requires IfcLabel"));
    let mut data = model();
    data["property_sets"][0]["properties"][3]["enumeration"]["values"] = json!(labels(&["TOP"]));
    assert!(export(data)
        .unwrap_err()
        .contains("requires the released domain"));
    let mut data = model();
    data["property_sets"][0]["object_ids"] = json!([DOOR]);
    assert!(export(data)
        .unwrap_err()
        .contains("released applicability: IfcPlate, IfcWindow, IfcPlateType, IfcWindowType"));
}
