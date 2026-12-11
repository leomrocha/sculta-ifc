use serde::Deserialize;

/// An authored layer of complete Body representations, selected by product GlobalId.
///
/// IFC presentation layers are not IfcRoot entities. The optional identifier
/// is written to IfcPresentationLayerAssignment.Identifier, not as a GlobalId.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresentationLayer {
    pub name: String,
    pub product_ids: Vec<String>,
    pub identifier: Option<String>,
    pub description: Option<String>,
}
