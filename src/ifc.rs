//! IFC encodings shared by the whole-model writer.

use crate::{
    boundary::PlaneLoop,
    materials::LayerGeometry,
    spf::{Id, Real, Writer},
    ExportError,
};
use sculta_core::math::Vec3;
use std::fmt;

pub(crate) fn write_connection_surface_geometry(
    out: &mut Writer,
    relating: &PlaneLoop,
    related: Option<&PlaneLoop>,
) -> Id {
    let first = write_boundary_surface(out, relating);
    let second = related.map(|surface| write_boundary_surface(out, surface));
    out.entity(
        "IFCCONNECTIONSURFACEGEOMETRY",
        format_args!("{first},{}", crate::whole::optional_id(second)),
    )
}

fn write_boundary_surface(out: &mut Writer, b: &PlaneLoop) -> Id {
    let origin = out.entity("IFCCARTESIANPOINT", Point(b.origin));
    let normal = out.entity("IFCDIRECTION", Point(b.normal));
    let tangent = out.entity("IFCDIRECTION", Point(b.u));
    let basis = out.entity(
        "IFCAXIS2PLACEMENT3D",
        format_args!("{origin},{normal},{tangent}"),
    );
    let plane = out.entity("IFCPLANE", basis);
    let outer = write_plane_loop(out, &b.uv);
    let inner = b
        .inner_uv
        .iter()
        .map(|uv| write_plane_loop(out, uv))
        .collect::<Vec<_>>();
    out.entity(
        "IFCCURVEBOUNDEDPLANE",
        format_args!("{plane},{outer},{}", crate::whole::list(&inner)),
    )
}

fn write_plane_loop(out: &mut Writer, uv: &[[f64; 2]]) -> Id {
    let mut points: Vec<_> = uv
        .iter()
        .map(|&[u, v]| {
            out.entity(
                "IFCCARTESIANPOINT",
                format_args!("({},{})", Real(u), Real(v)),
            )
        })
        .collect();
    points.push(points[0]);
    out.entity("IFCPOLYLINE", crate::whole::list(&points))
}

pub(crate) struct BodyRecords {
    pub(crate) representation: Id,
    pub(crate) axis: Option<Id>,
    pub(crate) item: Id,
}

pub(crate) fn write_layered_body(
    out: &mut Writer,
    body_context: Id,
    axis_context: Option<Id>,
    construction: &LayerGeometry,
) -> Result<BodyRecords, ExportError> {
    let size = construction.max - construction.min;
    let base = Vec3::new(
        construction.min.x + size.x * 0.5,
        construction.min.y + size.y * 0.5,
        construction.min.z,
    );
    let position = axes(out, base);
    let direction = out.entity("IFCDIRECTION", Point(Vec3::Z));
    let rect = out.entity(
        "IFCRECTANGLEPROFILEDEF",
        format_args!(".AREA.,$,$,{},{}", Real(size.x), Real(size.y)),
    );
    let solid = out.entity(
        "IFCEXTRUDEDAREASOLID",
        format_args!("{rect},{position},{direction},{}", Real(size.z)),
    );
    let representation = out.entity(
        "IFCSHAPEREPRESENTATION",
        format_args!("{body_context},'Body','SweptSolid',({solid})"),
    );
    let axis = if let Some([a, b]) = construction.wall_axis {
        let ctx = axis_context.ok_or_else(|| {
            ExportError::Geometry("missing wall Axis representation context".into())
        })?;
        let p = out.entity("IFCCARTESIANPOINT", format_args!("({},0.0)", Real(a)));
        let q = out.entity("IFCCARTESIANPOINT", format_args!("({},0.0)", Real(b)));
        let curve = out.entity("IFCPOLYLINE", format_args!("({p},{q})"));
        let axis = out.entity(
            "IFCSHAPEREPRESENTATION",
            format_args!("{ctx},'Axis','Curve2D',({curve})"),
        );
        Some(axis)
    } else {
        None
    };
    Ok(BodyRecords {
        representation,
        axis,
        item: solid,
    })
}

struct Point(Vec3);
impl fmt::Display for Point {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            out,
            "({},{},{})",
            Real(self.0.x),
            Real(self.0.y),
            Real(self.0.z)
        )
    }
}
fn axes(out: &mut Writer, origin: Vec3) -> Id {
    crate::whole::axes(out, origin.to_array())
}
