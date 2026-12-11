use serde_json::{json, Value};

pub const RAW_CURVED_VOID_REFUSAL: &str = r#"InnerCurves[0]: reference "contrast-hole" has IFC class IfcEllipse; expected authored IfcPolyline or IfcIndexedPolyCurve"#;

pub fn replace_section_with_raw_curved_void(model: &mut Value) {
    let mut rows: Vec<Value> =
        serde_json::from_str(include_str!("../fixtures/raw-closed-profile-contrast.json"))
            .expect("authored closed 2D raw profile");
    rows[0]["entity"] = json!("IfcArbitraryProfileDefWithVoids");
    rows[0]["fields"]["InnerCurves"] = json!([{"ref": "contrast-hole"}]);
    rows.extend([
        json!({"entity":"IfcCartesianPoint","key":"hole-center","fields":{"Coordinates":[0.125,0.125]}}),
        json!({"entity":"IfcAxis2Placement2D","key":"hole-frame","fields":{"Location":{"ref":"hole-center"}}}),
        // A closed analytic ellipse is valid raw IFC but outside the typed
        // circle extension. This remains the negative typed-route witness.
        json!({"entity":"IfcEllipse","key":"contrast-hole","fields":{"Position":{"ref":"hole-frame"},"SemiAxis1":0.0625,"SemiAxis2":0.03125}}),
    ]);
    let records = model["ifc_records"].as_array_mut().unwrap();
    assert_eq!(records[1]["key"], "section");
    records.splice(1..2, rows);
}
