use sculta_core::Scene;
use sculta_ifc::{export_scene_ifc_with_data, model_data::parse_model_data};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};

const A: &str = "0000000000000000000901";
const B: &str = "0000000000000000000902";
const PROJECT: &str = "0000000000000000000903";

fn data() -> Value {
    json!({
        "project":{"id":PROJECT},
        "objects":[
            {"select":{"kind":"part","name":"part_a"},"id":A,
             "placement":{"origin":[10,20,3],"rotation_deg":29},
             "bounding_box":{"ref":"bounds-box"}},
            {"select":{"kind":"part","name":"part_b"},"id":B}
        ],
        "curve_representations":[
            {"element_id":A,"identifier":"Axis","curves":[{"kind":"IfcPolyline","points":[[-1,0],[2,0]]}]}
        ],
        "presentation_layers":[{"name":"Source bodies","product_ids":[A,B]}],
        "ifc_records":[
            {"entity":"IfcBoundingBox","key":"bounds-box","fields":{
                "Corner":{"ref":"bounds-corner"},"XDim":2.5,"YDim":3.75,"ZDim":0.95
            }},
            {"entity":"IfcCartesianPoint","key":"bounds-corner","fields":{"Coordinates":[-0.125,-0.75,0.5]}}
        ]
    })
}

fn source(unit: &str, data: &Value) -> String {
    let model = serde_json::to_string_pretty(data).unwrap();
    let content = model
        .lines()
        .map(|line| format!("# {line}\n"))
        .collect::<String>();
    format!(
        "units(\"{unit}\")\npart_a = box(8,5,3) | move(10,20,3)\npart_b = box(2,2,2) | move(12,0,0)\n# sculta-ifc:begin v1\n{content}# sculta-ifc:end\n"
    )
}

fn export(source: &str) -> Result<String, String> {
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, source).map_err(|error| error.to_string())?;
    let data = parse_model_data(source).map_err(|error| error.to_string())?;
    String::from_utf8(
        export_scene_ifc_with_data(&scene, &data, "bb.ifc").map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())
}

fn row_for_id<'a>(file: &'a str, id: &str) -> &'a str {
    let part = format!("{id}=");
    file.lines()
        .find(|line| line.starts_with(&part))
        .expect("STEP entity")
}

fn single_row<'a>(file: &'a str, token: &str) -> &'a str {
    let mut rows = file.lines().filter(|line| line.contains(token));
    let row = rows.next().expect("STEP record present");
    assert!(rows.next().is_none(), "multiple rows for {token}");
    row
}

fn id_for_row(row: &str) -> &str {
    row.split_once('=').unwrap().0
}

fn pds_rows<'a>(file: &'a str, guid: &str) -> (&'a str, Vec<&'a str>) {
    let product = single_row(file, &format!("=IFCBUILDINGELEMENTPROXY('{guid}',"));
    let pds = product
        .trim_end_matches(");")
        .split(',')
        .nth_back(2)
        .unwrap();
    let pds = row_for_id(file, pds);
    let list = pds.split_once("($,$,(").unwrap().1.trim_end_matches("));");
    (
        pds,
        list.split(',').map(|rep| row_for_id(file, rep)).collect(),
    )
}

#[test]
fn attaches_authored_raw_item_to_one_pds_and_leaves_existing_socket_ids() {
    for unit in ["m", "mm", "ft"] {
        let model = data();
        let exported = export(&source(unit, &model)).expect("native box and curves together");
        let (pds, shape) = pds_rows(&exported, A);
        assert!(shape[0].contains(",'Body','Tessellation',("));
        assert!(shape[1].contains(",'Axis','Curve2D',("));
        assert!(shape[2].contains(",'Box','BoundingBox',("));
        assert_eq!(shape.len(), 3);
        assert_eq!(pds_rows(&exported, B).1.len(), 1);
        assert_eq!(exported.matches("=IFCLOCALPLACEMENT(").count(), 2);
        assert_eq!(exported.matches("=IFCPRODUCTDEFINITIONSHAPE(").count(), 2);
        let context = single_row(
            &exported,
            "=IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Box','Model',",
        );
        let model_ctx = single_row(&exported, "=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',");
        assert!(context.ends_with(&format!(
            "*,*,*,*,{},$,.MODEL_VIEW.,$);",
            id_for_row(model_ctx)
        )));
        let box_item = single_row(&exported, "=IFCBOUNDINGBOX(");
        let corner = single_row(&exported, "=IFCCARTESIANPOINT((-0.125,-0.75,0.5))");
        assert!(box_item.ends_with(&format!("({},2.5,3.75,0.95);", id_for_row(corner))));
        assert!(shape[2].ends_with(&format!(
            "({},'Box','BoundingBox',({}));",
            id_for_row(context),
            id_for_row(box_item)
        )));
        let mut no_attachment = model;
        no_attachment["objects"][0]
            .as_object_mut()
            .unwrap()
            .remove("bounding_box");
        let original = export(&source(unit, &no_attachment)).unwrap();
        let (reference_pds, reference_reps) = pds_rows(&original, A);
        assert_eq!(id_for_row(pds), id_for_row(reference_pds));
        assert_eq!(&shape[..2], reference_reps.as_slice());
        assert_eq!(pds_rows(&original, B), pds_rows(&exported, B));
        assert_eq!(single_row(&original, "=IFCBOUNDINGBOX("), box_item);
        assert_eq!(
            single_row(&original, "=IFCPRESENTATIONLAYERASSIGNMENT("),
            single_row(&exported, "=IFCPRESENTATIONLAYERASSIGNMENT(")
        );
        assert_eq!(
            single_row(&original, "=IFCCARTESIANPOINT((-0.125,-0.75,0.5))"),
            corner
        );
    }
}

#[test]
fn shared_context_and_authored_box_item_are_not_duplicated() {
    let mut model = data();
    model["objects"][1]["bounding_box"] = json!({"ref":"bounds-box"});
    let file = export(&source("m", &model)).unwrap();
    let a = pds_rows(&file, A).1;
    let b = pds_rows(&file, B).1;
    assert_eq!(a.len(), 3);
    assert_eq!(b.len(), 2);
    let box_item = single_row(&file, "=IFCBOUNDINGBOX(");
    let context = single_row(
        &file,
        "=IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Box','Model',",
    );
    for rep in [a[2], b[1]] {
        assert!(rep.ends_with(&format!(
            "({},'Box','BoundingBox',({}));",
            id_for_row(context),
            id_for_row(box_item)
        )));
    }
    assert_ne!(id_for_row(a[2]), id_for_row(b[1]));
}

#[test]
fn null_matches_absent_metadata_without_rearranging_id_or_raw_encoding() {
    let mut null = data();
    null["objects"][0]["bounding_box"] = Value::Null;
    let mut absent = null.clone();
    absent["objects"][0]
        .as_object_mut()
        .unwrap()
        .remove("bounding_box");
    let left = export(&source("m", &null)).unwrap();
    let right = export(&source("m", &absent)).unwrap();
    let normalise = |text: &str| {
        let is_generated_pset = |line: &str| {
            line.contains("=IFCPROPERTYSET('")
                && (line.contains(",'ScultaSourceAppearance',")
                    || line.contains(",'ScultaSourceGeometry',"))
        };
        let generated_rel_targets = text
            .lines()
            .filter(|line| is_generated_pset(line))
            .map(id_for_row)
            .map(|id| format!(",{id});"))
            .collect::<Vec<_>>();
        text.lines()
            .map(|line| {
                if line.starts_with("FILE_NAME(") {
                    let (p, rest) = line.split_once(",'").unwrap();
                    let (_, suffix) = rest.split_once("',").unwrap();
                    format!("{p},'<utc>',{suffix}")
                } else if line.contains("=IFCRELDECLARES('")
                    || is_generated_pset(line)
                    || (line.contains("=IFCRELDEFINESBYPROPERTIES('")
                        && generated_rel_targets
                            .iter()
                            .any(|target| line.ends_with(target)))
                {
                    // This fixture authors no declaration or source-metadata
                    // relation IDs. Never normalise authored occurrence IDs.
                    let (prefix, rest) = line.split_once("('").unwrap();
                    let (_, suffix) = rest.split_once("',").unwrap();
                    format!("{prefix}('<generated>',{suffix}")
                } else {
                    line.to_owned()
                }
            })
            .collect::<Vec<_>>()
    };
    let rows = normalise(&left);
    let reference = normalise(&right);
    assert_eq!(rows.len(), reference.len());
    for (a, b) in rows.iter().zip(reference) {
        assert_eq!(*a, b);
    }
    assert!(!left.contains(",'Box','BoundingBox',("));
    assert_eq!(left.matches("=IFCBOUNDINGBOX(").count(), 1);
}

#[test]
fn disallows_groups_metadata_only_and_reference_only_owners() {
    let mut group = data();
    group["objects"][0]["ifc_class"] = json!("IfcGroup");
    group
        .as_object_mut()
        .unwrap()
        .remove("curve_representations");
    let error = export(&source("m", &group)).expect_err("group has no representation");
    assert!(
        error.contains("bounding_box") && error.contains("IFC Product"),
        "{error}"
    );

    let mut metadata = data();
    metadata["objects"][0]
        .as_object_mut()
        .unwrap()
        .remove("select");
    metadata["objects"][0]["ifc_class"] = json!("IfcBuildingElementProxy");
    let error = export(&source("m", &metadata)).expect_err("not an evaluated occurrence");
    assert!(error.contains("bounding_box"), "{error}");

    let mut opening = data();
    opening["objects"][0]["ifc_class"] = json!("IfcOpeningElement");
    opening["openings"] = json!([{"id":A,"host_id":B,"mode":"REFERENCE"}]);
    let error = export(&source("m", &opening)).expect_err("no Body representation to keep");
    assert!(
        error.contains("bounding_box") && error.contains("existing Body"),
        "{error}"
    );
}

#[test]
fn bad_box_reference_leaves_no_output_through_cli() {
    let file = std::env::temp_dir().join(format!(
        "sculta-bad-box-{}-{}.ifc",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
    ));
    let mut invalid = data();
    invalid["objects"][0]["bounding_box"]["ref"] = json!("bad-key");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_sculta-ifc"))
        .args(["export", "--script", "-", "--out"])
        .arg(&file)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run standalone export");
    cmd.stdin
        .take()
        .unwrap()
        .write_all(source("m", &invalid).as_bytes())
        .unwrap();
    let out = cmd.wait_with_output().unwrap();
    assert!(!out.status.success());
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(
        error.contains("bounding_box.ref") && error.contains("bad-key"),
        "{error}"
    );
    assert!(!file.exists());
}
