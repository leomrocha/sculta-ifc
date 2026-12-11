//! Authored material data types and shared IFC measure writers.

use crate::spf::{Id, Quoted, Real, Writer};
use sculta_core::math::Vec3;
use serde::Deserialize;
use std::fmt;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Material {
    pub key: String,
    pub name: String,
    pub description: Option<String>,
    pub category: Option<String>,
    pub mass_density_kg_m3: Option<f64>,
    pub thermal_conductivity_w_m_k: Option<f64>,
    pub specific_heat_capacity_j_kg_k: Option<f64>,
    /// Optional authored single-value property groups on this exact material.
    pub property_sets: Option<Vec<crate::wide_properties::MaterialPropertySetData>>,
}

/// One authored role in an IFC material constituent set.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialConstituent {
    pub material_key: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub fraction: Option<f64>,
    pub category: Option<String>,
}

/// An unordered IFC set of materials used for named parts of an element.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialConstituentSet {
    pub name: Option<String>,
    pub description: Option<String>,
    pub relationship_id: Option<String>,
    #[serde(default)]
    pub object_ids: Vec<String>,
    /// Omitted and explicit null both mean the absent IFC attribute.
    pub constituents: Option<Vec<MaterialConstituent>>,
}

/// File-local alias of an existing authored IFC profile resource.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialProfileReference {
    pub r#ref: String,
}

/// One authored member of an ordered IFC material profile set.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialProfile {
    pub name: Option<String>,
    pub description: Option<String>,
    pub material_key: Option<String>,
    pub profile: MaterialProfileReference,
    pub priority: Option<i64>,
    pub category: Option<String>,
    /// Ordered lower and upper longitudinal offsets in Sculta scene units.
    pub offset_values: Option<[f64; 2]>,
}

/// A plain material profile set, with no placement or shape substitution.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialProfileSet {
    /// Optional local identifier for an explicitly referenced taper end set.
    pub key: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub relationship_id: Option<String>,
    #[serde(default)]
    pub object_ids: Vec<String>,
    pub profiles: Vec<MaterialProfile>,
    pub composite_profile: Option<MaterialProfileReference>,
    pub usages: Option<Vec<MaterialProfileUsage>>,
}

/// Authored occurrence usage of a profile set, independent of body export.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialProfileUsage {
    #[serde(default)]
    pub object_ids: Vec<String>,
    pub relationship_id: Option<String>,
    pub cardinal_point: Option<i64>,
    /// Length in Sculta scene units. Required for usage of offset profiles at the start.
    pub reference_extent: Option<f64>,
    pub end_profile_set_key: Option<String>,
    pub cardinal_end_point: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum LayerAxis {
    Axis1,
    Axis2,
    Axis3,
}

impl LayerAxis {
    pub(crate) fn index(self) -> usize {
        match self {
            Self::Axis1 => 0,
            Self::Axis2 => 1,
            Self::Axis3 => 2,
        }
    }
    pub(crate) fn token(self) -> &'static str {
        match self {
            Self::Axis1 => ".AXIS1.",
            Self::Axis2 => ".AXIS2.",
            Self::Axis3 => ".AXIS3.",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum LayerSense {
    Positive,
    Negative,
}

impl LayerSense {
    pub(crate) fn token(self) -> &'static str {
        match self {
            Self::Positive => ".POSITIVE.",
            Self::Negative => ".NEGATIVE.",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LayerKind {
    Solid,
    AirGap,
    Ventilated,
    Discontinuous,
}

pub(crate) struct LayerGeometry {
    pub(crate) min: Vec3,
    pub(crate) max: Vec3,
    pub(crate) wall_axis: Option<[f64; 2]>,
}

pub(crate) fn material_pset(
    out: &mut Writer,
    name: impl fmt::Display,
    description: impl fmt::Display,
    material: Id,
    properties: &[Id],
) {
    out.entity(
        "IFCMATERIALPROPERTIES",
        format_args!("{name},{description},{},{material}", IdSet(properties)),
    );
}

pub(crate) fn occurrence_pset(
    out: &mut Writer,
    name: &str,
    id: &str,
    relation: &str,
    product: Id,
    properties: &[Id],
) {
    let set = out.entity(
        "IFCPROPERTYSET",
        format_args!("{},$,{},$,{}", Quoted(id), Quoted(name), IdSet(properties)),
    );
    out.entity(
        "IFCRELDEFINESBYPROPERTIES",
        format_args!("{},$,$,$,({product}),{set}", Quoted(relation)),
    );
}

pub(crate) fn single(
    out: &mut Writer,
    name: &str,
    measure: &str,
    value: f64,
    unit: Option<Id>,
) -> Id {
    out.entity(
        "IFCPROPERTYSINGLEVALUE",
        format_args!(
            "{},$,{measure}({}),{}",
            Quoted(name),
            Real(value),
            UnitId(unit)
        ),
    )
}

struct UnitId(Option<Id>);
impl fmt::Display for UnitId {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(id) => write!(out, "{id}"),
            None => out.write_str("$"),
        }
    }
}

struct IdSet<'a>(&'a [Id]);
impl fmt::Display for IdSet<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("(")?;
        for (i, id) in self.0.iter().enumerate() {
            if i > 0 {
                out.write_str(",")?;
            }
            write!(out, "{id}")?;
        }
        out.write_str(")")
    }
}

pub(crate) struct MeasureUnits {
    /// Unprefixed SI metre, when already used by the authored thermal measures.
    pub(crate) metre: Option<Id>,
    pub(crate) kelvin: Option<Id>,
    pub(crate) kilogram: Option<Id>,
    pub(crate) density: Option<Id>,
    pub(crate) conductivity: Option<Id>,
    pub(crate) capacity: Option<Id>,
    pub(crate) transmittance: Option<Id>,
}
impl MeasureUnits {
    pub(crate) fn for_authored(
        out: &mut Writer,
        materials: &[Material],
        u: bool,
        project_metre: Option<Id>,
    ) -> Self {
        let d = materials.iter().any(|m| m.mass_density_kg_m3.is_some());
        let k = materials
            .iter()
            .any(|m| m.thermal_conductivity_w_m_k.is_some());
        let c = materials
            .iter()
            .any(|m| m.specific_heat_capacity_j_kg_k.is_some());
        let metre = (d || k || u).then(|| {
            project_metre.unwrap_or_else(|| out.entity("IFCSIUNIT", "*,.LENGTHUNIT.,$,.METRE."))
        });
        let kg = (d || c).then(|| out.entity("IFCSIUNIT", "*,.MASSUNIT.,.KILO.,.GRAM."));
        let kelvin = (k || c || u)
            .then(|| out.entity("IFCSIUNIT", "*,.THERMODYNAMICTEMPERATUREUNIT.,$,.KELVIN."));
        let w = (k || u).then(|| out.entity("IFCSIUNIT", "*,.POWERUNIT.,$,.WATT."));
        let j = c.then(|| out.entity("IFCSIUNIT", "*,.ENERGYUNIT.,$,.JOULE."));
        let density = kg
            .zip(metre)
            .filter(|_| d)
            .map(|(kg, m)| derived(out, ".MASSDENSITYUNIT.", None, &[(kg, 1), (m, -3)]));
        // ADD2 has no THERMALCONDUCTIVITYUNIT enumerator. Conductance W/K is
        // dimensionally different; use a named USERDEFINED derived unit for W/(m K).
        let conductivity = w
            .zip(metre)
            .zip(kelvin)
            .filter(|_| k)
            .map(|((w, m), kelvin)| {
                derived(
                    out,
                    ".USERDEFINED.",
                    Some("ThermalConductivity"),
                    &[(w, 1), (m, -1), (kelvin, -1)],
                )
            });
        let capacity = j.zip(kg).zip(kelvin).map(|((j, kg), kelvin)| {
            derived(
                out,
                ".SPECIFICHEATCAPACITYUNIT.",
                None,
                &[(j, 1), (kg, -1), (kelvin, -1)],
            )
        });
        let transmittance = w
            .zip(metre)
            .zip(kelvin)
            .filter(|_| u)
            .map(|((w, m), kelvin)| {
                derived(
                    out,
                    ".THERMALTRANSMITTANCEUNIT.",
                    None,
                    &[(w, 1), (m, -2), (kelvin, -1)],
                )
            });
        Self {
            metre,
            kelvin,
            kilogram: kg,
            density,
            conductivity,
            capacity,
            transmittance,
        }
    }
}

fn derived(out: &mut Writer, unit_type: &str, label: Option<&str>, exponents: &[(Id, i32)]) -> Id {
    let ids: Vec<_> = exponents
        .iter()
        .map(|(unit, e)| out.entity("IFCDERIVEDUNITELEMENT", format_args!("{unit},{e}")))
        .collect();
    out.entity(
        "IFCDERIVEDUNIT",
        format_args!(
            "{},{unit_type},{},$",
            IdSet(&ids),
            crate::whole::optional_text(label)
        ),
    )
}
