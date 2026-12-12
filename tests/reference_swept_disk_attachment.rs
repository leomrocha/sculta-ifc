use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const PIPE: &str = "0T00000000000000000001";
const PORT: &str = "0T00000000000000000002";
const NEST: &str = "0T00000000000000000003";

fn metadata() -> Value {
    json!({
        "objects": [
            {"select":{"kind":"part","name":"pipe"},"id":PIPE,"ifc_class":"IfcPipeSegment",
             "predefined_type":"RIGIDSEGMENT","placement":{"origin":[70,30,-5],"rotation_deg":90},
             "reference_swept_disk_solid":{"ref":"disk"}},
            {"id":PORT,"ifc_class":"IfcDistributionPort","predefined_type":"PIPE"}
        ],
        "relationships": [
            {"kind":"nests","id":NEST,"relating_id":PIPE,"related_ids":[PORT]}
        ],
        "curve_representations": [
            {"element_id":PIPE,"identifier":"Axis","curves":[{"kind":"IfcPolyline","points":[[-1,0,0],[2,0,0]]}]}
        ],
        "ifc_records": [
            {"entity":"IfcSweptDiskSolid","key":"disk","fields":{
                "Directrix":{"ref":"path"},"Radius":8.0,"InnerRadius":4.25}},
            {"entity":"IfcPolyline","key":"path","fields":{
                "Points":[{"ref":"start"},{"ref":"end"}]}},
            {"entity":"IfcCartesianPoint","key":"start","fields":{"Coordinates":[2,0,4]}},
            {"entity":"IfcCartesianPoint","key":"end","fields":{"Coordinates":[32,4,50]}}
        ]
    })
}

fn source(metadata: &Value) -> String {
    format!(
        "units(\"mm\")\npipe=box(56,15,12,at=(95,34,8))\n# sculta-ifc:begin v1\n# {metadata}\n# sculta-ifc:end\n"
    )
}

fn export(source: &str) -> Result<String, String> {
    let model = parse_model_data(source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, source).map_err(|why| why.to_string())?;
    let bytes =
        export_scene_ifc_with_data(&scene, &model, "disk.ifc").map_err(|why| why.to_string())?;
    String::from_utf8(bytes).map_err(|why| why.to_string())
}

#[test]
fn attaches_the_exact_sweep_as_a_separate_reference_representation() {
    let spf = export(&source(&metadata())).unwrap();
    let row = spf
        .lines()
        .find(|line| line.contains("=IFCSWEPTDISKSOLID("))
        .unwrap();
    let (disk, arguments) = row.split_once('=').unwrap();
    let (path, rest) = arguments
        .trim_start_matches("IFCSWEPTDISKSOLID(")
        .split_once(',')
        .unwrap();
    assert_eq!(rest, "8.0,4.25,$,$);");
    assert!(spf
        .lines()
        .any(|line| line.ends_with(&format!(",'Reference','AdvancedSweptSolid',({disk}));"))));
    assert!(spf
        .lines()
        .any(|line| line.starts_with(&format!("{path}=IFCPOLYLINE("))));
    assert_eq!(spf.matches("=IFCSWEPTDISKSOLID(").count(), 1);
    assert_eq!(
        spf.matches("'Body','Brep'").count() + spf.matches("'Body','Tessellation'").count(),
        1
    );
    assert_eq!(spf.matches("'Axis','Curve3D'").count(), 1);
    assert_eq!(spf.matches("=IFCDISTRIBUTIONPORT(").count(), 1);
    assert_eq!(spf.matches("=IFCRELNESTS(").count(), 1);
}

#[test]
fn null_optionals_and_omission_keep_unset_wire_slots() {
    let mut m = metadata();
    m["ifc_records"][0]["fields"]
        .as_object_mut()
        .unwrap()
        .remove("InnerRadius");
    assert!(export(&source(&m))
        .unwrap()
        .lines()
        .any(|row| row.contains("=IFCSWEPTDISKSOLID(") && row.ends_with(",8.0,$,$,$);")));
    let fields = &mut m["ifc_records"][0]["fields"];
    fields["InnerRadius"] = Value::Null;
    fields["StartParam"] = Value::Null;
    fields["EndParam"] = Value::Null;
    assert!(export(&source(&m))
        .unwrap()
        .lines()
        .any(|row| row.contains("=IFCSWEPTDISKSOLID(") && row.ends_with(",8.0,$,$,$);")));
    m["objects"][0]["reference_swept_disk_solid"] = Value::Null;
    let raw = export(&source(&m)).unwrap();
    assert_eq!(raw.matches("=IFCSWEPTDISKSOLID(").count(), 1);
    assert!(!raw.contains("'AdvancedSweptSolid'"));
}

#[test]
fn checks_exact_path_class_three_dimensions_endpoint_count_and_length() {
    for (field, replacement, hint) in [
        (
            "/ifc_records/0/fields/Directrix",
            json!({"ref":"start"}),
            "IfcPolyline",
        ),
        (
            "/ifc_records/1/fields/Points",
            json!([{"ref":"start"}]),
            "exactly two points",
        ),
        (
            "/ifc_records/3/fields/Coordinates",
            json!([2, 0]),
            "three finite coordinates",
        ),
        (
            "/ifc_records/3/fields/Coordinates",
            json!([2, -0.0, 4.0]),
            "noncoincident",
        ),
        (
            "/ifc_records/3/fields/Coordinates",
            json!([20.25, 4, 50]),
            "accept",
        ),
        (
            "/ifc_records/0/entity",
            json!("IfcSweptDiskSolidPolygonal"),
            "polygonal Directrix requires at least three points",
        ),
    ] {
        let mut m = metadata();
        *m.pointer_mut(field).unwrap() = replacement;
        let result = export(&source(&m));
        if hint == "accept" {
            assert!(result.is_ok(), "{result:?}");
        } else {
            let error = result.unwrap_err();
            assert!(error.contains(hint), "{field}: {error}");
        }
    }
}

#[test]
fn checks_positive_radii_strict_inequality_and_no_explicit_trim() {
    for (key, value, hint) in [
        ("Radius", json!(0), "finite value greater than zero"),
        ("Radius", json!(-5), "finite value greater than zero"),
        ("InnerRadius", json!(0), "finite value greater than zero"),
        ("InnerRadius", json!(8), "requires InnerRadius < Radius"),
        ("InnerRadius", json!(8.01), "requires InnerRadius < Radius"),
        ("StartParam", json!(0), "explicit trims are outside"),
        ("EndParam", json!(1), "explicit trims are outside"),
    ] {
        let mut m = metadata();
        m["ifc_records"][0]["fields"][key] = value;
        let error = export(&source(&m)).unwrap_err();
        assert!(error.contains(key) && error.contains(hint), "{error}");
    }
}

#[test]
fn bounds_compare_the_emitted_decimal_not_the_f64_projection() {
    let mut m = metadata();
    m["ifc_records"][0]["fields"]["Radius"] = json!(9_007_199_254_740_993_u64);
    m["ifc_records"][0]["fields"]["InnerRadius"] = json!(9_007_199_254_740_992_u64);
    let spf = export(&source(&m)).unwrap();
    assert!(spf.contains(",9007199254740993.0,9007199254740992.0,$,$);"));
    let text = source(&metadata()).replace("\"Radius\":8.0", "\"Radius\":8.0000000000000000001");
    assert!(export(&text)
        .unwrap_err()
        .contains("fields.Radius: authored decimal"));
    let text = source(&metadata()).replace("[32,4,50]", "[32.0000000000000000001,4,50]");
    assert!(export(&text)
        .unwrap_err()
        .contains("fields.Coordinates[0]: authored decimal"));
}

#[test]
fn requires_a_selected_body_and_preserves_case_sensitive_sweep_keys() {
    let mut m = metadata();
    m["objects"][0]["reference_swept_disk_solid"]["ref"] = json!("Disk");
    assert!(export(&source(&m)).unwrap_err().contains("Disk"));
    m["objects"][0]["reference_swept_disk_solid"]["ref"] = json!("disk");
    m["objects"][0].as_object_mut().unwrap().remove("select");
    assert!(export(&source(&m))
        .unwrap_err()
        .contains("reference_swept_disk_solid requires an occurrence selector"));
}

fn elbow() -> Value {
    let mut m = metadata();
    m["objects"][0]["ifc_class"] = json!("IfcPipeFitting");
    m["objects"][0]["predefined_type"] = json!("BEND");
    let rows = m["ifc_records"].as_array_mut().unwrap();
    rows.truncate(1);
    rows.extend([
        json!({"entity":"IfcIndexedPolyCurve","key":"path","fields":{
            "Points":{"ref":"vertices"},"Segments":[{"as":"IfcArcIndex","value":[3,1,2]}],"SelfIntersect":false
        }}),
        json!({"entity":"IfcCartesianPointList3D","key":"vertices","fields":{
            "CoordList":[[24,32,9],[0,40,9],[40,0,9],[500,0,-12]],
            "TagList":["middle","end","start","unused"]
        }}),
    ]);
    m
}

#[test]
fn attaches_arc_without_recreating_coordinates_or_changing_the_body_axis_or_port() {
    let spf = export(&source(&elbow())).unwrap();
    let (disk, arguments) = spf
        .lines()
        .find(|row| row.contains("=IFCSWEPTDISKSOLID("))
        .unwrap()
        .split_once('=')
        .unwrap();
    let (path, rest) = arguments
        .trim_start_matches("IFCSWEPTDISKSOLID(")
        .split_once(',')
        .unwrap();
    assert_eq!(rest, "8.0,4.25,$,$);");
    assert!(spf.contains(&format!(",'Reference','AdvancedSweptSolid',({disk}));")));
    let arc = spf
        .lines()
        .find(|row| row.starts_with(&format!("{path}=IFCINDEXEDPOLYCURVE(")))
        .unwrap();
    assert!(arc.ends_with(",(IFCARCINDEX((3,1,2))),.F.);"));
    let point_list = arc
        .trim_start_matches(&format!("{path}=IFCINDEXEDPOLYCURVE("))
        .split_once(',')
        .unwrap()
        .0;
    assert!(spf.contains(&format!("{point_list}=IFCCARTESIANPOINTLIST3D(((24.0,32.0,9.0),(0.0,40.0,9.0),(40.0,0.0,9.0),(500.0,0.0,-12.0)),('middle','end','start','unused'));")));
    assert_eq!(spf.matches("=IFCINDEXEDPOLYCURVE(").count(), 1);
    assert_eq!(spf.matches("('middle','end','start','unused')").count(), 1);
    assert_eq!(
        spf.matches("'Body','Brep'").count() + spf.matches("'Body','Tessellation'").count(),
        1
    );
    assert_eq!(spf.matches("'Axis','Curve3D'").count(), 1);
    assert_eq!(spf.matches("=IFCDISTRIBUTIONPORT(").count(), 1);
    assert_eq!(spf.matches("=IFCRELNESTS(").count(), 1);
}

#[test]
fn arc_attachment_refuses_invalid_path_without_adding_fallback_geometry() {
    for (field, replacement, hint) in [
        (
            "/ifc_records/1/fields/Segments",
            json!(null),
            "one IfcArcIndex",
        ),
        (
            "/ifc_records/1/fields/Segments",
            json!([{"as":"IfcLineIndex","value":[3,1,2]}]),
            "one IfcArcIndex",
        ),
        (
            "/ifc_records/1/fields/Segments",
            json!([{"as":"IfcArcIndex","value":[3,1,2]},{"as":"IfcLineIndex","value":[2,4]}]),
            "one IfcArcIndex",
        ),
        (
            "/ifc_records/1/fields/Segments/0/value",
            json!([3, 1]),
            "three one-based indices",
        ),
        (
            "/ifc_records/1/fields/Segments/0/value",
            json!([3, 5, 2]),
            "between 1 and 4",
        ),
        (
            "/ifc_records/1/fields/Segments/0/value",
            json!([3, 0, 2]),
            "between 1 and 4",
        ),
        (
            "/ifc_records/1/fields/Segments/0/value",
            json!([3, 3, 2]),
            "coincident or collinear",
        ),
        (
            "/ifc_records/1/fields/SelfIntersect",
            json!(true),
            "must not self-intersect",
        ),
        (
            "/ifc_records/2/entity",
            json!("IfcCartesianPointList2D"),
            "expected authored IfcCartesianPointList3D",
        ),
        (
            "/ifc_records/2/fields/CoordList/0",
            json!([20.0, 20.0, 9.0]),
            "coincident or collinear",
        ),
        (
            "/ifc_records/2/fields/CoordList/0",
            json!([20.000001, 20.0, 9.0]),
            "IFC context precision",
        ),
        (
            "/ifc_records/0/fields/Radius",
            json!(40),
            "arc radius must be greater",
        ),
        (
            "/ifc_records/0/fields/Radius",
            json!(40.01),
            "arc radius must be greater",
        ),
    ] {
        let mut m = elbow();
        *m.pointer_mut(field).unwrap() = replacement;
        let error = export(&source(&m)).unwrap_err();
        assert!(
            error.contains("reference_swept_disk_solid") && error.contains(hint),
            "{field}: {error}"
        );
    }
}

#[test]
fn arc_exact_values_and_generic_route_stay_separate() {
    let text = source(&elbow()).replace("[24,32,9]", "[24.00000000000000001,32,9]");
    assert!(export(&text)
        .unwrap_err()
        .contains("fields.CoordList[0][0]: authored decimal"));

    let mut m = elbow();
    m["ifc_records"][1]["fields"]["SelfIntersect"] = Value::Null;
    m["ifc_records"][0]["fields"]["InnerRadius"] = Value::Null;
    m["ifc_records"][0]["fields"]["Radius"] = json!(39.99);
    assert!(export(&source(&m)).unwrap().contains(",39.99,$,$,$);"));
    m["objects"][0]["reference_swept_disk_solid"] = Value::Null;
    let spf = export(&source(&m)).unwrap();
    assert!(spf.contains("IFCARCINDEX((3,1,2))"));
    assert!(!spf.contains("'AdvancedSweptSolid'"));
}

const ELBOW_TYPE: &str = "0T00000000000000000011";
const ELBOW_TYPED_BY: &str = "0T00000000000000000012";
const UPSTREAM_PORT: &str = "0T00000000000000000013";
const ELBOW_LINK: &str = "0T00000000000000000014";
const WATER_SYSTEM: &str = "0T00000000000000000015";
const WATER_ASSIGNMENT: &str = "0T00000000000000000016";

fn tangent_elbow() -> Value {
    let mut m = elbow();
    m["objects"][0]
        .as_object_mut()
        .unwrap()
        .remove("predefined_type");
    m["objects"][1]["port_flow_direction"] = json!("SINK");
    m["objects"].as_array_mut().unwrap().push(json!({
        "id": UPSTREAM_PORT, "ifc_class": "IfcDistributionPort",
        "predefined_type": "PIPE", "port_flow_direction": "SOURCE"
    }));
    m["types"] = json!([{
        "id": ELBOW_TYPE, "relationship_id": ELBOW_TYPED_BY,
        "ifc_class": "IfcPipeFittingType", "name": "Authored bend type",
        "predefined_type": "BEND", "occurrence_ids": [PIPE]
    }]);
    m["port_connections"] = json!([{
        "id": ELBOW_LINK, "relating_port_id": UPSTREAM_PORT, "related_port_id": PORT
    }]);
    m["systems"] = json!([{
        "id": WATER_SYSTEM, "assignment_id": WATER_ASSIGNMENT,
        "predefined_type": "DOMESTICCOLDWATER", "member_ids": [PIPE]
    }]);
    m["ifc_records"][0]["fields"]["Radius"] = json!(6.125);
    m["ifc_records"][0]["fields"]["InnerRadius"] = json!(3.25);
    m["ifc_records"][1]["fields"]["Segments"] = json!([
        {"as":"IfcLineIndex","value":[3,5]},
        {"as":"IfcArcIndex","value":[5,2,6]},
        {"as":"IfcLineIndex","value":[6,1]}
    ]);
    m["ifc_records"][2]["fields"]["CoordList"] = json!([
        [29, 70, 4],
        [20, 8, 4],
        [-40, 0, 4],
        [700, -220, 154],
        [0, 0, 4],
        [29, 29, 4]
    ]);
    m["ifc_records"][2]["fields"]["TagList"] =
        json!(["outlet", "arc-mid", "inlet", "unused", "arc-start", "arc-end"]);
    m
}

fn disk_guid_row<'a>(spf: &'a str, entity: &str, guid: &str) -> (&'a str, &'a str) {
    let key = format!("={entity}('{guid}',");
    spf.lines()
        .find_map(|line| line.split_once(&key))
        .unwrap_or_else(|| panic!("missing authored row {key}"))
}

fn assert_tangent_elbow_graph(spf: &str) {
    let (fitting, fields) = disk_guid_row(spf, "IFCPIPEFITTING", PIPE);
    assert!(fields.ends_with(",$,$);"));
    let scene_pose = fields.split(',').nth(4).unwrap();
    assert!(spf.contains(&format!("{scene_pose}=IFCLOCALPLACEMENT(")));
    assert!(spf.contains("IFCCARTESIANPOINT((70.0,30.0,-5.0));"));
    let (ty, fields) = disk_guid_row(spf, "IFCPIPEFITTINGTYPE", ELBOW_TYPE);
    assert!(fields.ends_with(",.BEND.);"));
    let (_, fields) = disk_guid_row(spf, "IFCRELDEFINESBYTYPE", ELBOW_TYPED_BY);
    assert_eq!(fields, format!("$,$,$,({fitting}),{ty});"));

    let (port, _) = disk_guid_row(spf, "IFCDISTRIBUTIONPORT", PORT);
    let (upstream, _) = disk_guid_row(spf, "IFCDISTRIBUTIONPORT", UPSTREAM_PORT);
    let (_, fields) = disk_guid_row(spf, "IFCRELNESTS", NEST);
    assert_eq!(fields, format!("$,$,$,{fitting},({port}));"));
    let (_, fields) = disk_guid_row(spf, "IFCRELCONNECTSPORTS", ELBOW_LINK);
    assert_eq!(fields, format!("$,$,$,{upstream},{port},$);"));
    let (system, fields) = disk_guid_row(spf, "IFCDISTRIBUTIONSYSTEM", WATER_SYSTEM);
    assert!(fields.ends_with(",.DOMESTICCOLDWATER.);"));
    let (_, fields) = disk_guid_row(spf, "IFCRELASSIGNSTOGROUP", WATER_ASSIGNMENT);
    assert_eq!(fields, format!("$,$,$,({fitting}),$,{system});"));

    assert_eq!(spf.matches("=IFCDISTRIBUTIONPORT(").count(), 2);
    assert_eq!(spf.matches("=IFCRELCONNECTSPORTS(").count(), 1);
    assert_eq!(spf.matches("'Axis','Curve3D'").count(), 1);
    assert_eq!(
        spf.matches("'Body','Brep'").count() + spf.matches("'Body','Tessellation'").count(),
        1
    );
}

#[test]
fn tangent_line_arc_line_attaches_original_sweep_without_changing_the_graph() {
    let mut m = tangent_elbow();
    for (flag, wire) in [(json!(false), ".F."), (Value::Null, "$")] {
        m["ifc_records"][1]["fields"]["SelfIntersect"] = flag;
        let spf = export(&source(&m)).expect("authored tangent line/arc/line");
        let (sweep, attrs) = spf
            .lines()
            .find_map(|row| row.split_once("=IFCSWEPTDISKSOLID("))
            .unwrap();
        let (path, params) = attrs.split_once(',').unwrap();
        assert_eq!(params, "6.125,3.25,$,$);");
        let curve = spf
            .lines()
            .find_map(|row| row.strip_prefix(&format!("{path}=IFCINDEXEDPOLYCURVE(")))
            .unwrap();
        let (points, segments) = curve.split_once(',').unwrap();
        assert_eq!(
            segments,
            format!("(IFCLINEINDEX((3,5)),IFCARCINDEX((5,2,6)),IFCLINEINDEX((6,1))),{wire});")
        );
        assert!(spf.contains(&format!("{points}=IFCCARTESIANPOINTLIST3D(((29.0,70.0,4.0),(20.0,8.0,4.0),(-40.0,0.0,4.0),(700.0,-220.0,154.0),(0.0,0.0,4.0),(29.0,29.0,4.0)),('outlet','arc-mid','inlet','unused','arc-start','arc-end'));")));
        assert_eq!(spf.matches("=IFCSWEPTDISKSOLID(").count(), 1);
        assert!(spf.contains(&format!(",'Reference','AdvancedSweptSolid',({sweep}));")));
        assert_tangent_elbow_graph(&spf);
    }

    m["objects"][0]["reference_swept_disk_solid"] = Value::Null;
    let no_request = export(&source(&m)).expect("authored sweep without request");
    assert_tangent_elbow_graph(&no_request);
    assert_eq!(no_request.matches("=IFCSWEPTDISKSOLID(").count(), 1);
    assert!(!no_request.contains("'Reference','AdvancedSweptSolid'"));
}

#[test]
fn tangent_line_arc_line_refuses_unusable_joins_and_keeps_the_raw_miter() {
    for (field, replacement, hint) in [
        (
            "/ifc_records/1/fields/Segments/0/value/0",
            json!(7),
            "1 and 6",
        ),
        (
            "/ifc_records/1/fields/Segments/2/value/0",
            json!(3),
            "consecutive",
        ),
        (
            "/ifc_records/2/fields/CoordList/0",
            json!([29, 70, 9]),
            "tangent",
        ),
        (
            "/ifc_records/2/fields/CoordList/0",
            json!([29, -12, 4]),
            "tangent",
        ),
        ("/ifc_records/0/fields/Radius", json!(29), "arc radius"),
        (
            "/ifc_records/1/fields/SelfIntersect",
            json!(true),
            "self-intersect",
        ),
    ] {
        let mut m = tangent_elbow();
        *m.pointer_mut(field).unwrap() = replacement;
        let error = export(&source(&m)).expect_err("invalid for this native attachment");
        assert!(
            error.contains("reference_swept_disk_solid") && error.to_ascii_lowercase().contains(hint),
            "{field}: {error}"
        );
    }

    let mut m = tangent_elbow();
    m["objects"][0]["reference_swept_disk_solid"] = Value::Null;
    m["ifc_records"][2]["fields"]["CoordList"][0] = json!([29, 70, 9]);
    let raw = export(&source(&m)).expect("unchanged general IFC record route");
    assert!(raw.contains("IFCLINEINDEX((3,5)),IFCARCINDEX((5,2,6)),IFCLINEINDEX((6,1))"));
    assert!(raw.contains("(29.0,70.0,9.0),(20.0,8.0,4.0)"));
    assert!(!raw.contains("'Reference','AdvancedSweptSolid'"));
    assert_tangent_elbow_graph(&raw);
}

fn polygonal_metadata() -> Value {
    let mut m = metadata();
    m["ifc_records"][0]["entity"] = json!("IfcSweptDiskSolidPolygonal");
    m["ifc_records"][1]["fields"]["Points"] =
        json!([{"ref":"start"},{"ref":"end"},{"ref":"corner-end"}]);
    m["ifc_records"].as_array_mut().unwrap().push(json!({
        "entity":"IfcCartesianPoint","key":"corner-end","fields":{"Coordinates":[32,34,50]}
    }));
    m
}

#[test]
fn polygonal_attachment_rejects_lost_digits_in_both_radii_and_all_nine_coordinates() {
    let model = source(&polygonal_metadata());
    for (field, original, changed) in [
        ("Radius", "8.0", "8.0000000000000000001"),
        ("InnerRadius", "4.25", "4.2500000000000000001"),
    ] {
        let find = format!("\"{field}\":{original}");
        let replace = format!("\"{field}\":{changed}");
        assert_eq!(model.matches(&find).count(), 1);
        let error = export(&model.replace(&find, &replace)).unwrap_err();
        assert!(
            error.contains(&format!("ifc_records[0].fields.{field}: authored decimal")),
            "{error}"
        );
    }
    for (record, coordinates) in [(2, [2, 0, 4]), (3, [32, 4, 50]), (4, [32, 34, 50])] {
        let before = format!("[{},{},{}]", coordinates[0], coordinates[1], coordinates[2]);
        assert_eq!(model.matches(&before).count(), 1);
        for (axis, coordinate) in coordinates.iter().enumerate() {
            let mut changed = coordinates.map(|number| number.to_string());
            changed[axis] = format!("{coordinate}.10000000000000000001");
            let after = format!("[{}]", changed.join(","));
            let error = export(&model.replace(&before, &after)).unwrap_err();
            assert!(
                error.contains(&format!(
                    "ifc_records[{record}].fields.Coordinates[{axis}]: authored decimal"
                )),
                "{error}"
            );
        }
    }
}

#[test]
fn polygonal_attachment_writes_exact_fractional_values_and_leaves_raw_handling_unchanged() {
    let metadata = polygonal_metadata();
    let authored = source(&metadata)
        .replace("\"Radius\":8.0", "\"Radius\":8.125")
        .replace("\"InnerRadius\":4.25", "\"InnerRadius\":4.03125")
        .replace("[32,34,50]", "[32.0625,34.125,50.25]");
    let spf = export(&authored).unwrap();
    assert!(spf
        .lines()
        .any(|line| line.contains("=IFCSWEPTDISKSOLIDPOLYGONAL(")
            && line.ends_with(",8.125,4.03125,$,$,$);")));
    assert!(spf.contains("=IFCCARTESIANPOINT((32.0625,34.125,50.25));"));

    let mut unlinked = metadata;
    unlinked["objects"][0]["reference_swept_disk_solid"] = Value::Null;
    let raw = source(&unlinked)
        .replace("\"Radius\":8.0", "\"Radius\":8.0000000000000000001")
        .replace("[32,34,50]", "[32,34.0000000000000000001,50]");
    let spf = export(&raw).unwrap();
    assert!(spf.contains("=IFCSWEPTDISKSOLIDPOLYGONAL("));
    assert!(spf.contains("=IFCCARTESIANPOINT((32.0,34.0,50.0));"));
    assert!(!spf.contains("'Reference','AdvancedSweptSolid'"));
}

#[test]
fn attaches_the_authored_open_unfilleted_polygon_without_rewriting_items() {
    for null in [false, true] {
        let mut m = polygonal_metadata();
        if null {
            m["ifc_records"][0]["fields"]["FilletRadius"] = Value::Null;
            m["ifc_records"][0]["fields"]["StartParam"] = Value::Null;
            m["ifc_records"][0]["fields"]["EndParam"] = Value::Null;
        }
        let wire = export(&source(&m)).expect("authored unfilleted polygon");
        let row = wire
            .lines()
            .find(|line| line.contains("=IFCSWEPTDISKSOLIDPOLYGONAL("))
            .unwrap();
        let (disk, _) = row.split_once('=').unwrap();
        assert!(row.ends_with(",8.0,4.25,$,$,$);"));
        assert!(wire.contains("=IFCCARTESIANPOINT((32.0,34.0,50.0));"));
        assert!(wire.contains(&format!(",'Reference','AdvancedSweptSolid',({disk}));")));
        assert!(wire.contains("'Axis','Curve3D'"));
        assert_eq!(wire.matches("=IFCDISTRIBUTIONPORT(").count(), 1);
    }
}

#[test]
fn refuses_nonrepresentable_polygonal_native_attachments_without_changing_raw_support() {
    for (field, value, hint) in [
        (
            "/ifc_records/0/fields/StartParam",
            json!(0.0),
            "explicit trims",
        ),
        (
            "/ifc_records/0/fields/Directrix",
            json!({"ref":"start"}),
            "IfcPolyline",
        ),
        (
            "/ifc_records/1/fields/Points",
            json!([{"ref":"start"},{"ref":"corner-end"}]),
            "at least three points",
        ),
        (
            "/ifc_records/4/fields/Coordinates",
            json!([2, 0, 4]),
            "open and noncollinear",
        ),
        (
            "/ifc_records/4/fields/Coordinates",
            json!([32, 4, 50]),
            "open and noncollinear",
        ),
        (
            "/ifc_records/4/fields/Coordinates",
            json!([62, 8, 96]),
            "open and noncollinear",
        ),
        (
            "/ifc_records/4/fields/Coordinates",
            json!([32, 34]),
            "three finite coordinates",
        ),
    ] {
        let mut m = polygonal_metadata();
        match field {
            "/ifc_records/0/fields/FilletRadius" => {
                m["ifc_records"][0]["fields"]["FilletRadius"] = value
            }
            "/ifc_records/0/fields/StartParam" => {
                m["ifc_records"][0]["fields"]["StartParam"] = value
            }
            _ => *m.pointer_mut(field).unwrap() = value,
        }
        let error = export(&source(&m))
            .expect_err("native scope refuses invalid or unsupported authored fields");
        assert!(error.contains(hint), "{field}: {error}");
    }
    let mut m = polygonal_metadata();
    m["objects"][0]["reference_swept_disk_solid"] = Value::Null;
    m["ifc_records"][0]["fields"]["FilletRadius"] = json!(10);
    let wire = export(&source(&m)).expect("unchanged existing raw fillet writer");
    assert!(wire
        .lines()
        .any(|r| r.contains("=IFCSWEPTDISKSOLIDPOLYGONAL(") && r.ends_with(",10.0);")));
    assert!(!wire.contains("'AdvancedSweptSolid'"));
}

fn plain_filleted_metadata(fillet: Value) -> Value {
    // Translation and non-axis-aligned 3-4-5 end vectors prevent an
    // implementation from using bounding-box or one-coordinate lengths.
    let mut m = longer_plain_polygonal_metadata(4);
    let records = m["ifc_records"].as_array_mut().unwrap();
    records[0]["fields"]["Radius"] = json!(6.125);
    records[0]["fields"]["FilletRadius"] = fillet;
    records[1]["fields"]["Points"] =
        json!([{"ref":"start"},{"ref":"corner-end"},{"ref":"additional-point-0"},{"ref":"end"}]);
    records[2]["fields"]["Coordinates"] = json!([-20, 2, 4]);
    records[4]["fields"]["Coordinates"] = json!([-2, 26, 4]);
    records[5]["fields"]["Coordinates"] = json!([-2, 26, 24]);
    records[3]["fields"]["Coordinates"] = json!([16, 50, 24]);
    m
}

#[test]
fn attaches_plain_polygonal_fillets_without_deriving_geometry_or_network() {
    for (fillet, token) in [(6.125, "6.125"), (9.125, "9.125"), (10.0, "10.0")] {
        let wire = export(&source(&plain_filleted_metadata(json!(fillet)))).unwrap();
        let disk = wire
            .lines()
            .find(|row| row.contains("=IFCSWEPTDISKSOLIDPOLYGONAL("))
            .unwrap();
        let (id, _) = disk.split_once('=').unwrap();
        assert!(disk.ends_with(&format!(",6.125,4.25,$,$,{token});")));
        assert!(wire.contains(&format!(",'Reference','AdvancedSweptSolid',({id}));")));
        assert!(wire.contains("=IFCCARTESIANPOINT((-2.0,26.0,24.0));"));
        assert_eq!(wire.matches("'Axis','Curve3D'").count(), 1);
        assert_eq!(wire.matches("=IFCDISTRIBUTIONPORT(").count(), 1);
        assert_eq!(wire.matches("=IFCRELNESTS(").count(), 1);
    }
}

#[test]
fn distinguishes_express_radius_from_both_end_and_inner_segment_bounds() {
    for (fillet, expected) in [
        (json!(-1), "IfcNonNegativeLengthMeasure"),
        (json!(0), "CorrectRadii"),
        (json!(6.0), "CorrectRadii"),
        (
            json!(10.125),
            "half the inner segment length at Directrix segment 1",
        ),
        (json!("9.125"), "IfcNonNegativeLengthMeasure"),
    ] {
        let error = export(&source(&plain_filleted_metadata(fillet))).unwrap_err();
        assert!(
            error.contains("reference_swept_disk_solid.FilletRadius") && error.contains(expected),
            "{error}"
        );
    }
    for (index, point, segment) in [(2, json!([-8, 18, 4]), 0), (3, json!([4, 34, 24]), 2)] {
        let mut m = plain_filleted_metadata(json!(10.0));
        m["ifc_records"][index]["fields"]["Coordinates"] = point;
        assert!(export(&source(&m)).is_ok(), "end equality must pass");
        m["ifc_records"][0]["fields"]["FilletRadius"] = json!(10.125);
        // Keep the 20 mm inner segment from masking an end-segment check.
        m["ifc_records"][5]["fields"]["Coordinates"] = json!([-2, 26, 28]);
        if index == 3 {
            m["ifc_records"][3]["fields"]["Coordinates"] = json!([4, 34, 28]);
        }
        let error = export(&source(&m)).unwrap_err();
        assert!(
            error.contains(&format!(
                "IfcSweptDiskSolidPolygonal §8.8.3.44.1 requires FilletRadius <= the end segment length at Directrix segment {segment}"
            )),
            "{error}"
        );
    }
}

#[test]
fn scoped_plain_fillets_reject_rounding_and_keep_unassigned_raw_route() {
    let m = plain_filleted_metadata(json!(9.125));
    let authored = |m: &Value| {
        source(m).replace(
            r#""FilletRadius":9.125"#,
            r#""FilletRadius":9.1250000000000000001"#,
        )
    };
    assert!(export(&authored(&m)).unwrap_err().contains(
        "ifc_records[0].fields.FilletRadius: authored decimal cannot be written without changing its value"
    ));
    let mut raw = m;
    raw["objects"][0]["reference_swept_disk_solid"] = Value::Null;
    let wire = export(&authored(&raw)).unwrap();
    assert!(wire
        .lines()
        .any(|r| r.contains("=IFCSWEPTDISKSOLIDPOLYGONAL(") && r.ends_with(",9.125);")));
    assert!(!wire.contains("'Reference','AdvancedSweptSolid'"));
}

#[test]
fn exact_decimal_segment_comparison_does_not_replace_a_near_limit_with_equality() {
    let mut m = plain_filleted_metadata(json!(10.0));
    // Decimal cancellation: the 20 mm bound is exact though the translated
    // ordinates differ by a nonexact binary subtraction.
    m["ifc_records"][2]["fields"]["Coordinates"][2] = json!(-5.3);
    m["ifc_records"][4]["fields"]["Coordinates"][2] = json!(-5.3);
    m["ifc_records"][5]["fields"]["Coordinates"][2] = json!(14.7);
    m["ifc_records"][3]["fields"]["Coordinates"][2] = json!(14.7);
    assert!(export(&source(&m)).is_ok());
    m["ifc_records"][5]["fields"]["Coordinates"][2] = json!(14.699_999_999_999_998);
    let error = export(&source(&m)).unwrap_err();
    assert!(error.contains("half the inner segment length"), "{error}");
}

#[test]
fn checks_seeded_non_axis_inner_lengths_in_project_units() {
    let mut state = 0x4ab3_u32;
    for _ in 0..12 {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let unit = (2 + (state % 7)) as f64;
        let mut m = plain_filleted_metadata(json!(2.5 * unit));
        let c = m["ifc_records"].as_array_mut().unwrap();
        c[0]["fields"]["Radius"] = json!(unit);
        c[0]["fields"]["InnerRadius"] = json!(0.5 * unit);
        c[2]["fields"]["Coordinates"] = json!([-30, -10, 15]);
        c[4]["fields"]["Coordinates"] = json!([-30, -10, -15]);
        c[5]["fields"]["Coordinates"] = json!([-30.0 + 3.0 * unit, -10.0 + 4.0 * unit, -15]);
        c[3]["fields"]["Coordinates"] = json!([-30.0 + 3.0 * unit, -10.0 + 4.0 * unit, -45]);
        assert!(export(&source(&m)).is_ok());
        m["ifc_records"][0]["fields"]["FilletRadius"] = json!(2.5 * unit + 0.125);
        assert!(export(&source(&m))
            .unwrap_err()
            .contains("half the inner segment length"));
    }
}

fn indexed_polygonal_metadata() -> Value {
    let mut m = polygonal_metadata();
    m["ifc_records"][1] = json!({
        "entity":"IfcIndexedPolyCurve","key":"path",
        "fields":{"Points":{"ref":"vertices"},"SelfIntersect":false}
    });
    let vertices = json!({
        "entity":"IfcCartesianPointList3D","key":"vertices",
        "fields":{"CoordList":[[2,0,4],[32,4,50],[32,34,50]],"TagList":["Start","Fold","End"]}
    });
    let records = m["ifc_records"].as_array_mut().unwrap();
    // Keep the existing disk and replace only the original directrix records.
    records.truncate(2);
    records.push(vertices);
    m
}

#[test]
fn attaches_an_indexed_polygonal_directrix_with_authored_order_and_optional_fields() {
    for mode in ["false", "absent", "null"] {
        let mut m = indexed_polygonal_metadata();
        if mode == "absent" {
            m["ifc_records"][1]["fields"]
                .as_object_mut()
                .unwrap()
                .remove("SelfIntersect");
        } else if mode == "null" {
            m["ifc_records"][1]["fields"]["Segments"] = Value::Null;
            m["ifc_records"][1]["fields"]["SelfIntersect"] = Value::Null;
        }
        let wire = export(&source(&m)).expect("authored indexed unfilleted sweep");
        let row = |name: &str| wire.lines().find(|line| line.contains(name)).unwrap();
        let disk = row("=IFCSWEPTDISKSOLIDPOLYGONAL(");
        let (disk_id, fields) = disk.split_once("=IFCSWEPTDISKSOLIDPOLYGONAL(").unwrap();
        let path_id = fields.split_once(',').unwrap().0;
        let path_prefix = format!("{path_id}=IFCINDEXEDPOLYCURVE(");
        let path = wire
            .lines()
            .find(|line| line.starts_with(&path_prefix))
            .expect("exact authored indexed directrix of the disk");
        let fields = path.strip_prefix(&path_prefix).unwrap();
        let coords_id = fields.split_once(',').unwrap().0;
        let coords_prefix = format!("{coords_id}=IFCCARTESIANPOINTLIST3D(");
        let coords = wire
            .lines()
            .find(|line| line.starts_with(&coords_prefix))
            .expect("exact authored point list of the disk directrix");
        assert!(coords.contains("((2.0,0.0,4.0),(32.0,4.0,50.0),(32.0,34.0,50.0))"));
        assert!(coords.contains("('Start','Fold','End')"));
        let flag = if mode == "false" { ".F." } else { "$" };
        assert!(path.ends_with(&format!("({coords_id},$,{flag});")));
        assert!(disk.ends_with(&format!("({path_id},8.0,4.25,$,$,$);")));
        assert!(wire.contains(&format!(",'Reference','AdvancedSweptSolid',({disk_id}));")));
        assert!(wire.contains("'Axis','Curve3D'"));
        assert!(!wire.contains("IFCLINEINDEX("));
    }
}

#[test]
fn indexed_polygonal_length_is_not_fixed_to_the_three_point_legacy_witness() {
    for points in [
        json!([[2, 0, 4], [32, 4, 50]]),
        json!([
            [2, 0, 4],
            [16, 2, 27],
            [32, 4, 50],
            [32, 34, 50],
            [47, 34, 64]
        ]),
    ] {
        let mut m = indexed_polygonal_metadata();
        let rows = m["ifc_records"][2]["fields"].as_object_mut().unwrap();
        rows.remove("TagList");
        rows.insert("CoordList".into(), points);
        let wire = export(&source(&m)).expect("nondegenerate indexed path");
        assert!(wire.contains("'Reference','AdvancedSweptSolid'"));
    }
}

#[test]
fn rejects_scoped_invalid_indexed_polygonal_attachments() {
    for (field, value, hint) in [
        (
            "/ifc_records/1/fields/Segments",
            json!([{"as":"IfcLineIndex","value":[1,2,3]}]),
            "DirectrixIsPolyline",
        ),
        (
            "/ifc_records/1/fields/SelfIntersect",
            json!(true),
            "must not self-intersect",
        ),
        (
            "/ifc_records/2/entity",
            json!("IfcCartesianPointList2D"),
            "expected authored IfcCartesianPointList3D",
        ),
        (
            "/ifc_records/2/fields/CoordList",
            json!([[2, 0, 4]]),
            "at least two 3D points",
        ),
        (
            "/ifc_records/2/fields/CoordList/1",
            json!([2, 0, 4]),
            "consecutive Directrix points coincide",
        ),
        (
            "/ifc_records/2/fields/CoordList/1",
            json!([2.000001, 0, 4]),
            "IFC context precision",
        ),
        (
            "/ifc_records/2/fields/CoordList/2",
            json!([2, 0, 4]),
            "repeats a vertex or closes the open path",
        ),
        (
            "/ifc_records/0/fields/FilletRadius",
            json!(7.875),
            "CorrectRadii",
        ),
    ] {
        let mut m = indexed_polygonal_metadata();
        match field {
            "/ifc_records/1/fields/Segments" => m["ifc_records"][1]["fields"]["Segments"] = value,
            "/ifc_records/0/fields/FilletRadius" => {
                m["ifc_records"][0]["fields"]["FilletRadius"] = value
            }
            _ => *m.pointer_mut(field).unwrap() = value,
        }
        let error = export(&source(&m)).unwrap_err();
        assert!(
            error.contains("reference_swept_disk_solid") && error.contains(hint),
            "{field}: {error}"
        );
    }
}

#[test]
fn guards_all_attached_indexed_coordinates_without_changing_raw_precision() {
    let mut m = indexed_polygonal_metadata();
    m["ifc_records"][2]["fields"]["CoordList"]
        .as_array_mut()
        .unwrap()
        .push(json!([45, 34, 63]));
    m["ifc_records"][2]["fields"]["TagList"]
        .as_array_mut()
        .unwrap()
        .push(json!("Rise"));
    let authored = |m: &Value| source(m).replace("[45,34,63]", "[45.0000000000000000001,34,63]");
    let error = export(&authored(&m)).unwrap_err();
    assert!(
        error.contains("ifc_records[2].fields.CoordList[3][0]: authored decimal"),
        "{error}"
    );
    m["objects"][0]["reference_swept_disk_solid"] = Value::Null;
    let wire = export(&authored(&m)).expect("existing unlinked raw precision behavior");
    assert!(wire.contains("(45.0,34.0,63.0)"));
    assert!(!wire.contains("'AdvancedSweptSolid'"));
}

#[test]
fn schema_discovers_optional_fillets_on_both_polygonal_directrices() {
    let v: Value = serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let d = v["$defs"]["object"]["properties"]["reference_swept_disk_solid"]["description"]
        .as_str()
        .unwrap();
    assert!(d.contains("IfcSweptDiskSolidPolygonal"));
    assert!(d.contains("IfcPolyline with at least three ordered 3D points"));
    assert!(d.contains("IfcIndexedPolyCurve with at least two ordered 3D points"));
    assert!(
        d.contains("Either polygonal directrix accepts an optional exact authored FilletRadius")
    );
    assert!(d.contains("Segments omitted or null"));
}

fn longer_plain_polygonal_metadata(count: usize) -> Value {
    let mut m = polygonal_metadata();
    for (index, coordinates) in [[62, 34, 50], [62, 84, 58], [112, 84, 58]]
        .into_iter()
        .take(count.saturating_sub(3))
        .enumerate()
    {
        let key = format!("additional-point-{index}");
        m["ifc_records"][1]["fields"]["Points"]
            .as_array_mut()
            .unwrap()
            .push(json!({"ref":key}));
        m["ifc_records"].as_array_mut().unwrap().push(json!({
            "entity":"IfcCartesianPoint","key":key,"fields":{"Coordinates":coordinates}
        }));
    }
    m
}

#[test]
fn attaches_author_supplied_plain_four_and_six_point_sweeps_in_original_order() {
    let expected = [
        "(2.0,0.0,4.0)",
        "(32.0,4.0,50.0)",
        "(32.0,34.0,50.0)",
        "(62.0,34.0,50.0)",
        "(62.0,84.0,58.0)",
        "(112.0,84.0,58.0)",
    ];
    for count in [4, 6] {
        let d = longer_plain_polygonal_metadata(count);
        let wire = export(&source(&d)).unwrap();
        let ids = expected[..count]
            .iter()
            .map(|xyz| {
                let found = wire
                    .lines()
                    .find(|l| l.ends_with(&format!("=IFCCARTESIANPOINT({xyz});")))
                    .unwrap();
                found.split_once('=').unwrap().0.to_string()
            })
            .collect::<Vec<_>>();
        let directrix_suffix = format!("=IFCPOLYLINE(({}));", ids.join(","));
        let line = wire
            .lines()
            .find(|l| l.ends_with(&directrix_suffix))
            .unwrap();
        let path = line.split_once('=').unwrap().0;
        let sweep = wire
            .lines()
            .find(|l| {
                l.ends_with(&format!(
                    "=IFCSWEPTDISKSOLIDPOLYGONAL({path},8.0,4.25,$,$,$);"
                ))
            })
            .unwrap()
            .split_once('=')
            .unwrap()
            .0;
        assert!(wire.contains(&format!(",'Reference','AdvancedSweptSolid',({sweep}));")));
        assert!(wire.contains("'Axis','Curve3D'"));
        assert_eq!(wire.matches("=IFCRELNESTS(").count(), 1);
        assert_eq!(wire.matches("=IFCDISTRIBUTIONPORT(").count(), 1);
        assert!(!wire.contains("IFCINDEXEDPOLYCURVE"));
    }
}

#[test]
fn refuses_any_lossy_later_plain_coordinate_while_raw_behavior_remains_available() {
    let m = longer_plain_polygonal_metadata(6);
    for (before, after, at) in [
        (
            "[62,34,50]",
            "[62.0000000000000000001,34,50]",
            "ifc_records[5].fields.Coordinates[0]",
        ),
        (
            "[112,84,58]",
            "[112,84,58.0000000000000000001]",
            "ifc_records[7].fields.Coordinates[2]",
        ),
    ] {
        let rejected = export(&source(&m).replace(before, after)).unwrap_err();
        assert!(
            rejected.contains(at) && rejected.contains("without changing its value"),
            "{rejected}"
        );
    }
    let mut raw = m;
    raw["objects"][0]["reference_swept_disk_solid"] = Value::Null;
    let wire = export(&source(&raw).replace("[112,84,58]", "[112,84,58.0000000000000000001]"))
        .expect("legacy raw writer remains available");
    assert!(wire.contains("(112.0,84.0,58.0)"));
    assert!(!wire.contains("'AdvancedSweptSolid'"));
}

#[test]
fn checks_only_authored_shape_and_open_path_at_later_plain_vertices() {
    let source_data = longer_plain_polygonal_metadata(6);
    for (point, want) in [
        (json!([62, 84, 58]), "consecutive Directrix points coincide"),
        (
            json!([2, 0, 4]),
            "plain Directrix repeats a vertex or closes the open path",
        ),
        (
            json!([2.000001, 0, 4]),
            "plain Directrix repeats a vertex or closes the open path",
        ),
        (json!([112, 84]), "three finite coordinates"),
    ] {
        let mut d = source_data.clone();
        d["ifc_records"][7]["fields"]["Coordinates"] = point;
        let error = export(&source(&d)).unwrap_err();
        assert!(
            error.contains("Points[5]") && error.contains(want),
            "{error}"
        );
    }
    let mut d = source_data;
    d["ifc_records"][1]["fields"]["Points"][5] = json!({"ref":"missing-later-point"});
    let error = export(&source(&d)).unwrap_err();
    assert!(
        error.contains("Points[5]") && error.contains("missing-later-point"),
        "{error}"
    );
}

fn indexed_filleted_metadata(fillet: Value) -> Value {
    let mut m = indexed_polygonal_metadata();
    m["ifc_records"][0]["fields"]["Radius"] = json!(6.125);
    m["ifc_records"][0]["fields"]["FilletRadius"] = fillet;
    m["ifc_records"][2]["fields"]["CoordList"] =
        json!([[-20, 2, 4], [-2, 26, 4], [-2, 26, 24], [16, 50, 24]]);
    m["ifc_records"][2]["fields"]["TagList"] = json!(["start", "turn A", "turn B", "end"]);
    m
}

#[test]
fn attaches_supplied_indexed_fillets_and_preserves_wire_records_in_place() {
    for (fillet, token, flag, null_segments) in [
        (6.125, "6.125", Some(false), false),
        (9.125, "9.125", None, true),
        (10.0, "10.0", None, false),
    ] {
        let mut m = indexed_filleted_metadata(json!(fillet));
        let c = m["ifc_records"][1]["fields"].as_object_mut().unwrap();
        if flag.is_none() {
            if null_segments {
                c.insert("SelfIntersect".into(), Value::Null);
            } else {
                c.remove("SelfIntersect");
            }
        }
        if null_segments {
            c.insert("Segments".into(), Value::Null);
        }
        let wire = export(&source(&m)).expect("authored implicit indexed fillet");
        let disk = wire
            .lines()
            .find(|row| row.contains("=IFCSWEPTDISKSOLIDPOLYGONAL("))
            .unwrap();
        let (id, fields) = disk.split_once("=IFCSWEPTDISKSOLIDPOLYGONAL(").unwrap();
        let path = fields.split(',').next().unwrap();
        let curve = wire
            .lines()
            .find(|row| row.starts_with(&format!("{path}=IFCINDEXEDPOLYCURVE(")))
            .unwrap();
        let coord_record = curve.split_once('(').unwrap().1.split(',').next().unwrap();
        let expected = if flag.is_some() { ",$,.F.);" } else { ",$,$);" };
        assert!(curve.ends_with(expected), "{curve}");
        assert!(disk.ends_with(&format!(",6.125,4.25,$,$,{token});")));
        assert!(wire.contains(&format!(",'Reference','AdvancedSweptSolid',({id}));")));
        assert!(wire.contains(&format!("{coord_record}=IFCCARTESIANPOINTLIST3D(((-20.0,2.0,4.0),(-2.0,26.0,4.0),(-2.0,26.0,24.0),(16.0,50.0,24.0)),('start','turn A','turn B','end'));")));
        assert!(!wire.contains("IFCLINEINDEX("));
        assert!(!wire.contains("IFCARCINDEX("));
        assert!(wire.contains("'Axis','Curve3D'"));
        assert_eq!(wire.matches("=IFCDISTRIBUTIONPORT(").count(), 1);
    }
}

#[test]
fn checks_separate_formal_and_exact_indexed_radius_limits() {
    for (fillet, hint) in [
        (json!(-1), "IfcNonNegativeLengthMeasure"),
        (json!("9.125"), "IfcNonNegativeLengthMeasure"),
        (json!(6), "CorrectRadii"),
        (
            json!(10.125),
            "half the inner segment length at Directrix segment 1",
        ),
    ] {
        let error = export(&source(&indexed_filleted_metadata(fillet))).unwrap_err();
        assert!(
            error.contains("reference_swept_disk_solid.FilletRadius") && error.contains(hint),
            "{error}"
        );
    }
    for (index, point, segment) in [(0, json!([-8, 18, 4]), 0), (3, json!([4, 34, 24]), 2)] {
        let mut m = indexed_filleted_metadata(json!(10.0));
        m["ifc_records"][2]["fields"]["CoordList"][index] = point;
        assert!(export(&source(&m)).is_ok(), "end equality must pass");
        m["ifc_records"][0]["fields"]["FilletRadius"] = json!(10.125);
        m["ifc_records"][2]["fields"]["CoordList"][2] = json!([-2, 26, 28]);
        if index == 3 {
            m["ifc_records"][2]["fields"]["CoordList"][3] = json!([4, 34, 28]);
        }
        let error = export(&source(&m)).unwrap_err();
        assert!(
            error.contains(&format!(
                "indexed polygonal Reference attachment requires FilletRadius <= the end segment length at Directrix segment {segment}"
            )) && !error.contains("§8.8.3.44.1"),
            "{error}"
        );
    }
    let mut m = indexed_filleted_metadata(json!(10.0));
    // Decimal cancellation: the signed coordinates are 20 apart in IFC units.
    for (i, z) in [(0, -5.3), (1, -5.3), (2, 14.7), (3, 14.7)] {
        m["ifc_records"][2]["fields"]["CoordList"][i][2] = json!(z);
    }
    assert!(export(&source(&m)).is_ok());
    m["ifc_records"][2]["fields"]["CoordList"][2][2] = json!(14.699_999_999_999_998);
    let error = export(&source(&m)).unwrap_err();
    assert!(
        error.contains("indexed polygonal Reference attachment requires FilletRadius <= half the inner segment length")
            && !error.contains("§8.8.3.44.1"),
        "{error}"
    );
}

#[test]
fn two_point_indexed_attachment_does_not_invent_a_turn() {
    let mut m = indexed_filleted_metadata(json!(10.0));
    m["ifc_records"][2]["fields"]["CoordList"] = json!([[0, 0, 0], [6, 8, 0]]);
    m["ifc_records"][2]["fields"]["TagList"] = json!(["start", "end"]);
    let wire = export(&source(&m)).expect("one supplied straight segment at equality");
    assert!(wire.contains(",6.125,4.25,$,$,10.0);"));
    assert!(wire.contains("((0.0,0.0,0.0),(6.0,8.0,0.0)),('start','end')"));
    assert!(!wire.contains("IFCARCINDEX("));
    m["ifc_records"][0]["fields"]["FilletRadius"] = json!(10.125);
    let error = export(&source(&m)).unwrap_err();
    assert!(
        error.contains("the end segment length at Directrix segment 0"),
        "{error}"
    );
}

#[test]
fn native_indexed_fillet_guard_keeps_raw_fillet_and_explicit_segments_paths() {
    let mut m = indexed_filleted_metadata(json!(9.125));
    let authored = |m: &Value| {
        source(m).replace(
            r#""FilletRadius":9.125"#,
            r#""FilletRadius":9.1250000000000000001"#,
        )
    };
    let err = export(&authored(&m)).unwrap_err();
    assert!(err.contains("ifc_records[0].fields.FilletRadius: authored decimal cannot be written"));
    m["ifc_records"][1]["fields"]["Segments"] = json!([{"as":"IfcLineIndex","value":[1,2,3,4]}]);
    let err = export(&source(&m)).unwrap_err();
    assert!(err.contains("DirectrixIsPolyline"));
    m["objects"][0]["reference_swept_disk_solid"] = Value::Null;
    let raw = export(&authored(&m)).expect("unmodified raw record route");
    assert!(raw.contains(",6.125,4.25,$,$,9.125);"));
    assert!(raw.contains("IFCLINEINDEX("));
    assert!(!raw.contains("'Reference','AdvancedSweptSolid'"));
}

#[test]
fn checks_seeded_rotated_indexed_inner_lengths_without_resampling() {
    let mut state = 0x7f35_u32;
    for _ in 0..12 {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let unit = (2 + (state % 7)) as f64;
        let mut m = indexed_filleted_metadata(json!(2.5 * unit));
        let c = m["ifc_records"].as_array_mut().unwrap();
        c[0]["fields"]["Radius"] = json!(unit);
        c[0]["fields"]["InnerRadius"] = json!(0.5 * unit);
        c[2]["fields"]["CoordList"] = json!([
            [-30, -10, 15],
            [-30, -10, -15],
            [-30.0 + 3.0 * unit, -10.0 + 4.0 * unit, -15],
            [-30.0 + 3.0 * unit, -10.0 + 4.0 * unit, -45]
        ]);
        assert!(export(&source(&m)).is_ok());
        m["ifc_records"][0]["fields"]["FilletRadius"] = json!(2.5 * unit + 0.125);
        assert!(export(&source(&m))
            .unwrap_err()
            .contains("half the inner segment length"));
    }
}

fn parameter_trimmed_line() -> Value {
    let mut m = metadata();
    let rows = m["ifc_records"].as_array_mut().unwrap();
    rows.truncate(1);
    rows.extend([
        json!({"entity":"IfcTrimmedCurve","key":"path","fields":{
            "BasisCurve":{"ref":"basis"},
            "Trim1":[{"as":"IfcParameterValue","value":-0.25}],
            "Trim2":[{"as":"IfcParameterValue","value":1.75}],
            "SenseAgreement":true,"MasterRepresentation":"PARAMETER"
        }}),
        json!({"entity":"IfcLine","key":"basis","fields":{
            "Pnt":{"ref":"anchor"},"Dir":{"ref":"vector"}
        }}),
        json!({"entity":"IfcCartesianPoint","key":"anchor","fields":{"Coordinates":[2,0,4]}}),
        json!({"entity":"IfcVector","key":"vector","fields":{
            "Orientation":{"ref":"direction"},"Magnitude":30
        }}),
        json!({"entity":"IfcDirection","key":"direction","fields":{"DirectionRatios":[3,4,0]}}),
    ]);
    m
}

#[test]
fn attaches_authored_forward_parameter_trimmed_line_to_the_separate_disk_reference() {
    let mut m = parameter_trimmed_line();
    m["ifc_records"][0]["fields"]["StartParam"] = Value::Null;
    m["ifc_records"][0]["fields"]["EndParam"] = Value::Null;
    let spf = export(&source(&m)).unwrap();
    let linked = |id: &str, class: &str| {
        let prefix = format!("{id}={class}(");
        spf.lines()
            .find_map(|row| row.strip_prefix(&prefix))
            .unwrap_or_else(|| panic!("missing row {prefix}"))
    };
    let (disk, args) = spf
        .lines()
        .find(|row| row.contains("=IFCSWEPTDISKSOLID("))
        .unwrap()
        .split_once("=IFCSWEPTDISKSOLID(")
        .unwrap();
    let (curve, radii) = args.split_once(',').unwrap();
    assert_eq!(radii, "8.0,4.25,$,$);");
    let (line, trims) = linked(curve, "IFCTRIMMEDCURVE").split_once(',').unwrap();
    assert_eq!(
        trims,
        "(IFCPARAMETERVALUE(-0.25)),(IFCPARAMETERVALUE(1.75)),.T.,.PARAMETER.);"
    );
    let (anchor, vector) = linked(line, "IFCLINE")
        .trim_end_matches(");")
        .split_once(',')
        .unwrap();
    assert_eq!(linked(anchor, "IFCCARTESIANPOINT"), "(2.0,0.0,4.0));");
    let (direction, magnitude) = linked(vector, "IFCVECTOR").split_once(',').unwrap();
    assert_eq!(magnitude, "30.0);");
    assert_eq!(linked(direction, "IFCDIRECTION"), "(3.0,4.0,0.0));");
    assert!(spf.contains(&format!(",'Reference','AdvancedSweptSolid',({disk}));")));
    assert_eq!(
        spf.matches("'Body','Brep'").count() + spf.matches("'Body','Tessellation'").count(),
        1
    );
    assert_eq!(spf.matches("'Axis','Curve3D'").count(), 1);
    assert_eq!(spf.matches("=IFCDISTRIBUTIONPORT(").count(), 1);
    assert_eq!(spf.matches("=IFCRELNESTS(").count(), 1);

    m["objects"][0]["reference_swept_disk_solid"] = Value::Null;
    let unattached = export(&source(&m)).unwrap();
    assert_eq!(unattached.matches("=IFCTRIMMEDCURVE(").count(), 1);
    assert!(unattached.contains("IFCPARAMETERVALUE(-0.25)"));
    assert!(!unattached.contains("'AdvancedSweptSolid'"));
}

#[test]
fn uses_exact_signed_trim_order_before_writing_the_bounded_line() {
    let mut m = parameter_trimmed_line();
    let fields = &mut m["ifc_records"][1]["fields"];
    fields["Trim1"][0]["value"] = json!(9_007_199_254_740_992_u64);
    fields["Trim2"][0]["value"] = json!(9_007_199_254_740_993_u64);
    assert!(export(&source(&m)).unwrap().contains(
        "(IFCPARAMETERVALUE(9007199254740992.0)),(IFCPARAMETERVALUE(9007199254740993.0))"
    ));

    let mut m = parameter_trimmed_line();
    m["ifc_records"][1]["fields"]["Trim2"][0]["value"] = json!(-0.25);
    let error = export(&source(&m)).unwrap_err();
    assert!(
        error.contains(".Directrix.Trim2") && error.contains("Trim1 < Trim2"),
        "{error}"
    );

    let text = source(&parameter_trimmed_line())
        .replace("\"value\":1.75", "\"value\":1.7500000000000000001");
    let error = export(&text).unwrap_err();
    assert!(
        error.contains("fields.Trim2[0].value") && error.contains("authored decimal"),
        "{error}"
    );
}

#[test]
fn requires_the_scoped_bounded_line_form_and_preserves_other_raw_trim_selections() {
    for (path, replacement, field, diagnostic) in [
        (
            "/ifc_records/1/fields/MasterRepresentation",
            json!("UNSPECIFIED"),
            ".Directrix.MasterRepresentation",
            "requires PARAMETER",
        ),
        (
            "/ifc_records/1/fields/SenseAgreement",
            json!(false),
            ".Directrix.SenseAgreement",
            "requires true",
        ),
        (
            "/ifc_records/1/fields/Trim1",
            json!([{"as":"IfcParameterValue","value":-0.25},{"ref":"anchor"}]),
            ".Directrix.Trim1",
            "exactly one finite IfcParameterValue",
        ),
        (
            "/ifc_records/1/fields/Trim2/0",
            json!({"ref":"anchor"}),
            ".Directrix.Trim2",
            "exactly one finite IfcParameterValue",
        ),
        (
            "/ifc_records/1/fields/BasisCurve",
            json!({"ref":"anchor"}),
            ".Directrix.BasisCurve",
            "expected authored IfcLine",
        ),
        (
            "/ifc_records/3/fields/Coordinates",
            json!([2, 0]),
            ".Directrix.BasisCurve.Pnt.Coordinates",
            "exactly three finite coordinates",
        ),
        (
            "/ifc_records/4/fields/Magnitude",
            json!(0),
            ".Directrix.BasisCurve.Dir.Magnitude",
            "finite length greater than zero",
        ),
        (
            "/ifc_records/5/fields/DirectionRatios",
            json!([0, 0, 0]),
            ".Directrix.BasisCurve.Dir.Orientation.DirectionRatios",
            "MagnitudeGreaterZero",
        ),
        (
            "/ifc_records/5/fields/DirectionRatios",
            json!([3, 4]),
            ".Directrix.BasisCurve.Dir.Orientation.DirectionRatios",
            "expected 3 finite IfcDirection ratios",
        ),
        (
            "/ifc_records/0/entity",
            json!("IfcSweptDiskSolidPolygonal"),
            ".Directrix",
            "expected authored IfcPolyline or IfcIndexedPolyCurve",
        ),
    ] {
        let mut m = parameter_trimmed_line();
        *m.pointer_mut(path).unwrap() = replacement;
        let error = export(&source(&m)).unwrap_err();
        assert!(
            error.contains(field) && error.contains(diagnostic),
            "{path}: {error}"
        );
    }

    let mut m = parameter_trimmed_line();
    m["objects"][0]["reference_swept_disk_solid"] = Value::Null;
    m["ifc_records"][1]["fields"]["SenseAgreement"] = json!(false);
    assert!(export(&source(&m)).unwrap().contains(",.F.,.PARAMETER.);"));
}

#[test]
fn schema_discovers_the_authored_parameter_only_line_attachment() {
    let schema: Value = serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let description = schema["$defs"]["object"]["properties"]["reference_swept_disk_solid"]
        ["description"]
        .as_str()
        .unwrap();
    for token in [
        "IfcTrimmedCurve on an exact 3D IfcLine",
        "signed IfcParameterValue",
        "Trim1 < Trim2",
        "SenseAgreement true",
        "MasterRepresentation PARAMETER",
        "StartParam and EndParam",
    ] {
        assert!(description.contains(token), "{token}: {description}");
    }
}
