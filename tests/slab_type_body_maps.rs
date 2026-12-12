use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const SOURCE: &str = include_str!("fixtures/slab-type-body-map/model.sculta");
const START: &str = "# sculta-ifc:begin v1\n";
const END: &str = "# sculta-ifc:end";
const FIRST: &str = "0P00000000000000000007";
const SECOND: &str = "0P00000000000000000008";
const STOCK: &str = "0P00000000000000000006";
const PATH: &str = "types[0].body_map_from_occurrence";
const INSTANCE: &str =
    "inst(panel_stock,at=[(3,1,.5),(6,2,3.375)],name=\"panel\",group=\"building/repeated-floor-panels\")";
const DIRECT: &str = "plain_panel=box(1.5,.75,.25,z0=0) | move(3,1,.5)\ninst(panel_stock,at=[(6,2,3.375)],name=\"panel\",group=\"building/repeated-floor-panels\")";

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let p = std::env::temp_dir().join(format!(
            "sculta-slab-type-map-{}-{stamp}",
            std::process::id()
        ));
        std::fs::create_dir(&p).expect("create test scratch");
        Self(p)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(format!("{name}.ifc"))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn model() -> (&'static str, Value) {
    fixture(SOURCE)
}

fn fixture(source: &'static str) -> (&'static str, Value) {
    let (scene, comments) = source.split_once(START).expect("fixture metadata header");
    let payload = comments
        .lines()
        .take_while(|line| *line != END)
        .map(|line| line.strip_prefix("# ").expect("fixture metadata row"))
        .collect::<Vec<_>>()
        .join("\n");
    (scene, serde_json::from_str(&payload).expect("fixture JSON"))
}

fn omit(v: &mut Value) {
    v["types"][0]
        .as_object_mut()
        .expect("type record")
        .remove("body_map_from_occurrence");
}

fn occurrence_mut<'a>(v: &'a mut Value, id: &str) -> &'a mut Value {
    v["objects"]
        .as_array_mut()
        .expect("authored occurrences")
        .iter_mut()
        .find(|obj| obj["id"] == id)
        .expect("existing occurrence")
}

fn run(scene: &str, data: &Value, out: &Path) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sculta-ifc"))
        .args(["export", "--script", "-", "--out"])
        .arg(out)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run actual exporter");
    let source = format!("{scene}{START}# {data}\n{END}\n");
    child
        .stdin
        .take()
        .expect("open exporter stdin")
        .write_all(source.as_bytes())
        .expect("write exporter stdin");
    child.wait_with_output().expect("wait for actual exporter")
}

fn succeeds(scene: &str, data: &Value, out: &Path) -> String {
    let output = run(scene, data, out);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::read_to_string(out).expect("exported IFC")
}

fn refuses(scene: &str, data: &Value, out: &Path, reason: &str) {
    refuses_at(scene, data, out, PATH, reason);
}

fn refuses_at(scene: &str, data: &Value, out: &Path, path: &str, reason: &str) {
    for sentinel in [None, Some(b"preserve pre-existing file\n")] {
        if let Some(bytes) = sentinel {
            std::fs::write(out, bytes).expect("write test sentinel");
        }
        let output = run(scene, data, out);
        let diagnostic = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success() && diagnostic.contains(path) && diagnostic.contains(reason),
            "{reason}: {diagnostic}"
        );
        if let Some(bytes) = sentinel {
            assert_eq!(
                std::fs::read(out).expect("existing output"),
                bytes.as_slice()
            );
        } else {
            assert!(!out.exists());
        }
    }
}

fn entries(wire: &str) -> Vec<String> {
    wire.split_once("\nDATA;\n")
        .expect("STEP DATA section")
        .1
        .lines()
        .map(|line| {
            let root = line.split_once("('").and_then(|(head, raw)| {
                raw.split_once('\'')
                    .map(|(value, tail)| (head, value, tail))
            });
            if let Some((head, _, tail)) = root.filter(|(_, value, _)| {
                let authored = value.strip_prefix("0P").is_some_and(|suffix| {
                    suffix.len() == 20 && suffix.bytes().all(|b| b.is_ascii_digit())
                });
                value.len() == 22
                    && value
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$'))
                    && !authored
            }) {
                return format!("{head}('<GENERATED>'{tail}");
            }
            line.to_owned()
        })
        .collect()
}

fn type_record(wire: &str) -> &str {
    wire.lines()
        .find(|line| line.contains("=IFCSLABTYPE('0P00000000000000000030'"))
        .expect("authored native IfcSlabType")
}

fn map_slot(wire: &str) -> &str {
    type_record(wire)
        .split(',')
        .nth(6)
        .expect("RepresentationMaps slot")
}

#[test]
fn attaches_the_existing_map_only_in_the_authored_type_slot() {
    let dir = Scratch::new();
    let (scene, mut data) = model();
    let before = succeeds(scene, &data, &dir.file("first"));
    let map = map_slot(&before)
        .strip_prefix('(')
        .and_then(|inner| inner.strip_suffix(')'))
        .expect("one supplied map in the type");
    assert!(map.starts_with('#'));
    assert_eq!(
        before
            .matches(&format!("{map}=IFCREPRESENTATIONMAP("))
            .count(),
        1
    );
    assert_eq!(before.matches("=IFCREPRESENTATIONMAP(").count(), 1);
    assert_eq!(before.matches(&format!("=IFCMAPPEDITEM({map},")).count(), 2);

    data["types"][0]["body_map_from_occurrence"] = json!(SECOND);
    let second = succeeds(scene, &data, &dir.file("second"));
    assert_eq!(entries(&before), entries(&second));

    omit(&mut data);
    let after = succeeds(scene, &data, &dir.file("omit"));
    assert_eq!(map_slot(&after), "$");
    assert_eq!(
        entries(&before.replace(type_record(&before), type_record(&after))),
        entries(&after)
    );
}

#[test]
fn omission_and_null_keep_the_type_map_unset_without_removing_mapped_bodies() {
    let dir = Scratch::new();
    let (scene, mut data) = model();
    omit(&mut data);
    let none = succeeds(scene, &data, &dir.file("absent"));
    data["types"][0]["body_map_from_occurrence"] = Value::Null;
    let null = succeeds(scene, &data, &dir.file("null"));
    assert_eq!(entries(&none), entries(&null));
    assert_eq!(map_slot(&none), "$");
    assert_eq!(none.matches("=IFCREPRESENTATIONMAP(").count(), 1);
    assert_eq!(none.matches("=IFCMAPPEDITEM(").count(), 2);
}

#[test]
fn refuses_another_map_identity_without_rejecting_the_ordinary_omitted_path() {
    let dir = Scratch::new();
    let (scene, mut data) = model();
    occurrence_mut(&mut data, SECOND)["placement"]["rotation_deg"] = json!(180);
    refuses(
        scene,
        &data,
        &dir.file("different"),
        "must already use the same native Body map",
    );
    omit(&mut data);
    let legacy = succeeds(scene, &data, &dir.file("different-unbound"));
    assert_eq!(map_slot(&legacy), "$");
    assert_eq!(legacy.matches("=IFCREPRESENTATIONMAP(").count(), 2);
}

#[test]
fn ordinary_direct_body_stays_exportable_but_has_no_map_to_attach() {
    let dir = Scratch::new();
    let (scene, mut data) = model();
    assert!(scene.contains(INSTANCE));
    let scene = scene.replace(INSTANCE, DIRECT);
    occurrence_mut(&mut data, FIRST)["select"] = json!({"kind":"part","name":"plain_panel"});
    occurrence_mut(&mut data, SECOND)["select"]["name"] = json!("panel");
    refuses(
        &scene,
        &data,
        &dir.file("direct"),
        "has no existing native mapped Body",
    );
    omit(&mut data);
    let legacy = succeeds(&scene, &data, &dir.file("direct-unbound"));
    assert_eq!(map_slot(&legacy), "$");
    assert_eq!(legacy.matches("=IFCREPRESENTATIONMAP(").count(), 1);
    assert_eq!(legacy.matches("=IFCMAPPEDITEM(").count(), 1);
}

#[test]
fn validates_authored_member_and_preserves_a_non_slab_class_gate() {
    let dir = Scratch::new();
    let (scene, mut data) = model();
    data["types"][0]["body_map_from_occurrence"] = json!(STOCK);
    refuses(
        scene,
        &data,
        &dir.file("unassigned"),
        "must be an authored member of occurrence_ids",
    );
    data["types"][0]["body_map_from_occurrence"] = json!(FIRST);
    data["types"][0]["ifc_class"] = json!("IfcWallType");
    refuses(
        scene,
        &data,
        &dir.file("unsupported-wall"),
        "support this Body map binding",
    );
}

fn roof_model() -> (&'static str, Value) {
    fixture(include_str!("fixtures/roof-type-body-map/model.sculta"))
}

fn roof_type_record(wire: &str) -> &str {
    wire.lines()
        .find(|line| line.contains("=IFCROOFTYPE('0P00000000000000000030'"))
        .expect("authored native IfcRoofType")
}

fn roof_map_slot(wire: &str) -> &str {
    roof_type_record(wire)
        .split(',')
        .nth(6)
        .expect("roof RepresentationMaps slot")
}

#[test]
fn roof_explicitly_links_only_the_already_shared_map() {
    let dir = Scratch::new();
    let (scene, mut data) = roof_model();
    let first = succeeds(scene, &data, &dir.file("roof-first"));
    let map = roof_map_slot(&first)
        .strip_prefix('(')
        .and_then(|value| value.strip_suffix(')'))
        .expect("one exact roof map binding");
    assert_eq!(
        first
            .matches(&format!("{map}=IFCREPRESENTATIONMAP("))
            .count(),
        1
    );
    assert_eq!(first.matches("=IFCREPRESENTATIONMAP(").count(), 1);
    assert_eq!(first.matches(&format!("=IFCMAPPEDITEM({map},")).count(), 2);

    data["types"][0]["body_map_from_occurrence"] = json!(SECOND);
    let second = succeeds(scene, &data, &dir.file("roof-second"));
    assert_eq!(entries(&first), entries(&second));

    omit(&mut data);
    let omitted = succeeds(scene, &data, &dir.file("roof-omitted"));
    assert_eq!(roof_map_slot(&omitted), "$");
    assert_eq!(
        entries(&first.replace(roof_type_record(&first), roof_type_record(&omitted))),
        entries(&omitted)
    );
    data["types"][0]["body_map_from_occurrence"] = Value::Null;
    let null = succeeds(scene, &data, &dir.file("roof-null"));
    assert_eq!(entries(&omitted), entries(&null));
}

#[test]
fn roof_map_refuses_a_distinct_resource_without_forcing_an_omitted_binding() {
    let dir = Scratch::new();
    let (scene, mut data) = roof_model();
    occurrence_mut(&mut data, SECOND)["placement"]["rotation_deg"] = json!(180);
    refuses(
        scene,
        &data,
        &dir.file("roof-different-map"),
        "must already use the same native Body map",
    );
    omit(&mut data);
    let legacy = succeeds(scene, &data, &dir.file("roof-different-legacy"));
    assert_eq!(roof_map_slot(&legacy), "$");
    assert_eq!(legacy.matches("=IFCREPRESENTATIONMAP(").count(), 2);
}

#[test]
fn roof_map_cannot_be_inferred_from_an_ordinary_direct_body() {
    let dir = Scratch::new();
    let (scene, mut data) = roof_model();
    let authored = "inst(panel_stock,at=[(3,1,2.5),(6,2,3.375)],name=\"panel\",group=\"building/repeated-floor-panels\")";
    let direct = "plain_roof=box(1.5,.75,.25,z0=0) | move(3,1,2.5)\ninst(panel_stock,at=[(6,2,3.375)],name=\"panel\",group=\"building/repeated-floor-panels\")";
    assert!(scene.contains(authored));
    let scene = scene.replace(authored, direct);
    occurrence_mut(&mut data, FIRST)["select"] = json!({"kind":"part","name":"plain_roof"});
    occurrence_mut(&mut data, SECOND)["select"]["name"] = json!("panel");
    refuses(
        &scene,
        &data,
        &dir.file("roof-direct-map"),
        "has no existing native mapped Body",
    );
    omit(&mut data);
    let direct_export = succeeds(&scene, &data, &dir.file("roof-direct-unbound"));
    assert_eq!(roof_map_slot(&direct_export), "$");
    assert_eq!(direct_export.matches("=IFCMAPPEDITEM(").count(), 1);
}

#[test]
fn roof_map_requires_an_explicit_assigned_member_and_is_discoverable() {
    let dir = Scratch::new();
    let (scene, mut data) = roof_model();
    data["types"][0]["body_map_from_occurrence"] = json!(STOCK);
    refuses(
        scene,
        &data,
        &dir.file("roof-unassigned-stock"),
        "must be an authored member of occurrence_ids",
    );
    let schema: Value = serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let ty = &schema["$defs"]["typeAssignment"];
    assert!(ty["properties"]["body_map_from_occurrence"]["description"]
        .as_str()
        .unwrap()
        .contains("IfcRoof"));
    assert!(ty["allOf"][0]["then"]["properties"]["ifc_class"]["pattern"]
        .as_str()
        .unwrap()
        .contains("[Rr][Oo][Oo][Ff]"));
}

const ROOF_TYPE: &str = "0P00000000000000000030";
const ROOF_LINK: &str = "0P00000000000000000031";
const ROOF_TABLE: &str = "6.1.3.31.E";
const ROOF_LABELS: &[&str] = &[
    "BARREL_ROOF",
    "BUTTERFLY_ROOF",
    "DOME_ROOF",
    "FLAT_ROOF",
    "FREEFORM",
    "GABLE_ROOF",
    "GAMBREL_ROOF",
    "HIPPED_GABLE_ROOF",
    "HIP_ROOF",
    "MANSARD_ROOF",
    "PAVILION_ROOF",
    "RAINBOW_ROOF",
    "SHED_ROOF",
    "USERDEFINED",
    "NOTDEFINED",
];

fn roof_root<'a>(wire: &'a str, kind: &str, id: &str) -> &'a str {
    let token = format!("={kind}('{id}',");
    let mut results = wire.lines().filter(|line| line.contains(&token));
    let row = results.next().expect("authored roof IFC record");
    assert!(results.next().is_none(), "duplicate authored IFC ID {id}");
    row
}

fn raw_roof_binding(kind: &str, label: &str) -> Value {
    json!([
        {"entity":kind,"key":"authored-roof-type","fields":{
            "GlobalId":ROOF_TYPE,"Name":"Authored roof type","PredefinedType":label}},
        {"entity":"IfcRelDefinesByType","fields":{"GlobalId":ROOF_LINK,
            "RelatingType":{"ref":"authored-roof-type"},"RelatedObjects":[{"ref":FIRST},{"ref":SECOND}]}}
    ])
}

#[test]
fn assigned_roofs_use_the_authored_classification_and_keep_the_existing_body_map() {
    let dir = Scratch::new();
    let (scene, mut data) = roof_model();
    let absent = succeeds(scene, &data, &dir.file("roof-typed-absent"));
    occurrence_mut(&mut data, FIRST)["predefined_type"] = Value::Null;
    let null = succeeds(scene, &data, &dir.file("roof-typed-null"));
    assert_eq!(entries(&absent), entries(&null));
    for raw in [false, true] {
        let wire = if raw {
            data["types"] = json!([]);
            data["ifc_records"] = raw_roof_binding("IfcRoofType", "FLAT_ROOF");
            succeeds(scene, &data, &dir.file("roof-typed-raw"))
        } else {
            absent.clone()
        };
        let first = roof_root(&wire, "IFCROOF", FIRST);
        let second = roof_root(&wire, "IFCROOF", SECOND);
        let ty = roof_root(&wire, "IFCROOFTYPE", ROOF_TYPE);
        assert!(first.ends_with(",$);") && second.ends_with(",$);"));
        assert!(roof_root(&wire, "IFCROOF", STOCK).ends_with(",.FLAT_ROOF.);"));
        assert!(ty.ends_with(",.FLAT_ROOF.);"));
        let first_id = first.split('=').next().unwrap();
        let second_id = second.split('=').next().unwrap();
        let type_id = ty.split('=').next().unwrap();
        assert!(roof_root(&wire, "IFCRELDEFINESBYTYPE", ROOF_LINK)
            .ends_with(&format!(",({first_id},{second_id}),{type_id});")));
        let slot = roof_map_slot(&wire);
        if raw {
            assert_eq!(slot, "$");
        } else {
            assert!(slot.starts_with("(#") && slot.ends_with(')'));
        }
        assert_eq!(wire.matches("=IFCREPRESENTATIONMAP(").count(), 1);
        assert_eq!(wire.matches("=IFCMAPPEDITEM(").count(), 2);
    }
}

#[test]
fn standalone_roofs_and_standalone_types_preserve_each_authored_enum() {
    let dir = Scratch::new();
    let (scene, mut data) = roof_model();
    data["types"][0]["occurrence_ids"] = json!([]);
    data["types"][0]["relationship_id"] = Value::Null;
    omit(&mut data);
    for label in ROOF_LABELS {
        data["types"][0]["predefined_type"] = json!(label);
        occurrence_mut(&mut data, FIRST)["predefined_type"] = json!(label);
        if *label == "USERDEFINED" {
            data["types"][0]["element_type"] = json!("Authored roof type label");
            occurrence_mut(&mut data, FIRST)["object_type"] = json!("Authored roof label");
        } else {
            data["types"][0]["element_type"] = Value::Null;
            occurrence_mut(&mut data, FIRST)["object_type"] = Value::Null;
        }
        let wire = succeeds(scene, &data, &dir.file(label));
        let occurrence = roof_root(&wire, "IFCROOF", FIRST);
        let ty = roof_root(&wire, "IFCROOFTYPE", ROOF_TYPE);
        assert!(occurrence.ends_with(&format!(",.{label}.);")));
        assert!(ty.ends_with(&format!(",.{label}.);")));
        assert!(!wire.contains("=IFCRELDEFINESBYTYPE("));
        if *label == "USERDEFINED" {
            assert!(occurrence.contains("'Authored roof label'"));
            assert!(ty.contains("'Authored roof type label'"));
        }
    }
}

#[test]
fn assigned_roofs_refuse_equal_or_conflicting_occurrence_enums() {
    let dir = Scratch::new();
    for label in ["FLAT_ROOF", "HIP_ROOF"] {
        for raw in [false, true] {
            let (scene, mut data) = roof_model();
            occurrence_mut(&mut data, FIRST)["predefined_type"] = json!(label);
            let path = if raw {
                data["types"] = json!([]);
                data["ifc_records"] = raw_roof_binding("IfcRoofType", "FLAT_ROOF");
                "fields.RelatedObjects[0]"
            } else {
                "types[].occurrence_ids"
            };
            refuses_at(
                scene,
                &data,
                &dir.file(&format!("roof-dual-{label}-{raw}")),
                path,
                ROOF_TABLE,
            );
        }
    }
}

#[test]
fn roof_type_enum_and_type_class_fail_at_the_field_that_cannot_be_exported() {
    let dir = Scratch::new();
    let (scene, mut data) = roof_model();
    data["types"][0]["predefined_type"] = Value::Null;
    refuses_at(
        scene,
        &data,
        &dir.file("roof-null-enum"),
        "types[0].predefined_type",
        "required for IfcRoofType",
    );
    data["types"][0]
        .as_object_mut()
        .unwrap()
        .remove("predefined_type");
    refuses_at(
        scene,
        &data,
        &dir.file("roof-missing-enum"),
        "types[0].predefined_type",
        "required for IfcRoofType",
    );
    omit(&mut data);
    data["types"][0]["ifc_class"] = json!("IfcCoveringType");
    data["types"][0]["predefined_type"] = json!("CLADDING");
    refuses_at(
        scene,
        &data,
        &dir.file("roof-wrong-native-type"),
        "types[0]",
        "is IfcRoof; expected IfcCovering",
    );
    data["types"] = json!([]);
    data["ifc_records"] = raw_roof_binding("IfcCoveringType", "CLADDING");
    refuses_at(
        scene,
        &data,
        &dir.file("roof-wrong-raw-type"),
        "fields.RelatingType",
        "has IFC class IfcCoveringType; expected IfcRoofType",
    );
}

#[test]
fn native_roof_cannot_be_assigned_twice_through_native_and_raw_routes() {
    let dir = Scratch::new();
    let (scene, mut data) = roof_model();
    let mut extra = raw_roof_binding("IfcRoofType", "FLAT_ROOF");
    extra[0]["fields"]["GlobalId"] = json!("0P00000000000000000041");
    extra[1]["fields"]["GlobalId"] = json!("0P00000000000000000042");
    data["ifc_records"] = extra;
    refuses_at(
        scene,
        &data,
        &dir.file("roof-duplicate-type"),
        "fields.RelatedObjects[0]",
        "already has a type",
    );
}

#[test]
fn an_entirely_raw_roof_and_roof_type_keep_the_existing_export_route() {
    let dir = Scratch::new();
    let mut rows = raw_roof_binding("IfcRoofType", "FLAT_ROOF");
    rows[1]["fields"]["RelatedObjects"] = json!([{"ref":FIRST}]);
    rows.as_array_mut().unwrap().insert(
        0,
        json!({"entity":"IfcRoof","key":FIRST,"fields":{"GlobalId":FIRST,"Name":"Authored raw roof"}}),
    );
    let wire = succeeds(
        "units(\"m\")\n",
        &json!({"ifc_records":rows}),
        &dir.file("pure-raw-roof"),
    );
    assert!(roof_root(&wire, "IFCROOF", FIRST).ends_with(",$);"));
    assert!(roof_root(&wire, "IFCROOFTYPE", ROOF_TYPE).ends_with(",.FLAT_ROOF.);"));
    assert!(wire.contains("=IFCRELDEFINESBYTYPE("));
}

#[test]
fn schema_discovers_optional_roof_enum_and_required_roof_type_enum() {
    let schema: Value = serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let defs = &schema["$defs"];
    assert_eq!(defs["roofTypeLabel"]["enum"], json!(ROOF_LABELS));
    let condition = |name: &str, pattern: &str| {
        defs[name]["allOf"]
            .as_array()
            .unwrap()
            .iter()
            .find(|condition| condition["if"]["properties"]["ifc_class"]["pattern"] == pattern)
            .expect("roof classification discovery")
    };
    let occurrence = &condition("object", "^Ifc[Rr][Oo][Oo][Ff]$")["then"];
    assert!(occurrence.get("required").is_none());
    assert_eq!(
        occurrence["properties"]["predefined_type"]["anyOf"][1]["type"],
        "null"
    );
    assert_eq!(
        occurrence["allOf"][0]["then"]["required"],
        json!(["object_type"])
    );
    let ty = &condition("typeAssignment", "^Ifc[Rr][Oo][Oo][Ff][Tt][Yy][Pp][Ee]$")["then"];
    assert_eq!(ty["required"], json!(["predefined_type"]));
    assert_eq!(
        ty["properties"]["predefined_type"]["$ref"],
        "#/$defs/roofTypeLabel"
    );
}

fn slab_usage_guid(n: u32) -> String {
    format!("0P{n:020}")
}

fn slab_stack_layers() -> Value {
    json!([
        {"material_key":"finish","name":"wear layer","thickness":0.03125,"kind":"SOLID"},
        {"material_key":"core","name":"core layer","thickness":0.125,"kind":"SOLID"},
        {"material_key":"ceiling","name":"ceiling layer","thickness":0.09375,"kind":"SOLID"}
    ])
}

fn slab_usage_model() -> (&'static str, Value) {
    let (scene, mut data) = model();
    omit(&mut data);
    data["materials"] = json!([
        {"key":"finish","name":"Synthetic floor finish"},
        {"key":"core","name":"Synthetic floor core"},
        {"key":"ceiling","name":"Synthetic ceiling"},
        {"key":"override","name":"Authored other panel override"}
    ]);
    data["layer_assignments"] = json!([{
        "type_id":slab_usage_guid(30),"association_id":slab_usage_guid(34),
        "name":"Exact floor panel stack","layers":slab_stack_layers()
    }]);
    (scene, data)
}

fn slab_usage(n: u32, explicit_empty_layers: bool) -> Value {
    let mut row = match n {
        7 => json!({
            "element_id": FIRST,"association_id":slab_usage_guid(36),"from_type_id":slab_usage_guid(30),
            "axis":"AXIS3","sense":"POSITIVE","offset":0,"reference_extent":0.25
        }),
        8 => json!({
            "element_id": SECOND,"association_id":slab_usage_guid(37),"from_type_id":slab_usage_guid(30),
            "axis":"AXIS3","sense":"NEGATIVE","offset":0.25
        }),
        _ => panic!("slab fixture panel"),
    };
    if explicit_empty_layers {
        row["layers"] = json!([]);
    }
    row
}

fn append_slab_usage(data: &mut Value, row: Value) {
    data["layer_assignments"].as_array_mut().unwrap().push(row);
}

fn slab_root<'a>(wire: &'a str, cls: &str, n: u32) -> (&'a str, &'a str) {
    let token = format!("={cls}('{}',", slab_usage_guid(n));
    let row = wire.lines().find(|line| line.contains(&token)).unwrap();
    (row.split_once('=').unwrap().0, row)
}

fn slab_step_row<'a>(wire: &'a str, id: &str) -> &'a str {
    let prefix = format!("{id}=");
    wire.lines().find(|line| line.starts_with(&prefix)).unwrap()
}

fn slab_set_row(wire: &str) -> &str {
    let mut rows = wire
        .lines()
        .filter(|row| row.contains("=IFCMATERIALLAYERSET("));
    let stack = rows.next().expect("authored slab type stack");
    assert!(rows.next().is_none(), "{wire}");
    let id = stack.split_once('=').unwrap().0;
    let (selector_type, _) = slab_root(wire, "IFCSLABTYPE", 30);
    let (_, assoc) = slab_root(wire, "IFCRELASSOCIATESMATERIAL", 34);
    assert!(
        assoc.ends_with(&format!(",({selector_type}),{id});")),
        "{assoc}"
    );
    let layers = stack.split_once("((").unwrap().1.split_once(')').unwrap().0;
    let terms = [
        ("0.03125", "wear layer"),
        ("0.125", "core layer"),
        ("0.09375", "ceiling layer"),
    ];
    let actual = layers.split(',').collect::<Vec<_>>();
    assert_eq!(actual.len(), terms.len());
    for (layer, (thickness, name)) in actual.into_iter().zip(terms) {
        let row = slab_step_row(wire, layer);
        assert!(row.contains(&format!(",{thickness},.F.,'{name}'")), "{row}");
    }
    assert_eq!(wire.matches("=IFCMATERIALLAYER(").count(), terms.len());
    id
}

fn slab_body(wire: &str, n: u32) -> &str {
    let (_, occurrence) = slab_root(wire, "IFCSLAB", n);
    let pds = slab_step_row(wire, occurrence.split(',').nth(6).unwrap());
    let body = pds.split_once("($,$,(").unwrap().1.trim_end_matches("));");
    assert!(!body.contains(','), "the panel has no extra Axis: {pds}");
    slab_step_row(wire, body)
}

fn exact_slab_usage<'a>(
    wire: &'a str,
    n: u32,
    common: &str,
    sense: &str,
    offset: &str,
    extent: &str,
) -> &'a str {
    let (owner, occurrence) = slab_root(wire, "IFCSLAB", n);
    let (storey, _) = slab_root(wire, "IFCBUILDINGSTOREY", if n == 7 { 3 } else { 4 });
    let (_, storey_row) = slab_root(wire, "IFCBUILDINGSTOREY", if n == 7 { 3 } else { 4 });
    let storey_placement = storey_row.split(',').nth(5).unwrap();
    let placement = slab_step_row(wire, occurrence.split(',').nth(5).unwrap());
    assert!(
        placement.contains(&format!("=IFCLOCALPLACEMENT({storey_placement},")),
        "{storey}: {placement}"
    );
    let (_, link) = slab_root(
        wire,
        "IFCRELASSOCIATESMATERIAL",
        if n == 7 { 36 } else { 37 },
    );
    let usage = link
        .split_once(&format!(",({owner}),"))
        .unwrap()
        .1
        .trim_end_matches(");");
    let row = slab_step_row(wire, usage);
    assert!(
        row.ends_with(&format!(
            "=IFCMATERIALLAYERSETUSAGE({common},.AXIS3.,.{sense}.,{offset},{extent});"
        )),
        "{row}"
    );

    let body = slab_body(wire, n);
    assert!(body.contains(",'Body','SweptSolid',("), "{body}");
    let solid = slab_step_row(
        wire,
        body.rsplit_once(",(").unwrap().1.trim_end_matches("));"),
    );
    let fields = solid
        .split_once("=IFCEXTRUDEDAREASOLID(")
        .unwrap()
        .1
        .trim_end_matches(");")
        .split(',')
        .collect::<Vec<_>>();
    assert_eq!(fields.len(), 4);
    assert_eq!(fields[3], "0.25");
    let profile = slab_step_row(wire, fields[0]);
    assert!(
        profile.ends_with("=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,1.5,0.75);"),
        "{profile}"
    );
    let building_frame = slab_step_row(wire, fields[1]);
    let base = building_frame
        .split_once("=IFCAXIS2PLACEMENT3D(")
        .unwrap()
        .1
        .split(',')
        .next()
        .unwrap();
    assert!(slab_step_row(wire, base).ends_with("=IFCCARTESIANPOINT((0.0,0.0,0.0));"));
    usage
}

#[test]
fn shares_exact_type_set_for_two_axial_slab_positions_without_adding_wall_axis() {
    let temp = Scratch::new();
    for reorder in [false, true] {
        let (scene, mut data) = slab_usage_model();
        append_slab_usage(&mut data, slab_usage(7, true));
        append_slab_usage(&mut data, slab_usage(8, false));
        if reorder {
            data["layer_assignments"]
                .as_array_mut()
                .unwrap()
                .rotate_left(1);
        }
        let wire = succeeds(
            scene,
            &data,
            &temp.file(if reorder {
                "forward-slab-set"
            } else {
                "native-slab-set"
            }),
        );
        let common = slab_set_row(&wire);
        let lower = exact_slab_usage(&wire, 7, common, "POSITIVE", "0.0", "0.25");
        let upper = exact_slab_usage(&wire, 8, common, "NEGATIVE", "0.25", "$");
        assert_ne!(lower, upper);
        assert_eq!(map_slot(&wire), "$");
        assert_eq!(wire.matches("'Axis'").count(), 0);
        assert_eq!(wire.matches("=IFCMATERIALLAYERSETUSAGE(").count(), 2);
        assert_eq!(wire.matches("=IFCRELASSOCIATESMATERIAL(").count(), 3);
        assert_eq!(wire.matches("'Body','SweptSolid'").count(), 2);
        assert_eq!(wire.matches("'Body','Tessellation'").count(), 3);
    }
}

#[test]
fn a_selected_slab_keeps_the_other_panel_material_override_and_its_mapped_body() {
    let temp = Scratch::new();
    let (scene, mut data) = slab_usage_model();
    append_slab_usage(&mut data, slab_usage(7, false));
    data["material_assignments"] = json!([{
        "element_id":SECOND,"association_id":slab_usage_guid(35),"material_key":"override"
    }]);
    let wire = succeeds(scene, &data, &temp.file("slab-direct-override"));
    let common = slab_set_row(&wire);
    exact_slab_usage(&wire, 7, common, "POSITIVE", "0.0", "0.25");
    assert!(slab_body(&wire, 8).contains(",'Body','MappedRepresentation',("));
    assert_eq!(map_slot(&wire), "$");
    let (owner, _) = slab_root(&wire, "IFCSLAB", 8);
    let (_, association) = slab_root(&wire, "IFCRELASSOCIATESMATERIAL", 35);
    let target = association
        .split_once(&format!(",({owner}),"))
        .unwrap()
        .1
        .trim_end_matches(");");
    assert!(slab_step_row(&wire, target)
        .ends_with("=IFCMATERIAL('Authored other panel override',$,$);"));
    assert_eq!(wire.matches("=IFCMATERIALLAYERSETUSAGE(").count(), 1);
    assert_eq!(wire.matches("'Axis'").count(), 0);
}

#[test]
fn slab_type_map_and_literal_layer_set_stay_independent_without_a_selector() {
    let temp = Scratch::new();
    let (scene, mut legacy) = model();
    let original = succeeds(scene, &legacy, &temp.file("slab-original-mapped"));
    assert_eq!(original.matches("=IFCMAPPEDITEM(").count(), 2);
    assert_ne!(map_slot(&original), "$");
    legacy["ifc_records"] = json!([
        {"key":"raw-finish","entity":"IfcMaterial","fields":{"Name":"Raw direct floor material"}},
        {"key":"raw-layer","entity":"IfcMaterialLayer","fields":{
            "Material":{"ref":"raw-finish"},"LayerThickness":0.25,"IsVentilated":false
        }},
        {"key":"raw-stack","entity":"IfcMaterialLayerSet","fields":{"MaterialLayers":[{"ref":"raw-layer"}]}},
        {"entity":"IfcRelAssociatesMaterial","fields":{
            "GlobalId":slab_usage_guid(34),"RelatedObjects":[{"ref":slab_usage_guid(30)}],
            "RelatingMaterial":{"ref":"raw-stack"}
        }}
    ]);
    let raw = succeeds(scene, &legacy, &temp.file("slab-raw-unpositioned"));
    assert_eq!(map_slot(&original), map_slot(&raw));
    assert_eq!(raw.matches("=IFCMAPPEDITEM(").count(), 2);
    assert_eq!(raw.matches("=IFCMATERIALLAYERSET(").count(), 1);
    assert!(!raw.contains("=IFCMATERIALLAYERSETUSAGE("));

    let (_, mut literal) = slab_usage_model();
    let mut usage = slab_usage(8, false);
    usage.as_object_mut().unwrap().remove("from_type_id");
    usage["layers"] = slab_stack_layers();
    append_slab_usage(&mut literal, usage);
    let omitted = succeeds(scene, &literal, &temp.file("slab-existing-literal-omitted"));
    literal["layer_assignments"][1]["from_type_id"] = Value::Null;
    let null = succeeds(scene, &literal, &temp.file("slab-existing-literal-null"));
    assert_eq!(entries(&omitted), entries(&null));
    assert_eq!(null.matches("=IFCMATERIALLAYERSET(").count(), 2);
    assert_eq!(null.matches("=IFCMATERIALLAYERSETUSAGE(").count(), 1);
}

#[test]
fn refuses_slab_axis_type_layer_thickness_and_raw_conflicts_with_no_output() {
    let temp = Scratch::new();
    let (scene, mut data) = slab_usage_model();
    append_slab_usage(&mut data, slab_usage(7, false));

    let mut bad_axis = data.clone();
    bad_axis["layer_assignments"][1]["axis"] = json!("AXIS2");
    refuses_at(
        scene,
        &bad_axis,
        &temp.file("wrong-slab-axis"),
        "layer_assignments",
        "AXIS3",
    );

    let mut wall_axis = data.clone();
    wall_axis["layer_assignments"][1]["wall_axis"] = json!([-0.75, 0.75]);
    refuses_at(
        scene,
        &wall_axis,
        &temp.file("added-wall-axis"),
        "wall_axis",
        "AXIS2",
    );

    let mut wall_type = data.clone();
    wall_type["types"][0]["ifc_class"] = json!("IfcWallType");
    wall_type["types"][0]["predefined_type"] = json!("SOLIDWALL");
    refuses_at(
        scene,
        &wall_type,
        &temp.file("incorrect-source-type"),
        "from_type_id",
        "IfcSlabType",
    );

    let mut unbound = data.clone();
    unbound["types"][0]["occurrence_ids"] = json!([SECOND]);
    refuses_at(
        scene,
        &unbound,
        &temp.file("incorrect-type-binding"),
        "from_type_id",
        "type binding",
    );

    let mut changed = data.clone();
    changed["layer_assignments"][0]["layers"][1]["thickness"] = json!(0.25);
    refuses_at(
        scene,
        &changed,
        &temp.file("shape-stack-mismatch"),
        "material layers",
        "do not fit the swept body",
    );

    let mut raw = data;
    raw["ifc_records"] = json!([{"entity":"IfcRelDefinesByType","fields":{
        "GlobalId":slab_usage_guid(40),"RelatingType":{"ref":slab_usage_guid(30)},
        "RelatedObjects":[{"ref":FIRST}]
    }}]);
    refuses_at(
        scene,
        &raw,
        &temp.file("raw-type-overlap"),
        "RelatedObjects",
        "IfcRelDefinesByType",
    );
}

// Both diagnostics were captured on the exact B172 models with literal
// positioned slabs. The explicit layer-set selector must reach the same
// established map-binding checks and leave the export destination unchanged.
#[test]
fn literal_and_shared_positioned_slabs_keep_the_existing_type_body_map_refusals() {
    let temp = Scratch::new();
    for (n, reason) in [
        (7, "has no existing native mapped Body"),
        (8, "must already use the same native Body map"),
    ] {
        for selected in [false, true] {
            let (scene, mut data) = slab_usage_model();
            data["types"][0]["body_map_from_occurrence"] = json!(FIRST);
            let mut row = slab_usage(n, true);
            if !selected {
                row.as_object_mut().unwrap().remove("from_type_id");
                row["layers"] = slab_stack_layers();
            }
            append_slab_usage(&mut data, row);
            refuses(
                scene,
                &data,
                &temp.file(&format!("slab-map-usage-{n}-{selected}")),
                reason,
            );
        }
    }
}

fn literal_panel_usage(n: u32) -> Value {
    let mut row = slab_usage(n, false);
    row.as_object_mut().unwrap().remove("from_type_id");
    row["layers"] = slab_stack_layers();
    row["reference_extent"] = if n == 7 { json!(0.25) } else { Value::Null };
    row
}

fn literal_panel_model(plate: bool, typed: bool) -> (&'static str, Value) {
    let (scene, mut data) = slab_usage_model();
    data["layer_assignments"] = json!([literal_panel_usage(7), literal_panel_usage(8)]);
    if plate {
        for id in [FIRST, SECOND] {
            occurrence_mut(&mut data, id)["ifc_class"] = json!("IfcPlate");
        }
    }
    if typed {
        data["types"][0]["predefined_type"] = json!(if plate { "SHEET" } else { "NOTDEFINED" });
        data["types"][0]["ifc_class"] = json!(if plate { "IfcPlateType" } else { "IfcSlabType" });
    } else {
        data["types"] = json!([]);
    }
    (scene, data)
}

#[test]
fn literal_plate_axial_layers_change_only_authored_product_and_type_codes() {
    let tmp = Scratch::new();
    for typed in [false, true] {
        let (scene, slab) = literal_panel_model(false, typed);
        let (_, plate) = literal_panel_model(true, typed);
        let old = succeeds(scene, &slab, &tmp.file(&format!("literal-slab-{typed}")));
        let new = succeeds(scene, &plate, &tmp.file(&format!("literal-plate-{typed}")));
        let mut graft = old.clone();
        for n in [7, 8] {
            let (_, before) = slab_root(&old, "IFCSLAB", n);
            let (_, after) = slab_root(&new, "IFCPLATE", n);
            let replacement = before.replacen("=IFCSLAB(", "=IFCPLATE(", 1);
            assert_eq!(replacement, after);
            graft = graft.replace(before, &replacement);
        }
        if typed {
            let (_, before) = slab_root(&old, "IFCSLABTYPE", 30);
            let (_, after) = slab_root(&new, "IFCPLATETYPE", 30);
            let replacement = before
                .replacen("=IFCSLABTYPE(", "=IFCPLATETYPE(", 1)
                .replacen(".NOTDEFINED.);", ".SHEET.);", 1);
            assert_eq!(replacement, after);
            graft = graft.replace(before, &replacement);
        }
        assert_eq!(entries(&graft), entries(&new));
        assert_eq!(new.matches("=IFCMATERIALLAYERSETUSAGE(").count(), 2);
        assert_eq!(new.matches("=IFCMATERIALLAYERSET(").count(), 2);
        assert!(new.contains(",.AXIS3.,.POSITIVE.,0.0,0.25);"));
        assert!(new.contains(",.AXIS3.,.NEGATIVE.,0.25,$);"));
        assert_eq!(new.matches("'Axis'").count(), 0);
    }
}

#[test]
fn unpositioned_plate_layers_do_not_switch_the_authored_body_to_swept() {
    let tmp = Scratch::new();
    let (scene, mut plate) = literal_panel_model(true, false);
    for row in plate["layer_assignments"].as_array_mut().unwrap() {
        let row = row.as_object_mut().unwrap();
        for k in ["axis", "sense", "offset", "reference_extent"] {
            row.remove(k);
        }
    }
    let wire = succeeds(scene, &plate, &tmp.file("legacy-plate"));
    assert!(!wire.contains("=IFCMATERIALLAYERSETUSAGE("));
    assert_eq!(wire.matches("=IFCMATERIALLAYERSET(").count(), 2);
    assert_eq!(wire.matches("=IFCMAPPEDITEM(").count(), 2);
    assert_eq!(wire.matches("'Axis'").count(), 0);
}

#[test]
fn refuses_layer_roles_or_geometry_that_cannot_define_a_positioned_plate_atomically() {
    let tmp = Scratch::new();
    for (field, value, at, why) in [
        ("axis", json!("AXIS2"), "material layers", "AXIS3"),
        ("wall_axis", json!([-1, 1]), "wall_axis", "AXIS2"),
        (
            "offset",
            json!(0.125),
            "material layers",
            "do not fit the swept body",
        ),
    ] {
        let (scene, mut data) = literal_panel_model(true, true);
        data["layer_assignments"][0][field] = value;
        refuses_at(scene, &data, &tmp.file(field), at, why);
    }

    let (scene, mut selected) = literal_panel_model(true, true);
    selected["layer_assignments"][0] = slab_usage(7, false);
    refuses_at(
        scene,
        &selected,
        &tmp.file("plate-type-selector"),
        "from_type_id",
        "ordinary authored type layer set",
    );

    let (scene, data) = literal_panel_model(true, false);
    let perforated = scene.replace(
        "panel_stock=box(1.5,.75,.25,z0=0)",
        "panel_stock=box(1.5,.75,.25,z0=0) | cut(box(.25,.25,1,z0=0) | move(0,0,-.5))",
    );
    assert_ne!(scene, perforated);
    refuses_at(
        &perforated,
        &data,
        &tmp.file("perforated-plate"),
        "material layers",
        "representable rectangular swept body",
    );
}


fn make_shared_plate_input(data: &mut Value) {
    for id in [FIRST, SECOND] {
        occurrence_mut(data, id)["ifc_class"] = json!("IfcPlate");
    }
    data["types"][0]["ifc_class"] = json!("IfcPlateType");
    data["types"][0]["predefined_type"] = json!("SHEET");
}

#[test]
fn shared_plate_layers_preserve_the_exact_type_set_and_positioned_bodies() {
    let tmp = Scratch::new();
    for reorder in [false, true] {
        let (scene, mut slab) = slab_usage_model();
        append_slab_usage(&mut slab, slab_usage(7, true));
        append_slab_usage(&mut slab, slab_usage(8, false));
        if reorder {
            slab["layer_assignments"]
                .as_array_mut()
                .unwrap()
                .rotate_left(1);
        }
        let mut plate = slab.clone();
        make_shared_plate_input(&mut plate);
        let old = succeeds(scene, &slab, &tmp.file(&format!("shared-slab-{reorder}")));
        let new = succeeds(scene, &plate, &tmp.file(&format!("shared-plate-{reorder}")));
        let common = slab_set_row(&old);
        let lower = exact_slab_usage(&old, 7, common, "POSITIVE", "0.0", "0.25");
        let upper = exact_slab_usage(&old, 8, common, "NEGATIVE", "0.25", "$");
        assert_ne!(lower, upper);
        let mut expected = old.clone();
        for n in [7, 8] {
            let (_, row) = slab_root(&old, "IFCSLAB", n);
            expected = expected.replace(row, &row.replacen("=IFCSLAB(", "=IFCPLATE(", 1));
        }
        let (_, row) = slab_root(&old, "IFCSLABTYPE", 30);
        expected = expected.replace(
            row,
            &row.replacen("=IFCSLABTYPE(", "=IFCPLATETYPE(", 1).replacen(
                ".FLOOR.);",
                ".SHEET.);",
                1,
            ),
        );
        assert_eq!(entries(&expected), entries(&new));
        assert_eq!(new.matches("=IFCMATERIALLAYERSET(").count(), 1);
        assert_eq!(new.matches("=IFCMATERIALLAYERSETUSAGE(").count(), 2);
        assert_eq!(new.matches("'Axis'").count(), 0);
    }
}

#[test]
fn selected_plate_does_not_replace_an_independent_literal_layer_set() {
    let tmp = Scratch::new();
    let (scene, mut plate) = slab_usage_model();
    make_shared_plate_input(&mut plate);
    append_slab_usage(&mut plate, slab_usage(7, false));
    append_slab_usage(&mut plate, literal_panel_usage(8));
    let wire = succeeds(scene, &plate, &tmp.file("selected-and-literal-plate"));
    let (ty, _) = slab_root(&wire, "IFCPLATETYPE", 30);
    let common = slab_root(&wire, "IFCRELASSOCIATESMATERIAL", 34)
        .1
        .split_once(&format!(",({ty}),"))
        .unwrap()
        .1
        .trim_end_matches(");");
    for (n, assoc, sense, offset, extent, shared) in [
        (7, 36, "POSITIVE", "0.0", "0.25", true),
        (8, 37, "NEGATIVE", "0.25", "$", false),
    ] {
        let (owner, _) = slab_root(&wire, "IFCPLATE", n);
        let usage = slab_root(&wire, "IFCRELASSOCIATESMATERIAL", assoc)
            .1
            .split_once(&format!(",({owner}),"))
            .unwrap()
            .1
            .trim_end_matches(");");
        let usage = slab_step_row(&wire, usage);
        let set = usage
            .split_once("=IFCMATERIALLAYERSETUSAGE(")
            .unwrap()
            .1
            .split_once(',')
            .unwrap()
            .0;
        assert_eq!(set == common, shared);
        assert!(usage.ends_with(&format!(",.AXIS3.,.{sense}.,{offset},{extent});")));
    }
    assert_eq!(wire.matches("=IFCMATERIALLAYERSET(").count(), 2);
    assert_eq!(wire.matches("=IFCMATERIALLAYERSETUSAGE(").count(), 2);
}

#[test]
fn shared_positioned_plate_checks_type_membership_geometry_and_raw_overlap_atomically() {
    let tmp = Scratch::new();
    let (scene, mut base) = slab_usage_model();
    make_shared_plate_input(&mut base);
    append_slab_usage(&mut base, slab_usage(7, false));
    for (i, section, field, value, at, why) in [
        (
            1,
            "layer_assignments",
            "axis",
            json!("AXIS2"),
            "from_type_id",
            "AXIS3",
        ),
        (
            1,
            "layer_assignments",
            "wall_axis",
            json!([-1, 1]),
            "wall_axis",
            "AXIS2",
        ),
        (
            1,
            "layer_assignments",
            "offset",
            json!(0.125),
            "material layers",
            "do not fit",
        ),
        (
            0,
            "types",
            "ifc_class",
            json!("IfcSlabType"),
            "from_type_id",
            "IfcPlateType",
        ),
        (
            0,
            "types",
            "occurrence_ids",
            json!([SECOND]),
            "from_type_id",
            "type binding",
        ),
    ] {
        let mut probe = base.clone();
        probe[section][i][field] = value;
        refuses_at(scene, &probe, &tmp.file(field), at, why);
    }
    base["ifc_records"] = json!([{"entity":"IfcRelDefinesByType","fields":{
        "GlobalId":slab_usage_guid(40),"RelatingType":{"ref":slab_usage_guid(30)},
        "RelatedObjects":[{"ref":FIRST}]
    }}]);
    refuses_at(
        scene,
        &base,
        &tmp.file("plate-raw-type-overlap"),
        "RelatedObjects",
        "IfcRelDefinesByType",
    );
}
