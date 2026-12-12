//! Manifest-free command-line regression fixtures. The compact test reader only
//! reads the IFC records this suite asserts; schema validation remains independent.

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "sculta-ifc-whole-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).expect("scratch directory");
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run_cli(script: &str, path: &Path) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sculta-ifc"))
        .args(["export", "--script", "-", "--out"])
        .arg(path)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start whole-model exporter");
    command
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(script.as_bytes())
        .expect("write fixture source");
    command
        .wait_with_output()
        .expect("wait for whole-model exporter")
}

fn cli(script: &str) -> String {
    let dir = Scratch::new();
    let path = dir.0.join("whole.ifc");
    let output = run_cli(script, &path);
    assert!(
        output.status.success(),
        "whole-model export failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::read_to_string(path).expect("UTF-8 IFC export")
}

fn annotation(script: &str, data: &Value) -> String {
    let mut out = format!("{script}\n# sculta-ifc:begin v1\n");
    for line in serde_json::to_string_pretty(data)
        .expect("serialize authored fixture fields")
        .lines()
    {
        out.push_str("# ");
        out.push_str(line);
        out.push('\n');
    }
    out.push_str("# sculta-ifc:end\n");
    out
}

fn guid(n: u16) -> String {
    format!("{n:022}")
}

fn part(n: u16, node: &str, class: &str, name: &str, origin: [f64; 3], rotation_deg: f64) -> Value {
    json!({
        "id": guid(n), "select": {"kind":"part","name":node},
        "ifc_class":class, "name":name, "placement":{"origin":origin,"rotation_deg":rotation_deg}
    })
}

fn relation(n: u16, kind: &str, from: u16, to: &[u16]) -> Value {
    json!({"id":guid(n), "kind":kind, "relating_id":guid(from),
        "related_ids":to.iter().copied().map(guid).collect::<Vec<_>>()})
}

#[derive(Debug)]
struct Record<'a> {
    kind: &'a str,
    fields: Vec<&'a str>,
}

struct File<'a> {
    by_ref: BTreeMap<&'a str, Record<'a>>,
}

fn split_fields(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut quote = false;
    let mut depth = 0;
    let mut start = 0;
    for (i, b) in text.bytes().enumerate() {
        if b == b'\'' {
            quote = !quote;
        } else if !quote {
            match b {
                b'(' => depth += 1,
                b')' => depth -= 1,
                b',' if depth == 0 => {
                    out.push(text[start..i].trim());
                    start = i + 1;
                }
                _ => {}
            }
        }
    }
    out.push(text[start..].trim());
    assert_eq!(depth, 0, "unbalanced arguments: {text}");
    assert!(!quote, "unterminated string: {text}");
    out
}

fn list(field: &str) -> Vec<&str> {
    split_fields(
        field
            .strip_prefix('(')
            .expect("STEP aggregate opening delimiter")
            .strip_suffix(')')
            .expect("STEP aggregate closing delimiter"),
    )
}

fn p(field: &str) -> [f64; 3] {
    list(field)
        .into_iter()
        .map(|x| x.parse().expect("numeric point coordinate"))
        .collect::<Vec<_>>()
        .try_into()
        .expect("three point coordinates")
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] + b[i])
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}

fn scale(a: [f64; 3], s: f64) -> [f64; 3] {
    a.map(|x| x * s)
}

fn unit(a: [f64; 3]) -> [f64; 3] {
    scale(a, 1.0 / dot(a, a).sqrt())
}

#[derive(Clone, Copy)]
struct Frame {
    origin: [f64; 3],
    axis: [[f64; 3]; 3],
}

impl Frame {
    const ID: Self = Self {
        origin: [0.0; 3],
        axis: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    };

    fn vector(self, x: [f64; 3]) -> [f64; 3] {
        let [a, b, c] = self.axis;
        add(add(scale(a, x[0]), scale(b, x[1])), scale(c, x[2]))
    }

    fn point(self, x: [f64; 3]) -> [f64; 3] {
        add(self.origin, self.vector(x))
    }

    fn compose(self, child: Self) -> Self {
        Self {
            origin: self.point(child.origin),
            axis: child.axis.map(|axis| self.vector(axis)),
        }
    }
}

impl<'a> File<'a> {
    fn parse(doc: &'a str) -> Self {
        assert!(doc.contains("FILE_SCHEMA(('IFC4X3_ADD2'));"));
        assert!(doc.ends_with("END-ISO-10303-21;\n"));
        let mut by_ref = BTreeMap::new();
        for row in doc.lines().filter(|row| row.starts_with('#')) {
            let (id, rest) = row.split_once('=').expect("STEP record assignment");
            let (kind, args) = rest.split_once('(').expect("STEP record argument list");
            let args = args.strip_suffix(");").expect("STEP record terminator");
            assert!(by_ref
                .insert(
                    id,
                    Record {
                        kind,
                        fields: split_fields(args)
                    }
                )
                .is_none());
        }
        Self { by_ref }
    }

    fn row(&self, id: &str, kind: &str) -> &Record<'a> {
        let row = &self.by_ref[id];
        assert_eq!(row.kind, kind, "{id}");
        row
    }

    fn rows<'s>(&'s self, kind: &'s str) -> impl Iterator<Item = (&'a str, &'s Record<'a>)> + 's {
        self.by_ref
            .iter()
            .filter(move |(_, row)| row.kind == kind)
            .map(|(id, row)| (*id, row))
    }

    fn with_guid(&self, kind: &str, idx: u16) -> (&'a str, &Record<'a>) {
        let target = format!("'{}'", guid(idx));
        self.by_ref
            .iter()
            .find_map(|(&id, row)| {
                (row.kind == kind && row.fields.first() == Some(&target.as_str()))
                    .then_some((id, row))
            })
            .unwrap_or_else(|| panic!("missing {kind} with authored GlobalId {target}"))
    }

    fn frame(&self, id: &str) -> Frame {
        if id == "$" {
            return Frame::ID;
        }
        let row = self.row(id, "IFCLOCALPLACEMENT");
        self.frame(row.fields[0]).compose(self.axes(row.fields[1]))
    }

    fn axes(&self, id: &str) -> Frame {
        let row = self.row(id, "IFCAXIS2PLACEMENT3D");
        let origin = p(self.row(row.fields[0], "IFCCARTESIANPOINT").fields[0]);
        let dir = |index, default| {
            let reference = row.fields[index];
            if reference == "$" {
                default
            } else {
                unit(p(self.row(reference, "IFCDIRECTION").fields[0]))
            }
        };
        let z = dir(1, [0.0, 0.0, 1.0]);
        let x = dir(2, [1.0, 0.0, 0.0]);
        let y = cross(z, x);
        Frame {
            origin,
            axis: [x, y, z],
        }
    }

    fn rep(&self, occurrence: &Record<'a>, identifier: &str) -> (&'a str, &Record<'a>) {
        let definition = self.row(occurrence.fields[6], "IFCPRODUCTDEFINITIONSHAPE");
        let label = format!("'{identifier}'");
        list(definition.fields[2])
            .into_iter()
            .find_map(|id| {
                let row = self.row(id, "IFCSHAPEREPRESENTATION");
                (row.fields[1] == label).then_some((id, row))
            })
            .unwrap_or_else(|| panic!("missing {identifier} in {definition:?}"))
    }

    fn tessellation(&self, occurrence: &Record<'a>, identifier: &str) -> Mesh {
        let (_, repr) = self.rep(occurrence, identifier);
        assert_eq!(repr.fields[2], "'Tessellation'");
        let item = list(repr.fields[3])[0];
        let desc = &self.by_ref[item];
        let frame = self.frame(occurrence.fields[5]);
        let coordinates = self.row(desc.fields[0], "IFCCARTESIANPOINTLIST3D");
        let vertices = list(coordinates.fields[0])
            .into_iter()
            .map(|row| frame.point(p(row)))
            .collect::<Vec<_>>();
        let indices = |row: &str| {
            list(row)
                .into_iter()
                .map(|index| {
                    index
                        .parse::<usize>()
                        .expect("one-based tessellation vertex index")
                        - 1
                })
                .collect::<Vec<_>>()
        };
        let faces = match desc.kind {
            "IFCPOLYGONALFACESET" => list(desc.fields[2])
                .into_iter()
                .map(|id| indices(self.row(id, "IFCINDEXEDPOLYGONALFACE").fields[0]))
                .collect::<Vec<_>>(),
            "IFCTRIANGULATEDFACESET" => list(desc.fields[3]).into_iter().map(indices).collect(),
            kind => panic!("unexpected tessellation item {kind}"),
        };
        Mesh { vertices, faces }
    }

    fn boundary_origin(&self, boundary: &Record<'a>) -> [f64; 3] {
        let space = self.row(boundary.fields[4], "IFCSPACE");
        let frame = self.frame(space.fields[5]);
        let connection = self.row(boundary.fields[6], "IFCCONNECTIONSURFACEGEOMETRY");
        let surface = self.row(connection.fields[0], "IFCCURVEBOUNDEDPLANE");
        let plane = self.row(surface.fields[0], "IFCPLANE");
        let origin = self.axes(plane.fields[0]).origin;
        frame.point(origin)
    }
}

struct Mesh {
    vertices: Vec<[f64; 3]>,
    faces: Vec<Vec<usize>>,
}

impl Mesh {
    fn bounds(&self) -> ([f64; 3], [f64; 3]) {
        self.vertices.iter().fold(
            ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]),
            |(lo, hi), &p| {
                (
                    std::array::from_fn(|i| lo[i].min(p[i])),
                    std::array::from_fn(|i| hi[i].max(p[i])),
                )
            },
        )
    }

    fn volume(&self) -> f64 {
        // A signed tetrahedral sum independent of IFC writer triangulation.
        // Shift the origin to keep the arithmetic stable far from the origin.
        let shift = self.vertices[0];
        self.faces
            .iter()
            .flat_map(|face| {
                let a = sub(self.vertices[face[0]], shift);
                face[1..].windows(2).map(move |pair| {
                    let b = sub(self.vertices[pair[0]], shift);
                    let c = sub(self.vertices[pair[1]], shift);
                    dot(a, cross(b, c)) / 6.0
                })
            })
            .sum::<f64>()
            .abs()
    }
}

fn compare(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-8 * expected.abs().max(1.0),
        "{actual} != {expected}"
    );
}

fn compare_points(actual: [f64; 3], expected: [f64; 3]) {
    for (a, e) in actual.into_iter().zip(expected) {
        compare(a, e);
    }
}

fn boundary(
    ids: [u16; 2],
    room: u16,
    element: u16,
    parent: Option<u16>,
    plane: [f64; 2],
    extents: [f64; 4],
    physical: bool,
) -> Value {
    let [id, corresponding_id] = ids;
    let [x, sign] = plane;
    let [low, high, bottom, top] = extents;
    let mut polygon = [
        [x, low, bottom],
        [x, high, bottom],
        [x, high, top],
        [x, low, top],
    ];
    if sign < 0.0 {
        polygon.reverse();
    }
    json!({
        "id": guid(id),"space_id": guid(room),"element_id": guid(element),
        "kind": if physical {"PHYSICAL"} else {"VIRTUAL"},
        "exposure":"INTERNAL","level_type":"2a","normal":[sign,0,0],"polygon":polygon,
        "corresponding_id":guid(corresponding_id),"parent_boundary_id":parent.map(guid)
    })
}

fn two_rooms(reference: bool, filled: bool, milli: bool) -> (String, f64) {
    let u = if milli { 1_000.0 } else { 1.0 };
    let unit_name = if milli { "mm" } else { "m" };
    let fixture = format!(
        "units(\"{unit_name}\")\n\
         wall = box({t},{depth},{h}, z0=0){cut}\n\
         left_room = box({width},{depth},{h}, z0=0, at=({left},0,0))\n\
         right_room = box({width},{depth},{h}, z0=0, at=({right},0,0))\n\
         aperture = box({opening_depth},{opening_width},{opening_width}, z0={bottom})\n\
         spare_block = box({extra_x},{extra_y},{extra_z}, z0=0, at=({far},0,0))\n\
         {window}",
        t = 0.2 * u,
        depth = 3.0 * u,
        h = 2.5 * u,
        cut = if reference {
            format!(" | cut(box({},{},{}, z0={}))", 0.3 * u, u, u, 0.7 * u)
        } else {
            String::new()
        },
        width = 4.0 * u,
        left = -2.1 * u,
        right = 2.1 * u,
        opening_depth = 0.3 * u,
        opening_width = u,
        bottom = 0.7 * u,
        extra_x = 0.6 * u,
        extra_y = 0.4 * u,
        extra_z = 0.5 * u,
        far = 7.0 * u,
        window = if filled {
            format!("glass = box({},{},{}, z0={})\n", 0.1 * u, u, u, 0.7 * u)
        } else {
            String::new()
        }
    );

    let mut objects = vec![
        json!({"id":guid(2),"ifc_class":"IfcBuilding","name":"Authored building"}),
        json!({"id":guid(3),"ifc_class":"IfcBuildingStorey","name":"Ground level",
            "placement":{"origin":[9.0*u,3.0*u,5.0*u],"rotation_deg":90}}),
        part(
            5,
            "wall",
            "IfcWall",
            "Shared wall",
            [3.0 * u, 4.0 * u, 0.2 * u],
            90.0,
        ),
        part(
            6,
            "left_room",
            "IfcSpace",
            "Left zone room",
            [-2.1 * u, 0.0, 0.0],
            0.0,
        ),
        part(
            7,
            "right_room",
            "IfcSpace",
            "Right zone room",
            [2.1 * u, 0.0, 0.0],
            0.0,
        ),
        part(
            8,
            "aperture",
            "IfcOpeningElement",
            "Through aperture",
            [0.0, 0.0, 0.7 * u],
            0.0,
        ),
    ];
    let mut related = vec![5];
    let mut thermal = vec![json!({
        "element_id":guid(5),"common":{"pset_id":guid(30),"relationship_id":guid(31),"u_value_w_m2_k":0.28}
    })];
    if filled {
        objects.push(part(
            9,
            "glass",
            "IfcWindow",
            "Thermal glass",
            [0.0, 0.0, 0.7 * u],
            0.0,
        ));
        related.push(9);
        thermal.push(json!({
            "element_id":guid(9),"common":{"u_value_w_m2_k":1.25},
            "glazing":{"shgc":0.52,"visible_light_transmittance":0.63,"solar_transmittance":0.36}
        }));
    }
    let filler = filled.then(|| json!({"id":guid(9),"fills_id":guid(24)}));
    let child_element = if filled { 9 } else { 8 };
    let document = json!({
        "project":{"id":guid(1),"name":"Whole model regression"},
        "objects":objects,
        "relationships":[
            relation(11,"aggregates",1,&[2]),
            relation(12,"aggregates",2,&[3]),
            relation(13,"aggregates",3,&[6,7]),
            relation(14,"contains",3,&related),
        ],
        "zones":[{"id":guid(15),"name":"Conditioned pair","predefined_type":"THERMAL",
            "space_ids":[guid(6),guid(7)],"reference_id":guid(16)}],
        "presentation_layers":[{"name":"Analysis objects","product_ids":[guid(5), guid(6)],
            "description":"Whole-model layer","identifier":"P-01"}],
        "space_boundaries":[
            boundary([17,18],6,5,None,[2.0*u,1.0],[-1.5*u,1.5*u,0.0,2.5*u],true),
            boundary([18,17],7,5,None,[-2.0*u,-1.0],[-1.5*u,1.5*u,0.0,2.5*u],true),
            boundary([19,20],6,child_element,Some(17),[2.0*u,1.0],[-0.5*u,0.5*u,0.7*u,1.7*u],filled),
            boundary([20,19],7,child_element,Some(18),[-2.0*u,-1.0],[-0.5*u,0.5*u,0.7*u,1.7*u],filled),
        ],
        "openings":[{"id":guid(8),"host_id":guid(5),"voids_id":guid(23),
                     "mode":if reference {"REFERENCE"} else {"BODY"},"filling":filler}],
        "materials":[
            {"key":"outer","name":"Outer leaf","mass_density_kg_m3":1800.0,
             "thermal_conductivity_w_m_k":0.5,"specific_heat_capacity_j_kg_k":840.0},
            {"key":"membrane","name":"Membrane"},
            {"key":"inner","name":"Inner leaf","thermal_conductivity_w_m_k":0.038}
        ],
        "layer_assignments":[{
            "element_id":guid(5),"association_id":guid(25),"name":"Authored cavity wall","layers":[
                {"material_key":"outer","kind":"SOLID","thickness":0.075*u,"name":"Outer"},
                {"kind":"AIR_GAP","thickness":0.05*u,"name":"Cavity"},
                {"material_key":"membrane","kind":"SOLID","thickness":0.0,"name":"Membrane"},
                {"material_key":"inner","kind":"SOLID","thickness":0.075*u,"name":"Inner"}
            ]
        }],
        "element_thermal":thermal,
    });
    (annotation(&fixture, &document), u)
}

fn assert_layer_stack(file: &File<'_>, wall: &str, units: f64) {
    let (_, assoc) = file.with_guid("IFCRELASSOCIATESMATERIAL", 25);
    assert_eq!(list(assoc.fields[4]), [wall]);
    let stack = file.row(assoc.fields[5], "IFCMATERIALLAYERSET");
    assert_eq!(stack.fields[1], "'Authored cavity wall'");
    let layers = list(stack.fields[0]);
    assert_eq!(layers.len(), 4);
    let expectations = [
        (Some("'Outer leaf'"), 0.075, ".F.", "'Outer'"),
        (None, 0.05, ".U.", "'Cavity'"),
        (Some("'Membrane'"), 0.0, ".F.", "'Membrane'"),
        (Some("'Inner leaf'"), 0.075, ".F.", "'Inner'"),
    ];
    for (id, (name, thickness, ventilated, layer_name)) in layers.into_iter().zip(expectations) {
        let row = file.row(id, "IFCMATERIALLAYER");
        if let Some(name) = name {
            assert_eq!(file.row(row.fields[0], "IFCMATERIAL").fields[0], name);
        } else {
            assert_eq!(row.fields[0], "$", "no synthesized air material");
        }
        compare(
            row.fields[1]
                .parse::<f64>()
                .expect("material layer thickness")
                / units,
            thickness,
        );
        assert_eq!(row.fields[2], ventilated);
        assert_eq!(row.fields[3], layer_name);
    }
    assert_eq!(
        file.rows("IFCMATERIAL")
            .map(|(_, r)| r.fields[0])
            .collect::<std::collections::BTreeSet<_>>(),
        ["'Outer leaf'", "'Membrane'", "'Inner leaf'"]
            .into_iter()
            .collect()
    );
}

fn assert_typed_export(reference: bool, filled: bool, milli: bool) {
    let (source, units) = two_rooms(reference, filled, milli);
    let text = cli(&source);
    let file = File::parse(&text);
    assert_eq!(file.rows("IFCSITE").count(), 0, "no site in the source");
    assert_eq!(file.rows("IFCBUILDING").count(), 1);
    assert_eq!(file.rows("IFCBUILDINGSTOREY").count(), 1);
    assert_eq!(file.rows("IFCSPACE").count(), 2);
    assert_eq!(file.rows("IFCWINDOW").count(), usize::from(filled));
    assert_eq!(file.rows("IFCBUILDINGELEMENTPROXY").count(), 1);
    let (_, unselected) = file
        .rows("IFCBUILDINGELEMENTPROXY")
        .next()
        .expect("untyped original occurrence");
    assert_eq!(unselected.fields[2], "'spare_block'");
    compare(
        file.tessellation(unselected, "Body").volume() / units.powi(3),
        0.12,
    );

    let (wall_id, wall) = file.with_guid("IFCWALL", 5);
    let (aperture_id, aperture) = file.with_guid("IFCOPENINGELEMENT", 8);
    let (storey_id, _) = file.with_guid("IFCBUILDINGSTOREY", 3);
    let (left_id, left) = file.with_guid("IFCSPACE", 6);
    let (right_id, right) = file.with_guid("IFCSPACE", 7);
    let (_, aggregate) = file.with_guid("IFCRELAGGREGATES", 13);
    assert_eq!(aggregate.fields[4], storey_id);
    assert_eq!(list(aggregate.fields[5]), [left_id, right_id]);
    let (_, containment) = file.with_guid("IFCRELCONTAINEDINSPATIALSTRUCTURE", 14);
    assert_eq!(containment.fields[5], storey_id);
    let mut contained = vec![wall_id];
    let filler = filled.then(|| file.with_guid("IFCWINDOW", 9));
    if let Some((fill_id, fill)) = filler {
        contained.push(fill_id);
        let (_, relation) = file.with_guid("IFCRELFILLSELEMENT", 24);
        assert_eq!(&relation.fields[4..], [aperture_id, fill_id]);
        compare(
            file.tessellation(fill, "Body").volume() / units.powi(3),
            0.1,
        );
    } else {
        assert_eq!(file.rows("IFCRELFILLSELEMENT").count(), 0);
    }
    assert_eq!(list(containment.fields[4]), contained);
    let (zone_id, zone) = file.with_guid("IFCSPATIALZONE", 15);
    assert_eq!(zone.fields[8], ".THERMAL.");
    let (_, membership) = file.with_guid("IFCRELREFERENCEDINSPATIALSTRUCTURE", 16);
    assert_eq!(list(membership.fields[4]), [left_id, right_id]);
    assert_eq!(membership.fields[5], zone_id);

    // Check geometry in world coordinates after arbitrary authored IFC reference frames.
    let wall_body = file.tessellation(wall, "Body");
    let (wall_min, wall_max) = wall_body.bounds();
    compare_points(scale(wall_min, 1.0 / units), [-0.1, -1.5, 0.0]);
    compare_points(scale(wall_max, 1.0 / units), [0.1, 1.5, 2.5]);
    let (left_min, left_max) = file.tessellation(left, "Body").bounds();
    let (right_min, right_max) = file.tessellation(right, "Body").bounds();
    compare_points(scale(left_min, 1.0 / units), [-4.1, -1.5, 0.0]);
    compare_points(scale(left_max, 1.0 / units), [-0.1, 1.5, 2.5]);
    compare_points(scale(right_min, 1.0 / units), [0.1, -1.5, 0.0]);
    compare_points(scale(right_max, 1.0 / units), [4.1, 1.5, 2.5]);

    let (_, voiding) = file.with_guid("IFCRELVOIDSELEMENT", 23);
    assert_eq!(&voiding.fields[4..], [wall_id, aperture_id]);
    assert_eq!(file.rows("IFCRELVOIDSELEMENT").count(), 1);
    let aperture_kind = if reference { "Reference" } else { "Body" };
    let (h0, h1) = file.tessellation(aperture, aperture_kind).bounds();
    // For this rectangular opening fixture, compute the volume a consumer may subtract.
    let overlap = (0..3)
        .map(|i| (wall_max[i].min(h1[i]) - wall_min[i].max(h0[i])).max(0.0))
        .product::<f64>();
    compare(overlap / units.powi(3), 0.2);
    let gross = wall_body.volume() / units.powi(3);
    compare(gross, if reference { 1.3 } else { 1.5 });
    let net = if reference {
        gross
    } else {
        gross - overlap / units.powi(3)
    };
    compare(net, 1.3);

    let (ba_id, ba) = file.with_guid("IFCRELSPACEBOUNDARY2NDLEVEL", 17);
    let (bb_id, bb) = file.with_guid("IFCRELSPACEBOUNDARY2NDLEVEL", 18);
    let (ca_id, ca) = file.with_guid("IFCRELSPACEBOUNDARY2NDLEVEL", 19);
    let (cb_id, cb) = file.with_guid("IFCRELSPACEBOUNDARY2NDLEVEL", 20);
    assert_eq!(&ba.fields[4..6], [left_id, wall_id]);
    assert_eq!(&bb.fields[4..6], [right_id, wall_id]);
    assert_eq!(&ba.fields[9..], ["$", bb_id]);
    assert_eq!(&bb.fields[9..], ["$", ba_id]);
    assert_eq!(&ca.fields[9..], [ba_id, cb_id]);
    assert_eq!(&cb.fields[9..], [bb_id, ca_id]);
    assert_eq!(
        ca.fields[5],
        filler.map_or(aperture_id, |(fill_id, _)| fill_id)
    );
    assert_eq!(
        ca.fields[7],
        if filled { ".PHYSICAL." } else { ".VIRTUAL." }
    );
    compare(file.boundary_origin(ba)[0] / units, -0.1);
    compare(file.boundary_origin(bb)[0] / units, 0.1);

    let (_, layer) = file
        .rows("IFCPRESENTATIONLAYERASSIGNMENT")
        .next()
        .expect("authored presentation layer");
    assert_eq!(layer.fields[0], "'Analysis objects'");
    assert_eq!(layer.fields[3], "'P-01'");
    assert_eq!(
        list(layer.fields[2]),
        [file.rep(wall, "Body").0, file.rep(left, "Body").0]
    );
    assert_layer_stack(&file, wall_id, units);
    if milli {
        assert!(text.contains("IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);"));
    } else {
        assert!(text.contains("IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);"));
    }
    for (name, value) in [
        (
            "ThermalTransmittance",
            "IFCTHERMALTRANSMITTANCEMEASURE(0.28)",
        ),
        ("MassDensity", "IFCMASSDENSITYMEASURE(1800.0)"),
        (
            "ThermalConductivity",
            "IFCTHERMALCONDUCTIVITYMEASURE(0.038)",
        ),
        (
            "SpecificHeatCapacity",
            "IFCSPECIFICHEATCAPACITYMEASURE(840.0)",
        ),
    ] {
        assert!(file
            .rows("IFCPROPERTYSINGLEVALUE")
            .any(|(_, row)| row.fields[0] == format!("'{name}'") && row.fields[2] == value));
    }
    if filled {
        for (name, value) in [
            ("SolarHeatGainTransmittance", 0.52),
            ("SolarTransmittance", 0.36),
            ("VisibleLightTransmittance", 0.63),
        ] {
            assert!(file
                .rows("IFCPROPERTYSINGLEVALUE")
                .any(|(_, row)| row.fields[0] == format!("'{name}'")
                    && row.fields[2] == format!("IFCNORMALISEDRATIOMEASURE({value})")));
        }
    }
}

#[test]
fn body_aperture_filling_and_both_authored_layer_types_export_the_whole_model() {
    assert_typed_export(false, true, false);
}

#[test]
fn reference_aperture_remains_precut_and_unfilled_with_millimetre_source_units() {
    assert_typed_export(true, false, true);
}

#[test]
fn default_export_requires_neither_wall_nor_building_structure_and_never_uses_a_selection_list() {
    let text = cli("units(\"m\")\nplate = box(1,2,0.2, z0=0)\n");
    let file = File::parse(&text);
    for class in [
        "IFCWALL",
        "IFCSITE",
        "IFCBUILDING",
        "IFCBUILDINGSTOREY",
        "IFCSPACE",
        "IFCMATERIAL",
    ] {
        assert_eq!(file.rows(class).count(), 0, "invented {class}");
    }
    let (_, only) = file
        .rows("IFCBUILDINGELEMENTPROXY")
        .next()
        .expect("only source occurrence");
    assert_eq!(only.fields[2], "'plate'");
    compare(file.tessellation(only, "Body").volume(), 0.4);
}

#[test]
fn positioned_wall_and_slab_layers_use_swept_solids_but_roof_thermal_data_does_not_invent_layers() {
    let source = r#"units("mm")
panel = box(4000,200,2500,z0=0)
floor_plate = box(4000,3000,200,z0=-200)
roof_plate = box(4000,3000,200,z0=2500)
"#;
    let metadata = json!({
        "objects":[
            part(5,"panel","IfcWall","Positioned wall",[0.0;3],0.0),
            part(6,"floor_plate","IfcSlab","Positioned slab",[0.0;3],0.0),
            part(7,"roof_plate","IfcRoof","Roof with U-value only",[0.0;3],0.0)
        ],
        "materials":[
            {"key":"outer","name":"Authored facings","mass_density_kg_m3":1800.0},
            {"key":"inner","name":"Authored insulation","thermal_conductivity_w_m_k":0.038}
        ],
        "layer_assignments":[
            {"element_id":guid(5),"association_id":guid(11),"axis":"AXIS2","sense":"POSITIVE",
                "offset":-100.0,"wall_axis":[-2000.0,2000.0],"layers":[
                    {"material_key":"outer","kind":"SOLID","thickness":40.0},
                    {"material_key":"inner","kind":"SOLID","thickness":120.0},
                    {"material_key":"outer","kind":"SOLID","thickness":40.0}
                ]},
            {"element_id":guid(6),"association_id":guid(12),"axis":"AXIS3","sense":"NEGATIVE",
                "offset":200.0,"layers":[
                    {"material_key":"outer","kind":"SOLID","thickness":100.0},
                    {"material_key":"inner","kind":"SOLID","thickness":100.0}
                ]}
        ],
        "element_thermal":[
            {"element_id":guid(5),"common":{"u_value_w_m2_k":0.28}},
            {"element_id":guid(6),"common":{"u_value_w_m2_k":0.24}},
            {"element_id":guid(7),"common":{"u_value_w_m2_k":0.31}}
        ]
    });
    let text = cli(&annotation(source, &metadata));
    let file = File::parse(&text);
    let (wall_id, wall) = file.with_guid("IFCWALL", 5);
    let (slab_id, slab) = file.with_guid("IFCSLAB", 6);
    let (roof_id, roof) = file.with_guid("IFCROOF", 7);
    for (occurrence, dims) in [(wall, [4.0, 0.2, 2.5]), (slab, [4.0, 3.0, 0.2])] {
        let (_, repr) = file.rep(occurrence, "Body");
        assert_eq!(repr.fields[2], "'SweptSolid'");
        let solid = file.row(list(repr.fields[3])[0], "IFCEXTRUDEDAREASOLID");
        let profile = file.row(solid.fields[0], "IFCRECTANGLEPROFILEDEF");
        compare(
            profile.fields[3]
                .parse::<f64>()
                .expect("profile X dimension")
                / 1000.0,
            dims[0],
        );
        compare(
            profile.fields[4]
                .parse::<f64>()
                .expect("profile Y dimension")
                / 1000.0,
            dims[1],
        );
        compare(
            solid.fields[3].parse::<f64>().expect("extrusion depth") / 1000.0,
            dims[2],
        );
    }
    let (_, axis) = file.rep(wall, "Axis");
    assert_eq!(axis.fields[2], "'Curve2D'");
    let line = file.row(list(axis.fields[3])[0], "IFCPOLYLINE");
    let ends = list(line.fields[0]);
    assert_eq!(
        file.row(ends[0], "IFCCARTESIANPOINT").fields[0],
        "(-2000.0,0.0)"
    );
    assert_eq!(
        file.row(ends[1], "IFCCARTESIANPOINT").fields[0],
        "(2000.0,0.0)"
    );
    for (id, occurrence, axis, sense, offset, expected) in [
        (
            11,
            wall_id,
            ".AXIS2.",
            ".POSITIVE.",
            "-100.0",
            vec![40.0, 120.0, 40.0],
        ),
        (
            12,
            slab_id,
            ".AXIS3.",
            ".NEGATIVE.",
            "200.0",
            vec![100.0, 100.0],
        ),
    ] {
        let (_, assoc) = file.with_guid("IFCRELASSOCIATESMATERIAL", id);
        assert_eq!(list(assoc.fields[4]), [occurrence]);
        let usage = file.row(assoc.fields[5], "IFCMATERIALLAYERSETUSAGE");
        assert_eq!(&usage.fields[1..4], [axis, sense, offset]);
        let set = file.row(usage.fields[0], "IFCMATERIALLAYERSET");
        let actual: Vec<f64> = list(set.fields[0])
            .iter()
            .map(|id| {
                file.row(id, "IFCMATERIALLAYER").fields[1]
                    .parse()
                    .expect("material layer thickness")
            })
            .collect();
        assert_eq!(actual, expected);
    }
    assert!(file
        .rows("IFCRELASSOCIATESMATERIAL")
        .all(|(_, a)| !list(a.fields[4]).contains(&roof_id)));
    compare(file.tessellation(roof, "Body").volume() / 1e9, 2.4);
    for (name, value) in [
        ("Pset_WallCommon", 0.28),
        ("Pset_SlabCommon", 0.24),
        ("Pset_RoofCommon", 0.31),
    ] {
        let (_, set) = file
            .rows("IFCPROPERTYSET")
            .find(|(_, s)| s.fields[2] == format!("'{name}'"))
            .expect("authored occurrence property set");
        let val = file.row(list(set.fields[4])[0], "IFCPROPERTYSINGLEVALUE");
        assert_eq!(val.fields[0], "'ThermalTransmittance'");
        assert_eq!(
            val.fields[2],
            format!("IFCTHERMALTRANSMITTANCEMEASURE({value})")
        );
    }
}

#[test]
fn authored_door_globalid_survives_source_rename_and_does_not_move_geometry() {
    for (node, width, angle) in [("leaf", 0.8, 0.0), ("renamed_leaf", 1.1, 120.0)] {
        let source = format!("units(\"m\")\n{node} = box(0.06,{width},2.1,z0=0,at=(5,8,0))\n");
        let model = json!({"objects":[{
            "select":{"kind":"part","name":node},"id":guid(41),"ifc_class":"IfcDoor",
            "name":"Stable door identity","tag":"D-01","predefined_type":"DOOR",
            "overall_height":2.1,"overall_width":width,"door_operation_type":"SINGLE_SWING_LEFT",
            "placement":{"origin":[9,10,3],"rotation_deg":angle}
        }]});
        let text = cli(&annotation(&source, &model));
        let file = File::parse(&text);
        let (_, door) = file.with_guid("IFCDOOR", 41);
        assert_eq!(door.fields[2], "'Stable door identity'");
        assert_eq!(door.fields[7], "'D-01'");
        assert_eq!(door.fields[10], ".DOOR.");
        assert_eq!(door.fields[11], ".SINGLE_SWING_LEFT.");
        compare(door.fields[8].parse().expect("door OverallHeight"), 2.1);
        compare(door.fields[9].parse().expect("door OverallWidth"), width);
        let door_mesh = file.tessellation(door, "Body");
        let (lo, hi) = door_mesh.bounds();
        compare_points(lo, [4.97, 8.0 - width / 2.0, 0.0]);
        compare_points(hi, [5.03, 8.0 + width / 2.0, 2.1]);
        compare(door_mesh.volume(), width * 2.1 * 0.06);
    }
}

struct Seed(u64);

impl Seed {
    fn next(&mut self) -> u64 {
        // SplitMix64. Fixed seeds deliberately give repeatable CI input.
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^ (x >> 31)
    }

    fn between(&mut self, min: i32, max: i32) -> i32 {
        min + (self.next() % u64::try_from(max - min + 1).expect("generator range is nonempty"))
            as i32
    }
}

struct BoxCase {
    index: u16,
    size_m: [f64; 3],
    world_m: [f64; 3],
    euler: [i32; 3],
    typed: bool,
}

impl BoxCase {
    fn name(&self) -> String {
        format!("part_{}", self.index)
    }

    fn vertices(&self) -> Vec<[f64; 3]> {
        // Reference transform: apply X, Y, then Z around the local origin.
        let [(sx, cx), (sy, cy), (sz, cz)] =
            self.euler.map(|d| f64::from(d).to_radians().sin_cos());
        (0..8)
            .map(|bits| {
                let [x, y, z] = std::array::from_fn(|axis| {
                    let sign = if bits & (1 << axis) == 0 { -1.0 } else { 1.0 };
                    sign * self.size_m[axis] / 2.0
                });
                let r1 = [x, cx * y - sx * z, sx * y + cx * z];
                let r2 = [cy * r1[0] + sy * r1[2], r1[1], -sy * r1[0] + cy * r1[2]];
                let r3 = [cz * r2[0] - sz * r2[1], sz * r2[0] + cz * r2[1], r2[2]];
                add(r3, self.world_m)
            })
            .collect()
    }
}

#[test]
fn seeded_whole_model_readback_preserves_every_randomized_box() {
    use std::fmt::Write as _;
    let seeds = [
        0x243f_6a88_85a3_08d3,
        0x1319_8a2e_0370_7344,
        0xa409_3822_299f_31d0,
        0x082e_fa98_ec4e_6c89,
        0x4528_21e6_38d0_1377,
        0xbe54_66cf_34e9_0c6c,
        0xc0ac_29b7_c97c_50dd,
        0x3f84_d5b5_b547_0917,
        0x9216_d5d9_8979_fb1b,
    ];
    for (sample, seed) in seeds.into_iter().enumerate() {
        let run = std::panic::catch_unwind(|| {
            let mut rng = Seed(seed);
            let unit = match sample % 3 {
                0 => ("m", 1.0, "$"),
                1 => ("mm", 1_000.0, ".MILLI."),
                _ => ("cm", 100.0, ".CENTI."),
            };
            let cases: Vec<_> = (0..rng.between(1, 13))
                .map(|i| BoxCase {
                    index: i.try_into().expect("bounded case index"),
                    size_m: std::array::from_fn(|_| f64::from(rng.between(2, 33)) / 10.0),
                    world_m: std::array::from_fn(|_| f64::from(rng.between(-201, 202)) / 4.0),
                    euler: std::array::from_fn(|_| rng.between(-179, 179)),
                    typed: rng.between(0, 3) == 0,
                })
                .collect();
            let mut order = (0..cases.len()).collect::<Vec<_>>();
            for j in (1..order.len()).rev() {
                let k = rng.between(0, j.try_into().expect("bounded shuffle index")) as usize;
                order.swap(j, k);
            }
            let mut script = format!("units(\"{}\")\n", unit.0);
            let mut objects = Vec::new();
            for index in order {
                let c = &cases[index];
                let [a, b, d] = scale(c.size_m, unit.1);
                let [x, y, z] = scale(c.world_m, unit.1);
                let [rx, ry, rz] = c.euler;
                let name = c.name();
                writeln!(
                    script,
                    "{name} = box({a},{b},{d}) | rot({rx},{ry},{rz}) | move({x},{y},{z})"
                )
                .expect("write generated Sculta statement");
                if c.typed {
                    objects.push(
                        json!({"select":{"kind":"part","name":name}, "id":guid(200+c.index),
                                        "ifc_class":"IfcPlate","predefined_type":"SHEET"}),
                    );
                }
            }
            let text = cli(&annotation(&script, &json!({"objects":objects})));
            let file = File::parse(&text);
            assert!(text.contains(&format!("IFCSIUNIT(*,.LENGTHUNIT.,{},.METRE.);", unit.2)));
            assert_eq!(
                file.rows("IFCSITE").count()
                    + file.rows("IFCBUILDING").count()
                    + file.rows("IFCBUILDINGSTOREY").count()
                    + file.rows("IFCWALL").count(),
                0
            );
            assert_eq!(file.rows("IFCPLATE").count(), objects.len());
            assert_eq!(
                file.rows("IFCBUILDINGELEMENTPROXY").count(),
                cases.len() - objects.len()
            );
            let mut seen = std::collections::BTreeSet::new();
            for c in &cases {
                let name = format!("'{}'", c.name());
                let (kind, id) = if c.typed {
                    ("IFCPLATE", Some(guid(200 + c.index)))
                } else {
                    ("IFCBUILDINGELEMENTPROXY", None)
                };
                let (_, entity) = file
                    .rows(kind)
                    .find(|(_, row)| row.fields[2] == name)
                    .expect("generated source occurrence in IFC");
                if let Some(id) = id {
                    assert_eq!(entity.fields[0], format!("'{id}'"));
                    assert_eq!(entity.fields[8], ".SHEET.");
                }
                assert!(seen.insert(entity.fields[0]), "reused occurrence GlobalId");
                let mesh = file.tessellation(entity, "Body");
                compare(
                    mesh.volume() / unit.1.powi(3),
                    c.size_m.into_iter().product(),
                );
                assert_eq!(mesh.vertices.len(), 8);
                let expected = c.vertices();
                for v in mesh.vertices {
                    let v = scale(v, 1.0 / unit.1);
                    assert!(
                        expected.iter().any(|e| {
                            e.iter()
                                .zip(v)
                                .all(|(&x, y)| (x - y).abs() <= 1e-8 * x.abs().max(1.0))
                        }),
                        "unexpected vertex {v:?} for {name}"
                    );
                }
            }
        });
        if let Err(failure) = run {
            eprintln!("Reproduce seeded scene: sample={sample}, seed=0x{seed:016x}");
            std::panic::resume_unwind(failure);
        }
    }
}

#[test]
fn errors_do_not_publish_incomplete_ifc_or_replace_an_existing_file() {
    let dir = Scratch::new();
    let out = dir.0.join("whole.ifc");
    let source = "units(\"m\")\nplate = box(1,2,0.2,z0=0)\n";
    let stale = json!({"objects":[{
        "select":{"kind":"part","name":"absent"},
        "id":guid(5),"ifc_class":"IfcSlab",
    }]});
    let rejected = run_cli(&annotation(source, &stale), &out);
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("matches no occurrence"));
    assert!(!out.exists());
    assert_eq!(
        std::fs::read_dir(&dir.0)
            .expect("read output directory")
            .count(),
        0,
        "orphan staging file"
    );

    std::fs::write(&out, "preexisting artifact").expect("create existing-file sentinel");
    let rejected = run_cli(source, &out);
    assert!(!rejected.status.success());
    assert_eq!(
        std::fs::read_to_string(&out).expect("read existing-file sentinel"),
        "preexisting artifact"
    );
    assert_eq!(
        std::fs::read_dir(&dir.0)
            .expect("read output directory")
            .count(),
        1,
        "orphan staging file"
    );
}

#[test]
fn optional_boundary_geometry_pairing_and_zone_details_do_not_block_export() {
    let source = "room = box(2,2,2)\nslab = box(2,2,0.2)\nother = box(0.1,0.2,0.3)";
    let model = json!({
        "objects": [
            {"select":{"kind":"part","name":"room"},"id":guid(1),"ifc_class":"IfcSpace"},
            {"select":{"kind":"part","name":"slab"},"id":guid(2),"ifc_class":"IfcSlab"}
        ],
        "zones": [{}],
        "space_boundaries": [
            {"space_id":guid(1),"element_id":guid(2),"level_type":"2a"}
        ]
    });
    let text = cli(&annotation(source, &model));
    let out = File::parse(&text);
    let (_, zone) = out
        .rows("IFCSPATIALZONE")
        .next()
        .expect("authored untyped zone");
    assert_eq!(zone.fields[2], "$");
    assert_eq!(zone.fields[8], "$");
    let (_, boundary) = out
        .rows("IFCRELSPACEBOUNDARY2NDLEVEL")
        .next()
        .expect("single authored boundary");
    assert_eq!(boundary.fields[3], "'2a'");
    assert_eq!(boundary.fields[6], "$");
    assert_eq!(boundary.fields[7], ".NOTDEFINED.");
    assert_eq!(boundary.fields[8], ".NOTDEFINED.");
    assert_eq!(boundary.fields[10], "$");
    assert_eq!(out.rows("IFCBUILDINGELEMENTPROXY").count(), 1);
    assert_eq!(
        out.rows("IFCBUILDING").count()
            + out.rows("IFCBUILDINGSTOREY").count()
            + out.rows("IFCWALL").count(),
        0
    );
}

#[test]
fn exports_base_first_and_second_boundary_forms_without_guessing_a_level() {
    let source = "room = box(2,2,2)\nslab = box(2,2,0.2)";
    let model = json!({
        "objects": [
            {"select":{"kind":"part","name":"room"},"id":guid(1),"ifc_class":"IfcSpace"},
            {"select":{"kind":"part","name":"slab"},"id":guid(2),"ifc_class":"IfcSlab"}
        ],
        "space_boundaries": [
            {"id":guid(3),"space_id":guid(1),"element_id":guid(2)},
            {"id":guid(4),"space_id":guid(1),"element_id":guid(2),"level":"first"},
            {"id":guid(5),"space_id":guid(1),"element_id":guid(2),"parent_boundary_id":guid(4)},
            {"id":guid(6),"space_id":guid(1),"element_id":guid(2),"level":"second"}
        ]
    });
    let text = cli(&annotation(source, &model));
    let out = File::parse(&text);
    let generic = out.rows("IFCRELSPACEBOUNDARY").collect::<Vec<_>>();
    let first = out.rows("IFCRELSPACEBOUNDARY1STLEVEL").collect::<Vec<_>>();
    let second = out.rows("IFCRELSPACEBOUNDARY2NDLEVEL").collect::<Vec<_>>();
    assert_eq!((generic.len(), first.len(), second.len()), (1, 2, 1));
    assert_eq!(
        (
            generic[0].1.fields.len(),
            first[0].1.fields.len(),
            second[0].1.fields.len()
        ),
        (9, 10, 11)
    );
    assert_eq!(first[1].1.fields[9], first[0].0);
    assert_eq!(second[0].1.fields[10], "$");
}

fn curtain_wall_thermal_fixture(u_value: f64) -> Value {
    json!({
        "objects":[
            part(5,"assembly","IfcCurtainWall","Assembly with supplied U-value",[4.0,5.0,6.0],90.0),
            part(6,"panel","IfcPlate","Authored panel",[0.0;3],0.0),
            part(7,"second","IfcCurtainWall","Assembly with no U-value",[0.0;3],0.0)
        ],
        "relationships":[relation(20,"aggregates",5,&[6])],
        "element_thermal":[{"element_id":guid(5),"common":{
            "u_value_w_m2_k":u_value,"pset_id":guid(21),"relationship_id":guid(22)
        }}]
    })
}

const CURTAIN_WALL_THERMAL_SCENE: &str = r#"units("m")
assembly = box(3.0,0.2,2.4,z0=0)
panel = box(2.8,0.03,2.2,z0=0)
second = box(2.0,0.2,2.4,z0=0)
"#;

#[test]
fn curtain_wall_exports_only_its_authored_assembly_u_value_and_preserves_geometry() {
    for value in [1.375, 0.0, 0.000125] {
        let data = curtain_wall_thermal_fixture(value);
        let wire = cli(&annotation(CURTAIN_WALL_THERMAL_SCENE, &data));
        let file = File::parse(&wire);
        let (assembly_id, assembly) = file.with_guid("IFCCURTAINWALL", 5);
        let (panel_id, _) = file.with_guid("IFCPLATE", 6);
        let (_, second) = file.with_guid("IFCCURTAINWALL", 7);
        let (set_id, set) = file.with_guid("IFCPROPERTYSET", 21);
        let (_, bind) = file.with_guid("IFCRELDEFINESBYPROPERTIES", 22);
        assert_eq!(list(bind.fields[4]), [assembly_id]);
        assert_eq!(bind.fields[5], set_id);
        assert_eq!(set.fields[2], "'Pset_CurtainWallCommon'");
        assert_eq!(
            file.rows("IFCPROPERTYSET")
                .filter(|(_, row)| row.fields[2] == "'Pset_CurtainWallCommon'")
                .count(),
            1
        );
        let property = file.row(list(set.fields[4])[0], "IFCPROPERTYSINGLEVALUE");
        assert_eq!(property.fields[0], "'ThermalTransmittance'");
        assert_eq!(
            property.fields[2]
                .strip_prefix("IFCTHERMALTRANSMITTANCEMEASURE(")
                .and_then(|token| token.strip_suffix(')'))
                .and_then(|number| number.parse::<f64>().ok()),
            Some(value)
        );
        assert_eq!(
            file.row(property.fields[3], "IFCDERIVEDUNIT").fields[1],
            ".THERMALTRANSMITTANCEUNIT."
        );
        let (_, agg) = file.with_guid("IFCRELAGGREGATES", 20);
        assert_eq!(agg.fields[4], assembly_id);
        assert_eq!(list(agg.fields[5]), [panel_id]);
        assert_eq!(file.rows("IFCMATERIAL").count(), 0);

        let mut omitted = data;
        omitted.as_object_mut().unwrap().remove("element_thermal");
        let baseline = cli(&annotation(CURTAIN_WALL_THERMAL_SCENE, &omitted));
        let control = File::parse(&baseline);
        assert_eq!(
            control
                .rows("IFCPROPERTYSET")
                .filter(|(_, row)| row.fields[2] == "'Pset_CurtainWallCommon'")
                .count(),
            0
        );
        for (n, item) in [(5, assembly), (7, second)] {
            let (_, prior) = control.with_guid("IFCCURTAINWALL", n);
            let current = file.tessellation(item, "Body");
            let previous = control.tessellation(prior, "Body");
            compare(current.volume(), previous.volume());
            let (lo, hi) = current.bounds();
            let (prior_lo, prior_hi) = previous.bounds();
            compare_points(lo, prior_lo);
            compare_points(hi, prior_hi);
        }
    }
}

#[test]
fn curtain_wall_thermal_authoring_refuses_wrong_targets_and_optical_glazing_atomically() {
    let mut panel = curtain_wall_thermal_fixture(1.375);
    panel["element_thermal"][0]["element_id"] = json!(guid(6));
    let mut optical = curtain_wall_thermal_fixture(1.375);
    optical["element_thermal"][0]["glazing"] = json!({"shgc":0.44});
    let mut unknown = curtain_wall_thermal_fixture(1.375);
    unknown["element_thermal"][0]["element_id"] = json!(guid(999));
    for (model, reason) in [
        (panel, "IfcDoor or IfcCurtainWall"),
        (optical, "requires ifc_class IfcWindow or IfcDoor"),
        (unknown, "unknown object"),
    ] {
        let dir = Scratch::new();
        let script = annotation(CURTAIN_WALL_THERMAL_SCENE, &model);
        let missing = dir.0.join("missing.ifc");
        let existing = dir.0.join("existing.ifc");
        std::fs::write(&existing, b"previous IFC bytes").unwrap();
        for path in [&missing, &existing] {
            let output = run_cli(&script, path);
            assert!(!output.status.success());
            let diagnostic = String::from_utf8_lossy(&output.stderr);
            assert!(
                diagnostic.contains("element_thermal") && diagnostic.contains(reason),
                "{diagnostic}"
            );
        }
        assert!(!missing.exists());
        assert_eq!(std::fs::read(existing).unwrap(), b"previous IFC bytes");
    }
}

fn raw_curtain_wall_pset(member: u16, wrapped: bool) -> Value {
    let property = json!({"entity":"IfcPropertySingleValue","key":"existing-tag",
        "fields":{"Name":"BuilderNote","NominalValue":{"as":"IfcLabel","value":"Authored separately"}}});
    let set = json!({"entity":"IfcPropertySet","key":"existing-envelope",
        "fields":{"GlobalId":guid(34),"Name":"Pset_CurtainWallCommon","HasProperties":[{"ref":"existing-tag"}]}});
    let definition = if wrapped {
        json!({"as":"IfcPropertySetDefinitionSet","value":[{"ref":guid(34)}]})
    } else {
        json!({"ref":"existing-envelope"})
    };
    json!([property, set, {"entity":"IfcRelDefinesByProperties","fields":{
        "GlobalId":guid(35),"RelatedObjects":[{"ref":guid(member)}],
        "RelatingPropertyDefinition":definition
    }}])
}

#[test]
fn curtain_wall_thermal_refuses_duplicate_occurrence_sets_across_authoring_routes() {
    let seed = curtain_wall_thermal_fixture(1.375);
    let mut repeated = seed.clone();
    repeated["element_thermal"].as_array_mut().unwrap().push(json!({
        "element_id":guid(5),"common":{"u_value_w_m2_k":0.7,"pset_id":guid(30),"relationship_id":guid(31)}
    }));
    let mut generic = seed.clone();
    generic["property_sets"] = json!([{"id":guid(30),"relationship_id":guid(31),
        "name":"Pset_CurtainWallCommon","object_ids":[guid(5)],"properties":[{
            "kind":"single","name":"BuilderNote","value":{"type":"label","value":"Authored separately"}
        }]
    }]);
    let mut direct = seed.clone();
    direct["ifc_records"] = raw_curtain_wall_pset(5, false);
    let mut selected = seed.clone();
    selected["ifc_records"] = raw_curtain_wall_pset(5, true);
    for model in [repeated, generic, direct, selected] {
        let dir = Scratch::new();
        let path = dir.0.join("not-written.ifc");
        let p = run_cli(&annotation(CURTAIN_WALL_THERMAL_SCENE, &model), &path);
        let message = String::from_utf8_lossy(&p.stderr);
        assert!(
            message.contains("Pset_CurtainWallCommon")
                && message.contains("IfcObject.UniquePropertySetNames"),
            "{message}"
        );
        assert!(!p.status.success());
        assert!(!path.exists());
    }
    let mut other = seed;
    other["ifc_records"] = raw_curtain_wall_pset(7, true);
    let text = cli(&annotation(CURTAIN_WALL_THERMAL_SCENE, &other));
    let out = File::parse(&text);
    let (a, _) = out.with_guid("IFCCURTAINWALL", 5);
    let (b, _) = out.with_guid("IFCCURTAINWALL", 7);
    let (_, native) = out.with_guid("IFCRELDEFINESBYPROPERTIES", 22);
    let (_, raw) = out.with_guid("IFCRELDEFINESBYPROPERTIES", 35);
    assert_eq!(list(native.fields[4]), [a]);
    assert_eq!(list(raw.fields[4]), [b]);
    assert_eq!(
        out.rows("IFCPROPERTYSET")
            .filter(|(_, row)| row.fields[2] == "'Pset_CurtainWallCommon'")
            .count(),
        2
    );
}

#[test]
fn curtain_wall_thermal_keeps_decimal_value_or_refuses_before_writing() {
    let source = annotation(
        CURTAIN_WALL_THERMAL_SCENE,
        &curtain_wall_thermal_fixture(1.375),
    );
    let same_value = source.replacen("1.375", "137500e-5", 1);
    assert!(cli(&same_value).contains("IFCTHERMALTRANSMITTANCEMEASURE(1.375)"));
    let lossy = source.replacen("1.375", "1.375000000000000000001", 1);
    let dir = Scratch::new();
    let path = dir.0.join("not-written.ifc");
    let result = run_cli(&lossy, &path);
    let diagnostic = String::from_utf8_lossy(&result.stderr);
    assert!(
        diagnostic.contains("common.u_value_w_m2_k")
            && diagnostic.contains("without changing its value"),
        "{diagnostic}"
    );
    assert!(!result.status.success());
    assert!(!path.exists());
}
