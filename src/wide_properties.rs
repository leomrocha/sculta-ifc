//! Optional explicit IFC property definitions. Classify no model objects and
//! read no external catalogs. Values come from the author, not geometry inference.

use crate::model_data::{ExactMaterialReal, ExactMechanicalReal};
use crate::schema_records::PreparedRecords;
use crate::spf::{Id, Quoted, Real, Writer};
use crate::whole::{list, optional_id, optional_text, Ids};
use crate::ExportError;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

/// IFC property set shared by its explicitly named occurrence/type endpoints.
/// A set assigned only to types has no IfcRelDefinesByProperties relationship.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PropertySetData {
    pub id: Option<String>,
    pub relationship_id: Option<String>,
    pub name: String,
    pub description: Option<String>,
    pub object_ids: Vec<String>,
    pub properties: Vec<PropertyData>,
}

/// Properties of the enclosing authored material, not of an occurrence or type.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialPropertySetData {
    pub name: Option<String>,
    pub description: Option<String>,
    pub properties: Vec<MaterialSingleProperty>,
}

/// One material property in the existing kind "single" authoring form.
#[derive(Clone, Debug, Deserialize)]
#[serde(try_from = "PropertyData")]
pub struct MaterialSingleProperty {
    pub name: String,
    pub specification: Option<String>,
    pub value: Option<PropertyValue>,
    pub unit: Option<PropertyUnit>,
}

impl TryFrom<PropertyData> for MaterialSingleProperty {
    type Error = &'static str;

    fn try_from(property: PropertyData) -> Result<Self, Self::Error> {
        let PropertyData::Single {
            name,
            specification,
            value,
            unit,
        } = property
        else {
            return Err("material property kind must be 'single'");
        };
        Ok(Self {
            name,
            specification,
            value,
            unit,
        })
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PropertyData {
    Single {
        name: String,
        specification: Option<String>,
        value: Option<PropertyValue>,
        unit: Option<PropertyUnit>,
    },
    List {
        name: String,
        specification: Option<String>,
        values: Option<Vec<PropertyValue>>,
        unit: Option<PropertyUnit>,
    },
    Bounded {
        name: String,
        specification: Option<String>,
        upper: Option<PropertyValue>,
        lower: Option<PropertyValue>,
        set_point: Option<PropertyValue>,
        unit: Option<PropertyUnit>,
    },
    Table {
        name: String,
        specification: Option<String>,
        defining_values: Option<Vec<PropertyValue>>,
        defined_values: Option<Vec<PropertyValue>>,
        expression: Option<String>,
        defining_unit: Option<PropertyUnit>,
        defined_unit: Option<PropertyUnit>,
        curve_interpolation: Option<CurveInterpolation>,
    },
    Reference {
        name: String,
        specification: Option<String>,
        usage_name: Option<String>,
        property_reference: Option<PropertyReference>,
    },
    /// Native material-key reference for the released ventilation DuctSealant.
    MaterialReference {
        name: String,
        specification: Option<String>,
        usage_name: Option<String>,
        material_key: String,
    },
    Enumerated {
        name: String,
        specification: Option<String>,
        values: Option<Vec<PropertyValue>>,
        enumeration: EnumerationData,
    },
    Complex {
        name: String,
        specification: Option<String>,
        usage_name: String,
        properties: Vec<PropertyData>,
    },
}

/// File-local key of an explicitly authored resource, not a URI or a name.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PropertyReference {
    #[serde(rename = "ref")]
    pub ref_key: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct EnumerationData {
    pub name: String,
    pub values: Vec<PropertyValue>,
    pub unit: Option<PropertyUnit>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(
    tag = "type",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum PropertyValue {
    Label(String),
    Text(String),
    Identifier(String),
    Boolean(bool),
    Logical(LogicalValue),
    Integer(i64),
    Real(f64),
    Count(i64),
    Ratio(f64),
    NormalisedRatio(f64),
    PositiveRatio(f64),
    Length(f64),
    PositiveLength(f64),
    NonNegativeLength(f64),
    Area(f64),
    Volume(f64),
    Mass(f64),
    Time(f64),
    PlaneAngle(f64),
    PositivePlaneAngle(ExactMechanicalReal),
    Force(f64),
    Pressure(f64),
    ModulusOfElasticity(f64),
    DynamicViscosity(ExactMechanicalReal),
    MolecularWeight(ExactMaterialReal),
    ThermalExpansionCoefficient(ExactMechanicalReal),
    IsothermalMoistureCapacity(ExactMaterialReal),
    VaporPermeability(ExactMaterialReal),
    MoistureDiffusivity(ExactMaterialReal),
    VolumetricFlowRate(ExactMechanicalReal),
    MassFlowRate(ExactMechanicalReal),
    HeatFluxDensity(ExactMechanicalReal),
    Torque(ExactMechanicalReal),
    ElectricVoltage(ExactMechanicalReal),
    ElectricCurrent(ExactMechanicalReal),
    ElectricResistance(ExactMechanicalReal),
    Frequency(ExactMechanicalReal),
    RotationalFrequency(ExactMechanicalReal),
    LinearVelocity(ExactMechanicalReal),
    SoundPressure(ExactMechanicalReal),
    SoundPowerLevel(ExactMechanicalReal),
    Ph(ExactMechanicalReal),
    Energy(f64),
    Power(f64),
    ThermodynamicTemperature(f64),
    ThermalTransmittance(f64),
    ThermalConductivity(f64),
    ThermalResistance(ExactMechanicalReal),
    Illuminance(ExactMechanicalReal),
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum LogicalValue {
    True,
    False,
    Unknown,
}

impl LogicalValue {
    pub(crate) fn spf_token(self) -> &'static str {
        match self {
            Self::True => ".T.",
            Self::False => ".F.",
            Self::Unknown => ".U.",
        }
    }
}

/// Authored value of the optional IfcPropertyTableValue.CurveInterpolation slot.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CurveInterpolation {
    Linear,
    LogLinear,
    LogLog,
    #[serde(rename = "NOTDEFINED")]
    NotDefined,
}

impl CurveInterpolation {
    fn token(self) -> &'static str {
        match self {
            Self::Linear => ".LINEAR.",
            Self::LogLinear => ".LOG_LINEAR.",
            Self::LogLog => ".LOG_LOG.",
            Self::NotDefined => ".NOTDEFINED.",
        }
    }
}

/// Explicit IFC override unit. Without an override, values are written
/// as authored, with IFC's ordinary project-unit behavior.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum PropertyUnit {
    #[serde(rename = "m")]
    Metre,
    #[serde(rename = "mm")]
    Millimetre,
    #[serde(rename = "cm")]
    Centimetre,
    #[serde(rename = "um", alias = "µm", alias = "μm")]
    Micrometre,
    #[serde(rename = "km")]
    Kilometre,
    #[serde(rename = "ft")]
    Foot,
    #[serde(rename = "in")]
    Inch,
    #[serde(rename = "m2", alias = "m²", alias = "m^2")]
    SquareMetre,
    #[serde(rename = "mm2", alias = "mm²", alias = "mm^2")]
    SquareMillimetre,
    #[serde(rename = "cm2", alias = "cm²", alias = "cm^2")]
    SquareCentimetre,
    #[serde(rename = "ft2", alias = "ft²", alias = "ft^2")]
    SquareFoot,
    #[serde(rename = "in2", alias = "in²", alias = "in^2")]
    SquareInch,
    #[serde(rename = "m3", alias = "m³", alias = "m^3")]
    CubicMetre,
    #[serde(rename = "mm3", alias = "mm³", alias = "mm^3")]
    CubicMillimetre,
    #[serde(rename = "cm3", alias = "cm³", alias = "cm^3")]
    CubicCentimetre,
    #[serde(rename = "ft3", alias = "ft³", alias = "ft^3")]
    CubicFoot,
    #[serde(rename = "in3", alias = "in³", alias = "in^3")]
    CubicInch,
    #[serde(rename = "g")]
    Gram,
    #[serde(rename = "kg")]
    Kilogram,
    #[serde(rename = "t")]
    Tonne,
    #[serde(rename = "lb")]
    Pound,
    #[serde(rename = "s")]
    Second,
    #[serde(rename = "min")]
    Minute,
    #[serde(rename = "h")]
    Hour,
    #[serde(rename = "d")]
    Day,
    #[serde(rename = "rad")]
    Radian,
    #[serde(rename = "deg")]
    Degree,
    #[serde(rename = "N")]
    Newton,
    #[serde(rename = "kN")]
    Kilonewton,
    #[serde(rename = "N*m")]
    NewtonMetre,
    #[serde(rename = "Pa")]
    Pascal,
    #[serde(rename = "kPa")]
    Kilopascal,
    #[serde(rename = "MPa")]
    Megapascal,
    #[serde(rename = "Pa*s", alias = "Pa·s")]
    PascalSecond,
    #[serde(rename = "J")]
    Joule,
    #[serde(rename = "kJ")]
    Kilojoule,
    #[serde(rename = "kWh")]
    KilowattHour,
    #[serde(rename = "W")]
    Watt,
    #[serde(rename = "kW")]
    Kilowatt,
    #[serde(rename = "K")]
    Kelvin,
    #[serde(rename = "1/K", alias = "K^-1", alias = "K⁻¹")]
    PerKelvin,
    #[serde(rename = "degC", alias = "°C")]
    Celsius,
    #[serde(rename = "W/(m2*K)", alias = "W/(m²·K)")]
    WattPerSquareMetreKelvin,
    #[serde(rename = "W/(m*K)", alias = "W/(m·K)")]
    WattPerMetreKelvin,
    #[serde(rename = "m2*K/W", alias = "m²·K/W")]
    SquareMetreKelvinPerWatt,
    #[serde(rename = "lx")]
    Lux,
    #[serde(rename = "klx")]
    Kilolux,
    #[serde(rename = "m3/kg", alias = "m³/kg", alias = "m^3/kg")]
    CubicMetrePerKilogram,
    #[serde(rename = "kg/(s*m*Pa)", alias = "kg/(s·m·Pa)")]
    KilogramPerSecondMetrePascal,
    #[serde(rename = "m3/s", alias = "m³/s", alias = "m^3/s")]
    CubicMetrePerSecond,
    #[serde(rename = "L/s")]
    LitrePerSecond,
    #[serde(rename = "L/min", alias = "l/min")]
    LitrePerMinute,
    #[serde(rename = "m3/h", alias = "m³/h", alias = "m^3/h")]
    CubicMetrePerHour,
    #[serde(rename = "kg/s")]
    KilogramPerSecond,
    #[serde(rename = "g/mol")]
    GramPerMole,
    #[serde(rename = "kg/mol")]
    KilogramPerMole,
    #[serde(rename = "W/m2", alias = "W/m²", alias = "W/m^2")]
    WattPerSquareMetre,
    #[serde(rename = "V")]
    Volt,
    #[serde(rename = "A")]
    Ampere,
    #[serde(rename = "ohm", alias = "Ω")]
    Ohm,
    #[serde(rename = "Hz")]
    Hertz,
    #[serde(rename = "rev/s")]
    RevolutionsPerSecond,
    #[serde(rename = "rev/min", alias = "rpm")]
    RevolutionsPerMinute,
    #[serde(rename = "m/s")]
    MetrePerSecond,
    // Internal SI factor for the explicit molecular-weight units.
    #[serde(skip)]
    Mole,
    // Internal derived-unit identities are selected from explicit typed values.
    #[serde(skip)]
    PascalForSoundPressure,
    #[serde(skip)]
    FlowCubicMetrePerSecond,
    #[serde(skip)]
    FlowDecimetre,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dimension {
    Length,
    Area,
    Volume,
    Mass,
    Time,
    PlaneAngle,
    Force,
    // Same SI exponents as energy; a distinct IFC measure and unit role.
    Torque,
    Pressure,
    DynamicViscosity,
    MolecularWeight,
    AmountOfSubstance,
    ThermalExpansionCoefficient,
    IsothermalMoistureCapacity,
    // The SI exponents reduce to time, but the IFC quantity and unit role differ.
    VaporPermeability,
    // Same SI exponents as volumetric flow rate, distinct IFC quantity and role.
    MoistureDiffusivity,
    VolumetricFlowRate,
    MassFlowRate,
    HeatFluxDensity,
    ElectricVoltage,
    ElectricCurrent,
    ElectricResistance,
    // Same time exponent, distinct named IFC unit/measure from rotation.
    Frequency,
    RotationalFrequency,
    LinearVelocity,
    // Same SI dimensions as pressure; a distinct IFC measure and unit role.
    SoundPressure,
    // Logarithmic sound power level, distinct from pressure and linear power.
    SoundPowerLevel,
    Energy,
    Power,
    Temperature,
    ThermalTransmittance,
    ThermalConductivity,
    ThermalResistance,
    Illuminance,
}

impl PropertyValue {
    fn token(&self) -> &'static str {
        match self {
            Self::Label(_) => "IFCLABEL",
            Self::Text(_) => "IFCTEXT",
            Self::Identifier(_) => "IFCIDENTIFIER",
            Self::Boolean(_) => "IFCBOOLEAN",
            Self::Logical(_) => "IFCLOGICAL",
            Self::Integer(_) => "IFCINTEGER",
            Self::Real(_) => "IFCREAL",
            Self::Count(_) => "IFCCOUNTMEASURE",
            Self::Ratio(_) => "IFCRATIOMEASURE",
            Self::NormalisedRatio(_) => "IFCNORMALISEDRATIOMEASURE",
            Self::PositiveRatio(_) => "IFCPOSITIVERATIOMEASURE",
            Self::Length(_) => "IFCLENGTHMEASURE",
            Self::PositiveLength(_) => "IFCPOSITIVELENGTHMEASURE",
            Self::NonNegativeLength(_) => "IFCNONNEGATIVELENGTHMEASURE",
            Self::Area(_) => "IFCAREAMEASURE",
            Self::Volume(_) => "IFCVOLUMEMEASURE",
            Self::Mass(_) => "IFCMASSMEASURE",
            Self::Time(_) => "IFCTIMEMEASURE",
            Self::PlaneAngle(_) => "IFCPLANEANGLEMEASURE",
            Self::PositivePlaneAngle(_) => "IFCPOSITIVEPLANEANGLEMEASURE",
            Self::Force(_) => "IFCFORCEMEASURE",
            Self::Pressure(_) => "IFCPRESSUREMEASURE",
            Self::ModulusOfElasticity(_) => "IFCMODULUSOFELASTICITYMEASURE",
            Self::DynamicViscosity(_) => "IFCDYNAMICVISCOSITYMEASURE",
            Self::MolecularWeight(_) => "IFCMOLECULARWEIGHTMEASURE",
            Self::ThermalExpansionCoefficient(_) => "IFCTHERMALEXPANSIONCOEFFICIENTMEASURE",
            Self::IsothermalMoistureCapacity(_) => "IFCISOTHERMALMOISTURECAPACITYMEASURE",
            Self::VaporPermeability(_) => "IFCVAPORPERMEABILITYMEASURE",
            Self::MoistureDiffusivity(_) => "IFCMOISTUREDIFFUSIVITYMEASURE",
            Self::VolumetricFlowRate(_) => "IFCVOLUMETRICFLOWRATEMEASURE",
            Self::MassFlowRate(_) => "IFCMASSFLOWRATEMEASURE",
            Self::HeatFluxDensity(_) => "IFCHEATFLUXDENSITYMEASURE",
            Self::Torque(_) => "IFCTORQUEMEASURE",
            Self::ElectricVoltage(_) => "IFCELECTRICVOLTAGEMEASURE",
            Self::ElectricCurrent(_) => "IFCELECTRICCURRENTMEASURE",
            Self::ElectricResistance(_) => "IFCELECTRICRESISTANCEMEASURE",
            Self::Frequency(_) => "IFCFREQUENCYMEASURE",
            Self::RotationalFrequency(_) => "IFCROTATIONALFREQUENCYMEASURE",
            Self::LinearVelocity(_) => "IFCLINEARVELOCITYMEASURE",
            Self::SoundPressure(_) => "IFCSOUNDPRESSUREMEASURE",
            Self::SoundPowerLevel(_) => "IFCSOUNDPOWERLEVELMEASURE",
            Self::Ph(_) => "IFCPHMEASURE",
            Self::Energy(_) => "IFCENERGYMEASURE",
            Self::Power(_) => "IFCPOWERMEASURE",
            Self::ThermodynamicTemperature(_) => "IFCTHERMODYNAMICTEMPERATUREMEASURE",
            Self::ThermalTransmittance(_) => "IFCTHERMALTRANSMITTANCEMEASURE",
            Self::ThermalConductivity(_) => "IFCTHERMALCONDUCTIVITYMEASURE",
            Self::ThermalResistance(_) => "IFCTHERMALRESISTANCEMEASURE",
            Self::Illuminance(_) => "IFCILLUMINANCEMEASURE",
        }
    }

    fn dimension(&self) -> Option<Dimension> {
        use Dimension::*;
        Some(match self {
            Self::Length(_) | Self::PositiveLength(_) | Self::NonNegativeLength(_) => Length,
            Self::Area(_) => Area,
            Self::Volume(_) => Volume,
            Self::Mass(_) => Mass,
            Self::Time(_) => Time,
            Self::PlaneAngle(_) | Self::PositivePlaneAngle(_) => PlaneAngle,
            Self::Force(_) => Force,
            Self::Pressure(_) | Self::ModulusOfElasticity(_) => Pressure,
            Self::DynamicViscosity(_) => DynamicViscosity,
            Self::MolecularWeight(_) => MolecularWeight,
            Self::ThermalExpansionCoefficient(_) => ThermalExpansionCoefficient,
            Self::IsothermalMoistureCapacity(_) => IsothermalMoistureCapacity,
            Self::VaporPermeability(_) => VaporPermeability,
            Self::MoistureDiffusivity(_) => MoistureDiffusivity,
            Self::VolumetricFlowRate(_) => VolumetricFlowRate,
            Self::MassFlowRate(_) => MassFlowRate,
            Self::HeatFluxDensity(_) => HeatFluxDensity,
            Self::Torque(_) => Torque,
            Self::ElectricVoltage(_) => ElectricVoltage,
            Self::ElectricCurrent(_) => ElectricCurrent,
            Self::ElectricResistance(_) => ElectricResistance,
            Self::Frequency(_) => Frequency,
            Self::RotationalFrequency(_) => RotationalFrequency,
            Self::LinearVelocity(_) => LinearVelocity,
            Self::SoundPressure(_) => SoundPressure,
            Self::SoundPowerLevel(_) => SoundPowerLevel,
            Self::Energy(_) => Energy,
            Self::Power(_) => Power,
            Self::ThermodynamicTemperature(_) => Temperature,
            Self::ThermalTransmittance(_) => ThermalTransmittance,
            Self::ThermalConductivity(_) => ThermalConductivity,
            Self::ThermalResistance(_) => ThermalResistance,
            Self::Illuminance(_) => Illuminance,
            _ => return None,
        })
    }

    fn real(&self) -> Option<f64> {
        match self {
            Self::Real(value)
            | Self::Ratio(value)
            | Self::NormalisedRatio(value)
            | Self::PositiveRatio(value)
            | Self::Length(value)
            | Self::PositiveLength(value)
            | Self::NonNegativeLength(value)
            | Self::Area(value)
            | Self::Volume(value)
            | Self::Mass(value)
            | Self::Time(value)
            | Self::PlaneAngle(value)
            | Self::Force(value)
            | Self::Pressure(value)
            | Self::ModulusOfElasticity(value)
            | Self::Energy(value)
            | Self::Power(value)
            | Self::ThermodynamicTemperature(value)
            | Self::ThermalTransmittance(value)
            | Self::ThermalConductivity(value) => Some(*value),
            _ => None,
        }
    }

    fn check(&self, field: &str, unit: Option<PropertyUnit>) -> Result<(), String> {
        let in_domain = match self {
            Self::Label(v) | Self::Identifier(v) => v.chars().count() <= 255,
            Self::PositiveLength(v) => *v > 0.0,
            Self::NonNegativeLength(v) => *v >= 0.0,
            Self::NormalisedRatio(v) => (0.0..=1.0).contains(v),
            Self::PositiveRatio(v) => *v > 0.0,
            Self::PositivePlaneAngle(v) => v.as_f64().is_some_and(|n| n.is_finite() && n > 0.0),
            Self::Ph(v) => v.as_f64().is_some_and(|n| (0.0..=14.0).contains(&n)),
            Self::DynamicViscosity(value)
            | Self::MolecularWeight(value)
            | Self::ThermalExpansionCoefficient(value)
            | Self::IsothermalMoistureCapacity(value)
            | Self::VaporPermeability(value)
            | Self::MoistureDiffusivity(value)
            | Self::VolumetricFlowRate(value)
            | Self::MassFlowRate(value)
            | Self::HeatFluxDensity(value)
            | Self::Torque(value)
            | Self::ElectricVoltage(value)
            | Self::ElectricCurrent(value)
            | Self::ElectricResistance(value)
            | Self::Frequency(value)
            | Self::RotationalFrequency(value)
            | Self::LinearVelocity(value)
            | Self::SoundPressure(value)
            | Self::SoundPowerLevel(value)
            | Self::ThermalResistance(value)
            | Self::Illuminance(value) => value.is_finite(),
            _ => true,
        };
        if !in_domain || self.real().is_some_and(|r| !r.is_finite()) {
            if matches!(self, Self::PositiveRatio(_)) {
                return Err(format!(
                    "{field}: IfcPositiveRatioMeasure.WR1 requires a finite value greater than zero"
                ));
            }
            if matches!(self, Self::PositivePlaneAngle(_)) {
                return Err(format!(
                    "{field}: IfcPositivePlaneAngleMeasure.WR1 requires a finite value greater than zero"
                ));
            }
            if matches!(self, Self::Ph(_)) {
                return Err(format!(
                    "{field}: IfcPHMeasure.WR21 requires a finite value between 0 and 14 inclusive"
                ));
            }
            return Err(format!(
                "{field}: value outside the {} domain",
                self.token()
            ));
        }
        if let Some(unit) = unit {
            if self.dimension() != Some(unit.for_value(Some(self)).dimension()) {
                return Err(format!(
                    "{field}: explicit unit does not match {}",
                    self.token()
                ));
            }
        }
        Ok(())
    }

    fn encode(&self) -> String {
        let token = self.token();
        let data = match self {
            Self::Label(value) | Self::Text(value) | Self::Identifier(value) => {
                Quoted(value).to_string()
            }
            Self::Integer(value) | Self::Count(value) => value.to_string(),
            Self::Boolean(true) => ".T.".into(),
            Self::Boolean(false) => ".F.".into(),
            Self::Logical(value) => value.spf_token().into(),
            Self::DynamicViscosity(value)
            | Self::MolecularWeight(value)
            | Self::ThermalExpansionCoefficient(value)
            | Self::IsothermalMoistureCapacity(value)
            | Self::VaporPermeability(value)
            | Self::MoistureDiffusivity(value)
            | Self::VolumetricFlowRate(value)
            | Self::MassFlowRate(value)
            | Self::HeatFluxDensity(value)
            | Self::Torque(value)
            | Self::ElectricVoltage(value)
            | Self::ElectricCurrent(value)
            | Self::ElectricResistance(value)
            | Self::Frequency(value)
            | Self::RotationalFrequency(value)
            | Self::LinearVelocity(value)
            | Self::SoundPressure(value)
            | Self::SoundPowerLevel(value)
            | Self::PositivePlaneAngle(value)
            | Self::Ph(value)
            | Self::ThermalResistance(value)
            | Self::Illuminance(value) => value.to_step(),
            _ => Real(self.real().expect("real IFC value")).to_string(),
        };
        format!("{token}({data})")
    }
}

impl PropertyUnit {
    fn for_value(self, value: Option<&PropertyValue>) -> Self {
        // An explicit typed wrapper selects an IFC role for an otherwise
        // shared unit symbol. Older and absent values keep their original role.
        match (self, value) {
            (Self::CubicMetrePerSecond, Some(PropertyValue::VolumetricFlowRate(_))) => {
                Self::FlowCubicMetrePerSecond
            }
            (Self::Pascal, Some(PropertyValue::SoundPressure(_))) => Self::PascalForSoundPressure,
            _ => self,
        }
    }

    fn dimension(self) -> Dimension {
        use Dimension::*;
        match self {
            Self::Metre
            | Self::Millimetre
            | Self::Centimetre
            | Self::Micrometre
            | Self::Kilometre
            | Self::Foot
            | Self::Inch
            | Self::FlowDecimetre => Length,
            Self::SquareMetre
            | Self::SquareMillimetre
            | Self::SquareCentimetre
            | Self::SquareFoot
            | Self::SquareInch => Area,
            Self::CubicMetre
            | Self::CubicMillimetre
            | Self::CubicCentimetre
            | Self::CubicFoot
            | Self::CubicInch => Volume,
            Self::Gram | Self::Kilogram | Self::Tonne | Self::Pound => Mass,
            Self::Second | Self::Minute | Self::Hour | Self::Day => Time,
            Self::Radian | Self::Degree => PlaneAngle,
            Self::Newton | Self::Kilonewton => Force,
            Self::NewtonMetre => Torque,
            Self::Pascal | Self::Kilopascal | Self::Megapascal => Pressure,
            Self::PascalSecond => DynamicViscosity,
            Self::PerKelvin => ThermalExpansionCoefficient,
            Self::CubicMetrePerKilogram => IsothermalMoistureCapacity,
            Self::KilogramPerSecondMetrePascal => VaporPermeability,
            Self::CubicMetrePerSecond => MoistureDiffusivity,
            Self::FlowCubicMetrePerSecond
            | Self::LitrePerSecond
            | Self::LitrePerMinute
            | Self::CubicMetrePerHour => VolumetricFlowRate,
            Self::KilogramPerSecond => MassFlowRate,
            Self::GramPerMole | Self::KilogramPerMole => MolecularWeight,
            Self::Mole => AmountOfSubstance,
            Self::WattPerSquareMetre => HeatFluxDensity,
            Self::Volt => ElectricVoltage,
            Self::Ampere => ElectricCurrent,
            Self::Ohm => ElectricResistance,
            Self::Hertz => Frequency,
            Self::RevolutionsPerSecond | Self::RevolutionsPerMinute => RotationalFrequency,
            Self::MetrePerSecond => LinearVelocity,
            Self::PascalForSoundPressure => SoundPressure,
            Self::Joule | Self::Kilojoule | Self::KilowattHour => Energy,
            Self::Watt | Self::Kilowatt => Power,
            Self::Kelvin | Self::Celsius => Temperature,
            Self::WattPerSquareMetreKelvin => ThermalTransmittance,
            Self::WattPerMetreKelvin => ThermalConductivity,
            Self::SquareMetreKelvinPerWatt => ThermalResistance,
            Self::Lux | Self::Kilolux => Illuminance,
        }
    }

    fn unit_name(self) -> &'static str {
        use Dimension::*;
        match self.dimension() {
            Length => "LENGTHUNIT",
            Area => "AREAUNIT",
            Volume => "VOLUMEUNIT",
            Mass => "MASSUNIT",
            Time => "TIMEUNIT",
            PlaneAngle => "PLANEANGLEUNIT",
            Pressure => "PRESSUREUNIT",
            DynamicViscosity => "DYNAMICVISCOSITYUNIT",
            MolecularWeight => "MOLECULARWEIGHTUNIT",
            AmountOfSubstance => "AMOUNTOFSUBSTANCEUNIT",
            ThermalExpansionCoefficient => "THERMALEXPANSIONCOEFFICIENTUNIT",
            IsothermalMoistureCapacity => "ISOTHERMALMOISTURECAPACITYUNIT",
            VaporPermeability => "VAPORPERMEABILITYUNIT",
            MoistureDiffusivity => "MOISTUREDIFFUSIVITYUNIT",
            VolumetricFlowRate => "VOLUMETRICFLOWRATEUNIT",
            MassFlowRate => "MASSFLOWRATEUNIT",
            HeatFluxDensity => "HEATFLUXDENSITYUNIT",
            ElectricVoltage => "ELECTRICVOLTAGEUNIT",
            ElectricCurrent => "ELECTRICCURRENTUNIT",
            ElectricResistance => "ELECTRICRESISTANCEUNIT",
            Frequency => "FREQUENCYUNIT",
            RotationalFrequency => "ROTATIONALFREQUENCYUNIT",
            LinearVelocity => "LINEARVELOCITYUNIT",
            SoundPressure => "SOUNDPRESSUREUNIT",
            SoundPowerLevel => "SOUNDPOWERLEVELUNIT",
            Force => "FORCEUNIT",
            Torque => "TORQUEUNIT",
            Energy => "ENERGYUNIT",
            Power => "POWERUNIT",
            Temperature => "THERMODYNAMICTEMPERATUREUNIT",
            ThermalTransmittance => "THERMALTRANSMITTANCEUNIT",
            ThermalConductivity => "USERDEFINED",
            ThermalResistance => "THERMALRESISTANCEUNIT",
            Illuminance => "ILLUMINANCEUNIT",
        }
    }
}

impl PropertyData {
    fn name(&self) -> &str {
        match self {
            Self::Single { name, .. }
            | Self::List { name, .. }
            | Self::Bounded { name, .. }
            | Self::Table { name, .. }
            | Self::Reference { name, .. }
            | Self::MaterialReference { name, .. }
            | Self::Enumerated { name, .. }
            | Self::Complex { name, .. } => name,
        }
    }
}

fn check_identifier(value: &str, field: &str) -> Result<(), String> {
    if value.is_empty() || value.chars().count() > 255 {
        return Err(format!("{field}: expected a name of 1 to 255 characters"));
    }
    Ok(())
}

fn same_values<'a>(
    values: impl IntoIterator<Item = &'a PropertyValue>,
    unit: Option<PropertyUnit>,
    field: &str,
) -> Result<(), String> {
    let mut previous = None;
    for value in values {
        value.check(field, unit)?;
        if previous.is_some_and(|token| token != value.token()) {
            return Err(format!("{field}: expected a common IFC value type"));
        }
        previous = Some(value.token());
    }
    Ok(())
}

fn check_list(
    values: Option<&[PropertyValue]>,
    unit: Option<PropertyUnit>,
    field: &str,
) -> Result<(), String> {
    match values {
        Some([]) => Err(format!("{field}: an authored IFC LIST cannot be empty")),
        Some(values) => same_values(values, unit, field),
        None => Ok(()),
    }
}

pub(crate) fn check_part21_text(value: Option<&str>, field: &str) -> Result<(), String> {
    // ISO 10303-21 §6.4.3.5 limits the encoded string, including delimiters.
    const MAX_STRING_OCTETS: usize = 32_769;
    if let Some(text) = value {
        let length = Quoted(text).to_string().len();
        if length > MAX_STRING_OCTETS {
            return Err(format!(
                "{field}: Part 21 string exceeds {MAX_STRING_OCTETS} encoded octets including quotes; got {length}"
            ));
        }
    }
    Ok(())
}

fn check_single_value(
    value: Option<&PropertyValue>,
    unit: Option<PropertyUnit>,
    field: &str,
) -> Result<(), String> {
    if let Some(value) = value {
        value.check(field, unit)?;
    }
    Ok(())
}

/// Exact IFC4X3_ADD2 Annex A members qualified in the native material lane.
pub(crate) fn is_optical_ratio_member(set: Option<&str>, name: &str) -> bool {
    matches!(
        (set, name),
        (
            Some("Pset_MaterialOptical"),
            "VisibleTransmittance"
                | "SolarTransmittance"
                | "ThermalIrTransmittance"
                | "ThermalIrEmissivityFront"
                | "ThermalIrEmissivityBack"
                | "VisibleReflectanceFront"
                | "VisibleReflectanceBack"
                | "SolarReflectanceFront"
                | "SolarReflectanceBack"
        )
    )
}

/// Exact IFC4X3_ADD2 vapour-resistance factors in the native material lane.
pub(crate) fn is_vapor_resistance_factor(set: Option<&str>, name: &str) -> bool {
    matches!(
        (set, name),
        (
            Some("Pset_MaterialHygroscopic"),
            "UpperVaporResistanceFactor" | "LowerVaporResistanceFactor"
        )
    )
}

impl MaterialPropertySetData {
    pub(crate) fn validate(&self, field: &str) -> Result<(), String> {
        // IfcExtendedProperties.Name is OPTIONAL IfcIdentifier STRING(255);
        // unlike a required native property name, an empty literal is allowed.
        if self
            .name
            .as_ref()
            .is_some_and(|name| name.chars().count() > 255)
        {
            return Err(format!(
                "{field}.name: IfcIdentifier allows at most 255 characters"
            ));
        }
        check_part21_text(self.description.as_deref(), &format!("{field}.description"))?;
        if self.properties.is_empty() {
            return Err(format!(
                "{field}.properties: its IFC property SET cannot be empty"
            ));
        }
        let mut names = BTreeMap::new();
        for (index, property) in self.properties.iter().enumerate() {
            let at = format!("{field}.properties[{index}]");
            check_identifier(&property.name, &format!("{at}.name"))?;
            if let Some(previous) = names.insert(&property.name, index) {
                return Err(format!(
                    "{at}.name: duplicate property name '{}' from {field}.properties[{previous}].name",
                    property.name
                ));
            }
            let at = format!("{at} '{}'", property.name);
            check_part21_text(
                property.specification.as_deref(),
                &format!("{at}.specification"),
            )?;
            if let Some(PropertyValue::Text(text)) = &property.value {
                check_part21_text(Some(text), &format!("{at}.value"))?;
            }
            self.validate_published_member(property, &at)?;
            check_single_value(property.value.as_ref(), property.unit, &at)?;
        }
        Ok(())
    }

    fn validate_published_member(
        &self,
        property: &MaterialSingleProperty,
        field: &str,
    ) -> Result<(), String> {
        // Exact case-sensitive IFC4X3_ADD2 Annex A definitions qualified here.
        // NominalValue is optional; the type requirement applies to a value
        // actually present. An explicit unit still has to match the member.
        match (self.name.as_deref(), property.name.as_str()) {
            (Some("Pset_MaterialCommon"), "MassDensity") => {
                return Err(format!(
                    "{field}.name: Pset_MaterialCommon.MassDensity uses IfcMassDensityMeasure; supply materials[].mass_density_kg_m3"
                ));
            }
            (Some("Pset_MaterialCommon"), "MolecularWeight") => {
                if property
                    .value
                    .as_ref()
                    .is_some_and(|v| !matches!(v, PropertyValue::MolecularWeight(_)))
                {
                    return Err(format!(
                        "{field}.value: Pset_MaterialCommon.MolecularWeight requires IfcMolecularWeightMeasure"
                    ));
                }
                if property.unit.is_some_and(|unit| {
                    !matches!(unit, PropertyUnit::GramPerMole | PropertyUnit::KilogramPerMole)
                }) {
                    return Err(format!(
                        "{field}.unit: explicit unit does not match IfcMolecularWeightMeasure for Pset_MaterialCommon.MolecularWeight; use g/mol or kg/mol"
                    ));
                }
            }
            (Some("Pset_MaterialCommon"), "Porosity") => {
                if property
                    .value
                    .as_ref()
                    .is_some_and(|v| !matches!(v, PropertyValue::NormalisedRatio(_)))
                {
                    return Err(format!("{field}.value: Pset_MaterialCommon.Porosity requires IfcNormalisedRatioMeasure"));
                }
                if property.unit.is_some() {
                    return Err(format!("{field}.unit: Pset_MaterialCommon.Porosity is dimensionless and takes no explicit unit"));
                }
            }
            (Some("Pset_MaterialThermal"), "SpecificHeatCapacity") => {
                return Err(format!(
                    "{field}.name: Pset_MaterialThermal.SpecificHeatCapacity uses IfcSpecificHeatCapacityMeasure; supply materials[].specific_heat_capacity_j_kg_k"
                ));
            }
            (Some("Pset_MaterialThermal"), "BoilingPoint" | "FreezingPoint") => {
                if property
                    .value
                    .as_ref()
                    .is_some_and(|v| !matches!(v, PropertyValue::ThermodynamicTemperature(_)))
                {
                    return Err(format!(
                        "{field}.value: {} requires IfcThermodynamicTemperatureMeasure",
                        property.name
                    ));
                }
                if property
                    .unit
                    .is_some_and(|unit| unit.dimension() != Dimension::Temperature)
                {
                    return Err(format!("{field}.unit: explicit unit does not match IfcThermodynamicTemperatureMeasure for {}", property.name));
                }
            }
            (Some("Pset_MaterialThermal"), "ThermalConductivity") => {
                if property
                    .value
                    .as_ref()
                    .is_some_and(|v| !matches!(v, PropertyValue::ThermalConductivity(_)))
                {
                    return Err(format!("{field}.value: Pset_MaterialThermal.ThermalConductivity requires IfcThermalConductivityMeasure"));
                }
                if property
                    .unit
                    .is_some_and(|unit| unit != PropertyUnit::WattPerMetreKelvin)
                {
                    return Err(format!("{field}.unit: explicit unit does not match IfcThermalConductivityMeasure; use W/(m·K) or omit it"));
                }
            }
            (Some("Pset_MaterialMechanical"), "YoungModulus" | "ShearModulus") => {
                if property
                    .value
                    .as_ref()
                    .is_some_and(|v| !matches!(v, PropertyValue::ModulusOfElasticity(_)))
                {
                    return Err(format!(
                        "{field}.value: Pset_MaterialMechanical.{} requires IfcModulusOfElasticityMeasure",
                        property.name
                    ));
                }
                if property
                    .unit
                    .is_some_and(|unit| unit.dimension() != Dimension::Pressure)
                {
                    return Err(format!(
                        "{field}.unit: explicit unit does not match IfcModulusOfElasticityMeasure for {}; use Pa, kPa, or MPa",
                        property.name
                    ));
                }
            }
            (Some("Pset_MaterialMechanical"), "PoissonRatio") => {
                if property
                    .value
                    .as_ref()
                    .is_some_and(|v| !matches!(v, PropertyValue::PositiveRatio(_)))
                {
                    return Err(format!(
                        "{field}.value: Pset_MaterialMechanical.PoissonRatio requires IfcPositiveRatioMeasure"
                    ));
                }
                if property.unit.is_some() {
                    return Err(format!(
                        "{field}.unit: Pset_MaterialMechanical.PoissonRatio is dimensionless and takes no explicit unit"
                    ));
                }
            }
            (Some("Pset_MaterialMechanical"), "DynamicViscosity") => {
                if property
                    .value
                    .as_ref()
                    .is_some_and(|v| !matches!(v, PropertyValue::DynamicViscosity(_)))
                {
                    return Err(format!(
                        "{field}.value: Pset_MaterialMechanical.DynamicViscosity requires IfcDynamicViscosityMeasure"
                    ));
                }
                if property
                    .unit
                    .is_some_and(|unit| unit != PropertyUnit::PascalSecond)
                {
                    return Err(format!(
                        "{field}.unit: explicit unit does not match IfcDynamicViscosityMeasure for Pset_MaterialMechanical.DynamicViscosity; use Pa*s"
                    ));
                }
            }
            (Some("Pset_MaterialMechanical"), "ThermalExpansionCoefficient") => {
                if property
                    .value
                    .as_ref()
                    .is_some_and(|v| !matches!(v, PropertyValue::ThermalExpansionCoefficient(_)))
                {
                    return Err(format!(
                        "{field}.value: Pset_MaterialMechanical.ThermalExpansionCoefficient requires IfcThermalExpansionCoefficientMeasure"
                    ));
                }
                if property
                    .unit
                    .is_some_and(|unit| unit != PropertyUnit::PerKelvin)
                {
                    return Err(format!(
                        "{field}.unit: explicit unit does not match IfcThermalExpansionCoefficientMeasure for Pset_MaterialMechanical.ThermalExpansionCoefficient; use 1/K"
                    ));
                }
            }
            (set, name) if is_optical_ratio_member(set, name) => {
                match property.value.as_ref() {
                    None => {}
                    Some(PropertyValue::NormalisedRatio(value)) => {
                        if !(0.0..=1.0).contains(value) {
                            return Err(format!(
                                "{field}.value: Pset_MaterialOptical.{name}: IfcNormalisedRatioMeasure.WR1 requires a finite value between 0 and 1 inclusive"
                            ));
                        }
                    }
                    Some(_) => {
                        return Err(format!(
                            "{field}.value: Pset_MaterialOptical.{name} requires IfcNormalisedRatioMeasure"
                        ));
                    }
                }
                if property.unit.is_some() {
                    return Err(format!(
                        "{field}.unit: Pset_MaterialOptical.{name} uses dimensionless IfcNormalisedRatioMeasure and takes no explicit unit"
                    ));
                }
            }
            (set, name) if is_vapor_resistance_factor(set, name) => {
                if let Some(value) = &property.value {
                    if !matches!(value, PropertyValue::PositiveRatio(_)) {
                        return Err(format!(
                            "{field}.value: Pset_MaterialHygroscopic.{name} requires IfcPositiveRatioMeasure"
                        ));
                    }
                    value.check(&format!("{field}.value"), None)?;
                }
                if property.unit.is_some() {
                    return Err(format!(
                        "{field}.unit: Pset_MaterialHygroscopic.{name} uses dimensionless IfcPositiveRatioMeasure and takes no explicit unit"
                    ));
                }
            }
            (Some("Pset_MaterialHygroscopic"), "IsothermalMoistureCapacity") => {
                if property
                    .value
                    .as_ref()
                    .is_some_and(|v| !matches!(v, PropertyValue::IsothermalMoistureCapacity(_)))
                {
                    return Err(format!(
                        "{field}.value: Pset_MaterialHygroscopic.IsothermalMoistureCapacity requires IfcIsothermalMoistureCapacityMeasure"
                    ));
                }
                if property
                    .unit
                    .is_some_and(|unit| unit != PropertyUnit::CubicMetrePerKilogram)
                {
                    return Err(format!(
                        "{field}.unit: explicit unit does not match IfcIsothermalMoistureCapacityMeasure for Pset_MaterialHygroscopic.IsothermalMoistureCapacity; use m3/kg"
                    ));
                }
            }
            (Some("Pset_MaterialHygroscopic"), "VaporPermeability") => {
                if property
                    .value
                    .as_ref()
                    .is_some_and(|v| !matches!(v, PropertyValue::VaporPermeability(_)))
                {
                    return Err(format!(
                        "{field}.value: Pset_MaterialHygroscopic.VaporPermeability requires IfcVaporPermeabilityMeasure"
                    ));
                }
                if property
                    .unit
                    .is_some_and(|unit| unit != PropertyUnit::KilogramPerSecondMetrePascal)
                {
                    return Err(format!(
                        "{field}.unit: explicit unit does not match IfcVaporPermeabilityMeasure for Pset_MaterialHygroscopic.VaporPermeability; use kg/(s*m*Pa)"
                    ));
                }
            }
            (Some("Pset_MaterialHygroscopic"), "MoistureDiffusivity") => {
                if property
                    .value
                    .as_ref()
                    .is_some_and(|v| !matches!(v, PropertyValue::MoistureDiffusivity(_)))
                {
                    return Err(format!(
                        "{field}.value: Pset_MaterialHygroscopic.MoistureDiffusivity requires IfcMoistureDiffusivityMeasure"
                    ));
                }
                if property
                    .unit
                    .is_some_and(|unit| unit != PropertyUnit::CubicMetrePerSecond)
                {
                    return Err(format!(
                        "{field}.unit: explicit unit does not match IfcMoistureDiffusivityMeasure for Pset_MaterialHygroscopic.MoistureDiffusivity; use m3/s"
                    ));
                }
            }
            _ => {}
        }
        Ok(())
    }
}

fn check_table_column(
    values: &[PropertyValue],
    unit: Option<PropertyUnit>,
    field: &str,
    defining: bool,
) -> Result<(), String> {
    let first = values
        .first()
        .ok_or_else(|| format!("{field}: an authored IFC LIST cannot be empty"))?;
    let mut keys = BTreeMap::new();
    for (index, value) in values.iter().enumerate() {
        let cell = format!("{field}[{index}]");
        if value.token() != first.token() {
            let rule = if defining { "WR22" } else { "WR23" };
            return Err(format!(
                "{cell}: IfcPropertyTableValue.{rule} requires a common IFC value type; expected {} but got {}",
                first.token(), value.token()
            ));
        }
        value.check(&cell, unit)?;
        if let PropertyValue::Text(text) = value {
            check_part21_text(Some(text), &cell)?;
        }
        if defining {
            // Typed STEP encodings preserve exact strings and integers, and
            // canonicalize numeric aliases such as -0 and 0 to one value.
            if let Some(previous) = keys.insert(value.encode(), index) {
                return Err(format!(
                    "{cell}: duplicates defining value at index {previous}"
                ));
            }
        }
    }
    Ok(())
}

fn check_properties<'a>(
    properties: &'a [PropertyData],
    field: &str,
    enumerations: &mut BTreeMap<&'a str, &'a EnumerationData>,
    duct_sealant: bool,
) -> Result<(), String> {
    if properties.is_empty() {
        return Err(format!("{field}: its IFC property SET cannot be empty"));
    }
    let mut names = BTreeSet::new();
    for (i, property) in properties.iter().enumerate() {
        let label = format!("{field}[{i}]");
        let name = property.name();
        check_identifier(name, &format!("{label}.name"))?;
        if !names.insert(name) {
            return Err(format!("{label}: duplicate property name '{name}'"));
        }
        let label = format!("{label} '{name}'");
        match property {
            PropertyData::Single { value, unit, .. } => {
                check_single_value(value.as_ref(), *unit, &label)?
            }
            PropertyData::List { values, unit, .. } => {
                check_list(values.as_deref(), *unit, &label)?;
            }
            PropertyData::Bounded {
                upper,
                lower,
                set_point,
                unit,
                ..
            } => {
                same_values(upper.iter().chain(lower).chain(set_point), *unit, &label)?;
            }
            PropertyData::Table {
                specification,
                defining_values,
                defined_values,
                expression,
                defining_unit,
                defined_unit,
                ..
            } => {
                match (defining_values, defined_values) {
                    (None, None) => {}
                    (Some(defining), Some(defined)) if defining.len() == defined.len() => {
                        check_table_column(defining, *defining_unit, &format!("{label}.defining_values"), true)?;
                        check_table_column(defined, *defined_unit, &format!("{label}.defined_values"), false)?;
                    }
                    (Some(defining), Some(defined)) => {
                        return Err(format!(
                            "{label}: IfcPropertyTableValue.WR21 requires defining_values and defined_values to have equal lengths; got {} and {}",
                            defining.len(), defined.len()
                        ));
                    }
                    _ => return Err(format!(
                        "{label}: IfcPropertyTableValue.WR21 requires defining_values and defined_values both present or both absent"
                    )),
                }
                check_part21_text(specification.as_deref(), &format!("{label}.specification"))?;
                check_part21_text(expression.as_deref(), &format!("{label}.expression"))?;
            }
            PropertyData::Reference {
                specification,
                usage_name,
                property_reference,
                ..
            } => {
                check_part21_text(specification.as_deref(), &format!("{label}.specification"))?;
                check_part21_text(usage_name.as_deref(), &format!("{label}.usage_name"))?;
                if property_reference
                    .as_ref()
                    .is_some_and(|target| target.ref_key.trim().is_empty())
                {
                    return Err(format!(
                        "{label}.property_reference.ref: expected a nonblank record key"
                    ));
                }
            }
            PropertyData::MaterialReference {
                specification,
                usage_name,
                material_key,
                ..
            } => {
                if !duct_sealant || name != "DuctSealant" {
                    return Err(format!(
                        "{label}: material_reference is only for top-level Pset_DistributionSystemTypeVentilation.DuctSealant on authored VENTILATION systems"
                    ));
                }
                check_part21_text(specification.as_deref(), &format!("{label}.specification"))?;
                check_part21_text(usage_name.as_deref(), &format!("{label}.usage_name"))?;
                if material_key.trim().is_empty() {
                    return Err(format!(
                        "{label}.material_key: expected a nonblank authored material key"
                    ));
                }
            }
            PropertyData::Enumerated {
                values,
                enumeration,
                ..
            } => {
                check_identifier(&enumeration.name, &format!("{label}.enumeration.name"))?;
                check_list(
                    Some(&enumeration.values),
                    enumeration.unit,
                    &format!("{label}.enumeration.values"),
                )?;
                let mut unique = BTreeSet::new();
                for choice in &enumeration.values {
                    if !unique.insert(choice.encode()) {
                        return Err(format!("{label}: repeated IFC enumeration choice"));
                    }
                }
                check_list(values.as_deref(), enumeration.unit, &label)?;
                if let Some(values) = values {
                    if values.iter().any(|v| !unique.contains(&v.encode())) {
                        return Err(format!(
                            "{label}: selected value is not an authored enumeration choice"
                        ));
                    }
                }
                if let Some(previous) = enumerations.insert(&enumeration.name, enumeration) {
                    if previous != enumeration {
                        return Err(format!(
                            "{label}: conflicting enumeration definitions named '{}'",
                            enumeration.name
                        ));
                    }
                }
            }
            PropertyData::Complex {
                usage_name,
                properties,
                ..
            } => {
                check_identifier(usage_name, &format!("{label}.usage_name"))?;
                check_properties(properties, &format!("{label}.properties"), enumerations, false)?;
            }
        }
    }
    Ok(())
}

pub(crate) fn validate(
    sets: &[PropertySetData],
    endpoints: &BTreeSet<&str>,
    type_ids: &BTreeSet<&str>,
    ventilation_system: impl Fn(&str) -> bool,
) -> Result<(), String> {
    let mut enumerations = BTreeMap::new();
    let mut assigned_to_type = BTreeSet::new();
    for (i, set) in sets.iter().enumerate() {
        let field = format!("property_sets[{i}]");
        check_identifier(&set.name, &format!("{field}.name"))?;
        if set.object_ids.is_empty() {
            return Err(format!("{field}.object_ids: expected at least one target"));
        }
        let mut has_occurrence = false;
        let mut targets = BTreeSet::new();
        for object in &set.object_ids {
            if !endpoints.contains(object.as_str()) {
                return Err(format!("{field}.object_ids: no authored target '{object}'"));
            }
            if !targets.insert(object) {
                return Err(format!("{field}.object_ids: repeated target '{object}'"));
            }
            if type_ids.contains(object.as_str()) {
                if !assigned_to_type.insert((object, &set.name)) {
                    return Err(format!(
                        "{field}: IFC type '{object}' repeats property set '{}'",
                        set.name
                    ));
                }
            } else {
                has_occurrence = true;
            }
        }
        if !has_occurrence && set.relationship_id.is_some() {
            return Err(format!("{field}.relationship_id: IFC attaches type-level properties directly, without a relationship ID"));
        }
        let duct_sealant = set.name == "Pset_DistributionSystemTypeVentilation"
            && set.object_ids.iter().all(|id| ventilation_system(id));
        check_properties(
            &set.properties,
            &format!("{field}.properties"),
            &mut enumerations,
            duct_sealant,
        )?;
    }
    Ok(())
}

const DOOR_LINING_NAME: &str = "Pset_DoorLiningProperties";
const WINDOW_LINING_NAME: &str = "Pset_WindowLiningProperties";
const DOOR_PANEL_NAME: &str = "Pset_DoorPanelProperties";
const WINDOW_PANEL_NAME: &str = "Pset_WindowPanelProperties";

#[derive(Deserialize)]
struct OpeningAnnex {
    templates: OpeningTemplates,
    enumerations: PanelEnumerations,
}

#[derive(Deserialize)]
struct OpeningTemplates {
    #[serde(rename = "Pset_DoorLiningProperties")]
    door_lining: PublishedContract,
    #[serde(rename = "Pset_WindowLiningProperties")]
    window_lining: PublishedContract,
    #[serde(rename = "Pset_DoorPanelProperties")]
    door_panel: PublishedContract,
    #[serde(rename = "Pset_WindowPanelProperties")]
    window_panel: PublishedContract,
}

#[derive(Deserialize)]
struct PanelEnumerations {
    #[serde(rename = "PEnum_DoorPanelOperationEnum")]
    door_operation: Vec<String>,
    #[serde(rename = "PEnum_DoorPanelPositionEnum")]
    door_position: Vec<String>,
    #[serde(rename = "PEnum_WindowPanelOperationEnum")]
    window_operation: Vec<String>,
    #[serde(rename = "PEnum_WindowPanelPositionEnum")]
    window_position: Vec<String>,
}

impl PanelEnumerations {
    fn get(&self, name: &str) -> Option<&[String]> {
        match name {
            "PEnum_DoorPanelOperationEnum" => Some(&self.door_operation),
            "PEnum_DoorPanelPositionEnum" => Some(&self.door_position),
            "PEnum_WindowPanelOperationEnum" => Some(&self.window_operation),
            "PEnum_WindowPanelPositionEnum" => Some(&self.window_position),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
struct PublishedContract {
    applies_to: Vec<String>,
    members: Vec<PublishedMember>,
}

#[derive(Deserialize)]
struct PublishedMember {
    name: String,
    entity: String,
    value_type: Option<String>,
    enum_name: Option<String>,
}

fn check_published_opening_member(
    property: &PropertyData,
    member: &PublishedMember,
    enumerations: &PanelEnumerations,
    path: &str,
) -> Result<(), String> {
    match (
        member.entity.as_str(),
        member.value_type.as_deref(),
        member.enum_name.as_deref(),
    ) {
        ("IfcPropertySingleValue", Some(value_type), None) => {
            let PropertyData::Single { value, unit, .. } = property else {
                return Err(format!("{path}: requires {}", member.entity));
            };
            if let Some(value) = value {
                if !value.token().eq_ignore_ascii_case(value_type) {
                    return Err(format!(
                        "{path}: requires {value_type} (got {})",
                        value.token()
                    ));
                }
            }
            if let Some(unit) = unit {
                let requires_length = matches!(
                    value_type,
                    "IfcLengthMeasure" | "IfcPositiveLengthMeasure" | "IfcNonNegativeLengthMeasure"
                );
                if !requires_length || unit.dimension() != Dimension::Length {
                    return Err(format!(
                        "{path}.unit: explicit unit does not match {value_type}"
                    ));
                }
            }
        }
        ("IfcPropertyEnumeratedValue", None, Some(name)) => {
            let PropertyData::Enumerated { enumeration, .. } = property else {
                return Err(format!("{path}: requires {}", member.entity));
            };
            if enumeration.name != name {
                return Err(format!("{path}.enumeration.name: requires {name}"));
            }
            if enumeration.unit.is_some() {
                return Err(format!("{path}.enumeration.unit: {name} takes no unit"));
            }
            let published = enumerations
                .get(name)
                .ok_or_else(|| format!("{path}: missing released enumeration {name}"))?;
            let expected: BTreeSet<_> = published.iter().map(String::as_str).collect();
            let mut actual = BTreeSet::new();
            for choice in &enumeration.values {
                let PropertyValue::Label(choice) = choice else {
                    return Err(format!(
                        "{path}.enumeration.values: {name} requires IfcLabel"
                    ));
                };
                actual.insert(choice.as_str());
            }
            // Enumeration definitions are required by the existing author form.
            // Compare domains, not order; leave authored order and selections alone.
            // The generic property check already rejects repeated definitions and
            // selections that are not in the authored domain.
            if actual != expected {
                let missing: Vec<_> = expected.difference(&actual).copied().collect();
                let extra: Vec<_> = actual.difference(&expected).copied().collect();
                return Err(format!(
                    "{path}.enumeration.values: {name} requires the released domain; missing {missing:?}; extra {extra:?}"
                ));
            }
        }
        _ => return Err(format!("{path}: unsupported released property contract")),
    }
    Ok(())
}

/// Check exact published members of supported door/window property sets.
/// Preserve absent values, custom members, and the schema-record route.
pub(crate) fn validate_published_opening_sets<'a>(
    sets: &[PropertySetData],
    class_for: impl Fn(&str) -> Option<&'a str>,
) -> Result<(), String> {
    static CONTRACT: OnceLock<Result<OpeningAnnex, String>> = OnceLock::new();
    for (i, set) in sets.iter().enumerate() {
        let name = set.name.as_str();
        if !matches!(
            name,
            DOOR_LINING_NAME | WINDOW_LINING_NAME | DOOR_PANEL_NAME | WINDOW_PANEL_NAME
        ) {
            continue;
        }
        let catalog = CONTRACT
            .get_or_init(|| {
                serde_json::from_str::<OpeningAnnex>(crate::annex_a_catalog())
                    .map_err(|why| format!("invalid released opening property catalog: {why}"))
            })
            .as_ref()
            .map_err(Clone::clone)?;
        let contract = match name {
            DOOR_LINING_NAME => &catalog.templates.door_lining,
            WINDOW_LINING_NAME => &catalog.templates.window_lining,
            DOOR_PANEL_NAME => &catalog.templates.door_panel,
            WINDOW_PANEL_NAME => &catalog.templates.window_panel,
            _ => unreachable!("checked opening property set name"),
        };
        let at = format!("property_sets[{i}] {name}");
        let schema = crate::schema_values::Schema::load().map_err(|why| why.to_string())?;
        for object in &set.object_ids {
            let actual = class_for(object).unwrap_or("unknown");
            if !contract.applies_to.iter().any(|expected| {
                actual.eq_ignore_ascii_case(expected) || schema.is_subtype(actual, expected)
            }) {
                return Err(format!(
                    "{at}.object_ids: '{object}' has class {actual}; released applicability: {}",
                    contract.applies_to.join(", ")
                ));
            }
        }
        for (j, property) in set.properties.iter().enumerate() {
            let Some(member) = contract.members.iter().find(|m| m.name == property.name()) else {
                continue;
            };
            let path = format!("{at}.properties[{j}] {}", member.name);
            check_published_opening_member(property, member, &catalog.enumerations, &path)?;
        }
    }
    Ok(())
}

#[derive(Default)]
struct UnitWriter {
    ids: BTreeMap<PropertyUnit, Id>,
    isothermal_volume: Option<Id>,
    isothermal_kilogram: Option<Id>,
    vapor_permeability_factors: VaporPermeabilityFactors,
}

#[derive(Clone, Copy, Default)]
struct VaporPermeabilityFactors {
    metre: Option<Id>,
    kilogram: Option<Id>,
    pascal: Option<Id>,
    second: Option<Id>,
}

/// Share exact material measure units, including role-local SI factor hints.
pub(crate) struct MaterialMeasureUnitReuse {
    isothermal_volume: Option<Id>,
    isothermal_kilogram: Option<Id>,
    isothermal_unit: Option<Id>,
    vapor_permeability_factors: VaporPermeabilityFactors,
    vapor_permeability_unit: Option<Id>,
    moisture_diffusivity_unit: Option<Id>,
    molecular_weight_g_per_mol_unit: Option<Id>,
    molecular_weight_kg_per_mol_unit: Option<Id>,
    molecular_weight_mole: Option<Id>,
}

impl UnitWriter {
    fn apply_material_measure_reuse(&mut self, reuse: MaterialMeasureUnitReuse) {
        self.isothermal_volume = reuse.isothermal_volume;
        self.isothermal_kilogram = reuse.isothermal_kilogram;
        self.vapor_permeability_factors = reuse.vapor_permeability_factors;
        for (role, unit) in [
            (PropertyUnit::CubicMetrePerKilogram, reuse.isothermal_unit),
            (
                PropertyUnit::KilogramPerSecondMetrePascal,
                reuse.vapor_permeability_unit,
            ),
            (
                PropertyUnit::CubicMetrePerSecond,
                reuse.moisture_diffusivity_unit,
            ),
            (PropertyUnit::GramPerMole, reuse.molecular_weight_g_per_mol_unit),
            (PropertyUnit::KilogramPerMole, reuse.molecular_weight_kg_per_mol_unit),
            (PropertyUnit::Mole, reuse.molecular_weight_mole),
        ] {
            if let Some(unit) = unit {
                self.ids.entry(role).or_insert(unit);
            }
        }
    }

    fn emit_single(
        &mut self,
        out: &mut Writer,
        name: &str,
        specification: Option<&str>,
        value: Option<&PropertyValue>,
        unit: Option<PropertyUnit>,
    ) -> Id {
        let unit = optional_id(unit.map(|unit| self.emit(out, unit.for_value(value))));
        out.entity(
            "IFCPROPERTYSINGLEVALUE",
            format_args!(
                "{},{},{},{unit}",
                Quoted(name),
                optional_text(specification),
                one_value(value),
            ),
        )
    }

    fn emit(&mut self, out: &mut Writer, unit: PropertyUnit) -> Id {
        if let Some(&known) = self.ids.get(&unit) {
            return known;
        }
        use PropertyUnit::*;
        let id = match unit {
            Foot | Inch | SquareFoot | SquareInch | CubicFoot | CubicInch | Pound | Minute
            | Hour | Day | Degree | KilowattHour => self.conversion(out, unit),
            WattPerSquareMetreKelvin | WattPerMetreKelvin => self.derived(out, unit),
            SquareMetreKelvinPerWatt => {
                let metre = self.emit(out, Metre);
                let kelvin = self.emit(out, Kelvin);
                let watt = self.emit(out, Watt);
                Self::derived_elements(out, unit, None, &[(metre, 2), (kelvin, 1), (watt, -1)])
            }
            PascalSecond => {
                let pascal = self.emit(out, Pascal);
                let second = self.emit(out, Second);
                Self::derived_elements(out, unit, None, &[(pascal, 1), (second, 1)])
            }
            GramPerMole | KilogramPerMole => {
                // IFC models mass as GRAM with an optional KILO prefix.
                // Keep the stated scale; both forms divide by one SI mole.
                let mass = if unit == KilogramPerMole {
                    self.isothermal_kilogram.unwrap_or_else(|| self.emit(out, Kilogram))
                } else {
                    self.emit(out, Gram)
                };
                let mole = self.emit(out, Mole);
                Self::derived_elements(out, unit, None, &[(mass, 1), (mole, -1)])
            }
            PerKelvin => {
                let kelvin = self.emit(out, Kelvin);
                Self::derived_elements(out, unit, None, &[(kelvin, -1)])
            }
            CubicMetrePerKilogram => {
                let volume = self
                    .isothermal_volume
                    .unwrap_or_else(|| self.emit(out, CubicMetre));
                let mass = self
                    .isothermal_kilogram
                    .unwrap_or_else(|| self.emit(out, Kilogram));
                Self::derived_elements(out, unit, None, &[(volume, 1), (mass, -1)])
            }
            KilogramPerSecondMetrePascal => {
                let hints = self.vapor_permeability_factors;
                let mass = hints
                    .kilogram
                    .or(self.isothermal_kilogram)
                    .unwrap_or_else(|| self.emit(out, Kilogram));
                let second = hints.second.unwrap_or_else(|| self.emit(out, Second));
                let metre = hints.metre.unwrap_or_else(|| self.emit(out, Metre));
                let pascal = hints.pascal.unwrap_or_else(|| self.emit(out, Pascal));
                Self::derived_elements(
                    out,
                    unit,
                    None,
                    &[(mass, 1), (second, -1), (metre, -1), (pascal, -1)],
                )
            }
            WattPerSquareMetre => {
                let watt = self.emit(out, Watt);
                let metre = self.emit(out, Metre);
                Self::derived_elements(out, unit, None, &[(watt, 1), (metre, -2)])
            }
            KilogramPerSecond => {
                let kilogram = self.emit(out, Kilogram);
                let second = self.emit(out, Second);
                Self::derived_elements(out, unit, None, &[(kilogram, 1), (second, -1)])
            }
            NewtonMetre => {
                let newton = self.emit(out, Newton);
                let metre = self.emit(out, Metre);
                Self::derived_elements(out, unit, None, &[(newton, 1), (metre, 1)])
            }
            PascalForSoundPressure => {
                // IfcDerivedUnit.WR1 excludes one element at exponent +1.
                let newton = self.emit(out, Newton);
                let metre = self.emit(out, Metre);
                Self::derived_elements(out, unit, None, &[(newton, 1), (metre, -2)])
            }
            MetrePerSecond => {
                let metre = self.emit(out, Metre);
                let second = self.emit(out, Second);
                Self::derived_elements(out, unit, None, &[(metre, 1), (second, -1)])
            }
            RevolutionsPerSecond | RevolutionsPerMinute => {
                let time = self.emit(
                    out,
                    if unit == RevolutionsPerMinute {
                        Minute
                    } else {
                        Second
                    },
                );
                Self::derived_elements(out, unit, None, &[(time, -1)])
            }
            FlowCubicMetrePerSecond | LitrePerSecond | LitrePerMinute | CubicMetrePerHour => {
                let length = self.emit(
                    out,
                    if matches!(unit, LitrePerSecond | LitrePerMinute) {
                        FlowDecimetre
                    } else {
                        Metre
                    },
                );
                let time = self.emit(
                    out,
                    match unit {
                        LitrePerMinute => Minute,
                        CubicMetrePerHour => Hour,
                        _ => Second,
                    },
                );
                Self::derived_elements(out, unit, None, &[(length, 3), (time, -1)])
            }
            CubicMetrePerSecond => {
                // Reuse only the exact SI factors for this derived role.
                // Keep both hints out of the ordinary volume and time caches.
                let volume = self
                    .isothermal_volume
                    .unwrap_or_else(|| self.emit(out, CubicMetre));
                let second = self
                    .vapor_permeability_factors
                    .second
                    .unwrap_or_else(|| self.emit(out, Second));
                Self::derived_elements(out, unit, None, &[(volume, 1), (second, -1)])
            }
            _ => {
                let name = match unit.dimension() {
                    Dimension::Length => "METRE",
                    Dimension::Area => "SQUARE_METRE",
                    Dimension::Volume => "CUBIC_METRE",
                    Dimension::Mass => "GRAM",
                    Dimension::AmountOfSubstance => "MOLE",
                    Dimension::Time => "SECOND",
                    Dimension::PlaneAngle => "RADIAN",
                    Dimension::Pressure => "PASCAL",
                    Dimension::Force => "NEWTON",
                    Dimension::ElectricVoltage => "VOLT",
                    Dimension::ElectricCurrent => "AMPERE",
                    Dimension::ElectricResistance => "OHM",
                    Dimension::Frequency => "HERTZ",
                    Dimension::Energy => "JOULE",
                    Dimension::Power => "WATT",
                    Dimension::Illuminance => "LUX",
                    Dimension::Temperature if unit == Celsius => "DEGREE_CELSIUS",
                    Dimension::Temperature => "KELVIN",
                    _ => unreachable!("derived units handled separately"),
                };
                let prefix = match unit {
                    FlowDecimetre => ".DECI.",
                    Micrometre => ".MICRO.",
                    Millimetre | SquareMillimetre | CubicMillimetre => ".MILLI.",
                    Centimetre | SquareCentimetre | CubicCentimetre => ".CENTI.",
                    Kilometre | Kilogram | Kilonewton | Kilopascal | Kilojoule | Kilowatt
                    | Kilolux => ".KILO.",
                    Tonne | Megapascal => ".MEGA.",
                    _ => "$",
                };
                out.entity(
                    "IFCSIUNIT",
                    format_args!("*,.{}.,{prefix},.{name}.", unit.unit_name()),
                )
            }
        };
        self.ids.insert(unit, id);
        id
    }

    fn conversion(&mut self, out: &mut Writer, unit: PropertyUnit) -> Id {
        use PropertyUnit::*;
        let (source, factor, label, measure, l, m, t) = match unit {
            Foot => (Metre, 0.3048, "foot", "IFCLENGTHMEASURE", 1, 0, 0),
            Inch => (Metre, 0.0254, "inch", "IFCLENGTHMEASURE", 1, 0, 0),
            SquareFoot => (
                SquareMetre,
                0.3048_f64.powi(2),
                "square foot",
                "IFCAREAMEASURE",
                2,
                0,
                0,
            ),
            SquareInch => (
                SquareMetre,
                0.0254_f64.powi(2),
                "square inch",
                "IFCAREAMEASURE",
                2,
                0,
                0,
            ),
            CubicFoot => (
                CubicMetre,
                0.3048_f64.powi(3),
                "cubic foot",
                "IFCVOLUMEMEASURE",
                3,
                0,
                0,
            ),
            CubicInch => (
                CubicMetre,
                0.0254_f64.powi(3),
                "cubic inch",
                "IFCVOLUMEMEASURE",
                3,
                0,
                0,
            ),
            Pound => (Kilogram, 0.453_592_37, "pound", "IFCMASSMEASURE", 0, 1, 0),
            Minute => (Second, 60.0, "minute", "IFCTIMEMEASURE", 0, 0, 1),
            Hour => (Second, 3600.0, "hour", "IFCTIMEMEASURE", 0, 0, 1),
            Day => (Second, 86_400.0, "day", "IFCTIMEMEASURE", 0, 0, 1),
            Degree => (
                Radian,
                std::f64::consts::PI / 180.0,
                "degree",
                "IFCPLANEANGLEMEASURE",
                0,
                0,
                0,
            ),
            KilowattHour => (
                Joule,
                3_600_000.0,
                "kilowatt hour",
                "IFCENERGYMEASURE",
                2,
                1,
                -2,
            ),
            _ => unreachable!("only conversion-based units use this function"),
        };
        let base = self.emit(out, source);
        let dim = out.entity(
            "IFCDIMENSIONALEXPONENTS",
            format_args!("{l},{m},{t},0,0,0,0"),
        );
        let conversion = out.entity(
            "IFCMEASUREWITHUNIT",
            format_args!("{measure}({}),{base}", Real(factor)),
        );
        out.entity(
            "IFCCONVERSIONBASEDUNIT",
            format_args!(
                "{dim},.{}.,{},{conversion}",
                unit.unit_name(),
                Quoted(label)
            ),
        )
    }

    fn derived(&mut self, out: &mut Writer, unit: PropertyUnit) -> Id {
        let w = self.emit(out, PropertyUnit::Watt);
        let m = self.emit(out, PropertyUnit::Metre);
        let k = self.emit(out, PropertyUnit::Kelvin);
        let (power, user_type) = match unit {
            PropertyUnit::WattPerSquareMetreKelvin => (-2, None),
            PropertyUnit::WattPerMetreKelvin => (-1, Some("Thermal conductivity")),
            _ => unreachable!("only thermal units use this function"),
        };
        Self::derived_elements(out, unit, user_type, &[(w, 1), (m, power), (k, -1)])
    }

    fn derived_elements(
        out: &mut Writer,
        unit: PropertyUnit,
        user_type: Option<&str>,
        factors: &[(Id, i32)],
    ) -> Id {
        let elements = factors
            .iter()
            .map(|(id, exponent)| {
                out.entity("IFCDERIVEDUNITELEMENT", format_args!("{id},{exponent}"))
            })
            .collect::<Vec<_>>();
        out.entity(
            "IFCDERIVEDUNIT",
            format_args!(
                "{},.{}.,{},$",
                list(&elements),
                unit.unit_name(),
                optional_text(user_type)
            ),
        )
    }
}

fn one_value(value: Option<&PropertyValue>) -> String {
    value
        .map(PropertyValue::encode)
        .unwrap_or_else(|| "$".into())
}

fn value_list(values: Option<&[PropertyValue]>) -> String {
    values.map_or_else(
        || "$".into(),
        |values| {
            format!(
                "({})",
                values
                    .iter()
                    .map(PropertyValue::encode)
                    .collect::<Vec<_>>()
                    .join(",")
            )
        },
    )
}

/// Single-value writer for the material lane. It adds no enum cache and emits
/// no material, set, or association records.
#[derive(Default)]
pub(crate) struct MaterialPropertyWriter {
    units: UnitWriter,
}

impl MaterialPropertyWriter {
    /// Reuse an existing unit with the same IFC semantics.
    pub(crate) fn reuse_unit(&mut self, unit: PropertyUnit, id: Id) {
        self.units.ids.entry(unit).or_insert(id);
    }

    /// Alias exact SI base records only when emitting the moisture-capacity unit.
    /// Keep the older aliases for ordinary volume and mass properties unchanged.
    pub(crate) fn set_isothermal_factor_aliases(
        &mut self,
        volume: Option<Id>,
        kilogram: Option<Id>,
    ) {
        self.units.isothermal_volume = volume;
        self.units.isothermal_kilogram = kilogram;
    }

    /// Alias only unprefixed SI metre, kilogram and unprefixed SI pascal.
    /// These hints do not change the cache for older property unit roles.
    pub(crate) fn set_vapor_permeability_factor_aliases(
        &mut self,
        metre: Option<Id>,
        kilogram: Option<Id>,
        pascal: Option<Id>,
    ) {
        self.units.vapor_permeability_factors = VaporPermeabilityFactors {
            metre,
            kilogram,
            pascal,
            second: None,
        };
    }

    pub(crate) fn material_measure_unit_reuse(&self) -> MaterialMeasureUnitReuse {
        let hints = self.units.vapor_permeability_factors;
        let cached = |unit| self.units.ids.get(&unit).copied();
        MaterialMeasureUnitReuse {
            isothermal_volume: self.units.isothermal_volume,
            isothermal_kilogram: self.units.isothermal_kilogram,
            isothermal_unit: cached(PropertyUnit::CubicMetrePerKilogram),
            vapor_permeability_factors: VaporPermeabilityFactors {
                metre: hints.metre.or_else(|| cached(PropertyUnit::Metre)),
                kilogram: hints
                    .kilogram
                    .or(self.units.isothermal_kilogram)
                    .or_else(|| cached(PropertyUnit::Kilogram)),
                pascal: hints.pascal.or_else(|| cached(PropertyUnit::Pascal)),
                second: hints.second.or_else(|| cached(PropertyUnit::Second)),
            },
            vapor_permeability_unit: cached(PropertyUnit::KilogramPerSecondMetrePascal),
            moisture_diffusivity_unit: cached(PropertyUnit::CubicMetrePerSecond),
            molecular_weight_g_per_mol_unit: cached(PropertyUnit::GramPerMole),
            molecular_weight_kg_per_mol_unit: cached(PropertyUnit::KilogramPerMole),
            molecular_weight_mole: cached(PropertyUnit::Mole),
        }
    }

    pub(crate) fn emit_set_members(
        &mut self,
        out: &mut Writer,
        set: &MaterialPropertySetData,
        path: &str,
    ) -> Result<Vec<Id>, ExportError> {
        set.validate(path).map_err(ExportError::Manifest)?;
        Ok(set
            .properties
            .iter()
            .map(|property| {
                self.units.emit_single(
                    out,
                    &property.name,
                    property.specification.as_deref(),
                    property.value.as_ref(),
                    property.unit,
                )
            })
            .collect())
    }
}

#[derive(Default)]
struct PropertyWriter<'a> {
    units: UnitWriter,
    enums: BTreeMap<&'a str, Id>,
    material_ids: BTreeMap<&'a str, Id>,
}

fn emit_reference(
    out: &mut Writer,
    name: &str,
    specification: Option<&str>,
    usage_name: Option<&str>,
    target: Option<Id>,
) -> Id {
    out.entity(
        "IFCPROPERTYREFERENCEVALUE",
        format_args!(
            "{},{},{},{}",
            Quoted(name),
            optional_text(specification),
            optional_text(usage_name),
            optional_id(target),
        ),
    )
}

impl<'a> PropertyWriter<'a> {
    fn unit(
        &mut self,
        out: &mut Writer,
        unit: Option<PropertyUnit>,
        first_value: Option<&PropertyValue>,
    ) -> String {
        optional_id(unit.map(|unit| self.units.emit(out, unit.for_value(first_value))))
    }

    fn emit_list(
        &mut self,
        out: &mut Writer,
        items: &'a [PropertyData],
        path: &str,
        records: &PreparedRecords<'_, '_>,
    ) -> Result<Vec<Id>, ExportError> {
        items
            .iter()
            .enumerate()
            .map(|(index, item)| self.emit(out, item, &format!("{path}[{index}]"), records))
            .collect()
    }

    fn emit(
        &mut self,
        out: &mut Writer,
        item: &'a PropertyData,
        path: &str,
        records: &PreparedRecords<'_, '_>,
    ) -> Result<Id, ExportError> {
        Ok(match item {
            PropertyData::Single {
                name,
                specification,
                value,
                unit,
            } => self
                .units
                .emit_single(out, name, specification.as_deref(), value.as_ref(), *unit),
            PropertyData::List {
                name,
                specification,
                values,
                unit,
            } => {
                let unit = self.unit(out, *unit, values.as_ref().and_then(|v| v.first()));
                out.entity(
                    "IFCPROPERTYLISTVALUE",
                    format_args!(
                        "{},{},{},{unit}",
                        Quoted(name),
                        optional_text(specification.as_deref()),
                        value_list(values.as_deref()),
                    ),
                )
            }
            PropertyData::Bounded {
                name,
                specification,
                upper,
                lower,
                set_point,
                unit,
            } => {
                let first_value = upper.as_ref().or(lower.as_ref()).or(set_point.as_ref());
                let unit = self.unit(out, *unit, first_value);
                out.entity(
                    "IFCPROPERTYBOUNDEDVALUE",
                    format_args!(
                        "{},{},{},{},{unit},{}",
                        Quoted(name),
                        optional_text(specification.as_deref()),
                        one_value(upper.as_ref()),
                        one_value(lower.as_ref()),
                        one_value(set_point.as_ref()),
                    ),
                )
            }
            PropertyData::Table {
                name,
                specification,
                defining_values,
                defined_values,
                expression,
                defining_unit,
                defined_unit,
                curve_interpolation,
            } => {
                let defining_unit = self.unit(
                    out,
                    *defining_unit,
                    defining_values.as_ref().and_then(|v| v.first()),
                );
                let defined_unit = self.unit(
                    out,
                    *defined_unit,
                    defined_values.as_ref().and_then(|v| v.first()),
                );
                let interpolation = curve_interpolation.map_or("$", CurveInterpolation::token);
                out.entity(
                    "IFCPROPERTYTABLEVALUE",
                    format_args!(
                        "{},{},{},{},{},{defining_unit},{defined_unit},{interpolation}",
                        Quoted(name),
                        optional_text(specification.as_deref()),
                        value_list(defining_values.as_deref()),
                        value_list(defined_values.as_deref()),
                        optional_text(expression.as_deref()),
                    ),
                )
            }
            PropertyData::Reference {
                name,
                specification,
                usage_name,
                property_reference,
            } => {
                let target = property_reference
                    .as_ref()
                    .map(|target| {
                        records.object_reference(
                            &target.ref_key,
                            &format!("{path}.property_reference"),
                        )
                    })
                    .transpose()?;
                emit_reference(out, name, specification.as_deref(), usage_name.as_deref(), target)
            }
            PropertyData::MaterialReference {
                name,
                specification,
                usage_name,
                material_key,
            } => {
                let target = self.material_ids.get(material_key.as_str()).copied().ok_or_else(|| {
                    ExportError::Manifest(format!(
                        "{path}.material_key: unknown authored material '{material_key}'"
                    ))
                })?;
                emit_reference(out, name, specification.as_deref(), usage_name.as_deref(), Some(target))
            }
            PropertyData::Enumerated {
                name,
                specification,
                values,
                enumeration,
            } => {
                let id = if let Some(&id) = self.enums.get(enumeration.name.as_str()) {
                    id
                } else {
                    let unit = self.unit(out, enumeration.unit, enumeration.values.first());
                    let id = out.entity(
                        "IFCPROPERTYENUMERATION",
                        format_args!(
                            "{},{},{unit}",
                            Quoted(&enumeration.name),
                            value_list(Some(&enumeration.values)),
                        ),
                    );
                    self.enums.insert(&enumeration.name, id);
                    id
                };
                out.entity(
                    "IFCPROPERTYENUMERATEDVALUE",
                    format_args!(
                        "{},{},{},{id}",
                        Quoted(name),
                        optional_text(specification.as_deref()),
                        value_list(values.as_deref()),
                    ),
                )
            }
            PropertyData::Complex {
                name,
                specification,
                usage_name,
                properties,
            } => {
                let children =
                    self.emit_list(out, properties, &format!("{path}.properties"), records)?;
                out.entity(
                    "IFCCOMPLEXPROPERTY",
                    format_args!(
                        "{},{},{},{}",
                        Quoted(name),
                        optional_text(specification.as_deref()),
                        Quoted(usage_name),
                        list(&children),
                    ),
                )
            }
        })
    }
}

pub(crate) type TypePropertySets<'a> = BTreeMap<&'a str, Vec<(&'a str, Id)>>;

pub(crate) fn write<'a>(
    out: &mut Writer,
    ids: &mut Ids,
    sets: &'a [PropertySetData],
    by_id: &BTreeMap<&str, Id>,
    classes: &BTreeMap<&str, &str>,
    prepared_records: &PreparedRecords<'_, '_>,
    materials: crate::whole_materials::WrittenMaterials<'a>,
) -> Result<TypePropertySets<'a>, ExportError> {
    let mut typed = BTreeMap::<_, Vec<_>>::new();
    let mut writer = PropertyWriter {
        material_ids: materials.ids,
        ..PropertyWriter::default()
    };
    writer
        .units
        .apply_material_measure_reuse(materials.unit_reuse);
    for (index, set) in sets.iter().enumerate() {
        let entities = writer.emit_list(
            out,
            &set.properties,
            &format!("property_sets[{index}].properties"),
            prepared_records,
        )?;
        let key = set
            .id
            .as_deref()
            .map_or_else(|| ids.allocate(), str::to_owned);
        let id = out.entity(
            "IFCPROPERTYSET",
            format_args!(
                "{},$,{},{},{}",
                Quoted(&key),
                Quoted(&set.name),
                optional_text(set.description.as_deref()),
                list(&entities),
            ),
        );
        let mut occurrences = Vec::new();
        for object in &set.object_ids {
            let Some(&entity) = by_id.get(object.as_str()) else {
                return Err(ExportError::Manifest(format!(
                    "property set '{}': target '{object}' has no emitted IFC record",
                    set.name
                )));
            };
            if classes
                .get(object.as_str())
                .is_some_and(|class| class.to_ascii_uppercase().ends_with("TYPE"))
            {
                typed
                    .entry(object.as_str())
                    .or_default()
                    .push((set.name.as_str(), id));
            } else {
                occurrences.push(entity);
            }
        }
        if !occurrences.is_empty() {
            let key = set
                .relationship_id
                .as_deref()
                .map_or_else(|| ids.allocate(), str::to_owned);
            out.entity(
                "IFCRELDEFINESBYPROPERTIES",
                format_args!("{},$,$,$,{},{}", Quoted(&key), list(&occurrences), id),
            );
        }
    }
    Ok(typed)
}

#[cfg(test)]
mod material_property_tests {
    use super::*;
    use serde_json::{json, Value};

    const SET_PATH: &str = "materials[2].property_sets[1]";

    fn set(name: Option<&str>, properties: Vec<Value>) -> MaterialPropertySetData {
        serde_json::from_value(json!({"name":name,"properties":properties}))
            .expect("decode one material property set with typed single values")
    }

    #[test]
    fn moisture_diffusivity_preserves_exact_nominal_slots_and_one_named_unit() {
        let standard = |member| set(Some("Pset_MaterialHygroscopic"), vec![member]);
        let mut out = Writer::new();
        let mut writer = MaterialPropertyWriter::default();
        let volume = out.entity("IFCSIUNIT", "*,.VOLUMEUNIT.,$,.CUBIC_METRE.");
        writer.set_isothermal_factor_aliases(Some(volume), None);
        for authored in [
            json!({"kind":"single","name":"MoistureDiffusivity","value":{"type":"moisture_diffusivity","value":-0.125},"unit":"m3/s"}),
            json!({"kind":"single","name":"MoistureDiffusivity","value":{"type":"moisture_diffusivity","value":0},"unit":"m³/s"}),
            json!({"kind":"single","name":"MoistureDiffusivity","value":null,"unit":"m^3/s"}),
            json!({"kind":"single","name":"MoistureDiffusivity","value":{"type":"moisture_diffusivity","value":u64::MAX},"unit":null}),
            json!({"kind":"single","name":"MoistureDiffusivity"}),
        ] {
            writer
                .emit_set_members(&mut out, &standard(authored), SET_PATH)
                .expect("emit authored moisture diffusivity");
        }
        let second = writer.units.ids[&PropertyUnit::Second];
        let unit = writer.units.ids[&PropertyUnit::CubicMetrePerSecond];
        let p21 = out.finish();
        let factor = |id, exponent| {
            let args = format!("=IFCDERIVEDUNITELEMENT({id},{exponent});");
            p21.lines()
                .find_map(|line| line.strip_suffix(&args))
                .expect("exact factor reference and exponent")
        };
        let volume_factor = factor(volume, 1);
        let time_factor = factor(second, -1);
        for expected in [
            format!("{unit}=IFCDERIVEDUNIT(({volume_factor},{time_factor}),.MOISTUREDIFFUSIVITYUNIT.,$,$);"),
            format!("=IFCPROPERTYSINGLEVALUE('MoistureDiffusivity',$,IFCMOISTUREDIFFUSIVITYMEASURE(-0.125),{unit});"),
            format!("=IFCPROPERTYSINGLEVALUE('MoistureDiffusivity',$,IFCMOISTUREDIFFUSIVITYMEASURE(0.0),{unit});"),
            format!("=IFCPROPERTYSINGLEVALUE('MoistureDiffusivity',$,$,{unit});"),
            "=IFCPROPERTYSINGLEVALUE('MoistureDiffusivity',$,IFCMOISTUREDIFFUSIVITYMEASURE(18446744073709551615.0),$);".into(),
            "=IFCPROPERTYSINGLEVALUE('MoistureDiffusivity',$,$,$);".into(),
        ] {
            assert!(p21.contains(&expected), "{expected}\n{p21}");
        }
        assert!(p21.contains(&format!("{second}=IFCSIUNIT(*,.TIMEUNIT.,$,.SECOND.);")));
        assert_eq!(p21.matches("=IFCSIUNIT(").count(), 2);
        assert_eq!(p21.matches("=IFCDERIVEDUNIT(").count(), 1);
        assert!(!p21.contains("=IFCUNITASSIGNMENT("));
    }

    #[test]
    fn moisture_diffusivity_rejects_mismatched_canonical_nominals_and_units() {
        for (bad, expected) in [
            (
                json!({"kind":"single","name":"MoistureDiffusivity","value":{"type":"real","value":9.75}}),
                ".value: Pset_MaterialHygroscopic.MoistureDiffusivity requires IfcMoistureDiffusivityMeasure",
            ),
            (
                json!({"kind":"single","name":"MoistureDiffusivity","value":{"type":"volume","value":1},"unit":"m3/s"}),
                ".value: Pset_MaterialHygroscopic.MoistureDiffusivity requires IfcMoistureDiffusivityMeasure",
            ),
            (
                json!({"kind":"single","name":"MoistureDiffusivity","value":{"type":"moisture_diffusivity","value":0},"unit":"m3"}),
                ".unit: explicit unit does not match IfcMoistureDiffusivityMeasure",
            ),
            (
                json!({"kind":"single","name":"MoistureDiffusivity","value":null,"unit":"kg/(s*m*Pa)"}),
                ".unit: explicit unit does not match IfcMoistureDiffusivityMeasure",
            ),
        ] {
            let mut out = Writer::new();
            let Err(error) = MaterialPropertyWriter::default().emit_set_members(
                &mut out,
                &set(Some("Pset_MaterialHygroscopic"), vec![bad]),
                SET_PATH,
            ) else {
                panic!("reject mismatched value or unit");
            };
            let error = error.to_string();
            assert!(error.contains(&format!("{SET_PATH}.properties[0] 'MoistureDiffusivity'")));
            assert!(error.contains(expected), "{error}");
            let p21 = out.finish();
            assert!(!p21.contains("=IFCSIUNIT(") && !p21.contains("=IFCPROPERTYSINGLEVALUE("));
        }
        for unsupported in ["m2/s", "m²/s", "mm3/s", "m3/min", "m3 / s"] {
            assert!(serde_json::from_value::<PropertyUnit>(json!(unsupported)).is_err());
        }
        let standalone = set(
            Some("Pset_MaterialHygroscopic"),
            vec![
                json!({"kind":"single","name":"MoistureDiffusivity","value":{"type":"moisture_diffusivity","value":-1}}),
            ],
        );
        let mut out = Writer::new();
        MaterialPropertyWriter::default()
            .emit_set_members(&mut out, &standalone, SET_PATH)
            .expect("write without deriving a unit");
        let p21 = out.finish();
        assert!(p21.contains(
            "=IFCPROPERTYSINGLEVALUE('MoistureDiffusivity',$,IFCMOISTUREDIFFUSIVITYMEASURE(-1.0),$);"
        ));
        assert!(!p21.contains("=IFCSIUNIT(") && !p21.contains("=IFCDERIVEDUNIT("));
    }

    #[test]
    fn moisture_diffusivity_shares_exact_factors_and_derived_id_across_typed_writers() {
        use PropertyUnit::*;
        let mut out = Writer::new();
        let mut materials = MaterialPropertyWriter::default();
        let volume = out.entity("IFCSIUNIT", "*,.VOLUMEUNIT.,$,.CUBIC_METRE.");
        materials.set_isothermal_factor_aliases(Some(volume), None);
        materials.units.emit(&mut out, PascalSecond);
        let second = materials.units.ids[&Second];
        let capacity = materials.units.emit(&mut out, CubicMetrePerKilogram);
        let permeability = materials.units.emit(&mut out, KilogramPerSecondMetrePascal);

        let mut typed = UnitWriter::default();
        typed.apply_material_measure_reuse(materials.material_measure_unit_reuse());
        assert_eq!(
            typed.emit(&mut out, CubicMetrePerKilogram).to_string(),
            capacity.to_string()
        );
        assert_eq!(
            typed
                .emit(&mut out, KilogramPerSecondMetrePascal)
                .to_string(),
            permeability.to_string()
        );
        let typed_diffusivity = typed.emit(&mut out, CubicMetrePerSecond);
        assert!(!typed.ids.contains_key(&CubicMetre) && !typed.ids.contains_key(&Second));
        let p21 = out.finish();
        let factor_of = |id, exponent| {
            let args = format!("=IFCDERIVEDUNITELEMENT({id},{exponent});");
            p21.lines()
                .filter_map(|line| line.strip_suffix(&args))
                .next_back()
                .expect("existing compatible factor reference and exponent")
        };
        let volume_factor = factor_of(volume, 1);
        let second_factor = factor_of(second, -1);
        assert!(p21.contains(&format!(
            "{typed_diffusivity}=IFCDERIVEDUNIT(({volume_factor},{second_factor}),.MOISTUREDIFFUSIVITYUNIT.,$,$);"
        )));
        assert_eq!(
            p21.matches("=IFCSIUNIT(*,.VOLUMEUNIT.,$,.CUBIC_METRE.);")
                .count(),
            1
        );
        assert_eq!(
            p21.matches("=IFCSIUNIT(*,.TIMEUNIT.,$,.SECOND.);").count(),
            1
        );

        let mut out = Writer::new();
        let mut materials = MaterialPropertyWriter::default();
        let native_diffusivity = materials.units.emit(&mut out, CubicMetrePerSecond);
        let mut typed = UnitWriter::default();
        typed.apply_material_measure_reuse(materials.material_measure_unit_reuse());
        assert_eq!(
            typed.emit(&mut out, CubicMetrePerSecond).to_string(),
            native_diffusivity.to_string()
        );
        assert!(!typed.ids.contains_key(&CubicMetre) && !typed.ids.contains_key(&Second));
        let p21 = out.finish();
        assert_eq!(p21.matches("=IFCSIUNIT(").count(), 2);
        assert_eq!(p21.matches("=IFCDERIVEDUNIT(").count(), 1);
    }

    #[test]
    fn vapor_permeability_keeps_exact_values_roles_and_independent_slots() {
        let standard = |member| set(Some("Pset_MaterialHygroscopic"), vec![member]);
        let negative = standard(
            json!({"kind":"single","name":"VaporPermeability","value":{"type":"vapor_permeability","value":-0.125},"unit":"kg/(s*m*Pa)"}),
        );
        let zero = standard(
            json!({"kind":"single","name":"VaporPermeability","value":{"type":"vapor_permeability","value":0},"unit":"kg/(s·m·Pa)"}),
        );
        let unit_only = standard(
            json!({"kind":"single","name":"VaporPermeability","value":null,"unit":"kg/(s*m*Pa)"}),
        );
        let value_only = standard(
            json!({"kind":"single","name":"VaporPermeability","value":{"type":"vapor_permeability","value":9_007_199_254_740_993_i64},"unit":null}),
        );
        let empty = standard(json!({"kind":"single","name":"VaporPermeability"}));
        let mut out = Writer::new();
        let mut writer = MaterialPropertyWriter::default();
        let metre = out.entity("IFCSIUNIT", "*,.LENGTHUNIT.,$,.METRE.");
        let kilogram = out.entity("IFCSIUNIT", "*,.MASSUNIT.,.KILO.,.GRAM.");
        let pascal = out.entity("IFCSIUNIT", "*,.PRESSUREUNIT.,$,.PASCAL.");
        writer.set_vapor_permeability_factor_aliases(Some(metre), Some(kilogram), Some(pascal));
        for material in [&negative, &zero, &unit_only, &value_only, &empty] {
            writer
                .emit_set_members(&mut out, material, SET_PATH)
                .expect("emit authored vapor permeability");
        }
        let second = writer.units.ids[&PropertyUnit::Second];
        let derived = writer.units.ids[&PropertyUnit::KilogramPerSecondMetrePascal];
        let p21 = out.finish();
        let factor = |id, exponent| {
            let args = format!("=IFCDERIVEDUNITELEMENT({id},{exponent});");
            p21.lines()
                .find_map(|line| line.strip_suffix(&args))
                .expect("exact factor reference and exponent")
        };
        let mass_factor = factor(kilogram, 1);
        let time_factor = factor(second, -1);
        let length_factor = factor(metre, -1);
        let pressure_factor = factor(pascal, -1);
        for expected in [
            format!("{derived}=IFCDERIVEDUNIT(({mass_factor},{time_factor},{length_factor},{pressure_factor}),.VAPORPERMEABILITYUNIT.,$,$);"),
            format!("=IFCPROPERTYSINGLEVALUE('VaporPermeability',$,IFCVAPORPERMEABILITYMEASURE(-0.125),{derived});"),
            format!("=IFCPROPERTYSINGLEVALUE('VaporPermeability',$,IFCVAPORPERMEABILITYMEASURE(0.0),{derived});"),
            format!("=IFCPROPERTYSINGLEVALUE('VaporPermeability',$,$,{derived});"),
            "=IFCPROPERTYSINGLEVALUE('VaporPermeability',$,IFCVAPORPERMEABILITYMEASURE(9007199254740993.0),$);".into(),
            "=IFCPROPERTYSINGLEVALUE('VaporPermeability',$,$,$);".into(),
        ] {
            assert!(p21.contains(&expected), "{expected}\n{p21}");
        }
        assert!(p21.contains(&format!("{second}=IFCSIUNIT(*,.TIMEUNIT.,$,.SECOND.);")));
        assert_eq!(p21.matches("=IFCSIUNIT(").count(), 4);
        assert_eq!(p21.matches("=IFCDERIVEDUNIT(").count(), 1);
        assert!(!p21.contains("=IFCUNITASSIGNMENT("));
    }

    #[test]
    fn vapor_permeability_validates_named_slots_without_defaulting_a_unit() {
        for (bad, expected) in [
            (
                json!({"kind":"single","name":"VaporPermeability","value":{"type":"real","value":0.0625}}),
                ".value: Pset_MaterialHygroscopic.VaporPermeability requires IfcVaporPermeabilityMeasure",
            ),
            (
                json!({"kind":"single","name":"VaporPermeability","value":{"type":"time","value":1}}),
                ".value: Pset_MaterialHygroscopic.VaporPermeability requires IfcVaporPermeabilityMeasure",
            ),
            (
                json!({"kind":"single","name":"VaporPermeability","value":{"type":"vapor_permeability","value":0},"unit":"s"}),
                ".unit: explicit unit does not match IfcVaporPermeabilityMeasure",
            ),
            (
                json!({"kind":"single","name":"VaporPermeability","value":null,"unit":"m3/kg"}),
                ".unit: explicit unit does not match IfcVaporPermeabilityMeasure",
            ),
        ] {
            let mut out = Writer::new();
            let Err(error) = MaterialPropertyWriter::default().emit_set_members(
                &mut out,
                &set(Some("Pset_MaterialHygroscopic"), vec![bad]),
                SET_PATH,
            ) else {
                panic!("reject mismatched value or unit");
            };
            let error = error.to_string();
            assert!(error.contains(&format!("{SET_PATH}.properties[0] 'VaporPermeability'")));
            assert!(error.contains(expected), "{error}");
            let p21 = out.finish();
            assert!(!p21.contains("=IFCSIUNIT(") && !p21.contains("=IFCPROPERTYSINGLEVALUE("));
        }
        for unsupported in ["kg/(s*m2*Pa)", "kg/(s*m*kPa)", "kg/(m*s*Pa)"] {
            assert!(serde_json::from_value::<PropertyUnit>(json!(unsupported)).is_err());
        }
        let standalone = set(
            Some("Pset_MaterialHygroscopic"),
            vec![
                json!({"kind":"single","name":"VaporPermeability","value":{"type":"vapor_permeability","value":-1}}),
            ],
        );
        let mut out = Writer::new();
        MaterialPropertyWriter::default()
            .emit_set_members(&mut out, &standalone, SET_PATH)
            .expect("write without deriving a unit");
        let p21 = out.finish();
        assert!(p21.contains(
            "=IFCPROPERTYSINGLEVALUE('VaporPermeability',$,IFCVAPORPERMEABILITYMEASURE(-1.0),$);"
        ));
        assert!(!p21.contains("=IFCSIUNIT(") && !p21.contains("=IFCDERIVEDUNIT("));
    }

    #[test]
    fn vapor_permeability_reuses_material_factors_and_units_in_typed_properties() {
        use PropertyUnit::*;
        let mut out = Writer::new();
        let mut materials = MaterialPropertyWriter::default();
        let metre = out.entity("IFCSIUNIT", "*,.LENGTHUNIT.,$,.METRE.");
        let kg = out.entity("IFCSIUNIT", "*,.MASSUNIT.,.KILO.,.GRAM.");
        let volume = out.entity("IFCSIUNIT", "*,.VOLUMEUNIT.,$,.CUBIC_METRE.");
        materials.set_isothermal_factor_aliases(Some(volume), Some(kg));
        materials.set_vapor_permeability_factor_aliases(Some(metre), None, None);
        // A prior material viscosity provides exact Pascal and Second even
        // when there is no dedicated project pressure or time record.
        materials.units.emit(&mut out, PascalSecond);
        let second = materials.units.ids[&Second];
        let pascal = materials.units.ids[&Pascal];
        let capacity = materials.units.emit(&mut out, CubicMetrePerKilogram);
        let mut generic_only = UnitWriter::default();
        generic_only.apply_material_measure_reuse(materials.material_measure_unit_reuse());
        assert_eq!(
            generic_only
                .emit(&mut out, CubicMetrePerKilogram)
                .to_string(),
            capacity.to_string()
        );
        let vapor = generic_only.emit(&mut out, KilogramPerSecondMetrePascal);
        let p21 = out.finish();
        for (factor, exponent) in [(kg, 1), (second, -1), (metre, -1), (pascal, -1)] {
            assert!(p21.contains(&format!("=IFCDERIVEDUNITELEMENT({factor},{exponent});")));
        }
        assert!(p21
            .lines()
            .any(|line| line.starts_with(&format!("{vapor}=IFCDERIVEDUNIT("))
                && line.ends_with(".VAPORPERMEABILITYUNIT.,$,$);")));
        // Metre, kilo gram, cubic metre, Pascal and Second; no replacements.
        assert_eq!(p21.matches("=IFCSIUNIT(").count(), 5);
        assert_eq!(p21.matches("=IFCDERIVEDUNIT(").count(), 3);

        let mut out = Writer::new();
        let mut materials = MaterialPropertyWriter::default();
        let material = materials.units.emit(&mut out, KilogramPerSecondMetrePascal);
        let mut typed = UnitWriter::default();
        typed.apply_material_measure_reuse(materials.material_measure_unit_reuse());
        assert_eq!(
            typed
                .emit(&mut out, KilogramPerSecondMetrePascal)
                .to_string(),
            material.to_string()
        );
        // Reusing a new role does not pre-bind old generic factor roles.
        assert!(!typed.ids.contains_key(&Second));
        assert!(!typed.ids.contains_key(&Pascal));
        assert!(!typed.ids.contains_key(&Metre));
        assert!(!typed.ids.contains_key(&Kilogram));
        let p21 = out.finish();
        assert_eq!(p21.matches("=IFCSIUNIT(").count(), 4);
        assert_eq!(p21.matches("=IFCDERIVEDUNIT(").count(), 1);
    }

    #[test]
    fn isothermal_capacity_keeps_authored_numbers_and_reuses_exact_derived_unit() {
        let standard = |member| set(Some("Pset_MaterialHygroscopic"), vec![member]);
        let old = set(
            Some("IndependentUnits"),
            vec![
                json!({"kind":"single","name":"AuthoredVolume","value":{"type":"volume","value":2},"unit":"m3"}),
                json!({"kind":"single","name":"AuthoredMass","value":{"type":"mass","value":4},"unit":"kg"}),
            ],
        );
        let negative = standard(
            json!({"kind":"single","name":"IsothermalMoistureCapacity","value":{"type":"isothermal_moisture_capacity","value":-0.125},"unit":"m3/kg"}),
        );
        let zero = standard(
            json!({"kind":"single","name":"IsothermalMoistureCapacity","value":{"type":"isothermal_moisture_capacity","value":0},"unit":"m³/kg"}),
        );
        let unit_only = standard(
            json!({"kind":"single","name":"IsothermalMoistureCapacity","value":null,"unit":"m^3/kg"}),
        );
        let value_only = standard(
            json!({"kind":"single","name":"IsothermalMoistureCapacity","value":{"type":"isothermal_moisture_capacity","value":9_007_199_254_740_993_i64}}),
        );
        let blank =
            standard(json!({"kind":"single","name":"IsothermalMoistureCapacity","unit":null}));
        let mut out = Writer::new();
        let mut writer = MaterialPropertyWriter::default();
        let original_volume = out.entity("IFCSIUNIT", "*,.VOLUMEUNIT.,$,.CUBIC_METRE.");
        let original_mass = out.entity("IFCSIUNIT", "*,.MASSUNIT.,.KILO.,.GRAM.");
        writer.set_isothermal_factor_aliases(Some(original_volume), Some(original_mass));
        for material in [&negative, &old, &zero, &unit_only, &value_only, &blank] {
            writer
                .emit_set_members(&mut out, material, SET_PATH)
                .expect("encode only the authored moisture capacity slots");
        }
        let unit = writer.units.ids[&PropertyUnit::CubicMetrePerKilogram];
        let old_volume = writer.units.ids[&PropertyUnit::CubicMetre];
        let old_mass = writer.units.ids[&PropertyUnit::Kilogram];
        // The extra aliases are scoped to this derived role only.
        assert_ne!(original_volume.to_string(), old_volume.to_string());
        assert_ne!(original_mass.to_string(), old_mass.to_string());
        let p21 = out.finish();
        let factor = |id, exponent| {
            let args = format!("=IFCDERIVEDUNITELEMENT({id},{exponent});");
            p21.lines()
                .find_map(|line| line.strip_suffix(&args))
                .expect("exact original base reference and exponent")
        };
        let volume_factor = factor(original_volume, 1);
        let mass_factor = factor(original_mass, -1);
        for expected in [
            format!("{unit}=IFCDERIVEDUNIT(({volume_factor},{mass_factor}),.ISOTHERMALMOISTURECAPACITYUNIT.,$,$);"),
            format!("=IFCPROPERTYSINGLEVALUE('AuthoredVolume',$,IFCVOLUMEMEASURE(2.0),{old_volume});"),
            format!("=IFCPROPERTYSINGLEVALUE('AuthoredMass',$,IFCMASSMEASURE(4.0),{old_mass});"),
            format!("=IFCPROPERTYSINGLEVALUE('IsothermalMoistureCapacity',$,IFCISOTHERMALMOISTURECAPACITYMEASURE(-0.125),{unit});"),
            format!("=IFCPROPERTYSINGLEVALUE('IsothermalMoistureCapacity',$,IFCISOTHERMALMOISTURECAPACITYMEASURE(0.0),{unit});"),
            format!("=IFCPROPERTYSINGLEVALUE('IsothermalMoistureCapacity',$,$,{unit});"),
            "=IFCPROPERTYSINGLEVALUE('IsothermalMoistureCapacity',$,IFCISOTHERMALMOISTURECAPACITYMEASURE(9007199254740993.0),$);".into(),
            "=IFCPROPERTYSINGLEVALUE('IsothermalMoistureCapacity',$,$,$);".into(),
        ] {
            assert!(p21.contains(&expected), "{expected}\n{p21}");
        }
        assert_eq!(p21.matches("=IFCDERIVEDUNIT(").count(), 1);
        assert_eq!(p21.matches("=IFCDERIVEDUNITELEMENT(").count(), 2);
        assert!(!p21.contains("=IFCUNITASSIGNMENT("));
    }

    #[test]
    fn isothermal_capacity_checks_its_named_slots_and_leaves_no_default_units() {
        for (bad, expected) in [
            (
                json!({"kind":"single","name":"IsothermalMoistureCapacity","value":{"type":"real","value":3.31},"unit":"m3/kg"}),
                ".value: Pset_MaterialHygroscopic.IsothermalMoistureCapacity requires IfcIsothermalMoistureCapacityMeasure",
            ),
            (
                json!({"kind":"single","name":"IsothermalMoistureCapacity","value":{"type":"positive_ratio","value":3.31}}),
                ".value: Pset_MaterialHygroscopic.IsothermalMoistureCapacity requires IfcIsothermalMoistureCapacityMeasure",
            ),
            (
                json!({"kind":"single","name":"IsothermalMoistureCapacity","value":{"type":"isothermal_moisture_capacity","value":0},"unit":"m3"}),
                ".unit: explicit unit does not match IfcIsothermalMoistureCapacityMeasure",
            ),
            (
                json!({"kind":"single","name":"IsothermalMoistureCapacity","unit":"kg","value":null}),
                ".unit: explicit unit does not match IfcIsothermalMoistureCapacityMeasure",
            ),
        ] {
            let material = set(Some("Pset_MaterialHygroscopic"), vec![bad]);
            let mut out = Writer::new();
            let error = MaterialPropertyWriter::default()
                .emit_set_members(&mut out, &material, SET_PATH)
                .err()
                .expect("reject incorrect exact named property wrapper or unit")
                .to_string();
            assert!(error.contains(SET_PATH), "{error}");
            assert!(error.contains(expected), "{expected}\n{error}");
            assert!(!out.finish().contains("=IFCPROPERTYSINGLEVALUE("));
        }

        let material = set(
            Some("Pset_MaterialHygroscopic"),
            vec![
                json!({"kind":"single","name":"IsothermalMoistureCapacity","value":{"type":"isothermal_moisture_capacity","value":-1},"unit":null}),
                json!({"kind":"single","name":"UpperVaporResistanceFactor","value":{"type":"positive_ratio","value":0.75}}),
            ],
        );
        let mut out = Writer::new();
        MaterialPropertyWriter::default()
            .emit_set_members(&mut out, &material, SET_PATH)
            .expect("preserve absent explicit unit and prior resistance rules");
        let p21 = out.finish();
        assert!(p21.contains("=IFCPROPERTYSINGLEVALUE('IsothermalMoistureCapacity',$,IFCISOTHERMALMOISTURECAPACITYMEASURE(-1.0),$);"));
        assert!(p21.contains("=IFCPROPERTYSINGLEVALUE('UpperVaporResistanceFactor',$,IFCPOSITIVERATIOMEASURE(0.75),$);"));
        assert!(!p21.contains("=IFCSIUNIT(") && !p21.contains("=IFCDERIVEDUNIT("));
    }

    #[test]
    fn isothermal_unit_without_alias_hints_uses_existing_base_cache() {
        let mut out = Writer::new();
        let mut writer = UnitWriter::default();
        let volume = writer.emit(&mut out, PropertyUnit::CubicMetre);
        let kilogram = writer.emit(&mut out, PropertyUnit::Kilogram);
        let unit = writer.emit(&mut out, PropertyUnit::CubicMetrePerKilogram);
        let same_unit = writer.emit(&mut out, PropertyUnit::CubicMetrePerKilogram);
        assert_eq!(unit.to_string(), same_unit.to_string());
        let p21 = out.finish();
        assert!(p21.contains(&format!("=IFCDERIVEDUNITELEMENT({volume},1);")));
        assert!(p21.contains(&format!("=IFCDERIVEDUNITELEMENT({kilogram},-1);")));
        assert!(p21.contains(".ISOTHERMALMOISTURECAPACITYUNIT.,$,$);"));
        assert_eq!(p21.matches("=IFCSIUNIT(").count(), 2);
        assert_eq!(p21.matches("=IFCDERIVEDUNIT(").count(), 1);
    }

    #[test]
    fn vapor_resistance_factors_keep_authored_ranges_order_and_presence() {
        let upper = "UpperVaporResistanceFactor";
        let lower = "LowerVaporResistanceFactor";
        let ratio = |name, value| json!({"kind":"single","name":name,"value":{"type":"positive_ratio","value":value}});
        for (properties, expected) in [
            (
                vec![ratio(upper, 0.75), ratio(lower, 12.5)],
                vec![
                    (upper, "IFCPOSITIVERATIOMEASURE(0.75)"),
                    (lower, "IFCPOSITIVERATIOMEASURE(12.5)"),
                ],
            ),
            (
                vec![
                    json!({"kind":"single","name":lower,"value":{"type":"positive_ratio","value":1},"unit":null}),
                    ratio(upper, 32.0),
                ],
                vec![
                    (lower, "IFCPOSITIVERATIOMEASURE(1.0)"),
                    (upper, "IFCPOSITIVERATIOMEASURE(32.0)"),
                ],
            ),
            (
                vec![ratio(upper, 4.0), ratio(lower, 4.0)],
                vec![
                    (upper, "IFCPOSITIVERATIOMEASURE(4.0)"),
                    (lower, "IFCPOSITIVERATIOMEASURE(4.0)"),
                ],
            ),
            (
                vec![ratio(lower, 12.5)],
                vec![(lower, "IFCPOSITIVERATIOMEASURE(12.5)")],
            ),
            (
                vec![json!({"kind":"single","name":upper,"value":null,"unit":null})],
                vec![(upper, "$")],
            ),
            (
                vec![json!({"kind":"single","name":lower})],
                vec![(lower, "$")],
            ),
        ] {
            let material = set(Some("Pset_MaterialHygroscopic"), properties);
            let mut out = Writer::new();
            let members = MaterialPropertyWriter::default()
                .emit_set_members(&mut out, &material, SET_PATH)
                .expect("emit only the authored, independent humidity-regime factors");
            let p21 = out.finish();
            assert_eq!(members.len(), expected.len());
            assert_eq!(
                p21.matches("=IFCPROPERTYSINGLEVALUE(").count(),
                expected.len()
            );
            for (name, nominal) in expected {
                let expected = format!("=IFCPROPERTYSINGLEVALUE('{name}',$,{nominal},$);");
                assert!(p21.contains(&expected), "{expected}\n{p21}");
            }
            assert!(!p21.contains("=IFCSIUNIT(") && !p21.contains("=IFCUNITASSIGNMENT("));
            assert!(!p21.contains("'VaporPermeability'"));
        }
    }

    #[test]
    fn vapor_resistance_factors_reject_wrong_wrapper_nonpositive_value_and_explicit_unit() {
        for name in ["UpperVaporResistanceFactor", "LowerVaporResistanceFactor"] {
            let wrong_wrappers = ["ratio", "real", "normalised_ratio", "pressure"].map(|kind| {
                (
                    json!({"kind":"single","name":name,"value":{"type":kind,"value":0.75}}),
                    ".value:",
                    "requires IfcPositiveRatioMeasure",
                )
            });
            let wrong_slots = [
                (
                    json!({"kind":"single","name":name,"value":{"type":"positive_ratio","value":0}}),
                    ".value:",
                    "IfcPositiveRatioMeasure.WR1",
                ),
                (
                    json!({"kind":"single","name":name,"value":{"type":"positive_ratio","value":-0.25}}),
                    ".value:",
                    "IfcPositiveRatioMeasure.WR1",
                ),
                (
                    json!({"kind":"single","name":name,"value":{"type":"positive_ratio","value":0.75},"unit":"K"}),
                    ".unit:",
                    "takes no explicit unit",
                ),
                (
                    json!({"kind":"single","name":name,"value":null,"unit":"Pa"}),
                    ".unit:",
                    "takes no explicit unit",
                ),
                (
                    json!({"kind":"single","name":name,"unit":"rad"}),
                    ".unit:",
                    "takes no explicit unit",
                ),
            ];
            for (bad, slot, expected) in wrong_wrappers.into_iter().chain(wrong_slots) {
                let material = set(Some("Pset_MaterialHygroscopic"), vec![bad]);
                let mut out = Writer::new();
                let error = MaterialPropertyWriter::default()
                    .emit_set_members(&mut out, &material, SET_PATH)
                    .err()
                    .expect("reject mismatched type, bound or unit")
                    .to_string();
                assert!(error.contains(&format!("{SET_PATH}.properties[0] '{name}'{slot}")));
                assert!(error.contains(expected), "{error}");
                assert!(!out.finish().contains("=IFCPROPERTYSINGLEVALUE("));
            }
        }
    }

    #[test]
    fn vapor_resistance_validation_leaves_siblings_custom_names_and_other_groups_unchanged() {
        for (group, name) in [
            (None, "UpperVaporResistanceFactor"),
            (Some("CustomHygroscopic"), "LowerVaporResistanceFactor"),
            (
                Some("pset_materialhygroscopic"),
                "UpperVaporResistanceFactor",
            ),
            (
                Some("Pset_MaterialHygroscopic"),
                "lowerVaporResistanceFactor",
            ),
            (Some("OtherHygroscopic"), "IsothermalMoistureCapacity"),
            (
                Some("Pset_MaterialHygroscopic"),
                "isothermalMoistureCapacity",
            ),
            (Some("Pset_MaterialHygroscopic"), "vaporPermeability"),
            (Some("OtherHygroscopic"), "VaporPermeability"),
            (Some("Pset_MaterialHygroscopic"), "moistureDiffusivity"),
            (Some("OtherHygroscopic"), "MoistureDiffusivity"),
        ] {
            assert!(!is_vapor_resistance_factor(group, name));
            let material = set(
                group,
                vec![json!({"kind":"single","name":name,"value":{"type":"real","value":2}})],
            );
            let mut out = Writer::new();
            MaterialPropertyWriter::default()
                .emit_set_members(&mut out, &material, SET_PATH)
                .expect("unchanged generic material input");
            assert!(out.finish().contains(&format!(
                "=IFCPROPERTYSINGLEVALUE('{name}',$,IFCREAL(2.0),$);"
            )));
        }
    }

    #[test]
    fn optical_transmittance_preserves_distinct_numbers_and_unset_slots() {
        let authored = set(
            Some("Pset_MaterialOptical"),
            vec![
                json!({"kind":"single","name":"VisibleTransmittance","value":{"type":"normalised_ratio","value":0.72}}),
                json!({"kind":"single","name":"SolarTransmittance","value":{"type":"normalised_ratio","value":0.31},"unit":null}),
                json!({"kind":"single","name":"ThermalIrTransmittance","value":{"type":"normalised_ratio","value":0}}),
            ],
        );
        let sparse = set(
            Some("Pset_MaterialOptical"),
            vec![
                json!({"kind":"single","name":"VisibleTransmittance","value":{"type":"normalised_ratio","value":1}}),
                json!({"kind":"single","name":"SolarTransmittance","specification":"unmeasured","value":null}),
            ],
        );
        let placeholder = set(
            Some("Pset_MaterialOptical"),
            vec![json!({"kind":"single","name":"ThermalIrTransmittance","unit":null})],
        );
        let mut out = Writer::new();
        let mut writer = MaterialPropertyWriter::default();
        for material in [&authored, &sparse, &placeholder] {
            let actual = writer
                .emit_set_members(&mut out, material, SET_PATH)
                .expect("preserve each source optical member");
            assert_eq!(actual.len(), material.properties.len());
        }
        let p21 = out.finish();
        for expected in [
            "IFCPROPERTYSINGLEVALUE('VisibleTransmittance',$,IFCNORMALISEDRATIOMEASURE(0.72),$);",
            "IFCPROPERTYSINGLEVALUE('SolarTransmittance',$,IFCNORMALISEDRATIOMEASURE(0.31),$);",
            "IFCPROPERTYSINGLEVALUE('ThermalIrTransmittance',$,IFCNORMALISEDRATIOMEASURE(0.0),$);",
            "IFCPROPERTYSINGLEVALUE('VisibleTransmittance',$,IFCNORMALISEDRATIOMEASURE(1.0),$);",
            "IFCPROPERTYSINGLEVALUE('SolarTransmittance','unmeasured',$,$);",
            "IFCPROPERTYSINGLEVALUE('ThermalIrTransmittance',$,$,$);",
        ] {
            assert!(p21.contains(expected), "{expected}\n{p21}");
        }
        assert_eq!(p21.matches("=IFCPROPERTYSINGLEVALUE(").count(), 6);
        assert!(!p21.contains("=IFCSIUNIT(") && !p21.contains("=IFCUNITASSIGNMENT("));
    }

    #[test]
    fn optical_emissivity_keeps_both_source_labels_and_independent_presence() {
        let optical = |members| set(Some("Pset_MaterialOptical"), members);
        for (material, expected) in [
            (
                optical(vec![
                    json!({"kind":"single","name":"ThermalIrEmissivityBack","value":{"type":"normalised_ratio","value":0.16}}),
                    json!({"kind":"single","name":"ThermalIrEmissivityFront","value":{"type":"normalised_ratio","value":0.83},"unit":null}),
                    json!({"kind":"single","name":"ThermalIrTransmittance","value":{"type":"normalised_ratio","value":0.67}}),
                ]),
                vec![
                    "('ThermalIrEmissivityBack',$,IFCNORMALISEDRATIOMEASURE(0.16),$);",
                    "('ThermalIrEmissivityFront',$,IFCNORMALISEDRATIOMEASURE(0.83),$);",
                    "('ThermalIrTransmittance',$,IFCNORMALISEDRATIOMEASURE(0.67),$);",
                ],
            ),
            (
                optical(vec![
                    json!({"kind":"single","name":"ThermalIrEmissivityFront","value":{"type":"normalised_ratio","value":0}}),
                ]),
                vec!["('ThermalIrEmissivityFront',$,IFCNORMALISEDRATIOMEASURE(0.0),$);"],
            ),
            (
                optical(vec![
                    json!({"kind":"single","name":"ThermalIrEmissivityBack","value":{"type":"normalised_ratio","value":1}}),
                ]),
                vec!["('ThermalIrEmissivityBack',$,IFCNORMALISEDRATIOMEASURE(1.0),$);"],
            ),
            (
                optical(vec![
                    json!({"kind":"single","name":"ThermalIrEmissivityFront","value":null}),
                    json!({"kind":"single","name":"ThermalIrEmissivityBack","specification":"Source back label; no measurement","unit":null}),
                ]),
                vec![
                    "('ThermalIrEmissivityFront',$,$,$);",
                    "('ThermalIrEmissivityBack','Source back label; no measurement',$,$);",
                ],
            ),
        ] {
            let mut out = Writer::new();
            let members = MaterialPropertyWriter::default()
                .emit_set_members(&mut out, &material, SET_PATH)
                .expect("encode only explicitly authored material properties");
            let p21 = out.finish();
            assert_eq!(members.len(), expected.len());
            assert_eq!(
                p21.matches("=IFCPROPERTYSINGLEVALUE(").count(),
                expected.len()
            );
            for args in expected {
                assert!(
                    p21.contains(&format!("=IFCPROPERTYSINGLEVALUE{args}")),
                    "{args}\n{p21}"
                );
            }
            assert!(!p21.contains("=IFCSIUNIT(") && !p21.contains("=IFCUNITASSIGNMENT("));
            assert!(!p21.contains("=IFCSURFACESTYLE("));
        }
    }

    #[test]
    fn optical_reflectance_keeps_authored_spectra_sides_and_independent_presence() {
        let optical = |members| set(Some("Pset_MaterialOptical"), members);
        for (material, expected) in [
            (
                optical(vec![
                    json!({"kind":"single","name":"VisibleReflectanceBack","value":{"type":"normalised_ratio","value":0.34}}),
                    json!({"kind":"single","name":"VisibleReflectanceFront","value":{"type":"normalised_ratio","value":0.72}}),
                    json!({"kind":"single","name":"SolarReflectanceBack","value":{"type":"normalised_ratio","value":0.15}}),
                    json!({"kind":"single","name":"SolarReflectanceFront","value":{"type":"normalised_ratio","value":0.56},"unit":null}),
                    json!({"kind":"single","name":"SolarTransmittance","value":{"type":"normalised_ratio","value":0.94}}),
                    json!({"kind":"single","name":"ThermalIrEmissivityFront","value":{"type":"normalised_ratio","value":0.28}}),
                ]),
                vec![
                    "('VisibleReflectanceBack',$,IFCNORMALISEDRATIOMEASURE(0.34),$);",
                    "('VisibleReflectanceFront',$,IFCNORMALISEDRATIOMEASURE(0.72),$);",
                    "('SolarReflectanceBack',$,IFCNORMALISEDRATIOMEASURE(0.15),$);",
                    "('SolarReflectanceFront',$,IFCNORMALISEDRATIOMEASURE(0.56),$);",
                    "('SolarTransmittance',$,IFCNORMALISEDRATIOMEASURE(0.94),$);",
                    "('ThermalIrEmissivityFront',$,IFCNORMALISEDRATIOMEASURE(0.28),$);",
                ],
            ),
            (
                optical(vec![
                    json!({"kind":"single","name":"VisibleReflectanceFront","value":{"type":"normalised_ratio","value":0}}),
                ]),
                vec!["('VisibleReflectanceFront',$,IFCNORMALISEDRATIOMEASURE(0.0),$);"],
            ),
            (
                optical(vec![
                    json!({"kind":"single","name":"SolarReflectanceBack","value":{"type":"normalised_ratio","value":1}}),
                    json!({"kind":"single","name":"SolarReflectanceFront","value":null}),
                    json!({"kind":"single","name":"VisibleReflectanceBack","specification":"Source back label; no measurement","unit":null}),
                ]),
                vec![
                    "('SolarReflectanceBack',$,IFCNORMALISEDRATIOMEASURE(1.0),$);",
                    "('SolarReflectanceFront',$,$,$);",
                    "('VisibleReflectanceBack','Source back label; no measurement',$,$);",
                ],
            ),
        ] {
            let mut out = Writer::new();
            let members = MaterialPropertyWriter::default()
                .emit_set_members(&mut out, &material, SET_PATH)
                .expect("encode only explicitly authored optical properties");
            let p21 = out.finish();
            assert_eq!(members.len(), expected.len());
            assert_eq!(
                p21.matches("=IFCPROPERTYSINGLEVALUE(").count(),
                expected.len()
            );
            for args in expected {
                assert!(
                    p21.contains(&format!("=IFCPROPERTYSINGLEVALUE{args}")),
                    "{args}\n{p21}"
                );
            }
            assert!(!p21.contains("=IFCSIUNIT(") && !p21.contains("=IFCUNITASSIGNMENT("));
            assert!(!p21.contains("=IFCSURFACESTYLE("));
        }
    }

    #[test]
    fn optical_ratio_members_check_wrong_wrappers_bounds_and_unit_only_slots() {
        for name in [
            "VisibleTransmittance",
            "SolarTransmittance",
            "ThermalIrTransmittance",
            "ThermalIrEmissivityFront",
            "ThermalIrEmissivityBack",
            "VisibleReflectanceFront",
            "VisibleReflectanceBack",
            "SolarReflectanceFront",
            "SolarReflectanceBack",
        ] {
            let wrong_wrappers = ["ratio", "real", "positive_ratio", "thermal_transmittance"];
            let wrong_wrappers = wrong_wrappers.map(|kind| {
                (
                    json!({"kind":"single","name":name,"value":{"type":kind,"value":0.42}}),
                    ".value:",
                    "requires IfcNormalisedRatioMeasure",
                )
            });
            let wrong_slots = [
                (
                    json!({"kind":"single","name":name,"value":{"type":"normalised_ratio","value":-0.01}}),
                    ".value:",
                    "IfcNormalisedRatioMeasure.WR1",
                ),
                (
                    json!({"kind":"single","name":name,"value":{"type":"normalised_ratio","value":1.01}}),
                    ".value:",
                    "IfcNormalisedRatioMeasure.WR1",
                ),
                (
                    json!({"kind":"single","name":name,"value":{"type":"normalised_ratio","value":0.42},"unit":"K"}),
                    ".unit:",
                    "takes no explicit unit",
                ),
                (
                    json!({"kind":"single","name":name,"value":null,"unit":"Pa"}),
                    ".unit:",
                    "takes no explicit unit",
                ),
                (
                    json!({"kind":"single","name":name,"unit":"rad"}),
                    ".unit:",
                    "takes no explicit unit",
                ),
            ];
            for (bad, slot, expected) in wrong_wrappers.into_iter().chain(wrong_slots) {
                let material = set(Some("Pset_MaterialOptical"), vec![bad]);
                let mut out = Writer::new();
                let error = MaterialPropertyWriter::default()
                    .emit_set_members(&mut out, &material, SET_PATH)
                    .err()
                    .expect("reject each incorrect optical authoring slot")
                    .to_string();
                assert!(error.contains(&format!("{SET_PATH}.properties[0] '{name}'{slot}")));
                assert!(error.contains(&format!("Pset_MaterialOptical.{name}")));
                assert!(error.contains(expected), "{error}");
                assert!(!out.finish().contains("=IFCPROPERTYSINGLEVALUE("));
            }
            for number in [f64::NEG_INFINITY, f64::INFINITY, f64::NAN] {
                let mut material = set(
                    Some("Pset_MaterialOptical"),
                    vec![json!({"kind":"single","name":name})],
                );
                material.properties[0].value = Some(PropertyValue::NormalisedRatio(number));
                assert!(material
                    .validate(SET_PATH)
                    .expect_err("programmatic input must also be finite")
                    .contains("IfcNormalisedRatioMeasure.WR1"));
            }
        }
    }

    #[test]
    fn optical_validation_leaves_custom_names_and_generic_sets_unchanged() {
        for (group, name) in [
            (None, "VisibleTransmittance"),
            (Some("pset_materialoptical"), "SolarTransmittance"),
            (Some("Pset_MaterialOptical"), "visibleTransmittance"),
            (Some("Pset_DoorWindowGlazingType"), "SolarTransmittance"),
            (Some("Pset_MaterialOptical"), "thermalIrEmissivityBack"),
            (Some("CustomOptics"), "ThermalIrEmissivityFront"),
            (Some("Pset_MaterialOptical"), "visibleReflectanceBack"),
            (Some("Pset_MaterialOptical"), "ReflectedBackgroundSignal"),
            (Some("CustomOptics"), "SolarReflectanceBack"),
            (Some("pset_materialoptical"), "SolarReflectanceFront"),
        ] {
            assert!(!is_optical_ratio_member(group, name));
            let material = set(
                group,
                vec![json!({"kind":"single","name":name,"value":{"type":"real","value":2}})],
            );
            let mut out = Writer::new();
            MaterialPropertyWriter::default()
                .emit_set_members(&mut out, &material, SET_PATH)
                .expect("retain previous unqualified generic authoring");
            assert!(out.finish().contains(&format!(
                "=IFCPROPERTYSINGLEVALUE('{name}',$,IFCREAL(2.0),$);"
            )));
        }
    }

    #[test]
    fn hourly_volume_flow_uses_the_existing_hour_without_converting_the_value() {
        use PropertyUnit::*;
        let mut out = Writer::new();
        let mut units = UnitWriter::default();
        let hour = units.emit(&mut out, Hour);
        let explicit = units.emit(&mut out, CubicMetrePerHour);
        let value: PropertyValue =
            serde_json::from_value(json!({"type":"volumetric_flow_rate","value":432.125})).unwrap();
        for spelling in ["m3/h", "m³/h", "m^3/h"] {
            let unit: PropertyUnit = serde_json::from_value(json!(spelling)).unwrap();
            assert_eq!(unit, CubicMetrePerHour);
            value.check("flow", Some(unit)).unwrap();
            assert_eq!(units.emit(&mut out, unit).to_string(), explicit.to_string());
        }
        let pressure: PropertyValue =
            serde_json::from_value(json!({"type":"pressure","value":5})).unwrap();
        assert!(pressure.check("pressure", Some(CubicMetrePerHour)).is_err());
        let moisture: PropertyValue =
            serde_json::from_value(json!({"type":"moisture_diffusivity","value":5})).unwrap();
        assert!(moisture.check("moisture", Some(CubicMetrePerHour)).is_err());
        for unsupported in ["L/h", "m3/min", "m3 / h"] {
            assert!(serde_json::from_value::<PropertyUnit>(json!(unsupported)).is_err());
        }
        let per_second = units.emit(&mut out, FlowCubicMetrePerSecond);
        let litres = units.emit(&mut out, LitrePerSecond);
        assert_ne!(explicit.to_string(), per_second.to_string());
        assert_ne!(explicit.to_string(), litres.to_string());
        units.emit_single(
            &mut out,
            "NominalAirFlowRate",
            None,
            Some(&value),
            Some(CubicMetrePerHour),
        );
        units.emit_single(
            &mut out,
            "UnspecifiedFlow",
            None,
            None,
            Some(CubicMetrePerHour),
        );
        let p21 = out.finish();
        assert_eq!(p21.matches("'hour'").count(), 1);
        assert_eq!(p21.matches("IFCTIMEMEASURE(3600.0)").count(), 1);
        assert_eq!(
            p21.matches(&format!("=IFCDERIVEDUNITELEMENT({hour},-1);"))
                .count(),
            1
        );
        assert!(p21.contains(&format!(
            "=IFCPROPERTYSINGLEVALUE('NominalAirFlowRate',$,IFCVOLUMETRICFLOWRATEMEASURE(432.125),{explicit});"
        )));
        assert!(p21.contains(&format!(
            "=IFCPROPERTYSINGLEVALUE('UnspecifiedFlow',$,$,{explicit});"
        )));
    }

    #[test]
    fn mechanical_members_keep_their_ifc_wrappers_signed_values_and_explicit_units() {
        let pa_prefixes = set(
            Some("Pset_MaterialMechanical"),
            vec![
                json!({"kind":"single","name":"YoungModulus","value":{"type":"modulus_of_elasticity","value":200000},"unit":"MPa"}),
                json!({"kind":"single","name":"ShearModulus","value":{"type":"modulus_of_elasticity","value":79000},"unit":"MPa"}),
                json!({"kind":"single","name":"PoissonRatio","value":{"type":"positive_ratio","value":1.125}}),
            ],
        );
        let signed = set(
            Some("Pset_MaterialMechanical"),
            vec![
                json!({"kind":"single","name":"YoungModulus","value":{"type":"modulus_of_elasticity","value":0},"unit":"Pa"}),
                json!({"kind":"single","name":"ShearModulus","value":{"type":"modulus_of_elasticity","value":-12},"unit":"kPa"}),
            ],
        );
        let mut out = Writer::new();
        let mut writer = MaterialPropertyWriter::default();
        let mega = out.entity("IFCSIUNIT", "*,.PRESSUREUNIT.,.MEGA.,.PASCAL.");
        writer.reuse_unit(PropertyUnit::Megapascal, mega);
        writer
            .emit_set_members(&mut out, &pa_prefixes, SET_PATH)
            .expect("encode exact MPa values and preserve a positive Poisson ratio above one");
        writer
            .emit_set_members(&mut out, &signed, SET_PATH)
            .expect("preserve signed/zero modulus as authored");
        let p21 = out.finish();
        for expected in [
            format!("=IFCPROPERTYSINGLEVALUE('YoungModulus',$,IFCMODULUSOFELASTICITYMEASURE(200000.0),{mega});"),
            format!("=IFCPROPERTYSINGLEVALUE('ShearModulus',$,IFCMODULUSOFELASTICITYMEASURE(79000.0),{mega});"),
            "=IFCPROPERTYSINGLEVALUE('PoissonRatio',$,IFCPOSITIVERATIOMEASURE(1.125),$);".into(),
            "=IFCPROPERTYSINGLEVALUE('YoungModulus',$,IFCMODULUSOFELASTICITYMEASURE(0.0),#".into(),
            "=IFCPROPERTYSINGLEVALUE('ShearModulus',$,IFCMODULUSOFELASTICITYMEASURE(-12.0),#".into(),
            "=IFCSIUNIT(*,.PRESSUREUNIT.,$,.PASCAL.);".into(),
            "=IFCSIUNIT(*,.PRESSUREUNIT.,.KILO.,.PASCAL.);".into(),
        ] {
            assert!(p21.contains(&expected), "{expected}\n{p21}");
        }
        assert_eq!(
            p21.matches("=IFCSIUNIT(*,.PRESSUREUNIT.,.MEGA.,.PASCAL.);")
                .count(),
            1
        );
        assert!(!p21.contains("IFCPRESSUREMEASURE("));
        assert!(!p21.contains("=IFCDERIVEDUNIT("));
    }

    #[test]
    fn mechanical_members_keep_authored_blank_slots_without_generating_a_default() {
        let material = set(
            Some("Pset_MaterialMechanical"),
            vec![
                json!({"kind":"single","name":"YoungModulus","value":null,"unit":"kPa"}),
                json!({"kind":"single","name":"ShearModulus","value":{"type":"modulus_of_elasticity","value":8}}),
                json!({"kind":"single","name":"PoissonRatio","value":null}),
                json!({"kind":"single","name":"DynamicViscosity","specification":"not supplied"}),
                json!({"kind":"single","name":"ThermalExpansionCoefficient","value":null,"unit":null}),
            ],
        );
        let mut out = Writer::new();
        let rows = MaterialPropertyWriter::default()
            .emit_set_members(&mut out, &material, SET_PATH)
            .expect("preserve explicit nominal and unit omission");
        assert_eq!(rows.len(), 5);
        let p21 = out.finish();
        for expected in [
            "=IFCPROPERTYSINGLEVALUE('YoungModulus',$,$,#",
            "=IFCPROPERTYSINGLEVALUE('ShearModulus',$,IFCMODULUSOFELASTICITYMEASURE(8.0),$);",
            "=IFCPROPERTYSINGLEVALUE('PoissonRatio',$,$,$);",
            "=IFCPROPERTYSINGLEVALUE('DynamicViscosity','not supplied',$,$);",
            "=IFCPROPERTYSINGLEVALUE('ThermalExpansionCoefficient',$,$,$);",
        ] {
            assert!(p21.contains(expected), "{expected}\n{p21}");
        }
        assert_eq!(p21.matches("=IFCSIUNIT(").count(), 1);
        assert!(!p21.contains("=IFCUNITASSIGNMENT("));
        assert!(!p21.contains("=IFCDERIVEDUNIT("));
    }

    #[test]
    fn mechanical_derived_units_keep_shared_factors_and_independent_nominal_slots() {
        let duration = set(
            Some("AuthoredTiming"),
            vec![
                json!({"kind":"single","name":"Duration","value":{"type":"time","value":2},"unit":"s"}),
            ],
        );
        let exact = set(
            Some("Pset_MaterialMechanical"),
            vec![
                json!({"kind":"single","name":"DynamicViscosity","value":{"type":"dynamic_viscosity","value":-0.45},"unit":"Pa*s"}),
                json!({"kind":"single","name":"ThermalExpansionCoefficient","value":{"type":"thermal_expansion_coefficient","value":0},"unit":"1/K"}),
            ],
        );
        let aliases = set(
            Some("Pset_MaterialMechanical"),
            vec![
                json!({"kind":"single","name":"DynamicViscosity","value":null,"unit":"Pa·s"}),
                json!({"kind":"single","name":"ThermalExpansionCoefficient","value":{"type":"thermal_expansion_coefficient","value":-0.000012},"unit":"K^-1"}),
            ],
        );
        let independent = set(
            Some("Pset_MaterialMechanical"),
            vec![
                json!({"kind":"single","name":"DynamicViscosity","value":{"type":"dynamic_viscosity","value":0}}),
                json!({"kind":"single","name":"ThermalExpansionCoefficient","unit":"K⁻¹"}),
            ],
        );
        let mut out = Writer::new();
        let mut writer = MaterialPropertyWriter::default();
        let pascal = out.entity("IFCSIUNIT", "*,.PRESSUREUNIT.,$,.PASCAL.");
        let kelvin = out.entity("IFCSIUNIT", "*,.THERMODYNAMICTEMPERATUREUNIT.,$,.KELVIN.");
        writer.reuse_unit(PropertyUnit::Pascal, pascal);
        writer.reuse_unit(PropertyUnit::Kelvin, kelvin);
        for item in [&duration, &exact, &aliases, &independent] {
            writer
                .emit_set_members(&mut out, item, SET_PATH)
                .expect("encode material quantities or their independently authored slot");
        }
        let second = writer.units.ids[&PropertyUnit::Second];
        let viscosity = writer.units.ids[&PropertyUnit::PascalSecond];
        let expansion = writer.units.ids[&PropertyUnit::PerKelvin];
        let p21 = out.finish();
        let factor = |id, exponent| {
            let args = format!("=IFCDERIVEDUNITELEMENT({id},{exponent});");
            p21.lines()
                .find_map(|line| line.strip_suffix(&args))
                .expect("exact factor and original SI unit ID")
        };
        let viscosity_factors = (factor(pascal, 1), factor(second, 1));
        let expansion_factor = factor(kelvin, -1);
        for expected in [
            format!("=IFCPROPERTYSINGLEVALUE('Duration',$,IFCTIMEMEASURE(2.0),{second});"),
            format!("{viscosity}=IFCDERIVEDUNIT(({},{}),.DYNAMICVISCOSITYUNIT.,$,$);", viscosity_factors.0, viscosity_factors.1),
            format!("{expansion}=IFCDERIVEDUNIT(({expansion_factor}),.THERMALEXPANSIONCOEFFICIENTUNIT.,$,$);"),
            format!("=IFCPROPERTYSINGLEVALUE('DynamicViscosity',$,IFCDYNAMICVISCOSITYMEASURE(-0.45),{viscosity});"),
            format!("=IFCPROPERTYSINGLEVALUE('DynamicViscosity',$,$,{viscosity});"),
            "=IFCPROPERTYSINGLEVALUE('DynamicViscosity',$,IFCDYNAMICVISCOSITYMEASURE(0.0),$);".into(),
            format!("=IFCPROPERTYSINGLEVALUE('ThermalExpansionCoefficient',$,IFCTHERMALEXPANSIONCOEFFICIENTMEASURE(0.0),{expansion});"),
            format!("=IFCPROPERTYSINGLEVALUE('ThermalExpansionCoefficient',$,IFCTHERMALEXPANSIONCOEFFICIENTMEASURE(-0.000012),{expansion});"),
            format!("=IFCPROPERTYSINGLEVALUE('ThermalExpansionCoefficient',$,$,{expansion});"),
        ] {
            assert!(p21.contains(&expected), "{expected}\n{p21}");
        }
        assert_eq!(p21.matches("=IFCSIUNIT(").count(), 3);
        assert_eq!(p21.matches("=IFCDERIVEDUNITELEMENT(").count(), 3);
        assert_eq!(p21.matches("=IFCDERIVEDUNIT(").count(), 2);
        assert!(!p21.contains("=IFCUNITASSIGNMENT("));
    }

    #[test]
    fn mechanical_member_errors_distinguish_wrapper_units_and_ifc_bounds() {
        for (property, diagnostic) in [
            (
                json!({"kind":"single","name":"YoungModulus","value":{"type":"pressure","value":200000},"unit":"MPa"}),
                "YoungModulus requires IfcModulusOfElasticityMeasure",
            ),
            (
                json!({"kind":"single","name":"ShearModulus","value":null,"unit":"m"}),
                "unit does not match IfcModulusOfElasticityMeasure",
            ),
            (
                json!({"kind":"single","name":"PoissonRatio","value":{"type":"normalised_ratio","value":0.3}}),
                "PoissonRatio requires IfcPositiveRatioMeasure",
            ),
            (
                json!({"kind":"single","name":"PoissonRatio","value":{"type":"positive_ratio","value":0}}),
                "IfcPositiveRatioMeasure.WR1 requires a finite value greater than zero",
            ),
            (
                json!({"kind":"single","name":"PoissonRatio","value":{"type":"positive_ratio","value":-0.25}}),
                "IfcPositiveRatioMeasure.WR1 requires a finite value greater than zero",
            ),
            (
                json!({"kind":"single","name":"PoissonRatio","unit":"Pa","value":null}),
                "PoissonRatio is dimensionless and takes no explicit unit",
            ),
            (
                json!({"kind":"single","name":"DynamicViscosity","value":{"type":"real","value":0.1}}),
                ".value: Pset_MaterialMechanical.DynamicViscosity requires IfcDynamicViscosityMeasure",
            ),
            (
                json!({"kind":"single","name":"DynamicViscosity","unit":"Pa","value":null}),
                ".unit: explicit unit does not match IfcDynamicViscosityMeasure",
            ),
            (
                json!({"kind":"single","name":"ThermalExpansionCoefficient","value":{"type":"ratio","value":0.1}}),
                ".value: Pset_MaterialMechanical.ThermalExpansionCoefficient requires IfcThermalExpansionCoefficientMeasure",
            ),
            (
                json!({"kind":"single","name":"ThermalExpansionCoefficient","unit":"K","value":null}),
                ".unit: explicit unit does not match IfcThermalExpansionCoefficientMeasure",
            ),
        ] {
            let material = set(Some("Pset_MaterialMechanical"), vec![property]);
            let mut out = Writer::new();
            let error = MaterialPropertyWriter::default()
                .emit_set_members(&mut out, &material, SET_PATH)
                .err()
                .expect("reject invalid authored measure or unit")
                .to_string();
            assert!(error.contains(SET_PATH), "{error}");
            assert!(error.contains(diagnostic), "{diagnostic}\n{error}");
            assert!(!out.finish().contains("=IFCPROPERTYSINGLEVALUE("));
        }
        let infinities = [
            (
                "YoungModulus",
                PropertyValue::ModulusOfElasticity(f64::INFINITY),
            ),
            ("PoissonRatio", PropertyValue::PositiveRatio(f64::NAN)),
        ];
        for (name, value) in infinities {
            let mut material = set(
                Some("Pset_MaterialMechanical"),
                vec![json!({"kind":"single","name":name})],
            );
            material.properties[0].value = Some(value);
            assert!(material.validate(SET_PATH).is_err());
        }
    }

    #[test]
    fn new_shared_value_types_leave_custom_names_and_conventional_pressure_unchanged() {
        let material = set(
            Some("CustomMechanical"),
            vec![
                json!({"kind":"single","name":"YoungModulus","value":{"type":"pressure","value":11},"unit":"MPa"}),
                json!({"kind":"single","name":"DynamicViscosity","value":{"type":"real","value":4}}),
                json!({"kind":"single","name":"ThermalExpansionCoefficient","value":{"type":"length","value":3},"unit":"m"}),
                json!({"kind":"single","name":"MeasuredStiffness","value":{"type":"modulus_of_elasticity","value":12},"unit":"Pa"}),
                json!({"kind":"single","name":"OtherRatio","value":{"type":"positive_ratio","value":2}}),
            ],
        );
        let mut out = Writer::new();
        let members = MaterialPropertyWriter::default()
            .emit_set_members(&mut out, &material, SET_PATH)
            .expect("standard names only specialize their exact source set");
        assert_eq!(members.len(), 5);
        let p21 = out.finish();
        for token in [
            "IFCPRESSUREMEASURE(11.0)",
            "IFCREAL(4.0)",
            "IFCLENGTHMEASURE(3.0)",
            "IFCMODULUSOFELASTICITYMEASURE(12.0)",
            "IFCPOSITIVERATIOMEASURE(2.0)",
        ] {
            assert!(p21.contains(token), "{token}\n{p21}");
        }
    }

    #[test]
    fn material_members_reuse_single_value_and_unit_emission() {
        let common = |porosity| {
            set(
                Some("Pset_MaterialCommon"),
                vec![
                    json!({"kind":"single","name":"Porosity","value":{"type":"normalised_ratio","value":porosity}}),
                ],
            )
        };
        let thermal = set(
            Some("Pset_MaterialThermal"),
            vec![
                json!({"kind":"single","name":"BoilingPoint","value":{"type":"thermodynamic_temperature","value":373.35},"unit":"K"}),
                json!({"kind":"single","name":"FreezingPoint","specification":"author's value","value":{"type":"thermodynamic_temperature","value":-8.5},"unit":"degC"}),
                json!({"kind":"single","name":"OtherKelvinValue","value":{"type":"thermodynamic_temperature","value":0},"unit":"K"}),
            ],
        );
        let mut out = Writer::new();
        let mut writer = MaterialPropertyWriter::default();
        let kelvin = out.entity("IFCSIUNIT", "*,.THERMODYNAMICTEMPERATUREUNIT.,$,.KELVIN.");
        writer.reuse_unit(PropertyUnit::Kelvin, kelvin);
        for set in [&common(0), &common(1), &thermal] {
            let rows = writer
                .emit_set_members(&mut out, set, SET_PATH)
                .expect("emit only the typed supplied member records");
            assert_eq!(rows.len(), set.properties.len());
        }
        let p21 = out.finish();
        for snippet in [
            "=IFCPROPERTYSINGLEVALUE('Porosity',$,IFCNORMALISEDRATIOMEASURE(0.0),$);",
            "=IFCPROPERTYSINGLEVALUE('Porosity',$,IFCNORMALISEDRATIOMEASURE(1.0),$);",
            "=IFCPROPERTYSINGLEVALUE('BoilingPoint',$,IFCTHERMODYNAMICTEMPERATUREMEASURE(373.35),#",
            "=IFCPROPERTYSINGLEVALUE('FreezingPoint','author''s value',IFCTHERMODYNAMICTEMPERATUREMEASURE(-8.5),#",
            "=IFCPROPERTYSINGLEVALUE('OtherKelvinValue',$,IFCTHERMODYNAMICTEMPERATUREMEASURE(0.0),#",
            "=IFCSIUNIT(*,.THERMODYNAMICTEMPERATUREUNIT.,$,.DEGREE_CELSIUS.);",
        ] {
            assert!(p21.contains(snippet), "{snippet}\n{p21}");
        }
        assert!(p21.contains(&format!(
            "=IFCPROPERTYSINGLEVALUE('BoilingPoint',$,IFCTHERMODYNAMICTEMPERATUREMEASURE(373.35),{kelvin});"
        )));
        assert_eq!(
            p21.matches("=IFCSIUNIT(*,.THERMODYNAMICTEMPERATUREUNIT.,$,.KELVIN.);")
                .count(),
            1
        );
        assert!(!p21.contains("=IFCMATERIAL"));
        assert!(!p21.contains("=IFCPROPERTYSET("));
        assert!(!p21.contains("=IFCPROPERTYENUMERATION("));
    }

    #[test]
    fn named_checks_are_exact_and_optional_values_remain_unset() {
        let common = set(
            Some("Pset_MaterialCommon"),
            vec![json!({"kind":"single","name":"Porosity","value":null,"unit":null})],
        );
        let thermal = set(
            Some("Pset_MaterialThermal"),
            vec![
                json!({"kind":"single","name":"BoilingPoint","unit":"°C"}),
                json!({"kind":"single","name":"FreezingPoint","value":{"type":"thermodynamic_temperature","value":15}}),
            ],
        );
        let custom = set(
            Some("pset_MaterialCommon"),
            vec![json!({"kind":"single","name":"Porosity","value":{"type":"real","value":4}})],
        );
        let mut out = Writer::new();
        let mut writer = MaterialPropertyWriter::default();
        for set in [&common, &thermal, &custom] {
            writer
                .emit_set_members(&mut out, set, SET_PATH)
                .expect("accept optional IFC slots and literal case-sensitive set names");
        }
        let p21 = out.finish();
        for snippet in [
            "=IFCPROPERTYSINGLEVALUE('Porosity',$,$,$);",
            "=IFCPROPERTYSINGLEVALUE('BoilingPoint',$,$,#",
            "=IFCPROPERTYSINGLEVALUE('FreezingPoint',$,IFCTHERMODYNAMICTEMPERATUREMEASURE(15.0),$);",
            "=IFCPROPERTYSINGLEVALUE('Porosity',$,IFCREAL(4.0),$);",
        ] {
            assert!(p21.contains(snippet), "{snippet}\n{p21}");
        }
    }

    #[test]
    fn rejects_wrong_standard_values_and_units_even_if_ifc_slots_are_structurally_valid() {
        for (name, property, diagnostic) in [
            (
                "Pset_MaterialCommon",
                json!({"kind":"single","name":"Porosity","value":{"type":"real","value":0.1}}),
                "requires IfcNormalisedRatioMeasure",
            ),
            (
                "Pset_MaterialCommon",
                json!({"kind":"single","name":"Porosity","value":{"type":"normalised_ratio","value":1.125}}),
                "outside the IFCNORMALISEDRATIOMEASURE domain",
            ),
            (
                "Pset_MaterialCommon",
                json!({"kind":"single","name":"Porosity","unit":"m"}),
                "takes no explicit unit",
            ),
            (
                "Pset_MaterialThermal",
                json!({"kind":"single","name":"BoilingPoint","value":{"type":"real","value":373.35}}),
                "requires IfcThermodynamicTemperatureMeasure",
            ),
            (
                "Pset_MaterialThermal",
                json!({"kind":"single","name":"FreezingPoint","unit":"m"}),
                "explicit unit does not match IfcThermodynamicTemperatureMeasure",
            ),
            (
                "Pset_MaterialCommon",
                json!({"kind":"single","name":"MassDensity","value":{"type":"length","value":2}}),
                "supply materials[].mass_density_kg_m3",
            ),
            (
                "Pset_MaterialCommon",
                json!({"kind":"single","name":"MolecularWeight","value":{"type":"real","value":2}}),
                "requires IfcMolecularWeightMeasure",
            ),
            (
                "Pset_MaterialThermal",
                json!({"kind":"single","name":"SpecificHeatCapacity","value":{"type":"length","value":2}}),
                "supply materials[].specific_heat_capacity_j_kg_k",
            ),
            (
                "Pset_MaterialThermal",
                json!({"kind":"single","name":"ThermalConductivity","value":{"type":"length","value":2}}),
                "requires IfcThermalConductivityMeasure",
            ),
            (
                "Pset_MaterialThermal",
                json!({"kind":"single","name":"ThermalConductivity","unit":"W/(m2*K)"}),
                "explicit unit does not match IfcThermalConductivityMeasure",
            ),
        ] {
            let data = set(Some(name), vec![property]);
            let mut out = Writer::new();
            let error = MaterialPropertyWriter::default()
                .emit_set_members(&mut out, &data, SET_PATH)
                .err()
                .expect("reject mismatched authored values and units before writing members")
                .to_string();
            assert!(error.contains(SET_PATH), "{error}");
            assert!(error.contains(diagnostic), "{diagnostic}\n{error}");
            assert!(!out.finish().contains("=IFCPROPERTYSINGLEVALUE("));
        }
    }

    #[test]
    fn material_thermal_conductivity_uses_exact_typed_measure_and_optional_unit() {
        let mut out = Writer::new();
        let mut writer = MaterialPropertyWriter::default();
        for unit in ["W/(m*K)", "W/(m·K)"] {
            let material = set(
                Some("Pset_MaterialThermal"),
                vec![
                    json!({"kind":"single","name":"ThermalConductivity","value":{"type":"thermal_conductivity","value":0.119},"unit":unit}),
                ],
            );
            writer
                .emit_set_members(&mut out, &material, SET_PATH)
                .expect("encode either alias of the compatible conductivity unit");
        }
        for value in [
            json!({"type":"thermal_conductivity","value":0.119}),
            Value::Null,
        ] {
            let material = set(
                Some("Pset_MaterialThermal"),
                vec![json!({"kind":"single","name":"ThermalConductivity","value":value})],
            );
            writer
                .emit_set_members(&mut out, &material, SET_PATH)
                .expect("preserve absent nominal value or unit without a default");
        }
        let p21 = out.finish();
        assert_eq!(p21.matches("=IFCDERIVEDUNIT(").count(), 1);
        assert_eq!(
            p21.matches("=IFCPROPERTYSINGLEVALUE('ThermalConductivity',$,IFCTHERMALCONDUCTIVITYMEASURE(0.119),#").count(),
            2
        );
        assert!(p21.contains(
            "=IFCPROPERTYSINGLEVALUE('ThermalConductivity',$,IFCTHERMALCONDUCTIVITYMEASURE(0.119),$);"
        ));
        assert!(p21.contains("=IFCPROPERTYSINGLEVALUE('ThermalConductivity',$,$,$);"));
    }

    #[test]
    fn material_dedicated_member_gate_applies_only_to_exact_annex_names() {
        let custom = set(
            Some("CustomMaterialProperties"),
            ["MassDensity", "MolecularWeight", "SpecificHeatCapacity", "ThermalConductivity"]
                .into_iter()
                .map(|name| json!({"kind":"single","name":name,"value":{"type":"length","value":2},"unit":"m"}))
                .collect(),
        );
        let mut out = Writer::new();
        let ids = MaterialPropertyWriter::default()
            .emit_set_members(&mut out, &custom, SET_PATH)
            .expect("the Annex restrictions apply only to the exact standard sets");
        assert_eq!(ids.len(), 4);
        assert_eq!(out.finish().matches("IFCLENGTHMEASURE(2.0)").count(), 4);
    }

    #[test]
    fn material_single_lane_checks_shape_and_literal_lengths() {
        for malformed in [
            json!({"name":"set","properties":[{"kind":"list","name":"record","values":null}]}),
            json!({"name":"set","properties":[{"kind":"single","name":"record","unexpected":"field"}]}),
            json!({"name":"set","properties":[{"name":"record"}]}),
        ] {
            assert!(serde_json::from_value::<MaterialPropertySetData>(malformed).is_err());
        }
        let member = json!({"kind":"single","name":"L'identifiant","specification":"","value":{"type":"text","value":"literal"}});
        let mut data = set(Some(""), vec![member.clone()]);
        data.validate(SET_PATH)
            .expect("an explicit empty set name is valid");
        data.name = Some("é".repeat(255));
        data.description = Some("x".repeat(32_767));
        data.validate(SET_PATH)
            .expect("both published length limits are inclusive");
        data.name = Some("é".repeat(256));
        assert!(data
            .validate(SET_PATH)
            .expect_err("name too wide")
            .contains(".name"));
        data.name = None;
        data.description = Some("'".repeat(16_384));
        assert!(data
            .validate(SET_PATH)
            .expect_err("escaped text too wide")
            .contains(".description"));
        data.description = None;
        data.properties[0].specification = Some("x".repeat(32_768));
        assert!(data
            .validate(SET_PATH)
            .expect_err("specification too wide")
            .contains(".specification"));
        data.properties[0].specification = None;
        data.properties[0].value = Some(PropertyValue::Text("x".repeat(32_768)));
        assert!(data
            .validate(SET_PATH)
            .expect_err("text value too wide")
            .contains(".value"));
        assert!(set(None, vec![member.clone(), member])
            .validate(SET_PATH)
            .expect_err("duplicate name")
            .contains("duplicate property name"));
        assert!(set(None, vec![])
            .validate(SET_PATH)
            .expect_err("empty properties")
            .contains("SET cannot be empty"));
    }
}
