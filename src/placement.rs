//! Authored object placement in source coordinates.

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    pub origin: [f64; 3],
    #[serde(default)]
    pub rotation_deg: f64,
}

impl Default for Placement {
    fn default() -> Self {
        Self {
            origin: [0.0; 3],
            rotation_deg: 0.0,
        }
    }
}
