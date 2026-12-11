//! Geometry for one evaluated Sculta occurrence. This is not a solid validator.

use crate::{geometry::IfcLength, ExportError};
use sculta_core::{instancing::Trs, math::Vec3, PolyMesh, Unit};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug)]
pub(crate) struct SceneBody {
    /// Translation in the declared IFC length unit, written in the object placement.
    pub(crate) origin: Vec3,
    /// Local points in the declared IFC length unit, including rotation and scale.
    pub(crate) points: Vec<Vec3>,
    /// Simple face loops, with one-based STEP point-list indices.
    pub(crate) faces: Vec<Vec<usize>>,
    /// Source material index for each emitted face, including tessellated faces.
    pub(crate) face_materials: Vec<usize>,
    /// Zero-based source polygon index for each emitted IFC face.
    pub(crate) source_face_indices: Vec<usize>,
    /// Every emitted edge is paired with an oppositely directed edge.
    /// This does not certify geometric validity or a watertight solid.
    pub(crate) closed: bool,
}

/// Prepare geometry without changing the model or requiring it to form closed solids.
///
/// The object placement carries translation. Its axes must be unrotated, since
/// the points already carry the full linear transform. An orientation-reversing
/// transform reverses each loop once. Preserve polygon loops unless a non-planar
/// face needs the same triangulation used by Sculta. Point-only geometry is
/// returned with no faces; only a mesh with no points or faces returns `None`.
pub(crate) fn prepare(
    mesh: &PolyMesh,
    trs: Trs,
    unit: Unit,
    label: &str,
) -> Result<Option<SceneBody>, ExportError> {
    let error = |message: &str| ExportError::Geometry(format!("{label}: {message}"));

    // Validate before the geometryless early return: an invalid placement cannot
    // be represented by an IFC point even if the occurrence has no shape.
    if trs
        .translation
        .iter()
        .chain(&trs.rotation)
        .chain(&trs.scale)
        .any(|v| !v.is_finite())
    {
        return Err(error("instance transform contains non-finite values"));
    }
    if mesh.verts.is_empty() && mesh.faces.is_empty() {
        return Ok(None);
    }

    let scale = IfcLength::model_scale(unit);
    let origin = Vec3::from_array(trs.translation) * scale;
    if !origin.is_finite() {
        return Err(error("placement overflows declared IFC length units"));
    }
    let linear = trs.linear_mat3();
    let mut points = Vec::with_capacity(mesh.verts.len());
    for (index, point) in mesh.verts.iter().enumerate() {
        let local = point.mul_mat3(&linear) * scale;
        if !local.is_finite() || !(origin + local).is_finite() {
            return Err(error(&format!(
                "vertex {} cannot be represented by finite IFC coordinates",
                index + 1
            )));
        }
        points.push(local);
    }

    let reflected = !trs.scale.contains(&0.0)
        && (trs.scale.iter().filter(|&&value| value < 0.0).count() % 2 == 1);
    let mut faces = Vec::with_capacity(mesh.faces.len());
    let mut face_materials = Vec::with_capacity(mesh.faces.len());
    let mut source_face_indices = Vec::with_capacity(mesh.faces.len());
    for (index, face) in mesh.faces.iter().enumerate() {
        let face_error = |message: &str| error(&format!("face {}: {message}", index + 1));
        if face.verts.len() < 3 || face.verts.iter().any(|&v| v >= points.len()) {
            return Err(face_error("expected at least three valid vertex indices"));
        }
        if face.verts.iter().copied().collect::<BTreeSet<_>>().len() != face.verts.len() {
            return Err(face_error("a polygon loop repeats a vertex index"));
        }

        match face_plane(&points, &face.verts) {
            FacePlane::Planar => {
                faces.push(ifc_loop(&face.verts, reflected));
                face_materials.push(usize::from(face.mat_id));
                source_face_indices.push(index);
            }
            FacePlane::NonPlanar => {
                let triangles = mesh.triangulate_face(index);
                if triangles.len() != face.verts.len() - 2 || triangles.is_empty() {
                    return Err(face_error("Sculta did not supply a complete tessellation"));
                }
                for triangle in triangles {
                    if face_plane(&points, &triangle) != FacePlane::Planar {
                        return Err(face_error(
                            "Sculta tessellation contains a degenerate triangle",
                        ));
                    }
                    faces.push(ifc_loop(&triangle, reflected));
                    face_materials.push(usize::from(face.mat_id));
                    source_face_indices.push(index);
                }
            }
            FacePlane::Degenerate => {
                return Err(face_error("polygon has no representable surface"));
            }
        }
    }

    let closed = has_closed_edges(&faces);
    Ok(Some(SceneBody {
        origin,
        points,
        faces,
        face_materials,
        source_face_indices,
        closed,
    }))
}

fn ifc_loop(source: &[usize], reflected: bool) -> Vec<usize> {
    let mut result: Vec<_> = source.iter().map(|&index| index + 1).collect();
    if reflected {
        result.reverse();
    }
    result
}

#[derive(Debug, PartialEq, Eq)]
enum FacePlane {
    Planar,
    NonPlanar,
    Degenerate,
}

/// Scale to the polygon’s local extent before checking the plane. No physical
/// minimum dimensions are imposed by the exporter.
fn face_plane(points: &[Vec3], indices: &[usize]) -> FacePlane {
    let base = points[indices[0]];
    let delta = |index: usize| points[index] - base;
    let max_coord = |p: Vec3| p.x.abs().max(p.y.abs()).max(p.z.abs());
    let mut extent: f64 = 0.0;
    let mut longest = Vec3::ZERO;
    for &index in &indices[1..] {
        let v = delta(index);
        let len = max_coord(v);
        if len > extent {
            extent = len;
            longest = v;
        }
    }
    if !extent.is_finite() || extent == 0.0 {
        return FacePlane::Degenerate;
    }
    let scaled = |v: Vec3| Vec3::new(v.x / extent, v.y / extent, v.z / extent);
    let axis = scaled(longest);
    let mut max_cross: f64 = 0.0;
    let mut normal = Vec3::ZERO;
    for &index in &indices[1..] {
        let n = axis.cross(scaled(delta(index)));
        let magnitude = max_coord(n);
        if magnitude > max_cross {
            max_cross = magnitude;
            normal = n;
        }
    }
    if max_cross == 0.0 {
        return FacePlane::Degenerate;
    }
    let normal = Vec3::new(
        normal.x / max_cross,
        normal.y / max_cross,
        normal.z / max_cross,
    );
    if indices
        .iter()
        .any(|&index| normal.dot(scaled(delta(index))).abs() > 128.0 * f64::EPSILON)
    {
        FacePlane::NonPlanar
    } else {
        FacePlane::Planar
    }
}

fn has_closed_edges(faces: &[Vec<usize>]) -> bool {
    let mut counts = BTreeMap::<(usize, usize), [u8; 2]>::new();
    for face in faces {
        for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
            let (edge, side) = if a < b { ((a, b), 0) } else { ((b, a), 1) };
            let count = &mut counts.entry(edge).or_default()[side];
            *count = count.saturating_add(1);
        }
    }
    !counts.is_empty() && counts.values().all(|count| *count == [1, 1])
}

#[cfg(test)]
mod tests {
    use super::{prepare, PolyMesh, Trs, Unit, Vec3};
    use sculta_core::primitives::make_box;

    fn quad() -> PolyMesh {
        let mut mesh = PolyMesh::new();
        mesh.verts = vec![Vec3::ZERO, Vec3::X, Vec3::X + Vec3::Y, Vec3::Y];
        mesh.add_face([0, 1, 2, 3].as_slice(), 0, None);
        mesh.faces[0].mat_id = 7;
        mesh
    }

    #[test]
    fn keeps_open_quad_and_source_material_index() {
        let mesh = quad();
        let body = prepare(&mesh, Trs::IDENTITY, Unit::Meter, "sheet")
            .expect("representable occurrence")
            .expect("nonempty geometry");
        assert_eq!(body.points, mesh.verts);
        assert_eq!(body.origin, Vec3::ZERO);
        assert_eq!(body.faces, [vec![1, 2, 3, 4]]);
        assert_eq!(body.face_materials, [7]);
        assert!(!body.closed);
    }

    #[test]
    fn distinguishes_empty_mesh_and_point_set() {
        assert!(
            prepare(&PolyMesh::new(), Trs::IDENTITY, Unit::Meter, "empty")
                .expect("geometryless occurrence")
                .is_none()
        );
        let mut mesh = PolyMesh::new();
        mesh.add_vert(Vec3::new(1.0, 2.0, 3.0));
        let body = prepare(&mesh, Trs::IDENTITY, Unit::Meter, "points")
            .expect("representable occurrence")
            .expect("nonempty geometry");
        assert_eq!(body.points, mesh.verts);
        assert!(body.faces.is_empty());
        assert!(!body.closed);
    }

    #[test]
    fn applies_rotation_reflection_scale_translation_and_units_once() {
        let mesh = quad();
        let trs = Trs::from_translation_rot_deg_scale(
            Vec3::new(10.0, -20.0, 3.0),
            Vec3::new(0.0, 0.0, 90.0),
            Vec3::new(-2.0, 3.0, 0.5),
        );
        let body = prepare(&mesh, trs, Unit::Foot, "mirrored")
            .expect("representable occurrence")
            .expect("nonempty geometry");
        assert_eq!(body.origin, Vec3::new(10.0, -20.0, 3.0) * 0.3048);
        assert_eq!(body.faces, [vec![4, 3, 2, 1]]);
        assert_eq!(body.face_materials, [7]);
        let world = body.origin + body.points[2];
        assert!((world - Vec3::new(7.0, -22.0, 3.0) * 0.3048).len() < 1e-12);
        assert_eq!(mesh.faces[0].verts.as_slice(), [0, 1, 2, 3]);
    }

    #[test]
    fn does_not_convert_millimetres_to_metres_when_header_declares_millimetres() {
        let trs = Trs::from_translation(Vec3::new(-18.0, 21.0, 5.0));
        let body = prepare(&quad(), trs, Unit::Millimeter, "millimetre sheet")
            .expect("representable occurrence")
            .expect("nonempty geometry");
        assert_eq!(body.origin, Vec3::from_array(trs.translation));
        assert_eq!(body.points[2], Vec3::X + Vec3::Y);
    }

    #[test]
    fn preserves_closed_boxes_and_still_accepts_open_shells() {
        let mut mesh = make_box(5.0, 9.0, 2.0, 0);
        let original_face_count = mesh.faces.len();
        let body = prepare(&mesh, Trs::IDENTITY, Unit::Meter, "box")
            .expect("representable occurrence")
            .expect("nonempty geometry");
        assert!(body.closed);
        assert_eq!(body.faces.len(), original_face_count);
        mesh.faces.pop();
        let body = prepare(&mesh, Trs::IDENTITY, Unit::Meter, "open shell")
            .expect("representable occurrence")
            .expect("nonempty geometry");
        assert!(!body.closed);
        assert_eq!(body.faces.len(), original_face_count - 1);
    }

    #[test]
    fn nonplanar_quad_uses_sculta_tessellation_without_losing_material() {
        let mut mesh = quad();
        mesh.verts[2].z = 0.3;
        let expected: Vec<_> = mesh
            .triangulate_face(0)
            .into_iter()
            .map(|t| t.map(|i| i + 1).to_vec())
            .collect();
        let body = prepare(&mesh, Trs::IDENTITY, Unit::Meter, "warped sheet")
            .expect("representable occurrence")
            .expect("nonempty geometry");
        assert_eq!(body.points, mesh.verts);
        assert_eq!(body.faces, expected);
        assert_eq!(body.face_materials, [7, 7]);
        assert_eq!(body.source_face_indices, [0, 0]);
        assert!(!body.closed);
    }

    #[test]
    fn reports_nonfinite_vertices_and_invalid_indices_without_loss() {
        let mut mesh = quad();
        mesh.verts[1].z = f64::NAN;
        let error = prepare(&mesh, Trs::IDENTITY, Unit::Meter, "bad point")
            .expect_err("invalid geometry must be reported")
            .to_string();
        assert!(error.contains("bad point: vertex 2"));
        mesh.verts[1].z = 0.0;
        mesh.faces[0].verts[2] = 87;
        let error = prepare(&mesh, Trs::IDENTITY, Unit::Meter, "bad index")
            .expect_err("invalid geometry must be reported")
            .to_string();
        assert!(error.contains("bad index: face 1"));
    }
}
