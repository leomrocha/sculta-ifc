//! Optional, versioned authoring data carried in Sculta-Pipe comments.
//!
//! The metadata never chooses which scene occurrences to export. The caller
//! enumerates a complete scene before using the matching API.

use crate::wide_properties::{
    is_optical_ratio_member, is_vapor_resistance_factor, PropertyData, PropertyReference,
    PropertyValue,
};
use crate::{
    AuthoredRecord, ConnectionCurveGeometry, ConnectionSurfaceGeometry, DoorLiningProperties,
    ElementConnection, ElementContactSurface, ElementInterference, FlowControlConnection, LayerAxis,
    LayerKind, LayerSense, Material, OpeningMode, PathConnection, Placement, PresentationLayer,
    RealizingElementConnection, SpaceBoundary, Zone,
};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

pub const ANNOTATION_BEGIN: &str = "# sculta-ifc:begin v1";
pub const ANNOTATION_END: &str = "# sculta-ifc:end";
const DIRECTIVE_PREFIX: &str = "# sculta-ifc:";

/// The JSON Schema for the optional v1 object stored between the markers.
pub fn model_data_schema() -> &'static str {
    include_str!("../schema/model-data-v1.json")
}

/// A malformed annotation, or an authored reference that cannot be resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelDataError {
    pub line: Option<usize>,
    pub message: String,
}

impl ModelDataError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            line: None,
            message: message.into(),
        }
    }

    fn at(line: usize, message: impl Into<String>) -> Self {
        Self {
            line: Some(line),
            message: message.into(),
        }
    }
}

impl fmt::Display for ModelDataError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(line) = self.line {
            write!(out, "IFC model data, source line {line}: {}", self.message)
        } else {
            write!(out, "IFC model data: {}", self.message)
        }
    }
}

impl std::error::Error for ModelDataError {}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelData {
    pub project: Option<ProjectData>,
    pub true_north: Option<[f64; 2]>,
    #[serde(default)]
    pub objects: Vec<ObjectData>,
    #[serde(default)]
    pub relationships: Vec<RelationshipData>,
    pub objective_associations: Option<Vec<ObjectiveAssociationData>>,
    pub classification_associations: Option<Vec<ClassificationAssociationData>>,
    pub approval_associations: Option<Vec<ApprovalAssociationData>>,
    #[serde(default)]
    pub element_connections: Vec<ElementConnection>,
    #[serde(default)]
    pub path_connections: Vec<PathConnection>,
    #[serde(default)]
    pub realizing_element_connections: Vec<RealizingElementConnection>,
    #[serde(default)]
    pub element_interferences: Vec<ElementInterference>,
    #[serde(default)]
    pub flow_control_connections: Vec<FlowControlConnection>,
    #[serde(default, deserialize_with = "optional_ids::zones")]
    pub zones: Vec<Zone>,
    #[serde(default)]
    pub presentation_layers: Vec<PresentationLayer>,
    #[serde(default, deserialize_with = "optional_ids::boundaries")]
    pub space_boundaries: Vec<SpaceBoundary>,
    #[serde(default)]
    pub openings: Vec<OpeningData>,
    #[serde(default)]
    pub projections: Vec<ProjectionData>,
    #[serde(default)]
    pub materials: Vec<Material>,
    #[serde(default)]
    pub material_assignments: Vec<WholeMaterialAssignment>,
    #[serde(default)]
    pub layer_assignments: Vec<WholeLayerAssignment>,
    #[serde(default)]
    pub material_constituent_sets: Vec<crate::materials::MaterialConstituentSet>,
    #[serde(default)]
    pub material_profile_sets: Vec<crate::materials::MaterialProfileSet>,
    #[serde(default)]
    pub element_thermal: Vec<WholeElementThermal>,
    #[serde(default)]
    pub types: Vec<TypeData>,
    #[serde(default)]
    pub classifications: Vec<ClassificationData>,
    #[serde(default)]
    pub quantities: Vec<QuantitySetData>,
    pub georeferencing: Option<GeoreferencingData>,
    #[serde(default)]
    pub systems: Vec<SystemData>,
    #[serde(default)]
    pub port_connections: Vec<PortConnectionData>,
    #[serde(default)]
    pub property_sets: Vec<crate::wide_properties::PropertySetData>,
    #[serde(default)]
    pub curve_representations: Vec<crate::wide_curves::CurveData>,
    #[serde(default)]
    pub references: Vec<crate::wide_references::ReferenceData>,
    /// Additional IFC records authored by the model, with exact EXPRESS field names.
    #[serde(default)]
    pub ifc_records: Vec<AuthoredRecord>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectData {
    pub id: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub long_name: Option<String>,
    pub phase: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectData {
    pub select: Option<OccurrenceSelector>,
    pub id: Option<String>,
    pub ifc_class: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub object_type: Option<String>,
    pub predefined_type: Option<String>,
    /// IFC Tag is a single occurrence identifier, separate from display metadata.
    pub tag: Option<String>,
    pub long_name: Option<String>,
    /// World-space IFC reference frame (scene units); it never moves scene geometry.
    pub placement: Option<Placement>,
    /// Authored local XY curves for a native IFC design grid.
    pub grid_axes: Option<GridAxesData>,
    /// Alias of an authored IfcBoundingBox in the selected product's local IFC coordinates.
    pub bounding_box: Option<BoundingBoxReference>,
    /// Alias of an authored 3D IfcPolyline attached as Reference geometry.
    pub reference_polyline: Option<AuthoredGeometryReference>,
    /// Alias of an authored 2D IfcPolyline attached in the FootPrint plan context.
    pub footprint_polyline: Option<AuthoredGeometryReference>,
    /// Existing authored 2D fill area for this explicitly placed IfcAnnotation.
    pub annotation_fill_area_ref: Option<AuthoredGeometryReference>,
    /// Existing authored 2D text literal with extent for this placed IfcAnnotation.
    pub annotation_text_ref: Option<AuthoredGeometryReference>,
    /// Alias of an authored extrusion attached as a separate Reference shape.
    pub reference_swept_solid: Option<AuthoredGeometryReference>,
    /// Alias of an exact authored straight, single-arc or polygonal swept disk.
    pub reference_swept_disk_solid: Option<AuthoredGeometryReference>,
    /// Exact authored 3D surfaces for a separate, optional Clearance representation.
    pub clearance_surfaces: Option<Vec<AuthoredGeometryReference>>,
    /// Exact authored IfcShapeAspect aliases to bind to the existing native product definition.
    pub shape_aspects: Option<Vec<AuthoredGeometryReference>>,
    pub overall_height: Option<f64>,
    pub overall_width: Option<f64>,
    pub door_operation_type: Option<String>,
    pub user_defined_operation_type: Option<String>,
    pub window_partitioning_type: Option<String>,
    pub user_defined_partitioning_type: Option<String>,
    pub port_flow_direction: Option<String>,
    pub port_system_type: Option<String>,
    /// Optional host-local frame for a metadata-only distribution port.
    pub port_frame: Option<PortFrameData>,
    pub assembly_place: Option<String>,
    pub composition_type: Option<String>,
    pub elevation: Option<f64>,
    pub ref_latitude: Option<Vec<i32>>,
    pub ref_longitude: Option<Vec<i32>>,
    pub ref_elevation: Option<f64>,
    /// Schema attribute values additional to the portable occurrence fields.
    /// Each occurrence writer admits only attributes declared for that class.
    #[serde(default)]
    pub attributes: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortFrameData {
    pub host_id: String,
    pub origin: [f64; 3],
    pub axis: Option<[f64; 3]>,
    pub ref_direction: Option<[f64; 3]>,
}

pub(crate) type PortDirections = ([f64; 3], [f64; 3]);

impl PortFrameData {
    /// IFC directions are ratios. Bound each vector by a positive scale
    /// factor before the cross-product test and before encoding the ratios.
    pub(crate) fn directions(&self) -> Result<Option<PortDirections>, &'static str> {
        fn bounded(v: [f64; 3]) -> Option<[f64; 3]> {
            if v.iter().any(|c| !c.is_finite()) {
                return None;
            }
            let scale = v.iter().fold(0.0_f64, |m, c| m.max(c.abs()));
            (scale > 0.0).then(|| v.map(|c| c / scale))
        }
        let (axis, reference) = match (self.axis, self.ref_direction) {
            (None, None) => return Ok(None),
            (Some(axis), Some(reference)) => (axis, reference),
            _ => return Err("supply both axis and ref_direction, or omit both"),
        };
        let a = bounded(axis).ok_or("axis must be finite and nonzero")?;
        let r = bounded(reference).ok_or("ref_direction must be finite and nonzero")?;
        let cross = [
            a[1] * r[2] - a[2] * r[1],
            a[2] * r[0] - a[0] * r[2],
            a[0] * r[1] - a[1] * r[0],
        ];
        if cross == [0.0; 3] {
            return Err("axis and ref_direction must not be parallel");
        }
        Ok(Some((a, r)))
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthoredGeometryReference {
    pub r#ref: String,
}

pub type BoundingBoxReference = AuthoredGeometryReference;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectiveAssociationData {
    pub id: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub intent: Option<String>,
    pub related_ids: Vec<String>,
    pub objective_ref: ObjectiveReference,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectiveReference {
    pub r#ref: String,
}

/// Link an existing classification resource to explicit native products or product types.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClassificationAssociationData {
    pub id: Option<String>,
    pub reference_ref: ClassificationReference,
    pub object_ids: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClassificationReference {
    pub r#ref: String,
}

/// Link an existing authored IfcApproval to explicitly selected assets.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovalAssociationData {
    pub id: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub approval_ref: ApprovalReference,
    pub object_ids: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovalReference {
    pub r#ref: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OccurrenceKind {
    Part,
    Instance,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OccurrenceSelector {
    pub kind: OccurrenceKind,
    pub name: String,
    /// When supplied, restrict candidates to the same exact normalized group.
    pub group: Option<String>,
    /// Zero-based index among the filtered results in native placed-node order.
    pub ordinal: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Occurrence<'a> {
    pub kind: OccurrenceKind,
    pub name: &'a str,
    pub group: Option<&'a str>,
}

/// Ordered IFC grid axes. W is absent unless the source supplies it.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GridAxesData {
    pub u: Vec<GridAxisData>,
    pub v: Vec<GridAxisData>,
    pub w: Option<Vec<GridAxisData>>,
}

/// One grid axis curve in the grid's local XY plane, in scene length units.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GridAxisData {
    pub axis_tag: Option<String>,
    pub same_sense: bool,
    #[serde(deserialize_with = "grid_axis_points")]
    pub points: Vec<[f64; 2]>,
}

fn grid_axis_points<'de, D>(deserializer: D) -> Result<Vec<[f64; 2]>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Vec::<Vec<f64>>::deserialize(deserializer)
        .map_err(|why| <D::Error as serde::de::Error>::custom(format_args!("grid_axes.points: {why}")))?
        .into_iter()
        .enumerate()
        .map(|(index, point)| {
            point.try_into().map_err(|point: Vec<f64>| {
                <D::Error as serde::de::Error>::custom(format_args!(
                    "grid_axes.points[{index}]: expected exactly two coordinates, found {}",
                    point.len()
                ))
            })
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RelationshipKind {
    Aggregates,
    Nests,
    Contains,
    References,
    Groups,
    #[serde(rename = "groups_by_factor")]
    GroupsByFactor,
    #[serde(rename = "adheres_to")]
    AdheresTo,
    #[serde(rename = "assigns_systems_to_port")]
    AssignsSystemsToPort,
    #[serde(rename = "assigns_to_product")]
    AssignsToProduct,
    #[serde(rename = "assigns_history_to_equipment")]
    AssignsHistoryToEquipment,
    #[serde(rename = "assigns_history_to_spaces")]
    AssignsHistoryToSpaces,
    #[serde(rename = "positions_products_by_grid")]
    PositionsProductsByGrid,
    #[serde(rename = "assigns_products_to_task")]
    AssignsProductsToTask,
    #[serde(rename = "connects_structural_member_to_point")]
    ConnectsStructuralMemberToPoint,
    #[serde(rename = "connects_structural_member_to_curve")]
    ConnectsStructuralMemberToCurve,
}

impl RelationshipKind {
    pub(crate) fn performance_history_target_class(self) -> Option<&'static str> {
        match self {
            Self::AssignsHistoryToEquipment => Some("IfcDistributionElement"),
            Self::AssignsHistoryToSpaces => Some("IfcSpace"),
            _ => None,
        }
    }

    pub(crate) fn structural_connection_class(self) -> Option<&'static str> {
        match self {
            Self::ConnectsStructuralMemberToPoint => Some("IfcStructuralPointConnection"),
            Self::ConnectsStructuralMemberToCurve => Some("IfcStructuralCurveConnection"),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationshipData {
    pub kind: RelationshipKind,
    pub id: Option<String>,
    pub relating_id: String,
    pub related_ids: Vec<String>,
    /// Optional IfcRoot.Name for authored spatial containment or reference.
    pub name: Option<String>,
    /// Optional IfcRoot.Description for authored spatial containment or reference.
    pub description: Option<String>,
    #[serde(default, deserialize_with = "group_factor")]
    pub factor: Option<GroupFactor>,
    /// Optional authored IfcRelAssignsToProcess.Name for a task assignment.
    pub operation: Option<String>,
    /// Existing authored IfcMeasureWithUnit for that task assignment only.
    pub quantity_in_process_ref: Option<PropertyReference>,
    /// Existing authored IfcBoundaryNodeCondition for this point link only.
    pub applied_condition_ref: Option<PropertyReference>,
    /// Exact authored IfcLengthMeasure for a curve connection only.
    #[serde(default, deserialize_with = "supported_length")]
    pub supported_length: Option<SupportedLength>,
    /// Optional authored condition frame relative to the relating member.
    pub condition_coordinate_system_ref: Option<PropertyReference>,
}

/// A JSON number serialized as an exact IFC REAL without a binary float.
#[derive(Clone, Debug)]
pub struct GroupFactor(String);

impl GroupFactor {
    pub(crate) fn step(&self) -> &str {
        &self.0
    }
}

fn group_factor<'de, D>(deserializer: D) -> Result<Option<GroupFactor>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Box::<serde_json::value::RawValue>::deserialize(deserializer)?;
    exact_relationship_real(raw.get(), "factor").map(|step| Some(GroupFactor(step)))
}

/// An authored length in the IFC project's length unit.
#[derive(Clone, Debug)]
pub struct SupportedLength(String);

impl SupportedLength {
    pub(crate) fn step(&self) -> &str {
        &self.0
    }
}

fn supported_length<'de, D>(deserializer: D) -> Result<Option<SupportedLength>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Option::<Box<serde_json::value::RawValue>>::deserialize(deserializer)?;
    raw.map(|value| exact_relationship_real(value.get(), "supported_length").map(SupportedLength))
        .transpose()
}

fn exact_relationship_real<E: serde::de::Error>(raw: &str, field: &str) -> Result<String, E> {
    let literal = raw.trim();
    if !matches!(literal.as_bytes().first().copied(), Some(b'-' | b'0'..=b'9')) {
        return Err(E::custom(format!("{field} must be a finite JSON number")));
    }
    // Keep authored decimal digits without conversion to binary64.
    Ok(crate::schema_values::real_token(literal))
}

/// An authored solid addition to an existing element, not a geometry operation.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectionData {
    pub id: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub host_id: String,
    pub projection_id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpeningData {
    /// The GlobalId of the authored IfcOpeningElement or IfcVoidingFeature in objects.
    pub id: String,
    pub host_id: String,
    pub mode: OpeningMode,
    #[serde(default, deserialize_with = "technical_id")]
    pub voids_id: String,
    /// Optional authored IfcRelVoidsElement.Name, not the occurrence name.
    pub voids_name: Option<String>,
    /// Optional authored IfcRelVoidsElement.Description, not the occurrence description.
    pub voids_description: Option<String>,
    pub filling: Option<FillingData>,
    /// Additional authored filling occurrences for this opening.
    pub fillings: Option<Vec<FillingData>>,
}

impl OpeningData {
    pub(crate) fn authored_fillings(&self) -> impl Iterator<Item = &FillingData> {
        self.filling.iter().chain(self.fillings.iter().flatten())
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FillingData {
    /// The GlobalId of the IfcElement occurrence in objects.
    pub id: String,
    #[serde(default, deserialize_with = "technical_id")]
    pub fills_id: String,
    /// Optional IFC relationship label, not the filling occurrence name.
    pub name: Option<String>,
    /// Optional IFC relationship description, not the filling occurrence description.
    pub description: Option<String>,
}

/// Authored type-object assignment. No geometry, catalog or IFC defaults implied.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TypeData {
    #[serde(default, deserialize_with = "technical_id")]
    pub id: String,
    #[serde(default, deserialize_with = "technical_id")]
    pub relationship_id: String,
    pub ifc_class: String,
    pub name: String,
    /// Optional catalog or family label, distinct from each occurrence's Tag.
    pub tag: Option<String>,
    pub predefined_type: Option<String>,
    pub element_type: Option<String>,
    #[serde(default)]
    pub occurrence_ids: Vec<String>,
    /// An assigned existing occurrence whose native Body mapping is shared by this type.
    pub body_map_from_occurrence: Option<String>,
    /// Exact authored aspects to attach to this native WindowType's existing Body map.
    pub body_map_shape_aspects: Option<Vec<AuthoredGeometryReference>>,
    pub operation_type: Option<String>,
    pub user_defined_operation_type: Option<String>,
    pub parameter_takes_precedence: Option<bool>,
    pub long_name: Option<String>,
    pub door_lining: Option<DoorLiningProperties>,
    #[serde(default)]
    pub attributes: BTreeMap<String, serde_json::Value>,
}

/// Classification and reference identifiers are external codes, not GlobalIds.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClassificationData {
    #[serde(default, deserialize_with = "technical_id")]
    pub relationship_id: String,
    pub system: String,
    pub identification: String,
    pub source: Option<String>,
    pub edition: Option<String>,
    pub name: Option<String>,
    pub location: Option<String>,
    pub object_ids: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuantitySetData {
    #[serde(default, deserialize_with = "technical_id")]
    pub id: String,
    #[serde(default, deserialize_with = "technical_id")]
    pub relationship_id: String,
    pub name: String,
    /// Literal IFC MethodOfMeasurement label.
    pub method_of_measurement: Option<String>,
    pub object_ids: Vec<String>,
    #[serde(default)]
    pub quantities: Vec<QuantityData>,
    #[serde(default)]
    pub complex_quantities: Vec<ComplexQuantityData>,
}

/// One authored IFC grouping of existing simple quantity kinds.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComplexQuantityData {
    pub name: String,
    pub description: Option<String>,
    pub discrimination: String,
    pub quality: Option<String>,
    pub usage: Option<String>,
    pub quantities: Vec<QuantityData>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuantityKind {
    Length,
    Area,
    Volume,
    Count,
    Weight,
    Time,
    Number,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuantityData {
    pub name: String,
    pub kind: QuantityKind,
    pub value: f64,
    pub unit: Option<String>,
    /// Literal IFC Formula label; value remains the authored measurement.
    pub formula: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeoreferencingData {
    pub projected_crs: ProjectedCrsData,
    pub map_conversion: MapConversionData,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectedCrsData {
    pub name: String,
    pub description: Option<String>,
    pub geodetic_datum: Option<String>,
    pub vertical_datum: Option<String>,
    pub map_projection: Option<String>,
    pub map_zone: Option<String>,
    pub map_unit: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MapConversionData {
    pub eastings: f64,
    pub northings: f64,
    pub orthogonal_height: f64,
    pub x_axis_abscissa: Option<f64>,
    pub x_axis_ordinate: Option<f64>,
    pub scale: Option<f64>,
    /// Explicit source-axis factors, separate from the uniform length scale.
    #[serde(default, deserialize_with = "map_axis_factors")]
    pub axis_factors: Option<[f64; 3]>,
}

fn map_axis_factors<'de, D>(deserializer: D) -> Result<Option<[f64; 3]>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<[f64; 3]>::deserialize(deserializer).map_err(|why| {
        serde::de::Error::custom(format_args!(
            "georeferencing.map_conversion.axis_factors: provide exactly three numbers in X, Y, Z order, or null: {why}"
        ))
    })
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SystemData {
    #[serde(default, deserialize_with = "technical_id")]
    pub id: String,
    #[serde(default, deserialize_with = "optional_legacy_name")]
    pub name: String,
    pub long_name: Option<String>,
    pub predefined_type: Option<String>,
    pub object_type: Option<String>,
    #[serde(default, deserialize_with = "technical_id")]
    pub assignment_id: String,
    #[serde(default)]
    pub member_ids: Vec<String>,
    #[serde(default)]
    pub services: Vec<SystemServiceData>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SystemServiceData {
    #[serde(default, deserialize_with = "technical_id")]
    pub relationship_id: String,
    pub spatial_id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortConnectionData {
    #[serde(default, deserialize_with = "technical_id")]
    pub id: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub relating_port_id: String,
    pub related_port_id: String,
    pub realizing_element_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WholeMaterialAssignment {
    pub element_id: String,
    pub material_key: String,
    pub association_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WholeLayerAssignment {
    pub element_id: Option<String>,
    pub type_id: Option<String>,
    pub from_type_id: Option<String>,
    pub association_id: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub axis: Option<LayerAxis>,
    pub sense: Option<LayerSense>,
    pub offset: Option<f64>,
    pub wall_axis: Option<[f64; 2]>,
    pub reference_extent: Option<f64>,
    #[serde(default)]
    pub layers: Vec<WholeLayer>,
}

#[derive(Clone, Copy)]
pub(crate) enum LayerAssignmentTarget<'a> {
    Occurrence(&'a str),
    ElementType(&'a str),
}

impl WholeLayerAssignment {
    pub(crate) fn target(&self) -> Option<LayerAssignmentTarget<'_>> {
        match (self.element_id.as_deref(), self.type_id.as_deref()) {
            (Some(id), None) => Some(LayerAssignmentTarget::Occurrence(id)),
            (None, Some(id)) => Some(LayerAssignmentTarget::ElementType(id)),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WholeLayer {
    pub material_key: Option<String>,
    pub thickness: f64,
    pub kind: Option<LayerKind>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub category: Option<String>,
    pub priority: Option<i64>,
    pub offsets: Option<WholeLayerOffsets>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WholeLayerOffsets {
    pub direction: LayerAxis,
    pub values: [f64; 2],
}

pub(crate) const CURTAIN_WALL_COMMON_PSET: &str = "Pset_CurtainWallCommon";

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WholeElementThermal {
    pub element_id: String,
    pub common: Option<WholeCommonThermal>,
    pub glazing: Option<WholeGlazing>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WholeCommonThermal {
    pub pset_id: Option<String>,
    pub relationship_id: Option<String>,
    pub u_value_w_m2_k: f64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WholeGlazing {
    pub pset_id: Option<String>,
    pub relationship_id: Option<String>,
    pub shgc: Option<f64>,
    pub visible_light_transmittance: Option<f64>,
    pub solar_transmittance: Option<f64>,
}

/// Read one optional versioned annotation block without rewriting the script.
///
/// Markers must be standalone Sculta comments. A template marker appearing
/// inside a Sculta string, or later in another comment, is not a directive.
pub fn parse_model_data(source: &str) -> Result<ModelData, ModelDataError> {
    let mut quote = None;
    let mut begin_line = None;
    let mut completed = false;
    let mut payload = String::new();
    for (index, line) in source.lines().enumerate() {
        let line_number = index + 1;
        let trimmed = line.trim_start_matches([' ', '\t', '\r']);
        let directive = trimmed.trim_end_matches([' ', '\t', '\r']);

        if quote.is_none() && directive.starts_with(DIRECTIVE_PREFIX) {
            if directive == ANNOTATION_BEGIN {
                if begin_line.is_some() {
                    return Err(ModelDataError::at(
                        line_number,
                        "only one annotation block is allowed",
                    ));
                }
                begin_line = Some(line_number);
            } else if directive == ANNOTATION_END {
                if begin_line.is_none() || completed {
                    return Err(ModelDataError::at(
                        line_number,
                        "unexpected annotation end marker",
                    ));
                }
                completed = true;
            } else {
                return Err(ModelDataError::at(
                    line_number,
                    format!("unknown IFC annotation directive '{directive}'; expected '{ANNOTATION_BEGIN}' or '{ANNOTATION_END}'"),
                ));
            }
            continue;
        }

        if begin_line.is_some() && !completed {
            let Some(json_line) = trimmed.strip_prefix('#') else {
                return Err(ModelDataError::at(
                    line_number,
                    "every annotation JSON line must start with '#'",
                ));
            };
            payload.push_str(json_line);
            payload.push('\n');
            continue;
        }

        // Match Sculta-Pipe's string and comment rules. Quoted strings may
        // cross LF and do not implement backslash escapes.
        for byte in line.bytes() {
            if let Some(delimiter) = quote {
                if byte == delimiter {
                    quote = None;
                }
            } else {
                match byte {
                    b'"' | b'\'' => quote = Some(byte),
                    b'#' => break,
                    _ => {}
                }
            }
        }
    }

    let Some(begin_line) = begin_line else {
        return Ok(ModelData::default());
    };
    if !completed {
        return Err(ModelDataError::at(
            begin_line,
            format!("missing '{ANNOTATION_END}'"),
        ));
    }
    let mut data = decode_model_data(&payload).map_err(|error| {
        ModelDataError::at(
            begin_line + error.line().max(1),
            format!("invalid annotation JSON: {error}"),
        )
    })?;
    verify_attached_profile_decimals(&payload, &mut data).map_err(|mut error| {
        error.line = Some(begin_line);
        error
    })?;
    verify_attached_curve_decimals(&payload, &data).map_err(|mut error| {
        error.line = Some(begin_line);
        error
    })?;
    verify_new_nominal_decimals(&payload, &mut data).map_err(|mut error| {
        error.line = Some(begin_line);
        error
    })?;
    verify_curtain_wall_thermal_decimals(&payload, &data).map_err(|mut error| {
        error.line = Some(begin_line);
        error
    })?;
    verify_named_material_ratio_decimals(&payload, &mut data).map_err(|mut error| {
        error.line = Some(begin_line);
        error
    })?;
    data.validate().map_err(|mut error| {
        error.line = Some(begin_line);
        error
    })?;
    Ok(data)
}

/// Check the exact decimal written by the existing f64 U-value writer before
/// the new curtain-wall route publishes the value. Other occurrences keep
/// their existing authoring behavior.
fn verify_curtain_wall_thermal_decimals(payload: &str, data: &ModelData) -> Result<(), ModelDataError> {
    use serde_json::value::RawValue;

    let targets = data.objects.iter()
        .filter(|o| o.ifc_class.as_deref() == Some("IfcCurtainWall"))
        .filter_map(|o| o.id.as_deref()).collect::<BTreeSet<_>>();
    if !data.element_thermal.iter().any(|r| r.common.is_some() && targets.contains(r.element_id.as_str())) {
        return Ok(());
    }

    #[derive(Deserialize)]
    struct Payload<'a> {
        #[serde(borrow)]
        element_thermal: Vec<Row<'a>>,
    }
    #[derive(Deserialize)]
    struct Row<'a> {
        #[serde(borrow)]
        common: Option<Common<'a>>,
    }
    #[derive(Deserialize)]
    struct Common<'a> {
        #[serde(borrow)]
        u_value_w_m2_k: &'a RawValue,
    }
    let raw: Payload<'_> = serde_json::from_str(payload)
        .map_err(|e| ModelDataError::new(format!("element_thermal: cannot read authored decimal: {e}")))?;
    for (i, (row, raw)) in data.element_thermal.iter().zip(raw.element_thermal).enumerate() {
        if let (Some(common), Some(raw)) = (row.common.as_ref(), raw.common) {
            if targets.contains(row.element_id.as_str()) {
                let authored = canonical_decimal(raw.u_value_w_m2_k.get());
                if authored.is_none() || authored != canonical_decimal(&common.u_value_w_m2_k.to_string()) {
                    return err(format!("element_thermal[{i}].common.u_value_w_m2_k: authored decimal cannot be written without changing its value"));
                }
            }
        }
    }
    Ok(())
}

/// Compare a source number with the decimal token emitted by the raw IFC
/// codec. Exponent spelling and redundant zeros do not change the measure.
pub(crate) fn canonical_decimal(token: &str) -> Option<(bool, String, i64)> {
    let (mantissa, exponent) = match token.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, Some(exponent)),
        None => (token, None),
    };
    let (negative, mantissa) = mantissa
        .strip_prefix('-')
        .map_or((false, mantissa), |digits| (true, digits));
    let (before, after) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{before}{after}");
    let significant = digits.trim_start_matches('0');
    if significant.is_empty() {
        return Some((false, "0".into(), 0));
    }
    let trimmed = significant.trim_end_matches('0');
    let exponent = exponent.map_or(Some(0i64), |value| value.parse::<i64>().ok())?;
    let adjustment = i64::try_from(significant.len() - trimmed.len())
        .ok()?
        .checked_sub(i64::try_from(after.len()).ok()?)?;
    Some((
        negative,
        trimmed.to_owned(),
        exponent.checked_add(adjustment)?,
    ))
}

/// A finite decimal for an exact native material measure.
/// Integer values retain their full JSON integer range when written as IFC REAL.
#[derive(Clone, Debug, Deserialize)]
#[serde(transparent)]
pub struct ExactMaterialReal(serde_json::Number);

/// Existing public type name for exact native mechanical property values.
pub type ExactMechanicalReal = ExactMaterialReal;

impl From<serde_json::Number> for ExactMaterialReal {
    fn from(value: serde_json::Number) -> Self {
        Self(value)
    }
}

impl PartialEq for ExactMaterialReal {
    fn eq(&self, other: &Self) -> bool {
        self.to_step() == other.to_step()
    }
}

impl ExactMaterialReal {
    pub(crate) fn as_f64(&self) -> Option<f64> {
        self.0.as_f64()
    }

    pub(crate) fn is_finite(&self) -> bool {
        self.0.as_f64().is_some_and(f64::is_finite)
    }

    pub(crate) fn to_step(&self) -> String {
        if let Some(value) = self.0.as_i64() {
            format!("{value}.0")
        } else if let Some(value) = self.0.as_u64() {
            format!("{value}.0")
        } else {
            // serde_json::Number only stores finite numbers.
            crate::spf::Real(self.0.as_f64().expect("finite JSON number")).to_string()
        }
    }

    fn parse_exact(literal: &str) -> Option<Self> {
        let authored = canonical_decimal(literal)?;
        let (negative, digits, exponent) = &authored;
        let integer = || {
            let scale = 10_u64.checked_pow(u32::try_from(*exponent).ok()?)?;
            let magnitude = digits.parse::<u64>().ok()?.checked_mul(scale)?;
            if *negative {
                i64::try_from(-i128::from(magnitude))
                    .ok()
                    .map(serde_json::Number::from)
            } else {
                Some(serde_json::Number::from(magnitude))
            }
        };
        let float = || {
            literal
                .parse::<f64>()
                .ok()
                .and_then(serde_json::Number::from_f64)
        };
        integer()
            .or_else(float)
            .map(Self)
            .filter(|candidate| canonical_decimal(&candidate.to_step()).as_ref() == Some(&authored))
    }

    fn reconcile(&mut self, literal: &str) -> bool {
        let authored = canonical_decimal(literal);
        if authored.is_some() && canonical_decimal(&self.to_step()) == authored {
            true
        } else if let Some(exact) = Self::parse_exact(literal) {
            *self = exact;
            true
        } else {
            false
        }
    }
}

type ExactNominalTargets<'a> = BTreeMap<String, &'a mut ExactMaterialReal>;

fn exact_material_nominal_category(kind: &str) -> Option<&'static str> {
    match kind {
        "dynamic_viscosity"
        | "thermal_expansion_coefficient"
        | "volumetric_flow_rate"
        | "mass_flow_rate"
        | "heat_flux_density"
        | "thermal_resistance"
        | "illuminance"
        | "torque"
        | "electric_voltage"
        | "electric_current"
        | "electric_resistance"
        | "frequency"
        | "rotational_frequency"
        | "linear_velocity"
        | "sound_pressure"
        | "sound_power_level"
        | "positive_plane_angle"
        | "ph" => Some("mechanical"),
        "isothermal_moisture_capacity"
        | "vapor_permeability"
        | "moisture_diffusivity"
        | "molecular_weight" => {
            Some("material")
        }
        _ => None,
    }
}

fn collect_exact_value<'a>(
    value: &'a mut PropertyValue,
    path: String,
    targets: &mut ExactNominalTargets<'a>,
) {
    if let PropertyValue::DynamicViscosity(real)
    | PropertyValue::ThermalExpansionCoefficient(real)
    | PropertyValue::VolumetricFlowRate(real)
    | PropertyValue::MassFlowRate(real)
    | PropertyValue::HeatFluxDensity(real)
    | PropertyValue::ThermalResistance(real)
    | PropertyValue::Illuminance(real)
    | PropertyValue::Torque(real)
    | PropertyValue::ElectricVoltage(real)
    | PropertyValue::ElectricCurrent(real)
    | PropertyValue::ElectricResistance(real)
    | PropertyValue::Frequency(real)
    | PropertyValue::RotationalFrequency(real)
    | PropertyValue::LinearVelocity(real)
    | PropertyValue::SoundPressure(real)
    | PropertyValue::SoundPowerLevel(real)
    | PropertyValue::PositivePlaneAngle(real)
    | PropertyValue::Ph(real)
    | PropertyValue::IsothermalMoistureCapacity(real)
    | PropertyValue::VaporPermeability(real)
    | PropertyValue::MoistureDiffusivity(real)
    | PropertyValue::MolecularWeight(real) = value
    {
        targets.insert(path, real);
    }
}

fn collect_exact_option<'a>(
    value: &'a mut Option<PropertyValue>,
    path: String,
    targets: &mut ExactNominalTargets<'a>,
) {
    if let Some(value) = value {
        collect_exact_value(value, path, targets);
    }
}

fn collect_exact_list<'a>(
    values: &'a mut [PropertyValue],
    path: &str,
    targets: &mut ExactNominalTargets<'a>,
) {
    for (index, value) in values.iter_mut().enumerate() {
        collect_exact_value(value, format!("{path}[{index}]"), targets);
    }
}

fn collect_exact_properties<'a>(
    properties: &'a mut [PropertyData],
    path: &str,
    targets: &mut ExactNominalTargets<'a>,
) {
    for (index, property) in properties.iter_mut().enumerate() {
        let path = format!("{path}[{index}]");
        match property {
            PropertyData::Single { value, .. } => {
                collect_exact_option(value, format!("{path}.value"), targets);
            }
            PropertyData::List { values, .. } => {
                collect_exact_list(
                    values.as_deref_mut().unwrap_or_default(),
                    &format!("{path}.values"),
                    targets,
                );
            }
            PropertyData::Bounded {
                upper,
                lower,
                set_point,
                ..
            } => {
                collect_exact_option(upper, format!("{path}.upper"), targets);
                collect_exact_option(lower, format!("{path}.lower"), targets);
                collect_exact_option(set_point, format!("{path}.set_point"), targets);
            }
            PropertyData::Table {
                defining_values,
                defined_values,
                ..
            } => {
                collect_exact_list(
                    defining_values.as_deref_mut().unwrap_or_default(),
                    &format!("{path}.defining_values"),
                    targets,
                );
                collect_exact_list(
                    defined_values.as_deref_mut().unwrap_or_default(),
                    &format!("{path}.defined_values"),
                    targets,
                );
            }
            PropertyData::Enumerated {
                values,
                enumeration,
                ..
            } => {
                collect_exact_list(
                    values.as_deref_mut().unwrap_or_default(),
                    &format!("{path}.values"),
                    targets,
                );
                collect_exact_list(
                    &mut enumeration.values,
                    &format!("{path}.enumeration.values"),
                    targets,
                );
            }
            PropertyData::Complex { properties, .. } => {
                collect_exact_properties(properties, &format!("{path}.properties"), targets);
            }
            PropertyData::Reference { .. } | PropertyData::MaterialReference { .. } => {}
        }
    }
}

/// Match authored decimal tokens to the exact output. The older typed
/// modulus/ratio values and the raw IFC resource path keep their behavior.
fn verify_new_nominal_decimals(payload: &str, data: &mut ModelData) -> Result<(), ModelDataError> {
    if data.property_sets.is_empty()
        && !data.materials.iter().any(|material| {
            material
                .property_sets
                .as_ref()
                .is_some_and(|sets| !sets.is_empty())
        })
    {
        return Ok(());
    }

    // These two named positive-ratio slots have a separate exact source
    // check that can recover an equivalent decimal spelling before the
    // shared writer runs. Other positive ratios keep the older check.
    let mut scoped_positive = BTreeSet::new();
    for (mi, material) in data.materials.iter().enumerate() {
        for (si, set) in material.property_sets.iter().flatten().enumerate() {
            for (pi, property) in set.properties.iter().enumerate() {
                if is_vapor_resistance_factor(set.name.as_deref(), &property.name)
                    && matches!(property.value, Some(PropertyValue::PositiveRatio(_)))
                {
                    scoped_positive.insert(format!(
                        "materials[{mi}].property_sets[{si}].properties[{pi}].value"
                    ));
                }
            }
        }
    }

    let mut exact_targets = ExactNominalTargets::new();
    for (index, set) in data.property_sets.iter_mut().enumerate() {
        collect_exact_properties(
            &mut set.properties,
            &format!("property_sets[{index}].properties"),
            &mut exact_targets,
        );
    }
    for (material_index, material) in data.materials.iter_mut().enumerate() {
        for (set_index, set) in material.property_sets.iter_mut().flatten().enumerate() {
            for (index, property) in set.properties.iter_mut().enumerate() {
                collect_exact_option(&mut property.value, format!("materials[{material_index}].property_sets[{set_index}].properties[{index}].value"), &mut exact_targets);
            }
        }
    }

    visit_nominal_tokens(payload, &mut |kind, literal, path| {
        if kind == "positive_ratio" && scoped_positive.contains(path) {
            return Ok(());
        }
        if let Some(category) = exact_material_nominal_category(kind) {
            let target = exact_targets.remove(path).ok_or_else(|| {
                ModelDataError::new(format!("{path}: unmatched exact {category} property token"))
            })?;
            if !target.reconcile(literal) {
                return err(format!(
                    "{path}.value: authored decimal cannot be written without changing its value"
                ));
            }
        } else {
            let numeric: f64 = serde_json::from_str(literal).map_err(|error| {
                ModelDataError::new(format!("{path}: cannot read exact property token: {error}"))
            })?;
            let authored = canonical_decimal(literal);
            let encoded = canonical_decimal(&crate::spf::Real(numeric).to_string());
            if authored.is_none() || authored != encoded {
                return err(format!(
                    "{path}.value: authored decimal cannot be written without changing its value"
                ));
            }
        }
        Ok(())
    })?;
    if let Some(path) = exact_targets.keys().next() {
        return err(format!("{path}: missing exact material property token"));
    }
    Ok(())
}

/// The default JSON lexer can reject a large noncanonical spelling before the
/// typed exact check runs. On a decode failure, retry with equivalent decimal
/// tokens only in the exact material nominal, selected material ratio, or
/// explicitly linked profile forms that permit equivalent-token recovery.
/// Validate the re-read data against the original payload.
fn decode_model_data(payload: &str) -> Result<ModelData, serde_json::Error> {
    let original = match serde_json::from_str(payload) {
        Ok(data) => return Ok(data),
        Err(error) => error,
    };
    let mut changes = BTreeMap::new();
    let captured = visit_nominal_tokens(payload, &mut |kind, literal, _| {
        if exact_material_nominal_category(kind).is_some()
            && serde_json::from_str::<serde_json::Number>(literal).is_err()
        {
            if let Some(exact) = ExactMaterialReal::parse_exact(literal) {
                queue_decimal_replacement(payload, literal, &exact.0, &mut changes)?;
            }
        }
        Ok(())
    });
    let profile_capture = visit_recoverable_profile_decimals(payload, &mut |literal, signed| {
        if serde_json::from_str::<serde_json::Number>(literal).is_err() {
            if let Some(exact) = exact_profile_number(literal, signed) {
                queue_decimal_replacement(payload, literal, &exact, &mut changes)?;
            }
        }
        Ok(())
    });
    let named_ratio_capture = visit_named_material_ratio_tokens(payload, &mut |_, literal| {
        if serde_json::from_str::<serde_json::Number>(literal).is_err() {
            if let Some(number) =
                exact_named_ratio_number(literal).and_then(serde_json::Number::from_f64)
            {
                queue_decimal_replacement(payload, literal, &number, &mut changes)?;
            }
        }
        Ok(())
    });
    if captured.is_err()
        || profile_capture.is_err()
        || named_ratio_capture.is_err()
        || changes.is_empty()
    {
        return Err(original);
    }
    let mut normalized = String::new();
    let mut start = 0;
    for (begin, (end, replacement)) in changes {
        let Some(prefix) = payload.get(start..begin) else {
            return Err(original);
        };
        normalized.push_str(prefix);
        normalized.push_str(&replacement);
        start = end;
    }
    normalized.push_str(&payload[start..]);
    serde_json::from_str(&normalized).map_err(|_| original)
}

fn exact_named_ratio_number(literal: &str) -> Option<f64> {
    let authored = canonical_decimal(literal)?;
    let number = literal
        .parse::<f64>()
        .ok()
        .filter(|number| number.is_finite())?;
    (canonical_decimal(&crate::spf::Real(number).to_string()).as_ref() == Some(&authored))
        .then_some(number)
}

#[derive(Clone, Copy)]
enum NamedMaterialRatio {
    Optical,
    VaporResistance,
}

impl NamedMaterialRatio {
    fn for_member(set: Option<&str>, name: &str) -> Option<Self> {
        if is_optical_ratio_member(set, name) {
            Some(Self::Optical)
        } else if is_vapor_resistance_factor(set, name) {
            Some(Self::VaporResistance)
        } else {
            None
        }
    }

    fn authoring_tag(self) -> &'static str {
        match self {
            Self::Optical => "normalised_ratio",
            Self::VaporResistance => "positive_ratio",
        }
    }

    fn set_name(self) -> &'static str {
        match self {
            Self::Optical => "Pset_MaterialOptical",
            Self::VaporResistance => "Pset_MaterialHygroscopic",
        }
    }

    fn number(self, value: &mut PropertyValue) -> Option<&mut f64> {
        match (self, value) {
            (Self::Optical, PropertyValue::NormalisedRatio(number))
            | (Self::VaporResistance, PropertyValue::PositiveRatio(number)) => Some(number),
            _ => None,
        }
    }
}

fn verify_named_material_ratio_decimals(
    payload: &str,
    data: &mut ModelData,
) -> Result<(), ModelDataError> {
    if !data
        .materials
        .iter()
        .filter_map(|m| m.property_sets.as_ref())
        .flatten()
        .any(|set| {
            set.properties.iter().any(|p| {
                NamedMaterialRatio::for_member(set.name.as_deref(), &p.name).is_some()
                    && matches!(
                        p.value,
                        Some(PropertyValue::NormalisedRatio(_) | PropertyValue::PositiveRatio(_))
                    )
            })
        })
    {
        return Ok(());
    }
    visit_named_material_ratio_tokens(payload, &mut |[mi, si, pi], literal| {
        let matched = data
            .materials
            .get_mut(mi)
            .and_then(|material| material.property_sets.as_mut())
            .and_then(|sets| sets.get_mut(si))
            .and_then(|set| {
                let property = set.properties.get_mut(pi)?;
                NamedMaterialRatio::for_member(set.name.as_deref(), &property.name)
                    .map(|scope| (scope, property))
            })
            .ok_or_else(|| {
                ModelDataError::new("named ratio source does not match the typed property")
            })?;
        let (scope, property) = matched;
        let Some(number) = property
            .value
            .as_mut()
            .and_then(|value| scope.number(value))
        else {
            return err("named ratio source does not match the typed property");
        };
        let authored = canonical_decimal(literal);
        if authored.is_some()
            && canonical_decimal(&crate::spf::Real(*number).to_string()) == authored
        {
            return Ok(());
        }
        if let Some(exact) = exact_named_ratio_number(literal) {
            *number = exact;
            return Ok(());
        }
        err(format!("materials[{mi}].property_sets[{si}].properties[{pi}].value.value: {}.{} authored decimal cannot be written without changing its value", scope.set_name(), property.name))
    })
}

/// Read only the original numeric token of a qualified, exact named material
/// member. Generic ratios, other templates, and raw IFC stay out.
fn visit_named_material_ratio_tokens<'a>(
    payload: &'a str,
    visitor: &mut impl FnMut([usize; 3], &'a str) -> Result<(), ModelDataError>,
) -> Result<(), ModelDataError> {
    use serde_json::value::RawValue;
    #[derive(Deserialize)]
    struct RawModel<'a> {
        #[serde(default, borrow)]
        materials: Vec<RawMaterial<'a>>,
    }
    #[derive(Deserialize)]
    struct RawMaterial<'a> {
        #[serde(borrow)]
        property_sets: Option<Vec<RawGroup<'a>>>,
    }
    #[derive(Deserialize)]
    struct RawGroup<'a> {
        name: Option<String>,
        #[serde(borrow)]
        properties: Vec<&'a RawValue>,
    }
    #[derive(Deserialize)]
    struct RawProperty<'a> {
        name: String,
        #[serde(borrow)]
        value: Option<&'a RawValue>,
    }
    #[derive(Deserialize)]
    struct RawNominal<'a> {
        r#type: String,
        #[serde(borrow)]
        value: &'a RawValue,
    }
    let decode_error = |error| {
        ModelDataError::new(format!(
            "cannot read exact named material ratio tokens: {error}"
        ))
    };
    let raw: RawModel<'_> = serde_json::from_str(payload).map_err(decode_error)?;
    for (mi, material) in raw.materials.iter().enumerate() {
        for (si, set) in material.property_sets.iter().flatten().enumerate() {
            if !matches!(
                set.name.as_deref(),
                Some("Pset_MaterialOptical" | "Pset_MaterialHygroscopic")
            ) {
                continue;
            }
            for (pi, token) in set.properties.iter().enumerate() {
                let property: RawProperty<'_> =
                    serde_json::from_str(token.get()).map_err(decode_error)?;
                let Some(scope) =
                    NamedMaterialRatio::for_member(set.name.as_deref(), &property.name)
                else {
                    continue;
                };
                if let Some(value) = property.value {
                    let nominal: RawNominal<'_> =
                        serde_json::from_str(value.get()).map_err(decode_error)?;
                    if nominal.r#type == scope.authoring_tag() {
                        visitor([mi, si, pi], nominal.value.get())?;
                    }
                }
            }
        }
    }
    Ok(())
}

fn queue_decimal_replacement(
    payload: &str,
    literal: &str,
    replacement: &serde_json::Number,
    changes: &mut BTreeMap<usize, (usize, String)>,
) -> Result<(), ModelDataError> {
    let begin = (literal.as_ptr() as usize)
        .checked_sub(payload.as_ptr() as usize)
        .ok_or_else(|| ModelDataError::new("exact decimal token is outside the payload"))?;
    let end = begin
        .checked_add(literal.len())
        .ok_or_else(|| ModelDataError::new("exact decimal token span overflow"))?;
    if payload.get(begin..end) != Some(literal) {
        return err("exact decimal token has no matching source span");
    }
    changes.insert(begin, (end, replacement.to_string()));
    Ok(())
}

fn visit_nominal_tokens<'a>(
    payload: &'a str,
    visitor: &mut impl FnMut(&str, &'a str, &str) -> Result<(), ModelDataError>,
) -> Result<(), ModelDataError> {
    use serde_json::value::RawValue;
    #[derive(Deserialize)]
    struct RawModel<'a> {
        #[serde(default, borrow)]
        materials: Vec<RawMaterial<'a>>,
        #[serde(default, borrow)]
        property_sets: Vec<&'a RawValue>,
    }
    #[derive(Deserialize)]
    struct RawMaterial<'a> {
        #[serde(borrow)]
        property_sets: Option<&'a RawValue>,
    }
    fn walk<'a>(
        raw: &'a RawValue,
        path: &str,
        visitor: &mut impl FnMut(&str, &'a str, &str) -> Result<(), ModelDataError>,
    ) -> Result<(), ModelDataError> {
        let decode_err = |error| {
            ModelDataError::new(format!("{path}: cannot read exact property token: {error}"))
        };
        let source = raw.get();
        if source.starts_with('{') {
            let fields: BTreeMap<String, &RawValue> =
                serde_json::from_str(source).map_err(decode_err)?;
            let label = fields
                .get("type")
                .and_then(|kind| serde_json::from_str::<String>(kind.get()).ok());
            if let Some(label) = label.as_deref().filter(|kind| {
                matches!(*kind, "modulus_of_elasticity" | "positive_ratio")
                    || exact_material_nominal_category(kind).is_some()
            }) {
                if let Some(value) = fields.get("value") {
                    visitor(label, value.get(), path)?;
                }
            } else {
                for (field, child) in fields {
                    walk(child, &format!("{path}.{field}"), visitor)?;
                }
            }
        } else if source.starts_with('[') {
            let items: Vec<&RawValue> = serde_json::from_str(source).map_err(decode_err)?;
            for (index, child) in items.into_iter().enumerate() {
                walk(child, &format!("{path}[{index}]"), visitor)?;
            }
        }
        Ok(())
    }
    let raw: RawModel<'_> = serde_json::from_str(payload).map_err(|error| {
        ModelDataError::new(format!("cannot read exact property tokens: {error}"))
    })?;
    for (index, set) in raw.property_sets.into_iter().enumerate() {
        walk(set, &format!("property_sets[{index}]"), visitor)?;
    }
    for (index, material) in raw.materials.into_iter().enumerate() {
        if let Some(properties) = material.property_sets {
            walk(
                properties,
                &format!("materials[{index}].property_sets"),
                visitor,
            )?;
        }
    }
    Ok(())
}

fn planar_sweep_hollow_section(entity: &str) -> bool {
    matches!(entity, "IfcRectangleHollowProfileDef" | "IfcCircleHollowProfileDef")
}

fn reference_profile_decimal_fields(entity: &str) -> &'static [&'static str] {
    match entity {
        "IfcIShapeProfileDef" => &[
            "OverallWidth",
            "OverallDepth",
            "WebThickness",
            "FlangeThickness",
            "FilletRadius",
            "FlangeEdgeRadius",
            "FlangeSlope",
        ],
        "IfcCircleProfileDef" => &["Radius"],
        "IfcCircleHollowProfileDef" => &["Radius", "WallThickness"],
        "IfcEllipseProfileDef" => &["SemiAxis1", "SemiAxis2"],
        "IfcTrapeziumProfileDef" => &["BottomXDim", "TopXDim", "YDim", "TopXOffset"],
        "IfcZShapeProfileDef" => &[
            "Depth",
            "FlangeWidth",
            "WebThickness",
            "FlangeThickness",
            "FilletRadius",
            "EdgeRadius",
        ],
        "IfcRoundedRectangleProfileDef" => &["XDim", "YDim", "RoundingRadius"],
        "IfcRectangleHollowProfileDef" => &[
            "XDim",
            "YDim",
            "WallThickness",
            "InnerFilletRadius",
            "OuterFilletRadius",
        ],
        "IfcLShapeProfileDef" => &[
            "Depth",
            "Width",
            "Thickness",
            "FilletRadius",
            "EdgeRadius",
            "LegSlope",
        ],
        "IfcUShapeProfileDef" => &[
            "Depth",
            "FlangeWidth",
            "WebThickness",
            "FlangeThickness",
            "FilletRadius",
            "EdgeRadius",
            "FlangeSlope",
        ],
        "IfcTShapeProfileDef" => &[
            "Depth",
            "FlangeWidth",
            "WebThickness",
            "FlangeThickness",
            "FilletRadius",
            "FlangeEdgeRadius",
            "WebEdgeRadius",
            "WebSlope",
            "FlangeSlope",
        ],
        "IfcCShapeProfileDef" => &[
            "Depth",
            "Width",
            "WallThickness",
            "Girth",
            "InternalFilletRadius",
        ],
        "IfcAsymmetricIShapeProfileDef" => &[
            "BottomFlangeWidth",
            "OverallDepth",
            "WebThickness",
            "BottomFlangeThickness",
            "BottomFlangeFilletRadius",
            "TopFlangeWidth",
            "TopFlangeThickness",
            "TopFlangeFilletRadius",
            "BottomFlangeEdgeRadius",
            "BottomFlangeSlope",
            "TopFlangeEdgeRadius",
            "TopFlangeSlope",
        ],
        _ => &[],
    }
}

fn signed_recoverable_profile_field(entity: &str, field: &str) -> bool {
    matches!(
        (entity, field),
        ("IfcLShapeProfileDef", "LegSlope")
            | ("IfcUShapeProfileDef", "FlangeSlope")
            | ("IfcTShapeProfileDef", "WebSlope" | "FlangeSlope")
            | (
                "IfcAsymmetricIShapeProfileDef",
                "BottomFlangeSlope" | "TopFlangeSlope"
            )
            | ("IfcTrapeziumProfileDef", "TopXOffset")
    )
}

/// Recover equivalent tokens only for exact linked native profiles that
/// permit recovery. `ModelData` is not available on decode failure.
fn visit_recoverable_profile_decimals<'a>(
    payload: &'a str,
    visitor: &mut impl FnMut(&'a str, bool) -> Result<(), ModelDataError>,
) -> Result<(), ModelDataError> {
    use serde_json::value::RawValue;
    #[derive(Deserialize)]
    struct RawModel<'a> {
        #[serde(default)]
        objects: Vec<RawObject>,
        #[serde(default, borrow)]
        ifc_records: Vec<&'a RawValue>,
    }
    #[derive(Deserialize)]
    struct RawObject {
        reference_swept_solid: Option<AuthoredGeometryReference>,
    }
    #[derive(Deserialize)]
    struct RawRecord<'a> {
        key: Option<String>,
        entity: String,
        #[serde(borrow)]
        fields: BTreeMap<String, &'a RawValue>,
    }
    let decode_error = |error| {
        ModelDataError::new(format!(
            "cannot read exact attached profile tokens: {error}"
        ))
    };
    let raw: RawModel<'_> = serde_json::from_str(payload).map_err(decode_error)?;
    let attachments = raw
        .objects
        .iter()
        .filter_map(|object| object.reference_swept_solid.as_ref())
        .collect::<Vec<_>>();
    if attachments.is_empty() {
        return Ok(());
    }
    let mut records = BTreeMap::new();
    for token in raw.ifc_records {
        let record: RawRecord<'_> = serde_json::from_str(token.get()).map_err(decode_error)?;
        if let Some(key) = &record.key {
            records.insert(key.clone(), record);
        }
    }
    for attachment in attachments {
        let Some(sweep) = records.get(&attachment.r#ref).filter(|record| {
            matches!(
                record.entity.as_str(),
                "IfcExtrudedAreaSolid" | "IfcFixedReferenceSweptAreaSolid" | "IfcSurfaceCurveSweptAreaSolid"
            )
        }) else {
            continue;
        };
        let Some(profile_ref) = sweep
            .fields
            .get("SweptArea")
            .and_then(|value| serde_json::from_str::<AuthoredGeometryReference>(value.get()).ok())
        else {
            continue;
        };
        let Some(profile) = records.get(&profile_ref.r#ref).filter(|record| {
            if matches!(sweep.entity.as_str(), "IfcFixedReferenceSweptAreaSolid" | "IfcSurfaceCurveSweptAreaSolid") {
                return planar_sweep_hollow_section(&record.entity);
            }
            matches!(
                record.entity.as_str(),
                "IfcRoundedRectangleProfileDef"
                    | "IfcRectangleHollowProfileDef"
                    | "IfcLShapeProfileDef"
                    | "IfcUShapeProfileDef"
                    | "IfcTShapeProfileDef"
                    | "IfcCShapeProfileDef"
                    | "IfcAsymmetricIShapeProfileDef"
                    | "IfcEllipseProfileDef"
                    | "IfcTrapeziumProfileDef"
                    | "IfcZShapeProfileDef"
            )
        }) else {
            continue;
        };
        for field in reference_profile_decimal_fields(&profile.entity) {
            if let Some(value) = profile.fields.get(*field) {
                let signed = signed_recoverable_profile_field(&profile.entity, field);
                visitor(value.get(), signed)?;
            }
        }
    }
    Ok(())
}

fn exact_profile_number(token: &str, signed: bool) -> Option<serde_json::Number> {
    let authored = canonical_decimal(token)?;
    let (negative, digits, exponent) = &authored;
    // A JSON exponent/dot spelling can pass through an f64 even when the
    // exact quantity can be emitted as an integer followed by a decimal point.
    let integer = || {
        let scale = 10_u64.checked_pow(u32::try_from(*exponent).ok()?)?;
        let magnitude = digits.parse::<u64>().ok()?.checked_mul(scale)?;
        if *negative {
            if !signed {
                return None;
            }
            i64::try_from(-i128::from(magnitude))
                .ok()
                .map(serde_json::Number::from)
        } else {
            Some(serde_json::Number::from(magnitude))
        }
    };
    let float = || {
        token
            .parse::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
    };
    integer()
        .or_else(float)
        .filter(|value| canonical_decimal(&value.to_string()).as_ref() == Some(&authored))
}

/// Check the source token before a parsed JSON number can silently change
/// an authored measure. Unrelated raw graph inputs keep the prior path.
fn verify_attached_profile_decimals(
    payload: &str,
    data: &mut ModelData,
) -> Result<(), ModelDataError> {
    let profiles = data.precise_reference_profile_indices();
    if profiles.is_empty() {
        return Ok(());
    }
    #[derive(Deserialize)]
    struct RawModel<'a> {
        #[serde(borrow)]
        ifc_records: Vec<&'a serde_json::value::RawValue>,
    }
    #[derive(Deserialize)]
    struct RawRecord<'a> {
        #[serde(borrow)]
        fields: BTreeMap<String, &'a serde_json::value::RawValue>,
    }
    let raw: RawModel<'_> = serde_json::from_str(payload).map_err(|error| {
        ModelDataError::new(format!("cannot read exact IFC record tokens: {error}"))
    })?;
    for index in profiles {
        let token = raw.ifc_records.get(index).ok_or_else(|| {
            ModelDataError::new(format!("ifc_records[{index}]: missing source token"))
        })?;
        let source: RawRecord<'_> = serde_json::from_str(token.get()).map_err(|error| {
            ModelDataError::new(format!(
                "ifc_records[{index}]: cannot read exact measure: {error}"
            ))
        })?;
        let record = &mut data.ifc_records[index];
        let allow_exact_reparse = matches!(
            record.entity.as_str(),
            "IfcCircleProfileDef"
                | "IfcCircleHollowProfileDef"
                | "IfcRoundedRectangleProfileDef"
                | "IfcRectangleHollowProfileDef"
                | "IfcLShapeProfileDef"
                | "IfcUShapeProfileDef"
                | "IfcTShapeProfileDef"
                | "IfcCShapeProfileDef"
                | "IfcAsymmetricIShapeProfileDef"
                | "IfcEllipseProfileDef"
                | "IfcTrapeziumProfileDef"
                | "IfcZShapeProfileDef"
        );
        for &field in reference_profile_decimal_fields(&record.entity) {
            let signed = signed_recoverable_profile_field(&record.entity, field);
            let Some(serde_json::Value::Number(number)) = record.fields.get_mut(field) else {
                continue;
            };
            let literal = source.fields.get(field).map(|value| value.get());
            let authored = literal.and_then(canonical_decimal);
            let encoded = canonical_decimal(&number.to_string());
            if authored.is_none() || authored != encoded {
                // Equivalent spellings may follow different JSON parser
                // paths. Accept a different parse only if the value written
                // to IFC equals the original decimal exactly.
                if allow_exact_reparse {
                    if let Some(exact) =
                        literal.and_then(|literal| exact_profile_number(literal, signed))
                    {
                        *number = exact;
                        continue;
                    }
                }
                return err(format!(
                    "ifc_records[{index}].fields.{field}: authored decimal cannot be written without changing its value"
                ));
            }
        }
    }
    Ok(())
}

/// Reject lost digits in scoped attached solids, polygons and annotation resources.
/// The generic graph writer still owns serialization; raw-only records keep
/// their prior handling. The scene's authored curves are never rebuilt.
fn verify_attached_curve_decimals(payload: &str, data: &ModelData) -> Result<(), ModelDataError> {
    use serde_json::{value::RawValue, Value};

    fn check_token(raw: &RawValue, value: &Value, path: &str) -> Result<(), ModelDataError> {
        if let Some(number) = value.as_number() {
            let authored = canonical_decimal(raw.get());
            if authored.is_none() || authored != canonical_decimal(&number.to_string()) {
                return err(format!(
                    "{path}: authored decimal cannot be written without changing its value"
                ));
            }
        } else if let Some(values) = value.as_array() {
            let tokens: Vec<&RawValue> = serde_json::from_str(raw.get()).map_err(|error| {
                ModelDataError::new(format!(
                    "{path}: cannot read exact coordinate tokens: {error}"
                ))
            })?;
            if values.len() != tokens.len() {
                return err(format!("{path}: coordinate token count changed"));
            }
            for (i, (value, token)) in values.iter().zip(tokens).enumerate() {
                check_token(token, value, &format!("{path}[{i}]"))?;
            }
        } else if value.get("as").and_then(Value::as_str) == Some("IfcParameterValue") {
            if let Some(numeric) = value.get("value") {
                let tokens: BTreeMap<String, &RawValue> =
                    serde_json::from_str(raw.get()).map_err(|error| {
                        ModelDataError::new(format!(
                            "{path}: cannot read exact parameter token: {error}"
                        ))
                    })?;
                if let Some(token) = tokens.get("value") {
                    check_token(token, numeric, &format!("{path}.value"))?;
                }
            }
        }
        Ok(())
    }

    let footprint_attachments = data
        .objects
        .iter()
        .filter_map(|obj| obj.footprint_polyline.as_ref());
    let disk_attachments = data
        .objects
        .iter()
        .filter_map(|obj| obj.reference_swept_disk_solid.as_ref());
    let solid_attachments = data
        .objects
        .iter()
        .filter_map(|obj| obj.reference_swept_solid.as_ref());
    let fill_attachments = data
        .objects
        .iter()
        .filter_map(|obj| obj.annotation_fill_area_ref.as_ref());
    let text_attachments = data
        .objects
        .iter()
        .filter_map(|obj| obj.annotation_text_ref.as_ref());
    let plane_attachments = data
        .space_boundaries
        .iter()
        .filter(|boundary| {
            matches!(
                boundary.level,
                Some(crate::SpaceBoundaryLevel::First | crate::SpaceBoundaryLevel::Second)
            ) && boundary.polygon.is_none()
                && boundary.normal.is_none()
                && boundary.surface_on_related_element.is_none()
        })
        .filter_map(|boundary| {
            boundary
                .connection_geometry_ref
                .as_ref()
                .zip(boundary.level)
        });
    if footprint_attachments.clone().next().is_none()
        && disk_attachments.clone().next().is_none()
        && solid_attachments.clone().next().is_none()
        && fill_attachments.clone().next().is_none()
        && text_attachments.clone().next().is_none()
        && plane_attachments.clone().next().is_none()
    {
        return Ok(());
    }
    let by_key = data
        .ifc_records
        .iter()
        .enumerate()
        .filter_map(|(i, record)| record.key.as_deref().map(|key| (key, (i, record))))
        .collect::<BTreeMap<_, _>>();
    let resolve = |at: &Value, entity: &str| {
        at.get("ref")
            .and_then(Value::as_str)
            .and_then(|key| by_key.get(key).copied())
            .filter(|(_, row)| row.entity == entity)
    };
    let mut fields = BTreeSet::new();
    for attachment in footprint_attachments {
        let Some((_, curve)) = by_key.get(attachment.r#ref.as_str()).copied() else {
            continue;
        };
        if curve.entity == "IfcIndexedPolyCurve"
            && curve.fields.get("Segments").is_none_or(|value| {
                value.is_null()
                    || value.as_array().is_some_and(|segments| {
                        !segments.is_empty()
                            && segments.iter().all(|step| {
                                matches!(
                                    step.get("as").and_then(Value::as_str),
                                    Some("IfcLineIndex" | "IfcArcIndex")
                                )
                            })
                    })
            })
        {
            if let Some((index, _)) = curve
                .fields
                .get("Points")
                .and_then(|value| resolve(value, "IfcCartesianPointList2D"))
            {
                fields.insert((index, "CoordList"));
            }
        }
    }
    for attachment in disk_attachments {
        let Some((i, disk)) = by_key.get(attachment.r#ref.as_str()).copied() else {
            continue; // PreparedRecords reports malformed references.
        };
        let point_count = match disk.entity.as_str() {
            "IfcSweptDiskSolid" => Some(2),
            "IfcSweptDiskSolidPolygonal" => None,
            _ => continue, // PreparedRecords reports unsupported attachment classes.
        };
        fields.extend([(i, "Radius"), (i, "InnerRadius")]);
        let Some(directrix) = disk.fields.get("Directrix") else {
            continue;
        };
        if let Some((_, polyline)) = resolve(directrix, "IfcPolyline") {
            if disk.entity == "IfcSweptDiskSolidPolygonal" {
                fields.insert((i, "FilletRadius"));
            }
            if let Some(points) = polyline.fields.get("Points").and_then(Value::as_array) {
                for reference in points.iter().take(point_count.unwrap_or(points.len())) {
                    if let Some((j, _)) = resolve(reference, "IfcCartesianPoint") {
                        fields.insert((j, "Coordinates"));
                    }
                }
            }
        } else if let Some((_, curve)) = resolve(directrix, "IfcIndexedPolyCurve") {
            if let Some((j, _)) = curve
                .fields
                .get("Points")
                .and_then(|value| resolve(value, "IfcCartesianPointList3D"))
            {
                fields.insert((j, "CoordList"));
                if disk.entity == "IfcSweptDiskSolidPolygonal"
                    && curve.fields.get("Segments").is_none_or(Value::is_null)
                {
                    fields.insert((i, "FilletRadius"));
                }
            }
        } else if disk.entity == "IfcSweptDiskSolid" {
            if let Some((j, curve)) = resolve(directrix, "IfcTrimmedCurve") {
                if let Some((_, line)) = curve
                    .fields
                    .get("BasisCurve")
                    .and_then(|value| resolve(value, "IfcLine"))
                {
                    fields.extend([(j, "Trim1"), (j, "Trim2")]);
                    if let Some((point, _)) = line
                        .fields
                        .get("Pnt")
                        .and_then(|value| resolve(value, "IfcCartesianPoint"))
                    {
                        fields.insert((point, "Coordinates"));
                    }
                    if let Some((vector_index, vector)) = line
                        .fields
                        .get("Dir")
                        .and_then(|value| resolve(value, "IfcVector"))
                    {
                        fields.insert((vector_index, "Magnitude"));
                        if let Some((direction, _)) = vector
                            .fields
                            .get("Orientation")
                            .and_then(|value| resolve(value, "IfcDirection"))
                        {
                            fields.insert((direction, "DirectionRatios"));
                        }
                    }
                }
            }
        }
    }
    for attachment in solid_attachments {
        let Some((solid_index, solid)) = by_key.get(attachment.r#ref.as_str()).copied() else {
            continue;
        };
        let surface_section = (solid.entity == "IfcSurfaceCurveSweptAreaSolid")
            .then(|| solid.fields.get("SweptArea"))
            .flatten()
            .and_then(|value| {
                resolve(value, "IfcRectangleHollowProfileDef")
                    .or_else(|| resolve(value, "IfcCircleHollowProfileDef"))
            });
        if matches!(solid.entity.as_str(), "IfcFixedReferenceSweptAreaSolid" | "IfcRevolvedAreaSolid")
            || surface_section.is_some()
        {
            if solid.entity == "IfcRevolvedAreaSolid" {
                fields.insert((solid_index, "Angle"));
                if let Some((_, axis)) = solid.fields.get("Axis")
                    .and_then(|value| resolve(value, "IfcAxis1Placement"))
                {
                    if let Some((j, _)) = axis.fields.get("Location")
                        .and_then(|value| resolve(value, "IfcCartesianPoint"))
                    {
                        fields.insert((j, "Coordinates"));
                    }
                    if let Some((j, _)) = axis.fields.get("Axis")
                        .and_then(|value| resolve(value, "IfcDirection"))
                    {
                        fields.insert((j, "DirectionRatios"));
                    }
                }
            } else {
                if let Some((j, _)) = solid.fields.get("FixedReference")
                    .and_then(|value| resolve(value, "IfcDirection"))
                {
                    fields.insert((j, "DirectionRatios"));
                }
                if let Some((j, _)) = solid.fields.get("Directrix")
                    .and_then(|value| resolve(value, "IfcIndexedPolyCurve"))
                    .and_then(|(_, curve)| curve.fields.get("Points"))
                    .and_then(|value| resolve(value, "IfcCartesianPointList3D"))
                {
                    fields.insert((j, "CoordList"));
                }
            }
            let rectangle = solid.fields.get("SweptArea")
                .and_then(|value| resolve(value, "IfcRectangleProfileDef"));
            if let Some((j, _)) = rectangle {
                fields.extend([(j, "XDim"), (j, "YDim")]);
            }
            let placed_profile = rectangle.or_else(|| {
                solid
                    .fields
                    .get("SweptArea")
                    .and_then(|value| resolve(value, "IfcCircleHollowProfileDef"))
            }).or(surface_section);
            let plane = surface_section
                .and_then(|_| solid.fields.get("ReferenceSurface"))
                .and_then(|value| resolve(value, "IfcPlane"))
                .map(|(_, record)| record);
            for (record, kind) in [
                (Some(solid), "IfcAxis2Placement3D"),
                (plane, "IfcAxis2Placement3D"),
                (
                    placed_profile.map(|(_, profile)| profile),
                    "IfcAxis2Placement2D",
                ),
            ] {
                let Some((_, position)) = record.and_then(|record| record.fields.get("Position"))
                    .and_then(|value| resolve(value, kind))
                else {
                    continue;
                };
                if let Some((j, _)) = position.fields.get("Location")
                    .and_then(|value| resolve(value, "IfcCartesianPoint"))
                {
                    fields.insert((j, "Coordinates"));
                }
                for name in ["Axis", "RefDirection"] {
                    if let Some((j, _)) = position.fields.get(name)
                        .and_then(|value| resolve(value, "IfcDirection"))
                    {
                        fields.insert((j, "DirectionRatios"));
                    }
                }
            }
            continue;
        }
        if solid.entity != "IfcExtrudedAreaSolid" {
            continue;
        }
        let Some((_, profile)) = solid.fields.get("SweptArea").and_then(|value| {
            resolve(value, "IfcArbitraryClosedProfileDef")
                .or_else(|| resolve(value, "IfcArbitraryProfileDefWithVoids"))
        }) else {
            continue;
        };
        let inner = (profile.entity == "IfcArbitraryProfileDefWithVoids")
            .then(|| profile.fields.get("InnerCurves").and_then(Value::as_array))
            .flatten();
        let ordinary_closed = profile.entity == "IfcArbitraryClosedProfileDef";
        let outer = profile.fields.get("OuterCurve").map(|curve| (curve, false));
        let inner = inner.into_iter().flatten().map(|curve| (curve, true));
        for (curve, inner_void) in outer.into_iter().chain(inner) {
            if let Some((index, circle)) =
                resolve(curve, "IfcCircle").filter(|_| inner_void)
            {
                fields.insert((index, "Radius"));
                if let Some((_, frame)) = circle.fields.get("Position")
                    .and_then(|at| resolve(at, "IfcAxis2Placement2D"))
                {
                    if let Some((i, _)) = frame.fields.get("Location")
                        .and_then(|at| resolve(at, "IfcCartesianPoint"))
                    {
                        fields.insert((i, "Coordinates"));
                    }
                    if let Some((i, _)) = frame.fields.get("RefDirection")
                        .and_then(|at| resolve(at, "IfcDirection"))
                    {
                        fields.insert((i, "DirectionRatios"));
                    }
                }
                continue;
            }
            if let Some((_, indexed)) = resolve(curve, "IfcIndexedPolyCurve").filter(|(_, row)| {
                ordinary_closed || (inner_void && row.fields.get("Segments").is_none_or(Value::is_null))
            }) {
                if let Some((index, _)) = indexed
                    .fields
                    .get("Points")
                    .and_then(|value| resolve(value, "IfcCartesianPointList2D"))
                {
                    fields.insert((index, "CoordList"));
                }
                if ordinary_closed
                    && indexed.fields.get("Segments").and_then(Value::as_array).is_some_and(|steps| {
                        steps.iter().any(|step| step.get("as").and_then(Value::as_str) == Some("IfcArcIndex"))
                    })
                {
                    fields.insert((solid_index, "Depth"));
                    if let Some((i, _)) = solid.fields.get("ExtrudedDirection")
                        .and_then(|at| resolve(at, "IfcDirection"))
                    {
                        fields.insert((i, "DirectionRatios"));
                    }
                    if let Some((_, frame)) = solid.fields.get("Position")
                        .and_then(|at| resolve(at, "IfcAxis2Placement3D"))
                    {
                        if let Some((i, _)) = frame.fields.get("Location")
                            .and_then(|at| resolve(at, "IfcCartesianPoint"))
                        {
                            fields.insert((i, "Coordinates"));
                        }
                        for axis in ["Axis", "RefDirection"] {
                            if let Some((i, _)) = frame.fields.get(axis)
                                .and_then(|at| resolve(at, "IfcDirection"))
                            {
                                fields.insert((i, "DirectionRatios"));
                            }
                        }
                    }
                }
                continue;
            }
            let Some(points) = resolve(curve, "IfcPolyline")
                .and_then(|(_, curve)| curve.fields.get("Points"))
                .and_then(Value::as_array)
            else {
                continue; // PreparedRecords reports malformed or unsupported geometry.
            };
            for reference in points {
                if let Some((index, _)) = resolve(reference, "IfcCartesianPoint") {
                    fields.insert((index, "Coordinates"));
                }
            }
        }
    }
    for attachment in fill_attachments {
        let Some((_, area)) = by_key
            .get(attachment.r#ref.as_str())
            .filter(|(_, row)| row.entity == "IfcAnnotationFillArea")
        else {
            continue;
        };
        let inner = area.fields.get("InnerBoundaries").and_then(Value::as_array);
        for curve in area
            .fields
            .get("OuterBoundary")
            .into_iter()
            .chain(inner.into_iter().flatten())
        {
            if let Some(points) = resolve(curve, "IfcPolyline")
                .and_then(|(_, curve)| curve.fields.get("Points"))
                .and_then(Value::as_array)
            {
                for reference in points {
                    if let Some((index, _)) = resolve(reference, "IfcCartesianPoint") {
                        fields.insert((index, "Coordinates"));
                    }
                }
            }
        }
        // Capture exact indexed inner UVs only for a selected fill. Its
        // outer ring and unbound raw resources keep their earlier behavior.
        for curve in inner.into_iter().flatten() {
            if let Some((index, _)) = resolve(curve, "IfcIndexedPolyCurve")
                .and_then(|(_, row)| row.fields.get("Points"))
                .and_then(|points| resolve(points, "IfcCartesianPointList2D"))
            {
                fields.insert((index, "CoordList"));
            }
        }
    }
    for attachment in text_attachments {
        let Some((_, text)) = by_key
            .get(attachment.r#ref.as_str())
            .filter(|(_, row)| row.entity == "IfcTextLiteralWithExtent")
        else {
            continue; // PreparedRecords reports malformed references.
        };
        if let Some((index, _)) = text
            .fields
            .get("Extent")
            .and_then(|at| resolve(at, "IfcPlanarExtent"))
        {
            fields.extend([(index, "SizeInX"), (index, "SizeInY")]);
        }
        let Some((_, placement)) = text
            .fields
            .get("Placement")
            .and_then(|at| resolve(at, "IfcAxis2Placement2D"))
        else {
            continue;
        };
        if let Some((index, _)) = placement
            .fields
            .get("Location")
            .and_then(|at| resolve(at, "IfcCartesianPoint"))
        {
            fields.insert((index, "Coordinates"));
        }
        if let Some((index, _)) = placement
            .fields
            .get("RefDirection")
            .and_then(|at| resolve(at, "IfcDirection"))
        {
            fields.insert((index, "DirectionRatios"));
        }
    }
    for (attachment, level) in plane_attachments {
        let Some((_, connection)) = by_key
            .get(attachment.r#ref.as_str())
            .filter(|(_, row)| row.entity == "IfcConnectionSurfaceGeometry")
            .filter(|(_, row)| {
                row.fields
                    .get("SurfaceOnRelatedElement")
                    .is_none_or(Value::is_null)
            })
        else {
            continue;
        };
        let Some((_, bounded)) = connection
            .fields
            .get("SurfaceOnRelatingElement")
            .and_then(|at| resolve(at, "IfcCurveBoundedPlane"))
        else {
            continue;
        };
        let Some(inner) = bounded.fields.get("InnerBoundaries").and_then(Value::as_array) else {
            continue;
        };
        let outer = bounded.fields.get("OuterBoundary");
        if !inner.is_empty() && outer.and_then(|at| resolve(at, "IfcPolyline")).is_none()
        {
            continue;
        }
        let indexed_points = || {
            outer
                .and_then(|at| resolve(at, "IfcIndexedPolyCurve"))
                .filter(|(_, row)| {
                    row.fields.get("Segments").is_none_or(|steps| {
                        steps.is_null() || steps.as_array().is_some_and(|steps| {
                            !steps.is_empty() && steps.iter().all(|step| {
                                step.get("as").and_then(Value::as_str) == Some("IfcLineIndex")
                            })
                        })
                    })
                })
                .and_then(|(_, row)| row.fields.get("Points"))
                .and_then(|at| resolve(at, "IfcCartesianPointList2D"))
        };
        let polyline_points = |curve: &Value| {
            resolve(curve, "IfcPolyline")
                .and_then(|(_, row)| row.fields.get("Points"))
                .and_then(Value::as_array)
        };
        let circle = if let Some(points) = outer.and_then(polyline_points) {
            for point in points
                .iter()
                .chain(inner.iter().filter_map(polyline_points).flatten())
            {
                if let Some((index, _)) = resolve(point, "IfcCartesianPoint") {
                    fields.insert((index, "Coordinates"));
                }
            }
            None
        } else if level == crate::SpaceBoundaryLevel::Second {
            if let Some((index, _)) = indexed_points() {
                // Validate the entire authored UV bank, including unused rows.
                fields.insert((index, "CoordList"));
            } else {
                continue;
            }
            None
        } else if let Some((index, circle)) = outer.and_then(|at| resolve(at, "IfcCircle")) {
            fields.insert((index, "Radius"));
            Some(circle)
        } else if let Some((index, _)) = indexed_points() {
            // Validate the selected plane's exact authored UV source decimals.
            // Unbound and ordinary raw records retain their existing handling.
            fields.insert((index, "CoordList"));
            None
        } else {
            continue;
        };
        let plane = bounded.fields.get("BasisSurface")
            .and_then(|at| resolve(at, "IfcPlane"))
            .map(|(_, record)| record);
        for (resource, class) in [
            (plane, "IfcAxis2Placement3D"),
            (circle, "IfcAxis2Placement2D"),
        ] {
            let Some((_, placement)) = resource
                .and_then(|record| record.fields.get("Position"))
                .and_then(|at| resolve(at, class))
            else {
                continue;
            };
            if let Some((i, _)) = placement.fields.get("Location")
                .and_then(|at| resolve(at, "IfcCartesianPoint"))
            {
                fields.insert((i, "Coordinates"));
            }
            for field in ["Axis", "RefDirection"] {
                if let Some((i, _)) = placement.fields.get(field)
                    .and_then(|at| resolve(at, "IfcDirection"))
                {
                    fields.insert((i, "DirectionRatios"));
                }
            }
        }
    }
    if fields.is_empty() {
        return Ok(());
    }
    #[derive(Deserialize)]
    struct RawModel<'a> {
        #[serde(default, borrow)]
        ifc_records: Vec<&'a RawValue>,
    }
    #[derive(Deserialize)]
    struct RawRecord<'a> {
        #[serde(borrow)]
        fields: BTreeMap<String, &'a RawValue>,
    }
    let model: RawModel<'_> = serde_json::from_str(payload).map_err(|error| {
        ModelDataError::new(format!(
            "cannot read exact attached-curve record tokens: {error}"
        ))
    })?;
    for (index, field) in fields {
        let source = model.ifc_records.get(index).ok_or_else(|| {
            ModelDataError::new(format!("ifc_records[{index}]: missing source token"))
        })?;
        let row: RawRecord<'_> = serde_json::from_str(source.get()).map_err(|error| {
            ModelDataError::new(format!(
                "ifc_records[{index}]: invalid source record: {error}"
            ))
        })?;
        if let (Some(raw), Some(value)) = (
            row.fields.get(field),
            data.ifc_records[index].fields.get(field),
        ) {
            check_token(raw, value, &format!("ifc_records[{index}].fields.{field}"))?;
        }
    }
    Ok(())
}

impl ModelData {
    /// Identify explicitly linked profiles with source-token validation.
    /// PreparedRecords still validates the full graph.
    pub(crate) fn precise_reference_profile_indices(&self) -> BTreeSet<usize> {
        let mut keys = self
            .objects
            .iter()
            .filter_map(|object| object.reference_swept_solid.as_ref())
            .peekable();
        if keys.peek().is_none() {
            return BTreeSet::new();
        }
        let records = self
            .ifc_records
            .iter()
            .enumerate()
            .filter(|(_, record)| {
                matches!(
                    record.entity.as_str(),
                    "IfcExtrudedAreaSolid"
                        | "IfcFixedReferenceSweptAreaSolid"
                        | "IfcRevolvedAreaSolid"
                        | "IfcSurfaceCurveSweptAreaSolid"
                ) || !reference_profile_decimal_fields(&record.entity).is_empty()
            })
            .filter_map(|(index, record)| record.key.as_deref().map(|key| (key, (index, record))))
            .collect::<BTreeMap<_, _>>();
        keys.filter_map(|attachment| {
            let (_, solid) = records.get(attachment.r#ref.as_str())?;
            let key = solid.fields.get("SweptArea")?.get("ref")?.as_str()?;
            let &(index, profile) = records.get(key)?;
            let scoped = match solid.entity.as_str() {
                "IfcExtrudedAreaSolid" => {
                    !reference_profile_decimal_fields(&profile.entity).is_empty()
                }
                "IfcFixedReferenceSweptAreaSolid" | "IfcSurfaceCurveSweptAreaSolid" => {
                    planar_sweep_hollow_section(&profile.entity)
                }
                "IfcRevolvedAreaSolid" => profile.entity == "IfcCircleHollowProfileDef",
                _ => false,
            };
            scoped.then_some(index)
        })
        .collect()
    }

    /// Match enrichments into existing inventory slots. The returned length
    /// and order always match the input; unannotated entries contain None.
    pub fn match_objects<'a>(
        &'a self,
        inventory: &[Occurrence<'_>],
    ) -> Result<Vec<Option<&'a ObjectData>>, ModelDataError> {
        let mut by_name = BTreeMap::<_, Vec<usize>>::new();
        for (index, occurrence) in inventory.iter().enumerate() {
            by_name
                .entry((occurrence.kind, occurrence.name))
                .or_default()
                .push(index);
        }
        let mut result = vec![None; inventory.len()];
        for (object_index, object) in self.objects.iter().enumerate() {
            let Some(select) = &object.select else {
                continue;
            };
            let mut candidates = by_name
                .get(&(select.kind, select.name.as_str()))
                .into_iter()
                .flatten()
                .copied()
                .filter(|&index| {
                    select
                        .group
                        .as_deref()
                        .is_none_or(|group| inventory[index].group == Some(group))
                });
            let selected = match select.ordinal {
                Some(ordinal) => candidates.nth(ordinal),
                None => {
                    let first = candidates.next();
                    if first.is_some() && candidates.next().is_some() {
                        return Err(ModelDataError::new(format!(
                            "objects[{object_index}].select for '{}' is ambiguous; supply an exact group or ordinal",
                            select.name
                        )));
                    }
                    first
                }
            };
            let Some(selected) = selected else {
                return Err(ModelDataError::new(format!(
                    "objects[{object_index}].select for '{}' matches no occurrence",
                    select.name
                )));
            };
            if result[selected].replace(object).is_some() {
                return Err(ModelDataError::new(format!(
                    "objects[{object_index}].select annotates '{}' more than once",
                    select.name
                )));
            }
        }
        Ok(result)
    }
}

impl ModelData {
    /// Authored IFC GlobalIds, excluding empty sentinels for omitted technical
    /// IDs. Material keys and classification codes are not IFC GlobalIds.
    pub fn authored_ids(&self) -> Vec<&str> {
        self.root_ids()
            .into_iter()
            .filter_map(|(id, _)| (!id.is_empty()).then_some(id))
            .collect()
    }

    fn root_ids(&self) -> Vec<(&str, &'static str)> {
        let mut ids = Vec::new();
        macro_rules! opt {
            ($id:expr, $path:literal) => {
                if let Some(id) = &$id {
                    ids.push((id.as_str(), $path));
                }
            };
        }
        macro_rules! technical {
            ($id:expr, $path:literal) => {
                if !$id.is_empty() {
                    ids.push(($id.as_str(), $path));
                }
            };
        }
        if let Some(project) = &self.project {
            opt!(project.id, "project.id");
        }
        for item in &self.objects {
            opt!(item.id, "objects[].id");
        }
        for item in &self.relationships {
            opt!(item.id, "relationships[].id");
        }
        for item in self.objective_associations.iter().flatten() {
            opt!(item.id, "objective_associations[].id");
        }
        for item in self.classification_associations.iter().flatten() {
            opt!(item.id, "classification_associations[].id");
        }
        for item in self.approval_associations.iter().flatten() {
            opt!(item.id, "approval_associations[].id");
        }
        for item in &self.element_connections {
            opt!(item.id, "element_connections[].id");
        }
        for item in &self.path_connections {
            opt!(item.id, "path_connections[].id");
        }
        for item in &self.realizing_element_connections {
            opt!(item.id, "realizing_element_connections[].id");
        }
        for item in &self.element_interferences {
            opt!(item.id, "element_interferences[].id");
        }
        for item in &self.flow_control_connections {
            opt!(item.id, "flow_control_connections[].id");
        }
        for item in &self.zones {
            technical!(item.id, "zones[].id");
            technical!(item.reference_id, "zones[].reference_id");
        }
        for item in &self.space_boundaries {
            technical!(item.id, "space_boundaries[].id");
        }
        for item in &self.projections {
            opt!(item.id, "projections[].id");
        }
        for item in &self.openings {
            technical!(item.voids_id, "openings[].voids_id");
            if let Some(filling) = &item.filling {
                technical!(filling.fills_id, "openings[].filling.fills_id");
            }
            for filling in item.fillings.iter().flatten() {
                technical!(filling.fills_id, "openings[].fillings[].fills_id");
            }
        }
        for item in &self.material_assignments {
            opt!(item.association_id, "material_assignments[].association_id");
        }
        for item in &self.layer_assignments {
            opt!(item.association_id, "layer_assignments[].association_id");
        }
        for item in &self.material_constituent_sets {
            opt!(
                item.relationship_id,
                "material_constituent_sets[].relationship_id"
            );
        }
        for item in &self.material_profile_sets {
            opt!(
                item.relationship_id,
                "material_profile_sets[].relationship_id"
            );
            if let Some(usages) = &item.usages {
                for usage in usages {
                    opt!(
                        usage.relationship_id,
                        "material_profile_sets[].usages[].relationship_id"
                    );
                }
            }
        }
        for item in &self.element_thermal {
            if let Some(common) = &item.common {
                opt!(common.pset_id, "element_thermal[].common.pset_id");
                opt!(
                    common.relationship_id,
                    "element_thermal[].common.relationship_id"
                );
            }
            if let Some(glazing) = &item.glazing {
                opt!(glazing.pset_id, "element_thermal[].glazing.pset_id");
                opt!(
                    glazing.relationship_id,
                    "element_thermal[].glazing.relationship_id"
                );
            }
        }
        for item in &self.types {
            technical!(item.id, "types[].id");
            technical!(item.relationship_id, "types[].relationship_id");
            if let Some(lining) = &item.door_lining {
                opt!(lining.id, "types[].door_lining.id");
            }
        }
        for item in &self.classifications {
            technical!(item.relationship_id, "classifications[].relationship_id");
        }
        for item in &self.quantities {
            technical!(item.id, "quantities[].id");
            technical!(item.relationship_id, "quantities[].relationship_id");
        }
        for item in &self.systems {
            technical!(item.id, "systems[].id");
            technical!(item.assignment_id, "systems[].assignment_id");
            for service in &item.services {
                technical!(
                    service.relationship_id,
                    "systems[].services[].relationship_id"
                );
            }
        }
        for item in &self.port_connections {
            technical!(item.id, "port_connections[].id");
        }
        for item in &self.property_sets {
            opt!(item.id, "property_sets[].id");
            opt!(item.relationship_id, "property_sets[].relationship_id");
        }
        ids.extend(
            crate::wide_references::authored_ids(&self.references)
                .map(|id| (id, "references[].association.id")),
        );
        ids.extend(self.ifc_records.iter().filter_map(|record| {
            record
                .authored_global_id()
                .map(|id| (id, "ifc_records[].fields.GlobalId"))
        }));
        ids
    }

    /// Check references, authored identity and scalar domains. This by itself
    /// does not qualify geometry or assert IFC writer coverage.
    pub fn validate(&self) -> Result<(), ModelDataError> {
        let mut ids = BTreeSet::new();
        for (id, field) in self.root_ids() {
            add_id(&mut ids, id, field)?;
        }

        let mut endpoints = BTreeSet::new();
        if let Some(project) = &self.project {
            endpoints.extend(project.id.as_deref());
            opt_label(&project.name, "project.name")?;
            opt_label(&project.long_name, "project.long_name")?;
            opt_label(&project.phase, "project.phase")?;
        }
        if let Some(north) = &self.true_north {
            finite(north, "true_north")?;
            if *north == [0.0, 0.0] {
                return err("true_north requires a nonzero 2D direction");
            }
        }

        let mut selectors = BTreeSet::new();
        let mut objects_by_id = BTreeMap::new();
        for (i, object) in self.objects.iter().enumerate() {
            let at = format!("objects[{i}]");
            for (field, reference) in [
                ("bounding_box", &object.bounding_box),
                ("reference_polyline", &object.reference_polyline),
                ("footprint_polyline", &object.footprint_polyline),
                ("reference_swept_solid", &object.reference_swept_solid),
                (
                    "reference_swept_disk_solid",
                    &object.reference_swept_disk_solid,
                ),
            ] {
                let Some(reference) = reference else {
                    continue;
                };
                if reference.r#ref.trim().is_empty() {
                    return err(format!("{at}.{field}.ref must not be blank"));
                }
                if object.select.is_none() {
                    return err(format!("{at}.{field} requires an occurrence selector"));
                }
            }
            for (name, reference) in [
                ("annotation_fill_area_ref", &object.annotation_fill_area_ref),
                ("annotation_text_ref", &object.annotation_text_ref),
            ] {
                let Some(reference) = reference else {
                    continue;
                };
                let field = format!("{at}.{name}");
                if reference.r#ref.trim().is_empty() {
                    return err(format!("{field}.ref must not be blank"));
                }
                if object.ifc_class.as_deref() != Some("IfcAnnotation") {
                    return err(format!("{field} requires an authored IfcAnnotation"));
                }
                if object.placement.is_none() {
                    return err(format!("{field} requires an authored annotation placement"));
                }
            }
            if let Some(surfaces) = &object.clearance_surfaces {
                if surfaces.is_empty() {
                    return err(format!("{at}.clearance_surfaces requires at least one authored surface"));
                }
                let mut keys = BTreeSet::new();
                for (j, surface) in surfaces.iter().enumerate() {
                    let path = format!("{at}.clearance_surfaces[{j}].ref");
                    if surface.r#ref.trim().is_empty() {
                        return err(format!("{path} must not be blank"));
                    }
                    if !keys.insert(surface.r#ref.as_str()) {
                        return err(format!("{path} repeats authored surface '{}'", surface.r#ref));
                    }
                }
            }
            for (j, aspect) in object.shape_aspects.iter().flatten().enumerate() {
                if aspect.r#ref.trim().is_empty() {
                    return err(format!("{at}.shape_aspects[{j}].ref must not be blank"));
                }
            }
            if let Some(select) = &object.select {
                label(&select.name, &format!("{at}.select.name"))?;
                opt_label(&select.group, &format!("{at}.select.group"))?;
                if !selectors.insert(select) {
                    return err(format!("{at}.select duplicates an earlier selector"));
                }
            } else if object.ifc_class.is_none() {
                return err(format!("{at} without select requires ifc_class"));
            }
            if let Some(id) = &object.id {
                endpoints.insert(id.as_str());
                objects_by_id.insert(id.as_str(), object);
            }
            object.validate(&at)?;
        }
        for zone in &self.zones {
            if !zone.id.is_empty() {
                endpoints.insert(&zone.id);
            }
            if !zone.name.is_empty() {
                label(&zone.name, "zones[].name")?;
            }
            opt_label(&zone.long_name, "zones[].long_name")?;
            let predefined = zone
                .predefined_type
                .map(|t| t.spf_token().trim_matches('.').to_owned());
            object_type(&predefined, &zone.object_type, "zones[]")?;
            if !zone.space_ids.is_empty() {
                unique_members(&zone.space_ids, "zones[].space_ids")?;
            } else if !zone.reference_id.is_empty() {
                return err("zones[].reference_id has no space targets");
            }
            for id in &zone.space_ids {
                product_class(&objects_by_id, id, &["IfcSpace"], "zones[].space_ids")?;
            }
        }
        for system in &self.systems {
            if !system.id.is_empty() {
                endpoints.insert(&system.id);
            }
        }
        for ty in &self.types {
            if !ty.id.is_empty() {
                endpoints.insert(&ty.id);
            }
        }

        let type_ids = self
            .types
            .iter()
            .filter(|ty| !ty.id.is_empty())
            .map(|ty| ty.id.as_str())
            .collect::<BTreeSet<_>>();
        crate::wide_properties::validate(&self.property_sets, &endpoints, &type_ids, |id| {
            self.systems.iter().any(|system| {
                system.id == id && system.predefined_type.as_deref() == Some("VENTILATION")
            })
        })
        .map_err(ModelDataError::new)?;
        crate::wide_properties::validate_published_opening_sets(&self.property_sets, |id| {
            objects_by_id
                .get(id)
                .map(|object| {
                    object
                        .ifc_class
                        .as_deref()
                        .unwrap_or("IfcBuildingElementProxy")
                })
                .or_else(|| {
                    self.types
                        .iter()
                        .find(|ty| ty.id == id)
                        .map(|ty| ty.ifc_class.as_str())
                })
        })
        .map_err(ModelDataError::new)?;
        for curve in &self.curve_representations {
            product_class(
                &objects_by_id,
                &curve.element_id,
                &[],
                "curve_representations[].element_id",
            )?;
            curve.validate().map_err(ModelDataError::new)?;
        }
        self.validate_relationships(&endpoints)?;
        for (i, row) in self.objective_associations.iter().flatten().enumerate() {
            let at = format!("objective_associations[{i}]");
            if row.objective_ref.r#ref.trim().is_empty() {
                return err(format!("{at}.objective_ref.ref must not be blank"));
            }
            opt_ifc_label_literal(row.name.as_deref(), || format!("{at}.name"))?;
            opt_ifc_label_literal(row.intent.as_deref(), || format!("{at}.intent"))?;
            check_members(&endpoints, &row.related_ids, &format!("{at}.related_ids"))?;
        }
        for (i, row) in self.classification_associations.iter().flatten().enumerate() {
            let at = format!("classification_associations[{i}]");
            if row.reference_ref.r#ref.trim().is_empty() {
                return err(format!("{at}.reference_ref.ref must not be blank"));
            }
            check_members(&endpoints, &row.object_ids, &format!("{at}.object_ids"))?;
        }
        for (i, row) in self.approval_associations.iter().flatten().enumerate() {
            let at = format!("approval_associations[{i}]");
            if row.approval_ref.r#ref.trim().is_empty() {
                return err(format!("{at}.approval_ref.ref must not be blank"));
            }
            opt_ifc_label_literal(row.name.as_deref(), || format!("{at}.name"))?;
            check_members(&endpoints, &row.object_ids, &format!("{at}.object_ids"))?;
        }
        self.validate_element_connections(&objects_by_id)?;
        self.validate_surface_features(&objects_by_id)?;
        self.validate_path_connections(&objects_by_id)?;
        self.validate_realizing_element_connections(&objects_by_id)?;
        self.validate_element_interferences(&objects_by_id)?;
        self.validate_flow_controls(&objects_by_id)?;
        self.validate_projections(&objects_by_id)?;
        self.validate_geometry_references(&objects_by_id)?;
        self.validate_material_data(&objects_by_id)?;
        self.validate_additional_data(&endpoints, &objects_by_id)
    }

    fn validate_element_connections(
        &self,
        objects: &BTreeMap<&str, &ObjectData>,
    ) -> Result<(), ModelDataError> {
        for (i, c) in self.element_connections.iter().enumerate() {
            let at = format!("element_connections[{i}]");
            connection_element(objects, &c.relating_id, &format!("{at}.relating_id"))?;
            connection_element(objects, &c.related_id, &format!("{at}.related_id"))?;
            if c.relating_id == c.related_id {
                return err(format!(
                    "{at}.related_id violates IfcRelConnectsElements.NoSelfReference"
                ));
            }
            opt_ifc_label_literal(c.name.as_deref(), || format!("{at}.name"))?;
            if let Some(reference) = &c.connection_volume_ref {
                let field = format!("{at}.connection_volume_ref");
                if c.connection_geometry.is_some()
                    || c.connection_curve_geometry.is_some()
                    || c.connection_point_geometry.is_some()
                {
                    return err(format!(
                        "{field} is mutually exclusive with the point, curve and surface IFC geometry forms"
                    ));
                }
                if reference.r#ref.trim().is_empty() {
                    return err(format!("{field}.ref must not be blank"));
                }
            }
            if c.connection_geometry.is_some() && c.connection_curve_geometry.is_some() {
                return err(format!(
                    "{at}: connection_geometry and connection_curve_geometry are mutually exclusive IFC geometry forms"
                ));
            }
            if let Some(g) = &c.connection_point_geometry {
                let path = format!("{at}.connection_point_geometry");
                if c.connection_geometry.is_some() || c.connection_curve_geometry.is_some() {
                    return err(format!(
                        "{path} is mutually exclusive with the surface and curve IFC geometry forms"
                    ));
                }
                finite(
                    &g.point_on_relating_element,
                    &format!("{path}.point_on_relating_element"),
                )?;
                if let Some(point) = g.point_on_related_element {
                    finite(&point, &format!("{path}.point_on_related_element"))?;
                }
            }
            if let Some(geometry) = &c.connection_geometry {
                validate_contact_region(geometry, &format!("{at}.connection_geometry"))?;
            }
            if let Some(geometry) = &c.connection_curve_geometry {
                validate_connection_curve(geometry, &format!("{at}.connection_curve_geometry"))?;
            }
        }
        Ok(())
    }

    fn validate_flow_controls(
        &self,
        objects: &BTreeMap<&str, &ObjectData>,
    ) -> Result<(), ModelDataError> {
        if self.flow_control_connections.is_empty() {
            return Ok(());
        }
        let schema =
            crate::schema_values::Schema::load().map_err(|e| ModelDataError::new(e.to_string()))?;
        let raw_classes: BTreeMap<_, _> = self
            .ifc_records
            .iter()
            .filter_map(|row| row.authored_global_id().map(|id| (id, row.entity.as_str())))
            .collect();
        let check_endpoint = |id: &str, expected: &str, at: &str, raw_class: Option<&str>| {
            let actual = if let Some(class) = raw_class {
                class
            } else {
                product_class(objects, id, &[], at)?;
                objects[id]
                    .ifc_class
                    .as_deref()
                    .unwrap_or("IfcBuildingElementProxy")
            };
            if !schema.is_subtype(actual, expected) {
                return err(format!(
                    "{at} object '{id}' is {actual}; requires {expected}"
                ));
            }
            Ok(())
        };
        let mut flows = BTreeSet::new();
        let mut controls = BTreeSet::new();
        for (i, connection) in self.flow_control_connections.iter().enumerate() {
            let at = format!("flow_control_connections[{i}]");
            let flow_at = format!("{at}.flow_element_id");
            let controls_at = format!("{at}.control_element_ids");
            let flow = connection.flow_element_id.as_str();
            check_endpoint(flow, "IfcDistributionFlowElement", &flow_at, None)?;
            if !flows.insert(flow) {
                return err(format!(
                    "{flow_at}: '{flow}' is already used by another flow-control relationship (HasControlElements allows at most one)"
                ));
            }
            unique_members(&connection.control_element_ids, &controls_at)?;
            for (j, id) in connection.control_element_ids.iter().enumerate() {
                let loc = format!("{controls_at}[{j}]");
                check_endpoint(
                    id,
                    "IfcDistributionControlElement",
                    &loc,
                    raw_classes.get(id.as_str()).copied(),
                )?;
                if !controls.insert(id.as_str()) {
                    return err(format!(
                        "{loc}: '{id}' is already used by another flow-control relationship (AssignedToFlowElement allows at most one)"
                    ));
                }
            }
            opt_ifc_label_literal(connection.name.as_deref(), || format!("{at}.name"))?;
        }
        crate::schema_records::reject_native_flow_control_overlap(
            &self.ifc_records,
            &flows,
            &controls,
        )
        .map_err(ModelDataError::new)
    }

    fn validate_element_interferences(
        &self,
        objects: &BTreeMap<&str, &ObjectData>,
    ) -> Result<(), ModelDataError> {
        if self.element_interferences.is_empty() {
            return Ok(());
        }
        let schema =
            crate::schema_values::Schema::load().map_err(|e| ModelDataError::new(e.to_string()))?;
        let zones: BTreeMap<_, _> = self
            .zones
            .iter()
            .filter(|zone| !zone.id.is_empty())
            .map(|zone| (zone.id.as_str(), zone))
            .collect();
        let is_spatial = |id: &str| {
            zones.contains_key(id)
                || objects
                    .get(id)
                    .and_then(|object| object.ifc_class.as_deref())
                    .is_some_and(|class| schema.is_subtype(class, "IfcSpatialElement"))
        };
        for (i, c) in self.element_interferences.iter().enumerate() {
            let at = format!("element_interferences[{i}]");
            if c.interference_volume_ref.is_some() && c.interference_geometry.is_some() {
                return err(format!(
                    "{at}: interference_volume_ref and interference_geometry are mutually exclusive IFC geometry forms"
                ));
            }
            if is_spatial(&c.relating_id) || is_spatial(&c.related_id) {
                for (field, id) in [
                    ("relating_id", c.relating_id.as_str()),
                    ("related_id", c.related_id.as_str()),
                ] {
                    if !is_spatial(id) {
                        return err(format!(
                            "{at}.{field}: spatial interference requires an existing IfcSpatialElement; '{id}' is not one"
                        ));
                    }
                }
                if c.interference_geometry.is_some() {
                    return err(format!(
                        "{at}.interference_geometry: native spatial interference accepts interference_space_id instead of physical contact geometry"
                    ));
                }
                if c.interference_volume_ref.is_some() {
                    return err(format!(
                        "{at}.interference_volume_ref: only two physical IfcElement occurrences can use a volume"
                    ));
                }
                if let Some(id) = c.interference_space_id.as_deref() {
                    let is_interference_zone = if let Some(zone) = zones.get(id) {
                        zone.predefined_type == Some(crate::ZoneType::Interference)
                    } else {
                        objects.get(id).is_some_and(|object| {
                            object.ifc_class.as_deref() == Some("IfcSpatialZone")
                                && object.predefined_type.as_deref() == Some("INTERFERENCE")
                        })
                    };
                    if !is_interference_zone {
                        return err(format!(
                            "{at}.interference_space_id: '{id}' must identify an existing authored IfcSpatialZone.INTERFERENCE"
                        ));
                    }
                }
            } else {
                connection_element(objects, &c.relating_id, &format!("{at}.relating_id"))?;
                connection_element(objects, &c.related_id, &format!("{at}.related_id"))?;
                if c.interference_space_id.is_some() {
                    return err(format!(
                        "{at}.interference_space_id: only two spatial endpoints can reference an interference space"
                    ));
                }
            }
            if c.relating_id == c.related_id {
                return err(format!(
                    "{at}.related_id violates IfcRelInterferesElements.NoSelfReference"
                ));
            }
            opt_ifc_label_literal(c.name.as_deref(), || format!("{at}.name"))?;
            if c.interference_type
                .as_ref()
                .is_some_and(|text| text.chars().count() > 255)
            {
                return err(format!(
                    "{at}.interference_type: IfcIdentifier allows at most 255 characters"
                ));
            }
            if let Some(g) = &c.interference_geometry {
                validate_connection_surfaces(g, &format!("{at}.interference_geometry"))?;
            }
        }
        Ok(())
    }

    fn validate_path_connections(
        &self,
        objects: &BTreeMap<&str, &ObjectData>,
    ) -> Result<(), ModelDataError> {
        for (i, c) in self.path_connections.iter().enumerate() {
            let at = format!("path_connections[{i}]");
            connection_element(objects, &c.relating_id, &format!("{at}.relating_id"))?;
            connection_element(objects, &c.related_id, &format!("{at}.related_id"))?;
            if c.relating_id == c.related_id {
                return err(format!(
                    "{at}.related_id violates IfcRelConnectsElements.NoSelfReference"
                ));
            }
            opt_ifc_label_literal(c.name.as_deref(), || format!("{at}.name"))?;
            for (field, values, rule) in [
                (
                    "relating_priorities",
                    &c.relating_priorities,
                    "NormalizedRelatingPriorities",
                ),
                (
                    "related_priorities",
                    &c.related_priorities,
                    "NormalizedRelatedPriorities",
                ),
            ] {
                if values.iter().any(|value| !(0..=100).contains(value)) {
                    return err(format!("{at}.{field} requires integers from 0 to 100 (IfcRelConnectsPathElements.{rule})"));
                }
            }
            if let Some(g) = &c.connection_geometry {
                for (field, line) in [
                    (
                        "curve_on_relating_element",
                        Some(g.curve_on_relating_element.as_slice()),
                    ),
                    (
                        "curve_on_related_element",
                        g.curve_on_related_element.as_deref(),
                    ),
                ] {
                    let Some(line) = line else { continue };
                    let path = format!("{at}.connection_geometry.{field}");
                    if line.len() < 2 {
                        return err(format!("{path} requires at least two 2D points"));
                    }
                    for point in line {
                        finite(point, &path)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn validate_realizing_element_connections(
        &self,
        objects: &BTreeMap<&str, &ObjectData>,
    ) -> Result<(), ModelDataError> {
        for (i, c) in self.realizing_element_connections.iter().enumerate() {
            let at = format!("realizing_element_connections[{i}]");
            connection_element(objects, &c.relating_id, &format!("{at}.relating_id"))?;
            connection_element(objects, &c.related_id, &format!("{at}.related_id"))?;
            if c.relating_id == c.related_id {
                return err(format!(
                    "{at}.related_id violates IfcRelConnectsElements.NoSelfReference"
                ));
            }
            opt_ifc_label_literal(c.name.as_deref(), || format!("{at}.name"))?;
            opt_ifc_label_literal(c.connection_type.as_deref(), || {
                format!("{at}.connection_type")
            })?;
            unique_members(
                &c.realizing_element_ids,
                &format!("{at}.realizing_element_ids"),
            )?;
            for (j, id) in c.realizing_element_ids.iter().enumerate() {
                connection_element(objects, id, &format!("{at}.realizing_element_ids[{j}]"))?;
            }
            if c.connection_geometry.is_some() && c.connection_surface_geometry.is_some() {
                return err(format!("{at}: connection_geometry and connection_surface_geometry are mutually exclusive IFC geometry forms"));
            }
            if c.connection_volume_ref.is_some()
                && (c.connection_geometry.is_some()
                    || c.connection_surface_geometry.is_some()
                    || c.connection_curve_geometry.is_some())
            {
                return err(format!(
                    "{at}.connection_volume_ref is mutually exclusive with the point, curve and surface IFC geometry forms"
                ));
            }
            if let Some(g) = &c.connection_curve_geometry {
                let path = format!("{at}.connection_curve_geometry");
                if c.connection_geometry.is_some() || c.connection_surface_geometry.is_some() {
                    return err(format!(
                        "{path} is mutually exclusive with the point and surface IFC geometry forms"
                    ));
                }
                validate_connection_curve(g, &path)?;
            }
            if let Some(g) = &c.connection_surface_geometry {
                validate_contact_region(g, &format!("{at}.connection_surface_geometry"))?;
            }
            if let Some(g) = &c.connection_geometry {
                let path = format!("{at}.connection_geometry");
                finite(
                    &g.point_on_relating_element,
                    &format!("{path}.point_on_relating_element"),
                )?;
                if let Some(point) = g.point_on_related_element {
                    finite(&point, &format!("{path}.point_on_related_element"))?;
                }
                if let Some(e) = &g.eccentricity {
                    if let Some(offsets) = e.offsets {
                        finite(&offsets, &format!("{path}.eccentricity.offsets"))?;
                    } else if g.point_on_related_element.is_none() {
                        return err(format!(
                            "{path}.eccentricity requires point_on_related_element or offsets"
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn authored_asset_ids(&self) -> BTreeSet<&str> {
        if !self
            .relationships
            .iter()
            .any(|r| r.kind == RelationshipKind::Groups)
        {
            return BTreeSet::new();
        }
        self.ifc_records
            .iter()
            .filter(|record| record.entity == "IfcAsset")
            .filter_map(AuthoredRecord::authored_global_id)
            .collect()
    }

    fn validate_relationships(&self, endpoints: &BTreeSet<&str>) -> Result<(), ModelDataError> {
        let authored_assets = self.authored_asset_ids();
        let mut decomposition = BTreeMap::new();
        let mut containment = BTreeSet::new();
        let authored_histories = self
            .ifc_records
            .iter()
            .filter(|record| record.entity == "IfcPerformanceHistory")
            .filter_map(AuthoredRecord::authored_global_id)
            .collect::<BTreeSet<_>>();
        let authored_tasks = self
            .relationships
            .iter()
            .any(|r| r.kind == RelationshipKind::AssignsProductsToTask)
            .then(|| {
                self.ifc_records
                    .iter()
                    .filter(|record| record.entity == "IfcTask")
                    .filter_map(AuthoredRecord::authored_global_id)
                    .collect::<BTreeSet<_>>()
            });
        let raw_aware_endpoints = self
            .relationships
            .iter()
            .any(|r| {
                r.kind == RelationshipKind::GroupsByFactor
                    || r.kind.structural_connection_class().is_some()
            })
            .then(|| {
                endpoints
                    .iter()
                    .copied()
                    .chain(self.ifc_records.iter().filter_map(AuthoredRecord::authored_global_id))
                    .collect::<BTreeSet<_>>()
            });
        for (i, relation) in self.relationships.iter().enumerate() {
            let at = format!("relationships[{i}]");
            let endpoints = if relation.kind == RelationshipKind::GroupsByFactor {
                if relation.factor.is_none() {
                    return err(format!("{at}: groups_by_factor requires one explicit factor"));
                }
                raw_aware_endpoints
                    .as_ref()
                    .expect("raw-aware relationship endpoints")
            } else {
                if relation.factor.is_some() {
                    return err(format!("{at}.factor: only groups_by_factor accepts an authored factor"));
                }
                if let Some(class) = relation.kind.structural_connection_class() {
                    if relation.related_ids.len() != 1 {
                        return err(format!(
                            "{at}.related_ids: supply exactly one authored {class} GlobalId"
                        ));
                    }
                    raw_aware_endpoints
                        .as_ref()
                        .expect("raw-aware relationship endpoints")
                } else {
                    endpoints
                }
            };
            if matches!(
                relation.kind,
                RelationshipKind::Contains | RelationshipKind::References
            ) {
                opt_ifc_label_literal(relation.name.as_deref(), || format!("{at}.name"))?;
                crate::wide_properties::check_part21_text(
                    relation.description.as_deref(),
                    &format!("{at}.description"),
                )
                .map_err(ModelDataError::new)?;
            } else {
                if relation.name.is_some() {
                    return err(format!(
                        "{at}.name: only contains and references accept an authored spatial relationship name"
                    ));
                }
                if relation.description.is_some() {
                    return err(format!(
                        "{at}.description: only contains and references accept an authored spatial relationship description"
                    ));
                }
            }
            if relation.kind == RelationshipKind::AssignsProductsToTask {
                if !authored_tasks
                    .as_ref()
                    .is_some_and(|tasks| tasks.contains(relation.relating_id.as_str()))
                {
                    return err(format!(
                        "{at}.relating_id requires an authored IfcTask GlobalId; got '{}'",
                        relation.relating_id
                    ));
                }
                opt_ifc_label_literal(relation.operation.as_deref(), || {
                    format!("{at}.operation")
                })?;
            } else if relation.operation.is_some() {
                return err(format!(
                    "{at}.operation: only assigns_products_to_task accepts an authored operation"
                ));
            }
            if relation.kind != RelationshipKind::AssignsProductsToTask
                && relation.quantity_in_process_ref.is_some()
            {
                return err(format!(
                    "{at}.quantity_in_process_ref: only assigns_products_to_task accepts an authored process quantity"
                ));
            }
            if relation.kind != RelationshipKind::ConnectsStructuralMemberToPoint
                && relation.applied_condition_ref.is_some()
            {
                return err(format!(
                    "{at}.applied_condition_ref: only connects_structural_member_to_point accepts an authored point condition"
                ));
            }
            if relation.kind != RelationshipKind::ConnectsStructuralMemberToPoint
                && relation.condition_coordinate_system_ref.is_some()
            {
                return err(format!(
                    "{at}.condition_coordinate_system_ref: only connects_structural_member_to_point accepts an authored point condition frame"
                ));
            }
            if relation.kind != RelationshipKind::ConnectsStructuralMemberToCurve
                && relation.supported_length.is_some()
            {
                return err(format!(
                    "{at}.supported_length: only connects_structural_member_to_curve accepts an authored supported length"
                ));
            }
            if relation.kind.performance_history_target_class().is_some() {
                if !authored_histories.contains(relation.relating_id.as_str()) {
                    return err(format!(
                        "{at}.relating_id requires an authored IfcPerformanceHistory GlobalId; got '{}'",
                        relation.relating_id
                    ));
                }
            } else if relation.kind != RelationshipKind::AssignsProductsToTask
                && !(relation.kind == RelationshipKind::Groups
                    && authored_assets.contains(relation.relating_id.as_str()))
                && (relation.kind != RelationshipKind::AssignsToProduct
                    || !self.types.iter().any(|entry| {
                        !entry.id.is_empty() && entry.id == relation.relating_id
                    }))
            {
                check_reference(
                    endpoints,
                    &relation.relating_id,
                    &format!("{at}.relating_id"),
                )?;
            }
            check_members(
                endpoints,
                &relation.related_ids,
                &format!("{at}.related_ids"),
            )?;
            for related in &relation.related_ids {
                if *related == relation.relating_id {
                    return err(format!("{at} has the same object at both endpoints"));
                }
                if matches!(
                    relation.kind,
                    RelationshipKind::Aggregates
                        | RelationshipKind::Nests
                        | RelationshipKind::AdheresTo
                ) && decomposition
                    .insert(
                        (relation.kind, related.as_str()),
                        relation.relating_id.as_str(),
                    )
                    .is_some()
                {
                    return err(format!(
                        "{at} assigns '{related}' to a second parent of the same kind"
                    ));
                }
                if relation.kind == RelationshipKind::Contains && !containment.insert(related) {
                    return err(format!(
                        "{at}: '{related}' has more than one containment parent"
                    ));
                }
            }
        }
        for kind in [
            RelationshipKind::Aggregates,
            RelationshipKind::Nests,
            RelationshipKind::AdheresTo,
        ] {
            check_relation_cycles(
                &decomposition
                    .iter()
                    .filter_map(|(&(candidate, child), &parent)| {
                        (candidate == kind).then_some((child, parent))
                    })
                    .collect(),
                "decomposition",
            )?;
        }
        Ok(())
    }

    fn validate_surface_features(
        &self,
        objects: &BTreeMap<&str, &ObjectData>,
    ) -> Result<(), ModelDataError> {
        let mut bound = BTreeSet::new();
        for (i, relation) in self.relationships.iter().enumerate() {
            if relation.kind != RelationshipKind::AdheresTo {
                continue;
            }
            let at = format!("relationships[{i}]");
            connection_element(objects, &relation.relating_id, &format!("{at}.relating_id"))?;
            for id in &relation.related_ids {
                product_class(
                    objects,
                    id,
                    &["IfcSurfaceFeature"],
                    &format!("{at}.related_ids"),
                )?;
                bound.insert(id.as_str());
            }
        }
        for (i, object) in self.objects.iter().enumerate() {
            if object.ifc_class.as_deref() == Some("IfcSurfaceFeature")
                && object.id.as_deref().is_none_or(|id| !bound.contains(id))
            {
                return err(format!("objects[{i}]: IfcSurfaceFeature requires an authored id and one link in relationships with kind 'adheres_to'"));
            }
        }
        if bound.is_empty() {
            return Ok(());
        }
        for (i, relation) in self.relationships.iter().enumerate() {
            if relation.kind == RelationshipKind::Contains {
                if let Some(id) = relation
                    .related_ids
                    .iter()
                    .find(|id| bound.contains(id.as_str()))
                {
                    return err(format!("relationships[{i}]: IfcSurfaceFeature '{id}' cannot have direct spatial containment (IfcFeatureElement.NotContained)"));
                }
            }
        }
        // The native route already owns these subtype constraints. Leave
        // stand-alone generic EXPRESS records available for authored features.
        for (i, record) in self.ifc_records.iter().enumerate() {
            let field = match record.entity.as_str() {
                "IfcRelAdheresToElement" => "RelatedSurfaceFeatures",
                "IfcRelContainedInSpatialStructure" => "RelatedElements",
                _ => continue,
            };
            let conflict = record
                .fields
                .get(field)
                .and_then(serde_json::Value::as_array)
                .is_some_and(|members| {
                    members.iter().any(|member| {
                        member
                            .get("ref")
                            .and_then(serde_json::Value::as_str)
                            .is_some_and(|id| bound.contains(id))
                    })
                });
            if conflict {
                return err(format!("ifc_records[{i}]: {} conflicts with a native surface feature host or its required lack of spatial containment", record.entity));
            }
        }
        Ok(())
    }

    fn validate_projections(
        &self,
        objects: &BTreeMap<&str, &ObjectData>,
    ) -> Result<(), ModelDataError> {
        let mut parents = BTreeMap::new();
        for (i, projection) in self.projections.iter().enumerate() {
            let at = format!("projections[{i}]");
            let child = projection.projection_id.as_str();
            let host = projection.host_id.as_str();
            connection_element(objects, host, &format!("{at}.host_id"))?;
            product_class(
                objects,
                child,
                &["IfcProjectionElement"],
                &format!("{at}.projection_id"),
            )?;
            if child == host {
                return err(format!("{at}: the projection and host must be distinct"));
            }
            if parents.insert(child, host).is_some() {
                return err(format!("{at}: projection '{child}' already has a host"));
            }
            opt_ifc_label_literal(projection.name.as_deref(), || format!("{at}.name"))?;
        }
        for (i, object) in self.objects.iter().enumerate() {
            if object.ifc_class.as_deref() == Some("IfcProjectionElement")
                && object
                    .id
                    .as_deref()
                    .is_none_or(|id| !parents.contains_key(id))
            {
                return err(format!(
                    "objects[{i}]: IfcProjectionElement requires an authored id and one link in projections"
                ));
            }
        }
        if parents.is_empty() {
            return Ok(());
        }
        check_relation_cycles(&parents, "projection")?;

        for (i, relation) in self.relationships.iter().enumerate() {
            if relation.kind == RelationshipKind::Contains {
                if let Some(id) = relation
                    .related_ids
                    .iter()
                    .find(|id| parents.contains_key(id.as_str()))
                {
                    return err(format!(
                        "relationships[{i}]: IfcProjectionElement '{id}' cannot have direct spatial containment (IfcFeatureElement.NotContained)"
                    ));
                }
            }
        }
        // Keep the generic EXPRESS route available; check only records that
        // would contradict a new native projection already planned above.
        let ref_key = |value: &serde_json::Value| {
            value
                .get("ref")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|id| parents.contains_key(id))
        };
        for (i, record) in self.ifc_records.iter().enumerate() {
            let conflicting = match record.entity.as_str() {
                "IfcRelProjectsElement" => record
                    .fields
                    .get("RelatedFeatureElement")
                    .is_some_and(&ref_key),
                "IfcRelContainedInSpatialStructure" => record
                    .fields
                    .get("RelatedElements")
                    .and_then(serde_json::Value::as_array)
                    .is_some_and(|members| members.iter().any(&ref_key)),
                _ => false,
            };
            if conflicting {
                return err(format!(
                    "ifc_records[{i}]: {} conflicts with a native projection host or its required lack of spatial containment",
                    record.entity
                ));
            }
        }
        Ok(())
    }

    fn validate_voiding_feature_usage(
        &self,
        features: &BTreeSet<&str>,
    ) -> Result<(), ModelDataError> {
        if features.is_empty() {
            return Ok(());
        }
        for (i, opening) in self.openings.iter().enumerate() {
            if features.contains(opening.host_id.as_str()) {
                return err(format!(
                    "openings[{i}].host_id: IfcFeatureElementSubtraction.HasNoSubtraction"
                ));
            }
            if features.contains(opening.id.as_str()) {
                let field = if opening.filling.is_some() {
                    Some("filling")
                } else if opening.fillings.as_ref().is_some_and(|values| !values.is_empty()) {
                    Some("fillings")
                } else {
                    None
                };
                if let Some(field) = field {
                    return err(format!(
                        "openings[{i}].{field}: IfcRelFillsElement.RelatingOpeningElement requires IfcOpeningElement"
                    ));
                }
            }
            if opening
                .filling
                .as_ref()
                .is_some_and(|f| features.contains(f.id.as_str()))
            {
                return err(format!(
                    "openings[{i}].filling.id: IfcFeatureElementSubtraction.IsNotFilling"
                ));
            }
            for (j, filling) in opening.fillings.iter().flatten().enumerate() {
                if features.contains(filling.id.as_str()) {
                    return err(format!(
                        "openings[{i}].fillings[{j}].id: IfcFeatureElementSubtraction.IsNotFilling"
                    ));
                }
            }
        }
        for (i, relation) in self.relationships.iter().enumerate() {
            if relation.kind == RelationshipKind::Contains
                && relation.related_ids.iter().any(|id| features.contains(id.as_str()))
            {
                return err(format!(
                    "relationships[{i}]: IfcFeatureElement.NotContained"
                ));
            }
        }

        // Raw-only records stay available. Check only a contradiction
        // involving an occurrence that uses the new native feature path.
        let feature_ref = |value: &serde_json::Value| {
            value
                .get("ref")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|id| features.contains(id))
        };
        for (i, record) in self.ifc_records.iter().enumerate() {
            let at = |field: &str| format!("ifc_records[{i}].fields.{field}");
            let forbidden: &[(&str, &str)] = match record.entity.as_str() {
                "IfcRelVoidsElement" => &[
                    ("RelatingBuildingElement", "IfcFeatureElementSubtraction.HasNoSubtraction"),
                    ("RelatedOpeningElement", "native feature must have one authored voids relationship"),
                ],
                "IfcRelFillsElement" => &[
                    ("RelatingOpeningElement", "IfcRelFillsElement.RelatingOpeningElement requires IfcOpeningElement"),
                    ("RelatedBuildingElement", "IfcFeatureElementSubtraction.IsNotFilling"),
                ],
                _ => &[],
            };
            for &(field, why) in forbidden {
                if record.fields.get(field).is_some_and(&feature_ref) {
                    return err(format!("{}: {why}", at(field)));
                }
            }
            if record.entity == "IfcRelContainedInSpatialStructure"
                && record
                    .fields
                    .get("RelatedElements")
                    .and_then(serde_json::Value::as_array)
                    .is_some_and(|members| members.iter().any(&feature_ref))
            {
                return err(format!(
                    "{}: IfcFeatureElement.NotContained",
                    at("RelatedElements")
                ));
            }
        }
        Ok(())
    }

    fn validate_geometry_references(
        &self,
        objects: &BTreeMap<&str, &ObjectData>,
    ) -> Result<(), ModelDataError> {
        for layer in &self.presentation_layers {
            label(&layer.name, "presentation_layers[].name")?;
            opt_label(&layer.identifier, "presentation_layers[].identifier")?;
            unique_members(&layer.product_ids, "presentation_layers[].product_ids")?;
            for id in &layer.product_ids {
                product_class(objects, id, &[], "presentation_layers[].product_ids")?;
            }
        }

        let voiding_features = objects
            .iter()
            .filter_map(|(&id, object)| {
                (object.ifc_class.as_deref() == Some("IfcVoidingFeature")).then_some(id)
            })
            .collect::<BTreeSet<_>>();
        self.validate_voiding_feature_usage(&voiding_features)?;

        let mut host_targets = BTreeSet::new();
        let mut fill_targets = BTreeSet::new();
        for (opening_index, opening) in self.openings.iter().enumerate() {
            if !voiding_features.contains(opening.id.as_str()) {
                product_class(
                    objects,
                    &opening.id,
                    &["IfcOpeningElement"],
                    "openings[].id",
                )?;
            }
            // IFC4X3_ADD2 IfcRelVoidsElement.RelatingBuildingElement is IfcElement.
            connection_element(objects, &opening.host_id, "openings[].host_id")?;
            if opening.id == opening.host_id || !host_targets.insert(&opening.id) {
                return err("an opening requires one distinct host");
            }
            opt_ifc_label_literal(opening.voids_name.as_deref(), || {
                format!("openings[{opening_index}].voids_name")
            })?;
            if let Some(filling) = &opening.filling {
                // IfcRelFillsElement.RelatedBuildingElement has the same type.
                connection_element(objects, &filling.id, "openings[].filling.id")?;
                opt_ifc_label_literal(filling.name.as_deref(), || {
                    format!("openings[{opening_index}].filling.name")
                })?;
                if filling.id == opening.id
                    || filling.id == opening.host_id
                    || !fill_targets.insert(filling.id.as_str())
                {
                    return err("a filling requires one distinct opening");
                }
            }
            for (filling_index, filling) in opening.fillings.iter().flatten().enumerate() {
                let path = format!("openings[{opening_index}].fillings[{filling_index}].id");
                connection_element(objects, &filling.id, &path)?;
                opt_ifc_label_literal(filling.name.as_deref(), || {
                    format!("openings[{opening_index}].fillings[{filling_index}].name")
                })?;
                if filling.id == opening.id || filling.id == opening.host_id {
                    return err(format!(
                        "{path}: a filling must be distinct from its opening and host"
                    ));
                }
                if !fill_targets.insert(filling.id.as_str()) {
                    return err(format!(
                        "{path}: a filling can fill at most one opening (IfcElement.FillsVoids)"
                    ));
                }
            }
        }

        // IfcElement.FillsVoids is SET [0:1]. Both native forms reserve
        // the filler. Validate only raw links that conflict with those targets.
        if !fill_targets.is_empty() {
            for (index, record) in self.ifc_records.iter().enumerate() {
                if record.entity == "IfcRelFillsElement"
                    && record
                        .fields
                        .get("RelatedBuildingElement")
                        .and_then(|value| value.get("ref"))
                        .and_then(serde_json::Value::as_str)
                        .is_some_and(|id| fill_targets.contains(id))
                {
                    return err(format!(
                        "ifc_records[{index}].fields.RelatedBuildingElement: conflicts with a native filling (IfcElement.FillsVoids)"
                    ));
                }
            }
        }

        let mut boundaries = BTreeMap::new();
        for (index, boundary) in self.space_boundaries.iter().enumerate() {
            if let Some(reference) = &boundary.connection_geometry_ref {
                let at = format!("space_boundaries[{index}].connection_geometry_ref");
                if reference.r#ref.trim().is_empty() {
                    return err(format!("{at}.ref requires a nonblank key"));
                }
                if !matches!(
                    boundary.level,
                    Some(crate::SpaceBoundaryLevel::First | crate::SpaceBoundaryLevel::Second)
                ) {
                    return err(format!("{at} requires explicit level: first or second"));
                }
                if boundary.polygon.is_some()
                    || boundary.normal.is_some()
                    || boundary.surface_on_related_element.is_some()
                {
                    return err(format!(
                        "{at} cannot combine with polygon, normal or surface_on_related_element"
                    ));
                }
            }
            product_class(
                objects,
                &boundary.space_id,
                &["IfcSpace", "IfcExternalSpatialElement"],
                "space_boundaries[].space_id",
            )?;
            product_class(
                objects,
                &boundary.element_id,
                &[],
                "space_boundaries[].element_id",
            )?;
            if let Some(polygon) = &boundary.polygon {
                if polygon.len() < 3 {
                    return err("space_boundaries[].polygon requires at least three points");
                }
                for point in polygon {
                    finite(point, "space_boundaries[].polygon")?;
                }
            }
            if let Some(normal) = &boundary.normal {
                finite(normal, "space_boundaries[].normal")?;
                if *normal == [0.0; 3] {
                    return err("space_boundaries[].normal cannot be zero");
                }
                if boundary.polygon.is_none() {
                    return err("space_boundaries[].normal has no polygon to orient");
                }
            }
            if let Some(surface) = &boundary.surface_on_related_element {
                const PATH: &str = "space_boundaries[].surface_on_related_element";
                if boundary.polygon.is_none() {
                    return err(format!("{PATH} requires the space-local polygon"));
                }
                if surface.polygon.len() < 3 {
                    return err(format!("{PATH}.polygon requires at least three points"));
                }
                for point in &surface.polygon {
                    finite(point, &format!("{PATH}.polygon"))?;
                }
                if let Some(normal) = &surface.normal {
                    finite(normal, &format!("{PATH}.normal"))?;
                    if *normal == [0.0; 3] {
                        return err(format!("{PATH}.normal cannot be zero"));
                    }
                }
            }
            if !boundary.id.is_empty() {
                boundaries.insert(boundary.id.as_str(), boundary);
            }
        }
        let mut parents = BTreeMap::new();
        let mut incoming = BTreeSet::new();
        for boundary in &self.space_boundaries {
            if let Some(id) = &boundary.corresponding_id {
                if !boundaries.contains_key(id.as_str()) {
                    return err(format!(
                        "corresponding_id references unknown boundary '{id}'"
                    ));
                }
                if boundary.id == *id || !incoming.insert(id.as_str()) {
                    return err(format!("Corresponds permits at most one incoming reference to another boundary; got '{id}'"));
                }
                if boundary.level_type == Some(crate::BoundaryType::TwoB) {
                    return err("a Type 2b boundary cannot have a corresponding boundary");
                }
            }
            if let Some(id) = &boundary.parent_boundary_id {
                if !boundaries.contains_key(id.as_str()) {
                    return err(format!(
                        "parent_boundary_id references unknown boundary '{id}'"
                    ));
                }
                if !boundary.id.is_empty() {
                    parents.insert(boundary.id.as_str(), id.as_str());
                }
            }
        }
        check_relation_cycles(&parents, "boundary parent")
    }

    /// Resolve an explicitly selected native wall, slab, or plate type and ordinary set.
    /// A matching list of layer values does not establish the set's identity.
    pub(crate) fn selected_positioned_type_layers(
        &self,
        assignment: &WholeLayerAssignment,
        class: &str,
    ) -> Result<Option<&WholeLayerAssignment>, ModelDataError> {
        let Some(from) = assignment.from_type_id.as_deref() else {
            return Ok(None);
        };
        let at = "layer_assignments[].from_type_id";
        let Some(LayerAssignmentTarget::Occurrence(occurrence)) = assignment.target() else {
            return err(format!("{at}: requires an occurrence element_id"));
        };
        let expected_type = match class {
            "IfcWall" => "IfcWallType",
            "IfcSlab" => "IfcSlabType",
            "IfcPlate" => "IfcPlateType",
            _ => return err(format!("{at}: requires an IfcWall, IfcSlab, or IfcPlate occurrence")),
        };
        let selected = self.types.iter().find(|row| row.id == from && !row.id.is_empty())
            .ok_or_else(|| ModelDataError::new(format!("{at}: unknown authored type '{from}'")))?;
        if !selected.ifc_class.eq_ignore_ascii_case(expected_type) {
            return err(format!("{at}: '{from}' requires an authored {expected_type}"));
        }
        if !selected.occurrence_ids.iter().any(|id| id == occurrence)
            || self.types.iter().any(|row| row.id != from && row.occurrence_ids.iter().any(|id| id == occurrence))
        {
            return err(format!("{at}: occurrence '{occurrence}' requires a single native type binding to '{from}'"));
        }
        let mut sources = self.layer_assignments.iter().filter(|row| {
            matches!(row.target(), Some(LayerAssignmentTarget::ElementType(id)) if id == from)
                && row.from_type_id.is_none()
        });
        let source = sources.next().ok_or_else(|| ModelDataError::new(format!(
            "{at}: '{from}' requires an ordinary authored type layer set"
        )))?;
        if sources.next().is_some() {
            return err(format!("{at}: '{from}' has multiple authored type layer sets"));
        }
        Ok(Some(source))
    }

    fn validate_material_data(
        &self,
        objects: &BTreeMap<&str, &ObjectData>,
    ) -> Result<(), ModelDataError> {
        let mut keys = BTreeSet::new();
        for (i, material) in self.materials.iter().enumerate() {
            label(&material.key, "materials[].key")?;
            if !keys.insert(material.key.as_str()) {
                return err(format!("duplicate material key '{}'", material.key));
            }
            label(&material.name, "materials[].name")?;
            opt_ifc_label_literal(material.category.as_deref(), || {
                format!("materials[{i}].category")
            })?;
            if let Some(sets) = &material.property_sets {
                let path = format!("materials[{i}]");
                crate::whole_materials::validate_property_set_merges(material, &path).map_err(
                    |error| match error {
                        crate::ExportError::Manifest(message)
                        | crate::ExportError::Geometry(message) => ModelDataError::new(message),
                    },
                )?;
                for (j, set) in sets.iter().enumerate() {
                    set.validate(&format!("{path}.property_sets[{j}]"))
                        .map_err(ModelDataError::new)?;
                }
            }
            for (field, value) in [
                (
                    "materials[].mass_density_kg_m3",
                    material.mass_density_kg_m3,
                ),
                (
                    "materials[].thermal_conductivity_w_m_k",
                    material.thermal_conductivity_w_m_k,
                ),
                (
                    "materials[].specific_heat_capacity_j_kg_k",
                    material.specific_heat_capacity_j_kg_k,
                ),
            ] {
                if let Some(value) = value {
                    finite(&[value], field)?;
                }
            }
        }
        let mut associated_material = BTreeSet::new();
        for assignment in &self.material_assignments {
            product_class(
                objects,
                &assignment.element_id,
                &[],
                "material_assignments[].element_id",
            )?;
            check_reference(
                &keys,
                &assignment.material_key,
                "material_assignments[].material_key",
            )?;
            if !associated_material.insert(assignment.element_id.as_str()) {
                return err("an occurrence can have only one physical material assignment");
            }
        }
        let mut shared_layer_occurrences = BTreeSet::new();
        let mut shared_layer_types = BTreeSet::new();
        for (i, assignment) in self.layer_assignments.iter().enumerate() {
            let at = format!("layer_assignments[{i}]");
            match assignment.target() {
                Some(LayerAssignmentTarget::Occurrence(id)) => {
                    if !associated_material.insert(id) {
                        return err("an occurrence can have only one physical material assignment");
                    }
                    product_class(objects, id, &[], "layer_assignments[].element_id")?;
                }
                Some(LayerAssignmentTarget::ElementType(id)) => {
                    if id.is_empty() || !self.types.iter().any(|entry| entry.id == id) {
                        return err(format!("{at}.type_id: unknown authored type '{id}'"));
                    }
                    for (field, present) in [
                        ("axis", assignment.axis.is_some()),
                        ("sense", assignment.sense.is_some()),
                        ("offset", assignment.offset.is_some()),
                        ("wall_axis", assignment.wall_axis.is_some()),
                        ("reference_extent", assignment.reference_extent.is_some()),
                    ] {
                        if present {
                            return err(format!(
                                "{at}.{field}: type_id accepts only an unpositioned IfcMaterialLayerSet"
                            ));
                        }
                    }
                    for (layer, value) in assignment.layers.iter().enumerate() {
                        if value.offsets.is_some() {
                            return err(format!(
                                "{at}.layers[{layer}].offsets: type_id accepts only ordinary unpositioned layers"
                            ));
                        }
                    }
                }
                None => return err(format!("{at}: supply exactly one of element_id or type_id")),
            }
            if let Some(from) = assignment.from_type_id.as_deref() {
                let Some(LayerAssignmentTarget::Occurrence(occurrence)) = assignment.target() else {
                    return err(format!("{at}.from_type_id requires an occurrence element_id"));
                };
                product_class(
                    objects,
                    occurrence,
                    &["IfcWall", "IfcSlab", "IfcPlate"],
                    &format!("{at}.element_id"),
                )?;
                let class = objects[occurrence].ifc_class.as_deref()
                    .expect("checked occurrence class");
                if !assignment.layers.is_empty() || assignment.name.is_some() || assignment.description.is_some() {
                    return err(format!("{at}.from_type_id cannot combine with literal layers, name, or description"));
                }
                let (axis, label) = if class == "IfcWall" {
                    (LayerAxis::Axis2, "AXIS2")
                } else {
                    (LayerAxis::Axis3, "AXIS3")
                };
                if assignment.axis != Some(axis) || assignment.sense.is_none() || assignment.offset.is_none() {
                    return err(format!("{at}.from_type_id requires {label}, sense and offset"));
                }
                if axis == LayerAxis::Axis3 && assignment.wall_axis.is_some() {
                    return err(format!("{at}.wall_axis applies only to wall AXIS2 usage"));
                }
                self.selected_positioned_type_layers(assignment, class)?;
                shared_layer_occurrences.insert(occurrence);
                shared_layer_types.insert(from);
            }
            opt_label(&assignment.name, "layer_assignments[].name")?;
            match (assignment.axis, assignment.sense, assignment.offset) {
                (None, None, None) if assignment.wall_axis.is_none() => {}
                (Some(_), Some(_), Some(offset)) => {
                    finite(&[offset], "layer_assignments[].offset")?
                }
                _ => return err("material layer usage requires axis, sense and offset together"),
            }
            if let Some(axis) = &assignment.wall_axis {
                finite(axis, "layer_assignments[].wall_axis")?;
                if axis[0] >= axis[1] {
                    return err("layer_assignments[].wall_axis requires an increasing interval");
                }
            }
            if assignment.layers.is_empty() && assignment.from_type_id.is_none() {
                return err("layer_assignments[].layers cannot be empty");
            }
            for layer in &assignment.layers {
                if let Some(key) = &layer.material_key {
                    check_reference(&keys, key, "layer_assignments[].layers[].material_key")?;
                    if matches!(layer.kind, Some(LayerKind::AirGap | LayerKind::Ventilated)) {
                        return err("an air-gap layer must omit material_key");
                    }
                }
                nonnegative(layer.thickness, "layer_assignments[].layers[].thickness")?;
                opt_label(&layer.name, "layer_assignments[].layers[].name")?;
            }
        }
        if !shared_layer_occurrences.is_empty() {
            for id in self.material_constituent_sets.iter().flat_map(|set| &set.object_ids)
                .chain(self.material_profile_sets.iter().flat_map(|set| &set.object_ids))
            {
                if shared_layer_types.contains(id.as_str()) {
                    return err(format!("layer_assignments[].from_type_id: '{id}' has a conflicting native material assignment"));
                }
            }
            for (record_index, record) in self.ifc_records.iter().enumerate() {
                let material = record.entity.eq_ignore_ascii_case("IfcRelAssociatesMaterial");
                let typed = record.entity.eq_ignore_ascii_case("IfcRelDefinesByType");
                if !(material || typed) {
                    continue;
                }
                let targets = record.fields.get("RelatedObjects")
                    .and_then(serde_json::Value::as_array).into_iter().flatten();
                for id in targets.filter_map(|row| row.get("ref").and_then(serde_json::Value::as_str)) {
                    if shared_layer_occurrences.contains(id) || (material && shared_layer_types.contains(id)) {
                        return err(format!(
                            "layer_assignments[].from_type_id: '{id}' overlaps ifc_records[{record_index}].fields.RelatedObjects on authored raw {}",
                            record.entity
                        ));
                    }
                }
            }
        }
        let authored_types: BTreeSet<_> = self
            .types
            .iter()
            .filter_map(|item| (!item.id.is_empty()).then_some(item.id.as_str()))
            .collect();
        for (i, set) in self.material_constituent_sets.iter().enumerate() {
            let path = format!("material_constituent_sets[{i}]");
            opt_ifc_label_literal(set.name.as_deref(), || format!("{path}.name"))?;
            if set.object_ids.is_empty() && set.relationship_id.is_some() {
                return err(format!("{path}.relationship_id requires object_ids"));
            }
            let mut targets = BTreeSet::new();
            for guid in &set.object_ids {
                if !objects.contains_key(guid.as_str()) && !authored_types.contains(guid.as_str()) {
                    return err(format!(
                        "{path}.object_ids: unknown authored object or type '{guid}'"
                    ));
                }
                if !targets.insert(guid) {
                    return err(format!("{path}.object_ids: duplicate target '{guid}'"));
                }
            }
            if let Some(constituents) = &set.constituents {
                if constituents.is_empty() {
                    return err(format!("{path}.constituents cannot be empty when supplied"));
                }
                for (j, constituent) in constituents.iter().enumerate() {
                    let at = format!("{path}.constituents[{j}]");
                    check_reference(
                        &keys,
                        &constituent.material_key,
                        &format!("{at}.material_key"),
                    )?;
                    opt_ifc_label_literal(constituent.name.as_deref(), || format!("{at}.name"))?;
                    opt_ifc_label_literal(constituent.category.as_deref(), || {
                        format!("{at}.category")
                    })?;
                    if constituent
                        .fraction
                        .is_some_and(|value| !(0.0..=1.0).contains(&value))
                    {
                        return err(format!("{at}.fraction must be in [0, 1]"));
                    }
                }
            }
        }
        let mut profile_set_keys = BTreeSet::new();
        for (i, set) in self.material_profile_sets.iter().enumerate() {
            let Some(key) = set.key.as_deref() else {
                continue;
            };
            let at = format!("material_profile_sets[{i}].key");
            if key.trim().is_empty() {
                return err(format!("{at}: requires a nonblank key"));
            }
            if !profile_set_keys.insert(key) {
                return err(format!("{at}: duplicate authored profile set key '{key}'"));
            }
        }
        for (i, set) in self.material_profile_sets.iter().enumerate() {
            let path = format!("material_profile_sets[{i}]");
            opt_ifc_label_literal(set.name.as_deref(), || format!("{path}.name"))?;
            if set.object_ids.is_empty() && set.relationship_id.is_some() {
                return err(format!("{path}.relationship_id requires object_ids"));
            }
            let mut targets = BTreeSet::new();
            for guid in &set.object_ids {
                if !objects.contains_key(guid.as_str()) && !authored_types.contains(guid.as_str()) {
                    return err(format!(
                        "{path}.object_ids: unknown authored object or type '{guid}'"
                    ));
                }
                if !targets.insert(guid) {
                    return err(format!("{path}.object_ids: duplicate target '{guid}'"));
                }
            }
            if set
                .composite_profile
                .as_ref()
                .is_some_and(|reference| reference.r#ref.trim().is_empty())
            {
                return err(format!(
                    "{path}.composite_profile.ref requires a nonblank key"
                ));
            }
            if set.profiles.is_empty() {
                return err(format!("{path}.profiles cannot be empty"));
            }
            for (j, profile) in set.profiles.iter().enumerate() {
                let at = format!("{path}.profiles[{j}]");
                if profile.profile.r#ref.trim().is_empty() {
                    return err(format!("{at}.profile.ref requires a nonblank key"));
                }
                if let Some(key) = &profile.material_key {
                    check_reference(&keys, key, &format!("{at}.material_key"))?;
                }
                if let Some(values) = profile.offset_values {
                    finite(&values, &format!("{at}.offset_values"))?;
                }
                opt_ifc_label_literal(profile.name.as_deref(), || format!("{at}.name"))?;
                opt_ifc_label_literal(profile.category.as_deref(), || format!("{at}.category"))?;
                if profile
                    .priority
                    .is_some_and(|value| !(0..=100).contains(&value))
                {
                    return err(format!(
                        "{at}.priority: IfcMaterialProfile.NormalizedPriority requires [0, 100]"
                    ));
                }
            }
            if let Some(usages) = &set.usages {
                let has_offsets = set
                    .profiles
                    .iter()
                    .any(|profile| profile.offset_values.is_some());
                for (j, usage) in usages.iter().enumerate() {
                    let at = format!("{path}.usages[{j}]");
                    if usage.object_ids.is_empty() {
                        return err(format!("{at}.object_ids: IfcMaterialUsageDefinition.AssociatedTo requires at least one occurrence target"));
                    }
                    let mut targets = BTreeSet::new();
                    for guid in &usage.object_ids {
                        if authored_types.contains(guid.as_str()) {
                            return err(format!("{at}.object_ids: material profile usage requires occurrence targets; '{guid}' is a reusable type"));
                        }
                        if !objects.contains_key(guid.as_str()) {
                            return err(format!(
                                "{at}.object_ids: unknown authored occurrence '{guid}'"
                            ));
                        }
                        if !targets.insert(guid) {
                            return err(format!("{at}.object_ids: duplicate target '{guid}'"));
                        }
                    }
                    if usage.cardinal_point.is_some_and(|point| point <= 0) {
                        return err(format!("{at}.cardinal_point: IfcCardinalPointReference.GreaterThanZero requires a positive integer"));
                    }
                    if let Some(key) = usage.end_profile_set_key.as_deref() {
                        if !profile_set_keys.contains(key) {
                            return err(format!(
                                "{at}.end_profile_set_key: unknown authored profile set '{key}'"
                            ));
                        }
                    } else if usage.cardinal_end_point.is_some() {
                        return err(format!(
                            "{at}.cardinal_end_point: requires end_profile_set_key"
                        ));
                    }
                    if usage.cardinal_end_point.is_some_and(|point| point <= 0) {
                        return err(format!("{at}.cardinal_end_point: IfcCardinalPointReference.GreaterThanZero requires a positive integer"));
                    }
                    match usage.reference_extent {
                        Some(extent) if !extent.is_finite() || extent <= 0.0 => {
                            return err(format!("{at}.reference_extent: IfcPositiveLengthMeasure requires a finite positive length"));
                        }
                        None if has_offsets => {
                            return err(format!("{at}.reference_extent is required by IfcMaterialProfileSetUsage for a set with offsets"));
                        }
                        _ => {}
                    }
                }
            }
        }
        let mut curtain_thermal_targets = BTreeSet::new();
        for (i, thermal) in self.element_thermal.iter().enumerate() {
            if thermal.common.is_none() && thermal.glazing.is_none() {
                return err("element_thermal[] requires common or glazing data");
            }
            if let Some(common) = &thermal.common {
                product_class(
                    objects,
                    &thermal.element_id,
                    &[
                        "IfcWall", "IfcSlab", "IfcRoof", "IfcWindow", "IfcDoor", "IfcCurtainWall",
                    ],
                    "element_thermal[].element_id",
                )?;
                finite(
                    &[common.u_value_w_m2_k],
                    "element_thermal[].common.u_value_w_m2_k",
                )?;
                if objects.get(thermal.element_id.as_str()).and_then(|o| o.ifc_class.as_deref())
                    == Some("IfcCurtainWall")
                    && !curtain_thermal_targets.insert(thermal.element_id.as_str())
                {
                    return err(format!("element_thermal[{i}].common: duplicate {CURTAIN_WALL_COMMON_PSET} for curtain wall '{}' (IfcObject.UniquePropertySetNames)", thermal.element_id));
                }
            }
            if let Some(glazing) = &thermal.glazing {
                product_class(
                    objects,
                    &thermal.element_id,
                    &["IfcWindow", "IfcDoor"],
                    "element_thermal[].element_id",
                )?;
                let values = [
                    glazing.shgc,
                    glazing.visible_light_transmittance,
                    glazing.solar_transmittance,
                ];
                if values.iter().all(Option::is_none) {
                    return err("element_thermal[].glazing requires at least one optical measure");
                }
                if values
                    .into_iter()
                    .flatten()
                    .any(|value| !(0.0..=1.0).contains(&value))
                {
                    return err("element_thermal[].glazing ratios must be in [0, 1]");
                }
            }
        }
        self.validate_curtain_wall_thermal_property_ownership(&curtain_thermal_targets)?;
        Ok(())
    }

    fn validate_curtain_wall_thermal_property_ownership(
        &self,
        targets: &BTreeSet<&str>,
    ) -> Result<(), ModelDataError> {
        if targets.is_empty() {
            return Ok(());
        }
        // IfcObject.UniquePropertySetNames applies to occurrence definitions,
        // not to separate occurrences or the related IfcCurtainWallType.
        for (i, set) in self.property_sets.iter().enumerate() {
            if set.name == CURTAIN_WALL_COMMON_PSET && set.object_ids.iter().any(|id| targets.contains(id.as_str())) {
                return err(format!("property_sets[{i}].name: {CURTAIN_WALL_COMMON_PSET} is already authored by element_thermal on an assigned occurrence (IfcObject.UniquePropertySetNames)"));
            }
        }
        let aliases: BTreeSet<_> = self.ifc_records.iter()
            .filter(|r| r.entity == "IfcPropertySet"
                && r.fields.get("Name").and_then(serde_json::Value::as_str) == Some(CURTAIN_WALL_COMMON_PSET))
            .flat_map(|r| r.key.as_deref().into_iter().chain(r.authored_global_id()))
            .collect();
        if aliases.is_empty() {
            return Ok(());
        }
        fn reference(v: &serde_json::Value) -> Option<&str> {
            v.get("ref").and_then(serde_json::Value::as_str)
        }
        for (i, link) in self.ifc_records.iter().enumerate().filter(|(_, r)| r.entity == "IfcRelDefinesByProperties") {
            if !link.fields.get("RelatedObjects").and_then(serde_json::Value::as_array).is_some_and(|members|
                members.iter().filter_map(reference).any(|id| targets.contains(id))
            ) {
                continue;
            }
            let Some(definition) = link.fields.get("RelatingPropertyDefinition") else { continue; };
            let definitions = if definition.get("as").and_then(serde_json::Value::as_str) == Some("IfcPropertySetDefinitionSet") {
                definition.get("value").and_then(serde_json::Value::as_array).map(Vec::as_slice).unwrap_or_default()
            } else {
                std::slice::from_ref(definition)
            };
            if definitions.iter().filter_map(reference).any(|id| aliases.contains(id)) {
                return err(format!("ifc_records[{i}].fields.RelatingPropertyDefinition: {CURTAIN_WALL_COMMON_PSET} is already authored by element_thermal on an assigned occurrence (IfcObject.UniquePropertySetNames)"));
            }
        }
        Ok(())
    }

    fn validate_additional_data(
        &self,
        endpoints: &BTreeSet<&str>,
        objects: &BTreeMap<&str, &ObjectData>,
    ) -> Result<(), ModelDataError> {
        for (i, data) in self.types.iter().enumerate() {
            if let Some(lining) = &data.door_lining {
                let at = format!("types[{i}].door_lining");
                if data.ifc_class != "IfcDoorType" {
                    return err(format!(
                        "{at}: IfcDoorLiningProperties.WR35 requires IfcDoorType"
                    ));
                }
                opt_ifc_label_literal(lining.name.as_deref(), || format!("{at}.name"))?;
                lining.validate(&at).map_err(ModelDataError::new)?;
            }
            entity_name(&data.ifc_class, "types[].ifc_class")?;
            if let Some(aspects) = data
                .body_map_shape_aspects
                .as_deref()
                .filter(|aspects| !aspects.is_empty())
            {
                let at = format!("types[{i}].body_map_shape_aspects");
                if !data.ifc_class.eq_ignore_ascii_case("IfcWindowType") {
                    return err(format!("{at} requires a native IfcWindowType"));
                }
                if data.body_map_from_occurrence.is_none() {
                    return err(format!("{at} requires body_map_from_occurrence"));
                }
                for (j, aspect) in aspects.iter().enumerate() {
                    if aspect.r#ref.trim().is_empty() {
                        return err(format!("{at}[{j}].ref must not be blank"));
                    }
                }
            }
            if let Some(selected) = &data.body_map_from_occurrence {
                let at = format!("types[{i}].body_map_from_occurrence");
                let supported = [
                    "IfcDoorType",
                    "IfcWindowType",
                    "IfcBeamType",
                    "IfcColumnType",
                    "IfcSlabType",
                    "IfcRoofType",
                    "IfcRailingType",
                    "IfcSanitaryTerminalType",
                    "IfcShadingDeviceType",
                    "IfcAirTerminalType",
                    "IfcTankType",
                    "IfcPipeFittingType",
                    "IfcElementAssemblyType",
                    "IfcDuctFittingType",
                    "IfcDuctSegmentType",
                    "IfcPipeSegmentType",
                    "IfcHeatExchangerType",
                    "IfcFlowMeterType",
                    "IfcSpatialZoneType",
                    "IfcSpaceType",
                ];
                if !supported
                    .iter()
                    .any(|class| data.ifc_class.eq_ignore_ascii_case(class))
                {
                    return err(format!(
                        "{at}: only {} support this Body map binding",
                        supported.join(", ")
                    ));
                }
                if !data.occurrence_ids.contains(selected) {
                    return err(format!(
                        "{at}: '{selected}' must be an authored member of occurrence_ids"
                    ));
                }
            }
            label(&data.name, "types[].name")?;
            opt_ifc_label_literal(data.tag.as_deref(), || format!("types[{i}].tag"))?;
            object_type(&data.predefined_type, &data.element_type, "types[]")?;
            opt_label(&data.long_name, "types[].long_name")?;
            check_user_enum(
                &data.operation_type,
                &data.user_defined_operation_type,
                "types[].operation_type",
            )?;
            if !data.occurrence_ids.is_empty() {
                check_members(endpoints, &data.occurrence_ids, "types[].occurrence_ids")?;
            } else if !data.relationship_id.is_empty() {
                return err("types[].relationship_id has no occurrences to relate");
            }
        }
        for data in &self.classifications {
            label(&data.system, "classifications[].system")?;
            label(&data.identification, "classifications[].identification")?;
            for (field, value) in [
                ("classifications[].source", &data.source),
                ("classifications[].edition", &data.edition),
                ("classifications[].name", &data.name),
                ("classifications[].location", &data.location),
            ] {
                opt_label(value, field)?;
            }
            check_members(endpoints, &data.object_ids, "classifications[].object_ids")?;
        }
        for (i, data) in self.quantities.iter().enumerate() {
            label(&data.name, "quantities[].name")?;
            opt_ifc_label_literal(data.method_of_measurement.as_deref(), || {
                format!("quantities[{i}].method_of_measurement")
            })?;
            check_members(endpoints, &data.object_ids, "quantities[].object_ids")?;
            let at = format!("quantities[{i}]");
            if data.quantities.is_empty() && data.complex_quantities.is_empty() {
                return err(format!(
                    "{at}: IFC element quantity needs at least one simple quantity or group"
                ));
            }
            let mut names = BTreeSet::new();
            validate_simple_quantities(&data.quantities, &mut names, &format!("{at}.quantities"))?;
            for (j, group) in data.complex_quantities.iter().enumerate() {
                let at = format!("{at}.complex_quantities[{j}]");
                label(&group.name, &format!("{at}.name"))?;
                if !names.insert(&group.name) {
                    return err(format!("{at}: duplicate quantity name '{}'", group.name));
                }
                opt_ifc_label_literal(Some(group.discrimination.as_str()), || {
                    format!("{at}.discrimination")
                })?;
                opt_ifc_label_literal(group.quality.as_deref(), || format!("{at}.quality"))?;
                opt_ifc_label_literal(group.usage.as_deref(), || format!("{at}.usage"))?;
                if group.quantities.is_empty() {
                    return err(format!(
                        "{at}.quantities: IFC complex quantity needs at least one member"
                    ));
                }
                validate_simple_quantities(
                    &group.quantities,
                    &mut BTreeSet::new(),
                    &format!("{at}.quantities"),
                )?;
            }
        }
        if let Some(data) = &self.georeferencing {
            label(
                &data.projected_crs.name,
                "georeferencing.projected_crs.name",
            )?;
            for (field, value) in [
                ("geodetic_datum", &data.projected_crs.geodetic_datum),
                ("vertical_datum", &data.projected_crs.vertical_datum),
                ("map_projection", &data.projected_crs.map_projection),
                ("map_zone", &data.projected_crs.map_zone),
                ("map_unit", &data.projected_crs.map_unit),
            ] {
                opt_label(value, &format!("georeferencing.projected_crs.{field}"))?;
            }
            let conversion = &data.map_conversion;
            finite(
                &[
                    conversion.eastings,
                    conversion.northings,
                    conversion.orthogonal_height,
                ],
                "georeferencing.map_conversion",
            )?;
            match (conversion.x_axis_abscissa, conversion.x_axis_ordinate) {
                (None, None) => {}
                (Some(x), Some(y)) if x.is_finite() && y.is_finite() && (x != 0.0 || y != 0.0) => {}
                _ => return err("georeferencing.map_conversion requires both axis components and a nonzero direction"),
            }
            if let Some(scale) = conversion.scale {
                positive(scale, "georeferencing.map_conversion.scale")?;
            }
            if let Some(factors) = conversion.axis_factors {
                finite(&factors, "georeferencing.map_conversion.axis_factors")?;
            }
        }
        for system in &self.systems {
            if !system.name.is_empty() {
                label(&system.name, "systems[].name")?;
            }
            opt_ifc_label_literal(system.long_name.as_deref(), || "systems[].long_name".into())?;
            object_type(&system.predefined_type, &system.object_type, "systems[]")?;
            if !system.member_ids.is_empty() {
                check_members(endpoints, &system.member_ids, "systems[].member_ids")?;
            }
            if system.member_ids.contains(&system.id) {
                return err("systems[].member_ids cannot include the system itself");
            }
            for service in &system.services {
                check_reference(
                    endpoints,
                    &service.spatial_id,
                    "systems[].services[].spatial_id",
                )?;
                if service.spatial_id == system.id {
                    return err(
                        "systems[].services[].spatial_id cannot reference the system itself",
                    );
                }
            }
        }
        let mut raw_realizer_ids = None;
        for (i, connection) in self.port_connections.iter().enumerate() {
            opt_ifc_label_literal(connection.name.as_deref(), || {
                format!("port_connections[{i}].name")
            })?;
            for id in [&connection.relating_port_id, &connection.related_port_id] {
                product_class(objects, id, &["IfcDistributionPort"], "port_connections[]")?;
            }
            if connection.relating_port_id == connection.related_port_id {
                return err("port_connections[] must connect distinct ports");
            }
            if let Some(id) = connection
                .realizing_element_id
                .as_deref()
                .filter(|id| !objects.contains_key(id))
            {
                // Only an explicit GlobalId may identify a raw realizer here.
                // The IFC writer checks its class using the released schema.
                let authored = raw_realizer_ids.get_or_insert_with(|| {
                    self.ifc_records
                        .iter()
                        .filter_map(AuthoredRecord::authored_global_id)
                        .collect::<BTreeSet<_>>()
                });
                if !authored.contains(id) {
                    return err(format!(
                        "port_connections[].realizing_element_id references unknown object '{id}'"
                    ));
                }
            }
        }
        Ok(())
    }
}

impl ObjectData {
    fn validate(&self, at: &str) -> Result<(), ModelDataError> {
        if let Some(class) = &self.ifc_class {
            entity_name(class, &format!("{at}.ifc_class"))?;
        }
        opt_label(&self.name, &format!("{at}.name"))?;
        if self.ifc_class.as_deref() == Some("IfcZone") {
            opt_ifc_label_literal(self.long_name.as_deref(), || format!("{at}.long_name"))?;
        } else {
            opt_label(&self.long_name, &format!("{at}.long_name"))?;
        }
        opt_label(&self.tag, &format!("{at}.tag"))?;
        opt_label(&self.object_type, &format!("{at}.object_type"))?;
        if let Some(token) = &self.predefined_type {
            enum_token(token, &format!("{at}.predefined_type"))?;
        }
        if let Some(placement) = &self.placement {
            finite(&placement.origin, &format!("{at}.placement.origin"))?;
            finite(
                &[placement.rotation_deg],
                &format!("{at}.placement.rotation_deg"),
            )?;
        }
        if self.ifc_class.as_deref() == Some("IfcGrid") {
            if self.placement.is_none() {
                return err(format!(
                    "{at}.placement: required by IfcPositioningElement.HasPlacement for IfcGrid"
                ));
            }
            if self.grid_axes.is_none() {
                return err(format!(
                    "{at}.grid_axes: IfcGrid needs authored U and V axis lists"
                ));
            }
        }
        if let Some(grid) = &self.grid_axes {
            self.require_class(&["IfcGrid"], at, "grid_axes")?;
            for (name, axes) in [
                ("u", Some(grid.u.as_slice())),
                ("v", Some(grid.v.as_slice())),
                ("w", grid.w.as_deref()),
            ] {
                let Some(axes) = axes else { continue };
                let group = format!("{at}.grid_axes.{name}");
                if axes.is_empty() {
                    return err(format!("{group}: IFC grid axis list must not be empty"));
                }
                for (i, axis) in axes.iter().enumerate() {
                    let field = format!("{group}[{i}]");
                    opt_ifc_label_literal(axis.axis_tag.as_deref(), || {
                        format!("{field}.axis_tag")
                    })?;
                    if axis.points.len() < 2 {
                        return err(format!(
                            "{field}.points: IfcPolyline needs at least two points"
                        ));
                    }
                    for (j, point) in axis.points.iter().enumerate() {
                        finite(point, &format!("{field}.points[{j}]"))?;
                    }
                }
            }
        }
        if let Some(frame) = &self.port_frame {
            self.require_class(&["IfcDistributionPort"], at, "port_frame")?;
            if self.id.is_none() || self.select.is_some() {
                return err(format!(
                    "{at}.port_frame requires an authored id and a port without a selected Body"
                ));
            }
            if self.placement.is_some() {
                return err(format!("{at}.port_frame conflicts with placement"));
            }
            finite(&frame.origin, &format!("{at}.port_frame.origin"))?;
            if let Err(why) = frame.directions() {
                return err(format!("{at}.port_frame: {why}"));
            }
        }
        for (coordinate, field) in [
            (self.overall_height, "overall_height"),
            (self.overall_width, "overall_width"),
        ] {
            if let Some(value) = coordinate {
                self.require_class(&["IfcDoor", "IfcWindow"], at, field)?;
                positive(value, &format!("{at}.{field}"))?;
            }
        }
        for (kind, label, class, field) in [
            (
                &self.door_operation_type,
                &self.user_defined_operation_type,
                "IfcDoor",
                "door_operation_type",
            ),
            (
                &self.window_partitioning_type,
                &self.user_defined_partitioning_type,
                "IfcWindow",
                "window_partitioning_type",
            ),
        ] {
            if kind.is_some() || label.is_some() {
                self.require_class(&[class], at, field)?;
                check_user_enum(kind, label, &format!("{at}.{field}"))?;
            }
        }
        for (value, classes, field) in [
            (
                &self.port_flow_direction,
                &["IfcDistributionPort"][..],
                "port_flow_direction",
            ),
            (
                &self.port_system_type,
                &["IfcDistributionPort"][..],
                "port_system_type",
            ),
            (
                &self.assembly_place,
                &["IfcElementAssembly"][..],
                "assembly_place",
            ),
            (
                &self.composition_type,
                &["IfcSite", "IfcBuilding", "IfcBuildingStorey", "IfcSpace"][..],
                "composition_type",
            ),
        ] {
            if let Some(token) = value {
                self.require_class(classes, at, field)?;
                enum_token(token, &format!("{at}.{field}"))?;
            }
        }
        if let Some(value) = self.elevation {
            self.require_class(&["IfcBuildingStorey"], at, "elevation")?;
            finite(&[value], &format!("{at}.elevation"))?;
        }
        if let Some(value) = self.ref_elevation {
            self.require_class(&["IfcSite"], at, "ref_elevation")?;
            finite(&[value], &format!("{at}.ref_elevation"))?;
        }
        for (angle, field) in [
            (&self.ref_latitude, "ref_latitude"),
            (&self.ref_longitude, "ref_longitude"),
        ] {
            if let Some(angle) = angle {
                self.require_class(&["IfcSite"], at, field)?;
                compound_angle(angle, &format!("{at}.{field}"))?;
            }
        }
        Ok(())
    }

    fn require_class(&self, classes: &[&str], at: &str, field: &str) -> Result<(), ModelDataError> {
        if !self
            .ifc_class
            .as_deref()
            .is_some_and(|class| classes.contains(&class))
        {
            return err(format!(
                "{at}.{field} requires ifc_class {}",
                classes.join(" or ")
            ));
        }
        Ok(())
    }
}

fn compound_angle(angle: &[i32], at: &str) -> Result<(), ModelDataError> {
    if !(3..=4).contains(&angle.len())
        || angle[1].unsigned_abs() >= 60
        || angle[2].unsigned_abs() >= 60
        || angle
            .get(3)
            .is_some_and(|value| value.unsigned_abs() >= 1_000_000)
        || (angle.iter().any(|&value| value < 0) && angle.iter().any(|&value| value > 0))
    {
        return err(format!(
            "{at} is not an IFC compound plane angle (3–4 integer components, consistent sign)"
        ));
    }
    Ok(())
}

fn check_user_enum(
    token: &Option<String>,
    label_value: &Option<String>,
    at: &str,
) -> Result<(), ModelDataError> {
    if let Some(token) = token {
        enum_token(token, at)?;
    }
    opt_label(label_value, at)?;
    if label_value.is_some() && token.as_deref() != Some("USERDEFINED") {
        return err(format!(
            "{at}: an authored override label requires USERDEFINED"
        ));
    }
    Ok(())
}

fn enum_token(value: &str, at: &str) -> Result<(), ModelDataError> {
    if !value.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
    {
        return err(format!("{at} requires an exact upper-case IFC enum label"));
    }
    Ok(())
}

fn nonnegative(value: f64, at: &str) -> Result<(), ModelDataError> {
    if !value.is_finite() || value < 0.0 {
        return err(format!("{at} requires a finite nonnegative value"));
    }
    Ok(())
}

fn err<T>(message: impl Into<String>) -> Result<T, ModelDataError> {
    Err(ModelDataError::new(message))
}

fn validate_simple_quantities<'a>(
    quantities: &'a [QuantityData],
    names: &mut BTreeSet<&'a String>,
    at: &str,
) -> Result<(), ModelDataError> {
    for (index, quantity) in quantities.iter().enumerate() {
        let field = format!("{at}[{index}]");
        label(&quantity.name, &format!("{field}.name"))?;
        if !names.insert(&quantity.name) {
            return err(format!(
                "{field}: duplicate quantity name '{}'",
                quantity.name
            ));
        }
        opt_label(&quantity.unit, &format!("{field}.unit"))?;
        opt_ifc_label_literal(quantity.formula.as_deref(), || format!("{field}.formula"))?;
        if !quantity.value.is_finite()
            || (quantity.kind != QuantityKind::Number && quantity.value < 0.0)
        {
            return err(format!(
                "{field}: quantity '{}' value falls outside its numeric domain",
                quantity.name
            ));
        }
        if quantity.kind == QuantityKind::Count && quantity.value.fract() != 0.0 {
            return err(format!(
                "{field}: quantity '{}' requires an integer count",
                quantity.name
            ));
        }
    }
    Ok(())
}

fn label(value: &str, at: &str) -> Result<(), ModelDataError> {
    if value.trim().is_empty() || value.chars().count() > 255 || value.chars().any(char::is_control)
    {
        return err(format!(
            "{at} must have 1–255 characters and no control characters"
        ));
    }
    Ok(())
}

fn opt_label(value: &Option<String>, at: &str) -> Result<(), ModelDataError> {
    if let Some(value) = value {
        label(value, at)?;
    }
    Ok(())
}

fn opt_ifc_label_literal(
    value: Option<&str>,
    location: impl FnOnce() -> String,
) -> Result<(), ModelDataError> {
    // IFC4X3_ADD2 IfcLabel is STRING(255), without a minimum width.
    if value.is_some_and(|text| text.chars().count() > 255) {
        return err(format!(
            "{}: IfcLabel allows at most 255 characters",
            location()
        ));
    }
    Ok(())
}

fn entity_name(value: &str, at: &str) -> Result<(), ModelDataError> {
    let Some(suffix) = value.strip_prefix("Ifc") else {
        return err(format!(
            "{at} requires an exact IFC entity name beginning with Ifc"
        ));
    };
    if !suffix
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_uppercase)
        || !suffix.bytes().all(|byte| byte.is_ascii_alphanumeric())
    {
        return err(format!("{at} requires an exact IFC entity name"));
    }
    Ok(())
}

fn object_type(
    predefined_type: &Option<String>,
    object_type: &Option<String>,
    at: &str,
) -> Result<(), ModelDataError> {
    opt_label(object_type, &format!("{at}.object_type"))?;
    if let Some(predefined) = predefined_type {
        if !predefined
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_uppercase)
            || !predefined
                .bytes()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
        {
            return err(format!(
                "{at}.predefined_type requires an exact upper-case IFC enum label"
            ));
        }
        if predefined == "USERDEFINED" && object_type.is_none() {
            return err(format!(
                "{at} USERDEFINED requires object_type (element_type for types)"
            ));
        }
    }
    Ok(())
}

fn add_id<'a>(ids: &mut BTreeSet<&'a str>, id: &'a str, at: &str) -> Result<(), ModelDataError> {
    let bytes = id.as_bytes();
    if bytes.len() != 22
        || !matches!(bytes[0], b'0'..=b'3')
        || !bytes
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$'))
    {
        return err(format!("{at} is not a canonical 22-character IFC GlobalId"));
    }
    if !ids.insert(id) {
        return err(format!("{at} duplicates GlobalId '{id}'"));
    }
    Ok(())
}

fn unique_members(members: &[String], at: &str) -> Result<(), ModelDataError> {
    if members.is_empty() {
        return err(format!("{at} cannot be empty"));
    }
    let mut seen = BTreeSet::new();
    for member in members {
        if !seen.insert(member) {
            return err(format!("{at} repeats '{member}'"));
        }
    }
    Ok(())
}

fn check_members(
    known: &BTreeSet<&str>,
    members: &[String],
    at: &str,
) -> Result<(), ModelDataError> {
    unique_members(members, at)?;
    for member in members {
        check_reference(known, member, at)?;
    }
    Ok(())
}

fn check_reference(
    known: &BTreeSet<&str>,
    reference: &str,
    at: &str,
) -> Result<(), ModelDataError> {
    if !known.contains(reference) {
        return err(format!("{at} references unknown identifier '{reference}'"));
    }
    Ok(())
}

fn product_class(
    objects: &BTreeMap<&str, &ObjectData>,
    id: &str,
    allowed: &[&str],
    at: &str,
) -> Result<(), ModelDataError> {
    let Some(object) = objects.get(id) else {
        return err(format!("{at} references unknown object '{id}'"));
    };
    if !allowed.is_empty()
        && object
            .ifc_class
            .as_deref()
            .is_none_or(|v| !allowed.contains(&v))
    {
        return err(format!(
            "{at} object '{id}' requires ifc_class {}",
            allowed.join(" or ")
        ));
    }
    Ok(())
}

fn connection_element(
    objects: &BTreeMap<&str, &ObjectData>,
    id: &str,
    at: &str,
) -> Result<(), ModelDataError> {
    product_class(objects, id, &[], at)?;
    let class = objects[id]
        .ifc_class
        .as_deref()
        .unwrap_or("IfcBuildingElementProxy");
    let schema =
        crate::schema_values::Schema::load().map_err(|e| ModelDataError::new(e.to_string()))?;
    if !schema.is_subtype(class, "IfcElement") {
        return err(format!(
            "{at} object '{id}' is {class}; an IfcElement is required"
        ));
    }
    Ok(())
}

fn validate_connection_surfaces(
    geometry: &ConnectionSurfaceGeometry,
    at: &str,
) -> Result<(), ModelDataError> {
    for (field, surface) in geometry.endpoints() {
        let Some(surface) = surface else { continue };
        validate_contact_outer(
            &surface.polygon,
            surface.normal.as_ref(),
            &format!("{at}.{field}"),
        )?;
    }
    Ok(())
}

fn validate_connection_curve(
    geometry: &ConnectionCurveGeometry,
    at: &str,
) -> Result<(), ModelDataError> {
    for (field, points) in geometry.endpoints() {
        let Some(points) = points else { continue };
        let at = format!("{at}.{field}");
        if points.len() < 2 {
            return err(format!("{at} requires at least two 3D points"));
        }
        for (j, point) in points.iter().enumerate() {
            let path = format!("{at}[{j}]");
            finite(point, &path)?;
            if j != 0 && *point == points[j - 1] {
                return err(format!("{path} repeats the previous point"));
            }
        }
    }
    Ok(())
}

fn validate_contact_region(
    geometry: &ConnectionSurfaceGeometry<ElementContactSurface>,
    at: &str,
) -> Result<(), ModelDataError> {
    for (field, surface) in geometry.endpoints() {
        let Some(surface) = surface else { continue };
        let at = format!("{at}.{field}");
        validate_contact_outer(&surface.polygon, surface.normal.as_ref(), &at)?;
        for (i, ring) in surface.inner_boundaries.iter().flatten().enumerate() {
            validate_contact_loop(ring, &format!("{at}.inner_boundaries[{i}]"))?;
        }
    }
    Ok(())
}

fn validate_contact_outer(
    polygon: &[[f64; 3]],
    normal: Option<&[f64; 3]>,
    at: &str,
) -> Result<(), ModelDataError> {
    validate_contact_loop(polygon, &format!("{at}.polygon"))?;
    if let Some(normal) = normal {
        finite(normal, &format!("{at}.normal"))?;
        if *normal == [0.0; 3] {
            return err(format!("{at}.normal cannot be zero"));
        }
    }
    Ok(())
}

fn validate_contact_loop(points: &[[f64; 3]], at: &str) -> Result<(), ModelDataError> {
    if points.len() < 3 {
        return err(format!("{at} requires at least three 3D points"));
    }
    for point in points {
        finite(point, at)?;
    }
    Ok(())
}

fn finite(values: &[f64], at: &str) -> Result<(), ModelDataError> {
    if values.iter().any(|value| !value.is_finite()) {
        return err(format!("{at} requires finite values"));
    }
    Ok(())
}

fn positive(value: f64, at: &str) -> Result<(), ModelDataError> {
    if !value.is_finite() || value <= 0.0 {
        return err(format!("{at} requires a finite positive value"));
    }
    Ok(())
}

fn check_relation_cycles(parents: &BTreeMap<&str, &str>, kind: &str) -> Result<(), ModelDataError> {
    let mut complete = BTreeSet::new();
    for &id in parents.keys() {
        let mut visiting = BTreeSet::new();
        let mut current = id;
        while !complete.contains(current) {
            if !visiting.insert(current) {
                return err(format!(
                    "{kind} relationship contains a cycle at '{current}'"
                ));
            }
            let Some(&next) = parents.get(current) else {
                break;
            };
            current = next;
        }
        complete.extend(visiting);
    }
    Ok(())
}

fn technical_id<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    match Option::<String>::deserialize(deserializer)? {
        None => Ok(String::new()),
        Some(id) if id.is_empty() => Err(serde::de::Error::custom(
            "omit a technical GlobalId instead of using an empty string",
        )),
        Some(id) => Ok(id),
    }
}

fn optional_legacy_name<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    match Option::<String>::deserialize(deserializer)? {
        None => Ok(String::new()),
        Some(name) if name.is_empty() => Err(serde::de::Error::custom(
            "omit an unauthored name instead of using an empty string",
        )),
        Some(name) => Ok(name),
    }
}

// Read optional technical identifiers without making users supply record IDs.
mod optional_ids {
    use super::{optional_legacy_name, technical_id, AuthoredGeometryReference};
    use crate::{
        BoundaryKind, BoundarySurface, BoundaryType, Exposure, SpaceBoundary, SpaceBoundaryLevel,
        Zone, ZoneType,
    };
    use serde::{Deserialize, Deserializer};

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct ZoneData {
        #[serde(default, deserialize_with = "technical_id")]
        id: String,
        #[serde(default, deserialize_with = "optional_legacy_name")]
        name: String,
        predefined_type: Option<ZoneType>,
        #[serde(default)]
        space_ids: Vec<String>,
        #[serde(default, deserialize_with = "technical_id")]
        reference_id: String,
        object_type: Option<String>,
        long_name: Option<String>,
    }

    pub(super) fn zones<'de, D>(deserializer: D) -> Result<Vec<Zone>, D::Error>
    where
        D: Deserializer<'de>,
    {
        Ok(Vec::<ZoneData>::deserialize(deserializer)?
            .into_iter()
            .map(|value| Zone {
                id: value.id,
                name: value.name,
                predefined_type: value.predefined_type,
                space_ids: value.space_ids,
                reference_id: value.reference_id,
                object_type: value.object_type,
                long_name: value.long_name,
            })
            .collect())
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct BoundaryData {
        #[serde(default, deserialize_with = "technical_id")]
        id: String,
        space_id: String,
        element_id: String,
        #[serde(default)]
        kind: BoundaryKind,
        #[serde(default)]
        exposure: Exposure,
        level: Option<SpaceBoundaryLevel>,
        level_type: Option<BoundaryType>,
        corresponding_id: Option<String>,
        parent_boundary_id: Option<String>,
        normal: Option<[f64; 3]>,
        polygon: Option<Vec<[f64; 3]>>,
        connection_geometry_ref: Option<AuthoredGeometryReference>,
        surface_on_related_element: Option<BoundarySurface>,
    }

    pub(super) fn boundaries<'de, D>(deserializer: D) -> Result<Vec<SpaceBoundary>, D::Error>
    where
        D: Deserializer<'de>,
    {
        Ok(Vec::<BoundaryData>::deserialize(deserializer)?
            .into_iter()
            .map(|value| SpaceBoundary {
                id: value.id,
                space_id: value.space_id,
                element_id: value.element_id,
                kind: value.kind,
                exposure: value.exposure,
                level: value.level,
                level_type: value.level_type,
                corresponding_id: value.corresponding_id,
                parent_boundary_id: value.parent_boundary_id,
                normal: value.normal,
                polygon: value.polygon,
                connection_geometry_ref: value.connection_geometry_ref,
                surface_on_related_element: value.surface_on_related_element,
            })
            .collect())
    }
}

#[cfg(test)]
mod exact_profile_decimals {
    use super::*;

    fn source(value: &str, attached: bool, profile_class: &str) -> String {
        let link = if attached {
            r#", "reference_swept_solid":{"ref":"sweep"}"#
        } else {
            ""
        };
        format!(
            r#"part = box(1,1,1)
{ANNOTATION_BEGIN}
# {{
# "objects":[{{"select":{{"kind":"part","name":"part"}}{link}}}],
# "ifc_records":[
# {{"key":"sweep","entity":"IfcExtrudedAreaSolid","fields":{{"SweptArea":{{"ref":"profile"}}}}}},
# {{"key":"profile","entity":"{profile_class}","fields":{{"FilletRadius":{value}}}}}
# ]
# }}
{ANNOTATION_END}"#
        )
    }

    #[test]
    fn exact_decimal_check_rejects_source_rounding_only_for_attached_i_profiles() {
        for token in ["-1e-400", "1e-400", "0.100000000000000001"] {
            let diagnostic =
                parse_model_data(&source(token, true, "IfcIShapeProfileDef")).unwrap_err();
            assert!(diagnostic
                .message
                .contains("ifc_records[1].fields.FilletRadius"));
            assert!(diagnostic.message.contains("without changing its value"));
            assert!(parse_model_data(&source(token, false, "IfcIShapeProfileDef")).is_ok());
        }
    }

    #[test]
    fn equivalent_spellings_preserve_exact_attached_i_profile_values() {
        for token in ["0.100", "100e-3", "-0.000", "5e-324"] {
            assert!(
                parse_model_data(&source(token, true, "IfcIShapeProfileDef")).is_ok(),
                "{token}"
            );
        }
    }

    #[test]
    fn circular_precision_guard_uses_only_exact_attached_profile_fields() {
        for (profile, field) in [
            ("IfcCircleProfileDef", "Radius"),
            ("IfcCircleHollowProfileDef", "Radius"),
            ("IfcCircleHollowProfileDef", "WallThickness"),
        ] {
            let lossy =
                source("0.100000000000000001", true, profile).replace("FilletRadius", field);
            let error = parse_model_data(&lossy).unwrap_err();
            assert!(error
                .message
                .contains(&format!("ifc_records[1].fields.{field}")));
            let exact = source("100e-3", true, profile).replace("FilletRadius", field);
            assert!(parse_model_data(&exact).is_ok(), "{profile}.{field}");
            let unrelated =
                source("0.100000000000000001", false, profile).replace("FilletRadius", field);
            assert!(parse_model_data(&unrelated).is_ok(), "{profile}.{field}");
        }
    }

    #[test]
    fn ellipse_preserves_exact_linked_semi_axis_tokens_in_both_slots() {
        const CLASS: &str = "IfcEllipseProfileDef";
        let both = source("0", true, CLASS).replace(
            r#""FilletRadius":0"#,
            r#""SemiAxis1":9.007199254740993e15,"SemiAxis2":239999999999999960000000000000e-30"#,
        );
        let data = parse_model_data(&both).expect("two distinct exact semi-axes");
        let fields = &data.ifc_records[1].fields;
        assert_eq!(fields["SemiAxis1"].to_string(), "9007199254740993");
        assert_eq!(fields["SemiAxis2"].to_string(), "0.23999999999999996");
        for field in ["SemiAxis1", "SemiAxis2"] {
            for value in ["1e-400", "0.100000000000000001"] {
                let attached = source(value, true, CLASS).replace("FilletRadius", field);
                let error = parse_model_data(&attached).unwrap_err();
                assert!(error
                    .message
                    .contains(&format!("ifc_records[1].fields.{field}: authored decimal")));
                let raw = source(value, false, CLASS).replace("FilletRadius", field);
                assert!(parse_model_data(&raw).is_ok(), "{field} {value}");
            }
        }
    }

    #[test]
    fn z_shape_preserves_only_linked_standard_measure_tokens() {
        const CLASS: &str = "IfcZShapeProfileDef";
        for field in [
            "Depth",
            "FlangeWidth",
            "WebThickness",
            "FlangeThickness",
            "FilletRadius",
            "EdgeRadius",
        ] {
            for literal in ["1e-400", "0.100000000000000001"] {
                let linked = source(literal, true, CLASS).replace("FilletRadius", field);
                let error = parse_model_data(&linked).unwrap_err();
                assert!(error
                    .message
                    .contains(&format!("ifc_records[1].fields.{field}: authored decimal")));
                let raw = source(literal, false, CLASS).replace("FilletRadius", field);
                assert!(parse_model_data(&raw).is_ok(), "raw {field}");
            }
            for (literal, token) in [
                ("9.007199254740993e15", "9007199254740993"),
                ("100e-3", "0.1"),
            ] {
                let input = source(literal, true, CLASS).replace("FilletRadius", field);
                let parsed = parse_model_data(&input).unwrap();
                assert_eq!(parsed.ifc_records[1].fields[field].to_string(), token);
            }
        }
        for field in ["FilletRadius", "EdgeRadius"] {
            for literal in ["null", "0"] {
                let input = source(literal, true, CLASS).replace("FilletRadius", field);
                let parsed = parse_model_data(&input).unwrap();
                assert_eq!(parsed.ifc_records[1].fields[field].to_string(), literal);
            }
        }
    }

    #[test]
    fn trapezium_recovers_exact_dimensions_and_signed_offset_only_when_linked() {
        const CLASS: &str = "IfcTrapeziumProfileDef";
        for field in ["BottomXDim", "TopXDim", "YDim", "TopXOffset"] {
            let literal = if field == "TopXOffset" {
                "-9.007199254740993e15"
            } else {
                "9.007199254740993e15"
            };
            let expected = if field == "TopXOffset" {
                "-9007199254740993"
            } else {
                "9007199254740993"
            };
            let input = source(literal, true, CLASS).replace("FilletRadius", field);
            let parsed = parse_model_data(&input).expect("exact authored trapezium length");
            assert_eq!(parsed.ifc_records[1].fields[field].to_string(), expected);
            for literal in ["1e-400", "0.100000000000000001"] {
                let attached = source(literal, true, CLASS).replace("FilletRadius", field);
                let error = parse_model_data(&attached).unwrap_err();
                assert!(error
                    .message
                    .contains(&format!("ifc_records[1].fields.{field}: authored decimal")));
                let raw = source(literal, false, CLASS).replace("FilletRadius", field);
                assert!(parse_model_data(&raw).is_ok(), "{field} {literal}");
            }
        }
    }

    #[test]
    fn trapezium_offset_keeps_zero_and_both_signs_without_widening_scope() {
        const CLASS: &str = "IfcTrapeziumProfileDef";
        for (token, expected) in [("-0.125", -0.125), ("0", 0.0), ("0.125", 0.125)] {
            let input = source(token, true, CLASS).replace("FilletRadius", "TopXOffset");
            let parsed = parse_model_data(&input).unwrap();
            assert_eq!(
                parsed.ifc_records[1].fields["TopXOffset"].as_f64(),
                Some(expected)
            );
        }
        for token in ["-1e309", "1e309", "-1e-400", "-0.125000000000000001"] {
            let input = source(token, true, CLASS).replace("FilletRadius", "TopXOffset");
            assert!(parse_model_data(&input).is_err(), "{token}");
        }
    }

    #[test]
    fn ellipse_recovery_preserves_subnormals_and_rejects_overflow_and_duplicates() {
        const CLASS: &str = "IfcEllipseProfileDef";
        for field in ["SemiAxis1", "SemiAxis2"] {
            let exact = source("5e-324", true, CLASS).replace("FilletRadius", field);
            let data = parse_model_data(&exact).expect("finite positive subnormal");
            let value = data.ifc_records[1].fields[field].as_f64().unwrap();
            assert_eq!(value.to_bits(), 1);
            for literal in ["1e309", "-1e309"] {
                let input = source(literal, true, CLASS).replace("FilletRadius", field);
                assert!(parse_model_data(&input).is_err(), "{field} {literal}");
            }
            let duplicate = exact.replace(
                &format!(r#""{field}":"#),
                &format!(r#""{field}":0.1,"{field}":"#),
            );
            assert!(parse_model_data(&duplicate)
                .unwrap_err()
                .message
                .contains("duplicate"));
        }
    }

    #[test]
    fn equivalent_circular_number_spellings_emit_the_same_decimal() {
        for (value, wanted) in [
            ("0.23999999999999996", "0.23999999999999996"),
            ("239999999999999960000000000000e-30", "0.23999999999999996"),
            ("9007199254740993e0", "9007199254740993"),
            ("18446744073709551615.0", "18446744073709551615"),
            ("1.8446744073709551615e19", "18446744073709551615"),
        ] {
            let input =
                source(value, true, "IfcCircleProfileDef").replace("FilletRadius", "Radius");
            let data = parse_model_data(&input).expect("exact authored decimal can be preserved");
            assert_eq!(data.ifc_records[1].fields["Radius"].to_string(), wanted);
        }
    }

    #[test]
    fn rounded_rectangle_exact_dims_are_guarded_only_when_attached() {
        const CLASS: &str = "IfcRoundedRectangleProfileDef";
        for field in ["XDim", "YDim", "RoundingRadius"] {
            for name in [CLASS.to_owned(), CLASS.replace("Def", r"\u0044ef")] {
                for (literal, wanted) in [
                    ("239999999999999960000000000000e-30", "0.23999999999999996"),
                    ("9007199254740993e0", "9007199254740993"),
                    ("1.8446744073709551615e19", "18446744073709551615"),
                ] {
                    let input = source(literal, true, &name).replace("FilletRadius", field);
                    let data = parse_model_data(&input).unwrap();
                    assert_eq!(data.ifc_records[1].fields[field].to_string(), wanted);
                }
            }
            for literal in ["1e-400", "0.100000000000000001"] {
                let attached = source(literal, true, CLASS).replace("FilletRadius", field);
                let error = parse_model_data(&attached).unwrap_err();
                assert!(error
                    .message
                    .contains(&format!("ifc_records[1].fields.{field}: authored decimal")));
                let raw = source(literal, false, CLASS).replace("FilletRadius", field);
                assert!(parse_model_data(&raw).is_ok(), "unattached {field}");
            }
        }
    }

    #[test]
    fn rounded_profile_early_range_retry_does_not_change_raw_or_duplicate_fields() {
        const CLASS: &str = "IfcRoundedRectangleProfileDef";
        let integer = format!("17976931348623157{}", "0".repeat(292));
        for literal in [
            integer.as_str(),
            "1.7976931348623157e308",
            "179769313486231570000000000000000e276",
        ] {
            let input = source(literal, true, CLASS).replace("FilletRadius", "XDim");
            let data = parse_model_data(&input).unwrap();
            assert_eq!(
                canonical_decimal(&data.ifc_records[1].fields["XDim"].to_string()),
                canonical_decimal(&integer)
            );
        }
        let literal = "179769313486231570000000000000000e276";
        let raw = source(literal, false, CLASS).replace("FilletRadius", "XDim");
        assert!(parse_model_data(&raw).is_err());
        let old = source(literal, true, "IfcRectangleProfileDef").replace("FilletRadius", "XDim");
        assert!(parse_model_data(&old).is_err());
        let overflow = source("179769313486231590000000000000000e276", true, CLASS)
            .replace("FilletRadius", "XDim");
        assert!(parse_model_data(&overflow).is_err());
        let dup =
            source(literal, true, CLASS).replace(r#""FilletRadius":"#, r#""XDim":1,"\u0058Dim":"#);
        assert!(parse_model_data(&dup)
            .unwrap_err()
            .message
            .contains("duplicate"));
    }

    #[test]
    fn hollow_rectangular_shape_preserves_exact_dims_and_independent_optional_tokens() {
        const CLASS: &str = "IfcRectangleHollowProfileDef";
        for field in [
            "XDim",
            "YDim",
            "WallThickness",
            "InnerFilletRadius",
            "OuterFilletRadius",
        ] {
            for (literal, wanted) in [
                ("239999999999999960000000000000e-30", "0.23999999999999996"),
                ("9007199254740993e0", "9007199254740993"),
                ("1.8446744073709551615e19", "18446744073709551615"),
            ] {
                let input = source(literal, true, CLASS).replace("FilletRadius", field);
                let data = parse_model_data(&input).unwrap();
                assert_eq!(data.ifc_records[1].fields[field].to_string(), wanted);
            }
            for literal in ["1e-400", "-1e-400", "0.100000000000000001"] {
                let attached = source(literal, true, CLASS).replace("FilletRadius", field);
                let error = parse_model_data(&attached).unwrap_err();
                assert!(error
                    .message
                    .contains(&format!("ifc_records[1].fields.{field}: authored decimal")));
                let unattached = source(literal, false, CLASS).replace("FilletRadius", field);
                assert!(parse_model_data(&unattached).is_ok(), "old graph {field}");
            }
        }
        let omitted = source("null", true, CLASS).replace(r#""FilletRadius":null"#, "");
        let case_a = parse_model_data(&omitted).unwrap();
        let only_inner = source("0", true, CLASS).replace("FilletRadius", "InnerFilletRadius");
        let case_b = parse_model_data(&only_inner).unwrap();
        let outer_null = source("null", true, CLASS).replace("FilletRadius", "OuterFilletRadius");
        let case_c = parse_model_data(&outer_null).unwrap();
        assert!(case_a.ifc_records[1].fields.is_empty());
        assert_eq!(
            case_b.ifc_records[1].fields["InnerFilletRadius"].as_u64(),
            Some(0)
        );
        assert!(!case_b.ifc_records[1]
            .fields
            .contains_key("OuterFilletRadius"));
        assert!(case_c.ifc_records[1].fields["OuterFilletRadius"].is_null());
        assert!(!case_c.ifc_records[1]
            .fields
            .contains_key("InnerFilletRadius"));
    }

    #[test]
    fn hollow_rectangle_early_range_retry_is_selected_and_exact() {
        const CLASS: &str = "IfcRectangleHollowProfileDef";
        let literal = "179769313486231570000000000000000e276";
        let attached = source(literal, true, CLASS).replace("FilletRadius", "YDim");
        let data = parse_model_data(&attached).unwrap();
        assert_eq!(
            canonical_decimal(&data.ifc_records[1].fields["YDim"].to_string()),
            canonical_decimal(literal)
        );
        let unattached = source(literal, false, CLASS).replace("FilletRadius", "YDim");
        assert!(parse_model_data(&unattached).is_err());
        let dup =
            source(literal, true, CLASS).replace(r#""FilletRadius":"#, r#""YDim":1,"\u0059Dim":"#);
        assert!(parse_model_data(&dup)
            .unwrap_err()
            .message
            .contains("duplicate"));
    }

    #[test]
    fn l_profile_exact_decimal_checks_are_limited_to_attached_measure_fields() {
        const CLASS: &str = "IfcLShapeProfileDef";
        for field in [
            "Depth",
            "Width",
            "Thickness",
            "FilletRadius",
            "EdgeRadius",
            "LegSlope",
        ] {
            for literal in ["1e-400", "0.100000000000000001"] {
                let attached = source(literal, true, CLASS).replace("FilletRadius", field);
                let error = parse_model_data(&attached).unwrap_err();
                assert!(error
                    .message
                    .contains(&format!("ifc_records[1].fields.{field}: authored decimal")));
                let raw = source(literal, false, CLASS).replace("FilletRadius", field);
                assert!(parse_model_data(&raw).is_ok(), "unattached {field}");
            }
        }
        for (field, literal, wanted) in [
            ("Depth", "9007199254740993e0", "9007199254740993"),
            ("Width", "1.8446744073709551615e19", "18446744073709551615"),
            ("LegSlope", "-9.007199254740993e15", "-9007199254740993"),
            ("LegSlope", "-0.0250", "-0.025"),
        ] {
            let input = source(literal, true, CLASS).replace("FilletRadius", field);
            let data = parse_model_data(&input).unwrap();
            assert_eq!(data.ifc_records[1].fields[field].to_string(), wanted);
        }
    }

    #[test]
    fn l_profile_early_retry_preserves_signed_slope_without_reparsing_unattached_records() {
        const CLASS: &str = "IfcLShapeProfileDef";
        let literal = "-179769313486231570000000000000000e276";
        let attached = source(literal, true, CLASS).replace("FilletRadius", "LegSlope");
        let data = parse_model_data(&attached).unwrap();
        assert_eq!(
            canonical_decimal(&data.ifc_records[1].fields["LegSlope"].to_string()),
            canonical_decimal(literal)
        );
        let raw = source(literal, false, CLASS).replace("FilletRadius", "LegSlope");
        assert!(parse_model_data(&raw).is_err());
        let dup = source(literal, true, CLASS)
            .replace(r#""FilletRadius":"#, r#""LegSlope":1,"\u004cegSlope":"#);
        assert!(parse_model_data(&dup)
            .unwrap_err()
            .message
            .contains("duplicate"));
    }

    #[test]
    fn u_profile_exact_decimal_checks_are_limited_to_attached_measure_fields() {
        const CLASS: &str = "IfcUShapeProfileDef";
        for field in [
            "Depth",
            "FlangeWidth",
            "WebThickness",
            "FlangeThickness",
            "FilletRadius",
            "EdgeRadius",
            "FlangeSlope",
        ] {
            for literal in ["1e-400", "0.100000000000000001"] {
                let attached = source(literal, true, CLASS).replace("FilletRadius", field);
                let error = parse_model_data(&attached).unwrap_err();
                assert!(error
                    .message
                    .contains(&format!("ifc_records[1].fields.{field}: authored decimal")));
                let raw = source(literal, false, CLASS).replace("FilletRadius", field);
                assert!(parse_model_data(&raw).is_ok(), "unattached {field}");
            }
        }
        for (field, literal, wanted) in [
            ("Depth", "9007199254740993e0", "9007199254740993"),
            (
                "FlangeWidth",
                "1.8446744073709551615e19",
                "18446744073709551615",
            ),
            ("FlangeSlope", "-9.007199254740993e15", "-9007199254740993"),
            ("FlangeSlope", "-0.0250", "-0.025"),
        ] {
            let input = source(literal, true, CLASS).replace("FilletRadius", field);
            let data = parse_model_data(&input).unwrap();
            assert_eq!(data.ifc_records[1].fields[field].to_string(), wanted);
        }
    }

    #[test]
    fn u_profile_early_retry_preserves_signed_slope_without_reparsing_unattached_records() {
        const CLASS: &str = "IfcUShapeProfileDef";
        let literal = "-179769313486231570000000000000000e276";
        let attached = source(literal, true, CLASS).replace("FilletRadius", "FlangeSlope");
        let data = parse_model_data(&attached).unwrap();
        assert_eq!(
            canonical_decimal(&data.ifc_records[1].fields["FlangeSlope"].to_string()),
            canonical_decimal(literal)
        );
        let raw = source(literal, false, CLASS).replace("FilletRadius", "FlangeSlope");
        assert!(parse_model_data(&raw).is_err());
        let dup = source(literal, true, CLASS).replace(
            r#""FilletRadius":"#,
            r#""FlangeSlope":1,"\u0046langeSlope":"#,
        );
        assert!(parse_model_data(&dup)
            .unwrap_err()
            .message
            .contains("duplicate"));
    }

    #[test]
    fn t_profile_exact_decimal_checks_cover_all_nine_fields_only_when_linked() {
        const CLASS: &str = "IfcTShapeProfileDef";
        for field in [
            "Depth",
            "FlangeWidth",
            "WebThickness",
            "FlangeThickness",
            "FilletRadius",
            "FlangeEdgeRadius",
            "WebEdgeRadius",
            "WebSlope",
            "FlangeSlope",
        ] {
            for literal in ["-1e-400", "0.100000000000000001"] {
                let attached = source(literal, true, CLASS).replace("FilletRadius", field);
                let error = parse_model_data(&attached).expect_err("inexact attached decimal");
                assert!(error
                    .message
                    .contains(&format!("ifc_records[1].fields.{field}: authored decimal")));
                let raw = source(literal, false, CLASS).replace("FilletRadius", field);
                assert!(parse_model_data(&raw).is_ok(), "unattached {field}");
            }
        }

        let both = source("0", true, CLASS).replace(
            r#""FilletRadius":0"#,
            r#""WebSlope":-9.007199254740993e15,"FlangeSlope":9.007199254740995e15"#,
        );
        let data = parse_model_data(&both).expect("two distinct exact slopes");
        let fields = &data.ifc_records[1].fields;
        assert_eq!(fields["WebSlope"].to_string(), "-9007199254740993");
        assert_eq!(fields["FlangeSlope"].to_string(), "9007199254740995");

        let optional = source("0", true, CLASS).replace(
            r#""FilletRadius":0"#,
            r#""WebSlope":null,"FlangeSlope":0,"FlangeEdgeRadius":0,"WebEdgeRadius":null"#,
        );
        let data = parse_model_data(&optional).expect("independent optional slots");
        let fields = &data.ifc_records[1].fields;
        assert!(fields["WebSlope"].is_null() && fields["WebEdgeRadius"].is_null());
        assert_eq!(fields["FlangeSlope"].as_i64(), Some(0));
        assert_eq!(fields["FlangeEdgeRadius"].as_i64(), Some(0));
        assert!(!fields.contains_key("FilletRadius"));
    }

    #[test]
    fn t_profile_retries_either_exact_signed_angle_without_accepting_bad_json() {
        const CLASS: &str = "IfcTShapeProfileDef";
        let literal = "-179769313486231570000000000000000e276";
        for (field, escaped) in [
            ("WebSlope", r"\u0057ebSlope"),
            ("FlangeSlope", r"\u0046langeSlope"),
        ] {
            let attached = source(literal, true, CLASS).replace("FilletRadius", escaped);
            let data = parse_model_data(&attached).expect("exact signed finite limit");
            assert_eq!(
                canonical_decimal(&data.ifc_records[1].fields[field].to_string()),
                canonical_decimal(literal)
            );
            let raw = source(literal, false, CLASS).replace("FilletRadius", field);
            assert!(parse_model_data(&raw).is_err(), "raw {field} recovery");
            let duplicate = source(literal, true, CLASS).replace(
                r#""FilletRadius":"#,
                &format!(r#""{field}":1,"{escaped}":"#),
            );
            assert!(parse_model_data(&duplicate)
                .expect_err("duplicate decoded field")
                .message
                .contains("duplicate"));
            for malformed in ["01", "1.e5", "NaN", "--1"] {
                let input = source(malformed, true, CLASS).replace("FilletRadius", field);
                assert!(parse_model_data(&input)
                    .expect_err("malformed numeric token")
                    .message
                    .contains("invalid annotation JSON"));
            }
        }
    }

    #[test]
    fn c_profile_preserves_equivalent_exponents_and_rejects_loss_only_when_attached() {
        const CLASS: &str = "IfcCShapeProfileDef";
        for field in [
            "Depth",
            "Width",
            "WallThickness",
            "Girth",
            "InternalFilletRadius",
        ] {
            for (literal, wanted) in [
                ("9.007199254740993e15", "9007199254740993"),
                ("12500e-5", "0.125"),
            ] {
                let attached = source(literal, true, CLASS).replace("FilletRadius", field);
                let data = parse_model_data(&attached).expect("exact attached C decimal");
                assert_eq!(
                    data.ifc_records[1].fields[field].to_string(),
                    wanted,
                    "{field}"
                );
            }
            for (literal, old_value) in [("1e-400", 0.0), ("0.100000000000000001", 0.1)] {
                let attached = source(literal, true, CLASS).replace("FilletRadius", field);
                let error = parse_model_data(&attached).expect_err("inexact attached C decimal");
                assert!(error
                    .message
                    .contains(&format!("ifc_records[1].fields.{field}: authored decimal")));
                let raw = source(literal, false, CLASS).replace("FilletRadius", field);
                let data = parse_model_data(&raw).expect("earlier raw C decimal behavior");
                assert_eq!(
                    data.ifc_records[1].fields[field].as_f64(),
                    Some(old_value),
                    "{field}"
                );
            }
        }
    }

    #[test]
    fn c_profile_radius_keeps_null_zero_and_omission_separate() {
        const CLASS: &str = "IfcCShapeProfileDef";
        let null = source("null", true, CLASS).replace("FilletRadius", "InternalFilletRadius");
        let zero = source("0", true, CLASS).replace("FilletRadius", "InternalFilletRadius");
        let omitted = source("0", true, CLASS).replace(r#""FilletRadius":0"#, "");
        let radius = |input: &str| {
            let mut data = parse_model_data(input).expect("C radius slot");
            data.ifc_records[1].fields.remove("InternalFilletRadius")
        };
        assert_eq!(radius(&null), Some(serde_json::Value::Null));
        assert_eq!(radius(&zero), Some(serde_json::Value::from(0)));
        assert_eq!(radius(&omitted), None);
    }

    #[test]
    fn c_profile_finite_retry_does_not_change_raw_or_duplicate_inputs() {
        const CLASS: &str = "IfcCShapeProfileDef";
        let literal = "179769313486231570000000000000000e276";
        let attached = source(literal, true, CLASS).replace("FilletRadius", "InternalFilletRadius");
        let data = parse_model_data(&attached).expect("exact finite C radius token");
        assert_eq!(
            canonical_decimal(&data.ifc_records[1].fields["InternalFilletRadius"].to_string()),
            canonical_decimal(literal)
        );
        let raw = source(literal, false, CLASS).replace("FilletRadius", "InternalFilletRadius");
        assert!(parse_model_data(&raw).is_err());
        // A recoverable attached value must not suppress the error in an
        // unlinked record, even another literal of the same profile class.
        for record in [
            format!(
                r#"{{"key":"raw","entity":"{CLASS}","fields":{{"InternalFilletRadius":{literal}}}}}"#
            ),
            format!(
                r#"{{"key":"raw","entity":"IfcCartesianPoint","fields":{{"Coordinates":[{literal},0]}}}}"#
            ),
        ] {
            let mixed = attached.replacen("\n# ]", &format!(",\n# {record}\n# ]"), 1);
            assert_ne!(mixed, attached);
            assert!(parse_model_data(&mixed)
                .expect_err("unrelated raw finite-limit spelling")
                .message
                .contains("invalid annotation JSON"));
        }
        let duplicate = attached.replace(
            r#""InternalFilletRadius":"#,
            r#""InternalFilletRadius":1,"\u0049nternalFilletRadius":"#,
        );
        assert!(parse_model_data(&duplicate)
            .expect_err("duplicate decoded radius")
            .message
            .contains("duplicate"));
    }

    #[test]
    fn asymmetric_i_exact_decimals_cover_all_twelve_fields_only_when_linked() {
        const CLASS: &str = "IfcAsymmetricIShapeProfileDef";
        for field in [
            "BottomFlangeWidth",
            "OverallDepth",
            "WebThickness",
            "BottomFlangeThickness",
            "BottomFlangeFilletRadius",
            "TopFlangeWidth",
            "TopFlangeThickness",
            "TopFlangeFilletRadius",
            "BottomFlangeEdgeRadius",
            "BottomFlangeSlope",
            "TopFlangeEdgeRadius",
            "TopFlangeSlope",
        ] {
            let exact = source("9.007199254740993e15", true, CLASS).replace("FilletRadius", field);
            let data = parse_model_data(&exact).expect("exact attached asymmetric-I decimal");
            assert_eq!(
                data.ifc_records[1].fields[field].to_string(),
                "9007199254740993",
                "{field}"
            );
            for (literal, old_value) in [("-1e-400", -0.0), ("0.100000000000000001", 0.1)] {
                let attached = source(literal, true, CLASS).replace("FilletRadius", field);
                let error = parse_model_data(&attached).expect_err("inexact asymmetric-I decimal");
                assert!(error
                    .message
                    .contains(&format!("ifc_records[1].fields.{field}: authored decimal")));
                let raw = source(literal, false, CLASS).replace("FilletRadius", field);
                let data = parse_model_data(&raw).expect("existing raw decimal behavior");
                assert_eq!(
                    data.ifc_records[1].fields[field].as_f64(),
                    Some(old_value),
                    "{field}"
                );
            }
        }
    }

    #[test]
    fn asymmetric_i_optional_slopes_preserve_independent_sign_zero_null_and_omission() {
        const CLASS: &str = "IfcAsymmetricIShapeProfileDef";
        let both = source("0", true, CLASS).replace(
            r#""FilletRadius":0"#,
            r#""BottomFlangeSlope":-9.007199254740993e15,"TopFlangeSlope":9.007199254740995e15"#,
        );
        let data = parse_model_data(&both).expect("two distinct exact slopes");
        let fields = &data.ifc_records[1].fields;
        assert_eq!(fields["BottomFlangeSlope"].to_string(), "-9007199254740993");
        assert_eq!(fields["TopFlangeSlope"].to_string(), "9007199254740995");

        for (zero, null) in [
            ("BottomFlangeSlope", "TopFlangeSlope"),
            ("TopFlangeSlope", "BottomFlangeSlope"),
        ] {
            let optional = source("0", true, CLASS).replace(
                r#""FilletRadius":0"#,
                &format!(r#""{zero}":0,"{null}":null,"TopFlangeThickness":null"#),
            );
            let data =
                parse_model_data(&optional).expect("independent optional asymmetric-I fields");
            let fields = &data.ifc_records[1].fields;
            assert_eq!(fields[zero].as_i64(), Some(0));
            assert!(fields[null].is_null());
            assert!(fields["TopFlangeThickness"].is_null());
            assert!(!fields.contains_key("BottomFlangeFilletRadius"));
        }

        for (class, field) in [
            (CLASS, "TopFlangeEdgeRadius"),
            ("IfcIShapeProfileDef", "FlangeSlope"),
        ] {
            let outside =
                source("-9.007199254740993e15", true, class).replace("FilletRadius", field);
            assert!(parse_model_data(&outside)
                .expect_err("signed integral recovery remains angle/class-specific")
                .message
                .contains(&format!("ifc_records[1].fields.{field}: authored decimal")));
        }
    }

    #[test]
    fn asymmetric_i_angle_retry_does_not_widen_unlinked_or_duplicate_inputs() {
        const CLASS: &str = "IfcAsymmetricIShapeProfileDef";
        let literal = "-179769313486231570000000000000000e276";
        for (field, escaped) in [
            ("BottomFlangeSlope", r"\u0042ottomFlangeSlope"),
            ("TopFlangeSlope", r"\u0054opFlangeSlope"),
        ] {
            let attached = source(literal, true, CLASS).replace("FilletRadius", escaped);
            let data = parse_model_data(&attached).expect("exact signed asymmetric-I finite limit");
            assert_eq!(
                canonical_decimal(&data.ifc_records[1].fields[field].to_string()),
                canonical_decimal(literal)
            );
            let raw = source(literal, false, CLASS).replace("FilletRadius", field);
            assert!(parse_model_data(&raw).is_err(), "raw {field} recovery");
            let raw_record =
                format!(r#"{{"key":"raw","entity":"{CLASS}","fields":{{"{field}":{literal}}}}}"#);
            let mixed = attached.replacen("\n# ]", &format!(",\n# {raw_record}\n# ]"), 1);
            assert_ne!(mixed, attached);
            assert!(parse_model_data(&mixed)
                .expect_err("unrelated raw finite-limit spelling")
                .message
                .contains("invalid annotation JSON"));
            let duplicate = source(literal, true, CLASS).replace(
                r#""FilletRadius":"#,
                &format!(r#""{field}":1,"{escaped}":"#),
            );
            assert!(parse_model_data(&duplicate)
                .expect_err("duplicate decoded slope")
                .message
                .contains("duplicate"));
        }
    }
}

#[cfg(test)]
mod exact_nominal_decimals {
    use super::*;

    fn source(value: &str, kind: &str, material: bool) -> String {
        let property = format!(
            r#"{{"kind":"single","name":"Authored","value":{{"type":"{kind}","value":{value}}}}}"#
        );
        let data = if material {
            format!(
                r#"{{"materials":[{{"key":"stock","name":"Synthetic","property_sets":[{{"properties":[{property}]}}]}}]}}"#
            )
        } else {
            format!(
                r#"{{"objects":[{{"select":{{"kind":"part","name":"body"}},"id":"0000000000000000000001"}}],"property_sets":[{{"name":"Authored","object_ids":["0000000000000000000001"],"properties":[{{"kind":"complex","name":"Compound","usage_name":"Param","properties":[{property}]}}]}}]}}"#
            )
        };
        format!("body = box(1,1,1)\n{ANNOTATION_BEGIN}\n# {data}\n{ANNOTATION_END}\n")
    }

    #[test]
    fn new_nominal_tags_reject_lossy_decimals_and_large_integers() {
        for material in [true, false] {
            for kind in ["modulus_of_elasticity", "positive_ratio"] {
                for token in ["1e-400", "0.100000000000000001", "9007199254740993"] {
                    let error = parse_model_data(&source(token, kind, material)).unwrap_err();
                    assert!(error.message.contains("without changing its value"));
                    let start = if material {
                        "materials[0]"
                    } else {
                        "property_sets[0]"
                    };
                    assert!(error.message.starts_with(start), "{error}");
                }
            }
        }
    }

    #[test]
    fn valid_values_and_prior_nominal_types_keep_their_path() {
        for token in ["-3.40e2", "0.100000", "0.0"] {
            assert!(parse_model_data(&source(token, "modulus_of_elasticity", true)).is_ok());
        }
        assert!(parse_model_data(&source("1.125", "positive_ratio", false)).is_ok());
        assert!(parse_model_data(&source("0.100000000000000001", "length", false)).is_ok());
    }

    fn exact_material_token(data: &ModelData, material: bool) -> String {
        let value = if material {
            data.materials[0].property_sets.as_ref().unwrap()[0].properties[0]
                .value
                .as_ref()
                .unwrap()
        } else {
            let PropertyData::Complex { properties, .. } = &data.property_sets[0].properties[0]
            else {
                panic!("expected a complex property");
            };
            let PropertyData::Single {
                value: Some(value), ..
            } = &properties[0]
            else {
                panic!("expected the supplied single property");
            };
            value
        };
        match value {
            PropertyValue::DynamicViscosity(real)
            | PropertyValue::ThermalExpansionCoefficient(real)
            | PropertyValue::IsothermalMoistureCapacity(real)
            | PropertyValue::VaporPermeability(real)
            | PropertyValue::MoistureDiffusivity(real) => real.to_step(),
            _ => panic!("expected an exact material value"),
        }
    }

    #[test]
    fn b26_moisture_diffusivity_preserves_exact_values_in_both_source_paths() {
        for material in [true, false] {
            let authored = |literal| {
                let source = source(literal, "moisture_diffusivity", material);
                if material {
                    source
                        .replacen(
                            r#"{"properties":["#,
                            r#"{"name":"Pset_MaterialHygroscopic","properties":["#,
                            1,
                        )
                        .replacen(r#""name":"Authored""#, r#""name":"MoistureDiffusivity""#, 1)
                } else {
                    source
                }
            };
            for (literal, wanted) in [
                ("0", "0.0"),
                ("-2.50e-2", "-0.025"),
                ("-9.007199254740993e15", "-9007199254740993.0"),
                ("1.8446744073709551615e19", "18446744073709551615.0"),
            ] {
                let data = parse_model_data(&authored(literal)).unwrap();
                assert_eq!(exact_material_token(&data, material), wanted, "{literal}");
            }
            for literal in ["1e-400", "-1e-400", "0.100000000000000001"] {
                let error = parse_model_data(&authored(literal)).unwrap_err();
                let expected_path = if material {
                    "materials[0].property_sets[0].properties[0].value"
                } else {
                    "property_sets[0].properties[0].properties[0].value"
                };
                assert!(
                    error.message.starts_with(expected_path)
                        && error.message.contains("authored decimal cannot be written"),
                    "{error}"
                );
            }
        }
    }

    #[test]
    fn b25_vapor_permeability_preserves_signed_exact_decimals_and_refuses_loss() {
        for material in [true, false] {
            let authored = |literal| {
                let source = source(literal, "vapor_permeability", material);
                if material {
                    source
                        .replacen(
                            r#"{"properties":["#,
                            r#"{"name":"Pset_MaterialHygroscopic","properties":["#,
                            1,
                        )
                        .replacen(r#""name":"Authored""#, r#""name":"VaporPermeability""#, 1)
                } else {
                    source
                }
            };
            for (literal, wanted) in [
                ("0", "0.0"),
                ("-1.25e-1", "-0.125"),
                ("-9.007199254740993e15", "-9007199254740993.0"),
                ("1.8446744073709551615e19", "18446744073709551615.0"),
            ] {
                let data = parse_model_data(&authored(literal)).unwrap();
                assert_eq!(exact_material_token(&data, material), wanted, "{literal}");
            }
            for literal in ["-1e-400", "0.100000000000000001", "-9223372036854775809"] {
                let error = parse_model_data(&authored(literal)).unwrap_err();
                let expected_path = if material {
                    "materials[0].property_sets[0].properties[0].value"
                } else {
                    "property_sets[0].properties[0].properties[0].value"
                };
                assert!(
                    error.message.starts_with(expected_path)
                        && error.message.contains("authored decimal cannot be written"),
                    "{error}"
                );
            }
        }
    }

    #[test]
    fn b17_exact_real_reuses_equivalent_checked_signed_and_unsigned_decimals() {
        for material in [true, false] {
            for kind in ["dynamic_viscosity", "thermal_expansion_coefficient"] {
                for (literal, wanted) in [
                    ("239999999999999960000000000000e-30", "0.23999999999999996"),
                    ("-9007199254740993e0", "-9007199254740993.0"),
                    ("-9.223372036854775808e18", "-9223372036854775808.0"),
                    ("1.8446744073709551615e19", "18446744073709551615.0"),
                    ("18446744073709551615.0", "18446744073709551615.0"),
                    ("-0.00e100", "0.0"),
                ] {
                    let data = parse_model_data(&source(literal, kind, material)).unwrap();
                    assert_eq!(exact_material_token(&data, material), wanted, "{literal}");
                }
                for literal in [
                    "1e-400",
                    "-1e-400",
                    "0.100000000000000001",
                    "-9223372036854775809",
                ] {
                    let error = parse_model_data(&source(literal, kind, material)).unwrap_err();
                    assert!(
                        error
                            .message
                            .contains(".value: authored decimal cannot be written"),
                        "{error}"
                    );
                }
            }
        }
    }

    #[test]
    fn b17_equivalent_finite_limits_can_survive_default_json_range_rejection() {
        for material in [true, false] {
            for kind in ["dynamic_viscosity", "thermal_expansion_coefficient"] {
                for sign in ["", "-"] {
                    let whole = format!("{sign}17976931348623157{}", "0".repeat(292));
                    let wanted = format!("{whole}.0");
                    let shortest = format!("{sign}1.7976931348623157e308");
                    let other_exp = format!("{sign}179769313486231570000000000000000e276");
                    for literal in [whole, shortest, other_exp] {
                        let data = parse_model_data(&source(&literal, kind, material)).unwrap();
                        assert_eq!(exact_material_token(&data, material), wanted, "{literal}");
                    }
                    let overflow = format!("{sign}179769313486231590000000000000000e276");
                    assert!(parse_model_data(&source(&overflow, kind, material)).is_err());
                    let old = format!("{sign}179769313486231570000000000000000e276");
                    assert!(
                        parse_model_data(&source(&old, "modulus_of_elasticity", material)).is_err()
                    );
                }
            }
        }
    }

    #[test]
    fn b24_isothermal_capacity_preserves_signed_exact_decimals_and_refuses_loss() {
        let legacy: ExactMechanicalReal = serde_json::Number::from(2).into();
        let current: ExactMaterialReal = legacy;
        assert_eq!(current.to_step(), "2.0");
        let kind = "isothermal_moisture_capacity";
        for material in [true, false] {
            for (literal, wanted) in [
                ("0", "0.0"),
                ("-2.50e-2", "-0.025"),
                ("-9007199254740993e0", "-9007199254740993.0"),
                ("1.8446744073709551615e19", "18446744073709551615.0"),
            ] {
                let data = parse_model_data(&source(literal, kind, material)).unwrap();
                assert_eq!(exact_material_token(&data, material), wanted, "{literal}");
            }
            for literal in ["1e-400", "-1e-400", "0.100000000000000001"] {
                let error = parse_model_data(&source(literal, kind, material)).unwrap_err();
                assert!(
                    error.message.contains("authored decimal cannot be written"),
                    "{error}"
                );
            }
            let finite = "179769313486231570000000000000000e276";
            let data = parse_model_data(&source(finite, kind, material)).unwrap();
            assert_eq!(
                exact_material_token(&data, material),
                format!("17976931348623157{}.0", "0".repeat(292))
            );
        }
    }

    #[test]
    fn b17_proven_exact_nominals_are_matched_through_all_value_lists_and_slots() {
        let decimal = r#"{"type":"dynamic_viscosity","value":-9.007199254740993e15}"#;
        let exact = r#"{"type":"dynamic_viscosity","value":-9007199254740993}"#;
        let semantic = format!(
            r#"{{"property_sets":[{{"name":"Exact","object_ids":[],"properties":[
            {{"kind":"list","name":"List","values":[{decimal}]}},
            {{"kind":"bounded","name":"Bounds","upper":{decimal},"lower":{exact},"set_point":{decimal}}},
            {{"kind":"table","name":"Table","defining_values":[{decimal}],"defined_values":[{decimal}]}},
            {{"kind":"enumerated","name":"Enumeration","values":[{decimal}],"enumeration":{{"name":"Domain","values":[{exact}]}}}}
        ]}}]}}"#
        );
        // Check the typed decimal association without requiring a scene owner
        // or a finalized IFC property relationship.
        let mut data = serde_json::from_str::<ModelData>(&semantic).unwrap();
        verify_new_nominal_decimals(&semantic, &mut data).unwrap();
        let mut matched = ExactNominalTargets::new();
        collect_exact_properties(
            &mut data.property_sets[0].properties,
            "properties",
            &mut matched,
        );
        assert_eq!(matched.len(), 8);
        assert!(matched
            .values()
            .all(|value| value.to_step() == "-9007199254740993.0"));
        let before = semantic.replacen(
            decimal,
            r#"{"type":"dynamic_viscosity","value":-1e-400}"#,
            1,
        );
        let error = verify_new_nominal_decimals(&before, &mut data).unwrap_err();
        assert!(
            error
                .message
                .starts_with("property_sets[0].properties[0].values[0].value:"),
            "{error}"
        );
    }

    #[test]
    fn optical_ratio_exact_source_respects_native_names_and_legacy_scopes() {
        for name in [
            "VisibleTransmittance",
            "SolarTransmittance",
            "ThermalIrTransmittance",
            r"Visible\u0054ransmittance",
            "ThermalIrEmissivityFront",
            "ThermalIrEmissivityBack",
            r"ThermalIrEmissivity\u0042ack",
            "VisibleReflectanceBack",
            "VisibleReflectanceFront",
            "SolarReflectanceBack",
            "SolarReflectanceFront",
            r"SolarReflectance\u0046ront",
        ] {
            let optical = |literal: &str| {
                source(literal, "normalised_ratio", true)
                    .replace(
                        r#""property_sets":[{"properties""#,
                        r#""property_sets":[{"name":"Pset_MaterialOptical","properties""#,
                    )
                    .replace(r#""name":"Authored""#, &format!(r#""name":"{name}""#))
            };
            for literal in ["-1e-400", "1.000000000000000001", "0.100000000000000001"] {
                let input = optical(literal);
                let error = parse_model_data(&input).unwrap_err();
                assert!(
                    error
                        .message
                        .contains(".value.value: Pset_MaterialOptical."),
                    "{error}"
                );
                assert!(error.message.contains("without changing its value"));
                assert!(parse_model_data(
                    &input.replace("Pset_MaterialOptical", "Pset_CustomOptical")
                )
                .is_ok());
            }
            for (literal, wanted) in [
                ("0", "0.0"),
                ("-0.00e100", "0.0"),
                ("1.00", "1.0"),
                ("239999999999999960000000000000e-30", "0.23999999999999996"),
            ] {
                let data = parse_model_data(&optical(literal)).unwrap();
                let value =
                    &data.materials[0].property_sets.as_ref().unwrap()[0].properties[0].value;
                let Some(PropertyValue::NormalisedRatio(number)) = value else {
                    panic!("expected authored normalised ratio")
                };
                assert_eq!(crate::spf::Real(*number).to_string(), wanted);
            }
        }
    }

    #[test]
    fn vapor_resistance_factor_exact_source_uses_scoped_recovery_only() {
        for name in [
            "UpperVaporResistanceFactor",
            "LowerVaporResistanceFactor",
            r"LowerVaporResistance\u0046actor",
        ] {
            let factor = |literal: &str| {
                source(literal, "positive_ratio", true)
                    .replace(
                        r#""property_sets":[{"properties""#,
                        r#""property_sets":[{"name":"Pset_MaterialHygroscopic","properties""#,
                    )
                    .replace(r#""name":"Authored""#, &format!(r#""name":"{name}""#))
            };
            for (literal, wanted) in [
                ("0.5000", "0.5"),
                ("1e0", "1.0"),
                ("12.5", "12.5"),
                ("239999999999999960000000000000e-30", "0.23999999999999996"),
            ] {
                let data = parse_model_data(&factor(literal)).unwrap();
                let property = &data.materials[0].property_sets.as_ref().unwrap()[0].properties[0];
                let Some(PropertyValue::PositiveRatio(number)) = property.value else {
                    panic!("expected authored positive ratio")
                };
                assert_eq!(crate::spf::Real(number).to_string(), wanted);
            }
            for literal in ["1e-400", "0.100000000000000001", "9007199254740993"] {
                let error = parse_model_data(&factor(literal)).unwrap_err();
                assert!(
                    error
                        .message
                        .contains(".value.value: Pset_MaterialHygroscopic."),
                    "{error}"
                );
                assert!(error.message.contains("without changing its value"));
            }
            let maximum = "179769313486231570000000000000000e276";
            let data = parse_model_data(&factor(maximum)).unwrap();
            let Some(PropertyValue::PositiveRatio(number)) =
                data.materials[0].property_sets.as_ref().unwrap()[0].properties[0].value
            else {
                panic!("expected authored positive ratio")
            };
            assert_eq!(number, f64::MAX);
            assert!(parse_model_data(
                &factor(maximum).replace("Pset_MaterialHygroscopic", "Pset_CustomHygroscopic")
            )
            .is_err());
        }
    }
}
