//! Model-authored, native IFC curve representations. Curves describe existing
//! occurrences and never replace the evaluated model's Body.

use crate::{
    geometry::IfcLength,
    spf::{Id, Quoted, Real, Writer},
    whole::{list, optional_id},
    ExportError,
};
use sculta_core::{math::Vec3, Unit};
use serde::Deserialize;
use std::collections::BTreeMap;

// Physical precision of the exported geometric representation contexts.
const IFC_PRECISION_METRES: f64 = 1.0e-8;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CurveData {
    /// GlobalId of the existing authored occurrence to describe.
    pub element_id: String,
    pub identifier: CurveRole,
    pub curves: Vec<CurveItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub enum CurveRole {
    Axis,
    FootPrint,
    Reference,
}

impl CurveRole {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Axis => "Axis",
            Self::FootPrint => "FootPrint",
            Self::Reference => "Reference",
        }
    }

    pub(crate) fn context_type(self) -> &'static str {
        match self {
            Self::FootPrint => "Plan",
            Self::Axis | Self::Reference => "Model",
        }
    }

    pub(crate) fn target_view(self) -> &'static str {
        match self {
            Self::Axis => ".GRAPH_VIEW.",
            Self::FootPrint => ".PLAN_VIEW.",
            Self::Reference => ".MODEL_VIEW.",
        }
    }
}

/// Coordinates and conic lengths are in the declared Sculta scene unit and
/// the authored IFC occurrence-local frame. Direction ratios are unitless.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum CurveItem {
    #[serde(rename = "IfcPolyline")]
    Polyline { points: Vec<Vec<f64>> },
    #[serde(rename = "IfcIndexedPolyCurve")]
    IndexedPolyCurve {
        points: Vec<Vec<f64>>,
        segments: Option<Vec<CurveSegment>>,
        self_intersect: Option<bool>,
    },
    #[serde(rename = "IfcCircle")]
    Circle {
        center: Vec<f64>,
        radius: f64,
        axis: Option<[f64; 3]>,
        ref_direction: Option<Vec<f64>>,
    },
    #[serde(rename = "IfcEllipse")]
    Ellipse {
        center: Vec<f64>,
        semi_axis1: f64,
        semi_axis2: f64,
        axis: Option<[f64; 3]>,
        ref_direction: Option<Vec<f64>>,
    },
    #[serde(rename = "IfcTrimmedCurve")]
    TrimmedCurve {
        basis: TrimBasis,
        trim1: Vec<TrimSelect>,
        trim2: Vec<TrimSelect>,
        sense_agreement: bool,
        master_representation: TrimPreference,
    },
}

/// This native trimmed-curve path accepts only unbounded conic bases.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum TrimBasis {
    #[serde(rename = "IfcCircle")]
    Circle {
        center: Vec<f64>,
        radius: f64,
        axis: Option<[f64; 3]>,
        ref_direction: Option<Vec<f64>>,
    },
    #[serde(rename = "IfcEllipse")]
    Ellipse {
        center: Vec<f64>,
        semi_axis1: f64,
        semi_axis2: f64,
        axis: Option<[f64; 3]>,
        ref_direction: Option<Vec<f64>>,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum TrimSelect {
    #[serde(rename = "IfcParameterValue")]
    ParameterValue {
        value: f64,
        angle_unit: TrimAngleUnit,
    },
    #[serde(rename = "IfcCartesianPoint")]
    CartesianPoint { coordinates: Vec<f64> },
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrimAngleUnit {
    Radian,
    Degree,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum TrimPreference {
    Cartesian,
    Parameter,
    Unspecified,
}

impl TrimPreference {
    fn token(self) -> &'static str {
        match self {
            Self::Cartesian => ".CARTESIAN.",
            Self::Parameter => ".PARAMETER.",
            Self::Unspecified => ".UNSPECIFIED.",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum CurveSegment {
    #[serde(rename = "IfcLineIndex")]
    LineIndex { indices: Vec<usize> },
    #[serde(rename = "IfcArcIndex")]
    ArcIndex { indices: [usize; 3] },
}

impl CurveSegment {
    fn indices(&self) -> &[usize] {
        match self {
            Self::LineIndex { indices } => indices,
            Self::ArcIndex { indices } => indices,
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Self::LineIndex { .. } => "IFCLINEINDEX",
            Self::ArcIndex { .. } => "IFCARCINDEX",
        }
    }
}

impl CurveData {
    fn prefix(&self) -> String {
        format!(
            "{} curves for '{}'",
            self.identifier.as_str(),
            self.element_id
        )
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        self.validated_dimensions().map(|_| ())
    }

    pub(crate) fn needs_plane_angle_unit(&self) -> bool {
        self.curves.iter().any(|curve| match curve {
            CurveItem::TrimmedCurve { trim1, trim2, .. } => trim1
                .iter()
                .chain(trim2)
                .any(|value| matches!(value, TrimSelect::ParameterValue { .. })),
            _ => false,
        })
    }

    fn validated_dimensions(&self) -> Result<usize, String> {
        let err = |message: &str| format!("{}: {message}", self.prefix());
        if self.element_id.trim().is_empty() {
            return Err(err("element_id must identify an occurrence"));
        }
        let mut dimensions = None;
        if self.curves.is_empty() {
            return Err(err(
                "a curve representation requires at least one curve item",
            ));
        }
        for (index, item) in self.curves.iter().enumerate() {
            let current = item
                .dimensions()
                .map_err(|detail| err(&format!("item {}: {detail}", index + 1)))?;
            if dimensions.is_some_and(|previous| previous != current) {
                return Err(err("mixed 2D and 3D items in one representation"));
            }
            dimensions = Some(current);
            match self.identifier {
                CurveRole::Axis if !item.is_bounded() => {
                    return Err(err(
                        "Axis requires bounded curves (Polyline, IndexedPolyCurve or TrimmedCurve)",
                    ));
                }
                CurveRole::FootPrint if current != 2 => {
                    return Err(err("FootPrint requires 2D curve coordinates"));
                }
                CurveRole::Reference if current != 3 => {
                    return Err(err("Reference requires 3D curve coordinates"));
                }
                _ => {}
            }
        }
        dimensions.ok_or_else(|| err("curve dimensions are not defined"))
    }
}

impl CurveItem {
    fn is_bounded(&self) -> bool {
        matches!(
            self,
            Self::Polyline { .. } | Self::IndexedPolyCurve { .. } | Self::TrimmedCurve { .. }
        )
    }

    fn dimensions(&self) -> Result<usize, String> {
        match self {
            Self::Polyline { points } => path_dimensions(points),
            Self::IndexedPolyCurve {
                points, segments, ..
            } => {
                let dimensions = path_dimensions(points)?;
                if let Some(segments) = segments {
                    validate_segment_indices(
                        segments.iter().map(CurveSegment::indices),
                        points.len(),
                    )?;
                }
                Ok(dimensions)
            }
            Self::Circle {
                center,
                radius,
                axis,
                ref_direction,
            } => Conic::circle(center, *radius, *axis, ref_direction.as_deref()).dimensions(),
            Self::Ellipse {
                center,
                semi_axis1,
                semi_axis2,
                axis,
                ref_direction,
            } => Conic::ellipse(
                center,
                *semi_axis1,
                *semi_axis2,
                *axis,
                ref_direction.as_deref(),
            )
            .dimensions(),
            Self::TrimmedCurve {
                basis,
                trim1,
                trim2,
                ..
            } => {
                let dimensions = basis.conic().dimensions()?;
                TrimEnd::from_input("trim1", trim1, dimensions)?;
                TrimEnd::from_input("trim2", trim2, dimensions)?;
                Ok(dimensions)
            }
        }
    }
}

fn path_dimensions(points: &[Vec<f64>]) -> Result<usize, String> {
    if points.len() < 2 {
        return Err("a curve path requires at least two points".into());
    }
    let dimensions = points[0].len();
    for (index, point) in points.iter().enumerate() {
        if !matches!(dimensions, 2 | 3) || point.len() != dimensions {
            return Err(format!(
                "point {} must have the same 2 or 3 coordinates",
                index + 1
            ));
        }
        if point.iter().any(|value| !value.is_finite()) {
            return Err(format!(
                "point {} contains a non-finite coordinate",
                index + 1
            ));
        }
    }
    Ok(dimensions)
}

pub(crate) fn validate_segment_indices<'a>(
    segments: impl IntoIterator<Item = &'a [usize]>,
    point_count: usize,
) -> Result<(), String> {
    let mut previous_end = None;
    for (i, indices) in segments.into_iter().enumerate() {
        if indices.len() < 2 {
            return Err(format!(
                "segment {}: IfcLineIndex requires at least two indices",
                i + 1
            ));
        }
        if indices
            .iter()
            .any(|&index| index == 0 || index > point_count)
        {
            return Err(format!(
                "segment {}: indices must be between 1 and {point_count}",
                i + 1
            ));
        }
        if previous_end.is_some_and(|end| end != indices[0]) {
            return Err(format!(
                "segment {}: start index differs from preceding end index",
                i + 1
            ));
        }
        previous_end = indices.last().copied();
    }
    if previous_end.is_none() {
        return Err("segments, when present, must contain at least one segment".into());
    }
    Ok(())
}

fn positive_length(value: f64, field: &str) -> Result<(), String> {
    if value.is_finite() && value > 0.0 {
        Ok(())
    } else {
        Err(format!("{field} must be a positive finite length"))
    }
}

fn conic_dimensions(
    center: &[f64],
    axis: Option<[f64; 3]>,
    reference: Option<&[f64]>,
) -> Result<usize, String> {
    let dimensions = center.len();
    if !matches!(dimensions, 2 | 3) || center.iter().any(|value| !value.is_finite()) {
        return Err("center must have 2 or 3 finite coordinates".into());
    }
    if dimensions == 2 && axis.is_some() {
        return Err("a 2D placement does not take a 3D axis".into());
    }
    if dimensions == 3 && axis.is_some() != reference.is_some() {
        return Err("3D placement requires both axis and ref_direction, or neither".into());
    }
    let valid_direction = |values: &[f64]| {
        values.len() == dimensions
            && values.iter().all(|value| value.is_finite())
            && values.iter().any(|&value| value != 0.0)
    };
    if reference.is_some_and(|direction| !valid_direction(direction)) {
        return Err("ref_direction must be nonzero, finite and match center dimensions".into());
    }
    if let Some(axis) = axis {
        if !valid_direction(&axis) {
            return Err("axis must be nonzero and finite".into());
        }
        if let Some(reference) = reference {
            let a = vec_scaled_to_max(xyz(&axis));
            let r = vec_scaled_to_max(xyz(reference));
            let cross = a.cross(r);
            if !cross.is_finite() || cross == Vec3::ZERO {
                return Err("axis and ref_direction must not be parallel".into());
            }
        }
    }
    Ok(dimensions)
}

fn xyz(values: &[f64]) -> Vec3 {
    Vec3::new(values[0], values[1], values.get(2).copied().unwrap_or(0.0))
}

#[derive(Clone, Copy)]
struct Conic<'a> {
    center: &'a [f64],
    a: f64,
    // Keep circle and ellipse distinct even when the radii are equal.
    ellipse_b: Option<f64>,
    axis: Option<[f64; 3]>,
    reference: Option<&'a [f64]>,
}

impl<'a> Conic<'a> {
    fn circle(
        center: &'a [f64],
        radius: f64,
        axis: Option<[f64; 3]>,
        reference: Option<&'a [f64]>,
    ) -> Self {
        Self {
            center,
            a: radius,
            ellipse_b: None,
            axis,
            reference,
        }
    }

    fn ellipse(
        center: &'a [f64],
        a: f64,
        b: f64,
        axis: Option<[f64; 3]>,
        reference: Option<&'a [f64]>,
    ) -> Self {
        Self {
            center,
            a,
            ellipse_b: Some(b),
            axis,
            reference,
        }
    }

    fn b(self) -> f64 {
        self.ellipse_b.unwrap_or(self.a)
    }

    fn dimensions(self) -> Result<usize, String> {
        if let Some(b) = self.ellipse_b {
            positive_length(self.a, "semi_axis1")?;
            positive_length(b, "semi_axis2")?;
        } else {
            positive_length(self.a, "radius")?;
        }
        conic_dimensions(self.center, self.axis, self.reference)
    }

    fn write(self, out: &mut Writer, scale: f64) -> Result<Id, String> {
        let position = conic_placement(out, self.center, self.axis, self.reference, scale)?;
        if let Some(b) = self.ellipse_b {
            let a = scaled_length(self.a, scale, "semi_axis1")?;
            let b = scaled_length(b, scale, "semi_axis2")?;
            Ok(out.entity(
                "IFCELLIPSE",
                format_args!("{position},{},{}", Real(a), Real(b)),
            ))
        } else {
            let radius = scaled_length(self.a, scale, "radius")?;
            Ok(out.entity("IFCCIRCLE", format_args!("{position},{}", Real(radius))))
        }
    }

    fn frame(self, unit: Unit) -> Result<ConicFrame, String> {
        let scale = IfcLength::model_scale(unit);
        let (u, v) = match (self.center.len(), self.axis, self.reference) {
            (_, _, None) => (Vec3::X, Vec3::Y),
            (2, _, Some(reference)) => {
                let u = normalised(xyz(reference))?;
                (u, Vec3::new(-u.y, u.x, 0.0))
            }
            (_, Some(axis), Some(reference)) => {
                let axis = vec_scaled_to_max(xyz(&axis));
                let reference = vec_scaled_to_max(xyz(reference));
                // Equivalent to IFC IfcBuildAxes: take Z, project RefDirection
                // onto its normal plane, then choose Y = Z cross X. Using two
                // cross products avoids direct subtraction of nearly equal
                // axial projections; the written direction ratios stay exact.
                let v = normalised(axis.cross(reference))?;
                let u = normalised(v.cross(axis))?;
                (u, v)
            }
            _ => return Err("unsupported conic placement".into()),
        };
        Ok(ConicFrame {
            u,
            v,
            center: xyz(self.center) * scale,
            a: scaled_length(self.a, scale, "first conic radius")?,
            b: scaled_length(self.b(), scale, "second conic radius")?,
            scale,
            precision: IFC_PRECISION_METRES / IfcLength::for_model(unit).metres(),
        })
    }
}

impl TrimBasis {
    fn conic(&self) -> Conic<'_> {
        match self {
            Self::Circle {
                center,
                radius,
                axis,
                ref_direction,
            } => Conic::circle(center, *radius, *axis, ref_direction.as_deref()),
            Self::Ellipse {
                center,
                semi_axis1,
                semi_axis2,
                axis,
                ref_direction,
            } => Conic::ellipse(
                center,
                *semi_axis1,
                *semi_axis2,
                *axis,
                ref_direction.as_deref(),
            ),
        }
    }
}

fn vec_scaled_to_max(v: Vec3) -> Vec3 {
    let max = v.x.abs().max(v.y.abs()).max(v.z.abs());
    Vec3::new(v.x / max, v.y / max, v.z / max)
}

fn normalised(v: Vec3) -> Result<Vec3, String> {
    let v = vec_scaled_to_max(v);
    if !v.is_finite() {
        return Err("conic placement axes are not representable".into());
    }
    Ok(v / v.len())
}

struct ConicFrame {
    u: Vec3,
    v: Vec3,
    center: Vec3,
    a: f64,
    b: f64,
    scale: f64,
    precision: f64,
}

impl ConicFrame {
    fn coincides(&self, delta: Vec3, theta: f64) -> bool {
        let (sin, cos) = theta.sin_cos();
        self.coincides_components(delta, cos, sin)
    }

    fn coincides_components(&self, delta: Vec3, cos: f64, sin: f64) -> bool {
        let local_x = self.a * cos;
        let local_y = self.b * sin;
        let x = self.u * local_x;
        let y = self.v * local_y;
        let residual = delta - (x + y);
        let distance = residual.x.hypot(residual.y).hypot(residual.z);
        // All quantities are in the emitted IFC frame. Bound arithmetic
        // noise from normalization, products and sums independently of the
        // absolute center or scene placement. Retain the same geometric
        // precision as the IFC context rather than snapping either input.
        // The small f64 term scales with the evaluated contributions, not
        // with an unrelated large semiaxis at an endpoint on the small axis.
        let error =
            |x: f64, y: f64, d: f64| 32.0 * f64::EPSILON * x.abs().max(y.abs()).max(d.abs());
        let roundoff = error(x.x, y.x, delta.x)
            .hypot(error(x.y, y.y, delta.y))
            .hypot(error(x.z, y.z, delta.z));
        distance.is_finite() && distance <= self.precision + roundoff
    }

    fn cartesian_on_basis(&self, delta: Vec3) -> bool {
        let u = delta.dot(self.u) / self.a;
        let v = delta.dot(self.v) / self.b;
        // Test actual evaluated conic points in the full 3D frame, not
        // merely the ellipse equation in its plane. Each projection
        // supplies a candidate without moving the published point. The
        // one-component alternatives avoid ill-conditioned radial angles
        // at the ends of very unequal semiaxes.
        let c = u.clamp(-1.0, 1.0);
        let s = v.clamp(-1.0, 1.0);
        let complement = |x: f64| ((1.0 - x) * (1.0 + x)).sqrt();
        let (radial_y, radial_x) = v.atan2(u).sin_cos();
        // Algebraic components make an exact zero stay zero at quadrature.
        [
            (c, complement(c).copysign(v)),
            (complement(s).copysign(u), s),
            (radial_x, radial_y),
        ]
        .into_iter()
        .any(|(x, y)| self.coincides_components(delta, x, y))
    }
}

struct TrimEnd<'a> {
    position: Option<&'a [f64]>,
    parameter: Option<(f64, TrimAngleUnit)>,
}

impl<'a> TrimEnd<'a> {
    fn from_input(name: &str, values: &'a [TrimSelect], dimensions: usize) -> Result<Self, String> {
        let fail = |message: &str| format!("{name}: {message}");
        if !matches!(values.len(), 1 | 2) {
            return Err(fail("requires one or two typed alternatives"));
        }
        let mut end = Self {
            position: None,
            parameter: None,
        };
        for value in values {
            match value {
                TrimSelect::CartesianPoint { coordinates } => {
                    if coordinates.len() != dimensions || coordinates.iter().any(|v| !v.is_finite())
                    {
                        return Err(fail(
                            "Cartesian point must be finite and match the basis dimensions",
                        ));
                    }
                    if end.position.replace(coordinates).is_some() {
                        return Err(fail("duplicate IfcCartesianPoint alternative"));
                    }
                }
                TrimSelect::ParameterValue { value, angle_unit } => {
                    if !value.is_finite() {
                        return Err(fail("parameter value must be finite"));
                    }
                    if end.parameter.replace((*value, *angle_unit)).is_some() {
                        return Err(fail("duplicate IfcParameterValue alternative"));
                    }
                }
            }
        }
        Ok(end)
    }

    fn radians(&self, name: &str) -> Result<Option<f64>, String> {
        let Some((value, unit)) = self.parameter else {
            return Ok(None);
        };
        let converted = match unit {
            TrimAngleUnit::Radian => value,
            TrimAngleUnit::Degree => value.to_radians(),
        };
        if !converted.is_finite() || (converted == 0.0 && value != 0.0) {
            return Err(format!(
                "{name}: parameter cannot be represented in project radians"
            ));
        }
        Ok(Some(converted))
    }

    fn check(&self, name: &str, radian: Option<f64>, conic: &ConicFrame) -> Result<(), String> {
        let Some(coordinates) = self.position else {
            return Ok(());
        };
        let delta = xyz(coordinates) * conic.scale - conic.center;
        if let Some(angle) = radian {
            if !conic.coincides(delta, angle) {
                return Err(format!(
                    "{name}: Cartesian point and parameter do not coincide on the conic"
                ));
            }
        } else if !conic.cartesian_on_basis(delta) {
            return Err(format!("{name}: Cartesian point is off the conic basis"));
        }
        Ok(())
    }
}

fn same_cycle(a: f64, b: f64) -> bool {
    if a == b {
        return true;
    }
    if (a - b).abs() < std::f64::consts::PI {
        return false;
    }
    // Angles may use different full turns. Compare their unit-circle
    // positions, allowing roundoff from argument reduction and conversion.
    // Do not collapse distinct adjacent parameters in the same interval.
    let (a_sin, a_cos) = a.sin_cos();
    let (b_sin, b_cos) = b.sin_cos();
    (a_sin - b_sin).hypot(a_cos - b_cos) <= 8.0 * f64::EPSILON
}

fn same_degree_cycle(one: &TrimEnd<'_>, two: &TrimEnd<'_>) -> bool {
    match (one.parameter, two.parameter) {
        (Some((a, TrimAngleUnit::Degree)), Some((b, TrimAngleUnit::Degree))) => {
            // For an author parameterized in degrees, 360 is exact. Check
            // the authored values even if conversion of many turns to
            // radians adds more roundoff than a single turn.
            let difference = ((a % 360.0) - (b % 360.0)).abs();
            (a - b).abs() >= 180.0 && (difference == 0.0 || difference == 360.0)
        }
        _ => false,
    }
}

fn write_trim_selects(
    out: &mut Writer,
    values: &[TrimSelect],
    radian: Option<f64>,
    scale: f64,
) -> Result<String, String> {
    let mut tokens = Vec::with_capacity(values.len());
    for value in values {
        match value {
            TrimSelect::ParameterValue { .. } => {
                let angle = radian.ok_or("trim parameter is missing its radian value")?;
                tokens.push(format!("IFCPARAMETERVALUE({})", Real(angle)));
            }
            TrimSelect::CartesianPoint { coordinates } => {
                let coordinates = coordinate_args(coordinates, scale)?;
                tokens.push(out.entity("IFCCARTESIANPOINT", coordinates).to_string());
            }
        }
    }
    Ok(format!("({})", tokens.join(",")))
}

/// Write native curve items without a shape wrapper. The merged Reference
/// path appends its resolved authored item to this list before wrapping it.
pub(crate) fn write_items(
    out: &mut Writer,
    unit: Unit,
    data: &CurveData,
) -> Result<(usize, Vec<Id>), ExportError> {
    let dimensions = data.validated_dimensions().map_err(ExportError::Manifest)?;
    let mut items = Vec::new();
    for (index, curve) in data.curves.iter().enumerate() {
        items.push(write_item(out, unit, dimensions, curve).map_err(|detail| {
            ExportError::Geometry(format!("{}: item {}: {detail}", data.prefix(), index + 1))
        })?);
    }
    Ok((dimensions, items))
}

/// Serialize one dedicated IfcShapeRepresentation. The caller collects it
/// with the body's other representations in one ProductDefinitionShape.
pub(crate) fn write(
    out: &mut Writer,
    context: Id,
    unit: Unit,
    data: &CurveData,
) -> Result<Id, ExportError> {
    let (dimensions, mut items) = write_items(out, unit, data)?;
    let representation_type = match data.identifier {
        CurveRole::FootPrint => {
            let set = out.entity("IFCGEOMETRICCURVESET", list(&items));
            items = vec![set];
            "GeometricCurveSet"
        }
        CurveRole::Axis | CurveRole::Reference if dimensions == 2 => "Curve2D",
        CurveRole::Axis | CurveRole::Reference => "Curve3D",
    };
    let label = Quoted(data.identifier.as_str());
    let rep_type = Quoted(representation_type);
    let items = list(&items);
    Ok(out.entity(
        "IFCSHAPEREPRESENTATION",
        format_args!("{context},{label},{rep_type},{items}"),
    ))
}

fn write_item(
    out: &mut Writer,
    unit: Unit,
    dimensions: usize,
    item: &CurveItem,
) -> Result<Id, String> {
    let scale = IfcLength::model_scale(unit);
    match item {
        CurveItem::Polyline { points } => {
            let mut reuse = BTreeMap::new();
            let mut ids = Vec::new();
            for point in points {
                let key = point
                    .iter()
                    .map(|&x| if x == 0.0 { 0 } else { x.to_bits() })
                    .collect::<Vec<_>>();
                if let Some(&known) = reuse.get(&key) {
                    ids.push(known);
                    continue;
                }
                let id = out.entity("IFCCARTESIANPOINT", coordinate_args(point, scale)?);
                reuse.insert(key, id);
                ids.push(id);
            }
            Ok(out.entity("IFCPOLYLINE", list(&ids)))
        }
        CurveItem::IndexedPolyCurve {
            points,
            segments,
            self_intersect,
        } => {
            let values = points
                .iter()
                .map(|point| coordinate_args(point, scale))
                .collect::<Result<Vec<_>, _>>()?
                .join(",");
            let point_list = if dimensions == 2 {
                "IFCCARTESIANPOINTLIST2D"
            } else {
                "IFCCARTESIANPOINTLIST3D"
            };
            let points_id = out.entity(point_list, format_args!("({values}),$"));
            let segments = if let Some(segments) = segments {
                let mut values = Vec::new();
                for (i, segment) in segments.iter().enumerate() {
                    if let CurveSegment::ArcIndex { indices: [a, b, c] } = segment {
                        let source = [
                            points[a - 1].as_slice(),
                            points[b - 1].as_slice(),
                            points[c - 1].as_slice(),
                        ];
                        if !arc_has_span(source, unit.meters_per_unit()) {
                            return Err(format!("segment {}: IfcArcIndex points are collinear within IFC precision (1e-8 m)", i + 1));
                        }
                    }
                    let indices = segment
                        .indices()
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(",");
                    values.push(format!("{}(({indices}))", segment.kind()));
                }
                format!("({})", values.join(","))
            } else {
                "$".into()
            };
            let intersect = match self_intersect {
                Some(true) => ".T.",
                Some(false) => ".F.",
                None => "$",
            };
            Ok(out.entity(
                "IFCINDEXEDPOLYCURVE",
                format_args!("{points_id},{segments},{intersect}"),
            ))
        }
        CurveItem::Circle {
            center,
            radius,
            axis,
            ref_direction,
        } => Conic::circle(center, *radius, *axis, ref_direction.as_deref()).write(out, scale),
        CurveItem::Ellipse {
            center,
            semi_axis1,
            semi_axis2,
            axis,
            ref_direction,
        } => Conic::ellipse(
            center,
            *semi_axis1,
            *semi_axis2,
            *axis,
            ref_direction.as_deref(),
        )
        .write(out, scale),
        CurveItem::TrimmedCurve {
            basis,
            trim1,
            trim2,
            sense_agreement,
            master_representation,
        } => {
            let conic = basis.conic();
            let a = TrimEnd::from_input("trim1", trim1, dimensions)?;
            let b = TrimEnd::from_input("trim2", trim2, dimensions)?;
            let pa = a.radians("trim1")?;
            let pb = b.radians("trim2")?;
            if same_degree_cycle(&a, &b) || pa.zip(pb).is_some_and(|(x, y)| same_cycle(x, y)) {
                return Err(
                    "trim1 and trim2: parameter endpoints coincide on the closed conic".into(),
                );
            }
            if a.position.is_some() || b.position.is_some() {
                let frame = conic.frame(unit)?;
                a.check("trim1", pa, &frame)?;
                b.check("trim2", pb, &frame)?;
            }
            let basis = conic.write(out, scale)?;
            let trim1 = write_trim_selects(out, trim1, pa, scale)?;
            let trim2 = write_trim_selects(out, trim2, pb, scale)?;
            let sense = if *sense_agreement { ".T." } else { ".F." };
            let preference = master_representation.token();
            Ok(out.entity(
                "IFCTRIMMEDCURVE",
                format_args!("{basis},{trim1},{trim2},{sense},{preference}"),
            ))
        }
    }
}

fn arc_has_span(points: [&[f64]; 3], metres_per_unit: f64) -> bool {
    CircularArcGeometry::at_context_precision(points, metres_per_unit).is_some()
}

/// The chord triangle, normalized by a physical length. This keeps extrema
/// out of squared or cubed distance expressions. Validation never supplies
/// new coordinates, an angle, or a radius to the writer.
pub(crate) struct CircularArcGeometry {
    span_metres: f64,
    sides: [f64; 3],
    cross: f64,
}

impl CircularArcGeometry {
    pub(crate) fn at_context_precision(
        [a, b, c]: [&[f64]; 3],
        metres_per_unit: f64,
    ) -> Option<Self> {
        let a = xyz(a);
        let b = xyz(b);
        let c = xyz(c);
        let u = (b - a) * metres_per_unit;
        let v = (c - a) * metres_per_unit;
        let span_metres = [u.x, u.y, u.z, v.x, v.y, v.z]
            .into_iter()
            .map(f64::abs)
            .fold(0.0, f64::max);
        if span_metres == 0.0 || !span_metres.is_finite() {
            return None;
        }
        let u = u * (1.0 / span_metres);
        let v = v * (1.0 / span_metres);
        let sides = [u.len(), v.len(), (u - v).len()];
        let cross = u.cross(v).len();
        let longest = sides.into_iter().fold(0.0, f64::max);
        // Altitude over the longest chord must exceed the IFC context precision.
        (cross / longest > IFC_PRECISION_METRES / span_metres).then_some(Self {
            span_metres,
            sides,
            cross,
        })
    }

    /// Check the narrow mixed directrix without supplying computed geometry to the writer.
    pub(crate) fn validate_forward_tangent_runs(
        &self,
        [inlet, start, middle, end, outlet]: [&[f64]; 5],
        metres_per_unit: f64,
    ) -> Result<(), &'static str> {
        let [inlet, start, middle, end, outlet] = [inlet, start, middle, end, outlet].map(xyz);
        let u = ((middle - start) * metres_per_unit) / self.span_metres;
        let v = ((end - start) * metres_per_unit) / self.span_metres;
        let normal = u.cross(v);
        // Circle center relative to the arc start, in normalized chord coordinates.
        let center = (v.cross(normal) * u.len_sq() + normal.cross(u) * v.len_sq())
            / (2.0 * normal.len_sq());
        let radial = [-center, v - center];
        let sector = normal.dot(radial[0].cross(radial[1]));
        if !center.is_finite() || !sector.is_finite() || sector <= 0.0 {
            return Err("line-arc-line Directrix requires an authored minor arc");
        }
        let runs = [start - inlet, outlet - end];
        for (run, r) in runs.into_iter().zip(radial) {
            let physical = run * metres_per_unit;
            let length = physical.len();
            if !length.is_finite() || length <= IFC_PRECISION_METRES {
                return Err("line-arc-line Directrix requires two nondegenerate straight runs");
            }
            let t = normal.cross(r);
            let tangent_length = t.len();
            if !tangent_length.is_finite() || tangent_length == 0.0 {
                return Err("cannot resolve the authored arc tangent");
            }
            let actual = physical / length;
            let tangent = t / tangent_length;
            // Express the directional difference as a displacement at both existing scales.
            let offset = actual.cross(tangent).len() * length.max(self.span_metres);
            if actual.dot(tangent) <= 0.0 || offset > IFC_PRECISION_METRES {
                return Err("line-arc-line Directrix requires forward tangent joins within IFC context precision (1e-8 m)");
            }
        }
        Ok(())
    }

    pub(crate) fn sweep_radius_fits(&self, radius_metres: f64) -> bool {
        // Circumradius R = abc / (4 * triangle area) = abc / (2 * |u × v|).
        let bend = self.sides.into_iter().product::<f64>() / (2.0 * self.cross);
        let outer = radius_metres / self.span_metres;
        // A limit within rounding error does not establish a strict inequality.
        outer < bend * (1.0 - 8.0 * f64::EPSILON)
    }
}

fn conic_placement(
    out: &mut Writer,
    center: &[f64],
    axis: Option<[f64; 3]>,
    reference: Option<&[f64]>,
    scale: f64,
) -> Result<Id, String> {
    let center_id = out.entity("IFCCARTESIANPOINT", coordinate_args(center, scale)?);
    let reference = reference
        .map(|vector| coordinate_args(vector, 1.0).map(|p| out.entity("IFCDIRECTION", p)))
        .transpose()?;
    let reference = optional_id(reference);
    if center.len() == 2 {
        Ok(out.entity(
            "IFCAXIS2PLACEMENT2D",
            format_args!("{center_id},{reference}"),
        ))
    } else {
        let axis = axis
            .map(|vector| coordinate_args(&vector, 1.0).map(|p| out.entity("IFCDIRECTION", p)))
            .transpose()?;
        let axis = optional_id(axis);
        Ok(out.entity(
            "IFCAXIS2PLACEMENT3D",
            format_args!("{center_id},{axis},{reference}"),
        ))
    }
}

pub(crate) fn coordinate_args(point: &[f64], scale: f64) -> Result<String, String> {
    let mut values = Vec::new();
    for &value in point {
        let converted = value * scale;
        if !converted.is_finite() || (converted == 0.0 && value != 0.0) {
            return Err("coordinate cannot be represented in the IFC frame".into());
        }
        values.push(Real(converted).to_string());
    }
    Ok(format!("({})", values.join(",")))
}

fn scaled_length(value: f64, scale: f64, field: &str) -> Result<f64, String> {
    let converted = value * scale;
    positive_length(converted, field)?;
    Ok(converted)
}
