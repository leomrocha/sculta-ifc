use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

fn source() -> (&'static str, Value) {
    let source = include_str!("fixtures/room-zone-groups/house.sculta");
    let (geometry, annotation) = source.split_once("# sculta-ifc:begin v1\n").unwrap();
    let json = annotation
        .lines()
        .take_while(|line| *line != "# sculta-ifc:end")
        .map(|line| line.strip_prefix("# ").unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    (geometry, serde_json::from_str(&json).unwrap())
}

fn output(data: Value) -> Result<String, String> {
    let (geometry, _) = source();
    let source = format!("{geometry}# sculta-ifc:begin v1\n# {data}\n# sculta-ifc:end\n");
    let data = parse_model_data(&source).map_err(|error| error.to_string())?;
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, &source).map_err(|error| error.to_string())?;
    String::from_utf8(
        export_scene_ifc_with_data(&scene, &data, "room-zone-groups.ifc")
            .map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())
}

fn guid(n: u32) -> String {
    format!("0Z{n:020}")
}

fn record<'a>(spf: &'a str, n: u32, kind: &str) -> (&'a str, &'a str) {
    let prefix = format!("={kind}('{}',", guid(n));
    spf.lines()
        .find_map(|line| line.split_once(&prefix))
        .unwrap_or_else(|| panic!("missing {prefix}"))
}

#[test]
fn emits_two_explicit_groups_without_reparenting_shared_room() {
    let (_, model) = source();
    let spf = output(model).unwrap();
    let (dwelling, first) = record(&spf, 8, "IFCZONE");
    let (activity, second) = record(&spf, 9, "IFCZONE");
    assert_eq!(
        first,
        "$,'Dwelling',$,'Apartment','Dwelling room allocation');"
    );
    assert_eq!(second, "$,'Activity',$,'Use group',$);");
    let (living, _) = record(&spf, 4, "IFCSPACE");
    let (kitchen, _) = record(&spf, 5, "IFCSPACE");
    let (studio, _) = record(&spf, 6, "IFCSPACE");
    assert_eq!(
        record(&spf, 20, "IFCRELASSIGNSTOGROUP").1,
        format!("$,$,$,({living},{kitchen}),$,{dwelling});")
    );
    assert_eq!(
        record(&spf, 21, "IFCRELASSIGNSTOGROUP").1,
        format!("$,$,$,({kitchen},{studio}),$,{activity});")
    );
    let (storey, _) = record(&spf, 3, "IFCBUILDINGSTOREY");
    assert_eq!(
        record(&spf, 17, "IFCRELAGGREGATES").1,
        format!("$,$,$,{storey},({living},{kitchen},{studio}));")
    );
    assert_eq!(spf.matches("=IFCZONE(").count(), 2);
    assert_eq!(spf.matches("=IFCSPATIALZONE(").count(), 1);
    assert_eq!(spf.matches("=IFCRELASSIGNSTOGROUP(").count(), 3);
    assert_eq!(spf.matches(",'Body','Tessellation',").count(), 4);
}

#[test]
fn keeps_literal_empty_labels_and_does_not_invent_members() {
    let (_, mut model) = source();
    model["objects"][8]["long_name"] = json!("");
    model["relationships"].as_array_mut().unwrap().pop();
    let spf = output(model).unwrap();
    assert_eq!(
        record(&spf, 9, "IFCZONE").1,
        "$,'Activity',$,'Use group','');"
    );
    assert_eq!(spf.matches("=IFCRELASSIGNSTOGROUP(").count(), 2);
    assert!(!spf.contains(&format!("=IFCRELASSIGNSTOGROUP('{}',", guid(21))));
    assert_eq!(spf.matches(",'Body','Tessellation',").count(), 4);
}

#[test]
fn accepts_acyclic_zone_and_spatial_zone_members_in_separate_lists() {
    let (_, mut model) = source();
    let obj = model["objects"].as_array_mut().unwrap();
    obj.push(json!({"id":guid(12),"ifc_class":"IfcZone","long_name":" Étage "}));
    model["relationships"][5]["related_ids"] =
        json!([guid(4), guid(5), guid(9), guid(11), guid(12)]);
    model["relationships"][6]["related_ids"] = json!([guid(5), guid(6), guid(12)]);
    model["relationships"].as_array_mut().unwrap().push(json!({
        "id":guid(23),"kind":"groups","relating_id":guid(8),"related_ids":[guid(6)]
    }));
    let spf = output(model).unwrap();
    let (child, _) = record(&spf, 12, "IFCZONE");
    let (spatial, _) = record(&spf, 11, "IFCSPATIALZONE");
    assert!(record(&spf, 20, "IFCRELASSIGNSTOGROUP")
        .1
        .contains(&format!("{spatial},{child}")));
    assert!(record(&spf, 21, "IFCRELASSIGNSTOGROUP").1.contains(child));
    record(&spf, 23, "IFCRELASSIGNSTOGROUP");
}

#[test]
fn rejects_incompatible_zone_members_and_long_names() {
    let (_, model) = source();
    let mut wrong = model.clone();
    wrong["relationships"][5]["related_ids"][0] = json!(guid(7));
    let err = output(wrong).unwrap_err();
    assert!(err.contains("relationships[5].related_ids[0]"), "{err}");
    assert!(err.contains("IfcZone.WR1"), "{err}");
    let mut name = model.clone();
    name["objects"][8]["long_name"] = json!("é".repeat(256));
    let err = output(name).unwrap_err();
    assert!(
        err.contains("objects[8].long_name: IfcLabel allows at most 255 characters"),
        "{err}"
    );
    let mut location = model;
    location["objects"][8]["placement"] = json!({"origin":[0,0,0]});
    let err = output(location).unwrap_err();
    assert!(
        err.contains("an IFC group/system has no placement or shape"),
        "{err}"
    );
}

#[test]
fn rejects_only_actual_self_or_indirect_zone_cycles() {
    let (_, model) = source();
    let mut same = model.clone();
    same["relationships"][5]["related_ids"][0] = json!(guid(8));
    let err = output(same).unwrap_err();
    assert!(err.contains("same object at both endpoints"), "{err}");
    let mut looped = model;
    looped["relationships"][5]["related_ids"][0] = json!(guid(9));
    looped["relationships"][6]["related_ids"][0] = json!(guid(8));
    let err = output(looped).unwrap_err();
    assert!(err.contains("IfcZone grouping contains a cycle"), "{err}");
}
