//! Opt-in IFC 4.3.2.0 (IFC4X3_ADD2) export of a Sculta scene.

use sculta_core::Scene;
use std::fmt;

mod boundary;
mod connections;
mod door_lining;
mod geometry;
mod ifc;
mod materials;
pub mod model_data;
mod occurrence;
mod opening;
mod placement;
mod presentation_layer;
mod projections;
mod schema_records;
mod schema_values;
mod source_appearance;
mod spf;
mod whole;
mod whole_geometry;
mod whole_materials;
mod whole_model;
mod whole_semantics;
mod wide_curves;
mod wide_properties;
mod wide_references;
mod zone;

pub use boundary::{
    BoundaryKind, BoundarySurface, BoundaryType, Exposure, SpaceBoundary, SpaceBoundaryLevel,
};
pub use connections::{
    ConnectionCurveGeometry, ConnectionPointEccentricity, ConnectionPointGeometry,
    ConnectionSurfaceGeometry, DirectConnectionPointGeometry, ElementConnection, ElementContactSurface,
    ElementInterference, FlowControlConnection, PathConnection, PathConnectionGeometry,
    PathConnectionType, RealizingElementConnection,
};
pub use door_lining::DoorLiningProperties;
pub use materials::{
    LayerAxis, LayerKind, LayerSense, Material, MaterialConstituent, MaterialConstituentSet,
    MaterialProfile, MaterialProfileReference, MaterialProfileSet, MaterialProfileUsage,
};
pub use opening::OpeningMode;
pub use placement::Placement;
pub use presentation_layer::PresentationLayer;
pub use schema_records::AuthoredRecord;
pub use wide_curves::{
    CurveData, CurveItem, CurveRole, CurveSegment, TrimAngleUnit, TrimBasis, TrimPreference,
    TrimSelect,
};
pub use wide_properties::{
    CurveInterpolation, EnumerationData, LogicalValue, MaterialPropertySetData,
    MaterialSingleProperty, PropertyData, PropertyReference, PropertySetData, PropertyUnit,
    PropertyValue,
};
pub use wide_references::{schema_fragment as reference_schema_fragment, ReferenceData};
pub use zone::{Zone, ZoneType};
pub const SCHEMA: &str = "IFC4X3_ADD2";

/// Positional EXPRESS fields and wire types from the pinned IFC 4.3.2.0 schema.
/// This dictionary is not a feature coverage or conformance statement.
pub fn express_wire_schema() -> &'static str {
    include_str!("../schema/ifc4x3-add2-wire.json")
}

/// Property and quantity template definitions from the published IFC 4.3.2.0
/// Annex A archive. Reading the catalog adds no values or objects to a model.
pub fn annex_a_catalog() -> &'static str {
    include_str!("../schema/ifc4x3-add2-annex-a.json")
}

/// Exact failures encountered while encoding source model data as IFC.
#[derive(Debug)]
pub enum ExportError {
    Manifest(String),
    Geometry(String),
}

impl fmt::Display for ExportError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Manifest(msg) => write!(out, "IFC model data: {msg}"),
            Self::Geometry(msg) => write!(out, "geometry: {msg}"),
        }
    }
}

impl std::error::Error for ExportError {}

/// Serialize every placed occurrence in the evaluated scene. This entry point
/// does not inspect a selection list or require building metadata.
pub fn export_scene_ifc(scene: &Scene, filename: &str) -> Result<Vec<u8>, ExportError> {
    export_scene_ifc_with_data(scene, &model_data::ModelData::default(), filename)
}

/// Serialize the whole scene with optional, model-authored IFC data.
pub fn export_scene_ifc_with_data(
    scene: &Scene,
    data: &model_data::ModelData,
    filename: &str,
) -> Result<Vec<u8>, ExportError> {
    whole_model::export(scene, data, filename)
}
