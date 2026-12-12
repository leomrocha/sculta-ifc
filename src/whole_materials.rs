//! Model-authored materials and ordered construction layers for the whole scene.
//!
//! A layer set preserves ordering and thickness without asserting placement.
//! A layer set usage additionally describes a physically located stack, so it
//! is emitted only when the authored placement fits an equivalent IFC body.

use crate::geometry::IfcLength;
use crate::materials::{
    material_pset, occurrence_pset, single, LayerGeometry, Material, MeasureUnits,
};
use crate::model_data::{ModelData, WholeLayerAssignment};
use crate::model_data::LayerAssignmentTarget;
use crate::occurrence;
use crate::schema_records::PreparedRecords;
use crate::schema_values::Schema;
use crate::spf::{Id, Quoted, Real, Writer};
use crate::whole::{list, optional_id, optional_text, Ids};
use crate::whole_geometry::SceneBody;
use crate::wide_properties::{
    MaterialMeasureUnitReuse, MaterialPropertySetData, MaterialPropertyWriter, PropertyUnit,
    PropertyValue,
};
use crate::{ExportError, LayerAxis, LayerKind, LayerSense};
use sculta_core::{math::Vec3, Unit};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Does this occurrence have authored placement information that cannot be
/// represented truthfully without a compatible swept body?
pub(crate) fn requires_positioned_body(data: &ModelData, id: &str) -> bool {
    data.layer_assignments.iter().any(|a| {
        a.element_id.as_deref() == Some(id)
            && (a.axis.is_some()
                || a.sense.is_some()
                || a.offset.is_some()
                || a.wall_axis.is_some())
    })
}

/// Return the exact local-frame swept-body description only for an explicitly
/// positioned construction stack. Unpositioned layer sets never change a body.
pub(crate) fn prepare(
    data: &ModelData,
    id: &str,
    class: &str,
    body: &SceneBody,
    unit: Unit,
) -> Result<Option<LayerGeometry>, ExportError> {
    let Some(assignment) = data
        .layer_assignments
        .iter()
        .find(|a| a.element_id.as_deref() == Some(id))
    else {
        return Ok(None);
    };
    let Some((axis, sense, offset)) = usage(assignment)? else {
        return Ok(None);
    };
    let err = |why: &str| ExportError::Geometry(format!("material layers for '{id}': {why}"));
    if !matches!(
        (class, axis),
        ("IfcWall", LayerAxis::Axis2) | ("IfcSlab" | "IfcPlate", LayerAxis::Axis3)
    ) {
        return Err(err(
            "positioned layer sets require AXIS2 on IfcWall or AXIS3 on IfcSlab or IfcPlate",
        ));
    }
    let (min, max) = rectangular_body_bounds(body).ok_or_else(|| {
        err("explicit layer position requires a representable rectangular swept body")
    })?;
    let scale = IfcLength::model_scale(unit);
    let lo = min.to_array();
    let hi = max.to_array();

    // For a wall, Y = 0 is the reference line of the emitted Axis. For
    // a slab or plate, the swept profile is at the minimum local Z of the body.
    let index = axis.index();
    let reference = if class == "IfcWall" { 0.0 } else { lo[index] };
    let stack = data
        .selected_positioned_type_layers(assignment, class)
        .map_err(|error| ExportError::Manifest(error.to_string()))?
        .unwrap_or(assignment);
    let total = stack.layers.iter().map(|l| l.thickness * scale).sum::<f64>();
    let start = reference + offset * scale;
    let end = match sense {
        LayerSense::Positive => start + total,
        LayerSense::Negative => start - total,
    };
    if !start.is_finite()
        || !end.is_finite()
        || !same_coordinate(start.min(end), lo[index], hi[index] - lo[index])
        || !same_coordinate(start.max(end), hi[index], hi[index] - lo[index])
    {
        return Err(err(
            "layer thickness, sense and offset do not fit the swept body in the declared direction",
        ));
    }
    let wall_axis = if class == "IfcWall" {
        // Positional data explicitly refers to this coordinate frame. If the
        // source omits an interval, the straight body's X extents encode it
        // without guessing any material property or changing the body.
        let span = assignment
            .wall_axis
            .map(|ends| ends.map(|v| v * scale))
            .unwrap_or([lo[0], hi[0]]);
        if !span[0].is_finite() || !span[1].is_finite() || span[0] >= span[1] {
            return Err(err(
                "wall Axis cannot be represented as an increasing interval",
            ));
        }
        Some(span)
    } else {
        None
    };
    Ok(Some(LayerGeometry {
        min,
        max,
        wall_axis,
    }))
}

fn same_coordinate(a: f64, b: f64, extent: f64) -> bool {
    if !a.is_finite() || !b.is_finite() {
        return false;
    }
    let scale = a.abs().max(b.abs()).max(extent.abs());
    let distance = (a - b).abs();
    distance <= 128.0 * f64::EPSILON * scale && distance <= 1.0e-10 * extent.abs()
}

/// Prove every side is exactly one rectangle or two triangles on one
/// diagonal. A bounding box and matching volume alone can accept a different
/// solid. This check is used only when the model explicitly describes a
/// positioned stack needing an equivalent analytic shape in IFC.
fn rectangular_body_bounds(body: &SceneBody) -> Option<(Vec3, Vec3)> {
    if !body.closed || body.points.len() != 8 {
        return None;
    }
    let (min, max) = body.points.iter().fold(
        (Vec3::splat(f64::INFINITY), Vec3::splat(f64::NEG_INFINITY)),
        |(lo, hi), &p| (lo.min(p), hi.max(p)),
    );
    let lo = min.to_array();
    let hi = max.to_array();
    let ext = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    if ext.into_iter().any(|v| !v.is_finite() || v <= 0.0) {
        return None;
    }

    let mut corner_bits = [0u8; 8];
    let mut observed = BTreeSet::new();
    for (&p, bits) in body.points.iter().zip(&mut corner_bits) {
        let coords = p.to_array();
        for axis in 0..3 {
            let at_low = same_coordinate(coords[axis], lo[axis], ext[axis]);
            let at_high = same_coordinate(coords[axis], hi[axis], ext[axis]);
            match (at_low, at_high) {
                (true, false) => {}
                (false, true) => *bits |= 1 << axis,
                _ => return None,
            }
        }
        if !observed.insert(*bits) {
            return None;
        }
    }

    let mut sides = std::array::from_fn::<Vec<Vec<u8>>, 6, _>(|_| Vec::new());
    for face in &body.faces {
        if !(3..=4).contains(&face.len()) {
            return None;
        }
        let corners: Vec<_> = face
            .iter()
            .map(|&idx| corner_bits.get(idx.checked_sub(1)?).copied())
            .collect::<Option<_>>()?;
        if corners.iter().copied().collect::<BTreeSet<_>>().len() != corners.len() {
            return None;
        }
        let side = (0..3).find_map(|axis| {
            let bit = (corners[0] >> axis) & 1;
            corners
                .iter()
                .all(|&corner| (corner >> axis) & 1 == bit)
                .then_some(2 * axis + usize::from(bit))
        })?;
        sides[side].push(corners);
    }
    for faces in sides {
        match faces.as_slice() {
            [quad] if quad.len() == 4 => {
                if quad
                    .iter()
                    .zip(quad.iter().cycle().skip(1))
                    .any(|(&a, &b)| (a ^ b).count_ones() != 1)
                {
                    return None;
                }
            }
            [a, b] if a.len() == 3 && b.len() == 3 => {
                let shared: Vec<_> = a.iter().filter(|v| b.contains(v)).copied().collect();
                if shared.len() != 2 || (shared[0] ^ shared[1]).count_ones() != 2 {
                    return None;
                }
            }
            _ => return None,
        }
    }
    Some((min, max))
}

fn usage(a: &WholeLayerAssignment) -> Result<Option<(LayerAxis, LayerSense, f64)>, ExportError> {
    match (a.axis, a.sense, a.offset) {
        (None, None, None) if a.wall_axis.is_none() => Ok(None),
        (Some(axis), Some(sense), Some(offset)) if offset.is_finite() => {
            if a.wall_axis.is_some() && axis != LayerAxis::Axis2 {
                return Err(ExportError::Manifest(format!(
                    "material layers for '{}': wall_axis applies only to wall AXIS2 usage",
                    a.element_id.as_deref().unwrap_or_default()
                )));
            }
            Ok(Some((axis, sense, offset)))
        }
        _ => Err(ExportError::Manifest(format!(
            "material layers for '{}': positioned usage requires axis, sense, and finite offset",
            a.element_id.as_deref().unwrap_or_default()
        ))),
    }
}

fn write_positioned_layer_usage(
    out: &mut Writer,
    set: Id,
    (axis, sense, offset): (LayerAxis, LayerSense, f64),
    scale: f64,
    reference_extent: Option<f64>,
    target: &str,
) -> Result<Id, ExportError> {
    // The caller must run prepare against the actual written body first.
    if !(offset * scale).is_finite() {
        return Err(ExportError::Manifest(format!(
            "material layers for '{target}': offset overflows declared IFC length units"
        )));
    }
    Ok(out.entity(
        "IFCMATERIALLAYERSETUSAGE",
        format_args!(
            "{set},{},{},{},{}",
            axis.token(),
            sense.token(),
            Real(offset * scale),
            reference_extent.map_or_else(|| "$".to_owned(), |value| Real(value).to_string())
        ),
    ))
}

fn associate_layer_material(
    out: &mut Writer,
    ids: &mut Ids,
    association_id: Option<&str>,
    target_wire: Id,
    definition: Id,
) {
    let association = id_for(ids, association_id);
    out.entity(
        "IFCRELASSOCIATESMATERIAL",
        format_args!("{},$,$,$,({target_wire}),{definition}", Quoted(&association)),
    );
}

fn object<'a>(
    ids: &BTreeMap<&str, Id>,
    classes: &BTreeMap<&str, &'a str>,
    target: &str,
) -> Result<(Id, &'a str), ExportError> {
    let missing = || {
        ExportError::Manifest(format!(
            "material or thermal property target '{target}' does not identify an exported occurrence"
        ))
    };
    Ok((
        *ids.get(target).ok_or_else(missing)?,
        *classes.get(target).ok_or_else(missing)?,
    ))
}

fn material_object(
    ids: &BTreeMap<&str, Id>,
    classes: &BTreeMap<&str, &str>,
    target: &str,
) -> Result<Id, ExportError> {
    let (product, class) = object(ids, classes, target)?;
    let layout = occurrence::lookup(class)?;
    if !(layout.is_element() || layout.is_port())
        || matches!(class, "IfcOpeningElement" | "IfcVirtualElement")
    {
        return Err(ExportError::Manifest(format!(
            "material assignment for '{target}': {class} is not permitted by IfcRelAssociatesMaterial"
        )));
    }
    Ok(product)
}

fn id_for(ids: &mut Ids, authored: Option<&str>) -> String {
    authored.map_or_else(|| ids.allocate(), str::to_owned)
}

fn optional_field(
    entity: &str,
    field: &str,
    value: Option<&str>,
    path: &str,
) -> Result<String, ExportError> {
    let Some(value) = value else {
        return Ok("$".into());
    };
    let schema = Schema::load()?;
    let field = schema
        .entity(entity)
        .and_then(|entity| {
            entity
                .fields
                .iter()
                .find(|candidate| candidate.name == field)
        })
        .ok_or_else(|| ExportError::Manifest(format!("{path}: IFC wire field is unavailable")))?;
    schema.encode(field, &Value::String(value.to_owned()), path, |_| None)
}

const MATERIAL_COMMON: &str = "Pset_MaterialCommon";
const MATERIAL_THERMAL: &str = "Pset_MaterialThermal";
const MATERIAL_MECHANICAL: &str = "Pset_MaterialMechanical";

#[derive(Default)]
struct MaterialPropertyMerges {
    common: Option<usize>,
    thermal: Option<usize>,
}

fn property_set_merges(
    material: &Material,
    path: &str,
) -> Result<MaterialPropertyMerges, ExportError> {
    let mut merges = MaterialPropertyMerges::default();
    let mut names = BTreeMap::new();
    for (index, set) in material
        .property_sets
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .enumerate()
    {
        let Some(name) = set.name.as_deref() else {
            continue;
        };
        let at = format!("{path}.property_sets[{index}]");
        if let Some(previous) = names.insert(name, index) {
            return Err(ExportError::Manifest(format!(
                "{at}.name: duplicate authored material set name {name:?}; first at {path}.property_sets[{previous}].name"
            )));
        }
        match name {
            MATERIAL_COMMON if material.mass_density_kg_m3.is_some() => merges.common = Some(index),
            MATERIAL_THERMAL
                if material.thermal_conductivity_w_m_k.is_some()
                    || material.specific_heat_capacity_j_kg_k.is_some() =>
            {
                merges.thermal = Some(index)
            }
            _ => {}
        }
        for (member_index, member) in set.properties.iter().enumerate() {
            let dedicated = match (name, member.name.as_str()) {
                (MATERIAL_COMMON, "MassDensity") if material.mass_density_kg_m3.is_some() => {
                    "mass_density_kg_m3"
                }
                (MATERIAL_THERMAL, "ThermalConductivity")
                    if material.thermal_conductivity_w_m_k.is_some() =>
                {
                    "thermal_conductivity_w_m_k"
                }
                (MATERIAL_THERMAL, "SpecificHeatCapacity")
                    if material.specific_heat_capacity_j_kg_k.is_some() =>
                {
                    "specific_heat_capacity_j_kg_k"
                }
                _ => continue,
            };
            return Err(ExportError::Manifest(format!(
                "{at}.properties[{member_index}].name: duplicate member {:?} in {name}; already supplied by {path}.{dedicated}",
                member.name
            )));
        }
    }
    Ok(merges)
}

/// Native authoring conflict policy, not an IFC rule for raw material records.
pub(crate) fn validate_property_set_merges(
    material: &Material,
    path: &str,
) -> Result<(), ExportError> {
    property_set_merges(material, path).map(|_| ())
}

fn write_authored_material_set(
    out: &mut Writer,
    properties: &mut MaterialPropertyWriter,
    set: &MaterialPropertySetData,
    path: &str,
    material: Id,
    mut members: Vec<Id>,
) -> Result<(), ExportError> {
    let name = optional_field(
        "IfcMaterialProperties",
        "Name",
        set.name.as_deref(),
        &format!("{path}.name"),
    )?;
    let description = optional_field(
        "IfcMaterialProperties",
        "Description",
        set.description.as_deref(),
        &format!("{path}.description"),
    )?;
    members.extend(properties.emit_set_members(out, set, path)?);
    material_pset(out, name, description, material, &members);
    Ok(())
}

#[derive(Clone, Copy)]
enum MaterialTargetRole {
    Definition,
    ProfileUsage,
}

fn material_set_targets<'data>(
    keys: &'data [String],
    relationship_id: Option<&str>,
    path: &str,
    records: &PreparedRecords<'_, '_>,
    existing_targets: &mut BTreeSet<&'data str>,
    role: MaterialTargetRole,
) -> Result<Vec<Id>, ExportError> {
    if keys.is_empty() {
        if matches!(role, MaterialTargetRole::ProfileUsage) {
            return Err(ExportError::Manifest(format!(
                "{path}.object_ids: at least one authored target is required by IfcMaterialUsageDefinition.AssociatedTo"
            )));
        }
        return match relationship_id {
            Some(_) => Err(ExportError::Manifest(format!(
                "{path}.relationship_id requires nonempty object_ids"
            ))),
            None => Ok(Vec::new()),
        };
    }
    let schema = Schema::load()?;
    let mut seen = BTreeSet::new();
    keys.iter()
        .enumerate()
        .map(|(index, key)| {
            let at = format!("{path}.object_ids[{index}]");
            let error = |why: String| ExportError::Manifest(format!("{at}: {why}"));
            if !seen.insert(key.as_str()) {
                return Err(error(format!("repeated authored GlobalId '{key}'")));
            }
            let (id, class) = records.native_ids()
                .get(key.as_str())
                .zip(records.native_classes().get(key.as_str()))
                .ok_or_else(|| error(format!("unknown authored GlobalId '{key}'")))?;
            let allowed = [
                "IfcElement",
                "IfcElementType",
                "IfcStructuralMember",
                "IfcPort",
            ]
            .iter()
            .any(|expected| schema.is_subtype(class, expected));
            let excluded = ["IfcFeatureElementSubtraction", "IfcVirtualElement"]
                .iter()
                .any(|excluded| schema.is_subtype(class, excluded));
            if !allowed || excluded {
                return Err(error(format!(
                    "target '{key}' has class {class}, not permitted by IfcRelAssociatesMaterial"
                )));
            }
            if matches!(role, MaterialTargetRole::ProfileUsage)
                && !["IfcElement", "IfcStructuralMember"]
                    .iter()
                    .any(|expected| schema.is_subtype(class, expected))
            {
                return Err(error(format!(
                    "target '{key}' has class {class}; IfcMaterialProfileSetUsage requires an IfcElement or IfcStructuralMember occurrence"
                )));
            }
            // IfcObjectDefinition has no generic count limit. Only these
            // occurrences have the inherited WHERE rule, not reusable types.
            if schema.is_subtype(class, "IfcBuiltElement") && !existing_targets.insert(key) {
                return Err(error(format!(
                    "'{key}' already has a material association (IfcBuiltElement.MaxOneMaterialAssociation)"
                )));
            }
            Ok(*id)
        })
        .collect()
}

fn write_set_association(
    out: &mut Writer,
    ids: &mut Ids,
    relationship_id: Option<&str>,
    targets: &[Id],
    definition: Id,
) {
    if !targets.is_empty() {
        let relation = id_for(ids, relationship_id);
        out.entity(
            "IFCRELASSOCIATESMATERIAL",
            format_args!(
                "{},$,$,$,{},{}",
                Quoted(&relation),
                list(targets),
                definition
            ),
        );
    }
}

fn write_constituent_sets<'data>(
    out: &mut Writer,
    ids: &mut Ids,
    data: &'data ModelData,
    material_ids: &BTreeMap<&str, Id>,
    records: &PreparedRecords<'_, '_>,
    existing_targets: &mut BTreeSet<&'data str>,
) -> Result<(), ExportError> {
    for (index, set) in data.material_constituent_sets.iter().enumerate() {
        let at = format!("material_constituent_sets[{index}]");
        let targets = material_set_targets(
            &set.object_ids,
            set.relationship_id.as_deref(),
            &at,
            records,
            existing_targets,
            MaterialTargetRole::Definition,
        )?;
        let members = match &set.constituents {
            None => "$".into(),
            Some(values) => {
                if values.is_empty() {
                    return Err(ExportError::Manifest(format!(
                        "{at}.constituents must be nonempty when supplied"
                    )));
                }
                let mut records = Vec::with_capacity(values.len());
                for (member_index, member) in values.iter().enumerate() {
                    let at = format!("{at}.constituents[{member_index}]");
                    let material =
                        material_ids
                            .get(member.material_key.as_str())
                            .ok_or_else(|| {
                                ExportError::Manifest(format!(
                                    "{at}.material_key: unknown authored material '{}'",
                                    member.material_key
                                ))
                            })?;
                    let fraction = match member.fraction {
                        None => "$".into(),
                        Some(value) if (0.0..=1.0).contains(&value) => Real(value).to_string(),
                        Some(_) => return Err(ExportError::Manifest(format!(
                            "{at}.fraction: IfcNormalisedRatioMeasure requires a finite value in [0, 1]"
                        ))),
                    };
                    let text = |field, value, input| {
                        optional_field(
                            "IfcMaterialConstituent",
                            field,
                            value,
                            &format!("{at}.{input}"),
                        )
                    };
                    let name = text("Name", member.name.as_deref(), "name")?;
                    let description =
                        text("Description", member.description.as_deref(), "description")?;
                    let category = text("Category", member.category.as_deref(), "category")?;
                    records.push(out.entity(
                        "IFCMATERIALCONSTITUENT",
                        format_args!("{name},{description},{material},{fraction},{category}"),
                    ));
                }
                list(&records)
            }
        };
        let name = optional_field(
            "IfcMaterialConstituentSet",
            "Name",
            set.name.as_deref(),
            &format!("{at}.name"),
        )?;
        let description = optional_field(
            "IfcMaterialConstituentSet",
            "Description",
            set.description.as_deref(),
            &format!("{at}.description"),
        )?;
        let definition = out.entity(
            "IFCMATERIALCONSTITUENTSET",
            format_args!("{name},{description},{members}"),
        );
        write_set_association(
            out,
            ids,
            set.relationship_id.as_deref(),
            &targets,
            definition,
        );
    }
    Ok(())
}

/// A new tapered usage can reference a set that is written later.
struct PendingTaperedUsage<'data> {
    at: String,
    id: Id,
    start: Id,
    end_key: &'data str,
    cardinal: String,
    extent: String,
    end_cardinal: String,
}

fn write_profile_sets<'data>(
    out: &mut Writer,
    ids: &mut Ids,
    data: &'data ModelData,
    material_ids: &BTreeMap<&str, Id>,
    records: &PreparedRecords<'_, '_>,
    existing_targets: &mut BTreeSet<&'data str>,
    scale: f64,
) -> Result<(), ExportError> {
    let mut profile_set_ids = BTreeMap::new();
    let mut pending = Vec::new();
    for (index, set) in data.material_profile_sets.iter().enumerate() {
        let at = format!("material_profile_sets[{index}]");
        if set.profiles.is_empty() {
            return Err(ExportError::Manifest(format!(
                "{at}.profiles must be nonempty (IfcMaterialProfileSet.MaterialProfiles)"
            )));
        }
        let targets = material_set_targets(
            &set.object_ids,
            set.relationship_id.as_deref(),
            &at,
            records,
            existing_targets,
            MaterialTargetRole::Definition,
        )?;
        let mut members = Vec::with_capacity(set.profiles.len());
        let mut has_offsets = false;
        for (member_index, member) in set.profiles.iter().enumerate() {
            let at = format!("{at}.profiles[{member_index}]");
            let profile = records.entity_reference(
                &member.profile.r#ref,
                "IfcProfileDef",
                &format!("{at}.profile"),
            )?;
            let material = member
                .material_key
                .as_ref()
                .map(|key| {
                    material_ids.get(key.as_str()).copied().ok_or_else(|| {
                        ExportError::Manifest(format!(
                            "{at}.material_key: unknown authored material '{key}'"
                        ))
                    })
                })
                .transpose()?;
            let priority = match member.priority {
                None => "$".into(),
                Some(value @ 0..=100) => value.to_string(),
                Some(_) => return Err(ExportError::Manifest(format!(
                    "{at}.priority: IfcMaterialProfile.NormalizedPriority requires an integer in [0, 100]"
                ))),
            };
            let text = |field, value, input| {
                optional_field("IfcMaterialProfile", field, value, &format!("{at}.{input}"))
            };
            let name = text("Name", member.name.as_deref(), "name")?;
            let description = text("Description", member.description.as_deref(), "description")?;
            let category = text("Category", member.category.as_deref(), "category")?;
            let material = optional_id(material);
            let common = format!("{name},{description},{material},{profile},{priority},{category}");
            let member_record = match member.offset_values {
                None => out.entity("IFCMATERIALPROFILE", common),
                Some(offsets) => {
                    has_offsets = true;
                    let [lower, upper] = offsets.map(|value| value * scale);
                    for (n, (value, converted)) in
                        offsets.into_iter().zip([lower, upper]).enumerate()
                    {
                        if !converted.is_finite() || (value != 0.0 && converted == 0.0) {
                            return Err(ExportError::Manifest(format!(
                                "{at}.offset_values[{n}]: value cannot be preserved in the declared IFC length unit"
                            )));
                        }
                    }
                    out.entity(
                        "IFCMATERIALPROFILEWITHOFFSETS",
                        format_args!("{common},({},{})", Real(lower), Real(upper)),
                    )
                }
            };
            members.push(member_record);
        }
        let composite = set
            .composite_profile
            .as_ref()
            .map(|value| {
                records.entity_reference(
                    &value.r#ref,
                    "IfcCompositeProfileDef",
                    &format!("{at}.composite_profile"),
                )
            })
            .transpose()?;
        let name = optional_field(
            "IfcMaterialProfileSet",
            "Name",
            set.name.as_deref(),
            &format!("{at}.name"),
        )?;
        let description = optional_field(
            "IfcMaterialProfileSet",
            "Description",
            set.description.as_deref(),
            &format!("{at}.description"),
        )?;
        let definition = out.entity(
            "IFCMATERIALPROFILESET",
            format_args!(
                "{name},{description},{},{}",
                list(&members),
                optional_id(composite)
            ),
        );
        if let Some(key) = set.key.as_deref() {
            if profile_set_ids.insert(key, definition).is_some() {
                return Err(ExportError::Manifest(format!(
                    "{at}.key: duplicate authored profile set key '{key}'"
                )));
            }
        }
        write_set_association(
            out,
            ids,
            set.relationship_id.as_deref(),
            &targets,
            definition,
        );
        for (usage_index, usage) in set.usages.as_deref().unwrap_or(&[]).iter().enumerate() {
            let at = format!("{at}.usages[{usage_index}]");
            let targets = material_set_targets(
                &usage.object_ids,
                usage.relationship_id.as_deref(),
                &at,
                records,
                existing_targets,
                MaterialTargetRole::ProfileUsage,
            )?;
            let cardinal = match usage.cardinal_point {
                None => "$".into(),
                Some(value) if value > 0 => value.to_string(),
                Some(_) => {
                    return Err(ExportError::Manifest(format!(
                    "{at}.cardinal_point: must satisfy IfcCardinalPointReference.GreaterThanZero"
                )))
                }
            };
            let extent = match usage.reference_extent.map(|value| value * scale) {
                Some(converted) if converted.is_finite() && converted > 0.0 => Real(converted).to_string(),
                Some(_) => return Err(ExportError::Manifest(format!(
                    "{at}.reference_extent: IfcPositiveLengthMeasure requires a finite positive value in the declared IFC length unit"
                ))),
                None if has_offsets => return Err(ExportError::Manifest(format!(
                    "{at}.reference_extent: required by IfcMaterialProfileSetUsage when a member is IfcMaterialProfileWithOffsets"
                ))),
                None => "$".into(),
            };
            let placed = if let Some(end_key) = usage.end_profile_set_key.as_deref() {
                let end_cardinal = match usage.cardinal_end_point {
                    None => "$".into(),
                    Some(value) if value > 0 => value.to_string(),
                    Some(_) => {
                        return Err(ExportError::Manifest(format!(
                            "{at}.cardinal_end_point: must satisfy IfcCardinalPointReference.GreaterThanZero"
                        )))
                    }
                };
                // Reserve the usage at the authored position. IFC-SPF permits
                // the association to reference it before the end set is emitted.
                let id = out.reserve();
                pending.push(PendingTaperedUsage {
                    at,
                    id,
                    start: definition,
                    end_key,
                    cardinal,
                    extent,
                    end_cardinal,
                });
                id
            } else {
                if usage.cardinal_end_point.is_some() {
                    return Err(ExportError::Manifest(format!(
                        "{at}.cardinal_end_point: requires end_profile_set_key"
                    )));
                }
                out.entity(
                    "IFCMATERIALPROFILESETUSAGE",
                    format_args!("{definition},{cardinal},{extent}"),
                )
            };
            write_set_association(out, ids, usage.relationship_id.as_deref(), &targets, placed);
        }
    }
    // Leave the relative order and allocation of ordinary profile records
    // unchanged. Only the explicitly requested tapered definitions are pending.
    for usage in pending {
        let end = profile_set_ids.get(usage.end_key).ok_or_else(|| {
            ExportError::Manifest(format!(
                "{}.end_profile_set_key: unknown authored profile set '{}'",
                usage.at, usage.end_key
            ))
        })?;
        out.entity_at(
            usage.id,
            "IFCMATERIALPROFILESETUSAGETAPERING",
            format_args!(
                "{},{},{},{end},{}",
                usage.start, usage.cardinal, usage.extent, usage.end_cardinal
            ),
        );
    }
    Ok(())
}

#[derive(Default)]
pub(crate) struct ExistingUnits {
    metre: Option<Id>,
    cubic_metre: Option<Id>,
    pascal: Option<Id>,
}

impl ExistingUnits {
    pub(crate) fn from_project(ctx: crate::whole::Context, unit: Unit) -> Self {
        Self {
            metre: (IfcLength::for_model(unit).metres() == 1.0).then_some(ctx.length),
            // The project volume is always unprefixed SI, even when its length uses a prefix.
            cubic_metre: Some(ctx.project_volume),
            pascal: ctx.project_pascal,
        }
    }
}

/// IFC resources already emitted by native material authoring.
pub(crate) struct WrittenMaterials<'data> {
    pub(crate) ids: BTreeMap<&'data str, Id>,
    pub(crate) unit_reuse: MaterialMeasureUnitReuse,
}

pub(crate) fn write<'data>(
    out: &mut Writer,
    ids: &mut Ids,
    data: &'data ModelData,
    unit: Unit,
    existing: ExistingUnits,
    records: &PreparedRecords<'_, '_>,
) -> Result<WrittenMaterials<'data>, ExportError> {
    let occurrence_ids = records.native_ids();
    let occurrence_class = records.native_classes();
    let units = MeasureUnits::for_authored(
        out,
        &data.materials,
        data.element_thermal.iter().any(|t| t.common.is_some()),
        existing.metre,
    );

    let mut material_ids = BTreeMap::new();
    let mut material_properties = MaterialPropertyWriter::default();
    material_properties.set_isothermal_factor_aliases(existing.cubic_metre, units.kilogram);
    // Role-local hints. An authored thermal measure already uses an exact
    // unprefixed metre; a project millimetre is not such an alias. Supplying
    // a project Pascal here does not seed the legacy ordinary Pascal cache.
    material_properties.set_vapor_permeability_factor_aliases(
        units.metre.or(existing.metre),
        units.kilogram,
        existing.pascal,
    );
    if let Some(kelvin) = units.kelvin {
        material_properties.reuse_unit(PropertyUnit::Kelvin, kelvin);
    }
    if let Some(conductivity) = units.conductivity {
        // The dedicated path binds the unprefixed watt, metre and kelvin.
        // Keep that exact derived resource for authored W/(m*K) members.
        material_properties.reuse_unit(PropertyUnit::WattPerMetreKelvin, conductivity);
    }
    if let Some(pascal) = existing.pascal.filter(|_| {
        data.materials
            .iter()
            .flat_map(|material| material.property_sets.iter().flatten())
            .any(|set| {
                set.properties.iter().any(|property| {
                    property.unit == Some(PropertyUnit::PascalSecond)
                        || (property.unit == Some(PropertyUnit::Pascal)
                            && (matches!(
                                property.value.as_ref(),
                                Some(PropertyValue::ModulusOfElasticity(_))
                            ) || (property.value.is_none()
                                && set.name.as_deref() == Some(MATERIAL_MECHANICAL)
                                && matches!(
                                    property.name.as_str(),
                                    "YoungModulus" | "ShearModulus"
                                ))))
                })
            })
    }) {
        // Reuse an existing project Pascal for an explicit Pa modulus or
        // Pascal-second override (including unit-only canonical members).
        // Omitted overrides and old pressure-only models keep their wire path.
        material_properties.reuse_unit(PropertyUnit::Pascal, pascal);
    }
    for (index, material) in data.materials.iter().enumerate() {
        let at = format!("materials[{index}]");
        let merges = property_set_merges(material, &at)?;
        let extras = material.property_sets.as_deref().unwrap_or(&[]);
        let set_path = |index| format!("{at}.property_sets[{index}]");
        let description = optional_field(
            "IfcMaterial",
            "Description",
            material.description.as_deref(),
            &format!("{at}.description"),
        )?;
        let category = optional_field(
            "IfcMaterial",
            "Category",
            material.category.as_deref(),
            &format!("{at}.category"),
        )?;
        let material_id = out.entity(
            "IFCMATERIAL",
            format_args!("{},{description},{category}", Quoted(&material.name)),
        );
        material_ids.insert(material.key.as_str(), material_id);
        if let Some(value) = material.mass_density_kg_m3 {
            let p = single(
                out,
                "MassDensity",
                "IFCMASSDENSITYMEASURE",
                value,
                units.density,
            );
            if let Some(index) = merges.common {
                write_authored_material_set(
                    out,
                    &mut material_properties,
                    &extras[index],
                    &set_path(index),
                    material_id,
                    vec![p],
                )?;
            } else {
                material_pset(out, Quoted(MATERIAL_COMMON), "$", material_id, &[p]);
            }
        }
        let mut properties = Vec::new();
        if let Some(value) = material.thermal_conductivity_w_m_k {
            properties.push(single(
                out,
                "ThermalConductivity",
                "IFCTHERMALCONDUCTIVITYMEASURE",
                value,
                units.conductivity,
            ));
        }
        if let Some(value) = material.specific_heat_capacity_j_kg_k {
            properties.push(single(
                out,
                "SpecificHeatCapacity",
                "IFCSPECIFICHEATCAPACITYMEASURE",
                value,
                units.capacity,
            ));
        }
        if !properties.is_empty() {
            if let Some(index) = merges.thermal {
                write_authored_material_set(
                    out,
                    &mut material_properties,
                    &extras[index],
                    &set_path(index),
                    material_id,
                    properties,
                )?;
            } else {
                material_pset(out, Quoted(MATERIAL_THERMAL), "$", material_id, &properties);
            }
        }
        for (index, set) in extras.iter().enumerate() {
            if Some(index) != merges.common && Some(index) != merges.thermal {
                write_authored_material_set(
                    out,
                    &mut material_properties,
                    set,
                    &set_path(index),
                    material_id,
                    Vec::new(),
                )?;
            }
        }
    }

    let scale = IfcLength::model_scale(unit);
    for a in &data.material_assignments {
        let product = material_object(occurrence_ids, occurrence_class, &a.element_id)?;
        let material = material_ids.get(a.material_key.as_str()).ok_or_else(|| {
            ExportError::Manifest(format!(
                "material assignment for '{}': unknown authored material '{}'",
                a.element_id, a.material_key
            ))
        })?;
        let association = id_for(ids, a.association_id.as_deref());
        out.entity(
            "IFCRELASSOCIATESMATERIAL",
            format_args!("{},$,$,$,({product}),{material}", Quoted(&association)),
        );
    }

    let shared_layer_types = data.layer_assignments.iter()
        .filter_map(|row| row.from_type_id.as_deref()).collect::<BTreeSet<_>>();
    let mut shared_layer_ids = BTreeMap::new();
    let mut deferred_layer_usage = Vec::new();
    for (assignment_index, a) in data.layer_assignments.iter().enumerate() {
        let at = format!("layer_assignments[{assignment_index}]");
        let (target_wire, target) = match a.target() {
            Some(LayerAssignmentTarget::Occurrence(id)) => {
                (material_object(occurrence_ids, occurrence_class, id)?, id)
            }
            Some(LayerAssignmentTarget::ElementType(id)) => {
                let (wire, class) = object(occurrence_ids, occurrence_class, id)?;
                if !Schema::load()?.is_subtype(class, "IfcElementType") {
                    return Err(ExportError::Manifest(format!(
                        "{at}.type_id: '{id}' has class {class}; expected an authored IfcElementType"
                    )));
                }
                (wire, id)
            }
            None => {
                return Err(ExportError::Manifest(format!(
                    "{at}: supply exactly one of element_id or type_id"
                )));
            }
        };
        if a.layers.is_empty() && a.from_type_id.is_none() {
            return Err(ExportError::Manifest(format!(
                "material layers for '{target}': IfcMaterialLayerSet requires at least one layer"
            )));
        }
        let usage = usage(a)?;
        let reference_extent = if let Some(value) = a.reference_extent {
            if usage.is_none() {
                return Err(ExportError::Manifest(format!(
                    "{at}.reference_extent: requires explicitly authored layer set usage"
                )));
            }
            let value = value * scale;
            if !value.is_finite() || value <= 0.0 {
                return Err(ExportError::Manifest(format!(
                    "{at}.reference_extent: IfcPositiveLengthMeasure requires a finite positive value in the declared IFC length unit"
                )));
            }
            Some(value)
        } else {
            None
        };
        if let Some(from) = a.from_type_id.as_deref() {
            let placement = usage.ok_or_else(|| ExportError::Manifest(format!(
                "{at}.from_type_id requires AXIS2 or AXIS3, sense and offset"
            )))?;
            // The chosen set may be authored after the wall. Queue only this
            // route so existing rows keep allocation order without a selector.
            deferred_layer_usage.push((a, target_wire, target, from, placement, reference_extent));
            continue;
        }
        let mut layers = Vec::with_capacity(a.layers.len());
        for (i, layer) in a.layers.iter().enumerate() {
            let err = |why: &str| {
                ExportError::Manifest(format!(
                    "material layers for '{target}', layer {}: {why}",
                    i + 1,
                ))
            };
            let material = layer
                .material_key
                .as_deref()
                .map(|key| {
                    material_ids
                        .get(key)
                        .copied()
                        .ok_or_else(|| err(&format!("unknown authored material '{key}'")))
                })
                .transpose()?;
            let ventilated = match layer.kind {
                None => "$",
                Some(LayerKind::Solid) => ".F.",
                Some(LayerKind::AirGap | LayerKind::Ventilated) if material.is_some() => {
                    return Err(err("IFC cavity cannot also reference a material"));
                }
                Some(LayerKind::AirGap) => ".U.",
                Some(LayerKind::Ventilated) => ".T.",
                Some(LayerKind::Discontinuous) => return Err(err(
                    "discontinuous material geometry is not expressible as a constant-thickness IfcMaterialLayer",
                )),
            };
            let thickness = layer.thickness * scale;
            if !thickness.is_finite() || thickness < 0.0 {
                return Err(err(
                    "IfcMaterialLayer.LayerThickness must be finite and nonnegative",
                ));
            }
            if layer
                .category
                .as_ref()
                .is_some_and(|text| text.chars().count() > 255)
            {
                return Err(ExportError::Manifest(format!(
                    "{at}.layers[{i}].category: IfcLabel allows at most 255 characters"
                )));
            }
            let priority = match layer.priority {
                Some(value @ 0..=100) => value.to_string(),
                Some(_) => {
                    return Err(ExportError::Manifest(format!(
                        "{at}.layers[{i}].priority: IfcMaterialLayer.NormalizedPriority requires an integer from 0 to 100"
                    )));
                }
                None => "$".to_owned(),
            };
            let (layer_type, offsets) = if let Some(offsets) = &layer.offsets {
                let at = format!("{at}.layers[{i}].offsets");
                let Some((axis, _, _)) = usage else {
                    return Err(ExportError::Manifest(format!(
                        "{at}: requires explicitly authored layer set usage"
                    )));
                };
                // The published IfcMaterialLayerWithOffsets informal
                // propositions tie edge offsets to the usage's reference
                // extent and require a direction other than the stack axis.
                if offsets.direction == axis {
                    return Err(ExportError::Manifest(format!(
                        "{at}.direction: OffsetDirection must differ from LayerSetDirection"
                    )));
                }
                if reference_extent.is_none() {
                    return Err(ExportError::Manifest(format!(
                        "{at}: requires layer_assignments[{assignment_index}].reference_extent"
                    )));
                }
                let [start, end] = offsets.values.map(|value| value * scale);
                if !start.is_finite() || !end.is_finite() {
                    return Err(ExportError::Manifest(format!(
                        "{at}.values: offsets must be finite in the declared IFC length unit"
                    )));
                }
                (
                    "IFCMATERIALLAYERWITHOFFSETS",
                    format!(
                        ",{},({},{})",
                        offsets.direction.token(),
                        Real(start),
                        Real(end)
                    ),
                )
            } else {
                ("IFCMATERIALLAYER", String::new())
            };
            layers.push(out.entity(
                layer_type,
                format_args!(
                    "{},{},{ventilated},{},{},{},{priority}{offsets}",
                    optional_id(material),
                    Real(thickness),
                    optional_text(layer.name.as_deref()),
                    optional_text(layer.description.as_deref()),
                    optional_text(layer.category.as_deref()),
                ),
            ));
        }
        let set = out.entity(
            "IFCMATERIALLAYERSET",
            format_args!(
                "{},{},{}",
                list(&layers),
                optional_text(a.name.as_deref()),
                optional_text(a.description.as_deref()),
            ),
        );
        if let Some(LayerAssignmentTarget::ElementType(type_id)) = a.target() {
            if shared_layer_types.contains(type_id) && shared_layer_ids.insert(type_id, set).is_some() {
                return Err(ExportError::Manifest(format!(
                    "{at}.type_id: '{type_id}' has multiple authored type layer sets"
                )));
            }
        }
        let definition = if let Some(placement) = usage {
            write_positioned_layer_usage(out, set, placement, scale, reference_extent, target)?
        } else {
            set
        };
        associate_layer_material(out, ids, a.association_id.as_deref(), target_wire, definition);
    }
    for (assignment, target_wire, target, from, placement, reference_extent) in deferred_layer_usage {
        let set = shared_layer_ids.get(from).copied().ok_or_else(|| ExportError::Manifest(format!(
            "layer_assignments[].from_type_id: '{from}' requires an emitted authored type layer set"
        )))?;
        let definition = write_positioned_layer_usage(out, set, placement, scale, reference_extent, target)?;
        associate_layer_material(out, ids, assignment.association_id.as_deref(), target_wire, definition);
    }

    let mut existing_targets = data
        .material_assignments
        .iter()
        .map(|record| record.element_id.as_str())
        .chain(
            data.layer_assignments
                .iter()
                .filter_map(|record| record.element_id.as_deref()),
        )
        .collect();
    write_constituent_sets(
        out,
        ids,
        data,
        &material_ids,
        records,
        &mut existing_targets,
    )?;
    write_profile_sets(
        out,
        ids,
        data,
        &material_ids,
        records,
        &mut existing_targets,
        scale,
    )?;

    for thermal in &data.element_thermal {
        let (product, class) = object(occurrence_ids, occurrence_class, &thermal.element_id)?;
        if let Some(c) = &thermal.common {
            let pset = match class {
                "IfcWall" | "IfcWallStandardCase" => "Pset_WallCommon",
                "IfcSlab" => "Pset_SlabCommon",
                "IfcRoof" => "Pset_RoofCommon",
                "IfcWindow" => "Pset_WindowCommon",
                "IfcDoor" => "Pset_DoorCommon",
                "IfcCurtainWall" => crate::model_data::CURTAIN_WALL_COMMON_PSET,
                _ => return Err(ExportError::Manifest(format!(
                    "thermal properties for '{}': no supported ThermalTransmittance property set for {class}",
                    thermal.element_id
                ))),
            };
            let p = single(
                out,
                "ThermalTransmittance",
                "IFCTHERMALTRANSMITTANCEMEASURE",
                c.u_value_w_m2_k,
                units.transmittance,
            );
            let pset_id = id_for(ids, c.pset_id.as_deref());
            let rel_id = id_for(ids, c.relationship_id.as_deref());
            occurrence_pset(out, pset, &pset_id, &rel_id, product, &[p]);
        }
        if let Some(g) = &thermal.glazing {
            if !matches!(class, "IfcDoor" | "IfcWindow") {
                return Err(ExportError::Manifest(format!(
                    "thermal properties for '{}': Pset_DoorWindowGlazingType applies to doors or windows",
                    thermal.element_id
                )));
            }
            let properties: Vec<_> = [
                ("SolarHeatGainTransmittance", g.shgc),
                ("VisibleLightTransmittance", g.visible_light_transmittance),
                ("SolarTransmittance", g.solar_transmittance),
            ]
            .into_iter()
            .filter_map(|(name, value)| {
                value.map(|v| single(out, name, "IFCNORMALISEDRATIOMEASURE", v, None))
            })
            .collect();
            if properties.is_empty() {
                return Err(ExportError::Manifest(format!(
                    "thermal properties for '{}': glazing requires at least one authored property",
                    thermal.element_id
                )));
            }
            let pset_id = id_for(ids, g.pset_id.as_deref());
            let rel_id = id_for(ids, g.relationship_id.as_deref());
            occurrence_pset(
                out,
                "Pset_DoorWindowGlazingType",
                &pset_id,
                &rel_id,
                product,
                &properties,
            );
        }
    }

    Ok(WrittenMaterials {
        ids: material_ids,
        unit_reuse: material_properties.material_measure_unit_reuse(),
    })
}

#[cfg(test)]
mod tests {
    use super::{
        material_set_targets, prepare, rectangular_body_bounds, write, ExistingUnits,
        MaterialTargetRole,
    };
    use crate::model_data::ModelData;
    use crate::spf::{Id, Writer};
    use crate::whole::Ids;
    use crate::whole_geometry::{self, SceneBody};
    use sculta_core::{instancing::Trs, math::Vec3, primitives::make_box, Unit};
    use serde_json::json;
    use std::collections::{BTreeMap, BTreeSet};

    fn body() -> SceneBody {
        whole_geometry::prepare(
            &make_box(2.0, 0.3, 3.0, 0),
            Trs::IDENTITY,
            Unit::Meter,
            "wall",
        )
        .unwrap()
        .unwrap()
    }

    #[test]
    fn only_explicit_positioned_layers_select_analytic_geometry() {
        let shape = body();
        let data = serde_json::from_value::<ModelData>(json!({
            "layer_assignments": [{
                "element_id": "wall",
                "layers": [{"thickness": 0.1}, {"thickness": 0.2}]
            }]
        }))
        .unwrap();
        assert!(prepare(&data, "wall", "IfcWall", &shape, Unit::Meter)
            .unwrap()
            .is_none());

        let data = serde_json::from_value::<ModelData>(json!({
            "layer_assignments": [{
                "element_id": "wall", "axis": "AXIS2", "sense": "NEGATIVE", "offset": 0.15,
                "wall_axis": [-0.8, 0.9],
                "layers": [{"thickness": 0.1}, {"thickness": 0.2}, {"thickness": 0.0}]
            }]
        }))
        .unwrap();
        let analytic = prepare(&data, "wall", "IfcWall", &shape, Unit::Meter)
            .unwrap()
            .unwrap();
        assert_eq!(analytic.wall_axis, Some([-0.8, 0.9]));
        assert_eq!(analytic.max.y - analytic.min.y, 0.3);
        assert!(prepare(&data, "wall", "IfcRoof", &shape, Unit::Meter).is_err());
    }

    #[test]
    fn rejects_sweeping_an_altered_surface_instead_of_replacing_it_with_a_box() {
        let mut shape = body();
        assert!(rectangular_body_bounds(&shape).is_some());
        // A vertex that lies off its corner would be moved by a swept-box
        // substitution, which is not an export of the authored geometry.
        shape.points[0] += Vec3::new(0.01, 0.0, 0.0);
        assert!(rectangular_body_bounds(&shape).is_none());
    }

    #[test]
    fn retains_cavity_membrane_material_and_independent_thermal_values() {
        let data = serde_json::from_value::<ModelData>(json!({
            "materials": [{
                "key": "board", "name": "Authored board",
                "mass_density_kg_m3": 450.0, "thermal_conductivity_w_m_k": 0.175,
                "specific_heat_capacity_j_kg_k": 1400.0
            }],
            "layer_assignments": [{
                "element_id": "roof", "name": "Authored buildup",
                "layers": [
                    {"material_key": "board", "thickness": 40.0, "kind": "SOLID", "name": "Board"},
                    {"thickness": 50.0, "kind": "AIR_GAP", "name": "Air gap"},
                    {"thickness": 0.0, "name": "Membrane"},
                    {"thickness": 15.0, "kind": "VENTILATED", "name": "Vented gap"}
                ]
            }],
            "material_assignments": [{"element_id": "covering", "material_key": "board"}],
            "element_thermal": [
                {"element_id": "roof", "common": {"u_value_w_m2_k": 0.226}},
                {"element_id": "window", "glazing": {
                    "shgc": 0.571, "visible_light_transmittance": 0.723, "solar_transmittance": 0.49
                }}
            ]
        }))
        .unwrap();
        let mut out = Writer::new();
        let ids = BTreeMap::from([
            ("roof", out.reserve()),
            ("window", out.reserve()),
            ("covering", out.reserve()),
        ]);
        let classes = BTreeMap::from([
            ("roof", "IfcRoof"),
            ("window", "IfcWindow"),
            ("covering", "IfcCovering"),
        ]);
        let mut guids = Ids::new();
        let records = crate::schema_records::prepare(&mut out, &mut guids, &[], &ids, &classes)
            .expect("prepare native material fixture records");
        write(
            &mut out,
            &mut guids,
            &data,
            Unit::Millimeter,
            ExistingUnits::default(),
            &records,
        )
        .unwrap();
        let text = out.finish();
        let board = text.find(",40.0,.F.,'Board'").unwrap();
        let gap = text.find("($,50.0,.U.,'Air gap'").unwrap();
        let membrane = text.find("($,0.0,$,'Membrane'").unwrap();
        let vented = text.find("($,15.0,.T.,'Vented gap'").unwrap();
        assert!(board < gap && gap < membrane && membrane < vented);
        assert!(text.contains("IFCMATERIALLAYERSET("));
        assert!(!text.contains("IFCMATERIALLAYERSETUSAGE("));
        assert_eq!(text.matches("IFCMATERIAL(").count(), 1);
        assert_eq!(text.matches("IFCRELASSOCIATESMATERIAL(").count(), 2);
        for expected in [
            "IFCMASSDENSITYMEASURE(450.0)",
            "IFCTHERMALCONDUCTIVITYMEASURE(0.175)",
            "IFCSPECIFICHEATCAPACITYMEASURE(1400.0)",
            "Pset_RoofCommon",
            "'ThermalTransmittance',$,IFCTHERMALTRANSMITTANCEMEASURE(0.226)",
            "'SolarHeatGainTransmittance',$,IFCNORMALISEDRATIOMEASURE(0.571)",
            "'VisibleLightTransmittance',$,IFCNORMALISEDRATIOMEASURE(0.723)",
            "'SolarTransmittance',$,IFCNORMALISEDRATIOMEASURE(0.49)",
        ] {
            assert!(text.contains(expected), "{expected}");
        }
    }

    #[test]
    fn no_authored_material_data_means_no_material_units_or_relationships() {
        let mut out = Writer::new();
        let mut guids = Ids::new();
        let native_ids = BTreeMap::new();
        let native_classes = BTreeMap::new();
        let records =
            crate::schema_records::prepare(&mut out, &mut guids, &[], &native_ids, &native_classes)
                .expect("prepare empty material fixture records");
        write(
            &mut out,
            &mut guids,
            &ModelData::default(),
            Unit::Meter,
            ExistingUnits::default(),
            &records,
        )
        .unwrap();
        let text = out.finish();
        assert!(!text.contains("IFCMATERIAL"));
        assert!(!text.contains("IFCSIUNIT"));
        assert!(!text.contains("IFCDERIVEDUNIT"));
    }

    #[test]
    fn authored_pascal_second_uses_the_existing_project_pascal_only_for_new_overrides() {
        for viscosity in [
            json!({"kind":"single","name":"DynamicViscosity","value":null,"unit":"Pa·s"}),
            json!({"kind":"single","name":"DynamicViscosity","value":{"type":"dynamic_viscosity","value":-1}}),
        ] {
            let explicit = viscosity.get("unit").is_some();
            let data: ModelData = serde_json::from_value(json!({
                "materials":[{"key":"sample","name":"Synthetic stock","property_sets":[
                    {"name":"Pset_MaterialMechanical","properties":[viscosity]},
                    {"name":"Authored","properties":[
                        {"kind":"single","name":"Pressure","value":{"type":"pressure","value":2},"unit":"Pa"}
                    ]}
                ]}]
            }))
            .expect("decode authored viscosity and legacy pressure sample");
            let mut out = Writer::new();
            let mut guids = Ids::new();
            let project_pascal = out.entity("IFCSIUNIT", "*,.PRESSUREUNIT.,$,.PASCAL.");
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let records = crate::schema_records::prepare(
                &mut out,
                &mut guids,
                &[],
                &native_ids,
                &native_classes,
            )
            .expect("prepare empty material fixture records");
            write(
                &mut out,
                &mut guids,
                &data,
                Unit::Meter,
                ExistingUnits {
                    pascal: Some(project_pascal),
                    ..ExistingUnits::default()
                },
                &records,
            )
            .expect("write material properties without adding a project unit");
            let text = out.finish();
            if explicit {
                assert!(text.contains(&format!("=IFCDERIVEDUNITELEMENT({project_pascal},1);")));
                assert!(text.contains(".DYNAMICVISCOSITYUNIT.,$,$);"));
                assert!(text.contains("=IFCPROPERTYSINGLEVALUE('DynamicViscosity',$,$,#"));
                assert_eq!(
                    text.matches("=IFCSIUNIT(*,.PRESSUREUNIT.,$,.PASCAL.);")
                        .count(),
                    1
                );
            } else {
                assert!(!text.contains(".DYNAMICVISCOSITYUNIT."));
                assert!(text.contains(
                    "=IFCPROPERTYSINGLEVALUE('DynamicViscosity',$,IFCDYNAMICVISCOSITYMEASURE(-1.0),$);"
                ));
                // Keep the preceding cache path for unrelated pressure-only uses.
                assert_eq!(
                    text.matches("=IFCSIUNIT(*,.PRESSUREUNIT.,$,.PASCAL.);")
                        .count(),
                    2
                );
            }
        }
    }

    fn write_project_materials(data: &ModelData, unit: Unit) -> (String, Id) {
        let mut out = Writer::new();
        let mut guids = Ids::new();
        let ctx = crate::whole::context_with(&mut out, &mut guids, unit, data, "model.ifc");
        let native_ids = BTreeMap::new();
        let native_classes = BTreeMap::new();
        let records =
            crate::schema_records::prepare(&mut out, &mut guids, &[], &native_ids, &native_classes)
                .expect("prepare unassociated source materials");
        write(
            &mut out,
            &mut guids,
            data,
            unit,
            ExistingUnits::from_project(ctx, unit),
            &records,
        )
        .expect("write project and independent materials");
        (out.finish(), ctx.project_volume)
    }

    fn unique_step_id<'a>(text: &'a str, rhs: &str) -> &'a str {
        let ids: Vec<_> = text
            .lines()
            .filter_map(|line| line.split_once('='))
            .filter_map(|(id, entity)| (entity == rhs).then_some(id))
            .collect();
        assert_eq!(ids.len(), 1, "{rhs}");
        ids[0]
    }

    #[test]
    fn moisture_capacity_reuses_the_project_volume_and_available_native_mass_factor() {
        for (unit, prior) in [
            (Unit::Millimeter, Some("mass_density_kg_m3")),
            (Unit::Meter, Some("specific_heat_capacity_j_kg_k")),
            (Unit::Foot, None),
        ] {
            let mut materials = vec![json!({
                "key":"moisture","name":"Authored moisture stock","property_sets":[
                    {"name":"Pset_MaterialHygroscopic","properties":[
                        {"kind":"single","name":"IsothermalMoistureCapacity","value":null,"unit":"m³/kg"}
                    ]}
                ]
            })];
            if let Some(field) = prior {
                let mut unrelated = json!({"key":"other","name":"Existing dedicated unit user"});
                unrelated[field] = json!(17.0);
                materials.push(unrelated);
            }
            let data: ModelData = serde_json::from_value(json!({"materials": materials}))
                .expect("decode explicit moisture-capacity unit and independent prior facts");
            let (text, volume) = write_project_materials(&data, unit);
            let cubic_metre = unique_step_id(&text, "IFCSIUNIT(*,.VOLUMEUNIT.,$,.CUBIC_METRE.);");
            let kilogram = unique_step_id(&text, "IFCSIUNIT(*,.MASSUNIT.,.KILO.,.GRAM.);");
            assert_eq!(cubic_metre, volume.to_string());
            let (derived, factors) = text
                .lines()
                .filter_map(|line| line.split_once("=IFCDERIVEDUNIT(("))
                .find_map(|(id, body)| {
                    body.strip_suffix("),.ISOTHERMALMOISTURECAPACITYUNIT.,$,$);")
                        .map(|factors| (id, factors))
                })
                .expect("one explicit derived moisture unit");
            let (vf, kf) = factors.split_once(',').expect("volume and mass factors");
            assert!(text.contains(&format!("{vf}=IFCDERIVEDUNITELEMENT({cubic_metre},1);")));
            assert!(text.contains(&format!("{kf}=IFCDERIVEDUNITELEMENT({kilogram},-1);")));
            assert!(text.contains(&format!(
                "=IFCPROPERTYSINGLEVALUE('IsothermalMoistureCapacity',$,$,{derived});"
            )));
            let assignment = text
                .lines()
                .find_map(|line| line.split_once("=IFCUNITASSIGNMENT(("))
                .expect("original unit assignment")
                .1
                .strip_suffix("));")
                .expect("valid unit assignment text");
            let declared: Vec<_> = assignment.split(',').collect();
            assert_eq!(declared.len(), 3);
            assert!(declared.contains(&cubic_metre));
            assert!(!declared.contains(&kilogram) && !declared.contains(&derived));
        }
    }

    #[test]
    fn unset_moisture_capacity_unit_does_not_change_older_generic_unit_caches() {
        let data: ModelData = serde_json::from_value(json!({
            "materials":[{"key":"sample","name":"Independent stock","mass_density_kg_m3":17.0,
                "property_sets":[
                    {"name":"Pset_MaterialHygroscopic","properties":[
                        {"kind":"single","name":"IsothermalMoistureCapacity",
                         "value":{"type":"isothermal_moisture_capacity","value":-0.125}}
                    ]},
                    {"name":"ExplicitGenericQuantities","properties":[
                        {"kind":"single","name":"Volume","value":{"type":"volume","value":1},"unit":"m3"},
                        {"kind":"single","name":"Mass","value":{"type":"mass","value":2},"unit":"kg"}
                    ]}
                ]
            }]
        }))
        .expect("decode independent old generic units and a value-only new fact");
        let (text, _) = write_project_materials(&data, Unit::Meter);
        assert!(text.contains(
            "=IFCPROPERTYSINGLEVALUE('IsothermalMoistureCapacity',$,IFCISOTHERMALMOISTURECAPACITYMEASURE(-0.125),$);"
        ));
        assert!(!text.contains(".ISOTHERMALMOISTURECAPACITYUNIT."));
        // The hints never populate the ordinary caches: dedicated and generic
        // declarations retain the two separate resources they already used.
        assert_eq!(
            text.matches("=IFCSIUNIT(*,.VOLUMEUNIT.,$,.CUBIC_METRE.);")
                .count(),
            2
        );
        assert_eq!(
            text.matches("=IFCSIUNIT(*,.MASSUNIT.,.KILO.,.GRAM.);")
                .count(),
            2
        );
        assert_eq!(text.matches("=IFCDERIVEDUNIT(").count(), 1);
    }

    #[test]
    fn vapor_permeability_reuses_exact_length_and_project_pressure_without_seeding_ordinary_pa() {
        for (unit, density) in [
            (Unit::Meter, None),
            (Unit::Millimeter, Some(17.0)),
            (Unit::Millimeter, None),
            (Unit::Foot, None),
        ] {
            let data: ModelData = serde_json::from_value(json!({
                "objects":[{"select":{"kind":"part","name":"tendon"},"ifc_class":"IfcTendon",
                    "attributes":{"PreStress":1400000000.0}}],
                "materials":[{"key":"sample","name":"Synthetic stock","mass_density_kg_m3":density,
                    "property_sets":[
                        {"name":"Pset_MaterialHygroscopic","properties":[
                            {"kind":"single","name":"VaporPermeability","value":null,"unit":"kg/(s*m*Pa)"}
                        ]},
                        {"name":"Authored","properties":[
                            {"kind":"single","name":"Pressure","value":{"type":"pressure","value":2},"unit":"Pa"}
                        ]}
                    ]}]
            }))
            .expect("decode exact vapour factor and independent ordinary pressure");
            let (text, _) = write_project_materials(&data, unit);
            let assignment = text
                .lines()
                .find_map(|line| line.split_once("=IFCUNITASSIGNMENT(("))
                .unwrap()
                .1
                .strip_suffix("));")
                .unwrap();
            let declared: Vec<_> = assignment.split(',').collect();
            let pressure_rhs = "IFCSIUNIT(*,.PRESSUREUNIT.,$,.PASCAL.);";
            let project_pascal = *declared
                .iter()
                .find(|id| text.contains(&format!("{id}={pressure_rhs}")))
                .expect("project Pa for independent PreStress");
            let metre = unique_step_id(&text, "IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);");
            let kilogram = unique_step_id(&text, "IFCSIUNIT(*,.MASSUNIT.,.KILO.,.GRAM.);");
            let second = unique_step_id(&text, "IFCSIUNIT(*,.TIMEUNIT.,$,.SECOND.);");
            let (derived, factors) = text
                .lines()
                .filter_map(|line| line.split_once("=IFCDERIVEDUNIT(("))
                .find_map(|(id, body)| {
                    body.strip_suffix("),.VAPORPERMEABILITYUNIT.,$,$);")
                        .map(|factors| (id, factors))
                })
                .expect("one explicit vapour-permeability unit");
            let factors: Vec<_> = factors.split(',').collect();
            assert_eq!(factors.len(), 4);
            for (factor, (base, exponent)) in factors.into_iter().zip([
                (kilogram, 1),
                (second, -1),
                (metre, -1),
                (project_pascal, -1),
            ]) {
                assert!(text.contains(&format!(
                    "{factor}=IFCDERIVEDUNITELEMENT({base},{exponent});"
                )));
            }
            assert_eq!(declared.len(), 4);
            assert_eq!(declared.contains(&metre), unit != Unit::Millimeter);
            for local in [kilogram, second, derived] {
                assert!(!declared.contains(&local));
            }
            assert!(text.contains(&format!(
                "=IFCPROPERTYSINGLEVALUE('VaporPermeability',$,$,{derived});"
            )));
            let ordinary_pa = text
                .lines()
                .find_map(|line| {
                    line.split_once("=IFCPROPERTYSINGLEVALUE('Pressure',$,IFCPRESSUREMEASURE(2.0),")
                })
                .unwrap()
                .1
                .strip_suffix(");")
                .unwrap();
            assert_ne!(ordinary_pa, project_pascal);
            assert!(text.contains(&format!("{ordinary_pa}={pressure_rhs}")));
        }
    }

    #[test]
    fn profile_usage_target_role_has_occurrences_and_the_structural_annex_role() {
        let mut out = Writer::new();
        let mut guids = Ids::new();
        let classes = BTreeMap::from([
            ("beam", "IfcBeam"),
            ("analysis-member", "IfcStructuralCurveMember"),
            ("type", "IfcBeamType"),
            ("port", "IfcDistributionPort"),
            ("opening", "IfcOpeningElement"),
            ("virtual", "IfcVirtualElement"),
        ]);
        let native_ids = classes.keys().map(|&name| (name, out.reserve())).collect();
        let records =
            crate::schema_records::prepare(&mut out, &mut guids, &[], &native_ids, &classes)
                .expect("prepare synthetic role names and IDs");
        let ordinary = [String::from("type"), String::from("port")];
        let occurrences = [String::from("beam"), String::from("analysis-member")];
        let targets = |keys: &[String], role| {
            material_set_targets(
                keys,
                None,
                "usage-fixture",
                &records,
                &mut BTreeSet::new(),
                role,
            )
        };
        assert_eq!(
            targets(&ordinary, MaterialTargetRole::Definition)
                .expect("ordinary set can link to types and ports")
                .len(),
            2
        );
        assert_eq!(
            targets(&occurrences, MaterialTargetRole::ProfileUsage)
                .expect("profile usage can link to modeled or structural analysis occurrences")
                .len(),
            2
        );
        for rejected in ["type", "port", "opening", "virtual"] {
            assert!(
                targets(&[rejected.to_owned()], MaterialTargetRole::ProfileUsage).is_err(),
                "usage accepted {rejected}"
            );
        }
    }
}
