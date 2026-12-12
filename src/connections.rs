//! Authored connections between already exported IFC elements.

use crate::{
    boundary::PlaneLoop,
    geometry::IfcLength,
    ifc::write_connection_surface_geometry,
    model_data::AuthoredGeometryReference,
    schema_records::PreparedRecords,
    spf::{Id, Quoted, Real, Writer},
    whole::{self, Ids},
    BoundarySurface, ExportError, LogicalValue,
};
use sculta_core::Unit;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum PathConnectionType {
    #[serde(rename = "ATSTART")]
    AtStart,
    #[serde(rename = "ATEND")]
    AtEnd,
    #[serde(rename = "ATPATH")]
    AtPath,
    #[serde(rename = "NOTDEFINED")]
    NotDefined,
}

impl PathConnectionType {
    fn token(self) -> &'static str {
        match self {
            Self::AtStart => ".ATSTART.",
            Self::AtEnd => ".ATEND.",
            Self::AtPath => ".ATPATH.",
            Self::NotDefined => ".NOTDEFINED.",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathConnectionGeometry {
    pub curve_on_relating_element: Vec<[f64; 2]>,
    pub curve_on_related_element: Option<Vec<[f64; 2]>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathConnection {
    pub id: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub relating_id: String,
    pub related_id: String,
    #[serde(default)]
    pub relating_priorities: Vec<i64>,
    #[serde(default)]
    pub related_priorities: Vec<i64>,
    pub relating_connection_type: PathConnectionType,
    pub related_connection_type: PathConnectionType,
    pub connection_geometry: Option<PathConnectionGeometry>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RealizingElementConnection {
    pub id: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub relating_id: String,
    pub related_id: String,
    pub realizing_element_ids: Vec<String>,
    pub connection_type: Option<String>,
    pub connection_geometry: Option<ConnectionPointGeometry>,
    pub connection_surface_geometry: Option<ConnectionSurfaceGeometry<ElementContactSurface>>,
    pub connection_curve_geometry: Option<ConnectionCurveGeometry>,
    pub connection_volume_ref: Option<AuthoredGeometryReference>,
}

/// Authored Cartesian points, each in its endpoint element's local frame.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectionPointGeometry {
    pub point_on_relating_element: [f64; 3],
    pub point_on_related_element: Option<[f64; 3]>,
    pub eccentricity: Option<ConnectionPointEccentricity>,
}

/// Selects IFC's eccentric subtype. Offsets run from related to relating in
/// the relating element's frame. If omitted, the two points define the offset.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectionPointEccentricity {
    pub offsets: Option<[f64; 3]>,
}

/// An authored direct IFC link, with no fastener, path, or spatial boundary.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ElementConnection {
    pub id: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub relating_id: String,
    pub related_id: String,
    pub connection_geometry: Option<ConnectionSurfaceGeometry<ElementContactSurface>>,
    pub connection_curve_geometry: Option<ConnectionCurveGeometry>,
    pub connection_point_geometry: Option<DirectConnectionPointGeometry>,
    pub connection_volume_ref: Option<AuthoredGeometryReference>,
}

/// Plain authored Cartesian points in the respective local frames.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectConnectionPointGeometry {
    pub point_on_relating_element: [f64; 3],
    pub point_on_related_element: Option<[f64; 3]>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectionSurfaceGeometry<S = BoundarySurface> {
    pub surface_on_relating_element: S,
    pub surface_on_related_element: Option<S>,
}

/// Authored planar contact surface for a direct element connection.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ElementContactSurface {
    pub polygon: Vec<[f64; 3]>,
    pub normal: Option<[f64; 3]>,
    pub inner_boundaries: Option<Vec<Vec<[f64; 3]>>>,
}

/// Authored 3D polylines, each in its own element-local frame.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectionCurveGeometry {
    pub curve_on_relating_element: Vec<[f64; 3]>,
    pub curve_on_related_element: Option<Vec<[f64; 3]>>,
}

/// Authored interference between two physical or two spatial elements. No overlap is computed.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ElementInterference {
    pub id: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub relating_id: String,
    pub related_id: String,
    pub implied_order: LogicalValue,
    pub interference_type: Option<String>,
    pub interference_geometry: Option<ConnectionSurfaceGeometry>,
    pub interference_volume_ref: Option<AuthoredGeometryReference>,
    pub interference_space_id: Option<String>,
}

/// An authored sensing/control link. Neither products nor ports are inferred.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlowControlConnection {
    pub id: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub flow_element_id: String,
    pub control_element_ids: Vec<String>,
}

impl<S> ConnectionSurfaceGeometry<S> {
    pub(crate) fn endpoints(&self) -> [(&'static str, Option<&S>); 2] {
        [
            (
                "surface_on_relating_element",
                Some(&self.surface_on_relating_element),
            ),
            (
                "surface_on_related_element",
                self.surface_on_related_element.as_ref(),
            ),
        ]
    }

    fn write_with(
        &self,
        out: &mut Writer,
        units: Unit,
        at: &str,
        plane: impl Fn(&str, &S, Unit) -> Result<PlaneLoop, ExportError>,
    ) -> Result<Id, ExportError> {
        let surface = plane(
            &format!("{at}.surface_on_relating_element"),
            &self.surface_on_relating_element,
            units,
        )?;
        let other = self
            .surface_on_related_element
            .as_ref()
            .map(|b| plane(&format!("{at}.surface_on_related_element"), b, units))
            .transpose()?;
        Ok(write_connection_surface_geometry(
            out,
            &surface,
            other.as_ref(),
        ))
    }
}

impl ConnectionSurfaceGeometry {
    fn write(&self, out: &mut Writer, units: Unit, at: &str) -> Result<Id, ExportError> {
        self.write_with(out, units, at, PlaneLoop::for_element_contact)
    }
}

impl ConnectionSurfaceGeometry<ElementContactSurface> {
    fn write(&self, out: &mut Writer, units: Unit, at: &str) -> Result<Id, ExportError> {
        self.write_with(out, units, at, |at, surface, units| {
            PlaneLoop::for_contact_region(
                at,
                &surface.polygon,
                surface.normal,
                surface.inner_boundaries.as_deref().unwrap_or(&[]),
                units,
            )
        })
    }
}

fn endpoint(index: &BTreeMap<&str, Id>, id: &str, at: &str) -> Result<Id, ExportError> {
    index.get(id).copied().ok_or_else(|| {
        ExportError::Manifest(format!(
            "{at}: occurrence '{id}' did not produce an IFC element"
        ))
    })
}

fn priorities(values: &[i64]) -> String {
    let tokens = values.iter().map(i64::to_string).collect::<Vec<_>>();
    format!("({})", tokens.join(","))
}

fn polyline<const N: usize>(
    out: &mut Writer,
    points: &[[f64; N]],
    units: Unit,
    at: &str,
) -> Result<Id, ExportError> {
    let scale = IfcLength::model_scale(units);
    let mut ids = Vec::with_capacity(points.len());
    for point in points {
        let local = point.map(|x| x * scale);
        if local.iter().any(|value| !value.is_finite()) {
            return Err(ExportError::Geometry(format!(
                "{at} contains a coordinate not representable in project units"
            )));
        }
        let coords = local.map(|x| Real(x).to_string()).join(",");
        ids.push(out.entity("IFCCARTESIANPOINT", format_args!("({coords})")));
    }
    Ok(out.entity("IFCPOLYLINE", whole::list(&ids)))
}

type CurveEndpoint<'a> = (&'static str, Option<&'a [[f64; 3]]>);

impl ConnectionCurveGeometry {
    pub(crate) fn endpoints(&self) -> [CurveEndpoint<'_>; 2] {
        [
            (
                "curve_on_relating_element",
                Some(&self.curve_on_relating_element),
            ),
            (
                "curve_on_related_element",
                self.curve_on_related_element.as_deref(),
            ),
        ]
    }

    fn write(&self, out: &mut Writer, units: Unit, at: &str) -> Result<Id, ExportError> {
        let scale = IfcLength::model_scale(units);
        let write_polyline = |out: &mut Writer, points: &[[f64; 3]], at: &str| {
            let mut last = None;
            for (j, point) in points.iter().enumerate() {
                let converted = point.map(|x| x * scale);
                if point
                    .iter()
                    .zip(converted)
                    .any(|(&x, y)| !y.is_finite() || (x != 0.0 && y == 0.0))
                {
                    return Err(ExportError::Geometry(format!(
                        "{at}[{j}] contains a coordinate not representable in project units"
                    )));
                }
                if last == Some(converted) {
                    return Err(ExportError::Geometry(format!(
                        "{at}[{j}] repeats the previous point in project units"
                    )));
                }
                last = Some(converted);
            }
            polyline(out, points, units, at)
        };
        let a = write_polyline(
            out,
            &self.curve_on_relating_element,
            &format!("{at}.curve_on_relating_element"),
        )?;
        let b = self
            .curve_on_related_element
            .as_deref()
            .map(|points| write_polyline(out, points, &format!("{at}.curve_on_related_element")))
            .transpose()?;
        Ok(out.entity(
            "IFCCONNECTIONCURVEGEOMETRY",
            format_args!("{a},{}", whole::optional_id(b)),
        ))
    }
}

pub(crate) struct ReservedElementConnection<'data> {
    id: Id,
    guid: String,
    relating: Id,
    related: Id,
    row: &'data ElementConnection,
    index: usize,
}

impl ReservedElementConnection<'_> {
    fn emit(self, out: &mut Writer, geometry: Option<Id>) {
        let c = self.row;
        let (relating, related) = (self.relating, self.related);
        out.entity_at(
            self.id,
            "IFCRELCONNECTSELEMENTS",
            format_args!(
                "{},$,{},{},{},{relating},{related}",
                Quoted(&self.guid),
                whole::optional_text(c.name.as_deref()),
                whole::optional_text(c.description.as_deref()),
                whole::optional_id(geometry)
            ),
        );
    }
}

pub(crate) fn write_element_connections<'data>(
    out: &mut Writer,
    ids: &mut Ids,
    connections: &'data [ElementConnection],
    index: &BTreeMap<&str, Id>,
    units: Unit,
) -> Result<Vec<ReservedElementConnection<'data>>, ExportError> {
    let mut deferred = Vec::new();
    for (i, c) in connections.iter().enumerate() {
        let at = format!("element_connections[{i}]");
        let relating = endpoint(index, &c.relating_id, &format!("{at}.relating_id"))?;
        let related = endpoint(index, &c.related_id, &format!("{at}.related_id"))?;
        let geometry = if let Some(g) = &c.connection_point_geometry {
            if c.connection_geometry.is_some() || c.connection_curve_geometry.is_some() {
                return Err(ExportError::Manifest(format!(
                    "{at}: connection_point_geometry is mutually exclusive with the surface and curve IFC geometry forms"
                )));
            }
            Some(write_connection_point(
                out,
                &ConnectionPointGeometry {
                    point_on_relating_element: g.point_on_relating_element,
                    point_on_related_element: g.point_on_related_element,
                    eccentricity: None,
                },
                units,
                &format!("{at}.connection_point_geometry"),
            )?)
        } else {
            match (&c.connection_geometry, &c.connection_curve_geometry) {
                (Some(surface), None) => {
                    Some(surface.write(out, units, &format!("{at}.connection_geometry"))?)
                }
                (None, Some(curve)) => {
                    Some(curve.write(out, units, &format!("{at}.connection_curve_geometry"))?)
                }
                (None, None) => None,
                (Some(_), Some(_)) => {
                    return Err(ExportError::Manifest(format!(
                        "{at}: connection_geometry and connection_curve_geometry are mutually exclusive IFC geometry forms"
                    )))
                }
            }
        };
        let guid = ids.provided_or_new(c.id.as_deref().unwrap_or_default());
        let row = ReservedElementConnection {
            id: out.reserve(),
            guid,
            relating,
            related,
            row: c,
            index: i,
        };
        if c.connection_volume_ref.is_some() {
            // Retain the direct relationship's STEP allocation before raw records.
            deferred.push(row);
        } else {
            row.emit(out, geometry);
        }
    }
    Ok(deferred)
}

pub(crate) fn write_deferred_element_connection_volumes(
    out: &mut Writer,
    records: &PreparedRecords<'_, '_>,
    deferred: Vec<ReservedElementConnection<'_>>,
) -> Result<(), ExportError> {
    for row in deferred {
        let reference = row.row.connection_volume_ref.as_ref()
            .expect("only authored direct connection volume aliases are deferred");
        let at = format!("element_connections[{}].connection_volume_ref", row.index);
        let geometry = records.authored_connection_volume(&reference.r#ref, &at)?;
        row.emit(out, Some(geometry));
    }
    Ok(())
}

pub(crate) struct ReservedElementInterference<'data> {
    id: Id,
    guid: String,
    relating: Id,
    related: Id,
    interference_space: Option<Id>,
    row: &'data ElementInterference,
    index: usize,
}

impl ReservedElementInterference<'_> {
    fn emit(self, out: &mut Writer, geometry: Option<Id>) {
        let c = self.row;
        let (relating, related) = (self.relating, self.related);
        out.entity_at(
            self.id,
            "IFCRELINTERFERESELEMENTS",
            format_args!(
                "{},$,{},{},{relating},{related},{},{},{},{}",
                Quoted(&self.guid),
                whole::optional_text(c.name.as_deref()),
                whole::optional_text(c.description.as_deref()),
                whole::optional_id(geometry),
                whole::optional_text(c.interference_type.as_deref()),
                c.implied_order.spf_token(),
                whole::optional_id(self.interference_space),
            ),
        );
    }
}

pub(crate) fn write_element_interferences<'data>(
    out: &mut Writer,
    ids: &mut Ids,
    interferences: &'data [ElementInterference],
    index: &BTreeMap<&str, Id>,
    units: Unit,
) -> Result<Vec<ReservedElementInterference<'data>>, ExportError> {
    let mut deferred = Vec::new();
    for (i, c) in interferences.iter().enumerate() {
        let at = format!("element_interferences[{i}]");
        let relating = endpoint(index, &c.relating_id, &format!("{at}.relating_id"))?;
        let related = endpoint(index, &c.related_id, &format!("{at}.related_id"))?;
        let geometry = c
            .interference_geometry
            .as_ref()
            .map(|g| g.write(out, units, &format!("{at}.interference_geometry")))
            .transpose()?;
        let interference_space = c
            .interference_space_id
            .as_deref()
            .map(|id| endpoint(index, id, &format!("{at}.interference_space_id")))
            .transpose()?;
        let row = ReservedElementInterference {
            id: out.reserve(),
            guid: ids.provided_or_new(c.id.as_deref().unwrap_or_default()),
            relating,
            related,
            interference_space,
            row: c,
            index: i,
        };
        if c.interference_volume_ref.is_some() {
            // Reserve in the authored sequence; only the raw alias waits.
            deferred.push(row);
        } else {
            row.emit(out, geometry);
        }
    }
    Ok(deferred)
}

pub(crate) fn write_deferred_interference_volumes(
    out: &mut Writer,
    records: &PreparedRecords<'_, '_>,
    deferred: Vec<ReservedElementInterference<'_>>,
) -> Result<(), ExportError> {
    for row in deferred {
        let reference = row
            .row
            .interference_volume_ref
            .as_ref()
            .expect("only authored volume aliases are deferred");
        let at = format!(
            "element_interferences[{}].interference_volume_ref",
            row.index
        );
        let id = records.authored_connection_volume(&reference.r#ref, &at)?;
        row.emit(out, Some(id));
    }
    Ok(())
}

pub(crate) struct ReservedFlowControl<'data> {
    id: Id,
    guid: String,
    flow: Id,
    row: &'data FlowControlConnection,
    index: usize,
    controls: Vec<Option<Id>>,
}

impl ReservedFlowControl<'_> {
    fn emit(&self, out: &mut Writer, controls: &[Id]) {
        let flow = self.flow;
        out.entity_at(
            self.id,
            "IFCRELFLOWCONTROLELEMENTS",
            format_args!(
                "{},$,{},{},{},{flow}",
                Quoted(&self.guid),
                whole::optional_text(self.row.name.as_deref()),
                whole::optional_text(self.row.description.as_deref()),
                whole::list(controls),
            ),
        );
    }
}

pub(crate) fn write_flow_controls<'data>(
    out: &mut Writer,
    ids: &mut Ids,
    connections: &'data [FlowControlConnection],
    index: &BTreeMap<&str, Id>,
) -> Result<Vec<ReservedFlowControl<'data>>, ExportError> {
    let mut deferred = Vec::new();
    for (i, connection) in connections.iter().enumerate() {
        let at = format!("flow_control_connections[{i}].flow_element_id");
        let flow = endpoint(index, &connection.flow_element_id, &at)?;
        let controls = connection
            .control_element_ids
            .iter()
            .map(|id| index.get(id.as_str()).copied())
            .collect();
        let row = ReservedFlowControl {
            id: out.reserve(),
            guid: ids.provided_or_new(connection.id.as_deref().unwrap_or_default()),
            flow,
            row: connection,
            index: i,
            controls,
        };
        // Keep native-only rows in their original STEP position. A mixed row
        // reserves that same ID but needs the prepared raw-record index.
        if let Some(controls) = row.controls.iter().copied().collect::<Option<Vec<_>>>() {
            row.emit(out, &controls);
        } else {
            deferred.push(row);
        }
    }
    Ok(deferred)
}

pub(crate) fn write_deferred_flow_controls(
    out: &mut Writer,
    records: &PreparedRecords<'_, '_>,
    deferred: Vec<ReservedFlowControl<'_>>,
) -> Result<(), ExportError> {
    for row in deferred {
        let controls = row
            .controls
            .iter()
            .zip(&row.row.control_element_ids)
            .enumerate()
            .map(|(j, (native, guid))| match native {
                Some(id) => Ok(*id),
                None => records.entity_reference(
                    guid,
                    "IfcDistributionControlElement",
                    &format!(
                        "flow_control_connections[{}].control_element_ids[{j}]",
                        row.index
                    ),
                ),
            })
            .collect::<Result<Vec<_>, _>>()?;
        row.emit(out, &controls);
    }
    Ok(())
}

pub(crate) fn write_path_connections(
    out: &mut Writer,
    ids: &mut Ids,
    connections: &[PathConnection],
    index: &BTreeMap<&str, Id>,
    units: Unit,
) -> Result<(), ExportError> {
    for (i, c) in connections.iter().enumerate() {
        let at = format!("path_connections[{i}]");
        let relating = endpoint(index, &c.relating_id, &format!("{at}.relating_id"))?;
        let related = endpoint(index, &c.related_id, &format!("{at}.related_id"))?;
        let geometry = if let Some(g) = &c.connection_geometry {
            let a = polyline(
                out,
                &g.curve_on_relating_element,
                units,
                &format!("{at}.connection_geometry.curve_on_relating_element"),
            )?;
            let b = g
                .curve_on_related_element
                .as_deref()
                .map(|curve| {
                    polyline(
                        out,
                        curve,
                        units,
                        &format!("{at}.connection_geometry.curve_on_related_element"),
                    )
                })
                .transpose()?;
            Some(out.entity(
                "IFCCONNECTIONCURVEGEOMETRY",
                format_args!("{a},{}", whole::optional_id(b)),
            ))
        } else {
            None
        };
        let guid = ids.provided_or_new(c.id.as_deref().unwrap_or_default());
        out.entity(
            "IFCRELCONNECTSPATHELEMENTS",
            format_args!(
                "{},$,{},{},{},{relating},{related},{},{},{},{}",
                Quoted(&guid),
                whole::optional_text(c.name.as_deref()),
                whole::optional_text(c.description.as_deref()),
                whole::optional_id(geometry),
                priorities(&c.relating_priorities),
                priorities(&c.related_priorities),
                c.related_connection_type.token(),
                c.relating_connection_type.token(),
            ),
        );
    }
    Ok(())
}

pub(crate) struct ReservedRealizingElementConnection<'data> {
    id: Id,
    guid: String,
    relating: Id,
    related: Id,
    realizing: Vec<Id>,
    row: &'data RealizingElementConnection,
    index: usize,
}

impl ReservedRealizingElementConnection<'_> {
    fn emit(self, out: &mut Writer, geometry: Option<Id>) {
        let c = self.row;
        let (relating, related) = (self.relating, self.related);
        out.entity_at(
            self.id,
            "IFCRELCONNECTSWITHREALIZINGELEMENTS",
            format_args!(
                "{},$,{},{},{},{relating},{related},{},{}",
                Quoted(&self.guid),
                whole::optional_text(c.name.as_deref()),
                whole::optional_text(c.description.as_deref()),
                whole::optional_id(geometry),
                whole::list(&self.realizing),
                whole::optional_text(c.connection_type.as_deref()),
            ),
        );
    }
}

pub(crate) fn write_realizing_element_connections<'data>(
    out: &mut Writer,
    ids: &mut Ids,
    connections: &'data [RealizingElementConnection],
    index: &BTreeMap<&str, Id>,
    units: Unit,
) -> Result<Vec<ReservedRealizingElementConnection<'data>>, ExportError> {
    let mut deferred = Vec::new();
    for (i, c) in connections.iter().enumerate() {
        let at = format!("realizing_element_connections[{i}]");
        let relating = endpoint(index, &c.relating_id, &format!("{at}.relating_id"))?;
        let related = endpoint(index, &c.related_id, &format!("{at}.related_id"))?;
        let realizing = c
            .realizing_element_ids
            .iter()
            .enumerate()
            .map(|(j, id)| endpoint(index, id, &format!("{at}.realizing_element_ids[{j}]")))
            .collect::<Result<Vec<_>, _>>()?;
        // ModelData validation allows only one authored form for this IFC slot.
        let geometry = if let Some(g) = &c.connection_geometry {
            Some(write_connection_point(
                out,
                g,
                units,
                &format!("{at}.connection_geometry"),
            )?)
        } else if let Some(g) = &c.connection_surface_geometry {
            Some(g.write(out, units, &format!("{at}.connection_surface_geometry"))?)
        } else {
            c.connection_curve_geometry
                .as_ref()
                .map(|g| g.write(out, units, &format!("{at}.connection_curve_geometry")))
                .transpose()?
        };
        let row = ReservedRealizingElementConnection {
            id: out.reserve(),
            guid: ids.provided_or_new(c.id.as_deref().unwrap_or_default()),
            relating,
            related,
            realizing,
            row: c,
            index: i,
        };
        if c.connection_volume_ref.is_some() {
            // Same reservation order; only the existing raw alias waits.
            deferred.push(row);
        } else {
            row.emit(out, geometry);
        }
    }
    Ok(deferred)
}

pub(crate) fn write_deferred_realizing_connection_volumes(
    out: &mut Writer,
    records: &PreparedRecords<'_, '_>,
    deferred: Vec<ReservedRealizingElementConnection<'_>>,
) -> Result<(), ExportError> {
    for row in deferred {
        let reference = row.row.connection_volume_ref.as_ref()
            .expect("only authored realized connection volume aliases are deferred");
        let at = format!("realizing_element_connections[{}].connection_volume_ref", row.index);
        let geometry = records.authored_connection_volume(&reference.r#ref, &at)?;
        row.emit(out, Some(geometry));
    }
    Ok(())
}

fn write_connection_point(
    out: &mut Writer,
    g: &ConnectionPointGeometry,
    units: Unit,
    at: &str,
) -> Result<Id, ExportError> {
    let scale = IfcLength::model_scale(units);
    let convert = |v: [f64; 3], field: &str| {
        let converted = v.map(|value| value * scale);
        if v.iter()
            .zip(converted)
            .any(|(&source, output)| !output.is_finite() || (source != 0.0 && output == 0.0))
        {
            return Err(ExportError::Geometry(format!(
                "{at}.{field} contains a length not representable in project units"
            )));
        }
        Ok(converted.map(Real))
    };
    let mut point = |v, field| {
        let [x, y, z] = convert(v, field)?;
        Ok::<_, ExportError>(out.entity("IFCCARTESIANPOINT", format_args!("({x},{y},{z})")))
    };
    let a = point(g.point_on_relating_element, "point_on_relating_element")?;
    let b = g
        .point_on_related_element
        .map(|v| point(v, "point_on_related_element"))
        .transpose()?;
    let b = whole::optional_id(b);
    Ok(match &g.eccentricity {
        None => out.entity("IFCCONNECTIONPOINTGEOMETRY", format_args!("{a},{b}")),
        Some(e) => match e.offsets {
            Some(values) => {
                let [x, y, z] = convert(values, "eccentricity.offsets")?;
                out.entity(
                    "IFCCONNECTIONPOINTECCENTRICITY",
                    format_args!("{a},{b},{x},{y},{z}"),
                )
            }
            None => out.entity(
                "IFCCONNECTIONPOINTECCENTRICITY",
                format_args!("{a},{b},$,$,$"),
            ),
        },
    })
}
