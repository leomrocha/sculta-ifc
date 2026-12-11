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
    for sentinel in [None, Some(b"preserve pre-existing file\n")] {
        if let Some(bytes) = sentinel {
            std::fs::write(out, bytes).expect("write test sentinel");
        }
        let output = run(scene, data, out);
        let diagnostic = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success() && diagnostic.contains(PATH) && diagnostic.contains(reason),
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
