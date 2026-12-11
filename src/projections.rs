//! Optional host relationships for explicitly modelled additive features.

use crate::model_data::ProjectionData;
use crate::spf::{Id, Quoted, Writer};
use crate::whole::{self, Ids};
use crate::ExportError;
use std::collections::BTreeMap;

pub(crate) fn write(
    out: &mut Writer,
    ids: &mut Ids,
    projections: &[ProjectionData],
    index: &BTreeMap<&str, Id>,
) -> Result<(), ExportError> {
    for (i, projection) in projections.iter().enumerate() {
        let endpoint = |key: &str, field| {
            index.get(key).copied().ok_or_else(|| {
                ExportError::Manifest(format!(
                    "projections[{i}].{field}: no emitted record for '{key}'"
                ))
            })
        };
        let host = endpoint(&projection.host_id, "host_id")?;
        let feature = endpoint(&projection.projection_id, "projection_id")?;
        let guid = ids.provided_or_new(projection.id.as_deref().unwrap_or_default());
        out.entity(
            "IFCRELPROJECTSELEMENT",
            format_args!(
                "{},$,{},{},{host},{feature}",
                Quoted(&guid),
                whole::optional_text(projection.name.as_deref()),
                whole::optional_text(projection.description.as_deref()),
            ),
        );
    }
    Ok(())
}
