//! IFC4X3_ADD2 occurrence signatures. Source classes and enumerations are
//! matched against explicit tokens before any STEP record is generated.

use crate::model_data::{GridAxisData, ObjectData};
use crate::spf::{Id, Quoted, Real, Writer};
use crate::whole::{list, optional_id, optional_text};
use crate::ExportError;
use serde_json::Value;
use std::collections::BTreeMap;

#[path = "occurrence_expanded.rs"]
mod expanded;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Layout {
    Element,
    DistributionElement,
    Door,
    Window,
    Assembly,
    Port,
    Site,
    Building,
    Storey,
    Space,
    SpatialZone,
    Grid,
    Group,
    DistributionSystem,
    ExtendedElement,
    ExtendedDistributionElement,
    ExtendedSpatialStructure,
    ExtendedGroup,
    ExtendedProduct,
}

pub(crate) struct Class {
    pub(crate) name: &'static str,
    layout: Layout,
    predefined: &'static str,
    fields: &'static [ExtendedField],
}

const fn cls(name: &'static str, layout: Layout, predefined: &'static str) -> Class {
    extended(name, layout, predefined, &[])
}

const fn extended(
    name: &'static str,
    layout: Layout,
    predefined: &'static str,
    fields: &'static [ExtendedField],
) -> Class {
    Class {
        name,
        layout,
        predefined,
        fields,
    }
}

#[derive(Clone, Copy)]
enum ExtendedField {
    LongName,
    Composition,
    Tag,
    Predefined,
    Attribute(Attribute),
}

#[derive(Clone, Copy)]
enum ValueType {
    Integer,
    Label,
    Length,
    PositiveLength,
    Area,
    Force,
    Pressure,
    Ratio,
    Enum(&'static str),
    BendingParameters,
}

#[derive(Clone, Copy)]
struct Attribute {
    name: &'static str,
    value_type: ValueType,
    required: bool,
}

const fn attribute(name: &'static str, value_type: ValueType, required: bool) -> Attribute {
    Attribute {
        name,
        value_type,
        required,
    }
}

pub(crate) struct TypeSpec {
    pub(crate) name: &'static str,
    pub(crate) occurrence: &'static str,
    pub(crate) predefined: bool,
    fields: &'static [Attribute],
}

pub(crate) fn reusable_type_spec(name: &str) -> Option<&'static TypeSpec> {
    expanded::TYPES
        .iter()
        .find(|ty| ty.name.eq_ignore_ascii_case(name))
}

/// Released type class and PredefinedType ownership for a supported
/// occurrence/type pair. An optional type enum owns the value only if supplied.
pub(crate) struct TypeBindingRule {
    pub(crate) type_class: &'static str,
    pub(crate) subject: &'static str,
    pub(crate) occurrence_table: &'static str,
    pub(crate) type_enum_required: bool,
    /// General Object Typing permits the occurrence enum with explicit type NOTDEFINED.
    /// Class-specific ownership rules may instead always take the enum from the type.
    pub(crate) occurrence_with_undefined_type: bool,
}

pub(crate) fn type_binding_rule(occurrence: &str) -> Option<TypeBindingRule> {
    let (type_class, subject, occurrence_table) = match occurrence {
        "IfcActuator" => ("IfcActuatorType", "actuator", "7.2.3.1.E"),
        "IfcFlowInstrument" => ("IfcFlowInstrumentType", "flow instrument", "7.2.3.7.E"),
        "IfcCondenser" => ("IfcCondenserType", "condenser", "7.5.3.17.D"),
        "IfcCooledBeam" => ("IfcCooledBeamType", "cooled beam", "7.5.3.19.D"),
        "IfcHeatExchanger" => ("IfcHeatExchangerType", "heat exchanger", "7.5.3.43.D"),
        "IfcSolarDevice" => ("IfcSolarDeviceType", "solar device", "7.4.3.45.D"),
        "IfcPipeFitting" => ("IfcPipeFittingType", "pipe fitting", "7.5.3.49.D"),
        "IfcDuctFitting" => ("IfcDuctFittingType", "duct fitting", "7.5.3.25.D"),
        "IfcDamper" => ("IfcDamperType", "damper", "7.5.3.23.D"),
        "IfcFan" => ("IfcFanType", "fan", "7.5.3.37.D"),
        "IfcFilter" => ("IfcFilterType", "filter", "7.5.3.39.D"),
        "IfcAirTerminal" => ("IfcAirTerminalType", "air terminal", "7.5.3.1.D"),
        "IfcDistributionChamberElement" => (
            "IfcDistributionChamberElementType",
            "distribution chamber element",
            "6.2.3.1.D",
        ),
        "IfcDuctSilencer" => ("IfcDuctSilencerType", "duct silencer", "7.5.3.29.D"),
        "IfcBurner" => ("IfcBurnerType", "burner", "7.5.3.9.D"),
        "IfcTubeBundle" => ("IfcTubeBundleType", "tube bundle", "7.5.3.59.D"),
        "IfcAirToAirHeatRecovery" => (
            "IfcAirToAirHeatRecoveryType",
            "air-to-air heat recovery",
            "7.5.3.5.D",
        ),
        "IfcUnitaryEquipment" => ("IfcUnitaryEquipmentType", "unitary equipment", "7.5.3.61.D"),
        "IfcFlowMeter" => ("IfcFlowMeterType", "flow meter", "7.5.3.41.D"),
        "IfcWasteTerminal" => ("IfcWasteTerminalType", "waste terminal", "7.6.3.9.D"),
        "IfcPump" => ("IfcPumpType", "pump", "7.5.3.53.D"),
        "IfcValve" => ("IfcValveType", "valve", "7.5.3.63.D"),
        "IfcFurniture" => ("IfcFurnitureType", "furniture", "6.4.3.2.D"),
        "IfcRoof" => ("IfcRoofType", "roof", "6.1.3.31.E"),
        "IfcShadingDevice" => ("IfcShadingDeviceType", "shading device", "6.1.3.33.D"),
        "IfcRamp" => ("IfcRampType", "ramp", "6.1.3.24.E"),
        "IfcDoor" => ("IfcDoorType", "door", "6.1.3.16.J"),
        "IfcWindow" => ("IfcWindowType", "window", "6.1.3.44.L"),
        "IfcCovering" => ("IfcCoveringType", "covering", "6.1.3.12.H"),
        "IfcBuildingElementPart" => (
            "IfcBuildingElementPartType",
            "building element part",
            "6.3.3.1.E",
        ),
        _ => return None,
    };
    Some(TypeBindingRule {
        type_class,
        subject,
        occurrence_table,
        type_enum_required: occurrence != "IfcFurniture",
        occurrence_with_undefined_type: occurrence == "IfcBuildingElementPart",
    })
}

impl TypeSpec {
    pub(crate) fn tail(
        &self,
        attrs: &BTreeMap<String, Value>,
        model_scale: f64,
    ) -> Result<Vec<String>, ExportError> {
        for key in attrs.keys() {
            if !self.fields.iter().any(|f| f.name == key) {
                return Err(unknown_field(self.name, key));
            }
        }
        self.fields
            .iter()
            .map(|attribute| encode_attribute(self.name, *attribute, attrs, model_scale))
            .collect()
    }
}

const LAND_TITLE_NUMBER: Attribute = attribute("LandTitleNumber", ValueType::Label, false);
const ELEVATION_OF_REF_HEIGHT: Attribute =
    attribute("ElevationOfRefHeight", ValueType::Length, false);
const ELEVATION_OF_TERRAIN: Attribute = attribute("ElevationOfTerrain", ValueType::Length, false);
const ELEVATION_WITH_FLOORING: Attribute =
    attribute("ElevationWithFlooring", ValueType::Length, false);

const CLASSES: &[Class] = &[
    cls("IfcBuildingElementProxy", Layout::Element, "COMPLEX ELEMENT PARTIAL PROVISIONFORSPACE PROVISIONFORVOID USERDEFINED NOTDEFINED"),
    cls("IfcWall", Layout::Element, concat!("ELEMENTEDWALL MOVABLE PARAPET PARTITIONING PLUMBINGWALL POLYGONAL RETAININGWALL SHEAR SOLIDWALL ", "STANDARD WAVEWALL USERDEFINED NOTDEFINED")),
    cls("IfcSlab", Layout::Element, concat!("APPROACH_SLAB BASESLAB FLOOR LANDING PAVING ROOF SIDEWALK TRACKSLAB WEARING USERDEFINED ", "NOTDEFINED")),
    cls("IfcRoof", Layout::Element, concat!("BARREL_ROOF BUTTERFLY_ROOF DOME_ROOF FLAT_ROOF FREEFORM GABLE_ROOF GAMBREL_ROOF ", "HIPPED_GABLE_ROOF HIP_ROOF MANSARD_ROOF PAVILION_ROOF RAINBOW_ROOF SHED_ROOF USERDEFINED ", "NOTDEFINED")),
    cls("IfcOpeningElement", Layout::Element, "OPENING RECESS USERDEFINED NOTDEFINED"),
    cls("IfcVoidingFeature", Layout::Element, "CHAMFER CUTOUT EDGE HOLE MITER NOTCH USERDEFINED NOTDEFINED"),
    cls("IfcProjectionElement", Layout::Element, "BLISTER DEVIATOR USERDEFINED NOTDEFINED"),
    cls("IfcSurfaceFeature", Layout::Element, concat!("DEFECT HATCHMARKING LINEMARKING MARK NONSKIDSURFACING PAVEMENTSURFACEMARKING RUMBLESTRIP ", "SYMBOLMARKING TAG TRANSVERSERUMBLESTRIP TREATMENT USERDEFINED NOTDEFINED")),
    cls("IfcVirtualElement", Layout::Element, "BOUNDARY CLEARANCE PROVISIONFORVOID USERDEFINED NOTDEFINED"),
    cls("IfcBeam", Layout::Element, concat!("BEAM CORNICE DIAPHRAGM EDGEBEAM GIRDER_SEGMENT HATSTONE HOLLOWCORE JOIST LINTEL PIERCAP SPANDREL ", "T_BEAM USERDEFINED NOTDEFINED")),
    cls("IfcColumn", Layout::Element, "COLUMN PIERSTEM PIERSTEM_SEGMENT PILASTER STANDCOLUMN USERDEFINED NOTDEFINED"),
    cls("IfcStair", Layout::Element, concat!("CURVED_RUN_STAIR DOUBLE_RETURN_STAIR HALF_TURN_STAIR HALF_WINDING_STAIR LADDER ", "QUARTER_TURN_STAIR QUARTER_WINDING_STAIR SPIRAL_STAIR STRAIGHT_RUN_STAIR ", "THREE_QUARTER_TURN_STAIR THREE_QUARTER_WINDING_STAIR TWO_CURVED_RUN_STAIR TWO_QUARTER_TURN_STAIR ", "TWO_QUARTER_WINDING_STAIR TWO_STRAIGHT_RUN_STAIR USERDEFINED NOTDEFINED")),
    cls("IfcCovering", Layout::Element, concat!("CEILING CLADDING COPING FLOORING INSULATION MEMBRANE MOLDING ROOFING SKIRTINGBOARD SLEEVING ", "TOPPING WRAPPING USERDEFINED NOTDEFINED")),
    cls("IfcShadingDevice", Layout::Element, "AWNING JALOUSIE SHUTTER USERDEFINED NOTDEFINED"),
    cls("IfcFurniture", Layout::Element, "BED CHAIR DESK FILECABINET SHELF SOFA TABLE TECHNICALCABINET USERDEFINED NOTDEFINED"),
    cls("IfcFooting", Layout::Element, "CAISSON_FOUNDATION FOOTING_BEAM PAD_FOOTING PILE_CAP STRIP_FOOTING USERDEFINED NOTDEFINED"),
    cls("IfcCurtainWall", Layout::Element, "USERDEFINED NOTDEFINED"),
    cls("IfcPlate", Layout::Element, concat!("BASE_PLATE COVER_PLATE CURTAIN_PANEL FLANGE_PLATE GUSSET_PLATE SHEET SPLICE_PLATE ", "STIFFENER_PLATE WEB_PLATE USERDEFINED NOTDEFINED")),
    cls("IfcRailing", Layout::Element, "BALUSTRADE FENCE GUARDRAIL HANDRAIL USERDEFINED NOTDEFINED"),
    cls("IfcMember", Layout::Element, concat!("ARCH_SEGMENT BRACE CHORD COLLAR MEMBER MULLION PLATE POST PURLIN RAFTER STAY_CABLE ", "STIFFENING_RIB STRINGER STRUCTURALCABLE STRUT STUD SUSPENDER SUSPENSION_CABLE TIEBAR USERDEFINED ", "NOTDEFINED")),
    cls("IfcRamp", Layout::Element, concat!("HALF_TURN_RAMP QUARTER_TURN_RAMP SPIRAL_RAMP STRAIGHT_RUN_RAMP TWO_QUARTER_TURN_RAMP ", "TWO_STRAIGHT_RUN_RAMP USERDEFINED NOTDEFINED")),
    cls("IfcRampFlight", Layout::Element, "SPIRAL STRAIGHT USERDEFINED NOTDEFINED"),
    cls("IfcChimney", Layout::Element, "USERDEFINED NOTDEFINED"),
    cls("IfcDiscreteAccessory", Layout::Element, concat!("ANCHORPLATE BIRDPROTECTION BRACKET CABLEARRANGER ELASTIC_CUSHION EXPANSION_JOINT_DEVICE FILLER ", "FLASHING INSULATOR LOCK PANEL_STRENGTHENING POINTMACHINEMOUNTINGDEVICE ", "POINT_MACHINE_LOCKING_DEVICE RAILBRACE RAILPAD RAIL_LUBRICATION RAIL_MECHANICAL_EQUIPMENT SHOE ", "SLIDINGCHAIR SOUNDABSORPTION TENSIONINGEQUIPMENT USERDEFINED NOTDEFINED")),
    cls("IfcAirTerminal", Layout::DistributionElement, "DIFFUSER GRILLE LOUVRE REGISTER USERDEFINED NOTDEFINED"),
    cls("IfcDuctSegment", Layout::DistributionElement, "FLEXIBLESEGMENT RIGIDSEGMENT USERDEFINED NOTDEFINED"),
    cls("IfcDuctFitting", Layout::DistributionElement, "BEND CONNECTOR ENTRY EXIT JUNCTION OBSTRUCTION TRANSITION USERDEFINED NOTDEFINED"),
    cls("IfcFan", Layout::DistributionElement, concat!("CENTRIFUGALAIRFOIL CENTRIFUGALBACKWARDINCLINEDCURVED CENTRIFUGALFORWARDCURVED CENTRIFUGALRADIAL ", "PROPELLORAXIAL TUBEAXIAL VANEAXIAL USERDEFINED NOTDEFINED")),
    cls("IfcPipeSegment", Layout::DistributionElement, "CULVERT FLEXIBLESEGMENT GUTTER RIGIDSEGMENT SPOOL USERDEFINED NOTDEFINED"),
    cls("IfcPipeFitting", Layout::DistributionElement, "BEND CONNECTOR ENTRY EXIT JUNCTION OBSTRUCTION TRANSITION USERDEFINED NOTDEFINED"),
    cls("IfcDamper", Layout::DistributionElement, concat!("BACKDRAFTDAMPER BALANCINGDAMPER BLASTDAMPER CONTROLDAMPER FIREDAMPER FIRESMOKEDAMPER ", "FUMEHOODEXHAUST GRAVITYDAMPER GRAVITYRELIEFDAMPER RELIEFDAMPER SMOKEDAMPER USERDEFINED ", "NOTDEFINED")),
    cls("IfcAirTerminalBox", Layout::DistributionElement, concat!("CONSTANTFLOW VARIABLEFLOWPRESSUREDEPENDANT VARIABLEFLOWPRESSUREINDEPENDANT USERDEFINED ", "NOTDEFINED")),
    cls("IfcCoil", Layout::DistributionElement, concat!("DXCOOLINGCOIL ELECTRICHEATINGCOIL GASHEATINGCOIL HYDRONICCOIL STEAMHEATINGCOIL WATERCOOLINGCOIL ", "WATERHEATINGCOIL USERDEFINED NOTDEFINED")),
    cls("IfcBoiler", Layout::DistributionElement, "STEAM WATER USERDEFINED NOTDEFINED"),
    cls("IfcBurner", Layout::DistributionElement, "USERDEFINED NOTDEFINED"),
    cls("IfcTubeBundle", Layout::DistributionElement, "FINNED USERDEFINED NOTDEFINED"),
    cls("IfcPump", Layout::DistributionElement, concat!("CIRCULATOR ENDSUCTION SPLITCASE SUBMERSIBLEPUMP SUMPPUMP VERTICALINLINE VERTICALTURBINE ", "USERDEFINED NOTDEFINED")),
    cls("IfcChiller", Layout::DistributionElement, "AIRCOOLED HEATRECOVERY WATERCOOLED USERDEFINED NOTDEFINED"),
    cls("IfcHeatExchanger", Layout::DistributionElement, "PLATE SHELLANDTUBE TURNOUTHEATING USERDEFINED NOTDEFINED"),
    cls("IfcUnitaryEquipment", Layout::DistributionElement, "AIRCONDITIONINGUNIT AIRHANDLER DEHUMIDIFIER ROOFTOPUNIT SPLITSYSTEM USERDEFINED NOTDEFINED"),
    cls("IfcAirToAirHeatRecovery", Layout::DistributionElement, concat!("FIXEDPLATECOUNTERFLOWEXCHANGER FIXEDPLATECROSSFLOWEXCHANGER FIXEDPLATEPARALLELFLOWEXCHANGER ", "HEATPIPE ROTARYWHEEL RUNAROUNDCOILLOOP THERMOSIPHONCOILTYPEHEATEXCHANGERS ", "THERMOSIPHONSEALEDTUBEHEATEXCHANGERS TWINTOWERENTHALPYRECOVERYLOOPS USERDEFINED NOTDEFINED")),
    cls("IfcFlowMeter", Layout::DistributionElement, "ENERGYMETER GASMETER OILMETER WATERMETER USERDEFINED NOTDEFINED"),
    cls("IfcValve", Layout::DistributionElement, concat!("AIRRELEASE ANTIVACUUM CHANGEOVER CHECK COMMISSIONING DIVERTING DOUBLECHECK DOUBLEREGULATING ", "DRAWOFFCOCK FAUCET FLUSHING GASCOCK GASTAP ISOLATING MIXING PRESSUREREDUCING PRESSURERELIEF ", "REGULATING SAFETYCUTOFF STEAMTRAP STOPCOCK USERDEFINED NOTDEFINED")),
    cls("IfcFilter", Layout::DistributionElement, concat!("AIRPARTICLEFILTER COMPRESSEDAIRFILTER ODORFILTER OILFILTER STRAINER WATERFILTER USERDEFINED ", "NOTDEFINED")),
    cls("IfcHumidifier", Layout::DistributionElement, concat!("ADIABATICAIRWASHER ADIABATICATOMIZING ADIABATICCOMPRESSEDAIRNOZZLE ADIABATICPAN ", "ADIABATICRIGIDMEDIA ADIABATICULTRASONIC ADIABATICWETTEDELEMENT ASSISTEDBUTANE ASSISTEDELECTRIC ", "ASSISTEDNATURALGAS ASSISTEDPROPANE ASSISTEDSTEAM STEAMINJECTION USERDEFINED NOTDEFINED")),
    cls("IfcSensor", Layout::DistributionElement, concat!("CO2SENSOR CONDUCTANCESENSOR CONTACTSENSOR COSENSOR EARTHQUAKESENSOR FIRESENSOR FLOWSENSOR ", "FOREIGNOBJECTDETECTIONSENSOR FROSTSENSOR GASSENSOR HEATSENSOR HUMIDITYSENSOR IDENTIFIERSENSOR ", "IONCONCENTRATIONSENSOR LEVELSENSOR LIGHTSENSOR MOISTURESENSOR MOVEMENTSENSOR OBSTACLESENSOR ", "PHSENSOR PRESSURESENSOR RADIATIONSENSOR RADIOACTIVITYSENSOR RAINSENSOR SMOKESENSOR ", "SNOWDEPTHSENSOR SOUNDSENSOR TEMPERATURESENSOR TRAINSENSOR TURNOUTCLOSURESENSOR WHEELSENSOR ", "WINDSENSOR USERDEFINED NOTDEFINED")),
    cls("IfcSpaceHeater", Layout::DistributionElement, "CONVECTOR RADIATOR USERDEFINED NOTDEFINED"),
    cls("IfcDoor", Layout::Door, "BOOM_BARRIER DOOR GATE TRAPDOOR TURNSTILE USERDEFINED NOTDEFINED"),
    cls("IfcWindow", Layout::Window, "LIGHTDOME SKYLIGHT WINDOW USERDEFINED NOTDEFINED"),
    cls("IfcElementAssembly", Layout::Assembly, concat!("ABUTMENT ACCESSORY_ASSEMBLY ARCH BEAM_GRID BRACED_FRAME CROSS_BRACING DECK DILATATIONPANEL ", "ENTRANCEWORKS GIRDER GRID MAST PIER PYLON RAIL_MECHANICAL_EQUIPMENT_ASSEMBLY REINFORCEMENT_UNIT ", "RIGID_FRAME SHELTER SIGNALASSEMBLY SLAB_FIELD SUMPBUSTER SUPPORTINGASSEMBLY SUSPENSIONASSEMBLY ", "TRACKPANEL TRACTION_SWITCHING_ASSEMBLY TRAFFIC_CALMING_DEVICE TRUSS TURNOUTPANEL USERDEFINED ", "NOTDEFINED")),
    cls("IfcDistributionPort", Layout::Port, "CABLE CABLECARRIER DUCT PIPE WIRELESS USERDEFINED NOTDEFINED"),
    cls("IfcSite", Layout::Site, ""),
    cls("IfcBuilding", Layout::Building, ""),
    cls("IfcBuildingStorey", Layout::Storey, ""),
    cls("IfcSpace", Layout::Space, "BERTH EXTERNAL GFA INTERNAL PARKING SPACE USERDEFINED NOTDEFINED"),
    cls("IfcSpatialZone", Layout::SpatialZone, concat!("CONSTRUCTION FIRESAFETY INTERFERENCE LIGHTING OCCUPANCY RESERVATION SECURITY THERMAL TRANSPORT ", "VENTILATION USERDEFINED NOTDEFINED")),
    cls("IfcExternalSpatialElement", Layout::SpatialZone, "EXTERNAL EXTERNAL_EARTH EXTERNAL_FIRE EXTERNAL_WATER USERDEFINED NOTDEFINED"),
    cls("IfcGroup", Layout::Group, ""),
    cls("IfcSystem", Layout::Group, ""),
    extended("IfcZone", Layout::ExtendedGroup, "", &[ExtendedField::LongName]),
    cls("IfcDistributionSystem", Layout::DistributionSystem, concat!("AIRCONDITIONING AUDIOVISUAL CATENARY_SYSTEM CHEMICAL CHILLEDWATER COMMUNICATION COMPRESSEDAIR ", "CONDENSERWATER CONTROL CONVEYING DATA DISPOSAL DOMESTICCOLDWATER DOMESTICHOTWATER DRAINAGE ", "EARTHING ELECTRICAL ELECTROACOUSTIC EXHAUST FIREPROTECTION FIXEDTRANSMISSIONNETWORK FUEL GAS ", "HAZARDOUS HEATING LIGHTING LIGHTNINGPROTECTION MOBILENETWORK MONITORINGSYSTEM ", "MUNICIPALSOLIDWASTE OIL OPERATIONAL OPERATIONALTELEPHONYSYSTEM OVERHEAD_CONTACTLINE_SYSTEM ", "POWERGENERATION RAINWATER REFRIGERATION RETURN_CIRCUIT SECURITY SEWAGE SIGNAL STORMWATER ", "TELEPHONE TV VACUUM VENT VENTILATION WASTEWATER WATERSUPPLY USERDEFINED NOTDEFINED")),
    cls("IfcDistributionCircuit", Layout::DistributionSystem, concat!("AIRCONDITIONING AUDIOVISUAL CATENARY_SYSTEM CHEMICAL CHILLEDWATER COMMUNICATION COMPRESSEDAIR ", "CONDENSERWATER CONTROL CONVEYING DATA DISPOSAL DOMESTICCOLDWATER DOMESTICHOTWATER DRAINAGE ", "EARTHING ELECTRICAL ELECTROACOUSTIC EXHAUST FIREPROTECTION FIXEDTRANSMISSIONNETWORK FUEL GAS ", "HAZARDOUS HEATING LIGHTING LIGHTNINGPROTECTION MOBILENETWORK MONITORINGSYSTEM ", "MUNICIPALSOLIDWASTE OIL OPERATIONAL OPERATIONALTELEPHONYSYSTEM OVERHEAD_CONTACTLINE_SYSTEM ", "POWERGENERATION RAINWATER REFRIGERATION RETURN_CIRCUIT SECURITY SEWAGE SIGNAL STORMWATER ", "TELEPHONE TV VACUUM VENT VENTILATION WASTEWATER WATERSUPPLY USERDEFINED NOTDEFINED")),
];

const DOOR_OPERATION: &str = concat!("DOUBLE_DOOR_DOUBLE_SWING DOUBLE_DOOR_FOLDING DOUBLE_DOOR_LIFTING_VERTICAL ", "DOUBLE_DOOR_SINGLE_SWING DOUBLE_DOOR_SINGLE_SWING_OPPOSITE_LEFT ", "DOUBLE_DOOR_SINGLE_SWING_OPPOSITE_RIGHT DOUBLE_DOOR_SLIDING DOUBLE_SWING_LEFT DOUBLE_SWING_RIGHT ", "FOLDING_TO_LEFT FOLDING_TO_RIGHT LIFTING_HORIZONTAL LIFTING_VERTICAL_LEFT LIFTING_VERTICAL_RIGHT ", "REVOLVING REVOLVING_VERTICAL ROLLINGUP SINGLE_SWING_LEFT SINGLE_SWING_RIGHT SLIDING_TO_LEFT ", "SLIDING_TO_RIGHT SWING_FIXED_LEFT SWING_FIXED_RIGHT USERDEFINED NOTDEFINED");
const WINDOW_PARTITIONING: &str = concat!(
    "DOUBLE_PANEL_HORIZONTAL DOUBLE_PANEL_VERTICAL SINGLE_PANEL TRIPLE_PANEL_BOTTOM ",
    "TRIPLE_PANEL_HORIZONTAL TRIPLE_PANEL_LEFT TRIPLE_PANEL_RIGHT TRIPLE_PANEL_TOP ",
    "TRIPLE_PANEL_VERTICAL USERDEFINED NOTDEFINED"
);
const ASSEMBLY_PLACE: &str = "FACTORY SITE NOTDEFINED";
const COMPOSITION_TYPE: &str = "COMPLEX ELEMENT PARTIAL";
const PORT_FLOW: &str = "SINK SOURCE SOURCEANDSINK NOTDEFINED";
const PORT_SYSTEM: &str = concat!("AIRCONDITIONING AUDIOVISUAL CATENARY_SYSTEM CHEMICAL CHILLEDWATER COMMUNICATION COMPRESSEDAIR ", "CONDENSERWATER CONTROL CONVEYING DATA DISPOSAL DOMESTICCOLDWATER DOMESTICHOTWATER DRAINAGE ", "EARTHING ELECTRICAL ELECTROACOUSTIC EXHAUST FIREPROTECTION FIXEDTRANSMISSIONNETWORK FUEL GAS ", "HAZARDOUS HEATING LIGHTING LIGHTNINGPROTECTION MOBILENETWORK MONITORINGSYSTEM ", "MUNICIPALSOLIDWASTE OIL OPERATIONAL OPERATIONALTELEPHONYSYSTEM OVERHEAD_CONTACTLINE_SYSTEM ", "POWERGENERATION RAINWATER REFRIGERATION RETURN_CIRCUIT SECURITY SEWAGE SIGNAL STORMWATER ", "TELEPHONE TV VACUUM VENT VENTILATION WASTEWATER WATERSUPPLY USERDEFINED NOTDEFINED");

pub(crate) fn lookup(name: &str) -> Result<&'static Class, ExportError> {
    CLASSES
        .iter()
        .chain(expanded::CLASSES)
        .find(|class| class.name == name)
        .ok_or_else(|| {
            ExportError::Manifest(format!("unsupported IFC4X3_ADD2 occurrence class '{name}'"))
        })
}

pub(crate) fn is_spatial_structure(class: &str) -> bool {
    lookup(class).is_ok_and(Class::is_spatial_structure)
}

pub(crate) fn is_spatial(class: &str) -> bool {
    lookup(class).is_ok_and(Class::is_spatial_element)
}

impl Class {
    pub(crate) fn is_spatial_structure(&self) -> bool {
        matches!(
            self.layout,
            Layout::Site
                | Layout::Building
                | Layout::Storey
                | Layout::Space
                | Layout::ExtendedSpatialStructure
        )
    }

    pub(crate) fn is_spatial_element(&self) -> bool {
        self.is_spatial_structure() || self.layout == Layout::SpatialZone
    }

    pub(crate) fn is_group(&self) -> bool {
        matches!(
            self.layout,
            Layout::Group | Layout::DistributionSystem | Layout::ExtendedGroup
        )
    }

    pub(crate) fn is_distribution_element(&self) -> bool {
        matches!(
            self.layout,
            Layout::DistributionElement | Layout::ExtendedDistributionElement
        )
    }

    pub(crate) fn is_port(&self) -> bool {
        self.layout == Layout::Port
    }

    pub(crate) fn is_element(&self) -> bool {
        self.is_distribution_element()
            || matches!(
                self.layout,
                Layout::Element
                    | Layout::Door
                    | Layout::Window
                    | Layout::Assembly
                    | Layout::ExtendedElement
            )
    }

    pub(crate) fn predefined(&self, value: Option<&str>) -> Result<String, ExportError> {
        enum_token(self.name, "PredefinedType", value, self.predefined)
    }

    fn authored_fields(&self) -> impl Iterator<Item = Attribute> + '_ {
        let legacy: &[Attribute] = match self.layout {
            Layout::Site => &[LAND_TITLE_NUMBER],
            Layout::Building => &[ELEVATION_OF_REF_HEIGHT, ELEVATION_OF_TERRAIN],
            Layout::Space => &[ELEVATION_WITH_FLOORING],
            _ => &[],
        };
        legacy
            .iter()
            .copied()
            .chain(self.fields.iter().filter_map(|field| {
                if let ExtendedField::Attribute(attribute) = field {
                    Some(*attribute)
                } else {
                    None
                }
            }))
    }

    fn has_long_name(&self) -> bool {
        self.is_spatial_element()
            || self.layout == Layout::DistributionSystem
            || self
                .fields
                .iter()
                .any(|field| matches!(field, ExtendedField::LongName))
    }
}

fn err(class: &str, detail: impl std::fmt::Display) -> ExportError {
    ExportError::Manifest(format!("{class}: {detail}"))
}

fn unknown_field(class: &str, key: &str) -> ExportError {
    err(
        class,
        format!("attributes.{key}: no supported authored IFC attribute on this class"),
    )
}

fn number(value: &Value) -> Option<f64> {
    let value_f64 = value.as_f64()?;
    // Prevent integer-to-real conversion from silently dropping integer bits.
    let exact = match (value.as_i64(), value.as_u64()) {
        (Some(integer), _) => value_f64 as i128 == i128::from(integer),
        (_, Some(integer)) => value_f64 as u128 == u128::from(integer),
        _ => true,
    };
    (exact && value_f64.is_finite()).then_some(value_f64)
}

fn encode_attribute(
    class: &str,
    attribute: Attribute,
    attrs: &BTreeMap<String, Value>,
    model_scale: f64,
) -> Result<String, ExportError> {
    let name = format!("attributes.{}", attribute.name);
    let wrong = |expected| err(class, format!("{name}: expected {expected}"));
    let Some(value) = attrs.get(attribute.name).filter(|v| !v.is_null()) else {
        return if attribute.required {
            Err(err(class, format!("{name}: required by IFC4X3_ADD2")))
        } else {
            Ok("$".into())
        };
    };
    match attribute.value_type {
        ValueType::Integer => value
            .as_i64()
            .map(|v| v.to_string())
            .or_else(|| value.as_u64().map(|v| v.to_string()))
            .ok_or_else(|| wrong("an IFC integer")),
        ValueType::Label => value
            .as_str()
            .filter(|v| v.chars().count() <= 255)
            .map(|v| Quoted(v).to_string())
            .ok_or_else(|| wrong("an IFC label of at most 255 characters")),
        ValueType::Enum(values) => {
            let value = value
                .as_str()
                .ok_or_else(|| wrong("an exact IFC enum label"))?;
            enum_token(class, &name, Some(value), values)
        }
        ValueType::BendingParameters => {
            let sequence = value
                .as_array()
                .filter(|items| !items.is_empty())
                .ok_or_else(|| wrong("a nonempty bending-parameter list"))?;
            let mut items = Vec::with_capacity(sequence.len());
            for (index, item) in sequence.iter().enumerate() {
                let expected = || {
                    err(class, format!(
                    "{name}[{index}]: expected one numeric `length` (scene units) or `angle` (radians)"
                ))
                };
                let object = item
                    .as_object()
                    .filter(|object| object.len() == 1)
                    .ok_or_else(expected)?;
                let (token, value) = if let Some(value) = object.get("length") {
                    (
                        "IFCLENGTHMEASURE",
                        number(value).ok_or_else(expected)? * model_scale,
                    )
                } else if let Some(value) = object.get("angle") {
                    ("IFCPLANEANGLEMEASURE", number(value).ok_or_else(expected)?)
                } else {
                    return Err(expected());
                };
                if !value.is_finite() {
                    return Err(expected());
                }
                items.push(format!("{token}({})", Real(value)));
            }
            Ok(format!("({})", items.join(",")))
        }
        kind => {
            let value =
                number(value).ok_or_else(|| wrong("a finite, representable IFC measure"))?;
            let value = match kind {
                ValueType::Length | ValueType::PositiveLength => value * model_scale,
                // These IFC project units remain m², N and Pa, independent of
                // the Sculta scene's length unit.
                _ => value,
            };
            if !value.is_finite() {
                return Err(wrong("a finite measure after unit conversion"));
            }
            if matches!(kind, ValueType::PositiveLength) && value <= 0.0 {
                return Err(wrong("a positive IFC length"));
            }
            if matches!(kind, ValueType::Ratio) && !(0.0..=1.0).contains(&value) {
                return Err(wrong("an IFC normalised ratio in [0, 1]"));
            }
            Ok(Real(value).to_string())
        }
    }
}

fn enum_token(
    class: &str,
    name: &str,
    value: Option<&str>,
    allowed: &str,
) -> Result<String, ExportError> {
    match value {
        None => Ok("$".into()),
        Some(value) => allowed
            .split_ascii_whitespace()
            .find(|entry| *entry == value)
            .map(|entry| format!(".{entry}."))
            .ok_or_else(|| err(class, format!("invalid {name} '{value}' for IFC4X3_ADD2"))),
    }
}

fn length(
    class: &str,
    name: &str,
    value: Option<f64>,
    scale: f64,
    positive: bool,
) -> Result<String, ExportError> {
    match value {
        None => Ok("$".into()),
        Some(value) => {
            let scaled = value * scale;
            if !scaled.is_finite() || (positive && scaled <= 0.0) {
                return Err(err(class, format!("invalid {name} length: {value}")));
            }
            Ok(Real(scaled).to_string())
        }
    }
}

fn angle(class: &str, name: &str, value: Option<&[i32]>) -> Result<String, ExportError> {
    let Some(value) = value else {
        return Ok("$".into());
    };
    let components_are_valid = (3..=4).contains(&value.len())
        && value[1].unsigned_abs() < 60
        && value[2].unsigned_abs() < 60
        && (value.len() == 3 || value[3].unsigned_abs() < 1_000_000)
        && (value.iter().all(|n| *n >= 0) || value.iter().all(|n| *n <= 0));
    if !components_are_valid {
        return Err(err(class, format!("invalid {name} compound-plane angle")));
    }
    let components = value
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",");
    Ok(format!("({components})"))
}

fn custom_label(
    class: &str,
    name: &str,
    value: Option<&str>,
    enum_value: Option<&str>,
) -> Result<String, ExportError> {
    if value.is_some() && enum_value != Some("USERDEFINED") {
        return Err(err(
            class,
            format!("{name} requires its enum to be USERDEFINED"),
        ));
    }
    Ok(optional_text(value))
}

/// Write a typed occurrence using the project length scale, leaving absent
/// optional values unset. ObjectPlacement and Representation IDs are managed
/// outside this module; the scene geometry is not modified here.
pub(crate) fn write(
    out: &mut Writer,
    data: Option<&ObjectData>,
    guid: &str,
    fallback_name: Option<&str>,
    placement: Option<Id>,
    representation: Option<Id>,
    model_scale: f64,
) -> Result<Id, ExportError> {
    let empty = ObjectData::default();
    let data = data.unwrap_or(&empty);
    let class = lookup(
        data.ifc_class
            .as_deref()
            .unwrap_or("IfcBuildingElementProxy"),
    )?;
    let name = data.name.as_deref().or(fallback_name);
    let predefined = class.predefined(data.predefined_type.as_deref())?;
    if class.name == "IfcBuildingElementProxy" && name.is_none() {
        return Err(err(class.name, "Name required by HasObjectName"));
    }
    if !class.is_port()
        && !matches!(class.name, "IfcReferent" | "IfcAnnotation" | "IfcGrid")
        && data.predefined_type.as_deref() == Some("USERDEFINED")
        && !matches!(data.object_type.as_deref(), Some(s) if !s.is_empty())
    {
        return Err(err(
            class.name,
            "PredefinedType USERDEFINED requires ObjectType",
        ));
    }
    if class.is_group() && (placement.is_some() || representation.is_some()) {
        return Err(err(
            class.name,
            "an IFC group/system has no placement or shape; source geometry would be lost",
        ));
    }
    if matches!(class.name, "IfcReferent" | "IfcGrid") && placement.is_none() {
        return Err(err(
            class.name,
            "ObjectPlacement required by IfcPositioningElement.HasPlacement",
        ));
    }
    if !class.is_group() && representation.is_some() && placement.is_none() {
        return Err(err(
            class.name,
            "shape representation requires ObjectPlacement",
        ));
    }
    if data.long_name.is_some() && !class.has_long_name() {
        return Err(err(
            class.name,
            "LongName is not a field of this occurrence",
        ));
    }
    if data.tag.is_some() && !class.is_element() {
        return Err(err(class.name, "Tag is not a field of this occurrence"));
    }
    for key in data.attributes.keys() {
        if !class.authored_fields().any(|field| field.name == key) {
            return Err(unknown_field(class.name, key));
        }
    }
    let encode = |attribute| encode_attribute(class.name, attribute, &data.attributes, model_scale);

    let mut args = vec![
        Quoted(guid).to_string(),
        "$".into(),
        optional_text(name),
        optional_text(data.description.as_deref()),
        optional_text(data.object_type.as_deref()),
    ];
    if !class.is_group() {
        args.extend([optional_id(placement), optional_id(representation)]);
    }
    let tag = optional_text(data.tag.as_deref());
    let long = optional_text(data.long_name.as_deref());
    let (class_name, layout) = (class.name, class.layout);
    let only = |given: bool, valid: bool, field: &str| {
        if given && !valid {
            Err(err(
                class_name,
                format!("{field} is not a field of this occurrence"),
            ))
        } else {
            Ok(())
        }
    };
    only(
        data.overall_height.is_some() || data.overall_width.is_some(),
        matches!(layout, Layout::Door | Layout::Window),
        "OverallHeight/OverallWidth",
    )?;
    only(
        data.door_operation_type.is_some() || data.user_defined_operation_type.is_some(),
        layout == Layout::Door,
        "OperationType/UserDefinedOperationType",
    )?;
    only(
        data.window_partitioning_type.is_some() || data.user_defined_partitioning_type.is_some(),
        layout == Layout::Window,
        "PartitioningType/UserDefinedPartitioningType",
    )?;
    only(
        data.assembly_place.is_some(),
        layout == Layout::Assembly,
        "AssemblyPlace",
    )?;
    only(
        data.port_flow_direction.is_some() || data.port_system_type.is_some(),
        layout == Layout::Port,
        "FlowDirection/SystemType",
    )?;
    only(
        data.ref_latitude.is_some() || data.ref_longitude.is_some() || data.ref_elevation.is_some(),
        layout == Layout::Site,
        "RefLatitude/RefLongitude/RefElevation",
    )?;
    only(
        data.composition_type.is_some(),
        class.is_spatial_structure(),
        "CompositionType",
    )?;
    only(
        data.elevation.is_some(),
        layout == Layout::Storey,
        "Elevation",
    )?;
    let composition = enum_token(
        class_name,
        "CompositionType",
        data.composition_type.as_deref(),
        COMPOSITION_TYPE,
    )?;
    match layout {
        Layout::Element | Layout::DistributionElement => args.extend([tag, predefined]),
        Layout::Door | Layout::Window => {
            let height = length(
                class_name,
                "OverallHeight",
                data.overall_height,
                model_scale,
                true,
            )?;
            let width = length(
                class_name,
                "OverallWidth",
                data.overall_width,
                model_scale,
                true,
            )?;
            let (field, enum_value, options, user_field, custom) = if layout == Layout::Door {
                (
                    "OperationType",
                    data.door_operation_type.as_deref(),
                    DOOR_OPERATION,
                    "UserDefinedOperationType",
                    data.user_defined_operation_type.as_deref(),
                )
            } else {
                (
                    "PartitioningType",
                    data.window_partitioning_type.as_deref(),
                    WINDOW_PARTITIONING,
                    "UserDefinedPartitioningType",
                    data.user_defined_partitioning_type.as_deref(),
                )
            };
            let operation = enum_token(class_name, field, enum_value, options)?;
            let label = custom_label(class_name, user_field, custom, enum_value)?;
            args.extend([tag, height, width, predefined, operation, label]);
        }
        Layout::Assembly => args.extend([
            tag,
            enum_token(
                class_name,
                "AssemblyPlace",
                data.assembly_place.as_deref(),
                ASSEMBLY_PLACE,
            )?,
            predefined,
        ]),
        Layout::Port => args.extend([
            enum_token(
                class_name,
                "FlowDirection",
                data.port_flow_direction.as_deref(),
                PORT_FLOW,
            )?,
            predefined,
            enum_token(
                class_name,
                "SystemType",
                data.port_system_type.as_deref(),
                PORT_SYSTEM,
            )?,
        ]),
        Layout::Site => args.extend([
            long,
            composition,
            angle(class_name, "RefLatitude", data.ref_latitude.as_deref())?,
            angle(class_name, "RefLongitude", data.ref_longitude.as_deref())?,
            length(
                class_name,
                "RefElevation",
                data.ref_elevation,
                model_scale,
                false,
            )?,
            encode(LAND_TITLE_NUMBER)?,
            "$".into(),
        ]),
        Layout::Building => args.extend([
            long,
            composition,
            encode(ELEVATION_OF_REF_HEIGHT)?,
            encode(ELEVATION_OF_TERRAIN)?,
            "$".into(),
        ]),
        Layout::Storey => args.extend([
            long,
            composition,
            length(class_name, "Elevation", data.elevation, model_scale, false)?,
        ]),
        Layout::Space => args.extend([
            long,
            composition,
            predefined,
            encode(ELEVATION_WITH_FLOORING)?,
        ]),
        Layout::SpatialZone | Layout::DistributionSystem => args.extend([long, predefined]),
        Layout::Grid => {
            let axes = data
                .grid_axes
                .as_ref()
                .ok_or_else(|| err(class_name, "grid_axes needs authored U and V axis lists"))?;
            let u = grid_axis_list(out, &axes.u, model_scale, "u")?;
            let v = grid_axis_list(out, &axes.v, model_scale, "v")?;
            let w = axes
                .w
                .as_deref()
                .map(|axes| grid_axis_list(out, axes, model_scale, "w"))
                .transpose()?;
            args.extend([u, v, w.unwrap_or_else(|| "$".into()), predefined]);
        }
        Layout::Group => {}
        Layout::ExtendedElement
        | Layout::ExtendedDistributionElement
        | Layout::ExtendedSpatialStructure
        | Layout::ExtendedGroup
        | Layout::ExtendedProduct => {
            for field in class.fields {
                args.push(match field {
                    ExtendedField::LongName => long.clone(),
                    ExtendedField::Composition => composition.clone(),
                    ExtendedField::Tag => tag.clone(),
                    ExtendedField::Predefined => predefined.clone(),
                    ExtendedField::Attribute(attribute) => encode(*attribute)?,
                });
            }
        }
    }
    Ok(out.entity(&class.name.to_ascii_uppercase(), args.join(",")))
}

fn grid_axis_list(
    out: &mut Writer,
    axes: &[GridAxisData],
    scale: f64,
    group: &str,
) -> Result<String, ExportError> {
    let mut list_ids = Vec::with_capacity(axes.len());
    for (i, axis) in axes.iter().enumerate() {
        let points = axis
            .points
            .iter()
            .enumerate()
            .map(|(j, point)| {
                let args = crate::wide_curves::coordinate_args(point, scale).map_err(|why| {
                    err(
                        "IfcGrid",
                        format_args!("grid_axes.{group}[{i}].points[{j}]: {why}"),
                    )
                })?;
                Ok(out.entity("IFCCARTESIANPOINT", args))
            })
            .collect::<Result<Vec<_>, ExportError>>()?;
        let curve = out.entity("IFCPOLYLINE", list(&points));
        let sense = if axis.same_sense { ".T." } else { ".F." };
        list_ids.push(out.entity(
            "IFCGRIDAXIS",
            format_args!(
                "{},{curve},{sense}",
                optional_text(axis.axis_tag.as_deref())
            ),
        ));
    }
    Ok(list(&list_ids))
}

#[cfg(test)]
mod tests {
    use super::{is_spatial, is_spatial_structure, lookup, reusable_type_spec, write, CLASSES};
    use crate::{model_data::ObjectData, spf::Writer};
    use serde_json::json;
    use std::collections::{BTreeMap, BTreeSet};

    const GUID: &str = "0000000000000000000035";

    fn object(class: &str) -> ObjectData {
        ObjectData {
            ifc_class: Some(class.into()),
            ..Default::default()
        }
    }

    fn emit(data: &ObjectData, scale: f64) -> String {
        let mut writer = Writer::new();
        let _id = write(
            &mut writer,
            Some(data),
            GUID,
            Some("part"),
            None,
            None,
            scale,
        )
        .expect("write supported occurrence");
        writer
            .finish()
            .lines()
            .find(|line| line.starts_with("#1="))
            .expect("first STEP data record")
            .to_owned()
    }

    #[test]
    fn supported_occurrence_signatures_match_pinned_ifc4x3_add2_counts() {
        let mut seen = BTreeSet::new();
        for class in CLASSES {
            assert!(seen.insert(class.name));
            let out = emit(&object(class.name), 1.0);
            let (_, rest) = out.split_once('(').expect("STEP argument list");
            let count = rest
                .strip_suffix(");")
                .expect("STEP record terminator")
                .split(',')
                .count();
            let expected = match class.name {
                "IfcGroup" | "IfcSystem" => 5,
                "IfcZone" => 6,
                "IfcDistributionSystem" | "IfcDistributionCircuit" => 7,
                "IfcBuildingStorey" | "IfcDistributionPort" | "IfcElementAssembly" => 10,
                "IfcSpace" => 11,
                "IfcBuilding" => 12,
                "IfcDoor" | "IfcWindow" => 13,
                "IfcSite" => 14,
                _ => 9,
            };
            assert_eq!(count, expected, "{}: {out}", class.name);
            for item in class.predefined.split_ascii_whitespace() {
                assert_eq!(
                    class
                        .predefined(Some(item))
                        .expect("accepted exact IFC enum label"),
                    format!(".{item}."),
                    "{}: {item}",
                    class.name
                );
            }
        }
        assert!(is_spatial_structure("IfcSpace"));
        assert!(!is_spatial_structure("IfcSpatialZone"));
        assert!(is_spatial("IfcSpatialZone"));
        assert!(!is_spatial("IfcColumn"));
        assert!(lookup("IfcFan")
            .expect("supported distribution element")
            .is_distribution_element());
        assert!(lookup("IfcDistributionPort")
            .expect("supported distribution port")
            .is_port());
        assert!(lookup("IfcDistributionSystem")
            .expect("supported distribution system")
            .is_group());
    }

    #[test]
    fn safe_class_and_predefined_tokens_are_exact() {
        assert!(lookup("IFCWALL").is_err());
        assert!(lookup("IfcWall);#700=IFCSITE(").is_err());
        for v in ["RIGIDSEGMENT", "standard", "STANDARD).;"] {
            assert!(lookup("IfcWall")
                .expect("supported wall")
                .predefined(Some(v))
                .is_err());
        }
        let mut writer = Writer::new();
        let id = write(&mut writer, None, GUID, Some("p'a"), None, None, 1.0)
            .expect("emit untyped source occurrence");
        let text = writer.finish();
        assert!(text.contains(&format!(
            "{id}=IFCBUILDINGELEMENTPROXY('{GUID}',$,'p''a',$,$,$,$,$,$);"
        )));
    }

    #[test]
    fn authored_dimensions_labels_and_signed_angles_are_preserved() {
        let mut door = object("IfcDoor");
        door.overall_height = Some(2.0);
        door.overall_width = Some(1.0);
        door.predefined_type = Some("DOOR".into());
        door.door_operation_type = Some("USERDEFINED".into());
        door.user_defined_operation_type = Some("Left leaf, two hinges".into());
        door.tag = Some("Door R01".into());
        assert!(emit(&door, 0.3048)
            .ends_with("'Door R01',0.6096,0.3048,.DOOR.,.USERDEFINED.,'Left leaf, two hinges');"));
        door.user_defined_operation_type = None;
        assert!(emit(&door, 1.0).ends_with(".DOOR.,.USERDEFINED.,$);"));

        let mut site = object("IfcSite");
        site.ref_latitude = Some(vec![48, 7, 12, 123_456]);
        site.ref_longitude = Some(vec![0, -22, -50]);
        site.ref_elevation = Some(-2.0);
        assert!(emit(&site, 0.3048).ends_with("(48,7,12,123456),(0,-22,-50),-0.6096,$,$);"));

        let mut port = object("IfcDistributionPort");
        port.port_flow_direction = Some("SOURCE".into());
        port.predefined_type = Some("DUCT".into());
        port.port_system_type = Some("VENTILATION".into());
        assert!(emit(&port, 1.0).ends_with(".SOURCE.,.DUCT.,.VENTILATION.);"));
    }

    #[test]
    fn authored_data_that_cannot_be_encoded_is_not_silently_dropped() {
        let mut beam = object("IfcBeam");
        beam.overall_height = Some(2.0);
        let mut group = object("IfcGroup");
        group.tag = Some("not a group field".into());
        let mut window = object("IfcWindow");
        window.user_defined_partitioning_type = Some("requires USERDEFINED".into());
        let mut site = object("IfcSite");
        site.ref_longitude = Some(vec![-1, 21, 0]);
        for (data, error) in [
            (beam, "OverallHeight"),
            (group, "Tag"),
            (window, "UserDefinedPartitioningType"),
            (site, "RefLongitude"),
        ] {
            let mut writer = Writer::new();
            let result = write(
                &mut writer,
                Some(&data),
                GUID,
                Some("part"),
                None,
                None,
                1.0,
            );
            let error_text = match result {
                Ok(_) => panic!("expected an error for {error}"),
                Err(error) => error.to_string(),
            };
            assert!(error_text.contains(error), "{error_text}");
        }
    }

    #[test]
    fn generated_expansion_has_unique_occurrence_and_type_pairs() {
        let all: BTreeSet<_> = CLASSES.iter().map(|class| class.name).collect();
        let extra: BTreeSet<_> = super::expanded::CLASSES
            .iter()
            .map(|class| class.name)
            .collect();
        assert_eq!(extra.len(), super::expanded::CLASSES.len());
        assert_eq!(extra.len(), 79);
        assert!(all.is_disjoint(&extra));
        let types: BTreeSet<_> = super::expanded::TYPES.iter().map(|ty| ty.name).collect();
        assert_eq!(types.len(), super::expanded::TYPES.len());
        assert_eq!(types.len(), 64);
        for t in super::expanded::TYPES {
            let occurrence = lookup(t.occurrence).expect("supported type occurrence");
            assert!(occurrence.is_element());
            assert_eq!(t.predefined, !occurrence.predefined.is_empty());
        }
        let schema: serde_json::Value =
            serde_json::from_str(include_str!("../schema/wide-occurrences-v1.json"))
                .expect("published occurrence capability catalog");
        let known_occurrences = schema["occurrences"]
            .as_object()
            .expect("occurrence catalog");
        let known_types = schema["types"].as_object().expect("type catalog");
        let documented_occurrences: BTreeSet<_> = extra
            .iter()
            .copied()
            .chain(["IfcBuilding", "IfcFilter", "IfcHeatExchanger", "IfcSite", "IfcSpace"])
            .collect();
        assert_eq!(
            known_occurrences
                .keys()
                .map(String::as_str)
                .collect::<BTreeSet<_>>(),
            documented_occurrences,
        );
        let documented_types: BTreeSet<_> = types
            .iter()
            .copied()
            .chain(["IfcFilterType", "IfcHeatExchangerType"])
            .collect();
        assert_eq!(
            known_types
                .keys()
                .map(String::as_str)
                .collect::<BTreeSet<_>>(),
            documented_types,
        );
        let exchanger = lookup("IfcHeatExchanger").expect("supported heat exchanger");
        let labels: Vec<_> = exchanger.predefined.split_ascii_whitespace().collect();
        let ownership =
            super::type_binding_rule("IfcHeatExchanger").expect("heat exchanger ownership");
        assert_eq!(
            known_types[ownership.type_class],
            json!({
                "attributes": {},
                "occurrence": "IfcHeatExchanger",
                "predefined_type": {
                    "enum": labels,
                    "requiredInIfc": true,
                    "requiredInModelData": ownership.type_enum_required
                }
            })
        );
        assert_eq!(
            known_occurrences["IfcHeatExchanger"]["predefined_type"]["enum"],
            json!(labels)
        );
        for (name, entry) in known_occurrences {
            let class = lookup(name).expect("supported occurrence in catalog");
            let declared = entry["attributes"]
                .as_object()
                .expect("authored attribute catalog");
            let fields: Vec<_> = class.authored_fields().collect();
            assert_eq!(declared.len(), fields.len(), "{name}");
            for f in fields {
                assert_eq!(declared[f.name]["required"], f.required, "{name}");
                if let super::ValueType::Enum(values) = f.value_type {
                    let labels: Vec<_> = values.split_ascii_whitespace().collect();
                    assert_eq!(declared[f.name]["enum"], json!(labels), "{name}");
                }
            }
        }
        for t in super::expanded::TYPES {
            let declared = &known_types[t.name];
            assert_eq!(declared["occurrence"], t.occurrence);
            assert_eq!(
                declared["predefined_type"]["requiredInModelData"].as_bool() == Some(true),
                super::type_binding_rule(t.occurrence).is_some_and(|rule| rule.type_enum_required),
                "{}",
                t.name
            );
            assert_eq!(
                declared["attributes"]
                    .as_object()
                    .expect("type attribute catalog")
                    .len(),
                t.fields.len()
            );
            for f in t.fields {
                assert_eq!(
                    declared["attributes"][f.name]["required"], f.required,
                    "{}",
                    t.name
                );
            }
        }
    }

    #[test]
    fn reusable_type_attributes_preserve_dimensions_and_typed_bend_parameters() {
        let bolt = reusable_type_spec("IfcMechanicalFastenerType").expect("fastener type");
        assert_eq!(bolt.occurrence, "IfcMechanicalFastener");
        assert_eq!(
            bolt.tail(
                &BTreeMap::from([
                    ("NominalLength".into(), json!(2.0)),
                    ("NominalDiameter".into(), json!(0.5)),
                ]),
                0.3048
            )
            .expect("fastener lengths"),
            ["0.1524", "0.6096"]
        );
        let bar = reusable_type_spec("IfcReinforcingBarType").expect("rebar type");
        let fields = bar
            .tail(
                &BTreeMap::from([
                    ("NominalDiameter".into(), json!(1.0)),
                    ("BarSurface".into(), json!("TEXTURED")),
                    ("BendingShapeCode".into(), json!("S1")),
                    (
                        "BendingParameters".into(),
                        json!([{"length":2.0},{"angle":1.25}]),
                    ),
                ]),
                0.3048,
            )
            .expect("rebar dimensions");
        assert_eq!(
            fields,
            [
                "0.3048",
                "$",
                "$",
                ".TEXTURED.",
                "'S1'",
                "(IFCLENGTHMEASURE(0.6096),IFCPLANEANGLEMEASURE(1.25))"
            ]
        );
        let invalid = BTreeMap::from([(
            "BendingParameters".into(),
            json!([{"length":2.0,"angle":1.25}]),
        )]);
        let error = bar
            .tail(&invalid, 1.0)
            .expect_err("ambiguous IfcBendingParameterSelect");
        assert!(error
            .to_string()
            .contains("attributes.BendingParameters[0]"));
        let civil = reusable_type_spec("IfcCivilElementType").expect("civil type");
        assert!(!civil.predefined);
        assert!(civil
            .tail(&BTreeMap::new(), 1.0)
            .expect("no optional tail")
            .is_empty());
    }
}
