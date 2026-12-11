//! Authored planar surface encoding for IFC connection geometry.

use crate::{geometry::IfcLength, ExportError};
use sculta_core::{math::Vec3, Unit};
use serde::Deserialize;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum BoundaryKind {
    Physical,
    Virtual,
    #[default]
    #[serde(rename = "NOTDEFINED")]
    NotDefined,
}

impl BoundaryKind {
    pub(crate) fn spf_token(self) -> &'static str {
        match self {
            Self::Physical => ".PHYSICAL.",
            Self::Virtual => ".VIRTUAL.",
            Self::NotDefined => ".NOTDEFINED.",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Exposure {
    Internal,
    External,
    ExternalEarth,
    ExternalFire,
    ExternalWater,
    #[serde(rename = "NOTDEFINED")]
    #[default]
    NotDefined,
}

impl Exposure {
    pub(crate) fn spf_token(self) -> &'static str {
        match self {
            Self::Internal => ".INTERNAL.",
            Self::External => ".EXTERNAL.",
            Self::ExternalEarth => ".EXTERNAL_EARTH.",
            Self::ExternalFire => ".EXTERNAL_FIRE.",
            Self::ExternalWater => ".EXTERNAL_WATER.",
            Self::NotDefined => ".NOTDEFINED.",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum BoundaryType {
    #[serde(rename = "2a")]
    TwoA,
    #[serde(rename = "2b")]
    TwoB,
}

impl BoundaryType {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::TwoA => "2a",
            Self::TwoB => "2b",
        }
    }
}

/// Requested IFC relationship subtype. If omitted, use the least specific
/// representation that can retain every authored relationship field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpaceBoundaryLevel {
    Base,
    First,
    Second,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpaceBoundary {
    pub id: String,
    pub space_id: String,
    pub element_id: String,
    #[serde(default)]
    pub kind: BoundaryKind,
    #[serde(default)]
    pub exposure: Exposure,
    pub level: Option<SpaceBoundaryLevel>,
    pub level_type: Option<BoundaryType>,
    pub corresponding_id: Option<String>,
    pub parent_boundary_id: Option<String>,
    pub normal: Option<[f64; 3]>,
    pub polygon: Option<Vec<[f64; 3]>>,
    /// Exact authored space-side connection resource on an explicit first- or second-level boundary.
    pub connection_geometry_ref: Option<crate::model_data::AuthoredGeometryReference>,
    /// Optional second description of the same interface, in element-local coordinates.
    pub surface_on_related_element: Option<BoundarySurface>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoundarySurface {
    pub polygon: Vec<[f64; 3]>,
    pub normal: Option<[f64; 3]>,
}

pub(crate) struct PlaneLoop {
    pub(crate) origin: Vec3,
    pub(crate) normal: Vec3,
    pub(crate) u: Vec3,
    pub(crate) uv: Vec<[f64; 2]>,
    pub(crate) inner_uv: Vec<Vec<[f64; 2]>>,
}

impl PlaneLoop {
    /// Convert a modeled planar loop into 2D coordinates on its authored
    /// plane. Apart from the duplicate closing record encoded by the IFC
    /// writer, do not change the outline, order, or oriented normal.
    pub(crate) fn new(spec: &SpaceBoundary, unit: Unit) -> Result<Option<Self>, ExportError> {
        spec.polygon
            .as_ref()
            .map(|p| {
                Self::from_boundary_loop(&format!("boundary '{}'", spec.id), p, spec.normal, unit)
            })
            .transpose()
    }

    pub(crate) fn on_related_element(
        spec: &SpaceBoundary,
        unit: Unit,
    ) -> Result<Option<Self>, ExportError> {
        spec.surface_on_related_element
            .as_ref()
            .map(|surface| {
                Self::from_boundary_loop(
                    &format!("boundary '{}'.surface_on_related_element", spec.id),
                    &surface.polygon,
                    surface.normal,
                    unit,
                )
            })
            .transpose()
    }

    fn from_boundary_loop(
        context: &str,
        polygon: &[[f64; 3]],
        normal: Option<[f64; 3]>,
        unit: Unit,
    ) -> Result<Self, ExportError> {
        let plane = Self::on_plane(context, polygon, normal, unit)?;
        let path = format!("{context}.polygon");
        // IfcCurveBoundedPlane must bound a region. A crossing or collapsed
        // curve cannot serve as its outer boundary. Ignore zero-length
        // segments only for the region check; keep the exact emitted points.
        let mut outline = plane.uv.clone();
        outline.dedup();
        if outline.first() == outline.last() {
            outline.pop();
        }
        if outline.len() < 3 {
            return Err(ExportError::Geometry(format!(
                "{path}: fewer than three outline vertices cannot bound a planar region"
            )));
        }
        check_simple_outline(&outline, &path)?;
        Ok(plane)
    }

    pub(crate) fn for_element_contact(
        context: &str,
        surface: &BoundarySurface,
        unit: Unit,
    ) -> Result<Self, ExportError> {
        let plane = Self::on_plane(context, &surface.polygon, surface.normal, unit)?;
        // Use the existing coordinate conversion. Require a simple region
        // before writing it as the OuterBoundary of an IfcCurveBoundedPlane.
        check_simple_outline(&plane.uv, context)?;
        Ok(plane)
    }

    pub(crate) fn for_contact_region(
        context: &str,
        polygon: &[[f64; 3]],
        normal: Option<[f64; 3]>,
        inner: &[Vec<[f64; 3]>],
        unit: Unit,
    ) -> Result<Self, ExportError> {
        let mut plane = Self::on_plane(context, polygon, normal, unit)?;
        check_simple_outline(&plane.uv, context)?;
        if inner.is_empty() {
            return Ok(plane);
        }
        let err = |message: &str| ExportError::Geometry(format!("{context}: {message}"));
        let extent = plane
            .uv
            .iter()
            .flatten()
            .map(|v| v.abs())
            .fold(0.0, f64::max);
        let normalize = |points: &[[f64; 2]]| {
            points
                .iter()
                .map(|p| p.map(|x| x / extent))
                .collect::<Vec<_>>()
        };
        let outer = normalize(&plane.uv);
        if oriented_area(&outer) <= 0.0 {
            return Err(err("outer boundary must be counterclockwise in the authored plane when inner boundaries are supplied"));
        }
        let tolerance = (1.0e-8 / IfcLength::for_model(unit).metres()).max(extent * 1.0e-10);
        let scale = IfcLength::model_scale(unit);
        let v = plane.normal.cross(plane.u).normalized();
        let mut preceding: Vec<Vec<[f64; 2]>> = Vec::new();
        for (i, ring) in inner.iter().enumerate() {
            let at = format!("{context}.inner_boundaries[{i}]");
            let err = |message: &str| ExportError::Geometry(format!("{at}: {message}"));
            let count = ring.len() - usize::from(ring.len() > 1 && ring.first() == ring.last());
            if count < 3 {
                return Err(err(
                    "a planar inner boundary requires at least three points",
                ));
            }
            let mut uv = Vec::with_capacity(count);
            for p in &ring[..count] {
                let d = Vec3::from_array(*p) * scale - plane.origin;
                if !d.is_finite() || d.dot(plane.normal).abs() > tolerance {
                    return Err(err("points cannot be encoded on the authored IFC plane"));
                }
                let p = [d.dot(plane.u), d.dot(v)];
                if p.iter().any(|x| !x.is_finite() || x.abs() > extent) {
                    return Err(err(
                        "inner boundary must lie strictly inside the outer boundary",
                    ));
                }
                uv.push(p);
            }
            check_simple_outline(&uv, &at)?;
            let ring = normalize(&uv);
            if oriented_area(&ring) >= 0.0 {
                return Err(err(
                    "inner boundary must be clockwise in the authored plane",
                ));
            }
            if !ring.iter().all(|&p| strictly_inside(p, &outer))
                || boundaries_intersect(&ring, &outer)
            {
                return Err(err(
                    "inner boundary must lie strictly inside the outer boundary",
                ));
            }
            if preceding.iter().any(|earlier| {
                boundaries_intersect(&ring, earlier)
                    || strictly_inside(ring[0], earlier)
                    || strictly_inside(earlier[0], &ring)
            }) {
                return Err(err("inner boundaries must not touch, intersect, or nest"));
            }
            preceding.push(ring);
            plane.inner_uv.push(uv);
        }
        Ok(plane)
    }

    fn on_plane(
        context: &str,
        polygon: &[[f64; 3]],
        authored_normal: Option<[f64; 3]>,
        unit: Unit,
    ) -> Result<Self, ExportError> {
        let err = |message: &str| ExportError::Geometry(format!("{context}: {message}"));
        let scale = IfcLength::model_scale(unit);
        let mut points = polygon
            .iter()
            .map(|&p| Vec3::from_array(p) * scale)
            .collect::<Vec<_>>();
        if points.len() > 1 && points.first() == points.last() {
            points.pop();
        }
        if points.len() < 3 {
            return Err(err("a planar region requires at least three points"));
        }
        let origin = points[0];
        let mut normal = authored_normal.map(Vec3::from_array).unwrap_or_else(|| {
            points[1..].windows(2).fold(Vec3::ZERO, |sum, pair| {
                sum + (pair[0] - origin).cross(pair[1] - origin)
            })
        });
        let max_normal = normal.x.abs().max(normal.y.abs()).max(normal.z.abs());
        if !normal.is_finite() || max_normal == 0.0 || points.iter().any(|p| !p.is_finite()) {
            return Err(err(
                "cannot encode non-finite polygon points or zero/non-finite normal",
            ));
        }
        normal = (normal / max_normal).normalized();
        let extent = points
            .iter()
            .map(|&p| (p - origin).len())
            .fold(0.0, f64::max);
        if !extent.is_finite() || extent == 0.0 {
            return Err(err("polygon extent is zero or non-finite"));
        }
        let tolerance = (1.0e-8 / IfcLength::for_model(unit).metres()).max(extent * 1.0e-10);
        if points
            .iter()
            .any(|&p| (p - origin).dot(normal).abs() > tolerance)
        {
            return Err(err("points cannot be encoded on the authored IFC plane"));
        }
        let tangent = points
            .iter()
            .skip(1)
            .map(|p| {
                let d = *p - origin;
                d - normal * d.dot(normal)
            })
            .find(|v| v.len() > tolerance)
            .ok_or_else(|| err("no direction defines a planar outline"))?;
        let u = tangent.normalized();
        let v = normal.cross(u).normalized();
        let uv = points
            .iter()
            .map(|&p| {
                let d = p - origin;
                [d.dot(u), d.dot(v)]
            })
            .collect::<Vec<_>>();
        Ok(Self {
            origin,
            normal,
            u,
            uv,
            inner_uv: Vec::new(),
        })
    }
}

pub(crate) fn check_simple_outline(points: &[[f64; 2]], context: &str) -> Result<(), ExportError> {
    let err = |message: &str| ExportError::Geometry(format!("{context}: {message}"));
    let extent = points
        .iter()
        .flatten()
        .map(|value| value.abs())
        .fold(0.0, f64::max);
    if !extent.is_finite()
        || extent == 0.0
        || points.iter().flatten().any(|value| !value.is_finite())
    {
        return Err(err("non-representable planar outline"));
    }
    let points = points
        .iter()
        .map(|p| p.map(|x| x / extent))
        .collect::<Vec<_>>();
    let count = points.len();
    let mut area = 0.0;
    for i in 0..count {
        let prev = points[(i + count - 1) % count];
        let a = points[i];
        let b = points[(i + 1) % count];
        if a == b {
            return Err(err("coincident vertices in the planar outline"));
        }
        if turn(prev, a, b) == 0.0
            && (prev[0] - a[0]) * (b[0] - a[0]) + (prev[1] - a[1]) * (b[1] - a[1]) > 0.0
        {
            return Err(err("overlapping edges in the planar outline"));
        }
        area += a[0] * b[1] - a[1] * b[0];
        for j in i + 2..count {
            let k = (j + 1) % count;
            if k != i && intersect(a, b, points[j], points[k]) {
                return Err(err("self-intersecting planar outline"));
            }
        }
    }
    if area == 0.0 {
        return Err(err("zero-area planar outline"));
    }
    Ok(())
}

fn edges(points: &[[f64; 2]]) -> impl Iterator<Item = ([f64; 2], [f64; 2])> + '_ {
    points
        .iter()
        .copied()
        .zip(points.iter().copied().cycle().skip(1))
}

fn oriented_area(points: &[[f64; 2]]) -> f64 {
    edges(points).map(|(a, b)| turn(points[0], a, b)).sum()
}

fn between(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> bool {
    (0..2).all(|i| (a[i].min(b[i])..=a[i].max(b[i])).contains(&p[i]))
}

fn strictly_inside(p: [f64; 2], polygon: &[[f64; 2]]) -> bool {
    let mut winding = 0;
    for (a, b) in edges(polygon) {
        let side = turn(a, b, p);
        if side == 0.0 && between(p, a, b) {
            return false;
        }
        if a[1] <= p[1] && b[1] > p[1] && side > 0.0 {
            winding += 1;
        } else if a[1] > p[1] && b[1] <= p[1] && side < 0.0 {
            winding -= 1;
        }
    }
    winding != 0
}

fn boundaries_intersect(a: &[[f64; 2]], b: &[[f64; 2]]) -> bool {
    edges(a).any(|(s, t)| edges(b).any(|(u, v)| intersect(s, t, u, v)))
}

/// Exact authored inner geometry for containment checks only.
pub(crate) enum ProfileVoid<P> {
    Polygon(P),
    Circle { center: [f64; 2], radius: f64 },
}

/// Check already validated simple outer and inner rings in one IFC XY frame.
pub(crate) fn check_profile_voids(
    outer: &[[f64; 2]],
    inner: &[Vec<[f64; 2]>],
    precision: f64,
    context: &str,
) -> Result<(), ExportError> {
    check_analytic_profile_voids(
        outer,
        inner.iter().map(ProfileVoid::Polygon),
        precision,
        context,
    )
}

/// Compare closed authored regions without sampling circles or changing wire data.
pub(crate) fn check_analytic_profile_voids<P: AsRef<[[f64; 2]]>>(
    outer: &[[f64; 2]],
    inner: impl IntoIterator<Item = ProfileVoid<P>>,
    precision: f64,
    context: &str,
) -> Result<(), ExportError> {
    let [x, y] = outer[0];
    let offset = |[u, v]: [f64; 2]| [u - x, v - y];
    let extent = outer
        .iter()
        .flat_map(|&p| offset(p))
        .map(f64::abs)
        .fold(0.0, f64::max);
    // The simple-ring check already proved a finite, nonzero extent about
    // this origin. Normalize pairwise arithmetic and keep the same origin.
    let point = |p| offset(p).map(|p| p / extent);
    let normalize =
        |points: &[[f64; 2]]| points.iter().copied().map(point).collect::<Vec<_>>();
    let outer = normalize(outer);
    let limit = precision / extent;
    let mut previous: Vec<ProfileVoid<Vec<[f64; 2]>>> = Vec::new();
    for (i, ring) in inner.into_iter().enumerate() {
        let at = format!("{context}[{i}]");
        let error = |message: &str| ExportError::Geometry(format!("{at}: {message}"));
        let outside = || {
            error("inner curve must lie within the outer curve without crossing or touching it at IFC context precision")
        };
        let ring = match ring {
            ProfileVoid::Polygon(ring) => {
                let ring = normalize(ring.as_ref());
                if ring.iter().flatten().any(|p| !p.is_finite())
                    || !ring.iter().all(|&p| strictly_inside(p, &outer))
                    || boundaries_within(&ring, &outer, limit)
                {
                    return Err(outside());
                }
                ProfileVoid::Polygon(ring)
            }
            ProfileVoid::Circle { center, radius } => {
                let center = point(center);
                let radius = radius / extent;
                if !center.iter().all(|p| p.is_finite())
                    || !radius.is_finite()
                    || !strictly_inside(center, &outer)
                    || circle_reaches_boundary(center, radius, &outer, limit)
                {
                    return Err(outside());
                }
                ProfileVoid::Circle { center, radius }
            }
        };
        if previous.iter().any(|earlier| match (&ring, earlier) {
            (ProfileVoid::Polygon(a), ProfileVoid::Polygon(b)) => {
                boundaries_within(a, b, limit)
                    || strictly_inside(a[0], b)
                    || strictly_inside(b[0], a)
            }
            (
                ProfileVoid::Circle { center, radius },
                ProfileVoid::Polygon(polygon),
            )
            | (
                ProfileVoid::Polygon(polygon),
                ProfileVoid::Circle { center, radius },
            ) => {
                strictly_inside(*center, polygon)
                    || circle_reaches_boundary(*center, *radius, polygon, limit)
            }
            (
                ProfileVoid::Circle { center: a, radius: r },
                ProfileVoid::Circle { center: b, radius: s },
            ) => (a[0] - b[0]).hypot(a[1] - b[1]) <= r + s + limit,
        }) {
            return Err(error("inner curves must not cross, touch at IFC context precision, or enclose one another"));
        }
        previous.push(ring);
    }
    Ok(())
}

fn circle_reaches_boundary(
    center: [f64; 2],
    radius: f64,
    polygon: &[[f64; 2]],
    precision: f64,
) -> bool {
    edges(polygon).any(|(a, b)| point_segment_distance(center, a, b) <= radius + precision)
}

fn boundaries_within(a: &[[f64; 2]], b: &[[f64; 2]], limit: f64) -> bool {
    edges(a).any(|(s, t)| {
        edges(b).any(|(u, v)| {
            // Without a crossing, a closest point of two segments includes
            // at least one endpoint (also true for parallel segments).
            intersect(s, t, u, v)
                || point_segment_distance(s, u, v) <= limit
                || point_segment_distance(t, u, v) <= limit
                || point_segment_distance(u, s, t) <= limit
                || point_segment_distance(v, s, t) <= limit
        })
    })
}

fn point_segment_distance([px, py]: [f64; 2], [ax, ay]: [f64; 2], [bx, by]: [f64; 2]) -> f64 {
    let [dx, dy] = [px - ax, py - ay];
    let [ex, ey] = [bx - ax, by - ay];
    let length = ex.hypot(ey);
    if length == 0.0 {
        return dx.hypot(dy);
    }
    let [ux, uy] = [ex / length, ey / length];
    let projection = dx * ux + dy * uy;
    if projection <= 0.0 {
        dx.hypot(dy)
    } else if projection >= length {
        (px - bx).hypot(py - by)
    } else {
        (dx * uy - dy * ux).abs()
    }
}

fn turn(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn intersect(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let opposite = |x: f64, y: f64| (x < 0.0 && y > 0.0) || (x > 0.0 && y < 0.0);
    let [u, v, w, x] = [turn(a, b, c), turn(a, b, d), turn(c, d, a), turn(c, d, b)];
    (opposite(u, v) && opposite(w, x))
        || (u == 0.0 && between(c, a, b))
        || (v == 0.0 && between(d, a, b))
        || (w == 0.0 && between(a, c, d))
        || (x == 0.0 && between(b, c, d))
}
