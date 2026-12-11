use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

const UNIT: &str = "0P00000000000000000001";
const PIPE: &str = "0P00000000000000000002";
const GROUP: &str = "0P00000000000000000020";
const RAW_GROUP: &str = "0P00000000000000000021";
const RAW_MEMBER: &str = "0P00000000000000000003";
const PLAIN: &str = "0P00000000000000000024";
const WEIGHTED: &str = "0P00000000000000000025";

fn scene(factor: Value) -> Value {
    json!({
        "objects":[
            {"id":UNIT,"ifc_class":"IfcHeatExchanger","predefined_type":"PLATE",
             "select":{"kind":"part","name":"exchanger"},"placement":{"origin":[32,80,40]}},
            {"id":PIPE,"ifc_class":"IfcPipeSegment"},
            {"id":GROUP,"ifc_class":"IfcDistributionSystem","predefined_type":"HEATING"}
        ],
        "relationships":[
            {"id":PLAIN,"kind":"groups","relating_id":GROUP,"related_ids":[PIPE]},
            {"id":WEIGHTED,"kind":"groups_by_factor","relating_id":GROUP,"related_ids":[UNIT],"factor":factor}
        ]
    })
}

fn export(data: Value) -> Result<String, String> {
    export_json(&data.to_string())
}

fn export_json(json: &str) -> Result<String, String> {
    let source = format!(
        "units(\"mm\")\nexchanger=box(64,48,32,at=(32,80,40))\n# sculta-ifc:begin v1\n# {json}\n# sculta-ifc:end\n"
    );
    let model = parse_model_data(&source).map_err(|why| why.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|why| why.to_string())?;
    export_scene_ifc_with_data(&scene, &model, "weighted-groups.ifc")
        .map(|wire| String::from_utf8(wire).expect("IFC writer UTF-8 output"))
        .map_err(|why| why.to_string())
}

fn row<'a>(wire: &'a str, kind: &str, guid: &str) -> &'a str {
    let prefix = format!("={kind}('{guid}',");
    let mut rows = wire.lines().filter(|l| l.contains(&prefix));
    let found = rows.next().expect("expected authored IFC row");
    assert!(rows.next().is_none(), "duplicate {guid}");
    found
}

fn step(line: &str) -> &str {
    line.split_once('=').expect("STEP row").0
}

#[test]
fn explicit_roles_and_independent_ratios_do_not_change_plain_group_assignment() {
    for (value, token) in [(0.0, "0.0"), (-0.375, "-0.375"), (2.5, "2.5")] {
        let wire = export(scene(json!(value))).expect("authored factor");
        let g = step(row(&wire, "IFCDISTRIBUTIONSYSTEM", GROUP));
        let p = step(row(&wire, "IFCPIPESEGMENT", PIPE));
        let u = step(row(&wire, "IFCHEATEXCHANGER", UNIT));
        let weighted = row(&wire, "IFCRELASSIGNSTOGROUPBYFACTOR", WEIGHTED);
        assert!(
            weighted.ends_with(&format!(",({u}),$,{g},{token});")),
            "{weighted}"
        );
        let plain = row(&wire, "IFCRELASSIGNSTOGROUP", PLAIN);
        assert!(plain.ends_with(&format!(",({p}),$,{g});")), "{plain}");
        assert_eq!(wire.matches("=IFCRELASSIGNSTOGROUPBYFACTOR(").count(), 1);
    }
}

#[test]
fn exact_decimal_token_is_preserved_in_step_without_using_binary_float() {
    let base = scene(json!(0.375)).to_string();
    for (literal, token) in [
        ("0.123456789123456789", "0.123456789123456789"),
        ("-123456789123456789.125", "-123456789123456789.125"),
        ("-9e-04", "-9.0E-04"),
    ] {
        let input = base.replace("0.375", literal);
        assert_ne!(input, base);
        let wire = export_json(&input).expect("numeric token stays exact");
        assert!(
            row(&wire, "IFCRELASSIGNSTOGROUPBYFACTOR", WEIGHTED).ends_with(&format!(",{token});"))
        );
    }
}

#[test]
fn missing_null_out_of_scope_and_non_numeric_are_distinct_from_zero() {
    let mut d = scene(json!(0));
    d["relationships"][1]
        .as_object_mut()
        .unwrap()
        .remove("factor");
    assert!(export(d)
        .expect_err("missing factor")
        .contains("explicit factor"));
    for invalid in [Value::Null, json!("0"), json!(true), json!([])] {
        assert!(export(scene(invalid))
            .expect_err("not a JSON number")
            .contains("factor must be a finite JSON number"));
    }
    let mut plain = scene(json!(0));
    plain["relationships"][0]["factor"] = json!(0);
    assert!(export(plain)
        .expect_err("plain group cannot carry factor")
        .contains("only groups_by_factor"));
}

#[test]
fn self_reference_wrong_classes_duplicates_and_empty_sets_fail() {
    let mut d = scene(json!(1));
    d["relationships"][1]["related_ids"] = json!([GROUP]);
    assert!(export(d)
        .expect_err("no self-reference")
        .contains("same object at both endpoints"));
    let mut d = scene(json!(1));
    d["relationships"][1]["relating_id"] = json!(PIPE);
    assert!(export(d).expect_err("not a group").contains("IfcGroup"));
    let mut d = scene(json!(1));
    d["relationships"][1]["related_ids"] = json!([UNIT, UNIT]);
    assert!(export(d)
        .expect_err("duplicate SET member")
        .contains("repeats"));
    let mut d = scene(json!(1));
    d["relationships"][1]["related_ids"] = json!([]);
    assert!(export(d)
        .expect_err("empty SET")
        .contains("cannot be empty"));
    let mut d = scene(json!(1));
    d["relationships"][1]["id"] = json!(PLAIN);
    assert!(export(d)
        .expect_err("duplicate relationship id")
        .contains("duplicate"));
}

#[test]
fn same_explicit_role_can_use_authored_raw_globalids_without_alias_selection() {
    let mut d = scene(json!(0.25));
    d["ifc_records"] = json!([
       {"entity":"IfcGroup","key":"raw-group-label","fields":{"GlobalId":RAW_GROUP,"Name":"existing group"}},
       {"entity":"IfcPipeSegment","key":"raw-member-label","fields":{"GlobalId":RAW_MEMBER,"Name":"existing element"}}
    ]);
    d["relationships"][1]["relating_id"] = json!(RAW_GROUP);
    d["relationships"][1]["related_ids"] = json!([UNIT, RAW_MEMBER]);
    let wire = export(d.clone()).expect("resolve exact IFC global ids");
    let u = step(row(&wire, "IFCHEATEXCHANGER", UNIT));
    let p = step(row(&wire, "IFCPIPESEGMENT", RAW_MEMBER));
    let g = step(row(&wire, "IFCGROUP", RAW_GROUP));
    assert!(row(&wire, "IFCRELASSIGNSTOGROUPBYFACTOR", WEIGHTED)
        .ends_with(&format!(",({u},{p}),$,{g},0.25);")));
    d["relationships"][1]["related_ids"] = json!(["raw-member-label"]);
    assert!(export(d)
        .expect_err("only exact GlobalIds here")
        .contains("unknown identifier"));
}

#[test]
fn raw_scope_uses_ifc_object_definition_not_any_ifc_root() {
    let mut d = scene(json!(1));
    d["ifc_records"] = json!([
        {"entity":"IfcPropertySet","fields":{"GlobalId":RAW_MEMBER,"Name":"not a member",
         "HasProperties":[{"ref":"p"}]}},
        {"entity":"IfcPropertySingleValue","key":"p","fields":{"Name":"metadata"}}
    ]);
    d["relationships"][1]["related_ids"] = json!([RAW_MEMBER]);
    assert!(export(d)
        .expect_err("not an IFC object definition")
        .contains("IfcObjectDefinition"));
}

#[test]
fn compiled_schema_advertises_factor_only_for_the_distinct_relationship() {
    let schema: Value = serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let x = &schema["$defs"]["relationship"];
    assert_eq!(x["properties"]["factor"]["type"], "number");
    assert_eq!(
        x["allOf"][0]["if"]["properties"]["kind"]["const"],
        "groups_by_factor"
    );
    assert_eq!(x["allOf"][0]["then"]["required"], json!(["factor"]));
    assert_eq!(x["allOf"][0]["else"]["not"]["required"], json!(["factor"]));
}
