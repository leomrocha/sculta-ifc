//! Occurrence and reusable-type signatures for the expansion batch.
//!
//! Match the explicit attribute order and enumeration labels in the published
//! IFC4X3_ADD2 EXPRESS schema. Entries expose only representable authored fields.

use super::{
    attribute, extended, Class, ExtendedField, Layout, TypeSpec, ValueType, ASSEMBLY_PLACE,
};

const ACTUATOR_TYPE: &str = concat!(
    "ELECTRICACTUATOR HANDOPERATEDACTUATOR HYDRAULICACTUATOR ",
    "PNEUMATICACTUATOR THERMOSTATICACTUATOR USERDEFINED NOTDEFINED"
);
const FLOW_INSTRUMENT_TYPE: &str = concat!(
    "AMMETER COMBINED FREQUENCYMETER PHASEANGLEMETER POWERFACTORMETER PRESSUREGAUGE ",
    "THERMOMETER VOLTMETER VOLTMETER_PEAK VOLTMETER_RMS USERDEFINED NOTDEFINED"
);

const CONDENSER_TYPE: &str = concat!(
    "AIRCOOLED EVAPORATIVECOOLED WATERCOOLED WATERCOOLEDBRAZEDPLATE WATERCOOLEDSHELLCOIL ",
    "WATERCOOLEDSHELLTUBE WATERCOOLEDTUBEINTUBE USERDEFINED NOTDEFINED"
);

const COOLED_BEAM_TYPE: &str = "ACTIVE PASSIVE USERDEFINED NOTDEFINED";

const SOLAR_DEVICE_TYPE: &str = "SOLARCOLLECTOR SOLARPANEL USERDEFINED NOTDEFINED";

pub(super) const CLASSES: &[Class] = &[
    extended("IfcGrid", Layout::Grid, "IRREGULAR RADIAL RECTANGULAR TRIANGULAR USERDEFINED NOTDEFINED", &[]),
    extended(
        "IfcStairFlight", Layout::ExtendedElement, "CURVED FREEFORM SPIRAL STRAIGHT WINDER USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Attribute(attribute("NumberOfRisers", ValueType::Integer, false)),
            ExtendedField::Attribute(attribute("NumberOfTreads", ValueType::Integer, false)),
            ExtendedField::Attribute(attribute("RiserHeight", ValueType::PositiveLength, false)),
            ExtendedField::Attribute(attribute("TreadLength", ValueType::PositiveLength, false)),
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcBuildingElementPart", Layout::ExtendedElement, "APRON ARMOURUNIT INSULATION PRECASTPANEL SAFETYCAGE USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcStackTerminal", Layout::ExtendedDistributionElement, "BIRDCAGE COWL RAINWATERHOPPER USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcPile", Layout::ExtendedElement, "BORED COHESION DRIVEN FRICTION JETGROUTING SUPPORT USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
            ExtendedField::Attribute(attribute("ConstructionType", ValueType::Enum("CAST_IN_PLACE COMPOSITE PRECAST_CONCRETE PREFAB_STEEL USERDEFINED NOTDEFINED"), false)),
        ],
    ),
    extended(
        "IfcBearing", Layout::ExtendedElement, "CYLINDRICAL DISK ELASTOMERIC GUIDE POT ROCKER ROLLER SPHERICAL USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcTendon", Layout::ExtendedElement, "BAR COATED STRAND WIRE USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Attribute(attribute("SteelGrade", ValueType::Label, false)),
            ExtendedField::Predefined,
            ExtendedField::Attribute(attribute("NominalDiameter", ValueType::PositiveLength, false)),
            ExtendedField::Attribute(attribute("CrossSectionArea", ValueType::Area, false)),
            ExtendedField::Attribute(attribute("TensionForce", ValueType::Force, false)),
            ExtendedField::Attribute(attribute("PreStress", ValueType::Pressure, false)),
            ExtendedField::Attribute(attribute("FrictionCoefficient", ValueType::Ratio, false)),
            ExtendedField::Attribute(attribute("AnchorageSlip", ValueType::PositiveLength, false)),
            ExtendedField::Attribute(attribute("MinCurvatureRadius", ValueType::PositiveLength, false)),
        ],
    ),
    extended(
        "IfcTendonAnchor", Layout::ExtendedElement, "COUPLER FIXED_END TENSIONING_END USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Attribute(attribute("SteelGrade", ValueType::Label, false)),
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcReinforcingBar", Layout::ExtendedElement, "ANCHORING EDGE LIGATURE MAIN PUNCHING RING SHEAR SPACEBAR STUD USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Attribute(attribute("SteelGrade", ValueType::Label, false)),
            ExtendedField::Attribute(attribute("NominalDiameter", ValueType::PositiveLength, false)),
            ExtendedField::Attribute(attribute("CrossSectionArea", ValueType::Area, false)),
            ExtendedField::Attribute(attribute("BarLength", ValueType::PositiveLength, false)),
            ExtendedField::Predefined,
            ExtendedField::Attribute(attribute("BarSurface", ValueType::Enum("PLAIN TEXTURED"), false)),
        ],
    ),
    extended(
        "IfcReinforcingMesh", Layout::ExtendedElement, "USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Attribute(attribute("SteelGrade", ValueType::Label, false)),
            ExtendedField::Attribute(attribute("MeshLength", ValueType::PositiveLength, false)),
            ExtendedField::Attribute(attribute("MeshWidth", ValueType::PositiveLength, false)),
            ExtendedField::Attribute(attribute("LongitudinalBarNominalDiameter", ValueType::PositiveLength, false)),
            ExtendedField::Attribute(attribute("TransverseBarNominalDiameter", ValueType::PositiveLength, false)),
            ExtendedField::Attribute(attribute("LongitudinalBarCrossSectionArea", ValueType::Area, false)),
            ExtendedField::Attribute(attribute("TransverseBarCrossSectionArea", ValueType::Area, false)),
            ExtendedField::Attribute(attribute("LongitudinalBarSpacing", ValueType::PositiveLength, false)),
            ExtendedField::Attribute(attribute("TransverseBarSpacing", ValueType::PositiveLength, false)),
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcFastener", Layout::ExtendedElement, "GLUE MORTAR WELD USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcMechanicalFastener", Layout::ExtendedElement, concat!(
            "ANCHORBOLT BOLT CHAIN COUPLER DOWEL NAIL NAILPLATE RAILFASTENING RAILJOINT RIVET ROPE SCREW ",
            "SHEARCONNECTOR STAPLE STUDSHEARCONNECTOR USERDEFINED NOTDEFINED",
        ),
        &[
            ExtendedField::Tag,
            ExtendedField::Attribute(attribute("NominalDiameter", ValueType::PositiveLength, false)),
            ExtendedField::Attribute(attribute("NominalLength", ValueType::PositiveLength, false)),
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcPavement", Layout::ExtendedElement, "FLEXIBLE RIGID USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcKerb", Layout::ExtendedElement, "USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcCourse", Layout::ExtendedElement, "ARMOUR BALLASTBED CORE FILTER PAVEMENT PROTECTION USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcTrackElement", Layout::ExtendedElement, concat!(
            "BLOCKINGDEVICE DERAILER FROG HALF_SET_OF_BLADES SLEEPER SPEEDREGULATOR TRACKENDOFALIGNMENT ",
            "VEHICLESTOP USERDEFINED NOTDEFINED",
        ),
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcRail", Layout::ExtendedElement, "BLADE CHECKRAIL GUARDRAIL RACKRAIL RAIL STOCKRAIL USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcLightFixture", Layout::ExtendedDistributionElement, "DIRECTIONSOURCE POINTSOURCE SECURITYLIGHTING USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcLamp", Layout::ExtendedDistributionElement, concat!(
            "COMPACTFLUORESCENT FLUORESCENT HALOGEN HIGHPRESSUREMERCURY HIGHPRESSURESODIUM LED METALHALIDE ",
            "OLED TUNGSTENFILAMENT USERDEFINED NOTDEFINED",
        ),
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcElectricAppliance", Layout::ExtendedDistributionElement, concat!(
            "DISHWASHER ELECTRICCOOKER FREESTANDINGELECTRICHEATER FREESTANDINGFAN FREESTANDINGWATERCOOLER ",
            "FREESTANDINGWATERHEATER FREEZER FRIDGE_FREEZER HANDDRYER KITCHENMACHINE MICROWAVE PHOTOCOPIER ",
            "REFRIGERATOR TUMBLEDRYER VENDINGMACHINE WASHINGMACHINE USERDEFINED NOTDEFINED",
        ),
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcElectricDistributionBoard", Layout::ExtendedDistributionElement, "CONSUMERUNIT DISTRIBUTIONBOARD MOTORCONTROLCENTRE SWITCHBOARD USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcElectricFlowStorageDevice", Layout::ExtendedDistributionElement, concat!(
            "BATTERY CAPACITOR CAPACITORBANK COMPENSATOR HARMONICFILTER INDUCTOR INDUCTORBANK RECHARGER UPS ",
            "USERDEFINED NOTDEFINED",
        ),
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcElectricGenerator", Layout::ExtendedDistributionElement, "CHP ENGINEGENERATOR STANDALONE USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcElectricMotor", Layout::ExtendedDistributionElement, "DC INDUCTION POLYPHASE RELUCTANCESYNCHRONOUS SYNCHRONOUS USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcElectricTimeControl", Layout::ExtendedDistributionElement, "RELAY TIMECLOCK TIMEDELAY USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcActuator", Layout::ExtendedDistributionElement, ACTUATOR_TYPE,
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcFlowInstrument", Layout::ExtendedDistributionElement, FLOW_INSTRUMENT_TYPE,
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcOutlet", Layout::ExtendedDistributionElement, concat!(
            "AUDIOVISUALOUTLET COMMUNICATIONSOUTLET DATAOUTLET POWEROUTLET TELEPHONEOUTLET USERDEFINED ",
            "NOTDEFINED",
        ),
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcSwitchingDevice", Layout::ExtendedDistributionElement, concat!(
            "CONTACTOR DIMMERSWITCH EMERGENCYSTOP KEYPAD MOMENTARYSWITCH RELAY SELECTORSWITCH STARTER ",
            "START_AND_STOP_EQUIPMENT SWITCHDISCONNECTOR TOGGLESWITCH USERDEFINED NOTDEFINED",
        ),
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcProtectiveDevice", Layout::ExtendedDistributionElement, concat!(
            "ANTI_ARCING_DEVICE CIRCUITBREAKER EARTHINGSWITCH EARTHLEAKAGECIRCUITBREAKER FUSEDISCONNECTOR ",
            "RESIDUALCURRENTCIRCUITBREAKER RESIDUALCURRENTSWITCH SPARKGAP VARISTOR VOLTAGELIMITER ",
            "USERDEFINED NOTDEFINED",
        ),
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcProtectiveDeviceTrippingUnit", Layout::ExtendedDistributionElement, "ELECTROMAGNETIC ELECTRONIC RESIDUALCURRENT THERMAL USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcJunctionBox", Layout::ExtendedDistributionElement, "DATA POWER USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcCableCarrierFitting", Layout::ExtendedDistributionElement, "BEND CONNECTOR CROSS JUNCTION REDUCER TEE TRANSITION USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcCableCarrierSegment", Layout::ExtendedDistributionElement, concat!(
            "CABLEBRACKET CABLELADDERSEGMENT CABLETRAYSEGMENT CABLETRUNKINGSEGMENT CATENARYWIRE ",
            "CONDUITSEGMENT DROPPER USERDEFINED NOTDEFINED",
        ),
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcCableFitting", Layout::ExtendedDistributionElement, "CONNECTOR ENTRY EXIT FANOUT JUNCTION TRANSITION USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcCableSegment", Layout::ExtendedDistributionElement, concat!(
            "BUSBARSEGMENT CABLESEGMENT CONDUCTORSEGMENT CONTACTWIRESEGMENT CORESEGMENT FIBERSEGMENT ",
            "FIBERTUBE OPTICALCABLESEGMENT STITCHWIRE WIREPAIRSEGMENT USERDEFINED NOTDEFINED",
        ),
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcDuctSilencer", Layout::ExtendedDistributionElement, "FLATOVAL RECTANGULAR ROUND USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcCompressor", Layout::ExtendedDistributionElement, concat!(
            "BOOSTER DYNAMIC HERMETIC OPENTYPE RECIPROCATING ROLLINGPISTON ROTARY ROTARYVANE SCROLL ",
            "SEMIHERMETIC SINGLESCREW SINGLESTAGE TROCHOIDAL TWINSCREW WELDEDSHELLHERMETIC USERDEFINED ",
            "NOTDEFINED",
        ),
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcMotorConnection", Layout::ExtendedDistributionElement, "BELTDRIVE COUPLING DIRECTDRIVE USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcEngine", Layout::ExtendedDistributionElement, "EXTERNALCOMBUSTION INTERNALCOMBUSTION USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcSanitaryTerminal", Layout::ExtendedDistributionElement, concat!(
            "BATH BIDET CISTERN SANITARYFOUNTAIN SHOWER SINK TOILETPAN URINAL WASHHANDBASIN WCSEAT ",
            "USERDEFINED NOTDEFINED",
        ),
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcWasteTerminal", Layout::ExtendedDistributionElement, concat!(
            "FLOORTRAP FLOORWASTE GULLYSUMP GULLYTRAP ROOFDRAIN WASTEDISPOSALUNIT WASTETRAP USERDEFINED ",
            "NOTDEFINED",
        ),
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcLiquidTerminal", Layout::ExtendedDistributionElement, "HOSEREEL LOADINGARM USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcFireSuppressionTerminal", Layout::ExtendedDistributionElement, concat!(
            "BREECHINGINLET FIREHYDRANT FIREMONITOR HOSEREEL SPRINKLER SPRINKLERDEFLECTOR USERDEFINED ",
            "NOTDEFINED",
        ),
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcTransformer", Layout::ExtendedDistributionElement, "CHOPPER COMBINED CURRENT FREQUENCY INVERTER RECTIFIER VOLTAGE USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcDistributionChamberElement", Layout::ExtendedDistributionElement, concat!(
            "FORMEDDUCT INSPECTIONCHAMBER INSPECTIONPIT MANHOLE METERCHAMBER SUMP TRENCH VALVECHAMBER ",
            "USERDEFINED NOTDEFINED",
        ),
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcInterceptor", Layout::ExtendedDistributionElement, "CYCLONIC GREASE OIL PETROL USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcCondenser", Layout::ExtendedDistributionElement, CONDENSER_TYPE,
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcCooledBeam", Layout::ExtendedDistributionElement, COOLED_BEAM_TYPE,
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcSolarDevice", Layout::ExtendedDistributionElement, SOLAR_DEVICE_TYPE,
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcEvaporativeCooler", Layout::ExtendedDistributionElement, concat!(
            "DIRECTEVAPORATIVEAIRWASHER DIRECTEVAPORATIVEPACKAGEDROTARYAIRCOOLER ",
            "DIRECTEVAPORATIVERANDOMMEDIAAIRCOOLER DIRECTEVAPORATIVERIGIDMEDIAAIRCOOLER ",
            "DIRECTEVAPORATIVESLINGERSPACKAGEDAIRCOOLER INDIRECTDIRECTCOMBINATION ",
            "INDIRECTEVAPORATIVECOOLINGTOWERORCOILCOOLER INDIRECTEVAPORATIVEPACKAGEAIRCOOLER ",
            "INDIRECTEVAPORATIVEWETCOIL USERDEFINED NOTDEFINED",
        ),
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcEvaporator", Layout::ExtendedDistributionElement, concat!(
            "DIRECTEXPANSION DIRECTEXPANSIONBRAZEDPLATE DIRECTEXPANSIONSHELLANDTUBE ",
            "DIRECTEXPANSIONTUBEINTUBE FLOODEDSHELLANDTUBE SHELLANDCOIL USERDEFINED NOTDEFINED",
        ),
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcTank", Layout::ExtendedDistributionElement, concat!(
            "BASIN BREAKPRESSURE EXPANSION FEEDANDEXPANSION OILRETENTIONTRAY PRESSUREVESSEL STORAGE VESSEL ",
            "USERDEFINED NOTDEFINED",
        ),
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcVibrationDamper", Layout::ExtendedElement, "AXIAL_YIELD BENDING_YIELD FRICTION RUBBER SHEAR_YIELD VISCOUS USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcVibrationIsolator", Layout::ExtendedElement, "BASE COMPRESSION SPRING USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcBridge", Layout::ExtendedSpatialStructure, concat!(
            "ARCHED CABLE_STAYED CANTILEVER CULVERT FRAMEWORK GIRDER SUSPENSION TRUSS USERDEFINED ",
            "NOTDEFINED",
        ),
        &[
            ExtendedField::LongName,
            ExtendedField::Composition,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcRoad", Layout::ExtendedSpatialStructure, "USERDEFINED NOTDEFINED",
        &[
            ExtendedField::LongName,
            ExtendedField::Composition,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcRailway", Layout::ExtendedSpatialStructure, "USERDEFINED NOTDEFINED",
        &[
            ExtendedField::LongName,
            ExtendedField::Composition,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcMarineFacility", Layout::ExtendedSpatialStructure, concat!(
            "BARRIERBEACH BREAKWATER CANAL DRYDOCK FLOATINGDOCK HYDROLIFT JETTY LAUNCHRECOVERY ",
            "MARINEDEFENCE NAVIGATIONALCHANNEL PORT QUAY REVETMENT SHIPLIFT SHIPLOCK SHIPYARD SLIPWAY ",
            "WATERWAY WATERWAYSHIPLIFT USERDEFINED NOTDEFINED",
        ),
        &[
            ExtendedField::LongName,
            ExtendedField::Composition,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcBridgePart", Layout::ExtendedSpatialStructure, concat!(
            "ABUTMENT DECK DECK_SEGMENT FOUNDATION PIER PIER_SEGMENT PYLON SUBSTRUCTURE SUPERSTRUCTURE ",
            "SURFACESTRUCTURE USERDEFINED NOTDEFINED",
        ),
        &[
            ExtendedField::LongName,
            ExtendedField::Composition,
            ExtendedField::Attribute(attribute("UsageType", ValueType::Enum("LATERAL LONGITUDINAL REGION VERTICAL USERDEFINED NOTDEFINED"), true)),
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcRoadPart", Layout::ExtendedSpatialStructure, concat!(
            "BICYCLECROSSING BUS_STOP CARRIAGEWAY CENTRALISLAND CENTRALRESERVE HARDSHOULDER INTERSECTION ",
            "LAYBY PARKINGBAY PASSINGBAY PEDESTRIAN_CROSSING RAILWAYCROSSING REFUGEISLAND ROADSEGMENT ",
            "ROADSIDE ROADSIDEPART ROADWAYPLATEAU ROUNDABOUT SHOULDER SIDEWALK SOFTSHOULDER TOLLPLAZA ",
            "TRAFFICISLAND TRAFFICLANE USERDEFINED NOTDEFINED",
        ),
        &[
            ExtendedField::LongName,
            ExtendedField::Composition,
            ExtendedField::Attribute(attribute("UsageType", ValueType::Enum("LATERAL LONGITUDINAL REGION VERTICAL USERDEFINED NOTDEFINED"), true)),
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcRailwayPart", Layout::ExtendedSpatialStructure, concat!(
            "ABOVETRACK DILATIONTRACK LINESIDE LINESIDEPART PLAINTRACK SUBSTRUCTURE TRACK TRACKPART ",
            "TURNOUTTRACK USERDEFINED NOTDEFINED",
        ),
        &[
            ExtendedField::LongName,
            ExtendedField::Composition,
            ExtendedField::Attribute(attribute("UsageType", ValueType::Enum("LATERAL LONGITUDINAL REGION VERTICAL USERDEFINED NOTDEFINED"), true)),
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcMarinePart", Layout::ExtendedSpatialStructure, concat!(
            "ABOVEWATERLINE ANCHORAGE APPROACHCHANNEL BELOWWATERLINE BERTHINGSTRUCTURE CHAMBER CILL_LEVEL ",
            "COPELEVEL CORE CREST GATEHEAD GUDINGSTRUCTURE HIGHWATERLINE LANDFIELD LEEWARDSIDE LOWWATERLINE ",
            "MANUFACTURING NAVIGATIONALAREA PROTECTION SHIPTRANSFER STORAGEAREA VEHICLESERVICING WATERFIELD ",
            "WEATHERSIDE USERDEFINED NOTDEFINED",
        ),
        &[
            ExtendedField::LongName,
            ExtendedField::Composition,
            ExtendedField::Attribute(attribute("UsageType", ValueType::Enum("LATERAL LONGITUDINAL REGION VERTICAL USERDEFINED NOTDEFINED"), true)),
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcFacilityPartCommon", Layout::ExtendedSpatialStructure, concat!(
            "ABOVEGROUND BELOWGROUND JUNCTION LEVELCROSSING SEGMENT SUBSTRUCTURE SUPERSTRUCTURE TERMINAL ",
            "USERDEFINED NOTDEFINED",
        ),
        &[
            ExtendedField::LongName,
            ExtendedField::Composition,
            ExtendedField::Attribute(attribute("UsageType", ValueType::Enum("LATERAL LONGITUDINAL REGION VERTICAL USERDEFINED NOTDEFINED"), true)),
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcBuildingSystem", Layout::ExtendedGroup, "FENESTRATION FOUNDATION LOADBEARING OUTERSHELL SHADING TRANSPORT USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Predefined,
            ExtendedField::LongName,
        ],
    ),
    extended(
        "IfcBuiltSystem", Layout::ExtendedGroup, concat!(
            "EROSIONPREVENTION FENESTRATION FOUNDATION LOADBEARING MOORING OUTERSHELL PRESTRESSING ",
            "RAILWAYLINE RAILWAYTRACK REINFORCING SHADING TRACKCIRCUIT TRANSPORT USERDEFINED NOTDEFINED",
        ),
        &[
            ExtendedField::Predefined,
            ExtendedField::LongName,
        ],
    ),
    extended(
        "IfcReferent", Layout::ExtendedProduct, concat!(
            "BOUNDARY INTERSECTION KILOPOINT LANDMARK MILEPOINT POSITION REFERENCEMARKER STATION ",
            "SUPERELEVATIONEVENT WIDTHEVENT USERDEFINED NOTDEFINED",
        ),
        &[
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcGeographicElement", Layout::ExtendedElement, "SOIL_BORING_POINT TERRAIN VEGETATION USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcCivilElement", Layout::ExtendedElement, "",
        &[
            ExtendedField::Tag,
        ],
    ),
    extended(
        "IfcNavigationElement", Layout::ExtendedElement, "BEACON BUOY USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcSign", Layout::ExtendedElement, "MARKER MIRROR PICTORAL USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcSignal", Layout::ExtendedDistributionElement, "AUDIO MIXED VISUAL USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcImpactProtectionDevice", Layout::ExtendedElement, "BUMPER CRASHCUSHION DAMPINGSYSTEM FENDER USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcDeepFoundation", Layout::ExtendedElement, "",
        &[
            ExtendedField::Tag,
        ],
    ),
    extended(
        "IfcBorehole", Layout::ExtendedElement, "",
        &[
            ExtendedField::Tag,
        ],
    ),
    extended(
        "IfcGeotechnicalStratum", Layout::ExtendedElement, "SOLID VOID WATER USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcAudioVisualAppliance", Layout::ExtendedDistributionElement, concat!(
            "AMPLIFIER CAMERA COMMUNICATIONTERMINAL DISPLAY MICROPHONE PLAYER PROJECTOR RECEIVER ",
            "RECORDINGEQUIPMENT SPEAKER SWITCHER TELEPHONE TUNER USERDEFINED NOTDEFINED",
        ),
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcAnnotation", Layout::ExtendedProduct, "CONTOURLINE DIMENSION ISOBAR ISOLUX ISOTHERM LEADER SURVEY SYMBOL TEXT USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Predefined,
        ],
    ),
    extended(
        "IfcTransportElement", Layout::ExtendedElement, "CRANEWAY ELEVATOR ESCALATOR HAULINGGEAR LIFTINGGEAR MOVINGWALKWAY USERDEFINED NOTDEFINED",
        &[
            ExtendedField::Tag,
            ExtendedField::Predefined,
        ],
    ),
];

pub(super) const TYPES: &[TypeSpec] = &[
    TypeSpec {
        name: "IfcFurnitureType",
        occurrence: "IfcFurniture",
        predefined: true,
        fields: &[attribute(
            "AssemblyPlace",
            ValueType::Enum(ASSEMBLY_PLACE),
            true,
        )],
    },
    TypeSpec {
        name: "IfcStairFlightType",
        occurrence: "IfcStairFlight",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcBuildingElementPartType",
        occurrence: "IfcBuildingElementPart",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcStackTerminalType",
        occurrence: "IfcStackTerminal",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcPileType",
        occurrence: "IfcPile",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcBearingType",
        occurrence: "IfcBearing",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcTendonType",
        occurrence: "IfcTendon",
        predefined: true,
        fields: &[
            attribute("NominalDiameter", ValueType::PositiveLength, false),
            attribute("CrossSectionArea", ValueType::Area, false),
            attribute("SheathDiameter", ValueType::PositiveLength, false),
        ],
    },
    TypeSpec {
        name: "IfcTendonAnchorType",
        occurrence: "IfcTendonAnchor",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcReinforcingBarType",
        occurrence: "IfcReinforcingBar",
        predefined: true,
        fields: &[
            attribute("NominalDiameter", ValueType::PositiveLength, false),
            attribute("CrossSectionArea", ValueType::Area, false),
            attribute("BarLength", ValueType::PositiveLength, false),
            attribute("BarSurface", ValueType::Enum("PLAIN TEXTURED"), false),
            attribute("BendingShapeCode", ValueType::Label, false),
            attribute("BendingParameters", ValueType::BendingParameters, false),
        ],
    },
    TypeSpec {
        name: "IfcReinforcingMeshType",
        occurrence: "IfcReinforcingMesh",
        predefined: true,
        fields: &[
            attribute("MeshLength", ValueType::PositiveLength, false),
            attribute("MeshWidth", ValueType::PositiveLength, false),
            attribute(
                "LongitudinalBarNominalDiameter",
                ValueType::PositiveLength,
                false,
            ),
            attribute(
                "TransverseBarNominalDiameter",
                ValueType::PositiveLength,
                false,
            ),
            attribute("LongitudinalBarCrossSectionArea", ValueType::Area, false),
            attribute("TransverseBarCrossSectionArea", ValueType::Area, false),
            attribute("LongitudinalBarSpacing", ValueType::PositiveLength, false),
            attribute("TransverseBarSpacing", ValueType::PositiveLength, false),
            attribute("BendingShapeCode", ValueType::Label, false),
            attribute("BendingParameters", ValueType::BendingParameters, false),
        ],
    },
    TypeSpec {
        name: "IfcFastenerType",
        occurrence: "IfcFastener",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcMechanicalFastenerType",
        occurrence: "IfcMechanicalFastener",
        predefined: true,
        fields: &[
            attribute("NominalDiameter", ValueType::PositiveLength, false),
            attribute("NominalLength", ValueType::PositiveLength, false),
        ],
    },
    TypeSpec {
        name: "IfcPavementType",
        occurrence: "IfcPavement",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcKerbType",
        occurrence: "IfcKerb",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcCourseType",
        occurrence: "IfcCourse",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcTrackElementType",
        occurrence: "IfcTrackElement",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcRailType",
        occurrence: "IfcRail",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcLightFixtureType",
        occurrence: "IfcLightFixture",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcLampType",
        occurrence: "IfcLamp",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcElectricApplianceType",
        occurrence: "IfcElectricAppliance",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcElectricDistributionBoardType",
        occurrence: "IfcElectricDistributionBoard",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcElectricFlowStorageDeviceType",
        occurrence: "IfcElectricFlowStorageDevice",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcElectricGeneratorType",
        occurrence: "IfcElectricGenerator",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcElectricMotorType",
        occurrence: "IfcElectricMotor",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcElectricTimeControlType",
        occurrence: "IfcElectricTimeControl",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcActuatorType",
        occurrence: "IfcActuator",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcFlowInstrumentType",
        occurrence: "IfcFlowInstrument",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcOutletType",
        occurrence: "IfcOutlet",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcSwitchingDeviceType",
        occurrence: "IfcSwitchingDevice",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcProtectiveDeviceType",
        occurrence: "IfcProtectiveDevice",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcProtectiveDeviceTrippingUnitType",
        occurrence: "IfcProtectiveDeviceTrippingUnit",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcJunctionBoxType",
        occurrence: "IfcJunctionBox",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcCableCarrierFittingType",
        occurrence: "IfcCableCarrierFitting",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcCableCarrierSegmentType",
        occurrence: "IfcCableCarrierSegment",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcCableFittingType",
        occurrence: "IfcCableFitting",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcCableSegmentType",
        occurrence: "IfcCableSegment",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcDuctSilencerType",
        occurrence: "IfcDuctSilencer",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcCompressorType",
        occurrence: "IfcCompressor",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcMotorConnectionType",
        occurrence: "IfcMotorConnection",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcEngineType",
        occurrence: "IfcEngine",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcSanitaryTerminalType",
        occurrence: "IfcSanitaryTerminal",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcWasteTerminalType",
        occurrence: "IfcWasteTerminal",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcLiquidTerminalType",
        occurrence: "IfcLiquidTerminal",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcFireSuppressionTerminalType",
        occurrence: "IfcFireSuppressionTerminal",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcTransformerType",
        occurrence: "IfcTransformer",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcDistributionChamberElementType",
        occurrence: "IfcDistributionChamberElement",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcInterceptorType",
        occurrence: "IfcInterceptor",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcCondenserType",
        occurrence: "IfcCondenser",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcCooledBeamType",
        occurrence: "IfcCooledBeam",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcSolarDeviceType",
        occurrence: "IfcSolarDevice",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcEvaporativeCoolerType",
        occurrence: "IfcEvaporativeCooler",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcEvaporatorType",
        occurrence: "IfcEvaporator",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcTankType",
        occurrence: "IfcTank",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcVibrationDamperType",
        occurrence: "IfcVibrationDamper",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcVibrationIsolatorType",
        occurrence: "IfcVibrationIsolator",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcGeographicElementType",
        occurrence: "IfcGeographicElement",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcCivilElementType",
        occurrence: "IfcCivilElement",
        predefined: false,
        fields: &[],
    },
    TypeSpec {
        name: "IfcNavigationElementType",
        occurrence: "IfcNavigationElement",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcSignType",
        occurrence: "IfcSign",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcSignalType",
        occurrence: "IfcSignal",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcImpactProtectionDeviceType",
        occurrence: "IfcImpactProtectionDevice",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcDeepFoundationType",
        occurrence: "IfcDeepFoundation",
        predefined: false,
        fields: &[],
    },
    TypeSpec {
        name: "IfcAudioVisualApplianceType",
        occurrence: "IfcAudioVisualAppliance",
        predefined: true,
        fields: &[],
    },
    TypeSpec {
        name: "IfcTransportElementType",
        occurrence: "IfcTransportElement",
        predefined: true,
        fields: &[],
    },
];
