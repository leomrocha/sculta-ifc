use crate::Placement;
use sculta_core::{math::Vec3, Unit};

#[derive(Clone, Copy)]
pub(crate) enum IfcLength {
    Metre,
    Centimetre,
    Millimetre,
    Micrometre,
}

impl IfcLength {
    pub(crate) fn for_model(unit: Unit) -> Self {
        match unit {
            Unit::Millimeter => Self::Millimetre,
            Unit::Centimeter => Self::Centimetre,
            Unit::Micrometer => Self::Micrometre,
            Unit::Meter | Unit::Inch | Unit::Foot => Self::Metre,
        }
    }

    pub(crate) fn model_scale(unit: Unit) -> f64 {
        unit.meters_per_unit() / Self::for_model(unit).metres()
    }

    /// Geometric representation context precision, in IFC project units.
    pub(crate) fn context_precision(self) -> f64 {
        1.0e-8 / self.metres()
    }

    pub(crate) fn prefix(self) -> &'static str {
        match self {
            Self::Metre => "$",
            Self::Centimetre => ".CENTI.",
            Self::Millimetre => ".MILLI.",
            Self::Micrometre => ".MICRO.",
        }
    }

    pub(crate) fn metres(self) -> f64 {
        match self {
            Self::Metre => 1.0,
            Self::Centimetre => 0.01,
            Self::Millimetre => 0.001,
            Self::Micrometre => 0.000_001,
        }
    }
}

/// Right-handed local frame, expressed using the one project length unit.
#[derive(Clone, Copy)]
pub(crate) struct LocalFrame {
    pub(crate) origin: Vec3,
    pub(crate) yaw: f64,
}

impl LocalFrame {
    pub(crate) fn from_metadata(placement: &Placement, model_unit: Unit) -> Self {
        let scale = IfcLength::model_scale(model_unit);
        Self {
            origin: Vec3::from_array(placement.origin) * scale,
            yaw: (placement.rotation_deg % 360.0).to_radians(),
        }
    }

    pub(crate) fn inverse_apply(self, p: Vec3) -> Vec3 {
        (p - self.origin).rotate_z(-self.yaw)
    }
}
