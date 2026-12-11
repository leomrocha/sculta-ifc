use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

const SOURCE: &str = include_str!("fixtures/wide_references/source.sculta");
const OBJECT: &str = "0000000000000000000011";
static NEXT: AtomicU64 = AtomicU64::new(0);

struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "sculta-wide-references-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).expect("create isolated test destination");
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(source: &str, path: &Path) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sculta-ifc"))
        .args(["export", "--script", "-", "--out"])
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start IFC export");
    child
        .stdin
        .take()
        .expect("piped IFC input")
        .write_all(source.as_bytes())
        .expect("stream fixtures");
    child.wait_with_output().expect("wait for IFC export")
}

fn authored(references: Value) -> String {
    let metadata = json!({
        "objects":[{"select":{"kind":"part","name":"item"},"id":OBJECT,"ifc_class":"IfcWall"}],
        "references":references
    });
    format!("item = box(3, 0.2, 2.5)\n# sculta-ifc:begin v1\n# {metadata}\n# sculta-ifc:end\n")
}

#[test]
fn native_document_and_library_records_preserve_authored_values_and_joins() {
    let dir = Scratch::new();
    let path = dir.0.join("provenance.ifc");
    let run = run(SOURCE, &path);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let spf = std::fs::read_to_string(path).expect("read formed IFC");
    for (name, count) in [
        ("IFCDOCUMENTINFORMATION(", 1),
        ("IFCDOCUMENTREFERENCE(", 3),
        ("IFCRELASSOCIATESDOCUMENT(", 3),
        ("IFCLIBRARYINFORMATION(", 1),
        ("IFCLIBRARYREFERENCE(", 2),
        ("IFCRELASSOCIATESLIBRARY(", 3),
        ("IFCWALL(", 1),
        ("IFCWALLTYPE(", 1),
        ("IFCBUILDINGELEMENTPROXY(", 1),
    ] {
        assert_eq!(spf.matches(name).count(), count, "{name}");
    }
    for value in [
        "Owner''s h",
        "https://example.invalid/plan%20A.pdf",
        "unmounted/vol-a.pdf#page=3",
        "2024-02-29T11:12:13.125+01:00",
        "2024-02-29Z",
        "2024-05-06T13:14:15",
        "0000000000000000000020",
        "0000000000000000000021",
        ".RESTRICTED.,.FINALDRAFT.",
        "'fr-CA'",
    ] {
        assert!(spf.contains(value), "{value}");
    }
    assert!(!spf.contains("IFCEXTERNALREFERENCE(")); // No invented abstract resource.
}

#[test]
fn malformed_reference_metadata_publishes_no_file() {
    let dir = Scratch::new();
    let path = dir.0.join("must-not-exist.ifc");
    let tests = [
        (json!([{"kind":"document"}]), "use information"),
        (
            json!([{"kind":"document","references":[{"identification":"only"}]}]),
            "requires name",
        ),
        (
            json!([{"kind":"document","information":{"identification":"A","name":"A"},"references":[{"name":"bad"}]}]),
            "cannot carry name",
        ),
        (
            json!([{"kind":"document","information":{"identification":"A","name":"A"},"references":[{"description":"not an identifier"}]}]),
            "requires identification",
        ),
        (
            json!([{"kind":"document","information":{"identification":"A","name":"A","creation_time":"2025-02-29T12:50:00"}}]),
            "valid IfcDateTime",
        ),
        (
            json!([{"kind":"library","information":{"name":"A","version_date":"2024-06-02T03:04:05+14:01"}}]),
            "valid IfcDateTime",
        ),
        (
            json!([{"kind":"library","references":[{"description":"not an identifier"}]}]),
            "requires identification",
        ),
        (
            json!([{"kind":"library","information":{"name":"A"},"association":{"related_ids":[]}}]),
            "cannot be empty",
        ),
        (
            json!([{"kind":"library","information":{"name":"A"},"association":{"related_ids":[OBJECT,OBJECT]}}]),
            "repeats GlobalId",
        ),
        (
            json!([{"kind":"library","information":{"name":"A"},"association":{"related_ids":["0000000000000000000099"]}}]),
            "unknown",
        ),
        (
            json!([{"kind":"library","information":{"name":"A"},"association":{"id":OBJECT,"related_ids":[OBJECT]}}]),
            "duplicate",
        ),
    ];
    for (data, diagnostic) in tests {
        let result = run(&authored(data), &path);
        let reason = String::from_utf8_lossy(&result.stderr).to_ascii_lowercase();
        assert!(
            !result.status.success(),
            "{diagnostic} unexpectedly exported"
        );
        assert!(
            reason.contains(&diagnostic.to_ascii_lowercase()),
            "{diagnostic}: {reason}"
        );
        assert!(!path.exists());
    }
}

#[test]
fn ordinary_geometry_does_not_invent_provenance() {
    let dir = Scratch::new();
    let path = dir.0.join("plain.ifc");
    let result = run("boxy = box(1,2,3)\n", &path);
    assert!(result.status.success(), "{:?}", result.stderr);
    let spf = std::fs::read_to_string(path).expect("read plain IFC");
    assert!(!spf.contains("IFCDOCUMENT"));
    assert!(!spf.contains("IFCLIBRARY"));
    assert!(spf.contains("IFCBUILDINGELEMENTPROXY"));
}

const SERVICE_ASSOCIATION: &str = "0000000000000000000041";
const TYPE_ASSOCIATION: &str = "0000000000000000000042";

fn doc_association(id: &str, name: &str) -> Value {
    json!({"id":id,"name":name,"related_ids":[OBJECT]})
}

fn document_item(item: Value) -> String {
    authored(json!([{"kind":"document","references":[item]}]))
}

fn document_rows(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|line| {
            line.contains("=IFCDOCUMENTREFERENCE(") || line.contains("=IFCRELASSOCIATESDOCUMENT(")
        })
        .collect()
}

#[test]
fn two_authored_document_associations_preserve_one_resource_identity() {
    let dir = Scratch::new();
    let path = dir.0.join("shared.ifc");
    for mixed in [false, true] {
        let service = doc_association(SERVICE_ASSOCIATION, "Installed equipment service");
        let typed = doc_association(TYPE_ASSOCIATION, "Equipment type documentation");
        let mut item = json!({"name":"Ventilation manual","location":"https://example.invalid/A%20B.pdf?rev=2#service"});
        if mixed {
            item["association"] = service;
            item["associations"] = json!([typed]);
        } else {
            item["associations"] = json!([service, typed]);
        }
        let result = run(&document_item(item), &path);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let spf = std::fs::read_to_string(&path).unwrap();
        let rows = document_rows(&spf);
        assert_eq!(rows.len(), 3);
        assert!(rows[0]
            .contains("=IFCDOCUMENTREFERENCE('https://example.invalid/A%20B.pdf?rev=2#service'"));
        let doc = rows[0].split('=').next().unwrap();
        for (row, id, label) in [
            (rows[1], SERVICE_ASSOCIATION, "Installed equipment service"),
            (rows[2], TYPE_ASSOCIATION, "Equipment type documentation"),
        ] {
            assert!(row.contains(&format!("=IFCRELASSOCIATESDOCUMENT('{id}',$,'{label}'")));
            assert!(row.ends_with(&format!(",{doc});")));
        }
        std::fs::remove_file(&path).unwrap();
    }
}

#[test]
fn absent_null_and_empty_plural_keep_the_old_singular_document_rows() {
    let dir = Scratch::new();
    let path = dir.0.join("legacy.ifc");
    let mut before = None;
    for plural in [None, Some(Value::Null), Some(json!([]))] {
        let mut item = json!({"name":"Authored manual","association":doc_association(SERVICE_ASSOCIATION,"Existing name")});
        if let Some(plural) = plural {
            item["associations"] = plural;
        }
        let result = run(&document_item(item), &path);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let spf = std::fs::read_to_string(&path).unwrap();
        let rows = document_rows(&spf).join("\n");
        if let Some(previous) = &before {
            assert_eq!(previous, &rows);
        } else {
            before = Some(rows);
        }
        std::fs::remove_file(&path).unwrap();
    }
}

#[test]
fn plural_relationships_reuse_global_id_and_member_validation() {
    let dir = Scratch::new();
    let path = dir.0.join("invalid.ifc");
    let service = doc_association(SERVICE_ASSOCIATION, "Parent relation");
    for (entry, diagnostic) in [
        (
            json!([doc_association(
                SERVICE_ASSOCIATION,
                "Duplicate from plural"
            )]),
            "duplicate",
        ),
        (json!([{"id":OBJECT,"related_ids":[OBJECT]}]), "duplicate"),
        (json!([{"related_ids":[OBJECT,OBJECT]}]), "repeats GlobalId"),
        (json!([{"related_ids":[]}]), "cannot be empty"),
        (
            json!([{"related_ids":["0000000000000000000099"]}]),
            "unknown object",
        ),
        (json!({"related_ids":[OBJECT]}), "invalid type"),
    ] {
        let item = json!({"name":"Authored manual","association":service,"associations":entry});
        let result = run(&document_item(item), &path);
        let why = String::from_utf8_lossy(&result.stderr);
        assert!(!result.status.success() && !path.exists(), "{why}");
        assert!(why.contains(diagnostic), "{diagnostic}: {why}");
    }
}

#[test]
fn only_the_document_item_can_have_plural_relationships() {
    let dir = Scratch::new();
    let path = dir.0.join("other-scope.ifc");
    for references in [
        json!([{"kind":"document","information":{"identification":"A","name":"Authored info"},
               "associations":[doc_association(SERVICE_ASSOCIATION,"Scope")]}]),
        json!([{"kind":"library","references":[{"name":"Authored library item",
               "associations":[doc_association(SERVICE_ASSOCIATION,"Scope")]}]}]),
    ] {
        let result = run(&authored(references), &path);
        let why = String::from_utf8_lossy(&result.stderr);
        assert!(!result.status.success() && !path.exists(), "{why}");
        assert!(
            why.contains("unknown field") && why.contains("associations"),
            "{why}"
        );
    }
}

#[test]
fn compiled_and_fragment_schema_add_plural_only_to_document_items() {
    let compiled: Value =
        serde_json::from_str(sculta_ifc::model_data::model_data_schema()).unwrap();
    let fragment: Value = serde_json::from_str(sculta_ifc::reference_schema_fragment()).unwrap();
    for doc in [compiled, fragment] {
        let defs = &doc["$defs"];
        let plural = &defs["wideReferenceDocumentItem"]["properties"]["associations"];
        assert_eq!(
            plural,
            &json!({"anyOf":[{"type":"array","items":{"$ref":"#/$defs/wideReferenceAssociation"}},{"type":"null"}]})
        );
        assert!(defs["wideReferenceDocumentItem"]["properties"]["association"].is_object());
        assert!(defs["wideReferenceLibraryItem"]["properties"]["associations"].is_null());
        assert!(defs["wideReferenceDocumentInformation"]["properties"]["associations"].is_null());
    }
}
