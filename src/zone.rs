use serde::Deserialize;

/// IFC4X3_ADD2 IfcSpatialZoneTypeEnum. JSON uses the exact IFC enumeration labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum ZoneType {
    Construction,
    FireSafety,
    Interference,
    Lighting,
    Occupancy,
    Reservation,
    Security,
    Thermal,
    Transport,
    Ventilation,
    UserDefined,
    NotDefined,
}

impl ZoneType {
    pub(crate) fn spf_token(self) -> &'static str {
        match self {
            Self::Construction => ".CONSTRUCTION.",
            Self::FireSafety => ".FIRESAFETY.",
            Self::Interference => ".INTERFERENCE.",
            Self::Lighting => ".LIGHTING.",
            Self::Occupancy => ".OCCUPANCY.",
            Self::Reservation => ".RESERVATION.",
            Self::Security => ".SECURITY.",
            Self::Thermal => ".THERMAL.",
            Self::Transport => ".TRANSPORT.",
            Self::Ventilation => ".VENTILATION.",
            Self::UserDefined => ".USERDEFINED.",
            Self::NotDefined => ".NOTDEFINED.",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Zone {
    pub id: String,
    pub name: String,
    pub predefined_type: Option<ZoneType>,
    #[serde(default)]
    pub space_ids: Vec<String>,
    /// GlobalId of the relationship referencing the member spaces from this zone.
    pub reference_id: String,
    /// Required for USERDEFINED, unset for other predefined types.
    pub object_type: Option<String>,
    pub long_name: Option<String>,
}
