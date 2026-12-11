//! Optional authored lining dimensions on an existing reusable door type.

use crate::spf::{Id, Quoted, Real, Writer};
use crate::whole::{optional_text, Ids};
use crate::ExportError;
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DoorLiningProperties {
    pub id: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub lining_depth: Option<f64>,
    pub lining_thickness: Option<f64>,
    pub threshold_depth: Option<f64>,
    pub threshold_thickness: Option<f64>,
    pub transom_thickness: Option<f64>,
    pub transom_offset: Option<f64>,
    pub lining_offset: Option<f64>,
    pub threshold_offset: Option<f64>,
    pub casing_thickness: Option<f64>,
    pub casing_depth: Option<f64>,
    pub lining_to_panel_offset_x: Option<f64>,
    pub lining_to_panel_offset_y: Option<f64>,
}

enum Measure {
    Positive,
    Nonnegative,
    Signed,
}

impl DoorLiningProperties {
    /// Wire order, excluding the deprecated ShapeAspectStyle slot between the
    /// casing and panel-offset fields.
    fn lengths(&self) -> [(&'static str, Option<f64>, Measure); 12] {
        use Measure::{Nonnegative, Positive, Signed};
        [
            ("lining_depth", self.lining_depth, Positive),
            ("lining_thickness", self.lining_thickness, Nonnegative),
            ("threshold_depth", self.threshold_depth, Positive),
            ("threshold_thickness", self.threshold_thickness, Nonnegative),
            ("transom_thickness", self.transom_thickness, Nonnegative),
            ("transom_offset", self.transom_offset, Signed),
            ("lining_offset", self.lining_offset, Signed),
            ("threshold_offset", self.threshold_offset, Signed),
            ("casing_thickness", self.casing_thickness, Positive),
            ("casing_depth", self.casing_depth, Positive),
            (
                "lining_to_panel_offset_x",
                self.lining_to_panel_offset_x,
                Signed,
            ),
            (
                "lining_to_panel_offset_y",
                self.lining_to_panel_offset_y,
                Signed,
            ),
        ]
    }

    pub(crate) fn validate(&self, at: &str) -> Result<(), String> {
        let rule = |name, detail| format!("{at}: IfcDoorLiningProperties.{name}: {detail}");
        if self.lining_depth.is_some() && self.lining_thickness.is_none() {
            return Err(rule("WR31", "lining_depth requires lining_thickness"));
        }
        if self.threshold_depth.is_some() && self.threshold_thickness.is_none() {
            return Err(rule("WR32", "threshold_depth requires threshold_thickness"));
        }
        if self.transom_offset.is_some() != self.transom_thickness.is_some() {
            return Err(rule(
                "WR33",
                "transom_offset and transom_thickness must be supplied together",
            ));
        }
        if self.casing_depth.is_some() != self.casing_thickness.is_some() {
            return Err(rule(
                "WR34",
                "casing_depth and casing_thickness must be supplied together",
            ));
        }
        for (key, value, measure) in self.lengths() {
            let Some(value) = value else { continue };
            let kind = match measure {
                Measure::Positive if value <= 0.0 => Some("positive"),
                Measure::Nonnegative if value < 0.0 => Some("nonnegative"),
                _ => None,
            };
            if !value.is_finite() {
                return Err(format!("{at}.{key}: requires a finite length"));
            }
            if let Some(kind) = kind {
                return Err(format!("{at}.{key}: requires a {kind} length"));
            }
        }
        Ok(())
    }

    pub(crate) fn write(
        &self,
        out: &mut Writer,
        ids: &mut Ids,
        unit_scale: f64,
        at: &str,
    ) -> Result<Id, ExportError> {
        let mut fields = Vec::with_capacity(13);
        for (i, (name, value, _)) in self.lengths().into_iter().enumerate() {
            if i == 10 {
                // Deprecated IFC4.3 attribute ShapeAspectStyle: no authored binding.
                fields.push("$".to_owned());
            }
            fields.push(match value {
                None => "$".to_owned(),
                Some(value) => {
                    let scaled = value * unit_scale;
                    if !scaled.is_finite() || (value != 0.0 && scaled == 0.0) {
                        return Err(ExportError::Geometry(format!(
                            "{at}.{name}: length is not representable in project units"
                        )));
                    }
                    Real(scaled).to_string()
                }
            });
        }
        let guid = ids.provided_or_new(self.id.as_deref().unwrap_or_default());
        Ok(out.entity(
            "IFCDOORLININGPROPERTIES",
            format_args!(
                "{},$,{},{},{}",
                Quoted(&guid),
                optional_text(self.name.as_deref()),
                optional_text(self.description.as_deref()),
                fields.join(",")
            ),
        ))
    }
}
