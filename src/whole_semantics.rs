//! Optional authored quantities, reusable types, classifications, georeferencing,
//! and distribution-system relations. No values are inferred from geometry.

use crate::geometry::IfcLength;
use crate::model_data::{ModelData, QuantityData, QuantityKind, TypeData};
use crate::occurrence::{self, Class};
use crate::schema_records::{PreparedRecords, ShapeAspectOwner};
use crate::schema_values::Schema;
use crate::spf::{Id, Quoted, Real, Writer};
use crate::whole::{list, optional_id, optional_text, Context, Ids};
use crate::whole_materials::WrittenMaterials;
use crate::wide_properties::{self, TypePropertySets};
use crate::ExportError;
use sculta_core::Unit;
use std::collections::{BTreeMap, BTreeSet};

/// Make authored semantic identities available to other writers before their
/// records are written. A reserved ID may legally be forward-referenced in SPF.
pub(crate) fn reserve<'a>(
    out: &mut Writer,
    data: &'a ModelData,
    by_id: &mut BTreeMap<&'a str, Id>,
    classes: &mut BTreeMap<&'a str, &'a str>,
) -> Result<(), ExportError> {
    let records = data
        .types
        .iter()
        .map(|item| (item.id.as_str(), item.ifc_class.as_str()))
        .chain(
            data.systems
                .iter()
                .map(|item| (item.id.as_str(), "IfcDistributionSystem")),
        );
    for (guid, class) in records {
        if guid.is_empty() {
            continue;
        }
        if by_id.contains_key(guid) {
            return Err(error(format!(
                "duplicate authored semantic identity '{guid}'"
            )));
        }
        by_id.insert(guid, out.reserve());
        classes.insert(guid, class);
    }
    Ok(())
}

pub(crate) struct SemanticContext<'a> {
    pub(crate) ifc: Context,
    pub(crate) unit: Unit,
    pub(crate) mapped_bodies: &'a BTreeMap<&'a str, Id>,
}

pub(crate) fn write<'data>(
    out: &mut Writer,
    ids: &mut Ids,
    data: &'data ModelData,
    context: SemanticContext<'_>,
    records: &mut PreparedRecords<'_, '_>,
    materials: WrittenMaterials<'data>,
) -> Result<(), ExportError> {
    let SemanticContext {
        ifc: context,
        unit,
        mapped_bodies,
    } = context;
    let by_id = records.native_ids();
    let classes = records.native_classes();
    records.validate_mixed_port_connections(&data.port_connections)?;
    let mut units = Units::default();
    write_georeferencing(out, data, context, unit, &mut units)?;
    write_classifications(out, ids, data, by_id)?;
    write_classification_associations(out, ids, data, records)?;
    write_approval_associations(out, ids, data, records)?;
    let mut type_properties = write_quantities(out, ids, data, unit, by_id, classes, &mut units)?;
    for (target, properties) in wide_properties::write(
        out,
        ids,
        &data.property_sets,
        by_id,
        classes,
        records,
        materials,
    )? {
        let current = type_properties.entry(target).or_default();
        for (name, id) in properties {
            if current.iter().any(|(before, _)| *before == name) {
                return Err(error(format!(
                    "IFC type '{target}' repeats property set '{name}'"
                )));
            }
            current.push((name, id));
        }
    }
    let map_aspects = write_types(
        out,
        ids,
        data,
        TypeContext {
            project: context.project,
            model_scale: IfcLength::model_scale(unit),
            mapped_bodies,
        },
        by_id,
        classes,
        &type_properties,
    )?;
    write_distribution(out, ids, data, records)?;
    for aspect in map_aspects {
        records.bind_shape_aspect_owner(
            aspect.alias,
            ShapeAspectOwner::RepresentationMap(aspect.owner),
            &aspect.path,
        )?;
    }
    Ok(())
}

fn error(message: impl Into<String>) -> ExportError {
    ExportError::Manifest(message.into())
}

fn key(ids: &mut Ids, authored: &str) -> String {
    if authored.is_empty() {
        ids.allocate()
    } else {
        authored.to_owned()
    }
}

fn object_record(
    out: &mut Writer,
    by_id: &BTreeMap<&str, Id>,
    authored: &str,
    token: &str,
    values: impl std::fmt::Display,
) -> Id {
    if let Some(&reserved) = by_id.get(authored) {
        out.entity_at(reserved, token, values);
        reserved
    } else {
        out.entity(token, values)
    }
}

fn lookup(by_id: &BTreeMap<&str, Id>, value: &str, label: &str) -> Result<Id, ExportError> {
    by_id
        .get(value)
        .copied()
        .ok_or_else(|| error(format!("{label}: no emitted object for GlobalId '{value}'")))
}

fn refs(
    by_id: &BTreeMap<&str, Id>,
    values: &[String],
    label: &str,
) -> Result<Vec<Id>, ExportError> {
    let mut seen = BTreeSet::new();
    values
        .iter()
        .map(|value| {
            if !seen.insert(value) {
                return Err(error(format!("{label}: repeated GlobalId '{value}'")));
            }
            lookup(by_id, value, label)
        })
        .collect()
}

fn typed_reference(
    classes: &BTreeMap<&str, &str>,
    endpoint: &str,
    expects: &str,
    expected: impl Fn(&str) -> bool,
    label: &str,
) -> Result<(), ExportError> {
    let class = classes
        .get(endpoint)
        .ok_or_else(|| error(format!("{label}: no class for GlobalId '{endpoint}'")))?;
    if !expected(class) {
        return Err(error(format!(
            "{label}: '{endpoint}' is {class}; expected {expects}"
        )));
    }
    Ok(())
}

fn write_classifications(
    out: &mut Writer,
    ids: &mut Ids,
    data: &ModelData,
    by_id: &BTreeMap<&str, Id>,
) -> Result<(), ExportError> {
    let mut sources = BTreeMap::new();
    let mut references = BTreeMap::new();
    for (i, classification) in data.classifications.iter().enumerate() {
        let field = format!("classifications[{i}]");
        let target = refs(by_id, &classification.object_ids, &field)?;
        if target.is_empty() {
            return Err(error(format!(
                "{field}: classification assignment requires a target"
            )));
        }
        let source_key = (
            classification.system.as_str(),
            classification.source.as_deref(),
            classification.edition.as_deref(),
        );
        let source = *sources.entry(source_key).or_insert_with(|| {
            out.entity(
                "IFCCLASSIFICATION",
                format_args!(
                    "{},{},$,{},$,$,$",
                    optional_text(classification.source.as_deref()),
                    optional_text(classification.edition.as_deref()),
                    Quoted(&classification.system),
                ),
            )
        });
        let ref_key = (
            source_key,
            classification.identification.as_str(),
            classification.name.as_deref(),
            classification.location.as_deref(),
        );
        let reference = *references.entry(ref_key).or_insert_with(|| {
            out.entity(
                "IFCCLASSIFICATIONREFERENCE",
                format_args!(
                    "{},{},{},{source},$,$",
                    optional_text(classification.location.as_deref()),
                    Quoted(&classification.identification),
                    optional_text(classification.name.as_deref()),
                ),
            )
        });
        let rel = key(ids, &classification.relationship_id);
        out.entity(
            "IFCRELASSOCIATESCLASSIFICATION",
            format_args!("{},$,$,$,{},{}", Quoted(&rel), list(&target), reference),
        );
    }
    Ok(())
}

/// Associate the exact authored reference without interpreting its source tree.
fn write_classification_associations(
    out: &mut Writer,
    ids: &mut Ids,
    data: &ModelData,
    records: &PreparedRecords<'_, '_>,
) -> Result<(), ExportError> {
    let Some(rows) = data.classification_associations.as_deref() else {
        return Ok(());
    };
    if rows.is_empty() {
        return Ok(());
    }
    let schema = Schema::load()?;
    for (i, row) in rows.iter().enumerate() {
        let at = format!("classification_associations[{i}]");
        let reference = records.classification_reference(
            &row.reference_ref.r#ref,
            &format!("{at}.reference_ref.ref"),
        )?;
        let target_path = format!("{at}.object_ids");
        for id in &row.object_ids {
            typed_reference(
                records.native_classes(),
                id,
                "an existing native IfcProduct occurrence or IfcTypeProduct",
                |class| {
                    schema.is_subtype(class, "IfcProduct")
                        || schema.is_subtype(class, "IfcTypeProduct")
                },
                &target_path,
            )?;
        }
        let targets = refs(records.native_ids(), &row.object_ids, &target_path)?;
        let guid = key(ids, row.id.as_deref().unwrap_or_default());
        out.entity(
            "IFCRELASSOCIATESCLASSIFICATION",
            format_args!("{},$,$,$,{},{}", Quoted(&guid), list(&targets), reference),
        );
    }
    Ok(())
}

/// Use an existing authored approval record without interpreting its contents.
fn write_approval_associations(
    out: &mut Writer,
    ids: &mut Ids,
    data: &ModelData,
    records: &PreparedRecords<'_, '_>,
) -> Result<(), ExportError> {
    let Some(rows) = data.approval_associations.as_deref() else {
        return Ok(());
    };
    if rows.is_empty() {
        return Ok(());
    }
    let schema = Schema::load()?;
    for (i, row) in rows.iter().enumerate() {
        let at = format!("approval_associations[{i}]");
        let approval = records.entity_reference(
            &row.approval_ref.r#ref,
            "IfcApproval",
            &format!("{at}.approval_ref.ref"),
        )?;
        let target_path = format!("{at}.object_ids");
        for id in &row.object_ids {
            typed_reference(
                records.native_classes(),
                id,
                "an existing native IfcProduct occurrence or IfcTypeProduct",
                |class| {
                    schema.is_subtype(class, "IfcProduct")
                        || schema.is_subtype(class, "IfcTypeProduct")
                },
                &target_path,
            )?;
        }
        let targets = refs(records.native_ids(), &row.object_ids, &target_path)?;
        let guid = key(ids, row.id.as_deref().unwrap_or_default());
        out.entity(
            "IFCRELASSOCIATESAPPROVAL",
            format_args!(
                "{},$,{},{},{},{approval}",
                Quoted(&guid),
                optional_text(row.name.as_deref()),
                optional_text(row.description.as_deref()),
                list(&targets),
            ),
        );
    }
    Ok(())
}

fn write_quantities<'a>(
    out: &mut Writer,
    ids: &mut Ids,
    data: &'a ModelData,
    unit: Unit,
    by_id: &BTreeMap<&str, Id>,
    classes: &BTreeMap<&str, &str>,
    units: &mut Units,
) -> Result<TypePropertySets<'a>, ExportError> {
    let mut type_properties = TypePropertySets::new();
    let mut type_property_names = BTreeSet::new();
    let type_ids: BTreeSet<_> = data.types.iter().map(|item| item.id.as_str()).collect();
    for (i, set) in data.quantities.iter().enumerate() {
        let field = format!("quantities[{i}]");
        let mut properties = write_simple_quantities(
            out,
            units,
            unit,
            &set.quantities,
            &format!("{field}.quantities"),
        )?;
        for (index, group) in set.complex_quantities.iter().enumerate() {
            let at = format!("{field}.complex_quantities[{index}].quantities");
            let members = write_simple_quantities(out, units, unit, &group.quantities, &at)?;
            properties.push(out.entity(
                "IFCPHYSICALCOMPLEXQUANTITY",
                format_args!(
                    "{},{},{},{},{},{}",
                    Quoted(&group.name),
                    optional_text(group.description.as_deref()),
                    list(&members),
                    Quoted(&group.discrimination),
                    optional_text(group.quality.as_deref()),
                    optional_text(group.usage.as_deref()),
                ),
            ));
        }
        if set.object_ids.is_empty() {
            return Err(error(format!(
                "{field}: quantity assignment requires a target"
            )));
        }
        let set_key = key(ids, &set.id);
        let entity = out.entity(
            "IFCELEMENTQUANTITY",
            format_args!(
                "{},$,{},$,{},{}",
                Quoted(&set_key),
                Quoted(&set.name),
                optional_text(set.method_of_measurement.as_deref()),
                list(&properties)
            ),
        );
        let mut assigned = BTreeSet::new();
        let mut targets = Vec::new();
        for endpoint in &set.object_ids {
            if !assigned.insert(endpoint.as_str()) {
                return Err(error(format!("{field}: repeated GlobalId '{endpoint}'")));
            }
            if type_ids.contains(endpoint.as_str()) {
                if !type_property_names.insert((endpoint.as_str(), set.name.as_str())) {
                    return Err(error(format!(
                        "{field}: IFC type '{endpoint}' has more than one quantity set named '{}'",
                        set.name
                    )));
                }
                type_properties
                    .entry(endpoint.as_str())
                    .or_default()
                    .push((set.name.as_str(), entity));
            } else {
                if classes
                    .get(endpoint.as_str())
                    .is_some_and(|class| class.to_ascii_uppercase().ends_with("TYPE"))
                {
                    return Err(error(format!(
                        "{field}: '{endpoint}' is an IFC type without an authored type definition"
                    )));
                }
                targets.push(lookup(by_id, endpoint, &field)?);
            }
        }
        if !targets.is_empty() {
            let relationship = key(ids, &set.relationship_id);
            out.entity(
                "IFCRELDEFINESBYPROPERTIES",
                format_args!(
                    "{},$,$,$,{},{}",
                    Quoted(&relationship),
                    list(&targets),
                    entity
                ),
            );
        } else if !set.relationship_id.is_empty() {
            return Err(error(format!(
                "{field}.relationship_id: IFC attaches type-level quantities directly, without a relationship ID"
            )));
        }
    }
    Ok(type_properties)
}

fn write_simple_quantities(
    out: &mut Writer,
    units: &mut Units,
    unit: Unit,
    quantities: &[QuantityData],
    at: &str,
) -> Result<Vec<Id>, ExportError> {
    quantities
        .iter()
        .enumerate()
        .map(|(index, q)| {
            let field = format!("{at}[{index}]");
            let (kind, token) = match q.kind {
                QuantityKind::Length => (Some(Dimension::Length), "IFCQUANTITYLENGTH"),
                QuantityKind::Area => (Some(Dimension::Area), "IFCQUANTITYAREA"),
                QuantityKind::Volume => (Some(Dimension::Volume), "IFCQUANTITYVOLUME"),
                QuantityKind::Time => (Some(Dimension::Time), "IFCQUANTITYTIME"),
                QuantityKind::Weight => (Some(Dimension::Mass), "IFCQUANTITYWEIGHT"),
                QuantityKind::Count => (None, "IFCQUANTITYCOUNT"),
                QuantityKind::Number => (None, "IFCQUANTITYNUMBER"),
            };
            let (adjusted, measure_unit) =
                quantity_units(out, units, unit, q.value, kind, q.unit.as_deref(), &field)?;
            let value = if q.kind == QuantityKind::Count {
                // Input is JSON f64. Above this bound it may have rounded an
                // authored integer before we can write it as an EXPRESS INTEGER.
                if adjusted.fract() != 0.0 || adjusted > 9_007_199_254_740_991.0 {
                    return Err(error(format!(
                        "{field}: IFC count must be an exactly representable integer"
                    )));
                }
                (adjusted as u64).to_string()
            } else {
                Real(adjusted).to_string()
            };
            Ok(out.entity(
                token,
                format_args!(
                    "{},$,{},{value},{}",
                    Quoted(&q.name),
                    optional_id(measure_unit),
                    optional_text(q.formula.as_deref())
                ),
            ))
        })
        .collect()
}

fn quantity_units(
    out: &mut Writer,
    units: &mut Units,
    unit: Unit,
    source_value: f64,
    dimension: Option<Dimension>,
    authored_unit: Option<&str>,
    field: &str,
) -> Result<(f64, Option<Id>), ExportError> {
    match (dimension, authored_unit) {
        (Some(d), Some(label)) => {
            let code = UnitCode::parse(d, label)
                .ok_or_else(|| error(format!("{field}.unit: unsupported {d:?} unit '{label}'")))?;
            Ok((source_value, Some(units.emit(out, d, code))))
        }
        (None, Some(label)) if !matches!(label, "1" | "dimensionless") => Err(error(format!(
            "{field}.unit: dimensionless quantity cannot encode named unit '{label}'"
        ))),
        (Some(Dimension::Length), None) => {
            scaled_quantity(source_value, IfcLength::model_scale(unit), field)
        }
        (Some(Dimension::Area), None) => {
            scaled_quantity(source_value, unit.meters_per_unit().powi(2), field)
        }
        (Some(Dimension::Volume), None) => {
            scaled_quantity(source_value, unit.meters_per_unit().powi(3), field)
        }
        // The metadata contract measures an omitted mass/time unit in kg/s.
        // The model context currently does not declare these dimensions.
        (Some(Dimension::Mass), None) => Ok((
            source_value,
            Some(units.emit(out, Dimension::Mass, UnitCode::Kilo)),
        )),
        (Some(Dimension::Time), None) => Ok((
            source_value,
            Some(units.emit(out, Dimension::Time, UnitCode::Base)),
        )),
        (None, _) => Ok((source_value, None)),
    }
}

fn scaled_quantity(
    source: f64,
    factor: f64,
    field: &str,
) -> Result<(f64, Option<Id>), ExportError> {
    let value = source * factor;
    if !value.is_finite() || (source != 0.0 && value == 0.0) {
        return Err(error(format!(
            "{field}: cannot represent value in the IFC project unit"
        )));
    }
    Ok((value, None))
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Dimension {
    Length,
    Area,
    Volume,
    Mass,
    Time,
}

impl Dimension {
    fn ifc(self) -> (&'static str, &'static str, &'static str, u32) {
        match self {
            Self::Length => ("LENGTHUNIT", "METRE", "IFCLENGTHMEASURE", 1),
            Self::Area => ("AREAUNIT", "SQUARE_METRE", "IFCAREAMEASURE", 2),
            Self::Volume => ("VOLUMEUNIT", "CUBIC_METRE", "IFCVOLUMEMEASURE", 3),
            Self::Mass => ("MASSUNIT", "GRAM", "IFCMASSMEASURE", 0),
            Self::Time => ("TIMEUNIT", "SECOND", "IFCTIMEMEASURE", 0),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum UnitCode {
    Base,
    Micro,
    Milli,
    Centi,
    Kilo,
    Mega,
    Inch,
    Foot,
    Minute,
    Hour,
    Day,
    Pound,
}

impl UnitCode {
    fn parse(d: Dimension, raw: &str) -> Option<Self> {
        let normalized = raw.trim().to_ascii_lowercase().replace(['²', '³'], "#");
        let label = normalized
            .strip_suffix('#')
            .filter(|_| matches!(d, Dimension::Area | Dimension::Volume))
            .map(|stem| {
                let suffix = raw.trim().chars().last().unwrap_or_default();
                if suffix == '²' {
                    format!("{stem}2")
                } else {
                    format!("{stem}3")
                }
            });
        let label = label.as_deref().unwrap_or(&normalized);
        match (d, label) {
            (Dimension::Length, "m" | "metre" | "meter")
            | (Dimension::Area, "m2" | "m^2")
            | (Dimension::Volume, "m3" | "m^3")
            | (Dimension::Mass, "g")
            | (Dimension::Time, "s" | "sec" | "second") => Some(Self::Base),
            (Dimension::Length, "um" | "µm" | "μm")
            | (Dimension::Area, "um2" | "um^2" | "µm2" | "µm^2" | "μm2" | "μm^2")
            | (Dimension::Volume, "um3" | "um^3" | "µm3" | "µm^3" | "μm3" | "μm^3") => {
                Some(Self::Micro)
            }
            (Dimension::Length, "mm")
            | (Dimension::Area, "mm2" | "mm^2")
            | (Dimension::Volume, "mm3" | "mm^3") => Some(Self::Milli),
            (Dimension::Length, "cm")
            | (Dimension::Area, "cm2" | "cm^2")
            | (Dimension::Volume, "cm3" | "cm^3") => Some(Self::Centi),
            (Dimension::Length, "km")
            | (Dimension::Area, "km2" | "km^2")
            | (Dimension::Volume, "km3" | "km^3")
            | (Dimension::Mass, "kg") => Some(Self::Kilo),
            (Dimension::Mass, "t" | "tonne") => Some(Self::Mega),
            (Dimension::Length, "in" | "inch")
            | (Dimension::Area, "in2" | "in^2")
            | (Dimension::Volume, "in3" | "in^3") => Some(Self::Inch),
            (Dimension::Length, "ft" | "foot" | "feet")
            | (Dimension::Area, "ft2" | "ft^2")
            | (Dimension::Volume, "ft3" | "ft^3") => Some(Self::Foot),
            (Dimension::Time, "min" | "minute") => Some(Self::Minute),
            (Dimension::Time, "h" | "hr" | "hour") => Some(Self::Hour),
            (Dimension::Time, "d" | "day") => Some(Self::Day),
            (Dimension::Mass, "lb" | "pound") => Some(Self::Pound),
            _ => None,
        }
    }

    fn from_length(unit: Unit) -> Self {
        match unit {
            Unit::Meter => Self::Base,
            Unit::Centimeter => Self::Centi,
            Unit::Millimeter => Self::Milli,
            Unit::Micrometer => Self::Micro,
            Unit::Inch => Self::Inch,
            Unit::Foot => Self::Foot,
        }
    }
}

#[derive(Default)]
struct Units(BTreeMap<(Dimension, UnitCode), Id>);

impl Units {
    fn emit(&mut self, out: &mut Writer, dim: Dimension, code: UnitCode) -> Id {
        if let Some(&known) = self.0.get(&(dim, code)) {
            return known;
        }
        let (unit_type, name, measure, power) = dim.ifc();
        let prefix = match code {
            UnitCode::Base => Some("$"),
            UnitCode::Micro => Some(".MICRO."),
            UnitCode::Milli => Some(".MILLI."),
            UnitCode::Centi => Some(".CENTI."),
            UnitCode::Kilo => Some(".KILO."),
            UnitCode::Mega => Some(".MEGA."),
            _ => None,
        };
        let id = if let Some(prefix) = prefix {
            out.entity(
                "IFCSIUNIT",
                format_args!("*,.{unit_type}.,{prefix},.{name}."),
            )
        } else {
            let (label, factor, base_code) = match code {
                UnitCode::Inch => ("inch", 0.0254_f64.powi(power as i32), UnitCode::Base),
                UnitCode::Foot => ("foot", 0.3048_f64.powi(power as i32), UnitCode::Base),
                UnitCode::Minute => ("minute", 60.0, UnitCode::Base),
                UnitCode::Hour => ("hour", 3_600.0, UnitCode::Base),
                UnitCode::Day => ("day", 86_400.0, UnitCode::Base),
                UnitCode::Pound => ("pound", 0.453_592_37, UnitCode::Kilo),
                _ => unreachable!("SI unit code already handled"),
            };
            let label = match dim {
                Dimension::Area => format!("square {label}"),
                Dimension::Volume => format!("cubic {label}"),
                _ => label.to_owned(),
            };
            let base = self.emit(out, dim, base_code);
            let mass = i32::from(dim == Dimension::Mass);
            let time = i32::from(dim == Dimension::Time);
            let exponents = out.entity(
                "IFCDIMENSIONALEXPONENTS",
                format_args!("{power},{mass},{time},0,0,0,0"),
            );
            let conversion = out.entity(
                "IFCMEASUREWITHUNIT",
                format_args!("{measure}({}),{base}", Real(factor)),
            );
            out.entity(
                "IFCCONVERSIONBASEDUNIT",
                format_args!("{exponents},.{unit_type}.,{},{conversion}", Quoted(&label)),
            )
        };
        self.0.insert((dim, code), id);
        id
    }
}

fn write_georeferencing(
    out: &mut Writer,
    data: &ModelData,
    ctx: Context,
    unit: Unit,
    units: &mut Units,
) -> Result<(), ExportError> {
    let Some(geo) = &data.georeferencing else {
        return Ok(());
    };
    let crs = &geo.projected_crs;
    let conversion = &geo.map_conversion;
    let output_per_scene = IfcLength::model_scale(unit);
    // If projected units were inherited in the authored model, make them
    // explicit only when the IFC writer changes the scene's length unit.
    let map_unit_code = match crs.map_unit.as_deref() {
        Some(label) => Some(UnitCode::parse(Dimension::Length, label).ok_or_else(|| {
            error(format!(
                "georeferencing.projected_crs.map_unit: unsupported length unit '{label}'"
            ))
        })?),
        None if output_per_scene != 1.0 => Some(UnitCode::from_length(unit)),
        None => None,
    };
    let map_unit = map_unit_code.map(|code| units.emit(out, Dimension::Length, code));
    let target = out.entity(
        "IFCPROJECTEDCRS",
        format_args!(
            "{},{},{},{},{},{},{}",
            Quoted(&crs.name),
            optional_text(crs.description.as_deref()),
            optional_text(crs.geodetic_datum.as_deref()),
            optional_text(crs.vertical_datum.as_deref()),
            optional_text(crs.map_projection.as_deref()),
            optional_text(crs.map_zone.as_deref()),
            optional_id(map_unit),
        ),
    );
    let scale = if output_per_scene == 1.0 {
        conversion.scale
    } else {
        Some(conversion.scale.unwrap_or(1.0) / output_per_scene)
    };
    let (x, y) = (conversion.x_axis_abscissa, conversion.x_axis_ordinate);
    if [
        Some(conversion.eastings),
        Some(conversion.northings),
        Some(conversion.orthogonal_height),
        x,
        y,
        scale,
    ]
    .into_iter()
    .flatten()
    .any(|value| !value.is_finite())
    {
        return Err(error(
            "georeferencing.map_conversion requires finite values",
        ));
    }
    let opt_real = |value: Option<f64>| {
        value
            .map(|v| Real(v).to_string())
            .unwrap_or_else(|| "$".into())
    };
    let (entity, factors) = match conversion.axis_factors {
        Some([x, y, z]) => (
            "IFCMAPCONVERSIONSCALED",
            format!(",{},{},{}", Real(x), Real(y), Real(z)),
        ),
        None => ("IFCMAPCONVERSION", String::new()),
    };
    out.entity(
        entity,
        format_args!(
            "{},{target},{},{},{},{},{},{}{factors}",
            ctx.model,
            Real(conversion.eastings),
            Real(conversion.northings),
            Real(conversion.orthogonal_height),
            opt_real(x),
            opt_real(y),
            opt_real(scale),
        ),
    );
    Ok(())
}

// IFC4X3_ADD2 types whose attribute layouts are handled by this writer.
// Their predefined enums are shared with the corresponding occurrence classes.
fn type_spec(class: &str) -> Option<(&'static str, &'static str)> {
    Some(match class.to_ascii_uppercase().as_str() {
        "IFCBUILDINGELEMENTPROXYTYPE" => ("IFCBUILDINGELEMENTPROXYTYPE", "IfcBuildingElementProxy"),
        "IFCWALLTYPE" => ("IFCWALLTYPE", "IfcWall"),
        "IFCSLABTYPE" => ("IFCSLABTYPE", "IfcSlab"),
        "IFCROOFTYPE" => ("IFCROOFTYPE", "IfcRoof"),
        "IFCBEAMTYPE" => ("IFCBEAMTYPE", "IfcBeam"),
        "IFCCOLUMNTYPE" => ("IFCCOLUMNTYPE", "IfcColumn"),
        "IFCSTAIRTYPE" => ("IFCSTAIRTYPE", "IfcStair"),
        "IFCCOVERINGTYPE" => ("IFCCOVERINGTYPE", "IfcCovering"),
        "IFCSHADINGDEVICETYPE" => ("IFCSHADINGDEVICETYPE", "IfcShadingDevice"),
        "IFCFOOTINGTYPE" => ("IFCFOOTINGTYPE", "IfcFooting"),
        "IFCCURTAINWALLTYPE" => ("IFCCURTAINWALLTYPE", "IfcCurtainWall"),
        "IFCPLATETYPE" => ("IFCPLATETYPE", "IfcPlate"),
        "IFCRAILINGTYPE" => ("IFCRAILINGTYPE", "IfcRailing"),
        "IFCMEMBERTYPE" => ("IFCMEMBERTYPE", "IfcMember"),
        "IFCRAMPTYPE" => ("IFCRAMPTYPE", "IfcRamp"),
        "IFCRAMPFLIGHTTYPE" => ("IFCRAMPFLIGHTTYPE", "IfcRampFlight"),
        "IFCCHIMNEYTYPE" => ("IFCCHIMNEYTYPE", "IfcChimney"),
        "IFCDISCRETEACCESSORYTYPE" => ("IFCDISCRETEACCESSORYTYPE", "IfcDiscreteAccessory"),
        "IFCAIRTERMINALTYPE" => ("IFCAIRTERMINALTYPE", "IfcAirTerminal"),
        "IFCDUCTSEGMENTTYPE" => ("IFCDUCTSEGMENTTYPE", "IfcDuctSegment"),
        "IFCDUCTFITTINGTYPE" => ("IFCDUCTFITTINGTYPE", "IfcDuctFitting"),
        "IFCFANTYPE" => ("IFCFANTYPE", "IfcFan"),
        "IFCPIPESEGMENTTYPE" => ("IFCPIPESEGMENTTYPE", "IfcPipeSegment"),
        "IFCPIPEFITTINGTYPE" => ("IFCPIPEFITTINGTYPE", "IfcPipeFitting"),
        "IFCDAMPERTYPE" => ("IFCDAMPERTYPE", "IfcDamper"),
        "IFCAIRTERMINALBOXTYPE" => ("IFCAIRTERMINALBOXTYPE", "IfcAirTerminalBox"),
        "IFCCOILTYPE" => ("IFCCOILTYPE", "IfcCoil"),
        "IFCBOILERTYPE" => ("IFCBOILERTYPE", "IfcBoiler"),
        "IFCBURNERTYPE" => ("IFCBURNERTYPE", "IfcBurner"),
        "IFCTUBEBUNDLETYPE" => ("IFCTUBEBUNDLETYPE", "IfcTubeBundle"),
        "IFCPUMPTYPE" => ("IFCPUMPTYPE", "IfcPump"),
        "IFCCHILLERTYPE" => ("IFCCHILLERTYPE", "IfcChiller"),
        "IFCHEATEXCHANGERTYPE" => ("IFCHEATEXCHANGERTYPE", "IfcHeatExchanger"),
        "IFCUNITARYEQUIPMENTTYPE" => ("IFCUNITARYEQUIPMENTTYPE", "IfcUnitaryEquipment"),
        "IFCAIRTOAIRHEATRECOVERYTYPE" => ("IFCAIRTOAIRHEATRECOVERYTYPE", "IfcAirToAirHeatRecovery"),
        "IFCFLOWMETERTYPE" => ("IFCFLOWMETERTYPE", "IfcFlowMeter"),
        "IFCVALVETYPE" => ("IFCVALVETYPE", "IfcValve"),
        "IFCFILTERTYPE" => ("IFCFILTERTYPE", "IfcFilter"),
        "IFCHUMIDIFIERTYPE" => ("IFCHUMIDIFIERTYPE", "IfcHumidifier"),
        "IFCSENSORTYPE" => ("IFCSENSORTYPE", "IfcSensor"),
        "IFCSPACEHEATERTYPE" => ("IFCSPACEHEATERTYPE", "IfcSpaceHeater"),
        "IFCDOORTYPE" => ("IFCDOORTYPE", "IfcDoor"),
        "IFCWINDOWTYPE" => ("IFCWINDOWTYPE", "IfcWindow"),
        "IFCELEMENTASSEMBLYTYPE" => ("IFCELEMENTASSEMBLYTYPE", "IfcElementAssembly"),
        "IFCSPACETYPE" => ("IFCSPACETYPE", "IfcSpace"),
        "IFCSPATIALZONETYPE" => ("IFCSPATIALZONETYPE", "IfcSpatialZone"),
        _ => return None,
    })
}

const DOOR_OPERATION: &str =
    "DOUBLE_DOOR_DOUBLE_SWING DOUBLE_DOOR_FOLDING DOUBLE_DOOR_LIFTING_VERTICAL
DOUBLE_DOOR_SINGLE_SWING DOUBLE_DOOR_SINGLE_SWING_OPPOSITE_LEFT
DOUBLE_DOOR_SINGLE_SWING_OPPOSITE_RIGHT DOUBLE_DOOR_SLIDING DOUBLE_SWING_LEFT
DOUBLE_SWING_RIGHT FOLDING_TO_LEFT FOLDING_TO_RIGHT LIFTING_HORIZONTAL
LIFTING_VERTICAL_LEFT LIFTING_VERTICAL_RIGHT REVOLVING REVOLVING_VERTICAL ROLLINGUP
SINGLE_SWING_LEFT SINGLE_SWING_RIGHT SLIDING_TO_LEFT SLIDING_TO_RIGHT SWING_FIXED_LEFT
SWING_FIXED_RIGHT USERDEFINED NOTDEFINED";
const WINDOW_PARTITIONING: &str =
    "DOUBLE_PANEL_HORIZONTAL DOUBLE_PANEL_VERTICAL SINGLE_PANEL TRIPLE_PANEL_BOTTOM
TRIPLE_PANEL_HORIZONTAL TRIPLE_PANEL_LEFT TRIPLE_PANEL_RIGHT TRIPLE_PANEL_TOP
TRIPLE_PANEL_VERTICAL USERDEFINED NOTDEFINED";
fn token(
    allowed: &str,
    authored: Option<&str>,
    mandatory: bool,
    label: &str,
) -> Result<String, ExportError> {
    let v = match authored {
        Some(v) => v,
        None if mandatory
            && allowed
                .split_ascii_whitespace()
                .any(|name| name == "NOTDEFINED") =>
        {
            "NOTDEFINED"
        }
        None if mandatory => return Err(error(format!("{label}: IFC enum is required"))),
        None => return Ok("$".into()),
    };
    if !allowed.split_ascii_whitespace().any(|name| name == v) {
        return Err(error(format!(
            "{label}: '{v}' is not an allowed IFC4X3_ADD2 value"
        )));
    }
    Ok(format!(".{v}."))
}

fn reject_unused_type_fields(
    type_data: &TypeData,
    element: &str,
    field: &str,
) -> Result<(), ExportError> {
    if !matches!(element, "IfcDoor" | "IfcWindow")
        && (type_data.operation_type.is_some()
            || type_data.user_defined_operation_type.is_some()
            || type_data.parameter_takes_precedence.is_some())
    {
        return Err(error(format!(
            "{field}: operation fields apply only to door and window types"
        )));
    }
    if !matches!(element, "IfcSpace" | "IfcSpatialZone") && type_data.long_name.is_some() {
        return Err(error(format!(
            "{field}.long_name: supported only for space and spatial-zone types"
        )));
    }
    Ok(())
}

struct TypeContext<'a> {
    project: Id,
    model_scale: f64,
    mapped_bodies: &'a BTreeMap<&'a str, Id>,
}

struct PendingMapAspect<'a> {
    alias: &'a str,
    owner: Id,
    path: String,
}

fn type_body_map(
    authored: &TypeData,
    mapped_bodies: &BTreeMap<&str, Id>,
    label: &str,
) -> Result<Option<Id>, ExportError> {
    let Some(source) = authored.body_map_from_occurrence.as_deref() else {
        return Ok(None);
    };
    let at = format!("{label}.body_map_from_occurrence");
    let Some(&shared) = mapped_bodies.get(source) else {
        return Err(error(format!(
            "{at}: authored occurrence '{source}' has no existing native mapped Body"
        )));
    };
    for occurrence in &authored.occurrence_ids {
        if mapped_bodies.get(occurrence.as_str()) != Some(&shared) {
            return Err(error(format!(
                "{at}: authored occurrence '{occurrence}' must already use the same native Body map as '{source}'"
            )));
        }
    }
    Ok(Some(shared))
}

fn write_types<'a>(
    out: &mut Writer,
    ids: &mut Ids,
    data: &'a ModelData,
    context: TypeContext<'_>,
    by_id: &BTreeMap<&str, Id>,
    classes: &BTreeMap<&str, &str>,
    type_properties: &TypePropertySets<'_>,
) -> Result<Vec<PendingMapAspect<'a>>, ExportError> {
    let mut assigned = BTreeSet::new();
    let mut emitted = Vec::new();
    let mut map_aspects = Vec::new();
    for (i, type_data) in data.types.iter().enumerate() {
        let label = format!("types[{i}]");
        let expanded = occurrence::reusable_type_spec(&type_data.ifc_class);
        let (token_name, expected_class, has_predefined) =
            match (type_spec(&type_data.ifc_class), expanded) {
                (Some((token, class)), _) => (token.to_owned(), class, true),
                (None, Some(spec)) => (
                    spec.name.to_ascii_uppercase(),
                    spec.occurrence,
                    spec.predefined,
                ),
                (None, None) => {
                    return Err(error(format!(
                        "{label}.ifc_class: unsupported reusable IFC type '{}'",
                        type_data.ifc_class
                    )));
                }
            };
        let predef = if has_predefined {
            let authored = type_data.predefined_type.as_deref();
            let value = match (authored, occurrence::type_binding_rule(expected_class)) {
                (Some(value), _) => Some(value),
                (None, Some(rule)) if rule.type_enum_required => {
                    return Err(error(format!(
                        "{label}.predefined_type: required for {}; supply an explicit IFC enum",
                        rule.type_class
                    )));
                }
                (None, Some(_)) => None,
                (None, None) => Some("NOTDEFINED"),
            };
            occurrence::lookup(expected_class)?
                .predefined(value)
                .map_err(|why| error(format!("{label}.predefined_type: {why}")))?
        } else if type_data.predefined_type.is_some() {
            return Err(error(format!(
                "{label}.predefined_type: no such attribute on {}",
                type_data.ifc_class
            )));
        } else {
            String::new()
        };
        if predef == ".USERDEFINED." && type_data.element_type.is_none() {
            return Err(error(format!(
                "{label}.element_type: required for USERDEFINED"
            )));
        }
        reject_unused_type_fields(type_data, expected_class, &label)?;
        let mut extras = Vec::new();
        if has_predefined {
            extras.push(predef);
        }
        if matches!(expected_class, "IfcDoor" | "IfcWindow") {
            if expected_class == "IfcWindow" && type_data.operation_type.is_none() {
                return Err(error(format!(
                    "{label}.operation_type: required for IfcWindowType PartitioningType; supply an explicit IFC enum"
                )));
            }
            if expected_class == "IfcDoor" && type_data.operation_type.is_none() {
                return Err(error(format!(
                    "{label}.operation_type: required for IfcDoorType OperationType; supply an explicit IFC enum"
                )));
            }
            let defined = token(
                if expected_class == "IfcDoor" {
                    DOOR_OPERATION
                } else {
                    WINDOW_PARTITIONING
                },
                type_data.operation_type.as_deref(),
                true,
                &format!("{label}.operation_type"),
            )?;
            let precedence = match type_data.parameter_takes_precedence {
                None => "$",
                Some(true) => ".T.",
                Some(false) => ".F.",
            };
            extras.extend([
                defined,
                precedence.to_owned(),
                optional_text(type_data.user_defined_operation_type.as_deref()),
            ]);
        } else if matches!(expected_class, "IfcSpace" | "IfcSpatialZone") {
            extras.push(optional_text(type_data.long_name.as_deref()));
        }
        if let Some(spec) = expanded {
            let present = |name| {
                type_data
                    .attributes
                    .get(name)
                    .is_some_and(|value| !value.is_null())
            };
            if matches!(
                spec.name,
                "IfcReinforcingBarType" | "IfcReinforcingMeshType"
            ) && present("BendingParameters")
                && !present("BendingShapeCode")
            {
                return Err(error(format!(
                    "{label}.attributes.BendingShapeCode: {}.BendingShapeCodeProvided requires it when BendingParameters is supplied",
                    spec.name
                )));
            }
            let mut attributes = spec
                .tail(&type_data.attributes, context.model_scale)
                .map_err(|why| error(format!("{label}: {why}")))?;
            if spec.name == "IfcFurnitureType" {
                // EXPRESS declares AssemblyPlace before the optional enum.
                attributes.append(&mut extras);
                extras = attributes;
            } else {
                extras.extend(attributes);
            }
        } else if let Some(attr) = type_data.attributes.keys().next() {
            return Err(error(format!(
                "{label}.attributes.{attr}: no such authored attribute for {}",
                type_data.ifc_class
            )));
        }
        let tail = if extras.is_empty() {
            String::new()
        } else {
            format!(",{}", extras.join(","))
        };
        let entity_id = key(ids, &type_data.id);
        let known_properties = type_properties
            .get(type_data.id.as_str())
            .map(Vec::as_slice)
            .unwrap_or_default();
        let mut property_ids = known_properties
            .iter()
            .map(|(_, id)| *id)
            .collect::<Vec<_>>();
        if let Some(lining) = &type_data.door_lining {
            if let Some(name) = &lining.name {
                if known_properties.iter().any(|(before, _)| *before == name) {
                    return Err(error(format!(
                        "{label}.door_lining.name: IFC type repeats property set '{name}'"
                    )));
                }
            }
            property_ids.push(lining.write(
                out,
                ids,
                context.model_scale,
                &format!("{label}.door_lining"),
            )?);
        }
        let properties = if property_ids.is_empty() {
            "$".into()
        } else {
            list(&property_ids)
        };
        let body_map = type_body_map(type_data, context.mapped_bodies, &label)?;
        let maps = body_map.map_or_else(|| "$".into(), |map| list(&[map]));
        for (j, aspect) in type_data
            .body_map_shape_aspects
            .iter()
            .flatten()
            .enumerate()
        {
            let owner = body_map.ok_or_else(|| {
                error(format!(
                    "{label}.body_map_shape_aspects requires an existing native Body map"
                ))
            })?;
            map_aspects.push(PendingMapAspect {
                alias: &aspect.r#ref,
                owner,
                path: format!("{label}.body_map_shape_aspects[{j}].ref"),
            });
        }
        let id = object_record(
            out,
            by_id,
            &type_data.id,
            &token_name,
            format_args!(
                "{},$,{},$,$,{properties},{maps},{},{}{tail}",
                Quoted(&entity_id),
                Quoted(&type_data.name),
                optional_text(type_data.tag.as_deref()),
                optional_text(type_data.element_type.as_deref())
            ),
        );
        emitted.push(id);
        if !type_data.occurrence_ids.is_empty() {
            for endpoint in &type_data.occurrence_ids {
                typed_reference(
                    classes,
                    endpoint,
                    expected_class,
                    |actual| actual.eq_ignore_ascii_case(expected_class),
                    &label,
                )?;
                if !assigned.insert(endpoint.as_str()) {
                    return Err(error(format!(
                        "{label}: occurrence '{endpoint}' already has a type"
                    )));
                }
            }
            let occurrences = refs(by_id, &type_data.occurrence_ids, &label)?;
            let relationship = key(ids, &type_data.relationship_id);
            out.entity(
                "IFCRELDEFINESBYTYPE",
                format_args!(
                    "{},$,$,$,{},{}",
                    Quoted(&relationship),
                    list(&occurrences),
                    id
                ),
            );
        } else if !type_data.relationship_id.is_empty() {
            return Err(error(format!(
                "{label}.relationship_id: no occurrences for an authored type assignment"
            )));
        }
    }
    if !emitted.is_empty() {
        let declaration = ids.allocate();
        out.entity(
            "IFCRELDECLARES",
            format_args!(
                "{},$,$,$,{},{}",
                Quoted(&declaration),
                context.project,
                list(&emitted)
            ),
        );
    }
    Ok(map_aspects)
}

fn write_distribution(
    out: &mut Writer,
    ids: &mut Ids,
    data: &ModelData,
    records: &PreparedRecords<'_, '_>,
) -> Result<(), ExportError> {
    let by_id = records.native_ids();
    let classes = records.native_classes();
    for (i, system) in data.systems.iter().enumerate() {
        let field = format!("systems[{i}]");
        let predefined = occurrence::lookup("IfcDistributionSystem")?
            .predefined(system.predefined_type.as_deref())
            .map_err(|why| error(format!("{field}.predefined_type: {why}")))?;
        if predefined == ".USERDEFINED." && system.object_type.is_none() {
            return Err(error(format!(
                "{field}.object_type: required for USERDEFINED"
            )));
        }
        let system_id = key(ids, &system.id);
        let id = object_record(
            out,
            by_id,
            &system.id,
            "IFCDISTRIBUTIONSYSTEM",
            format_args!(
                "{},$,{},$,{},{},{predefined}",
                Quoted(&system_id),
                optional_text((!system.name.is_empty()).then_some(system.name.as_str())),
                optional_text(system.object_type.as_deref()),
                optional_text(system.long_name.as_deref())
            ),
        );
        if !system.member_ids.is_empty() {
            if !system.id.is_empty() && system.member_ids.iter().any(|m| m == &system.id) {
                return Err(error(format!("{field}.member_ids: self-reference")));
            }
            let members = refs(by_id, &system.member_ids, &field)?;
            let assignment_id = key(ids, &system.assignment_id);
            out.entity(
                "IFCRELASSIGNSTOGROUP",
                format_args!("{},$,$,$,{},$,{id}", Quoted(&assignment_id), list(&members)),
            );
        } else if !system.assignment_id.is_empty() {
            return Err(error(format!(
                "{field}.assignment_id: no authored assignment members"
            )));
        }
        let mut services = BTreeSet::new();
        for (j, service) in system.services.iter().enumerate() {
            let service_field = format!("{field}.services[{j}]");
            if !services.insert(service.spatial_id.as_str()) {
                return Err(error(format!(
                    "{service_field}: duplicate service endpoint"
                )));
            }
            typed_reference(
                classes,
                &service.spatial_id,
                "IfcSpatialElement",
                occurrence::is_spatial,
                &service_field,
            )?;
            let spatial = lookup(by_id, &service.spatial_id, &service_field)?;
            let relationship = key(ids, &service.relationship_id);
            out.entity(
                "IFCRELREFERENCEDINSPATIALSTRUCTURE",
                format_args!("{},$,$,$,({id}),{spatial}", Quoted(&relationship)),
            );
        }
    }
    let mut outgoing = BTreeSet::new();
    let mut incoming = BTreeSet::new();
    for (i, link) in data.port_connections.iter().enumerate() {
        let field = format!("port_connections[{i}]");
        if link.relating_port_id == link.related_port_id {
            return Err(error(format!(
                "{field}: ports at the two endpoints coincide"
            )));
        }
        if !outgoing.insert(link.relating_port_id.as_str()) {
            return Err(error(format!(
                "{field}: port '{}' already has a ConnectedTo relationship",
                link.relating_port_id
            )));
        }
        if !incoming.insert(link.related_port_id.as_str()) {
            return Err(error(format!(
                "{field}: port '{}' already has a ConnectedFrom relationship",
                link.related_port_id
            )));
        }
        for endpoint in [&link.relating_port_id, &link.related_port_id] {
            typed_reference(
                classes,
                endpoint,
                "IfcDistributionPort",
                |class| class.eq_ignore_ascii_case("IfcDistributionPort"),
                &field,
            )?;
        }
        let from = lookup(by_id, &link.relating_port_id, &field)?;
        let to = lookup(by_id, &link.related_port_id, &field)?;
        let element = link
            .realizing_element_id
            .as_deref()
            .map(|endpoint| {
                if !by_id.contains_key(endpoint) {
                    return records.entity_reference(
                        endpoint,
                        "IfcElement",
                        &format!("{field}.realizing_element_id"),
                    );
                }
                typed_reference(
                    classes,
                    endpoint,
                    "IfcElement",
                    |class| occurrence::lookup(class).is_ok_and(Class::is_element),
                    &field,
                )?;
                lookup(by_id, endpoint, &field)
            })
            .transpose()?;
        let relationship = key(ids, &link.id);
        out.entity(
            "IFCRELCONNECTSPORTS",
            format_args!(
                "{},$,{},{},{from},{to},{}",
                Quoted(&relationship),
                optional_text(link.name.as_deref()),
                optional_text(link.description.as_deref()),
                optional_id(element)
            ),
        );
    }
    Ok(())
}
