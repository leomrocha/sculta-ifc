//! Additive authored IFC records. Graph keys never select or replace a scene
//! occurrence. The catalogue determines the legal entity and static STEP order.

use crate::boundary::{
    check_analytic_profile_voids, check_profile_voids, check_simple_outline, ProfileVoid,
};
use crate::geometry::IfcLength;
use crate::model_data::{canonical_decimal, ObjectData, PortConnectionData, TypeData};
use crate::occurrence::{type_binding_rule, TypeBindingRule};
use crate::schema_values::Schema;
use crate::spf::{Id, Writer};
use crate::whole::Ids;
use crate::wide_curves::{validate_segment_indices, CircularArcGeometry};
use crate::ExportError;
use serde::de::{Error as _, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::{Number, Value};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthoredRecord {
    /// File-local alias. It does not become an IFC attribute.
    pub key: Option<String>,
    /// Exact IFC4X3_ADD2 EXPRESS entity name, including case.
    pub entity: String,
    /// Explicit non-derived attributes. JSON object order is not STEP order.
    #[serde(deserialize_with = "unique_fields")]
    pub fields: BTreeMap<String, Value>,
}

impl AuthoredRecord {
    /// Supplied GlobalIds are reserved by the same scene-wide allocator used by
    /// the native writer, before any generated GUIDs. The codec also verifies
    /// that this field actually belongs to the entity and is well-typed.
    pub fn authored_global_id(&self) -> Option<&str> {
        self.fields.get("GlobalId").and_then(Value::as_str)
    }
}

fn invalid(path: &str, detail: impl fmt::Display) -> ExportError {
    ExportError::Manifest(format!("{path}: {detail}"))
}

fn row_path(index: usize, record: &AuthoredRecord) -> String {
    format!("ifc_records[{index}] ({})", record.entity)
}

struct PlannedRecord<'a> {
    index: usize,
    record: &'a AuthoredRecord,
    id: Id,
    generated_global_id: Option<Value>,
}

#[derive(Clone, Copy)]
enum PointDimension {
    Two,
    Three,
}

#[derive(Clone, Copy)]
enum PolygonCurveMode {
    Polyline,
    IndexedStraight,
    IndexedImplicit {
        precision: f64,
        subject: &'static str,
    },
}

/// A ratio as a signed significand times a power of ten, matching the IFC
/// decimal token. Used only to compare cross-product minors.
#[derive(Clone, Copy, PartialEq, Eq)]
struct ScaledRatio {
    negative: bool,
    significand: u64,
    exponent: i32,
}

impl ScaledRatio {
    const ZERO: Self = Self {
        negative: false,
        significand: 0,
        exponent: 0,
    };

    fn from_number(value: &Number) -> Option<Self> {
        Self::from_written_number(&value.to_string(), value.as_f64()?)
    }

    fn from_written_number(token: &str, binary: f64) -> Option<Self> {
        if !binary.is_finite() {
            return None;
        }
        // The raw codec's real_token only adds ".0" and normalizes exponent
        // case. Analyze the same decimal value, not its binary approximation.
        let (signed, exponent) = match token.split_once(['e', 'E']) {
            Some((signed, exponent)) => (signed, Some(exponent)),
            None => (token, None),
        };
        let (negative, mantissa) = signed
            .strip_prefix('-')
            .map_or((false, signed), |part| (true, part));
        let (before, after) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        let digits = format!("{before}{after}");
        let significant = digits.trim_start_matches('0');
        if significant.is_empty() {
            return Some(Self::ZERO);
        }
        // Cargo feature unification can make serde_json retain an arbitrary
        // decimal spelling even when as_f64() underflows to signed zero.
        // Such a nonzero token is not a finite nonzero native numeric input.
        if binary == 0.0 {
            return None;
        }
        let trimmed = significant.trim_end_matches('0');
        // In the pinned numeric path the shortest float significand and
        // either integer magnitude fit u64. An overwide retained token does
        // not enter the native exact-decimal predicate.
        let significand: u64 = trimmed.parse().ok()?;
        let exponent = exponent
            .map_or(Some(0_i32), |text| text.parse().ok())?
            .checked_sub(i32::try_from(after.len()).ok()?)?
            .checked_add(i32::try_from(significant.len() - trimmed.len()).ok()?)?;
        let order = exponent.checked_add(significand.ilog10() as i32)?;
        // The nonzero finite binary64 decimal orders run from -324
        // (smallest subnormal) to MAX_10_EXP. Bound consecutive digit sums.
        if !(-324..=f64::MAX_10_EXP).contains(&order) {
            return None;
        }
        Some(Self {
            negative,
            significand,
            exponent,
        })
    }

    fn is_zero(self) -> bool {
        self.significand == 0
    }

    /// Order the two exact decimal tokens without rounding them to f64.
    fn parameter_cmp(self, other: Self) -> Ordering {
        if self.negative != other.negative {
            return other.negative.cmp(&self.negative);
        }
        let order = if self.is_zero() || other.is_zero() {
            self.significand.cmp(&other.significand)
        } else {
            let places = |value: Self| value.exponent + value.significand.ilog10() as i32;
            places(self).cmp(&places(other)).then_with(|| {
                // With equal leading decimal places, the possible exponent
                // gap is bounded by the width of the u64 significands.
                let scale = self.exponent.min(other.exponent);
                let value = |ratio: Self| {
                    u128::from(ratio.significand) * 10_u128.pow((ratio.exponent - scale) as u32)
                };
                value(self).cmp(&value(other))
            })
        };
        if self.negative {
            order.reverse()
        } else {
            order
        }
    }

    fn product(self, other: Self) -> (bool, u128, i32) {
        let mut product = u128::from(self.significand) * u128::from(other.significand);
        if product == 0 {
            return (false, 0, 0);
        }
        let mut exponent = self.exponent + other.exponent;
        loop {
            let divided = product / 10;
            if divided * 10 != product {
                break;
            }
            product = divided;
            exponent += 1;
        }
        (self.negative ^ other.negative, product, exponent)
    }
}

fn nonparallel(axis: [ScaledRatio; 3], reference: [ScaledRatio; 3]) -> bool {
    // Test whether any cross-product minor is nonzero. Compare the scaled
    // products directly so cancellation, overflow and underflow can't hide it.
    [(1, 2), (2, 0), (0, 1)]
        .into_iter()
        .any(|(i, j)| axis[i].product(reference[j]) != axis[j].product(reference[i]))
}

fn compare_decimal_sum(
    left: (ScaledRatio, u8),
    right: (ScaledRatio, u8),
    bound: ScaledRatio,
) -> Ordering {
    // Nonnegative quantities in decimal IFC project units. Compare the sum
    // from low to high digits with a carry. A higher differing digit wins.
    // No power-of-ten multiplication, rounded subtraction, or epsilon.
    let mut operands = [
        (
            u128::from(left.0.significand) * u128::from(left.1),
            left.0.exponent,
        ),
        (
            u128::from(right.0.significand) * u128::from(right.1),
            right.0.exponent,
        ),
        (u128::from(bound.significand), bound.exponent),
    ];
    let mut place = left.0.exponent.min(right.0.exponent).min(bound.exponent);
    let mut carry = 0;
    let mut result = Ordering::Equal;
    while carry != 0 || operands.iter().any(|pair| pair.0 != 0) {
        let [a, b, limit] = operands.each_mut().map(|(digits, start)| {
            if place < *start {
                return 0;
            }
            let digit = *digits % 10;
            *digits /= 10;
            digit
        });
        let sum = a + b + carry;
        let digit_order = (sum % 10).cmp(&limit);
        if digit_order != Ordering::Equal {
            result = digit_order;
        }
        carry = sum / 10;
        place += 1;
    }
    result
}

// Compare |end - start|² with (multiplier * radius)², using the
// authored IFC decimals. The difference is a sum of ten decimal products:
// three start squares, three end squares, three cross terms and the bound.
fn disk_segment_shorter_than_fillet(
    start: [ScaledRatio; 3],
    end: [ScaledRatio; 3],
    radius: ScaledRatio,
    multiplier: i32,
) -> bool {
    let mut digits = BTreeMap::<i32, i32>::new();
    let mut add = |a: ScaledRatio, b: ScaledRatio, coefficient: i32| {
        let (negative, mut significand, mut exponent) = a.product(b);
        let sign = if negative { -coefficient } else { coefficient };
        while significand != 0 {
            *digits.entry(exponent).or_default() += sign * (significand % 10) as i32;
            significand /= 10;
            exponent += 1;
        }
    };
    for (a, b) in start.into_iter().zip(end) {
        add(a, a, 1);
        add(b, b, 1);
        add(a, b, -2);
    }
    add(radius, radius, -(multiplier * multiplier));
    let Some((&lowest, _)) = digits.first_key_value() else {
        return false;
    };
    let highest = *digits.last_key_value().expect("known nonempty terms").0;
    let mut carry = 0;
    for place in lowest..=highest {
        carry = (carry + digits.get(&place).copied().unwrap_or_default()).div_euclid(10);
    }
    carry < 0
}

/// Compare the supplied infinite axis with the annular section's interior.
/// Any line closer than the outer radius crosses the annulus, even if it
/// also crosses the central void. Equality is a boundary touch, not a cut.
fn axis_crosses_hollow_circle(
    center: [ScaledRatio; 2],
    origin: [ScaledRatio; 2],
    direction: [ScaledRatio; 2],
    radius: ScaledRatio,
) -> bool {
    let [dx, dy] = direction;
    let [cx, cy] = center;
    let [ax, ay] = origin;
    // Compare (dx*(cy-ay) - dy*(cx-ax))² with r²*(dx²+dy²).
    // Finite written decimals bound the digit span; each intermediate digit
    // times a u64 significand (plus carry) fits u128. No division by the
    // axis length, coordinate rounding, or tolerance is used.
    let cross_terms = [(dx, cy, 1), (dx, ay, -1), (dy, cx, -1), (dy, ax, 1)];
    let mut sum = BTreeMap::<i32, i32>::new();
    let mut add_product = |factors: [ScaledRatio; 4], mut sign: i32| {
        if factors.iter().any(|f| f.is_zero()) {
            return;
        }
        let mut digits = vec![1_u128];
        let mut exponent = 0;
        for f in factors {
            exponent += f.exponent;
            if f.negative {
                sign = -sign;
            }
            let mut carry = 0;
            for digit in &mut digits {
                let value = *digit * u128::from(f.significand) + carry;
                *digit = value % 10;
                carry = value / 10;
            }
            while carry != 0 {
                digits.push(carry % 10);
                carry /= 10;
            }
        }
        for (i, digit) in digits.into_iter().enumerate() {
            *sum.entry(exponent + i as i32).or_default() += sign * digit as i32;
        }
    };
    for (a, b, sign) in cross_terms {
        for (c, d, other_sign) in cross_terms {
            add_product([a, b, c, d], sign * other_sign);
        }
    }
    add_product([radius, radius, dx, dx], -1);
    add_product([radius, radius, dy, dy], -1);
    let Some((&lowest, _)) = sum.first_key_value() else {
        return false;
    };
    let highest = *sum.last_key_value().expect("known nonempty terms").0;
    // Nonnegative low digits cannot change the sign of the final carried
    // leading place. A zero carry includes exact equality.
    let mut carry = 0_i32;
    for place in lowest..=highest {
        carry = (carry + sum.get(&place).copied().unwrap_or_default()).div_euclid(10);
    }
    carry < 0
}

fn supplied_field<'a>(record: &'a AuthoredRecord, field: &str) -> Option<&'a Value> {
    record.fields.get(field).filter(|value| !value.is_null())
}

fn positive_length<'a>(
    record: &'a AuthoredRecord,
    field: &str,
    path: &str,
) -> Result<&'a Number, ExportError> {
    record
        .fields
        .get(field)
        .and_then(Value::as_number)
        .filter(|number| {
            number
                .as_f64()
                .is_some_and(|value| value.is_finite() && value > 0.0)
        })
        .ok_or_else(|| {
            invalid(
                &format!("{path}.{field}"),
                "IfcPositiveLengthMeasure requires a finite value greater than zero",
            )
        })
}

fn positive_decimal_length(
    record: &AuthoredRecord,
    field: &str,
    path: &str,
) -> Result<ScaledRatio, ExportError> {
    ScaledRatio::from_number(positive_length(record, field, path)?).ok_or_else(|| {
        invalid(
            &format!("{path}.{field}"),
            "cannot recover exact IFC decimal",
        )
    })
}

fn optional_nonnegative_decimal_length(
    record: &AuthoredRecord,
    field: &str,
    path: &str,
) -> Result<Option<ScaledRatio>, ExportError> {
    supplied_field(record, field)
        .map(|value| {
            value
                .as_number()
                .and_then(ScaledRatio::from_number)
                .filter(|r| !r.negative)
                .ok_or_else(|| {
                    invalid(
                        &format!("{path}.{field}"),
                        "IfcNonNegativeLengthMeasure requires a finite nonnegative value",
                    )
                })
        })
        .transpose()
}

fn validate_i_profile(profile: &AuthoredRecord, path: &str) -> Result<(), ExportError> {
    let length = |field: &str| positive_decimal_length(profile, field, path);
    let width = length("OverallWidth")?;
    let depth = length("OverallDepth")?;
    let web = length("WebThickness")?;
    let flange = length("FlangeThickness")?;
    let absent = (ScaledRatio::ZERO, 1);
    if compare_decimal_sum((web, 1), absent, width) != Ordering::Less {
        return Err(invalid(
            &format!("{path}.WebThickness"),
            "IfcIShapeProfileDef.ValidWebThickness requires WebThickness < OverallWidth",
        ));
    }
    if compare_decimal_sum((flange, 2), absent, depth) != Ordering::Less {
        return Err(invalid(
            &format!("{path}.FlangeThickness"),
            "IfcIShapeProfileDef.ValidFlangeThickness requires 2 * FlangeThickness < OverallDepth",
        ));
    }
    let radius = |field: &str| optional_nonnegative_decimal_length(profile, field, path);
    if let Some(fillet) = radius("FilletRadius")? {
        // Equivalent to the released half-clearance bounds, without subtracting
        // rounded floating-point values or multiplying into an overflow.
        if compare_decimal_sum((web, 1), (fillet, 2), width) == Ordering::Greater
            || compare_decimal_sum((flange, 2), (fillet, 2), depth) == Ordering::Greater
        {
            return Err(invalid(
                &format!("{path}.FilletRadius"),
                "IfcIShapeProfileDef.ValidFilletRadius requires FilletRadius ≤ both half clearances from the web and flanges",
            ));
        }
    }
    let _edge_radius = radius("FlangeEdgeRadius")?;
    if supplied_field(profile, "FlangeSlope")
        .is_some_and(|value| !value.as_f64().is_some_and(f64::is_finite))
    {
        return Err(invalid(
            &format!("{path}.FlangeSlope"),
            "IfcPlaneAngleMeasure requires a finite numeric value",
        ));
    }
    Ok(())
}

fn validate_hollow_circle(profile: &AuthoredRecord, path: &str) -> Result<(), ExportError> {
    let radius = positive_decimal_length(profile, "Radius", path)?;
    let wall = positive_decimal_length(profile, "WallThickness", path)?;
    if compare_decimal_sum((wall, 1), (ScaledRatio::ZERO, 1), radius) != Ordering::Less {
        return Err(invalid(
            &format!("{path}.WallThickness"),
            "IfcCircleHollowProfileDef.WR1 requires WallThickness < Radius",
        ));
    }
    Ok(())
}

fn validate_rounded_rectangle(profile: &AuthoredRecord, path: &str) -> Result<(), ExportError> {
    let x = positive_decimal_length(profile, "XDim", path)?;
    let y = positive_decimal_length(profile, "YDim", path)?;
    let radius = positive_decimal_length(profile, "RoundingRadius", path)?;
    // ValidRadius includes equality. Compare 2r to each side in exact
    // written decimals, without rounded division or a geometry tolerance.
    for (field, side) in [("XDim", x), ("YDim", y)] {
        if compare_decimal_sum((radius, 2), (ScaledRatio::ZERO, 1), side) == Ordering::Greater {
            return Err(invalid(
                &format!("{path}.RoundingRadius"),
                format_args!(
                    "IfcRoundedRectangleProfileDef.ValidRadius requires 2 * RoundingRadius <= {field}"
                ),
            ));
        }
    }
    Ok(())
}

fn validate_hollow_rectangle(profile: &AuthoredRecord, path: &str) -> Result<(), ExportError> {
    let x = positive_decimal_length(profile, "XDim", path)?;
    let y = positive_decimal_length(profile, "YDim", path)?;
    let wall = positive_decimal_length(profile, "WallThickness", path)?;
    let inner = optional_nonnegative_decimal_length(profile, "InnerFilletRadius", path)?;
    let outer = optional_nonnegative_decimal_length(profile, "OuterFilletRadius", path)?;
    let zero = (ScaledRatio::ZERO, 1);
    // Keep the three published inequalities independent. A numeric witness
    // need not have contours that a particular geometry reader can process.
    for (field, side) in [("XDim", x), ("YDim", y)] {
        if compare_decimal_sum((wall, 2), zero, side) != Ordering::Less {
            return Err(invalid(
                &format!("{path}.WallThickness"),
                format_args!(
                    "IfcRectangleHollowProfileDef.ValidWallThickness requires 2 * WallThickness < {field}"
                ),
            ));
        }
        if inner.is_some_and(|inner| {
            compare_decimal_sum((wall, 2), (inner, 2), side) == Ordering::Greater
        }) {
            return Err(invalid(
                &format!("{path}.InnerFilletRadius"),
                format_args!(
                    "IfcRectangleHollowProfileDef.ValidInnerRadius requires 2 * WallThickness + 2 * InnerFilletRadius <= {field}"
                ),
            ));
        }
        if outer
            .is_some_and(|outer| compare_decimal_sum((outer, 2), zero, side) == Ordering::Greater)
        {
            return Err(invalid(
                &format!("{path}.OuterFilletRadius"),
                format_args!(
                    "IfcRectangleHollowProfileDef.ValidOuterRadius requires 2 * OuterFilletRadius <= {field}"
                ),
            ));
        }
    }
    Ok(())
}

fn validate_l_profile(profile: &AuthoredRecord, path: &str) -> Result<(), ExportError> {
    let depth = positive_decimal_length(profile, "Depth", path)?;
    let width = supplied_field(profile, "Width")
        .map(|_| positive_decimal_length(profile, "Width", path))
        .transpose()?;
    let thickness = positive_decimal_length(profile, "Thickness", path)?;
    // Use the written decimals for both tests. Width may be absent and
    // has no required order relative to Depth.
    let zero = (ScaledRatio::ZERO, 1);
    for (field, side) in [("Depth", Some(depth)), ("Width", width)] {
        if side
            .is_some_and(|side| compare_decimal_sum((thickness, 1), zero, side) != Ordering::Less)
        {
            return Err(invalid(
                &format!("{path}.Thickness"),
                format_args!("IfcLShapeProfileDef.ValidThickness requires Thickness < {field}"),
            ));
        }
    }
    for radius in ["FilletRadius", "EdgeRadius"] {
        let _ = optional_nonnegative_decimal_length(profile, radius, path)?;
    }
    if supplied_field(profile, "LegSlope")
        .is_some_and(|value| !value.as_f64().is_some_and(f64::is_finite))
    {
        return Err(invalid(
            &format!("{path}.LegSlope"),
            "IfcPlaneAngleMeasure requires a finite numeric value",
        ));
    }
    Ok(())
}

fn validate_u_profile(profile: &AuthoredRecord, path: &str) -> Result<(), ExportError> {
    let depth = positive_decimal_length(profile, "Depth", path)?;
    let width = positive_decimal_length(profile, "FlangeWidth", path)?;
    let web = positive_decimal_length(profile, "WebThickness", path)?;
    let flange = positive_decimal_length(profile, "FlangeThickness", path)?;
    // Compare the written decimals, without rounded Depth / 2 or invented
    // radius and slope limits based on one reader's geometry behavior.
    let zero = (ScaledRatio::ZERO, 1);
    if compare_decimal_sum((flange, 2), zero, depth) != Ordering::Less {
        return Err(invalid(
            &format!("{path}.FlangeThickness"),
            "IfcUShapeProfileDef.ValidFlangeThickness requires 2 * FlangeThickness < Depth",
        ));
    }
    if compare_decimal_sum((web, 1), zero, width) != Ordering::Less {
        return Err(invalid(
            &format!("{path}.WebThickness"),
            "IfcUShapeProfileDef.ValidWebThickness requires WebThickness < FlangeWidth",
        ));
    }
    for radius in ["FilletRadius", "EdgeRadius"] {
        let _ = optional_nonnegative_decimal_length(profile, radius, path)?;
    }
    if supplied_field(profile, "FlangeSlope")
        .is_some_and(|value| !value.as_f64().is_some_and(f64::is_finite))
    {
        return Err(invalid(
            &format!("{path}.FlangeSlope"),
            "IfcPlaneAngleMeasure requires a finite numeric value",
        ));
    }
    Ok(())
}

fn validate_z_profile(profile: &AuthoredRecord, path: &str) -> Result<(), ExportError> {
    let depth = positive_decimal_length(profile, "Depth", path)?;
    for field in ["FlangeWidth", "WebThickness"] {
        positive_length(profile, field, path)?;
    }
    let flange = positive_decimal_length(profile, "FlangeThickness", path)?;
    // The sole local IFC4X3_ADD2 WHERE rule compares the written decimals.
    // Do not adopt the U-profile web bound or any reader-dependent radius cap.
    if compare_decimal_sum((flange, 2), (ScaledRatio::ZERO, 1), depth) != Ordering::Less {
        return Err(invalid(
            &format!("{path}.FlangeThickness"),
            "IfcZShapeProfileDef.ValidFlangeThickness requires 2 * FlangeThickness < Depth",
        ));
    }
    for radius in ["FilletRadius", "EdgeRadius"] {
        let _ = optional_nonnegative_decimal_length(profile, radius, path)?;
    }
    Ok(())
}

fn validate_t_profile(profile: &AuthoredRecord, path: &str) -> Result<(), ExportError> {
    let depth = positive_decimal_length(profile, "Depth", path)?;
    let width = positive_decimal_length(profile, "FlangeWidth", path)?;
    let web = positive_decimal_length(profile, "WebThickness", path)?;
    let flange = positive_decimal_length(profile, "FlangeThickness", path)?;
    let zero = (ScaledRatio::ZERO, 1);
    // The T profile has one flange. Its exact bound is Depth, not Depth / 2.
    if compare_decimal_sum((flange, 1), zero, depth) != Ordering::Less {
        return Err(invalid(
            &format!("{path}.FlangeThickness"),
            "IfcTShapeProfileDef.ValidFlangeThickness requires FlangeThickness < Depth",
        ));
    }
    if compare_decimal_sum((web, 1), zero, width) != Ordering::Less {
        return Err(invalid(
            &format!("{path}.WebThickness"),
            "IfcTShapeProfileDef.ValidWebThickness requires WebThickness < FlangeWidth",
        ));
    }
    for radius in ["FilletRadius", "FlangeEdgeRadius", "WebEdgeRadius"] {
        let _ = optional_nonnegative_decimal_length(profile, radius, path)?;
    }
    for slope in ["WebSlope", "FlangeSlope"] {
        if supplied_field(profile, slope)
            .is_some_and(|value| !value.as_f64().is_some_and(f64::is_finite))
        {
            return Err(invalid(
                &format!("{path}.{slope}"),
                "IfcPlaneAngleMeasure requires a finite numeric value",
            ));
        }
    }
    Ok(())
}

fn validate_c_profile(profile: &AuthoredRecord, path: &str) -> Result<(), ExportError> {
    let depth = positive_decimal_length(profile, "Depth", path)?;
    let width = positive_decimal_length(profile, "Width", path)?;
    let wall = positive_decimal_length(profile, "WallThickness", path)?;
    let girth = positive_decimal_length(profile, "Girth", path)?;
    let zero = (ScaledRatio::ZERO, 1);
    if compare_decimal_sum((girth, 2), zero, depth) != Ordering::Less {
        return Err(invalid(
            &format!("{path}.Girth"),
            "IfcCShapeProfileDef.ValidGirth requires 2 * Girth < Depth",
        ));
    }
    let sides = [("Width", width), ("Depth", depth)];
    for (field, side) in sides {
        if compare_decimal_sum((wall, 2), zero, side) != Ordering::Less {
            return Err(invalid(
                &format!("{path}.WallThickness"),
                format_args!(
                    "IfcCShapeProfileDef.ValidWallThickness requires 2 * WallThickness < {field}"
                ),
            ));
        }
    }
    // The released radius limits include equality on both sides. Compare
    // directly in written decimals, without inventing a lip/radius limit.
    if let Some(radius) =
        optional_nonnegative_decimal_length(profile, "InternalFilletRadius", path)?
    {
        for (field, side) in sides {
            if compare_decimal_sum((wall, 2), (radius, 2), side) == Ordering::Greater {
                return Err(invalid(
                    &format!("{path}.InternalFilletRadius"),
                    format_args!(
                        "IfcCShapeProfileDef.ValidInternalFilletRadius requires 2 * WallThickness + 2 * InternalFilletRadius <= {field}"
                    ),
                ));
            }
        }
    }
    Ok(())
}

fn validate_asymmetric_i_profile(profile: &AuthoredRecord, path: &str) -> Result<(), ExportError> {
    let bottom_width = positive_decimal_length(profile, "BottomFlangeWidth", path)?;
    let depth = positive_decimal_length(profile, "OverallDepth", path)?;
    let web = positive_decimal_length(profile, "WebThickness", path)?;
    let bottom_thickness = positive_decimal_length(profile, "BottomFlangeThickness", path)?;
    let top_width = positive_decimal_length(profile, "TopFlangeWidth", path)?;
    let zero = (ScaledRatio::ZERO, 1);
    for (field, width) in [
        ("BottomFlangeWidth", bottom_width),
        ("TopFlangeWidth", top_width),
    ] {
        if compare_decimal_sum((web, 1), zero, width) != Ordering::Less {
            return Err(invalid(
                &format!("{path}.WebThickness"),
                format_args!(
                    "IfcAsymmetricIShapeProfileDef.ValidWebThickness requires WebThickness < {field}"
                ),
            ));
        }
    }
    // The released sum rule is conditional. An absent top thickness does
    // not imply an equal flange or a separate bound on the bottom thickness.
    if supplied_field(profile, "TopFlangeThickness").is_some() {
        let top_thickness = positive_decimal_length(profile, "TopFlangeThickness", path)?;
        if compare_decimal_sum((bottom_thickness, 1), (top_thickness, 1), depth) != Ordering::Less {
            return Err(invalid(
                &format!("{path}.TopFlangeThickness"),
                "IfcAsymmetricIShapeProfileDef.ValidFlangeThickness requires BottomFlangeThickness + TopFlangeThickness < OverallDepth",
            ));
        }
    }
    for (radius_field, width_field, width, rule) in [
        (
            "BottomFlangeFilletRadius",
            "BottomFlangeWidth",
            bottom_width,
            "ValidBottomFilletRadius",
        ),
        (
            "TopFlangeFilletRadius",
            "TopFlangeWidth",
            top_width,
            "ValidTopFilletRadius",
        ),
    ] {
        if let Some(radius) = optional_nonnegative_decimal_length(profile, radius_field, path)? {
            if compare_decimal_sum((web, 1), (radius, 2), width) == Ordering::Greater {
                return Err(invalid(
                    &format!("{path}.{radius_field}"),
                    format_args!(
                        "IfcAsymmetricIShapeProfileDef.{rule} requires WebThickness + 2 * {radius_field} <= {width_field}"
                    ),
                ));
            }
        }
    }
    for radius in ["BottomFlangeEdgeRadius", "TopFlangeEdgeRadius"] {
        let _ = optional_nonnegative_decimal_length(profile, radius, path)?;
    }
    for slope in ["BottomFlangeSlope", "TopFlangeSlope"] {
        if supplied_field(profile, slope)
            .is_some_and(|value| !value.as_f64().is_some_and(f64::is_finite))
        {
            return Err(invalid(
                &format!("{path}.{slope}"),
                "IfcPlaneAngleMeasure requires a finite numeric value",
            ));
        }
    }
    Ok(())
}

pub(crate) fn authored_reference_alias(reference: &Value) -> Option<&str> {
    reference
        .as_object()
        .filter(|reference| reference.len() == 1)
        .and_then(|reference| reference.get("ref"))
        .and_then(Value::as_str)
        .filter(|key| !key.is_empty())
}

fn authored_ref_key<'a>(reference: Option<&'a Value>, path: &str) -> Result<&'a str, ExportError> {
    reference
        .and_then(authored_reference_alias)
        .ok_or_else(|| invalid(path, r#"expected exactly {"ref":"id"}"#))
}

/// Do not add a second inverse edge to a native endpoint already used by an
/// explicit schema-driven relationship. Record aliases cannot shadow a native
/// ID; the existing raw record writer still checks its own field syntax/types.
pub(crate) fn reject_native_flow_control_overlap(
    records: &[AuthoredRecord],
    flows: &BTreeSet<&str>,
    controls: &BTreeSet<&str>,
) -> Result<(), String> {
    let control_aliases: BTreeSet<_> = records
        .iter()
        .filter_map(|record| {
            let guid = record.authored_global_id()?;
            if controls.contains(guid) {
                record.key.as_deref()
            } else {
                None
            }
        })
        .collect();
    for (i, record) in records.iter().enumerate() {
        if record.entity != "IfcRelFlowControlElements" {
            continue;
        }
        let at = row_path(i, record);
        let flow_at = format!("{at}.fields.RelatingFlowElement");
        if let Ok(id) = authored_ref_key(record.fields.get("RelatingFlowElement"), &flow_at) {
            if flows.contains(id) {
                return Err(format!(
                    "{flow_at}: '{id}' already has a native flow-control relationship (HasControlElements allows at most one)"
                ));
            }
        }
        if let Some(members) = record
            .fields
            .get("RelatedControlElements")
            .and_then(Value::as_array)
        {
            for (j, member) in members.iter().enumerate() {
                let loc = format!("{at}.fields.RelatedControlElements[{j}]");
                if let Ok(id) = authored_ref_key(Some(member), &loc) {
                    if controls.contains(id) || control_aliases.contains(id) {
                        return Err(format!(
                            "{loc}: '{id}' already has a native flow-control relationship (AssignedToFlowElement allows at most one)"
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

pub(crate) enum FootprintCurve {
    Direct(Id),
    IndexedSegments(Id),
}

pub(crate) enum ReferenceSweep {
    Straight(Id),
    Tapered(Id),
    FixedReference(Id),
    SurfaceCurve(Id),
    Revolved(Id),
}

impl ReferenceSweep {
    pub(crate) fn geometry_and_type(self) -> (Id, &'static str) {
        match self {
            Self::Straight(id) | Self::Revolved(id) => (id, "SweptSolid"),
            Self::Tapered(id) | Self::FixedReference(id) | Self::SurfaceCurve(id) => {
                (id, "AdvancedSweptSolid")
            }
        }
    }
}

/// The exact native owner of an explicitly attached IfcShapeAspect.
#[derive(Clone, Copy)]
pub(crate) enum ShapeAspectOwner {
    ProductDefinitionShape(Id),
    RepresentationMap(Id),
}

impl ShapeAspectOwner {
    fn reference(self) -> (Id, &'static str) {
        match self {
            Self::ProductDefinitionShape(id) => (id, "IfcProductDefinitionShape"),
            Self::RepresentationMap(id) => (id, "IfcRepresentationMap"),
        }
    }
}

/// One reference namespace for native property references and graph records.
/// Native indexes cannot change between reservation and emission.
pub(crate) struct PreparedRecords<'data, 'index> {
    planned: Vec<PlannedRecord<'data>>,
    aliases: BTreeMap<&'data str, (Id, &'data AuthoredRecord)>,
    shape_aspect_owners: BTreeMap<&'data str, (ShapeAspectOwner, &'data AuthoredRecord)>,
    native_ids: &'index BTreeMap<&'data str, Id>,
    native_classes: &'index BTreeMap<&'data str, &'data str>,
}

impl<'data> PreparedRecords<'data, '_> {
    /// A native and a raw IfcRelConnectsPorts row share the same inverse slots.
    /// Check them independently; IFC permits one incoming and one outgoing row.
    pub(crate) fn validate_mixed_port_connections(
        &self,
        native: &[PortConnectionData],
    ) -> Result<(), ExportError> {
        if native.is_empty() || self.planned.is_empty() {
            return Ok(());
        }
        let outgoing = native
            .iter()
            .map(|connection| connection.relating_port_id.as_str())
            .collect::<BTreeSet<_>>();
        let incoming = native
            .iter()
            .map(|connection| connection.related_port_id.as_str())
            .collect::<BTreeSet<_>>();
        for planned in &self.planned {
            let record = planned.record;
            if record.entity != "IfcRelConnectsPorts" {
                continue;
            }
            let at = row_path(planned.index, record);
            for (field, inverse, native_role) in [
                ("RelatingPort", "ConnectedTo", &outgoing),
                ("RelatedPort", "ConnectedFrom", &incoming),
            ] {
                let loc = format!("{at}.fields.{field}");
                // Native IDs are exact and raw record aliases cannot shadow them.
                // The raw writer still performs its existing reference checks.
                if let Ok(key) = authored_ref_key(record.fields.get(field), &loc) {
                    if native_role.contains(key) {
                        return Err(invalid(
                            &loc,
                            format_args!(
                                "port '{key}' already has a native {inverse} relationship (IFC allows at most one)"
                            ),
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    /// Validate type identity and classified-field ownership for the explicitly
    /// supported native occurrence classes across both native and raw bindings.
    pub(crate) fn validate_native_type_bindings(
        &self,
        native_types: &'data [TypeData],
        native_objects: &'data [ObjectData],
    ) -> Result<(), ExportError> {
        if !self
            .native_classes
            .values()
            .any(|class| type_binding_rule(class).is_some())
        {
            return Ok(());
        }
        let predefined = native_objects
            .iter()
            .filter(|ob| ob.predefined_type.is_some())
            .filter_map(|ob| ob.id.as_deref())
            .collect::<BTreeSet<_>>();
        let door_operations = native_objects
            .iter()
            .filter(|ob| {
                ob.door_operation_type.is_some() || ob.user_defined_operation_type.is_some()
            })
            .filter_map(|ob| ob.id.as_deref())
            .collect::<BTreeSet<_>>();
        let window_partitions = native_objects
            .iter()
            .filter(|ob| {
                ob.window_partitioning_type.is_some() || ob.user_defined_partitioning_type.is_some()
            })
            .filter_map(|ob| ob.id.as_deref())
            .collect::<BTreeSet<_>>();
        let rule_for = |id: &str| {
            self.native_classes
                .get(id)
                .and_then(|class| type_binding_rule(class))
        };
        let require_unset = |id: &str, path: &str, rule: &TypeBindingRule| {
            if predefined.contains(id) {
                if rule.occurrence_with_undefined_type {
                    return Err(invalid(path, format_args!(
                        "{} '{id}' may supply its occurrence predefined_type only with an explicit NOTDEFINED on the assigned {} (IFC 4.3.2.0 §4.1.6.1)",
                        rule.subject, rule.type_class
                    )));
                }
                let condition = if rule.type_enum_required {
                    ""
                } else {
                    " that defines PredefinedType"
                };
                return Err(invalid(path, format_args!(
                    "{} '{id}' must omit its occurrence predefined_type when assigned an {}{condition} (IFC 4.3.2.0 Table {})",
                    rule.subject, rule.type_class, rule.occurrence_table
                )));
            }
            if rule.type_class == "IfcDoorType" && door_operations.contains(id) {
                return Err(invalid(path, format_args!(
                    "door '{id}' must omit its occurrence door_operation_type and user_defined_operation_type when assigned an IfcDoorType (IFC 4.3.2.0 Table {})",
                    rule.occurrence_table
                )));
            }
            if rule.type_class == "IfcWindowType" && window_partitions.contains(id) {
                return Err(invalid(path, format_args!(
                    "window '{id}' must omit its occurrence window_partitioning_type and user_defined_partitioning_type when assigned an IfcWindowType (IFC 4.3.2.0 Table {})",
                    rule.occurrence_table
                )));
            }
            Ok(())
        };
        let mut assigned = BTreeSet::new();
        for (index, ty) in native_types.iter().enumerate() {
            for id in &ty.occurrence_ids {
                if let Some(rule) = rule_for(id) {
                    if rule.occurrence_with_undefined_type {
                        if ty.ifc_class.eq_ignore_ascii_case(rule.type_class)
                            && ty
                                .predefined_type
                                .as_deref()
                                .is_some_and(|value| value != "NOTDEFINED")
                        {
                            require_unset(id, &format!("types[{index}].occurrence_ids"), &rule)?;
                        }
                    } else if rule.type_enum_required {
                        require_unset(id, "types[].occurrence_ids", &rule)?;
                    } else if ty.predefined_type.is_some() {
                        require_unset(id, &format!("types[{index}].occurrence_ids"), &rule)?;
                    }
                    assigned.insert(id.as_str());
                }
            }
        }
        let native_type_enums: BTreeMap<_, _> = native_types
            .iter()
            .filter(|ty| !ty.id.is_empty())
            .filter_map(|ty| {
                ty.predefined_type
                    .as_deref()
                    .map(|value| (ty.id.as_str(), value))
            })
            .collect();
        for planned in &self.planned {
            let record = planned.record;
            if record.entity != "IfcRelDefinesByType" {
                continue;
            }
            let Some(members) = record
                .fields
                .get("RelatedObjects")
                .and_then(Value::as_array)
            else {
                continue;
            };
            let at = row_path(planned.index, record);
            let mut required_types = BTreeSet::new();
            let mut check_authored_type_enum = Vec::new();
            for (i, member) in members.iter().enumerate() {
                let loc = format!("{at}.fields.RelatedObjects[{i}]");
                let Ok(id) = authored_ref_key(Some(member), &loc) else {
                    continue; // The generic writer reports malformed reference fields.
                };
                let Some(rule) = rule_for(id) else {
                    continue;
                };
                if rule.type_enum_required && !rule.occurrence_with_undefined_type {
                    require_unset(id, &loc, &rule)?;
                }
                if !assigned.insert(id) {
                    return Err(invalid(
                        &loc,
                        format_args!(
                            "{} '{id}' already has a type (IsTypedBy allows at most one)",
                            rule.subject
                        ),
                    ));
                }
                required_types.insert(rule.type_class);
                if !rule.type_enum_required || rule.occurrence_with_undefined_type {
                    check_authored_type_enum.push((id, loc, rule));
                }
            }
            if !required_types.is_empty() {
                let loc = format!("{at}.fields.RelatingType");
                let alias = authored_ref_key(record.fields.get("RelatingType"), &loc)?;
                for expected in required_types {
                    self.entity_reference(alias, expected, &loc)?;
                }
                let (has_enum, authored_enum) = self.aliases.get(alias).map_or_else(
                    || {
                        let value = native_type_enums.get(alias).copied();
                        (value.is_some(), value)
                    },
                    |(_, ty)| {
                        let value = supplied_field(ty, "PredefinedType");
                        (value.is_some(), value.and_then(Value::as_str))
                    },
                );
                for (id, loc, rule) in check_authored_type_enum {
                    let conflict = if rule.occurrence_with_undefined_type {
                        authored_enum.is_some_and(|value| value != "NOTDEFINED")
                    } else {
                        has_enum
                    };
                    if conflict {
                        require_unset(id, &loc, &rule)?;
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn native_ids(&self) -> &BTreeMap<&'data str, Id> {
        self.native_ids
    }

    pub(crate) fn native_classes(&self) -> &BTreeMap<&'data str, &'data str> {
        self.native_classes
    }

    fn resolve(&self, alias: &str) -> Option<(Id, &'data str)> {
        self.aliases
            .get(alias)
            .map(|&(id, record)| (id, record.entity.as_str()))
            .or_else(|| {
                self.native_ids
                    .get(alias)
                    .zip(self.native_classes.get(alias))
                    .map(|(&id, &class)| (id, class))
            })
    }

    /// Resolve a model-authored alias under IFC's PropertyReference type.
    pub(crate) fn object_reference(&self, alias: &str, path: &str) -> Result<Id, ExportError> {
        Schema::load()?.select_reference("IfcObjectReferenceSelect", alias, path, &|key| {
            self.resolve(key)
        })
    }

    /// Resolve a record alias or explicit GlobalId as the requested IFC entity
    /// or one of its declared subtypes. Does not read external resources.
    pub(crate) fn entity_reference(
        &self,
        alias: &str,
        expected: &str,
        path: &str,
    ) -> Result<Id, ExportError> {
        let (id, actual) = self.resolve(alias).ok_or_else(|| {
            invalid(
                path,
                format_args!("unknown authored IFC record reference {alias:?}"),
            )
        })?;
        if !Schema::load()?.is_subtype(actual, expected) {
            return Err(invalid(
                path,
                format_args!(
                    "reference {alias:?} has IFC class {actual}; expected {expected} or a subtype"
                ),
            ));
        }
        Ok(id)
    }

    /// Resolve only the exact existing concrete classification reference.
    pub(crate) fn classification_reference(&self, alias: &str, path: &str) -> Result<Id, ExportError> {
        self.exact_authored_record(alias, "IfcClassificationReference", path)
            .map(|(id, _)| id)
    }

    pub(crate) fn authored_connection_volume(
        &self,
        key: &str,
        path: &str,
    ) -> Result<Id, ExportError> {
        // The raw graph keeps and validates the required/optional solid-or-shell
        // slots. This native binding does not construct or change either solid.
        self.exact_authored_record(key, "IfcConnectionVolumeGeometry", path)
            .map(|(id, _)| id)
    }

    /// Bind one existing raw task quantity without writing a value or unit.
    pub(crate) fn authored_task_quantity(&self, key: &str, path: &str) -> Result<Id, ExportError> {
        self.exact_authored_record(key, "IfcMeasureWithUnit", path)
            .map(|(id, _)| id)
    }

    /// Reuse an existing space-side surface for an explicitly selected boundary level.
    pub(crate) fn authored_space_boundary_connection(
        &self,
        key: &str,
        path: &str,
        boundary_kind: crate::BoundaryKind,
        level: crate::SpaceBoundaryLevel,
        standalone: bool,
        project_length: IfcLength,
    ) -> Result<Id, ExportError> {
        let (id, connection) = self.exact_authored_record(key, "IfcConnectionSurfaceGeometry", path)?;
        if supplied_field(connection, "SurfaceOnRelatedElement").is_some() {
            return Err(invalid(
                &format!("{path}.SurfaceOnRelatedElement"),
                if level == crate::SpaceBoundaryLevel::Second {
                    "this second-level route allows only the authored relating space-side surface"
                } else {
                    "this first-level route allows only the authored relating space-side surface"
                },
            ));
        }
        let at = format!("{path}.SurfaceOnRelatingElement");
        let surface_key = authored_ref_key(connection.fields.get("SurfaceOnRelatingElement"), &at)?;
        if level == crate::SpaceBoundaryLevel::Second {
            self.second_level_bounded_plane(surface_key, &at, standalone, project_length)?;
            return Ok(id);
        }
        let (_, surface) = self.exact_authored_record_for_classes(
            surface_key,
            &[
                "IfcSurfaceOfLinearExtrusion",
                "IfcFaceBasedSurfaceModel",
                "IfcCurveBoundedPlane",
            ],
            &at,
        )?;
        if surface.entity == "IfcFaceBasedSurfaceModel" {
            if boundary_kind != crate::BoundaryKind::Physical {
                return Err(invalid(
                    &at,
                    "an authored IfcFaceBasedSurfaceModel requires a PHYSICAL first-level space boundary",
                ));
            }
            // The schema-record writer checks and emits the same authored
            // face sets, faces and loops. Do not construct or retessellate them.
            return Ok(id);
        }
        if surface.entity == "IfcCurveBoundedPlane" {
            self.first_level_bounded_plane(surface, &at, project_length)?;
            return Ok(id);
        }
        let depth = surface.fields.get("Depth").and_then(Value::as_f64);
        if !depth.is_some_and(|depth| depth.is_finite() && depth > 0.0) {
            return Err(invalid(
                &format!("{at}.Depth"),
                "IfcSurfaceOfLinearExtrusion.DepthGreaterZero requires positive depth",
            ));
        }
        let profile_at = format!("{at}.SweptCurve");
        let profile_key = authored_ref_key(surface.fields.get("SweptCurve"), &profile_at)?;
        self.entity_reference(profile_key, "IfcProfileDef", &profile_at)?;
        let (_, profile) = self.aliases.get(profile_key).ok_or_else(|| {
            invalid(
                &profile_at,
                format_args!("expected an authored IfcProfileDef at {profile_key:?}"),
            )
        })?;
        let profile_type = profile.fields.get("ProfileType").and_then(Value::as_str);
        if !profile_type.is_some_and(|label| label.eq_ignore_ascii_case("CURVE")) {
            return Err(invalid(
                &format!("{profile_at}.ProfileType"),
                "IfcSweptSurface.SweptCurveType requires CURVE",
            ));
        }
        Ok(id)
    }

    /// Preserve a plane already bounded by authored 2D curves, without deriving geometry.
    fn first_level_bounded_plane(
        &self,
        surface: &AuthoredRecord,
        path: &str,
        project_length: IfcLength,
    ) -> Result<(), ExportError> {
        let outer = surface.fields.get("OuterBoundary");
        let outer_at = format!("{path}.OuterBoundary");
        let outer_class = authored_ref_key(outer, &outer_at)
            .ok()
            .and_then(|key| self.aliases.get(key))
            .map(|(_, row)| row.entity.as_str());
        let indexed = outer_class == Some("IfcIndexedPolyCurve");
        let polyline = outer_class == Some("IfcPolyline");
        let inner_at = format!("{path}.InnerBoundaries");
        let inner = surface
            .fields
            .get("InnerBoundaries")
            .and_then(Value::as_array)
            .filter(|curves| polyline || curves.is_empty())
            .ok_or_else(|| {
                invalid(
                    &inner_at,
                    if indexed {
                        "the first-level authored indexed plane requires an explicit empty InnerBoundaries list"
                    } else if polyline {
                        "the first-level authored polygonal plane requires an explicit InnerBoundaries list"
                    } else {
                        "the first-level authored circular plane requires an explicit empty InnerBoundaries list"
                    },
                )
            })?;
        self.authored_bounded_plane_basis(surface, path)?;

        if polyline {
            return self.authored_polyline_plane_region(outer, inner, path, project_length);
        }
        if indexed {
            return self.indexed_space_boundary_outer(outer, &outer_at, project_length);
        }
        let circle_path = outer_at;
        let (_, circle) = self.authored_record_reference(outer, "IfcCircle", &circle_path)?;
        positive_length(circle, "Radius", &circle_path)?;
        let circle_pose_path = format!("{circle_path}.Position");
        let circle_pose = circle.fields.get("Position").ok_or_else(|| {
            invalid(&circle_pose_path, "expected an authored IfcAxis2Placement2D")
        })?;
        self.authored_axis2_placement_2d(circle_pose, &circle_pose_path)
            .map(|_| ())
    }

    /// Validate loops for the existing straight region without changing its IFC graph.
    fn authored_polyline_plane_region(
        &self,
        outer: Option<&Value>,
        inner: &[Value],
        path: &str,
        project_length: IfcLength,
    ) -> Result<(), ExportError> {
        let outer = self.read_closed_polygon(outer, &format!("{path}.OuterBoundary"))?;
        if inner.is_empty() {
            return Ok(());
        }
        let inner_at = format!("{path}.InnerBoundaries");
        let holes = inner
            .iter()
            .enumerate()
            .map(|(i, curve)| {
                self.read_closed_polygon(Some(curve), &format!("{inner_at}[{i}]"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        // Work in authored surface UVs and IFC project units. Do not re-encode them.
        check_profile_voids(&outer, &holes, project_length.context_precision(), &inner_at)
    }

    fn second_level_bounded_plane(
        &self,
        key: &str,
        path: &str,
        standalone: bool,
        project_length: IfcLength,
    ) -> Result<(), ExportError> {
        // Keep the rejection of the old first-level-only resource routes.
        if self.aliases.get(key).is_some_and(|(_, row)| {
            matches!(
                row.entity.as_str(),
                "IfcSurfaceOfLinearExtrusion" | "IfcFaceBasedSurfaceModel"
            )
        }) {
            return Err(invalid(
                path,
                "this resource requires explicit level: first; the second-level route requires an authored IfcCurveBoundedPlane",
            ));
        }
        let (_, plane) = self.exact_authored_record(key, "IfcCurveBoundedPlane", path)?;
        let inner_at = format!("{path}.InnerBoundaries");
        let inner = plane
            .fields
            .get("InnerBoundaries")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                invalid(
                    &inner_at,
                    "the second-level authored polygonal plane requires an explicit InnerBoundaries list",
                )
            })?;
        let outer = plane.fields.get("OuterBoundary");
        let at = format!("{path}.OuterBoundary");
        if !inner.is_empty() {
            if !standalone {
                return Err(invalid(
                    &inner_at,
                    "this native second-level route requires an explicit empty InnerBoundaries list unless the boundary is standalone (no parent, child, or corresponding links)",
                ));
            }
            self.authored_record_reference(outer, "IfcPolyline", &at)?;
            self.authored_bounded_plane_basis(plane, path)?;
            return self.authored_polyline_plane_region(outer, inner, path, project_length);
        }
        self.authored_bounded_plane_basis(plane, path)?;
        let key = authored_ref_key(outer, &at)?;
        match self.aliases.get(key).map(|(_, row)| row.entity.as_str()) {
            Some("IfcCircle") => Err(invalid(
                &at,
                "this curve requires explicit level: first in the current native route; the second-level route requires an authored polygonal boundary",
            )),
            Some("IfcIndexedPolyCurve") => {
                self.indexed_space_boundary_outer(outer, &at, project_length)
            }
            _ => self.read_closed_polygon(outer, &at).map(|_| ()),
        }
    }

    fn indexed_space_boundary_outer(
        &self,
        outer: Option<&Value>,
        at: &str,
        project_length: IfcLength,
    ) -> Result<(), ExportError> {
        self.read_indexed_region(
            outer,
            at,
            project_length.context_precision(),
            "indexed outer boundary",
        )
        .map(|_| ())
    }

    /// Validate an authored 2D indexed ring without rebuilding its point bank.
    fn read_indexed_region(
        &self,
        ring: Option<&Value>,
        at: &str,
        precision: f64,
        subject: &'static str,
    ) -> Result<Vec<[f64; 2]>, ExportError> {
        let (_, curve) = self.authored_record_reference(ring, "IfcIndexedPolyCurve", at)?;
        if supplied_field(curve, "Segments").is_none() {
            return self.read_closed_polygon_curve(
                ring,
                at,
                PolygonCurveMode::IndexedImplicit { precision, subject },
            );
        }
        if supplied_field(curve, "SelfIntersect").and_then(Value::as_bool) == Some(true) {
            return Err(invalid(
                &format!("{at}.SelfIntersect"),
                format_args!("an {subject} cannot declare SelfIntersect true"),
            ));
        }
        let polygon =
            self.read_closed_polygon_curve(ring, at, PolygonCurveMode::IndexedStraight)?;
        // The scratch traversal joins segment groups and drops only the closing
        // duplicate. The original groups and every point-bank row stay on wire.
        for (i, (&a, &b)) in polygon
            .iter()
            .zip(polygon.iter().cycle().skip(1))
            .enumerate()
        {
            if (a[0] - b[0]).hypot(a[1] - b[1]) <= precision {
                return Err(invalid(
                    &format!("{at}.Segments"),
                    format_args!(
                        "{subject} edge {} has endpoints that coincide at IFC context precision",
                        i + 1
                    ),
                ));
            }
        }
        Ok(polygon)
    }

    fn authored_bounded_plane_basis(
        &self,
        surface: &AuthoredRecord,
        path: &str,
    ) -> Result<(), ExportError> {
        let plane_path = format!("{path}.BasisSurface");
        let (_, plane) = self.authored_record_reference(
            surface.fields.get("BasisSurface"),
            "IfcPlane",
            &plane_path,
        )?;
        let plane_pose_path = format!("{plane_path}.Position");
        let plane_pose = plane.fields.get("Position").ok_or_else(|| {
            invalid(&plane_pose_path, "expected an authored IfcAxis2Placement3D")
        })?;
        self.solid_position(plane_pose, &plane_pose_path)
    }

    /// Verify the supplied fill boundary rings without creating or changing any IFC records.
    pub(crate) fn annotation_fill_area(
        &self,
        key: &str,
        path: &str,
        project_length: IfcLength,
    ) -> Result<Id, ExportError> {
        let (id, area) = self.exact_authored_record(key, "IfcAnnotationFillArea", path)?;
        let outer = self.read_closed_polygon(
            area.fields.get("OuterBoundary"),
            &format!("{path}.OuterBoundary"),
        )?;
        let inner_at = format!("{path}.InnerBoundaries");
        if let Some(inner) = supplied_field(area, "InnerBoundaries") {
            let curves = inner
                .as_array()
                .filter(|curves| !curves.is_empty())
                .ok_or_else(|| {
                    invalid(&inner_at, "requires a nonempty authored set of inner curves")
                })?;
            let precision = project_length.context_precision();
            let inner = curves
                .iter()
                .enumerate()
                .map(|(i, curve)| {
                    let at = format!("{inner_at}[{i}]");
                    let key = authored_ref_key(Some(curve), &at)?;
                    if self
                        .aliases
                        .get(key)
                        .is_some_and(|(_, row)| row.entity == "IfcIndexedPolyCurve")
                    {
                        return self.read_indexed_region(
                            Some(curve),
                            &at,
                            precision,
                            "indexed inner void",
                        );
                    }
                    self.read_closed_polygon(Some(curve), &at)
                })
                .collect::<Result<Vec<_>, _>>()?;
            check_profile_voids(&outer, &inner, precision, &inner_at)?;
        }
        Ok(id)
    }

    /// Check the authored plan text resource without constructing its placement,
    /// extent, literal or styling. The graph writer owns the original record.
    pub(crate) fn annotation_text(&self, key: &str, path: &str) -> Result<Id, ExportError> {
        let (id, text) = self.exact_authored_record(key, "IfcTextLiteralWithExtent", path)?;
        let placement_at = format!("{path}.Placement");
        let placement = supplied_field(text, "Placement")
            .ok_or_else(|| invalid(&placement_at, "requires an authored IfcAxis2Placement2D"))?;
        self.authored_axis2_placement_2d(placement, &placement_at)?;
        // IFC4X3_ADD2 IfcTextLiteralWithExtent.WR31 excludes IfcPlanarBox.
        self.authored_record_reference(
            text.fields.get("Extent"),
            "IfcPlanarExtent",
            &format!("{path}.Extent"),
        )?;
        let alignment = text.fields.get("BoxAlignment").and_then(Value::as_str);
        if !alignment.is_some_and(|value| {
            matches!(
                value,
                "top-left"
                    | "top-middle"
                    | "top-right"
                    | "middle-left"
                    | "center"
                    | "middle-right"
                    | "bottom-left"
                    | "bottom-middle"
                    | "bottom-right"
            )
        }) {
            return Err(invalid(
                &format!("{path}.BoxAlignment"),
                "IfcBoxAlignment.WR1 requires a published alignment value",
            ));
        }
        Ok(id)
    }

    /// Validate the Box Geometry contract without changing or copying the
    /// authored record. Lengths are already in the project's IFC units.
    pub(crate) fn bounding_box(&self, key: &str, path: &str) -> Result<Id, ExportError> {
        let (id, bounds) = self.exact_authored_record(key, "IfcBoundingBox", path)?;
        self.authored_point(
            bounds.fields.get("Corner"),
            &format!("{path}.Corner"),
            PointDimension::Three,
        )?;
        for field in ["XDim", "YDim", "ZDim"] {
            positive_length(bounds, field, path)?;
        }
        Ok(id)
    }

    /// Validate a 3D Reference representation item. The prepared IfcPolyline
    /// and its exact ordered point references are emitted by the raw writer.
    pub(crate) fn reference_polyline(&self, key: &str, path: &str) -> Result<Id, ExportError> {
        self.attached_polyline(key, path, PointDimension::Three)
    }

    /// Validate a 2D FootPrint representation item without changing the
    /// authored point order, project units, or open/closed state.
    pub(crate) fn footprint_polyline(
        &self,
        key: &str,
        path: &str,
        project_length: IfcLength,
    ) -> Result<FootprintCurve, ExportError> {
        let Some(&(id, curve)) = self
            .aliases
            .get(key)
            .filter(|(_, row)| row.entity == "IfcIndexedPolyCurve")
        else {
            // Keep the existing polyline contract and its diagnostics.
            return self
                .attached_polyline(key, path, PointDimension::Two)
                .map(FootprintCurve::Direct);
        };
        let (_, point_list) = self.authored_record_reference(
            curve.fields.get("Points"),
            "IfcCartesianPointList2D",
            &format!("{path}.Points"),
        )?;
        let coordinates_at = format!("{path}.Points.CoordList");
        let segments = supplied_field(curve, "Segments");
        let points = point_list
            .fields
            .get("CoordList")
            .and_then(Value::as_array)
            .filter(|points| points.len() >= 2)
            .ok_or_else(|| {
                invalid(
                    &coordinates_at,
                    if segments.is_some() {
                        "an indexed FootPrint requires at least two authored 2D points"
                    } else {
                        "an implicit-segment IfcIndexedPolyCurve requires at least two authored 2D points"
                    },
                )
            })?;
        let precision = project_length.context_precision();
        let read = |index: usize, point: &Value| -> Result<[f64; 2], ExportError> {
            let at = format!("{coordinates_at}[{index}]");
            let [x, y] = Self::finite_indexed_profile_point(point, &at)? else {
                unreachable!("validated 2D coordinate count")
            };
            Ok([x.as_f64().unwrap(), y.as_f64().unwrap()])
        };
        let check_edge = |[x, y]: [f64; 2], end: [f64; 2], index: usize| {
            if (x - end[0]).hypot(y - end[1]) <= precision {
                return Err(invalid(
                    &format!("{coordinates_at}[{index}]"),
                    "consecutive FootPrint points coincide within IFC context precision (1e-8 m)",
                ));
            }
            Ok(())
        };
        if let Some(steps) = segments {
            let segments_at = format!("{path}.Segments");
            let sections = steps.as_array().ok_or_else(|| {
                invalid(
                    &segments_at,
                    "requires an authored list of IfcLineIndex or IfcArcIndex segments",
                )
            })?;
            let sections = sections
                .iter()
                .enumerate()
                .map(|(i, step)| {
                    let at = format!("{segments_at}[{i}]");
                    let is_arc = match step.get("as").and_then(Value::as_str) {
                        Some("IfcLineIndex") => false,
                        Some("IfcArcIndex") => true,
                        _ => {
                            return Err(invalid(
                                &at,
                                "requires an authored IfcLineIndex or IfcArcIndex",
                            ))
                        }
                    };
                    let indices = Self::authored_segment_indices(step, &at)?;
                    if is_arc && indices.len() != 3 {
                        return Err(invalid(&at, "IfcArcIndex requires exactly three indices"));
                    }
                    Ok((is_arc, indices))
                })
                .collect::<Result<Vec<_>, ExportError>>()?;
            validate_segment_indices(sections.iter().map(|(_, ids)| ids.as_slice()), points.len())
                .map_err(|why| invalid(&segments_at, why))?;
            let stored = points
                .iter()
                .enumerate()
                .map(|(i, point)| read(i, point))
                .collect::<Result<Vec<_>, _>>()?;
            // Group joins repeat an endpoint by definition. Check the edges of
            // each authored traversal, not neighboring rows in the point bank.
            for (i, (is_arc, group)) in sections.iter().enumerate() {
                if *is_arc {
                    let points = [
                        &stored[group[0] - 1],
                        &stored[group[1] - 1],
                        &stored[group[2] - 1],
                    ];
                    if CircularArcGeometry::at_context_precision(
                        points.map(|xy| xy.as_slice()),
                        project_length.metres(),
                    )
                    .is_none()
                    {
                        return Err(invalid(
                            &format!("{segments_at}[{i}]"),
                            "IfcArcIndex has coincident or collinear points within IFC context precision (1e-8 m)",
                        ));
                    }
                } else {
                    for edge in group.windows(2) {
                        check_edge(stored[edge[0] - 1], stored[edge[1] - 1], edge[1] - 1)?;
                    }
                }
            }
            return Ok(FootprintCurve::IndexedSegments(id));
        }
        let mut previous = None;
        for (index, point) in points.iter().enumerate() {
            let current = read(index, point)?;
            if let Some(start) = previous {
                check_edge(start, current, index)?;
            }
            previous = Some(current);
        }
        // Keep the existing resource; the schema writer preserves its TagList,
        // optional flags and point order, including any authored closing point.
        Ok(FootprintCurve::Direct(id))
    }

    /// Validate a straight, circular or supported mixed/polygonal Reference sweep.
    /// The graph writer retains the original item and local coordinates.
    pub(crate) fn reference_swept_disk_solid(
        &self,
        key: &str,
        path: &str,
        project_length: IfcLength,
    ) -> Result<Id, ExportError> {
        let (id, solid) = self.exact_authored_record_for_classes(
            key,
            &["IfcSweptDiskSolid", "IfcSweptDiskSolidPolygonal"],
            path,
        )?;
        let polygonal = solid.entity == "IfcSweptDiskSolidPolygonal";
        let radius = positive_length(solid, "Radius", path)?;
        let outer = ScaledRatio::from_number(radius).ok_or_else(|| {
            invalid(
                &format!("{path}.Radius"),
                "cannot recover exact IFC decimal",
            )
        })?;
        if supplied_field(solid, "InnerRadius").is_some() {
            let inner = positive_decimal_length(solid, "InnerRadius", path)?;
            if compare_decimal_sum((inner, 1), (ScaledRatio::ZERO, 1), outer) != Ordering::Less {
                return Err(invalid(
                    &format!("{path}.InnerRadius"),
                    "IfcSweptDiskSolid.InnerRadiusSize requires InnerRadius < Radius",
                ));
            }
        }
        for field in ["StartParam", "EndParam"] {
            if supplied_field(solid, field).is_some() {
                return Err(invalid(
                    &format!("{path}.{field}"),
                    "explicit trims are outside this Reference attachment; omit or use null",
                ));
            }
        }
        let directrix_at = format!("{path}.Directrix");
        let key = authored_ref_key(solid.fields.get("Directrix"), &directrix_at)?;
        if polygonal {
            let (_, directrix) = self.exact_authored_record_for_classes(
                key,
                &["IfcPolyline", "IfcIndexedPolyCurve"],
                &directrix_at,
            )?;
            let indexed_points = if directrix.entity == "IfcIndexedPolyCurve" {
                Some(self.validate_indexed_polygonal_disk_line(
                    directrix,
                    &directrix_at,
                    project_length,
                )?)
            } else {
                self.validate_polygonal_disk_line(directrix, &directrix_at, project_length)?;
                None
            };
            if let Some(fillet) = optional_nonnegative_decimal_length(solid, "FilletRadius", path)? {
                let fillet_at = format!("{path}.FilletRadius");
                if fillet.parameter_cmp(outer) == Ordering::Less {
                    return Err(invalid(
                        &fillet_at,
                        "IfcSweptDiskSolidPolygonal.CorrectRadii requires FilletRadius >= Radius",
                    ));
                }
                let points_at = format!("{directrix_at}.Points");
                let (points, coordinates_at) = match indexed_points {
                    Some(points) => (points, format!("{points_at}.CoordList")),
                    None => (
                        directrix.fields["Points"]
                            .as_array()
                            .expect("validated polygonal Directrix points")
                            .as_slice(),
                        points_at,
                    ),
                };
                Self::validate_polygonal_disk_fillet(
                    points,
                    &coordinates_at,
                    fillet,
                    &fillet_at,
                    if indexed_points.is_some() {
                        "indexed polygonal Reference attachment"
                    } else {
                        "IfcSweptDiskSolidPolygonal §8.8.3.44.1"
                    },
                    |point, at| {
                        if indexed_points.is_some() {
                            let values = point
                                .as_array()
                                .expect("validated indexed polygonal Directrix point");
                            Self::disk_fillet_xyz(values, at)
                        } else {
                            let values = self.authored_point_coordinates(
                                Some(point),
                                at,
                                PointDimension::Three,
                            )?;
                            Self::disk_fillet_xyz(values, &format!("{at}.Coordinates"))
                        }
                    },
                )?;
            }
            return Ok(id);
        }
        let (_, directrix) = self.exact_authored_record_for_classes(
            key,
            &["IfcPolyline", "IfcIndexedPolyCurve", "IfcTrimmedCurve"],
            &directrix_at,
        )?;
        if directrix.entity == "IfcIndexedPolyCurve" {
            let outer = radius
                .as_f64()
                .ok_or_else(|| invalid(&format!("{path}.Radius"), "expected a finite length"))?;
            if let Some(segments) = directrix
                .fields
                .get("Segments")
                .and_then(Value::as_array)
                .filter(|segments| segments.len() == 3)
            {
                self.validate_line_arc_line_disk(directrix, segments, &directrix_at, outer, project_length)?;
            } else {
                self.validate_disk_arc(directrix, &directrix_at, outer, project_length)?;
            }
        } else if directrix.entity == "IfcTrimmedCurve" {
            self.validate_trimmed_disk_line(directrix, &directrix_at)?;
        } else {
            self.validate_disk_line(directrix, &directrix_at)?;
        }
        Ok(id)
    }

    fn validate_trimmed_disk_line(
        &self,
        curve: &AuthoredRecord,
        path: &str,
    ) -> Result<(), ExportError> {
        if curve
            .fields
            .get("MasterRepresentation")
            .and_then(Value::as_str)
            != Some("PARAMETER")
        {
            return Err(invalid(
                &format!("{path}.MasterRepresentation"),
                "this trimmed line Reference attachment requires PARAMETER",
            ));
        }
        if curve.fields.get("SenseAgreement").and_then(Value::as_bool) != Some(true) {
            return Err(invalid(
                &format!("{path}.SenseAgreement"),
                "this trimmed line Reference attachment requires true",
            ));
        }
        let start = Self::disk_line_parameter(curve, "Trim1", path)?;
        let end = Self::disk_line_parameter(curve, "Trim2", path)?;
        if start.parameter_cmp(end) != Ordering::Less {
            return Err(invalid(
                &format!("{path}.Trim2"),
                "this trimmed line Reference attachment requires Trim1 < Trim2",
            ));
        }
        let line_at = format!("{path}.BasisCurve");
        let (_, line) =
            self.authored_record_reference(curve.fields.get("BasisCurve"), "IfcLine", &line_at)?;
        self.authored_point(
            line.fields.get("Pnt"),
            &format!("{line_at}.Pnt"),
            PointDimension::Three,
        )?;
        let vector_at = format!("{line_at}.Dir");
        let (_, vector) =
            self.authored_record_reference(line.fields.get("Dir"), "IfcVector", &vector_at)?;
        self.authored_direction::<3>(
            vector.fields.get("Orientation"),
            &format!("{vector_at}.Orientation"),
        )?;
        if !vector
            .fields
            .get("Magnitude")
            .and_then(Value::as_number)
            .and_then(ScaledRatio::from_number)
            .is_some_and(|value| value.parameter_cmp(ScaledRatio::ZERO) == Ordering::Greater)
        {
            return Err(invalid(
                &format!("{vector_at}.Magnitude"),
                "this trimmed line Reference attachment requires a finite length greater than zero",
            ));
        }
        Ok(())
    }

    fn disk_line_parameter(
        curve: &AuthoredRecord,
        field: &str,
        path: &str,
    ) -> Result<ScaledRatio, ExportError> {
        // Read the exact typed SELECT and compare without converting either
        // dimensionless parameter into a length or changing the emitted graph.
        curve
            .fields
            .get(field)
            .and_then(Value::as_array)
            .and_then(|bounds| match bounds.as_slice() {
                [bound] => bound.as_object(),
                _ => None,
            })
            .filter(|bound| {
                bound.len() == 2
                    && bound.get("as").and_then(Value::as_str) == Some("IfcParameterValue")
            })
            .and_then(|bound| bound.get("value"))
            .and_then(Value::as_number)
            .and_then(ScaledRatio::from_number)
            .ok_or_else(|| {
                invalid(
                    &format!("{path}.{field}"),
                    "this trimmed line Reference attachment requires exactly one finite IfcParameterValue",
                )
            })
    }

    fn disk_polyline_points<const N: usize>(
        &self,
        polyline: &AuthoredRecord,
        path: &str,
        expected: &str,
    ) -> Result<[&'data [Value]; N], ExportError> {
        let points_at = format!("{path}.Points");
        let points = polyline
            .fields
            .get("Points")
            .and_then(Value::as_array)
            .filter(|value| value.len() == N)
            .ok_or_else(|| invalid(&points_at, expected))?;
        let mut coordinates: [&[Value]; N] = [&[]; N];
        for (i, (reference, values)) in points.iter().zip(&mut coordinates).enumerate() {
            let at = format!("{points_at}[{i}]");
            *values = self.authored_point_coordinates(Some(reference), &at, PointDimension::Three)?;
        }
        Ok(coordinates)
    }

    fn validate_disk_line(&self, polyline: &AuthoredRecord, path: &str) -> Result<(), ExportError> {
        let points = self.disk_polyline_points::<2>(
            polyline,
            path,
            "straight Directrix requires exactly two points",
        )?;
        let points_at = format!("{path}.Points");
        let mut ends = [[ScaledRatio::ZERO; 3]; 2];
        for (i, (values, coordinates)) in points.into_iter().zip(&mut ends).enumerate() {
            let at = format!("{points_at}[{i}]");
            for (slot, value) in coordinates.iter_mut().zip(values) {
                *slot = value
                    .as_number()
                    .and_then(ScaledRatio::from_number)
                    .ok_or_else(|| {
                        invalid(
                            &format!("{at}.Coordinates"),
                            "cannot recover exact IFC coordinate",
                        )
                    })?;
            }
        }
        if ends[0] == ends[1] {
            return Err(invalid(
                &points_at,
                "straight Directrix endpoints must be noncoincident",
            ));
        }
        Ok(())
    }

    fn validate_polygonal_disk_line(
        &self,
        polyline: &AuthoredRecord,
        path: &str,
        project_length: IfcLength,
    ) -> Result<(), ExportError> {
        let points_at = format!("{path}.Points");
        if let Some(points) = polyline
            .fields
            .get("Points")
            .and_then(Value::as_array)
            .filter(|points| points.len() > 3)
        {
            return Self::validate_open_disk_path(
                points,
                &points_at,
                project_length,
                "plain",
                |point, at| {
                    let values =
                        self.authored_point_coordinates(Some(point), at, PointDimension::Three)?;
                    Self::open_disk_xyz(values, at)
                },
            );
        }
        let points = self.disk_polyline_points::<3>(
            polyline,
            path,
            "polygonal Directrix requires at least three points for this attachment",
        )?;
        let mut coordinates = [[0.0; 3]; 3];
        for (values, point) in points.into_iter().zip(&mut coordinates) {
            for (value, slot) in values.iter().zip(point) {
                *slot = value.as_f64().expect("finite authored point coordinate");
            }
        }
        // Reuse the chord test only. Do not construct an arc or change the points.
        CircularArcGeometry::at_context_precision(
            coordinates.each_ref().map(|p| p.as_slice()),
            project_length.metres(),
        )
        .ok_or_else(|| {
            invalid(
                &format!("{path}.Points"),
                "polygonal Directrix must remain open and noncollinear within IFC context precision (1e-8 m)",
            )
        })?;
        Ok(())
    }

    fn disk_fillet_xyz(values: &[Value], at: &str) -> Result<[ScaledRatio; 3], ExportError> {
        let mut xyz = [ScaledRatio::ZERO; 3];
        for (slot, value) in xyz.iter_mut().zip(values) {
            *slot = value
                .as_number()
                .and_then(ScaledRatio::from_number)
                .ok_or_else(|| invalid(at, "cannot recover exact IFC coordinate"))?;
        }
        Ok(xyz)
    }

    fn validate_polygonal_disk_fillet(
        points: &[Value],
        coordinates_at: &str,
        fillet: ScaledRatio,
        fillet_at: &str,
        limit_subject: &str,
        mut read_point: impl FnMut(&Value, &str) -> Result<[ScaledRatio; 3], ExportError>,
    ) -> Result<(), ExportError> {
        let mut previous = None;
        for (index, point) in points.iter().enumerate() {
            let at = format!("{coordinates_at}[{index}]");
            let xyz = read_point(point, &at)?;
            if let Some(start) = previous {
                // Apply the same segment-length attachment check to either
                // polyline encoding (see §8.8.3.44.1, separate from CorrectRadii).
                // Compare without rounding or modifying the supplied radius.
                let endpoint = index == 1 || index + 1 == points.len();
                let multiplier = if endpoint { 1 } else { 2 };
                if disk_segment_shorter_than_fillet(start, xyz, fillet, multiplier) {
                    let limit = if endpoint {
                        "the end segment length"
                    } else {
                        "half the inner segment length"
                    };
                    return Err(invalid(
                        fillet_at,
                        format_args!(
                            "{limit_subject} requires FilletRadius <= {limit} at Directrix segment {} (zero-based)",
                            index - 1
                        ),
                    ));
                }
            }
            previous = Some(xyz);
        }
        Ok(())
    }

    fn validate_indexed_polygonal_disk_line(
        &self,
        curve: &AuthoredRecord,
        path: &str,
        project_length: IfcLength,
    ) -> Result<&'data [Value], ExportError> {
        if supplied_field(curve, "Segments").is_some() {
            return Err(invalid(
                &format!("{path}.Segments"),
                "IfcSweptDiskSolidPolygonal.DirectrixIsPolyline requires omitted or null Segments",
            ));
        }
        if supplied_field(curve, "SelfIntersect").and_then(Value::as_bool) == Some(true) {
            return Err(invalid(
                &format!("{path}.SelfIntersect"),
                "the swept disk Directrix must not self-intersect",
            ));
        }
        let points_at = format!("{path}.Points");
        let (_, point_list) = self.authored_record_reference(
            curve.fields.get("Points"),
            "IfcCartesianPointList3D",
            &points_at,
        )?;
        let coordinates_at = format!("{points_at}.CoordList");
        let points = point_list
            .fields
            .get("CoordList")
            .and_then(Value::as_array)
            .filter(|points| points.len() >= 2)
            .ok_or_else(|| invalid(&coordinates_at, "indexed Directrix requires at least two 3D points"))?;
        Self::validate_open_disk_path(
            points,
            &coordinates_at,
            project_length,
            "indexed",
            |point, at| {
                let values = point
                    .as_array()
                    .ok_or_else(|| invalid(at, "expected three finite coordinates"))?;
                Self::open_disk_xyz(values, at)
            },
        )?;
        Ok(points)
    }

    fn open_disk_xyz(values: &[Value], at: &str) -> Result<[f64; 3], ExportError> {
        if values.len() != 3 {
            return Err(invalid(at, "expected three finite coordinates"));
        }
        let mut xyz = [0.0; 3];
        for (slot, value) in xyz.iter_mut().zip(values) {
            *slot = value
                .as_f64()
                .filter(|value| value.is_finite())
                .ok_or_else(|| invalid(at, "expected three finite coordinates"))?;
        }
        Ok(xyz)
    }

    fn validate_open_disk_path(
        points: &[Value],
        coordinates_at: &str,
        project_length: IfcLength,
        kind: &str,
        mut read_point: impl FnMut(&Value, &str) -> Result<[f64; 3], ExportError>,
    ) -> Result<(), ExportError> {
        let precision = project_length.context_precision();
        let mut seen = BTreeSet::new();
        let mut first = None;
        let mut previous = None;
        let distance = |a: [f64; 3], b: [f64; 3]| {
            (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
        };
        for (index, point) in points.iter().enumerate() {
            let at = format!("{coordinates_at}[{index}]");
            let xyz = read_point(point, &at)?;
            if previous.is_some_and(|prev| distance(prev, xyz) <= precision) {
                return Err(invalid(
                    &at,
                    "consecutive Directrix points coincide within IFC context precision (1e-8 m)",
                ));
            }
            // Exact repeated vertices and closed paths are outside this open
            // attachment. No points are deduplicated and no geometry is emitted here.
            if !seen.insert(xyz.map(|value| if value == 0.0 { 0 } else { value.to_bits() }))
                || (index + 1 == points.len()
                    && first.is_some_and(|origin| distance(origin, xyz) <= precision))
            {
                return Err(invalid(
                    &at,
                    format_args!("{kind} Directrix repeats a vertex or closes the open path"),
                ));
            }
            first.get_or_insert(xyz);
            previous = Some(xyz);
        }
        Ok(())
    }

    /// Reuse an authored open minor arc with one forward tangent straight run at each end.
    fn validate_line_arc_line_disk(
        &self,
        curve: &AuthoredRecord,
        steps: &[Value],
        path: &str,
        outer_radius: f64,
        project_length: IfcLength,
    ) -> Result<(), ExportError> {
        let segments_at = format!("{path}.Segments");
        let mut segments = [Vec::new(), Vec::new(), Vec::new()];
        let expected = [("IfcLineIndex", 2), ("IfcArcIndex", 3), ("IfcLineIndex", 2)];
        for (i, ((step, indices), (class, count))) in steps
            .iter()
            .zip(&mut segments)
            .zip(expected)
            .enumerate()
        {
            let at = format!("{segments_at}[{i}]");
            if step.get("as").and_then(Value::as_str) != Some(class) {
                return Err(invalid(&at, format_args!("expected authored {class}")));
            }
            *indices = Self::authored_segment_indices(step, &at)?;
            if indices.len() != count {
                return Err(invalid(
                    &at,
                    format_args!("{class} requires {count} one-based indices for this Reference attachment"),
                ));
            }
        }
        if supplied_field(curve, "SelfIntersect").and_then(Value::as_bool) == Some(true) {
            return Err(invalid(
                &format!("{path}.SelfIntersect"),
                "the swept disk Directrix must not self-intersect",
            ));
        }
        let (_, points) = self.authored_record_reference(
            curve.fields.get("Points"),
            "IfcCartesianPointList3D",
            &format!("{path}.Points"),
        )?;
        let at = format!("{path}.Points.CoordList");
        let rows = points
            .fields
            .get("CoordList")
            .and_then(Value::as_array)
            .ok_or_else(|| invalid(&at, "expected authored 3D coordinates"))?;
        validate_segment_indices(segments.iter().map(Vec::as_slice), rows.len())
            .map_err(|why| invalid(&segments_at, format_args!("IfcConsecutiveSegments: {why}")))?;
        let requested = [
            segments[0][0], segments[1][0], segments[1][1], segments[1][2], segments[2][1],
        ];
        if requested.into_iter().collect::<BTreeSet<_>>().len() != 5 {
            return Err(invalid(&segments_at, "line-arc-line Directrix must be open and use distinct vertices"));
        }
        let mut coordinates = [[0.0; 3]; 5];
        for (index, xyz) in requested.into_iter().zip(&mut coordinates) {
            let point = format!("{at}[{}]", index - 1);
            let fields = rows[index - 1]
                .as_array()
                .filter(|values| values.len() == 3)
                .ok_or_else(|| invalid(&point, "expected three finite coordinates"))?;
            for (value, component) in fields.iter().zip(xyz) {
                *component = value
                    .as_f64()
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| invalid(&point, "expected three finite coordinates"))?;
            }
        }
        let [inlet, start, middle, end, outlet] = coordinates.each_ref().map(|row| row.as_slice());
        let metres = project_length.metres();
        let arc = CircularArcGeometry::at_context_precision([start, middle, end], metres)
            .ok_or_else(|| invalid(&segments_at, "IfcArcIndex has coincident or collinear points within IFC context precision (1e-8 m)"))?;
        if !arc.sweep_radius_fits(outer_radius * metres) {
            return Err(invalid(
                path,
                "IfcSweptDiskSolid arc radius must be greater than the authored disk Radius",
            ));
        }
        arc.validate_forward_tangent_runs([inlet, start, middle, end, outlet], metres)
            .map_err(|why| invalid(&segments_at, why))
    }

    fn read_indexed_arc_points(
        &self,
        curve: &AuthoredRecord,
        path: &str,
        self_intersect_error: &str,
    ) -> Result<[&'data [Value]; 3], ExportError> {
        let segments_at = format!("{path}.Segments");
        let bad_segments = || {
            invalid(
                &segments_at,
                "curved Directrix requires exactly one IfcArcIndex",
            )
        };
        let segment = curve
            .fields
            .get("Segments")
            .and_then(Value::as_array)
            .filter(|segments| segments.len() == 1)
            .map(|segments| &segments[0])
            .filter(|segment| segment.get("as").and_then(Value::as_str) == Some("IfcArcIndex"))
            .ok_or_else(bad_segments)?;
        let indices = segment
            .get("value")
            .and_then(Value::as_array)
            .filter(|indices| indices.len() == 3)
            .ok_or_else(|| invalid(&segments_at, "IfcArcIndex requires three one-based indices"))?;
        if supplied_field(curve, "SelfIntersect").and_then(Value::as_bool) == Some(true) {
            return Err(invalid(
                &format!("{path}.SelfIntersect"),
                self_intersect_error,
            ));
        }
        let (_, point_list) = self.authored_record_reference(
            curve.fields.get("Points"),
            "IfcCartesianPointList3D",
            &format!("{path}.Points"),
        )?;
        let coords_at = format!("{path}.Points.CoordList");
        let coords = point_list
            .fields
            .get("CoordList")
            .and_then(Value::as_array)
            .ok_or_else(|| invalid(&coords_at, "expected authored 3D coordinates"))?;

        let mut points = [&[][..]; 3];
        for (i, (point, index)) in points.iter_mut().zip(indices).enumerate() {
            let point_index = index
                .as_u64()
                .and_then(|index| usize::try_from(index).ok())
                .filter(|index| (1..=coords.len()).contains(index))
                .ok_or_else(|| {
                    invalid(
                        &format!("{segments_at}[0].value[{i}]"),
                        format_args!("index must be between 1 and {}", coords.len()),
                    )
                })?
                - 1;
            let bad_point = || {
                invalid(
                    &format!("{coords_at}[{point_index}]"),
                    "expected three finite coordinates",
                )
            };
            let values = coords[point_index]
                .as_array()
                .filter(|values| values.len() == 3)
                .ok_or_else(bad_point)?;
            if values.iter().any(|value| {
                value.as_f64().is_none_or(|value| !value.is_finite())
            }) {
                return Err(bad_point());
            }
            *point = values;
        }
        Ok(points)
    }

    fn validate_disk_arc(
        &self,
        curve: &AuthoredRecord,
        path: &str,
        outer_radius: f64,
        project_length: IfcLength,
    ) -> Result<(), ExportError> {
        let points = self.read_indexed_arc_points(
            curve,
            path,
            "the swept disk Directrix must not self-intersect",
        )?;
        let points = Self::arc_xyz(points);
        let segments_at = format!("{path}.Segments");
        let metres = project_length.metres();
        let arc = CircularArcGeometry::at_context_precision(points.each_ref().map(|p| p.as_slice()), metres)
            .ok_or_else(|| invalid(&segments_at, "IfcArcIndex has coincident or collinear points within IFC context precision (1e-8 m)"))?;
        if !arc.sweep_radius_fits(outer_radius * metres) {
            return Err(invalid(
                path,
                "IfcSweptDiskSolid arc radius must be greater than the authored disk Radius",
            ));
        }
        Ok(())
    }

    fn arc_xyz(points: [&[Value]; 3]) -> [[f64; 3]; 3] {
        points.map(|point| {
            std::array::from_fn(|i| point[i].as_f64().expect("finite authored arc coordinate"))
        })
    }

    /// Validate and reuse the exact authored planar item; never build a
    /// clearance surface from a product Body, an offset, or a dimension.
    pub(crate) fn clearance_plane_surface(&self, key: &str, path: &str) -> Result<Id, ExportError> {
        let (id, trim) = self.exact_authored_record(key, "IfcRectangularTrimmedSurface", path)?;
        let basis_at = format!("{path}.BasisSurface");
        let (_, basis) =
            self.authored_record_reference(trim.fields.get("BasisSurface"), "IfcPlane", &basis_at)?;
        let position_at = format!("{basis_at}.Position");
        let position = supplied_field(basis, "Position")
            .ok_or_else(|| invalid(&position_at, "IfcPlane requires an authored position"))?;
        self.solid_position(position, &position_at)?;

        let parameter = |field: &str| {
            trim.fields
                .get(field)
                .and_then(Value::as_number)
                .and_then(ScaledRatio::from_number)
                .ok_or_else(|| invalid(&format!("{path}.{field}"), "expected a finite IfcParameterValue"))
        };
        for (start, end, sense, distinct_rule, sense_rule) in [
            ("U1", "U2", "Usense", "U1AndU2Different", "UsenseCompatible"),
            ("V1", "V2", "Vsense", "V1AndV2Different", "VsenseCompatible"),
        ] {
            let order = parameter(end)?.parameter_cmp(parameter(start)?);
            if order == Ordering::Equal {
                return Err(invalid(
                    &format!("{path}.{end}"),
                    format_args!("IfcRectangularTrimmedSurface.{distinct_rule} requires distinct parameters"),
                ));
            }
            let at = format!("{path}.{sense}");
            let value = trim.fields.get(sense).and_then(Value::as_bool)
                .ok_or_else(|| invalid(&at, "expected an authored IfcBoolean"))?;
            if value != (order == Ordering::Greater) {
                return Err(invalid(
                    &at,
                    format_args!("IfcRectangularTrimmedSurface.{sense_rule} requires {sense} = ({end} > {start}) for an IfcPlane"),
                ));
            }
        }
        Ok(id)
    }

    #[cfg(test)]
    fn reference_swept_solid(&self, key: &str, path: &str) -> Result<Id, ExportError> {
        self.reference_swept_solid_in_units(key, path, IfcLength::Metre)
            .map(|sweep| sweep.geometry_and_type().0)
    }

    /// Validate one authored Reference swept-area item and its typed profile
    /// graph. The original reservations and project-unit values stay unchanged;
    /// an explicitly authored material profile can reuse the same profile ID.
    pub(crate) fn reference_swept_solid_in_units(
        &self,
        key: &str,
        path: &str,
        length_unit: IfcLength,
    ) -> Result<ReferenceSweep, ExportError> {
        let (id, solid) = self.exact_authored_record_for_classes(
            key,
            &[
                "IfcExtrudedAreaSolid",
                "IfcExtrudedAreaSolidTapered",
                "IfcFixedReferenceSweptAreaSolid",
                "IfcRevolvedAreaSolid",
                "IfcSurfaceCurveSweptAreaSolid",
            ],
            path,
        )?;
        let tapered = solid.entity == "IfcExtrudedAreaSolidTapered";
        let fixed_reference = solid.entity == "IfcFixedReferenceSweptAreaSolid";
        let revolved = solid.entity == "IfcRevolvedAreaSolid";
        let surface_curve = solid.entity == "IfcSurfaceCurveSweptAreaSolid";
        let profile_at = format!("{path}.SweptArea");
        let profile_key = authored_ref_key(solid.fields.get("SweptArea"), &profile_at)?;
        let start_classes: &[&str] = if tapered {
            &["IfcRectangleProfileDef"]
        } else if fixed_reference {
            &[
                "IfcRectangleProfileDef",
                "IfcRectangleHollowProfileDef",
                "IfcCircleHollowProfileDef",
            ]
        } else if revolved {
            &["IfcRectangleProfileDef", "IfcCircleHollowProfileDef"]
        } else if surface_curve {
            &["IfcRectangleHollowProfileDef", "IfcCircleHollowProfileDef"]
        } else {
            &[
                "IfcRectangleProfileDef",
                "IfcIShapeProfileDef",
                "IfcCircleProfileDef",
                "IfcCircleHollowProfileDef",
                "IfcRoundedRectangleProfileDef",
                "IfcRectangleHollowProfileDef",
                "IfcLShapeProfileDef",
                "IfcUShapeProfileDef",
                "IfcTShapeProfileDef",
                "IfcCShapeProfileDef",
                "IfcAsymmetricIShapeProfileDef",
                "IfcEllipseProfileDef",
                "IfcTrapeziumProfileDef",
                "IfcZShapeProfileDef",
                "IfcArbitraryClosedProfileDef",
                "IfcArbitraryProfileDefWithVoids",
            ]
        };
        let (_, profile) =
            self.exact_authored_record_for_classes(profile_key, start_classes, &profile_at)?;
        if profile.fields.get("ProfileType").and_then(Value::as_str) != Some("AREA") {
            return Err(invalid(
                &format!("{profile_at}.ProfileType"),
                "IfcSweptAreaSolid.SweptAreaType requires AREA",
            ));
        }
        match profile.entity.as_str() {
            "IfcIShapeProfileDef" => validate_i_profile(profile, &profile_at)?,
            "IfcCircleProfileDef" => {
                positive_length(profile, "Radius", &profile_at)?;
            }
            "IfcCircleHollowProfileDef" => validate_hollow_circle(profile, &profile_at)?,
            "IfcRoundedRectangleProfileDef" => validate_rounded_rectangle(profile, &profile_at)?,
            "IfcRectangleHollowProfileDef" => validate_hollow_rectangle(profile, &profile_at)?,
            "IfcLShapeProfileDef" => validate_l_profile(profile, &profile_at)?,
            "IfcUShapeProfileDef" => validate_u_profile(profile, &profile_at)?,
            "IfcTShapeProfileDef" => validate_t_profile(profile, &profile_at)?,
            "IfcZShapeProfileDef" => validate_z_profile(profile, &profile_at)?,
            "IfcArbitraryClosedProfileDef" => {
                self.validate_arbitrary_closed_profile_curve(
                    profile.fields.get("OuterCurve"),
                    &format!("{profile_at}.OuterCurve"),
                    length_unit,
                )?;
            }
            "IfcArbitraryProfileDefWithVoids" => {
                self.validate_voided_profile(
                    profile,
                    length_unit.context_precision(),
                    &profile_at,
                )?;
            }
            "IfcCShapeProfileDef" => validate_c_profile(profile, &profile_at)?,
            "IfcAsymmetricIShapeProfileDef" => validate_asymmetric_i_profile(profile, &profile_at)?,
            "IfcEllipseProfileDef" => {
                for field in ["SemiAxis1", "SemiAxis2"] {
                    positive_length(profile, field, &profile_at)?;
                }
            }
            "IfcTrapeziumProfileDef" => {
                for field in ["BottomXDim", "TopXDim", "YDim"] {
                    positive_length(profile, field, &profile_at)?;
                }
                if !profile
                    .fields
                    .get("TopXOffset")
                    .and_then(Value::as_f64)
                    .is_some_and(f64::is_finite)
                {
                    return Err(invalid(
                        &format!("{profile_at}.TopXOffset"),
                        "IfcLengthMeasure requires a finite numeric value",
                    ));
                }
            }
            _ => {
                // The exact-class list already excludes every other kind.
                for field in ["XDim", "YDim"] {
                    positive_length(profile, field, &profile_at)?;
                }
            }
        }
        if let Some(position) = supplied_field(profile, "Position") {
            self.authored_axis2_placement_2d(position, &format!("{profile_at}.Position"))?;
        }
        if revolved {
            self.validate_revolved_section(solid, profile, path, &profile_at)?;
            if let Some(position) = supplied_field(solid, "Position") {
                self.solid_position(position, &format!("{path}.Position"))?;
            }
            return Ok(ReferenceSweep::Revolved(id));
        }
        if fixed_reference {
            self.validate_fixed_reference_sweep(solid, path, length_unit)?;
            if let Some(position) = supplied_field(solid, "Position") {
                self.solid_position(position, &format!("{path}.Position"))?;
            }
            return Ok(ReferenceSweep::FixedReference(id));
        }
        if surface_curve {
            self.validate_surface_curve_sweep(solid, path, length_unit)?;
            if let Some(position) = supplied_field(solid, "Position") {
                self.solid_position(position, &format!("{path}.Position"))?;
            }
            return Ok(ReferenceSweep::SurfaceCurve(id));
        }
        if tapered {
            // The released IfcTaperedSweptAreaProfiles rule permits equal
            // concrete parameterized profile classes. This attachment covers
            // two exact rectangles; it does not derive an end profile.
            let end_at = format!("{path}.EndSweptArea");
            let end_key = authored_ref_key(solid.fields.get("EndSweptArea"), &end_at)?;
            let (_, end) = self.exact_authored_record(end_key, "IfcRectangleProfileDef", &end_at)?;
            if end.fields.get("ProfileType").and_then(Value::as_str) != Some("AREA") {
                return Err(invalid(
                    &format!("{end_at}.ProfileType"),
                    "the taper end section must describe an AREA",
                ));
            }
            for field in ["XDim", "YDim"] {
                positive_length(end, field, &end_at)?;
            }
            if let Some(position) = supplied_field(end, "Position") {
                self.authored_axis2_placement_2d(position, &format!("{end_at}.Position"))?;
            }
        }
        let direction_at = format!("{path}.ExtrudedDirection");
        let direction =
            self.authored_direction::<3>(solid.fields.get("ExtrudedDirection"), &direction_at)?;
        if direction[2].is_zero() {
            return Err(invalid(
                &direction_at,
                "IfcExtrudedAreaSolid.ValidExtrusionDirection requires nonzero local Z",
            ));
        }
        positive_length(solid, "Depth", path)?;
        if let Some(position) = supplied_field(solid, "Position") {
            self.solid_position(position, &format!("{path}.Position"))?;
        }
        Ok(if tapered {
            ReferenceSweep::Tapered(id)
        } else {
            ReferenceSweep::Straight(id)
        })
    }

    fn validate_revolved_section(
        &self,
        solid: &AuthoredRecord,
        profile: &AuthoredRecord,
        path: &str,
        profile_at: &str,
    ) -> Result<(), ExportError> {
        let angle_at = format!("{path}.Angle");
        if !solid
            .fields
            .get("Angle")
            .and_then(Value::as_f64)
            .is_some_and(|angle| angle > 0.0 && angle < std::f64::consts::TAU)
        {
            return Err(invalid(
                &angle_at,
                "this partial IfcRevolvedAreaSolid attachment requires 0 < Angle < 2π radians",
            ));
        }
        let axis_at = format!("{path}.Axis");
        let (_, axis) = self.authored_record_reference(
            solid.fields.get("Axis"),
            "IfcAxis1Placement",
            &axis_at,
        )?;
        let location_at = format!("{axis_at}.Location");
        let location = self.authored_point_coordinates(
            axis.fields.get("Location"),
            &location_at,
            PointDimension::Three,
        )?;
        if !location[2]
            .as_number()
            .and_then(ScaledRatio::from_number)
            .is_some_and(ScaledRatio::is_zero)
        {
            return Err(invalid(
                &location_at,
                "IfcRevolvedAreaSolid.AxisStartInXY requires zero local Z",
            ));
        }
        let direction_at = format!("{axis_at}.Axis");
        let axis_dir = axis.fields.get("Axis");
        let direction = self.authored_direction::<3>(axis_dir, &direction_at)?;
        if !direction[2].is_zero() {
            return Err(invalid(
                &direction_at,
                "IfcRevolvedAreaSolid.AxisDirectionInXY requires zero local Z",
            ));
        }
        if profile.entity == "IfcCircleHollowProfileDef" {
            let exact_xy = |p: &[Value], at: &str| {
                let coord = |i: usize| {
                    p[i].as_number()
                        .and_then(ScaledRatio::from_number)
                        .ok_or_else(|| {
                            invalid(
                                &format!("{at}[{i}]"),
                                "requires a finite exact IFC decimal coordinate",
                            )
                        })
                };
                Ok::<_, ExportError>([coord(0)?, coord(1)?])
            };
            let mut center = [ScaledRatio::ZERO; 2];
            if let Some(position) = supplied_field(profile, "Position") {
                let at = format!("{profile_at}.Position");
                let (_, position) =
                    self.authored_record_reference(Some(position), "IfcAxis2Placement2D", &at)?;
                let location_at = format!("{at}.Location");
                center = exact_xy(
                    self.authored_point_coordinates(
                        position.fields.get("Location"),
                        &location_at,
                        PointDimension::Two,
                    )?,
                    &location_at,
                )?;
            }
            let radius = positive_decimal_length(profile, "Radius", profile_at)?;
            if axis_crosses_hollow_circle(
                center,
                exact_xy(location, &location_at)?,
                [direction[0], direction[1]],
                radius,
            ) {
                return Err(invalid(
                    &axis_at,
                    "IfcRevolvedAreaSolid rotation axis intersects the hollow circular profile interior",
                ));
            }
            return Ok(());
        }
        // The directions have already been checked exactly and dimensionally.
        // Normalize only for the rectangle-interior test, never for STEP.
        let xy = |point: &[Value]| [point[0].as_f64().unwrap(), point[1].as_f64().unwrap()];
        let direction_xy = |reference: Option<&Value>, at: &str| {
            let (_, record) = self.authored_record_reference(reference, "IfcDirection", at)?;
            let [x, y] = xy(record.fields["DirectionRatios"].as_array().unwrap());
            let m = x.abs().max(y.abs());
            let [x, y] = [x / m, y / m];
            let length = x.hypot(y);
            Ok::<_, ExportError>([x / length, y / length])
        };
        let [dx, dy] = direction_xy(axis_dir, &direction_at)?;
        let mut center = [0.0, 0.0];
        let mut section_x = [1.0, 0.0];
        if let Some(position) = supplied_field(profile, "Position") {
            let at = format!("{profile_at}.Position");
            let (_, position) =
                self.authored_record_reference(Some(position), "IfcAxis2Placement2D", &at)?;
            center = xy(self.authored_point_coordinates(
                position.fields.get("Location"),
                &format!("{at}.Location"),
                PointDimension::Two,
            )?);
            if let Some(direction) = supplied_field(position, "RefDirection") {
                section_x = direction_xy(Some(direction), &format!("{at}.RefDirection"))?;
            }
        }
        let [ax, ay] = xy(location);
        let width = positive_length(profile, "XDim", profile_at)?.as_f64().unwrap();
        let height = positive_length(profile, "YDim", profile_at)?.as_f64().unwrap();
        // Compare signed distance to the rectangle's extent along the
        // revolution axis normal. A boundary touch is not an interior crossing.
        let delta = [center[0] - ax, center[1] - ay];
        let distance = (-dy * delta[0] + dx * delta[1]).abs();
        let half_extent = (width * 0.5) * (-dy * section_x[0] + dx * section_x[1]).abs()
            + (height * 0.5) * (dy * section_x[1] + dx * section_x[0]).abs();
        if !distance.is_finite() || !half_extent.is_finite() || half_extent == 0.0 {
            return Err(invalid(
                &axis_at,
                "rectangle and axis exceed the finite native intersection check",
            ));
        }
        if distance < half_extent {
            return Err(invalid(
                &axis_at,
                "IfcRevolvedAreaSolid rotation axis intersects the rectangle interior",
            ));
        }
        Ok(())
    }

    fn validate_fixed_reference_sweep(
        &self,
        solid: &AuthoredRecord,
        path: &str,
        length: IfcLength,
    ) -> Result<(), ExportError> {
        for trim in ["StartParam", "EndParam"] {
            if supplied_field(solid, trim).is_some() {
                return Err(invalid(
                    &format!("{path}.{trim}"),
                    "explicit trims are outside the fixed-reference sweep attachment",
                ));
            }
        }
        let direction_at = format!("{path}.FixedReference");
        let direction =
            self.authored_direction::<3>(solid.fields.get("FixedReference"), &direction_at)?;
        let axis = direction.iter().position(|ratio| !ratio.is_zero())
            .expect("validated nonzero authored direction");
        if direction.iter().enumerate().any(|(i, ratio)| i != axis && !ratio.is_zero()) {
            return Err(invalid(
                &direction_at,
                "this attachment requires a fixed reference along one coordinate axis",
            ));
        }
        let directrix_at = format!("{path}.Directrix");
        let points = self.coordinate_sweep_arc(
            solid,
            &directrix_at,
            "the fixed-reference Directrix must not self-intersect",
        )?;
        let [Some(a), Some(b), Some(c)] = points.map(|point| {
            point[axis].as_number().and_then(ScaledRatio::from_number)
        }) else {
            return Err(invalid(&directrix_at, "expected exact finite coordinates"));
        };
        // One coordinate is constant, and the supplied direction is along
        // that axis: the direction cannot be tangent anywhere on the arc.
        if a != b || b != c {
            return Err(invalid(
                &direction_at,
                "this attachment requires an arc in the perpendicular coordinate plane",
            ));
        }
        Self::validate_coordinate_sweep_arc(points, &directrix_at, length)
    }

    fn coordinate_sweep_arc(
        &self,
        solid: &AuthoredRecord,
        path: &str,
        self_intersect_error: &str,
    ) -> Result<[&'data [Value]; 3], ExportError> {
        let (_, curve) = self.authored_record_reference(
            solid.fields.get("Directrix"),
            "IfcIndexedPolyCurve",
            path,
        )?;
        self.read_indexed_arc_points(curve, path, self_intersect_error)
    }

    fn validate_coordinate_sweep_arc(
        points: [&[Value]; 3],
        directrix_at: &str,
        length: IfcLength,
    ) -> Result<(), ExportError> {
        let xyz = Self::arc_xyz(points);
        CircularArcGeometry::at_context_precision(
            xyz.each_ref().map(|p| p.as_slice()),
            length.metres(),
        )
        .ok_or_else(|| {
            invalid(
                &format!("{directrix_at}.Segments"),
                "IfcArcIndex has coincident or collinear points within IFC context precision (1e-8 m)",
            )
        })?;
        Ok(())
    }

    fn validate_surface_curve_sweep(
        &self,
        solid: &AuthoredRecord,
        path: &str,
        length: IfcLength,
    ) -> Result<(), ExportError> {
        for trim in ["StartParam", "EndParam"] {
            if supplied_field(solid, trim).is_some() {
                return Err(invalid(
                    &format!("{path}.{trim}"),
                    "explicit trims are outside the surface-curve sweep attachment",
                ));
            }
        }
        let surface_at = format!("{path}.ReferenceSurface");
        let (_, surface) = self.authored_record_reference(
            solid.fields.get("ReferenceSurface"),
            "IfcPlane",
            &surface_at,
        )?;
        let pose_at = format!("{surface_at}.Position");
        let (_, pose) = self.authored_record_reference(
            surface.fields.get("Position"),
            "IfcAxis2Placement3D",
            &pose_at,
        )?;
        self.validate_solid_position(pose, &pose_at)?;
        let axis = if let Some(normal) = supplied_field(pose, "Axis") {
            let normal_at = format!("{pose_at}.Axis");
            let normal = self.authored_direction::<3>(Some(normal), &normal_at)?;
            let axis = normal.iter().position(|v| !v.is_zero())
                .expect("validated nonzero authored direction");
            if normal.iter().enumerate().any(|(i, v)| i != axis && !v.is_zero()) {
                return Err(invalid(&normal_at, "the native plane requires a normal along one coordinate axis"));
            }
            axis
        } else {
            // Interpret the released default only for this check. Do not write axes.
            2
        };
        let origin_at = format!("{pose_at}.Location");
        let origin = self.authored_point_coordinates(
            pose.fields.get("Location"),
            &origin_at,
            PointDimension::Three,
        )?;
        let along = |point: &[Value]| point[axis].as_number().and_then(ScaledRatio::from_number);
        let origin = along(origin).ok_or_else(|| invalid(&origin_at, "expected exact finite coordinates"))?;
        let directrix_at = format!("{path}.Directrix");
        let points = self.coordinate_sweep_arc(
            solid,
            &directrix_at,
            "the surface-curve Directrix must not self-intersect",
        )?;
        // Both authored resources use the same object frame before the solid's
        // optional positioning. In this native principal-axis slice, the active
        // arc samples must lie exactly in the authored plane.
        if points.iter().any(|point| along(point) != Some(origin)) {
            return Err(invalid(&directrix_at, "active arc points must lie in the authored ReferenceSurface plane"));
        }
        Self::validate_coordinate_sweep_arc(points, &directrix_at, length)
    }

    fn validate_voided_profile(
        &self,
        profile: &AuthoredRecord,
        precision: f64,
        path: &str,
    ) -> Result<(), ExportError> {
        let outer = self.read_closed_polygon(
            profile.fields.get("OuterCurve"),
            &format!("{path}.OuterCurve"),
        )?;
        let inner_at = format!("{path}.InnerCurves");
        let inner = profile
            .fields
            .get("InnerCurves")
            .and_then(Value::as_array)
            .filter(|curves| !curves.is_empty())
            .ok_or_else(|| {
                invalid(
                    &inner_at,
                    "IfcArbitraryProfileDefWithVoids requires at least one authored inner curve",
                )
            })?;
        let inner = inner
            .iter()
            .enumerate()
            .map(|(i, curve)| {
                let at = format!("{inner_at}[{i}]");
                let key = authored_ref_key(Some(curve), &at)?;
                if let Some((_, circle)) = self
                    .aliases
                    .get(key)
                    .filter(|(_, row)| row.entity == "IfcCircle")
                {
                    let radius = positive_length(circle, "Radius", &at)?.as_f64().unwrap();
                    let pose_at = format!("{at}.Position");
                    let pose = circle.fields.get("Position").ok_or_else(|| {
                        invalid(&pose_at, "expected an authored IfcAxis2Placement2D")
                    })?;
                    let center = self.authored_axis2_placement_2d(pose, &pose_at)?;
                    return Ok(ProfileVoid::Circle { center, radius });
                }
                self.read_closed_polygon_curve(
                    Some(curve),
                    &at,
                    PolygonCurveMode::IndexedImplicit {
                        precision,
                        subject: "indexed inner void",
                    },
                )
                .map(ProfileVoid::Polygon)
            })
            .collect::<Result<Vec<_>, _>>()?;
        check_analytic_profile_voids(&outer, inner, precision, &inner_at)
    }

    fn validate_arbitrary_closed_profile_curve(
        &self,
        reference: Option<&Value>,
        curve_at: &str,
        units: IfcLength,
    ) -> Result<(), ExportError> {
        let key = authored_ref_key(reference, curve_at)?;
        let (_, curve) =
            self.exact_authored_record_for_classes(key, &["IfcPolyline", "IfcIndexedPolyCurve"], curve_at)?;
        if curve.entity == "IfcIndexedPolyCurve" {
            if let Some(steps) = supplied_field(curve, "Segments")
                .and_then(Value::as_array)
                .filter(|steps| {
                    steps.iter().any(|step| {
                        step.get("as").and_then(Value::as_str) == Some("IfcArcIndex")
                    })
                })
            {
                if curve.fields.get("SelfIntersect").and_then(Value::as_bool) == Some(true) {
                    return Err(invalid(
                        &format!("{curve_at}.SelfIntersect"),
                        "the attached closed arc profile cannot declare SelfIntersect true",
                    ));
                }
                let points_at = format!("{curve_at}.Points");
                let (_, list) = self.authored_record_reference(
                    curve.fields.get("Points"),
                    "IfcCartesianPointList2D",
                    &points_at,
                )?;
                return Self::validate_indexed_arc_outline(
                    steps,
                    list.fields.get("CoordList"),
                    &format!("{curve_at}.Segments"),
                    &format!("{points_at}.CoordList"),
                    units,
                );
            }
        }
        self.read_closed_polygon_curve(reference, curve_at, PolygonCurveMode::IndexedStraight)?;
        Ok(())
    }

    fn validate_indexed_arc_outline(
        steps: &[Value],
        points: Option<&Value>,
        segments_at: &str,
        points_at: &str,
        units: IfcLength,
    ) -> Result<(), ExportError> {
        let stored = points
            .and_then(Value::as_array)
            .ok_or_else(|| invalid(points_at, "expected authored 2D coordinate rows"))?;
        let mut arc = None;
        let mut segments = Vec::with_capacity(steps.len());
        for (i, step) in steps.iter().enumerate() {
            let at = format!("{segments_at}[{i}]");
            match step.get("as").and_then(Value::as_str) {
                Some("IfcArcIndex") if arc.is_none() => arc = Some(i),
                Some("IfcLineIndex") => {}
                _ => {
                    return Err(invalid(
                        &at,
                        "the indexed Reference arc route accepts only one authored IfcArcIndex and a straight IfcLineIndex return",
                    ));
                }
            }
            let values = Self::authored_segment_indices(step, &at)?;
            if arc == Some(i) && values.len() != 3 {
                return Err(invalid(&at, "IfcArcIndex requires three one-based indices"));
            }
            segments.push(values);
        }
        let arc = arc.expect("caller selected an existing authored arc");
        if segments.len() < 2 {
            return Err(invalid(
                segments_at,
                "the indexed Reference arc requires an authored straight return",
            ));
        }
        validate_segment_indices(segments.iter().map(Vec::as_slice), stored.len())
            .map_err(|why| invalid(segments_at, why))?;
        if segments.last().and_then(|row| row.last()) != Some(&segments[0][0]) {
            return Err(invalid(
                segments_at,
                "authored IfcIndexedPolyCurve final index must equal its first index to close",
            ));
        }
        let point = |index: usize| -> Result<[f64; 2], ExportError> {
            let stored_index = index - 1;
            let v = Self::finite_indexed_profile_point(
                &stored[stored_index],
                &format!("{points_at}[{stored_index}]"),
            )?;
            Ok([v[0].as_f64().unwrap(), v[1].as_f64().unwrap()])
        };
        let a = point(segments[arc][0])?;
        let mid = point(segments[arc][1])?;
        let b = point(segments[arc][2])?;
        CircularArcGeometry::at_context_precision([&a, &mid, &b], units.metres())
            .ok_or_else(|| {
                invalid(
                    &format!("{segments_at}[{arc}]"),
                    "IfcArcIndex has coincident or collinear points within IFC context precision (1e-8 m)",
                )
            })?;

        // The circular arc stays strictly on the midpoint side of its chord.
        // Traverse the authored return cyclically, without changing STEP order.
        // A two-point return is the explicit chord itself; its area with a
        // nondegenerate arc is already nonzero.
        let mut return_points = vec![b];
        for after in 1..segments.len() {
            let step = &segments[(arc + after) % segments.len()];
            for &index in &step[1..] {
                return_points.push(point(index)?);
            }
        }
        if return_points.len() == 2 {
            return Ok(());
        }
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let chord = dx.hypot(dy);
        let unit_x = dx / chord;
        let unit_y = dy / chord;
        let side = |p: [f64; 2]| unit_x * (p[1] - a[1]) - unit_y * (p[0] - a[0]);
        let mid_side = side(mid);
        let precision = units.context_precision();
        if !mid_side.is_finite() || mid_side.abs() <= precision {
            return Err(invalid(
                &format!("{segments_at}[{arc}]"),
                "cannot separate the authored arc from its chord at IFC context precision",
            ));
        }
        if return_points[1..return_points.len() - 1].iter().any(|&p| {
            let other = side(p);
            !other.is_finite() || other * mid_side.signum() >= -precision
        }) {
            return Err(invalid(
                segments_at,
                "indexed Reference straight return must stay on the opposite side of the arc chord at IFC context precision",
            ));
        }

        // Check the return against itself using a scratch polygon closed by
        // the chord. Neither the chord nor any computed points go to the writer.
        for point in &mut return_points {
            point[0] -= a[0];
            point[1] -= a[1];
        }
        check_simple_outline(&return_points, segments_at)
    }

    fn read_closed_polygon(
        &self,
        reference: Option<&Value>,
        curve_at: &str,
    ) -> Result<Vec<[f64; 2]>, ExportError> {
        self.read_closed_polygon_curve(reference, curve_at, PolygonCurveMode::Polyline)
    }

    fn read_closed_polygon_curve(
        &self,
        reference: Option<&Value>,
        curve_at: &str,
        mode: PolygonCurveMode,
    ) -> Result<Vec<[f64; 2]>, ExportError> {
        let classes: &[&str] = if matches!(mode, PolygonCurveMode::Polyline) {
            &["IfcPolyline"]
        } else {
            &["IfcPolyline", "IfcIndexedPolyCurve"]
        };
        let key = authored_ref_key(reference, curve_at)?;
        let (_, curve) = self.exact_authored_record_for_classes(key, classes, curve_at)?;
        let points_at = format!("{curve_at}.Points");
        if curve.entity == "IfcIndexedPolyCurve" {
            let implicit = if let PolygonCurveMode::IndexedImplicit { precision, subject } = mode {
                if supplied_field(curve, "Segments").is_some() {
                    return Err(invalid(
                        &format!("{curve_at}.Segments"),
                        format_args!("an {subject} requires omitted or null Segments"),
                    ));
                }
                if curve.fields.get("SelfIntersect").and_then(Value::as_bool) == Some(true) {
                    return Err(invalid(
                        &format!("{curve_at}.SelfIntersect"),
                        format_args!("an {subject} cannot declare SelfIntersect true"),
                    ));
                }
                Some((precision, subject))
            } else {
                None
            };
            let (_, list) = self.authored_record_reference(
                curve.fields.get("Points"),
                "IfcCartesianPointList2D",
                &points_at,
            )?;
            let at = format!("{points_at}.CoordList");
            if let Some(segments) = supplied_field(curve, "Segments") {
                return self.read_indexed_polygon_segments(
                    segments,
                    list.fields.get("CoordList"),
                    &format!("{curve_at}.Segments"),
                    &at,
                );
            }
            let points = self.check_closed_polygon_samples(
                list.fields.get("CoordList"),
                &at,
                &curve.entity,
                Self::finite_indexed_profile_point,
            )?;
            if let Some((precision, subject)) = implicit {
                for (i, (&a, &b)) in points
                    .iter()
                    .zip(points.iter().cycle().skip(1))
                    .enumerate()
                {
                    if (a[0] - b[0]).hypot(a[1] - b[1]) <= precision {
                        return Err(invalid(
                            &format!("{at}[{}]", i + 1),
                            format_args!("consecutive {subject} points coincide at IFC context precision"),
                        ));
                    }
                }
            }
            return Ok(points);
        }
        self.check_closed_polygon_samples(
            curve.fields.get("Points"),
            &points_at,
            &curve.entity,
            |point, at| self.authored_point_coordinates(Some(point), at, PointDimension::Two),
        )
    }

    fn read_indexed_polygon_segments(
        &self,
        authored: &Value,
        points: Option<&Value>,
        segments_at: &str,
        points_at: &str,
    ) -> Result<Vec<[f64; 2]>, ExportError> {
        let stored = points
            .and_then(Value::as_array)
            .ok_or_else(|| invalid(points_at, "expected authored 2D coordinate rows"))?;
        let steps = authored.as_array().ok_or_else(|| {
            invalid(
                segments_at,
                "expected a list of authored IfcLineIndex segments",
            )
        })?;
        let segments = steps
            .iter()
            .enumerate()
            .map(|(i, step)| {
                let at = format!("{segments_at}[{i}]");
                if step.get("as").and_then(Value::as_str) != Some("IfcLineIndex") {
                    return Err(invalid(
                        &at,
                        "indexed Reference polygon accepts only authored straight IfcLineIndex segments",
                    ));
                }
                Self::authored_segment_indices(step, &at)
            })
            .collect::<Result<Vec<_>, _>>()?;
        validate_segment_indices(segments.iter().map(Vec::as_slice), stored.len())
            .map_err(|why| invalid(segments_at, why))?;
        let first = segments[0][0];
        let last = segments.last().and_then(|segment| segment.last()).copied();
        if last != Some(first) {
            return Err(invalid(
                segments_at,
                "authored IfcIndexedPolyCurve final index must equal its first index to close",
            ));
        }
        // This is a scratch traversal of authored indices only. A shared
        // segment endpoint is visited once for topology checks, but the
        // complete authored point list and segment records are emitted.
        let ordered = segments
            .iter()
            .enumerate()
            .flat_map(|(i, step)| {
                step.iter()
                    .skip(usize::from(i != 0))
                    .map(|&index| index - 1)
            })
            .collect::<Vec<_>>();
        self.check_closed_polygon_vertices(
            ordered.into_iter().map(|index| (index, &stored[index])),
            points_at,
            "IfcIndexedPolyCurve",
            Self::finite_indexed_profile_point,
        )
    }

    fn authored_segment_indices(step: &Value, at: &str) -> Result<Vec<usize>, ExportError> {
        let values = step
            .get("value")
            .and_then(Value::as_array)
            .ok_or_else(|| invalid(at, "expected an authored list of one-based indices"))?;
        values
            .iter()
            .enumerate()
            .map(|(j, value)| {
                value
                    .as_u64()
                    .and_then(|index| usize::try_from(index).ok())
                    .ok_or_else(|| {
                        invalid(
                            &format!("{at}.value[{j}]"),
                            "expected an authored one-based integer index",
                        )
                    })
            })
            .collect()
    }

    fn finite_indexed_profile_point<'a>(
        point: &'a Value,
        path: &str,
    ) -> Result<&'a [Value], ExportError> {
        point
            .as_array()
            .filter(|row| {
                row.len() == 2 && row.iter().all(|v| v.as_f64().is_some_and(f64::is_finite))
            })
            .map(Vec::as_slice)
            .ok_or_else(|| {
                invalid(
                    path,
                    "expected exactly two finite coordinates for the authored 2D point",
                )
            })
    }

    fn check_closed_polygon_samples<'a>(
        &self,
        points: Option<&'a Value>,
        points_at: &str,
        curve_class: &str,
        read_point: impl Fn(&'a Value, &str) -> Result<&'a [Value], ExportError>,
    ) -> Result<Vec<[f64; 2]>, ExportError> {
        let points = points.and_then(Value::as_array).ok_or_else(|| {
            invalid(
                points_at,
                "closed polygon requires at least three vertices and an explicit closing point",
            )
        })?;
        self.check_closed_polygon_vertices(
            points.iter().enumerate(),
            points_at,
            curve_class,
            read_point,
        )
    }

    fn check_closed_polygon_vertices<'a>(
        &self,
        points: impl ExactSizeIterator<Item = (usize, &'a Value)>,
        points_at: &str,
        curve_class: &str,
        read_point: impl Fn(&'a Value, &str) -> Result<&'a [Value], ExportError>,
    ) -> Result<Vec<[f64; 2]>, ExportError> {
        if points.len() < 4 {
            return Err(invalid(
                points_at,
                "closed polygon requires at least three vertices and an explicit closing point",
            ));
        }
        let mut exact = Vec::with_capacity(points.len());
        let mut local = Vec::with_capacity(points.len());
        for (index, point) in points {
            let at = format!("{points_at}[{index}]");
            let values = read_point(point, &at)?;
            let [x, y] = values else {
                unreachable!("validated 2D coordinate count")
            };
            let decimal = |value: &Value| {
                value
                    .as_number()
                    .and_then(|n| canonical_decimal(&n.to_string()))
                    .ok_or_else(|| {
                        invalid(
                            &format!("{at}.Coordinates"),
                            "cannot recover exact IFC coordinate",
                        )
                    })
            };
            let pair = [decimal(x)?, decimal(y)?];
            if exact.last() == Some(&pair) {
                return Err(invalid(
                    &at,
                    "coincident consecutive authored polygon points",
                ));
            }
            exact.push(pair);
            local.push([x.as_f64().unwrap(), y.as_f64().unwrap()]);
        }
        if exact.first() != exact.last() {
            return Err(invalid(
                points_at,
                format_args!(
                    "authored {curve_class} must explicitly close at the exact first coordinates"
                ),
            ));
        }
        // Only the validator drops the final duplicate closing vertex and
        // changes the coordinate origin. The original reservations are emitted.
        local.pop();
        let [x, y] = local[0];
        let scratch = local
            .iter()
            .map(|&[u, v]| [u - x, v - y])
            .collect::<Vec<_>>();
        check_simple_outline(&scratch, points_at)?;
        Ok(local)
    }

    fn authored_axis2_placement_2d(
        &self,
        reference: &Value,
        path: &str,
    ) -> Result<[f64; 2], ExportError> {
        let (_, position) =
            self.authored_record_reference(Some(reference), "IfcAxis2Placement2D", path)?;
        let coordinates = self.authored_point_coordinates(
            position.fields.get("Location"),
            &format!("{path}.Location"),
            PointDimension::Two,
        )?;
        if let Some(direction) = supplied_field(position, "RefDirection") {
            self.authored_direction::<2>(Some(direction), &format!("{path}.RefDirection"))?;
        }
        Ok([coordinates[0].as_f64().unwrap(), coordinates[1].as_f64().unwrap()])
    }

    fn solid_position(&self, reference: &Value, path: &str) -> Result<(), ExportError> {
        let (_, position) =
            self.authored_record_reference(Some(reference), "IfcAxis2Placement3D", path)?;
        self.validate_solid_position(position, path)
    }

    pub(crate) fn point_condition_frame(&self, key: &str, path: &str) -> Result<Id, ExportError> {
        let (id, frame) = self.exact_authored_record(key, "IfcAxis2Placement3D", path)?;
        self.validate_solid_position(frame, path)?;
        Ok(id)
    }

    fn validate_solid_position(&self, position: &AuthoredRecord, path: &str) -> Result<(), ExportError> {
        self.authored_point(
            position.fields.get("Location"),
            &format!("{path}.Location"),
            PointDimension::Three,
        )?;
        match (
            supplied_field(position, "Axis"),
            supplied_field(position, "RefDirection"),
        ) {
            (None, None) => {}
            (Some(axis), Some(reference)) => {
                let axis = self.authored_direction::<3>(Some(axis), &format!("{path}.Axis"))?;
                let reference = self
                    .authored_direction::<3>(Some(reference), &format!("{path}.RefDirection"))?;
                if !nonparallel(axis, reference) {
                    return Err(invalid(
                        path,
                        "IfcAxis2Placement3D.AxisToRefDirPosition requires nonparallel Axis and RefDirection",
                    ));
                }
            }
            _ => {
                return Err(invalid(
                    path,
                    "IfcAxis2Placement3D.AxisAndRefDirProvision requires Axis and RefDirection together",
                ))
            }
        }
        Ok(())
    }

    fn authored_direction<const N: usize>(
        &self,
        reference: Option<&Value>,
        path: &str,
    ) -> Result<[ScaledRatio; N], ExportError> {
        let (_, direction) = self.authored_record_reference(reference, "IfcDirection", path)?;
        let at = format!("{path}.DirectionRatios");
        let bad_ratios = || invalid(&at, format_args!("expected {N} finite IfcDirection ratios"));
        let values = direction
            .fields
            .get("DirectionRatios")
            .and_then(Value::as_array)
            .filter(|ratios| ratios.len() == N)
            .ok_or_else(bad_ratios)?;
        let mut ratios = [ScaledRatio::ZERO; N];
        for (ratio, value) in ratios.iter_mut().zip(values) {
            *ratio = value
                .as_number()
                .and_then(ScaledRatio::from_number)
                .ok_or_else(bad_ratios)?;
        }
        if ratios.iter().all(|ratio| ratio.is_zero()) {
            return Err(invalid(
                &at,
                "IfcDirection.MagnitudeGreaterZero requires a nonzero ratio",
            ));
        }
        Ok(ratios)
    }

    fn attached_polyline(
        &self,
        key: &str,
        path: &str,
        dimension: PointDimension,
    ) -> Result<Id, ExportError> {
        let (id, polyline) = self.exact_authored_record(key, "IfcPolyline", path)?;
        let at = format!("{path}.Points");
        let points = polyline
            .fields
            .get("Points")
            .and_then(Value::as_array)
            .filter(|points| points.len() >= 2)
            .ok_or_else(|| {
                invalid(
                    &at,
                    "IfcPolyline requires at least two authored point references",
                )
            })?;
        for (index, point) in points.iter().enumerate() {
            self.authored_point(Some(point), &format!("{at}[{index}]"), dimension)?;
        }
        Ok(id)
    }

    fn authored_point(
        &self,
        reference: Option<&Value>,
        path: &str,
        dimension: PointDimension,
    ) -> Result<(), ExportError> {
        self.authored_point_coordinates(reference, path, dimension)
            .map(|_| ())
    }

    fn authored_point_coordinates(
        &self,
        reference: Option<&Value>,
        path: &str,
        dimension: PointDimension,
    ) -> Result<&'data [Value], ExportError> {
        let (_, point) = self.authored_record_reference(reference, "IfcCartesianPoint", path)?;
        let (arity, diagnostic) = match dimension {
            PointDimension::Two => (
                2,
                "expected exactly two finite coordinates for the 2D IfcCartesianPoint",
            ),
            PointDimension::Three => (
                3,
                "expected exactly three finite coordinates for the 3D IfcCartesianPoint",
            ),
        };
        point
            .fields
            .get("Coordinates")
            .and_then(Value::as_array)
            .filter(|coordinates| {
                coordinates.len() == arity
                    && coordinates
                        .iter()
                        .all(|coordinate| coordinate.as_f64().is_some_and(f64::is_finite))
            })
            .map(Vec::as_slice)
            .ok_or_else(|| invalid(&format!("{path}.Coordinates"), diagnostic))
    }

    fn authored_record_reference(
        &self,
        reference: Option<&Value>,
        expected: &str,
        path: &str,
    ) -> Result<(Id, &'data AuthoredRecord), ExportError> {
        self.exact_authored_record(authored_ref_key(reference, path)?, expected, path)
    }

    fn exact_authored_record(
        &self,
        key: &str,
        expected: &str,
        path: &str,
    ) -> Result<(Id, &'data AuthoredRecord), ExportError> {
        self.exact_authored_record_for_classes(key, &[expected], path)
    }

    fn exact_authored_record_for_classes(
        &self,
        key: &str,
        allowed: &[&str],
        path: &str,
    ) -> Result<(Id, &'data AuthoredRecord), ExportError> {
        if let Some(&(id, record)) = self.aliases.get(key) {
            if allowed.contains(&record.entity.as_str()) {
                return Ok((id, record));
            }
        }
        let expected = allowed.join(" or ");
        if let Some((_, actual)) = self.resolve(key) {
            return Err(invalid(
                path,
                format_args!(
                    "reference {key:?} has IFC class {actual}; expected authored {expected}"
                ),
            ));
        }
        Err(invalid(
            path,
            format_args!("unknown authored IFC record reference {key:?}; expected {expected}"),
        ))
    }

    /// Assign only the vacant owner field of an explicitly authored aspect.
    /// The caller supplies a handle to an existing native owner.
    pub(crate) fn bind_shape_aspect_owner(
        &mut self,
        alias: &str,
        owner: ShapeAspectOwner,
        at: &str,
    ) -> Result<(), ExportError> {
        let (_, aspect) = self.exact_authored_record(alias, "IfcShapeAspect", at)?;
        let key = aspect
            .key
            .as_deref()
            .ok_or_else(|| invalid(at, "authored IfcShapeAspect requires a record key"))?;
        if aspect
            .fields
            .get("PartOfProductDefinitionShape")
            .is_some_and(|value| !value.is_null())
        {
            return Err(invalid(
                at,
                "IfcShapeAspect already has an authored PartOfProductDefinitionShape",
            ));
        }
        if self.shape_aspect_owners.contains_key(key) {
            return Err(invalid(
                at,
                format_args!("authored IfcShapeAspect {key:?} is already attached"),
            ));
        }
        self.shape_aspect_owners.insert(key, (owner, aspect));
        Ok(())
    }

    /// Check only representation ownership in the newly attached aspect
    /// graphs. The original raw-only export path is unchanged.
    fn validate_attached_aspect_representations(&self, schema: &Schema) -> Result<(), ExportError> {
        if self.shape_aspect_owners.is_empty() {
            return Ok(());
        }
        let mut attached_representations = BTreeMap::new();
        for (&key, (_, aspect)) in &self.shape_aspect_owners {
            let path = format!("IfcShapeAspect {key:?}.ShapeRepresentations");
            let representations = aspect
                .fields
                .get("ShapeRepresentations")
                .and_then(Value::as_array)
                .filter(|models| !models.is_empty())
                .ok_or_else(|| invalid(&path, "requires at least one authored IfcShapeModel"))?;
            for (i, item) in representations.iter().enumerate() {
                let at = format!("{path}[{i}]");
                let alias = item
                    .get("ref")
                    .and_then(Value::as_str)
                    .ok_or_else(|| invalid(&at, "requires an authored IfcShapeModel reference"))?;
                self.entity_reference(alias, "IfcShapeModel", &at)?;
                if let Some(prior) = attached_representations.insert(alias, key) {
                    if prior != key {
                        return Err(invalid(
                            &at,
                            "IfcShapeModel.WR11 does not allow more than one shape-aspect owner",
                        ));
                    }
                }
            }
        }
        for item in &self.planned {
            let record = item.record;
            let (field, entries) = if record.entity == "IfcRepresentationMap" {
                (
                    "MappedRepresentation",
                    record
                        .fields
                        .get("MappedRepresentation")
                        .map_or(&[][..], std::slice::from_ref),
                )
            } else {
                let field = if record.entity == "IfcShapeAspect" {
                    "ShapeRepresentations"
                } else if schema.is_subtype(&record.entity, "IfcProductRepresentation") {
                    "Representations"
                } else {
                    continue;
                };
                let entries = record
                    .fields
                    .get(field)
                    .and_then(Value::as_array)
                    .map_or(&[][..], Vec::as_slice);
                (field, entries)
            };
            for entry in entries {
                let Some(alias) = entry.get("ref").and_then(Value::as_str) else {
                    continue;
                };
                if let Some(&owner) = attached_representations.get(alias) {
                    if record.entity != "IfcShapeAspect" || record.key.as_deref() != Some(owner) {
                        return Err(invalid(
                            &format!("{}.fields.{field}", row_path(item.index, record)),
                            format_args!(
                                "IfcShapeModel.WR11: {alias:?} already belongs to attached IfcShapeAspect {owner:?}"
                            ),
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    /// Encode the entire graph, then place the records in their reserved slots.
    pub(crate) fn write(self, out: &mut Writer) -> Result<(), ExportError> {
        if self.planned.is_empty() {
            return Ok(());
        }
        let schema = Schema::load()?;
        self.validate_attached_aspect_representations(schema)?;
        let resolve = |alias: &str| self.resolve(alias);
        let mut encoded = Vec::with_capacity(self.planned.len());
        for planned in &self.planned {
            let record = planned.record;
            let path = row_path(planned.index, record);
            let entity = schema.entity(&record.entity).ok_or_else(|| {
                invalid(&path, "unknown IFC4X3_ADD2 entity name (case-sensitive)")
            })?;
            for field in record.fields.keys() {
                if !entity.fields.iter().any(|known| known.name == *field) {
                    return Err(invalid(
                        &format!("{path}.fields.{field}"),
                        "not an explicit IFC attribute on this entity",
                    ));
                }
            }
            let mut fields = Vec::with_capacity(entity.fields.len());
            for field in &entity.fields {
                let at = format!("{path}.fields.{}", field.name);
                if record.entity == "IfcShapeAspect" && field.name == "PartOfProductDefinitionShape"
                {
                    if let Some(&(owner, _)) = record
                        .key
                        .as_deref()
                        .and_then(|key| self.shape_aspect_owners.get(key))
                    {
                        // This internal reference is resolved only for this one field.
                        // It is not a user-visible raw-record alias.
                        let key = "native-shape-aspect-owner";
                        let reference = serde_json::json!({"ref":key});
                        fields.push(schema.encode(field, &reference, &at, |name| {
                            (name == key).then_some(owner.reference())
                        })?);
                        continue;
                    }
                }
                let authored = record.fields.get(&field.name);
                if field.derived {
                    if authored.is_some() {
                        return Err(invalid(&at, "omit the derived IFC attribute"));
                    }
                    fields.push("*".into());
                    continue;
                }
                let value = if field.name == "GlobalId" {
                    authored.or(planned.generated_global_id.as_ref())
                } else {
                    authored
                };
                match value {
                    Some(value) if !value.is_null() => {
                        fields.push(schema.encode(field, value, &at, resolve)?);
                    }
                    _ if field.optional => fields.push("$".into()),
                    _ => return Err(invalid(&at, "required IFC attribute")),
                }
            }
            encoded.push((
                planned.id,
                record.entity.to_ascii_uppercase(),
                fields.join(","),
            ));
        }
        for (id, token, args) in encoded {
            out.entity_at(id, &token, args);
        }
        Ok(())
    }
}

fn add_alias<'a>(
    aliases: &mut BTreeMap<&'a str, (Id, &'a AuthoredRecord)>,
    native_ids: &BTreeMap<&str, Id>,
    alias: &'a str,
    id: Id,
    record: &'a AuthoredRecord,
    path: &str,
) -> Result<(), ExportError> {
    if native_ids.contains_key(alias) {
        return Err(invalid(
            path,
            format_args!("reference alias {alias:?} belongs to a native IFC record"),
        ));
    }
    if aliases.contains_key(alias) {
        return Err(invalid(
            path,
            format_args!("duplicate record reference alias {alias:?}"),
        ));
    }
    aliases.insert(alias, (id, record));
    Ok(())
}

/// Reserve authored records before native metadata links to them.
/// Explicit record GlobalIds must already be reserved through ModelData.
pub(crate) fn prepare<'data, 'index>(
    out: &mut Writer,
    ids: &mut Ids,
    records: &'data [AuthoredRecord],
    native_ids: &'index BTreeMap<&'data str, Id>,
    native_classes: &'index BTreeMap<&'data str, &'data str>,
) -> Result<PreparedRecords<'data, 'index>, ExportError> {
    let mut prepared = PreparedRecords {
        planned: Vec::with_capacity(records.len()),
        aliases: BTreeMap::new(),
        shape_aspect_owners: BTreeMap::new(),
        native_ids,
        native_classes,
    };
    if records.is_empty() {
        return Ok(prepared);
    }
    let schema = Schema::load()?;

    // Reserve all slots before encoding a reference. This allows edges to
    // earlier or later records without changing the model graph.
    for (index, record) in records.iter().enumerate() {
        let path = row_path(index, record);
        let definition = schema
            .entity(&record.entity)
            .ok_or_else(|| invalid(&path, "unknown IFC4X3_ADD2 entity name (case-sensitive)"))?;
        if definition.is_abstract {
            return Err(invalid(&path, "abstract IFC entity cannot be instantiated"));
        }
        if record.entity == "IfcProject" || schema.is_subtype(&record.entity, "IfcProject") {
            return Err(invalid(
                &path,
                "the scene export has one IfcProject; use project metadata for the native project",
            ));
        }
        if let Some(key) = &record.key {
            if key.trim().is_empty() {
                return Err(invalid(
                    &format!("{path}.key"),
                    "expected a nonblank record key",
                ));
            }
        }
        let id = out.reserve();
        if let Some(key) = &record.key {
            add_alias(
                &mut prepared.aliases,
                native_ids,
                key,
                id,
                record,
                &format!("{path}.key"),
            )?;
        }
        if let Some(guid) = record.authored_global_id() {
            if record.key.as_deref() != Some(guid) {
                add_alias(
                    &mut prepared.aliases,
                    native_ids,
                    guid,
                    id,
                    record,
                    &format!("{path}.fields.GlobalId"),
                )?;
            }
        }
        let rooted = record.entity == "IfcRoot" || schema.is_subtype(&record.entity, "IfcRoot");
        let generated_global_id = (rooted && !record.fields.contains_key("GlobalId"))
            .then(|| Value::String(ids.allocate()));
        prepared.planned.push(PlannedRecord {
            index,
            record,
            id,
            generated_global_id,
        });
    }

    Ok(prepared)
}

/// A normal serde_json::Value object accepts repeated keys and keeps the last
/// one. Reject them here, including in nested selectors/references, so that
/// explicit authored input is never silently overwritten before encoding.
struct StrictValue(Value);

impl<'de> Deserialize<'de> for StrictValue {
    fn deserialize<D: Deserializer<'de>>(source: D) -> Result<Self, D::Error> {
        source.deserialize_any(JsonValue)
    }
}

fn read_unique<'de, A: MapAccess<'de>>(mut source: A) -> Result<BTreeMap<String, Value>, A::Error> {
    let mut fields = BTreeMap::new();
    while let Some(key) = source.next_key::<String>()? {
        if fields.contains_key(&key) {
            return Err(A::Error::custom(format!(
                "duplicate key {key:?} in authored IFC record fields"
            )));
        }
        fields.insert(key, source.next_value::<StrictValue>()?.0);
    }
    Ok(fields)
}

fn unique_fields<'de, D: Deserializer<'de>>(
    source: D,
) -> Result<BTreeMap<String, Value>, D::Error> {
    struct FieldMap;
    impl<'de> Visitor<'de> for FieldMap {
        type Value = BTreeMap<String, Value>;

        fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
            out.write_str("an authored IFC field object")
        }

        fn visit_map<A: MapAccess<'de>>(self, source: A) -> Result<Self::Value, A::Error> {
            read_unique(source)
        }
    }

    source.deserialize_map(FieldMap)
}

struct JsonValue;

impl<'de> Visitor<'de> for JsonValue {
    type Value = StrictValue;

    fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("an authored IFC field JSON value")
    }

    fn visit_bool<E: serde::de::Error>(self, value: bool) -> Result<Self::Value, E> {
        Ok(StrictValue(Value::Bool(value)))
    }

    fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Self::Value, E> {
        self.visit_string(value.to_owned())
    }

    fn visit_string<E: serde::de::Error>(self, value: String) -> Result<Self::Value, E> {
        Ok(StrictValue(Value::String(value)))
    }

    fn visit_i64<E: serde::de::Error>(self, value: i64) -> Result<Self::Value, E> {
        Ok(StrictValue(Value::Number(Number::from(value))))
    }

    fn visit_u64<E: serde::de::Error>(self, value: u64) -> Result<Self::Value, E> {
        Ok(StrictValue(Value::Number(Number::from(value))))
    }

    fn visit_f64<E: serde::de::Error>(self, value: f64) -> Result<Self::Value, E> {
        let number = Number::from_f64(value).ok_or_else(|| E::custom("non-finite IFC number"))?;
        Ok(StrictValue(Value::Number(number)))
    }

    fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
        Ok(StrictValue(Value::Null))
    }

    fn visit_none<E: serde::de::Error>(self) -> Result<Self::Value, E> {
        Ok(StrictValue(Value::Null))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut source: A) -> Result<Self::Value, A::Error> {
        let mut values = Vec::new();
        while let Some(value) = source.next_element::<StrictValue>()? {
            values.push(value.0);
        }
        Ok(StrictValue(Value::Array(values)))
    }

    fn visit_map<A: MapAccess<'de>>(self, source: A) -> Result<Self::Value, A::Error> {
        let fields = read_unique(source)?;
        Ok(StrictValue(Value::Object(fields.into_iter().collect())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn authored_sweep() -> Vec<AuthoredRecord> {
        serde_json::from_str(
            r#"[
                {"key":"sweep","entity":"IfcExtrudedAreaSolid","fields":{
                    "SweptArea":{"ref":"section"},"Position":{"ref":"solid-position"},
                    "ExtrudedDirection":{"ref":"sweep-direction"},"Depth":4.25
                }},
                {"key":"section","entity":"IfcRectangleProfileDef","fields":{
                    "ProfileType":"AREA","ProfileName":"Declared area",
                    "Position":{"ref":"profile-position"},"XDim":4.5,"YDim":2
                }},
                {"key":"sweep-direction","entity":"IfcDirection","fields":{"DirectionRatios":[3,1,-4]}},
                {"key":"solid-position","entity":"IfcAxis2Placement3D","fields":{
                    "Location":{"ref":"xyz"},"Axis":{"ref":"axis"},"RefDirection":{"ref":"ref3"}
                }},
                {"key":"profile-position","entity":"IfcAxis2Placement2D","fields":{
                    "Location":{"ref":"xy"},"RefDirection":{"ref":"ref2"}
                }},
                {"key":"xyz","entity":"IfcCartesianPoint","fields":{"Coordinates":[-0.5,2,0.25]}},
                {"key":"xy","entity":"IfcCartesianPoint","fields":{"Coordinates":[-0.125,0.375]}},
                {"key":"axis","entity":"IfcDirection","fields":{"DirectionRatios":[0,0,4]}},
                {"key":"ref3","entity":"IfcDirection","fields":{"DirectionRatios":[0,2,1]}},
                {"key":"ref2","entity":"IfcDirection","fields":{"DirectionRatios":[2,-3]}}
            ]"#,
        )
        .expect("decode one authored rectangle extrusion with both frames")
    }

    fn authored_rounded_sweep() -> Vec<AuthoredRecord> {
        let mut authored = authored_sweep();
        authored[1].entity = "IfcRoundedRectangleProfileDef".into();
        authored[1]
            .fields
            .insert("RoundingRadius".into(), json!(0.375));
        authored
    }

    fn authored_ellipse_sweep() -> Vec<AuthoredRecord> {
        let mut authored = authored_sweep();
        authored[1].entity = "IfcEllipseProfileDef".into();
        let fields = &mut authored[1].fields;
        fields.remove("XDim");
        fields.remove("YDim");
        fields.insert("SemiAxis1".into(), json!(0.33));
        fields.insert("SemiAxis2".into(), json!(0.11));
        authored
    }

    #[test]
    fn ellipse_preserves_axis_order_class_position_and_profile_alias() {
        for (x, y, has_position) in [(0.33, 0.11, true), (0.11, 0.33, true), (0.18, 0.18, false)] {
            let mut authored = authored_ellipse_sweep();
            let fields = &mut authored[1].fields;
            fields.insert("SemiAxis1".into(), json!(x));
            fields.insert("SemiAxis2".into(), json!(y));
            if !has_position {
                fields.remove("Position");
                fields.remove("ProfileName");
            }
            let mut twin = authored[1].clone();
            twin.key = Some("separate-equal-ellipse".into());
            authored.push(twin);
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let empty = BTreeMap::new();
            let empty_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &empty, &empty_classes).unwrap();
            let attached = graph
                .reference_swept_solid("sweep", "objects[1].reference_swept_solid")
                .expect("any order of two positive radii qualifies");
            let material = graph
                .entity_reference("section", "IfcProfileDef", "material profile")
                .unwrap();
            let twin = graph
                .entity_reference("separate-equal-ellipse", "IfcProfileDef", "other profile")
                .unwrap();
            assert_ne!(material.to_string(), twin.to_string());
            assert!(graph
                .entity_reference("section", "IfcCircleProfileDef", "circle contrast")
                .is_err());
            let (name_token, pose_token) = if has_position {
                (
                    "'Declared area'",
                    graph
                        .entity_reference("profile-position", "IfcAxis2Placement2D", "profile pose")
                        .unwrap()
                        .to_string(),
                )
            } else {
                ("$", "$".into())
            };
            graph.write(&mut out).unwrap();
            let p21 = out.finish();
            for id in [material, twin] {
                assert!(p21.contains(&format!(
                    "{id}=IFCELLIPSEPROFILEDEF(.AREA.,{name_token},{pose_token},{x},{y});"
                )));
            }
            assert!(p21.contains(&format!("{attached}=IFCEXTRUDEDAREASOLID({material},")));
            assert!(!p21.contains("IFCCIRCLEPROFILEDEF("));
        }
    }

    #[test]
    fn ellipse_requires_two_positive_lengths_in_its_existing_area_frame() {
        for (field, value, reason) in ["SemiAxis1", "SemiAxis2"]
            .into_iter()
            .flat_map(|field| {
                [
                    None,
                    Some(Value::Null),
                    Some(json!(0.0)),
                    Some(json!(-0.02)),
                    Some(json!(true)),
                    Some(json!("0.02")),
                ]
                .into_iter()
                .map(move |value| (field, value, "IfcPositiveLengthMeasure"))
            })
            .chain([
                (
                    "ProfileType",
                    Some(json!("CURVE")),
                    "SweptAreaType requires AREA",
                ),
                (
                    "Position",
                    Some(json!({"ref":"solid-position"})),
                    "IfcAxis2Placement2D",
                ),
            ])
        {
            let mut authored = authored_ellipse_sweep();
            if let Some(value) = value {
                authored[1].fields.insert(field.into(), value);
            } else {
                authored[1].fields.remove(field);
            }
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let empty = BTreeMap::new();
            let empty_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &empty, &empty_classes).unwrap();
            let error = graph
                .reference_swept_solid("sweep", "objects[1].reference_swept_solid")
                .err()
                .expect("invalid IFC area profile field")
                .to_string();
            assert!(error.contains(&format!(".SweptArea.{field}")), "{error}");
            assert!(error.contains(reason), "{error}");
        }
    }

    fn authored_hollow_rectangle_sweep() -> Vec<AuthoredRecord> {
        let mut authored = authored_sweep();
        authored[1].entity = "IfcRectangleHollowProfileDef".into();
        authored[1]
            .fields
            .insert("WallThickness".into(), json!(0.125));
        authored
    }

    fn authored_l_sweep() -> Vec<AuthoredRecord> {
        let mut authored = authored_sweep();
        authored[1].entity = "IfcLShapeProfileDef".into();
        let fields = &mut authored[1].fields;
        fields.remove("XDim");
        fields.remove("YDim");
        fields.insert("Depth".into(), json!(2));
        fields.insert("Width".into(), json!(4.5));
        fields.insert("Thickness".into(), json!(0.125));
        authored
    }

    fn authored_u_sweep() -> Vec<AuthoredRecord> {
        let mut authored = authored_sweep();
        authored[1].entity = "IfcUShapeProfileDef".into();
        let fields = &mut authored[1].fields;
        fields.remove("XDim");
        fields.remove("YDim");
        fields.insert("Depth".into(), json!(2));
        fields.insert("FlangeWidth".into(), json!(4.5));
        fields.insert("WebThickness".into(), json!(0.375));
        fields.insert("FlangeThickness".into(), json!(0.125));
        authored
    }

    fn authored_t_sweep() -> Vec<AuthoredRecord> {
        let mut authored = authored_u_sweep();
        authored[1].entity = "IfcTShapeProfileDef".into();
        authored[1]
            .fields
            .insert("FlangeThickness".into(), json!(1.5));
        authored
    }

    fn authored_c_sweep() -> Vec<AuthoredRecord> {
        let mut authored = authored_sweep();
        authored[1].entity = "IfcCShapeProfileDef".into();
        let fields = &mut authored[1].fields;
        fields.remove("XDim");
        fields.remove("YDim");
        fields.insert("Depth".into(), json!(2));
        fields.insert("Width".into(), json!(4.5));
        fields.insert("WallThickness".into(), json!(0.125));
        fields.insert("Girth".into(), json!(0.25));
        authored
    }

    fn authored_asymmetric_i_sweep() -> Vec<AuthoredRecord> {
        let mut authored = authored_sweep();
        authored[1].entity = "IfcAsymmetricIShapeProfileDef".into();
        let fields = &mut authored[1].fields;
        fields.remove("XDim");
        fields.remove("YDim");
        fields.insert("BottomFlangeWidth".into(), json!(0.26));
        fields.insert("OverallDepth".into(), json!(0.36));
        fields.insert("WebThickness".into(), json!(0.03));
        fields.insert("BottomFlangeThickness".into(), json!(0.05));
        fields.insert("TopFlangeWidth".into(), json!(0.16));
        authored
    }

    const ASYM_I_OWNER: &str = "objects[1].reference_swept_solid";
    const ASYM_I_OPTIONAL: [&str; 7] = [
        "BottomFlangeFilletRadius",
        "TopFlangeThickness",
        "TopFlangeFilletRadius",
        "BottomFlangeEdgeRadius",
        "BottomFlangeSlope",
        "TopFlangeEdgeRadius",
        "TopFlangeSlope",
    ];

    #[test]
    fn asymmetric_i_preserves_wire_slots_unequal_widths_and_exact_resource_identity() {
        let supplied = [
            (json!(0.01), "0.01"),
            (json!(0.035), "0.035"),
            (json!(0.007), "0.007"),
            (json!(0.004), "0.004"),
            (json!(0.025), "0.025"),
            (json!(0.006), "0.006"),
            (json!(-0.04), "-0.04"),
        ];
        let mut cases = vec![
            (false, std::array::from_fn(|_| None)),
            (false, std::array::from_fn(|_| Some((Value::Null, "$")))),
            (
                false,
                std::array::from_fn(|index| (index != 1).then(|| (json!(0), "0.0"))),
            ),
            (true, supplied.clone().map(Some)),
        ];
        for (index, value) in supplied.iter().enumerate() {
            let mut isolated = std::array::from_fn(|_| None);
            isolated[index] = Some(value.clone());
            cases.push((false, isolated));
        }
        cases.push((false, supplied.map(Some)));
        for (swap_widths, extras) in cases {
            let mut authored = authored_asymmetric_i_sweep();
            let (bottom, top) = if swap_widths {
                (0.16, 0.26)
            } else {
                (0.26, 0.16)
            };
            let fields = &mut authored[1].fields;
            fields.insert("BottomFlangeWidth".into(), json!(bottom));
            fields.insert("TopFlangeWidth".into(), json!(top));
            let mut wire = ["$"; ASYM_I_OPTIONAL.len()];
            for (index, (name, value)) in ASYM_I_OPTIONAL.into_iter().zip(extras).enumerate() {
                if let Some((value, token)) = value {
                    fields.insert(name.into(), value);
                    wire[index] = token;
                }
            }
            let mut twin = authored[1].clone();
            twin.key = Some("separate-equal-asymmetric-i".into());
            authored.push(twin);
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve exact asymmetric I records");
            let profile = graph
                .entity_reference("section", "IfcProfileDef", "material profile")
                .expect("resolve the same authored profile through its IFC base type");
            let distinct = graph
                .entity_reference(
                    "separate-equal-asymmetric-i",
                    "IfcProfileDef",
                    "material profile",
                )
                .expect("resolve the separate authored key");
            assert_ne!(profile.to_string(), distinct.to_string());
            assert!(graph
                .entity_reference("section", "IfcIShapeProfileDef", "symmetric I control")
                .is_err());
            let solid = graph
                .entity_reference("sweep", "IfcExtrudedAreaSolid", "raw alias")
                .expect("resolve the same extrusion");
            let attached = graph
                .reference_swept_solid("sweep", ASYM_I_OWNER)
                .expect("only published bounds apply");
            assert_eq!(attached.to_string(), solid.to_string());
            graph
                .write(&mut out)
                .expect("write the original reservations");
            let p21 = out.finish();
            let prefix =
                format!("{profile}=IFCASYMMETRICISHAPEPROFILEDEF(.AREA.,'Declared area',#");
            let suffix = format!(
                ",{bottom},0.36,0.03,0.05,{},{top},{});",
                wire[0],
                wire[1..].join(",")
            );
            assert!(p21
                .lines()
                .any(|line| line.starts_with(&prefix) && line.ends_with(&suffix)));
            assert!(p21.contains(&format!("{solid}=IFCEXTRUDEDAREASOLID({profile},")));
            assert_eq!(p21.matches("IFCASYMMETRICISHAPEPROFILEDEF(").count(), 2);
        }
    }

    fn check_asymmetric_i_bound(
        authored: &[AuthoredRecord],
        expectation: Option<(&str, &str, &str)>,
    ) -> String {
        let mut out = Writer::new();
        let mut ids = Ids::new();
        let native_ids = BTreeMap::new();
        let native_classes = BTreeMap::new();
        let graph = prepare(&mut out, &mut ids, authored, &native_ids, &native_classes)
            .expect("reserve exact asymmetric I boundary");
        let attached = graph.reference_swept_solid("sweep", ASYM_I_OWNER);
        if let Some((field, rule, side)) = expectation {
            let error = attached.err().expect("violated IFC bound").to_string();
            assert!(error.contains(&format!("{ASYM_I_OWNER}.SweptArea.{field}")));
            assert!(error.contains(rule), "{error}");
            assert!(error.ends_with(side), "{error}");
        } else {
            attached.expect("published strict or inclusive predicate admits this record");
        }
        graph
            .write(&mut out)
            .expect("original independent raw codec");
        out.finish()
    }

    #[test]
    fn asymmetric_i_flange_sum_is_conditional_and_compares_exact_written_decimals() {
        let rule = "IfcAsymmetricIShapeProfileDef.ValidFlangeThickness";
        let joint_error = Some(("TopFlangeThickness", rule, "OverallDepth"));
        let mut authored = authored_asymmetric_i_sweep();
        authored[1]
            .fields
            .insert("BottomFlangeThickness".into(), json!(0.22));
        for source_top in [None, Some(Value::Null)] {
            if let Some(value) = source_top {
                authored[1]
                    .fields
                    .insert("TopFlangeThickness".into(), value);
            }
            // Wire only. A reader can invent a top thickness for rendering;
            // the exporter neither supplies that value nor requires its mesh.
            let wire = check_asymmetric_i_bound(&authored, None);
            assert!(wire.contains(",0.36,0.03,0.22,$,0.16,$,$,$,$,$,$);"));
        }
        let mut no_top = authored_asymmetric_i_sweep();
        no_top[1]
            .fields
            .insert("BottomFlangeThickness".into(), json!(0.4));
        let wire = check_asymmetric_i_bound(&no_top, None);
        assert!(wire.contains(",0.36,0.03,0.4,$,0.16,$,$,$,$,$,$);"));
        authored[1]
            .fields
            .insert("TopFlangeThickness".into(), json!(0.14));
        check_asymmetric_i_bound(&authored, joint_error);
        for bottom in [3_u64, 9_007_199_254_740_992, u64::MAX - 2] {
            for (depth, expected) in [
                (bottom + 2, None),
                (bottom + 1, joint_error),
                (bottom, joint_error),
            ] {
                let mut authored = authored_asymmetric_i_sweep();
                let fields = &mut authored[1].fields;
                fields.insert("OverallDepth".into(), json!(depth));
                fields.insert("BottomFlangeThickness".into(), json!(bottom));
                fields.insert("TopFlangeThickness".into(), json!(1));
                let wire = check_asymmetric_i_bound(&authored, expected);
                assert!(wire.contains(&format!(
                    ",{depth}.0,0.03,{bottom}.0,$,0.16,1.0,$,$,$,$,$);"
                )));
            }
        }
        let fields = &mut authored[1].fields;
        fields.insert("OverallDepth".into(), json!(u64::MAX));
        fields.insert("BottomFlangeThickness".into(), json!(u64::MAX));
        fields.insert("TopFlangeThickness".into(), json!(1));
        check_asymmetric_i_bound(&authored, joint_error);
    }

    #[test]
    fn asymmetric_i_web_and_fillet_rules_use_the_corresponding_written_width() {
        for (width, radius, rule) in [
            (
                "BottomFlangeWidth",
                "BottomFlangeFilletRadius",
                "IfcAsymmetricIShapeProfileDef.ValidBottomFilletRadius",
            ),
            (
                "TopFlangeWidth",
                "TopFlangeFilletRadius",
                "IfcAsymmetricIShapeProfileDef.ValidTopFilletRadius",
            ),
        ] {
            let web_error = Some((
                "WebThickness",
                "IfcAsymmetricIShapeProfileDef.ValidWebThickness",
                width,
            ));
            let fillet_error = Some((radius, rule, width));
            for web in [3_u64, 9_007_199_254_740_992, u64::MAX - 3] {
                for (extent, expected) in [(web + 1, None), (web, web_error), (web - 1, web_error)]
                {
                    let mut authored = authored_asymmetric_i_sweep();
                    let fields = &mut authored[1].fields;
                    fields.insert("BottomFlangeWidth".into(), json!(u64::MAX));
                    fields.insert("TopFlangeWidth".into(), json!(u64::MAX));
                    fields.insert("WebThickness".into(), json!(web));
                    fields.insert(width.into(), json!(extent));
                    check_asymmetric_i_bound(&authored, expected);
                }
                for (extent, expected) in
                    [(web + 3, None), (web + 2, None), (web + 1, fillet_error)]
                {
                    let mut authored = authored_asymmetric_i_sweep();
                    let fields = &mut authored[1].fields;
                    fields.insert("BottomFlangeWidth".into(), json!(u64::MAX));
                    fields.insert("TopFlangeWidth".into(), json!(u64::MAX));
                    fields.insert("WebThickness".into(), json!(web));
                    fields.insert(width.into(), json!(extent));
                    fields.insert(radius.into(), json!(1));
                    check_asymmetric_i_bound(&authored, expected);
                }
            }
            let mut authored = authored_asymmetric_i_sweep();
            let fields = &mut authored[1].fields;
            fields.insert("BottomFlangeWidth".into(), json!(u64::MAX));
            fields.insert("TopFlangeWidth".into(), json!(u64::MAX));
            fields.insert("WebThickness".into(), json!(u64::MAX - 1));
            fields.insert(radius.into(), json!(1));
            check_asymmetric_i_bound(&authored, fillet_error);
        }
    }

    #[test]
    fn asymmetric_i_keeps_formally_valid_reader_limit_radii_on_the_wire() {
        for (field, radius, slots) in [
            (
                "BottomFlangeFilletRadius",
                json!(0.115),
                ",0.115,0.16,0.035,$,$,$,$,$);",
            ),
            (
                "TopFlangeFilletRadius",
                json!(0.065),
                ",$,0.16,0.035,0.065,$,$,$,$);",
            ),
            (
                "BottomFlangeEdgeRadius",
                json!(2),
                ",$,0.16,0.035,$,2.0,$,$,$);",
            ),
            (
                "TopFlangeEdgeRadius",
                json!(3),
                ",$,0.16,0.035,$,$,$,3.0,$);",
            ),
        ] {
            let mut authored = authored_asymmetric_i_sweep();
            let fields = &mut authored[1].fields;
            fields.insert("TopFlangeThickness".into(), json!(0.035));
            fields.insert(field.into(), radius);
            // Only literal IFC validation belongs here. The renderer may
            // fail to generate a mesh for those exact, permitted values.
            let wire = check_asymmetric_i_bound(&authored, None);
            assert!(wire.contains(slots));
        }
    }

    #[test]
    fn asymmetric_i_requires_only_declared_slot_domains_before_attachment() {
        for (field, value, diagnostic) in [
            ("BottomFlangeWidth", None, "IfcPositiveLengthMeasure"),
            (
                "OverallDepth",
                Some(Value::Null),
                "IfcPositiveLengthMeasure",
            ),
            ("WebThickness", Some(json!(0)), "IfcPositiveLengthMeasure"),
            (
                "BottomFlangeThickness",
                Some(json!(-0.05)),
                "IfcPositiveLengthMeasure",
            ),
            (
                "TopFlangeWidth",
                Some(json!(false)),
                "IfcPositiveLengthMeasure",
            ),
            (
                "TopFlangeThickness",
                Some(json!(0)),
                "IfcPositiveLengthMeasure",
            ),
            (
                "BottomFlangeFilletRadius",
                Some(json!(-0.01)),
                "IfcNonNegativeLengthMeasure",
            ),
            (
                "TopFlangeFilletRadius",
                Some(json!("Infinity")),
                "IfcNonNegativeLengthMeasure",
            ),
            (
                "BottomFlangeEdgeRadius",
                Some(json!(false)),
                "IfcNonNegativeLengthMeasure",
            ),
            (
                "TopFlangeEdgeRadius",
                Some(json!(-0.006)),
                "IfcNonNegativeLengthMeasure",
            ),
            (
                "BottomFlangeSlope",
                Some(json!([0.025])),
                "IfcPlaneAngleMeasure",
            ),
            ("TopFlangeSlope", Some(json!("NaN")), "IfcPlaneAngleMeasure"),
            (
                "ProfileType",
                Some(json!("CURVE")),
                "SweptAreaType requires AREA",
            ),
            (
                "Position",
                Some(json!({"ref":"solid-position"})),
                "IfcAxis2Placement2D",
            ),
        ] {
            let mut authored = authored_asymmetric_i_sweep();
            let fields = &mut authored[1].fields;
            fields.insert("BottomFlangeSlope".into(), json!(0.025));
            fields.insert("TopFlangeSlope".into(), json!(-0.04));
            if let Some(value) = value {
                fields.insert(field.into(), value);
            } else {
                fields.remove(field);
            }
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve Asymmetric I before attachment validation");
            let error = graph
                .reference_swept_solid("sweep", ASYM_I_OWNER)
                .err()
                .expect("refuse the invalid authored slot")
                .to_string();
            assert!(error.contains(&format!("{ASYM_I_OWNER}.SweptArea.{field}")));
            assert!(error.contains(diagnostic), "{error}");
        }
    }

    const C_OWNER: &str = "objects[1].reference_swept_solid";

    #[test]
    fn c_profile_preserves_optional_radius_girth_and_reserved_ids() {
        for (girth, radius, slots) in [
            (json!(0.25), None, "0.25,$"),
            (json!(0.25), Some(Value::Null), "0.25,$"),
            (json!(0.25), Some(json!(0)), "0.25,0.0"),
            (json!(0.25), Some(json!(0.375)), "0.25,0.375"),
            (json!(0.125), None, "0.125,$"),
            (json!(0.0625), None, "0.0625,$"),
        ] {
            let mut authored = authored_c_sweep();
            authored[1].fields.insert("Girth".into(), girth);
            if let Some(radius) = radius {
                authored[1]
                    .fields
                    .insert("InternalFilletRadius".into(), radius);
            }
            let mut distinct = authored[1].clone();
            distinct.key = Some("separate-equal-c".into());
            authored.push(distinct);
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve exact C resources");
            let profile = graph
                .entity_reference("section", "IfcProfileDef", "material profile")
                .expect("resolve the C profile through its IFC base type");
            let twin = graph
                .entity_reference("separate-equal-c", "IfcProfileDef", "material profile")
                .expect("resolve the distinct authored key");
            assert_ne!(profile.to_string(), twin.to_string());
            let solid = graph
                .entity_reference("sweep", "IfcExtrudedAreaSolid", "raw alias")
                .expect("resolve the authored solid");
            let attached = graph
                .reference_swept_solid("sweep", C_OWNER)
                .expect("only published C-profile bounds apply");
            assert_eq!(attached.to_string(), solid.to_string());
            graph.write(&mut out).expect("write original resources");
            let p21 = out.finish();
            let prefix = format!("{profile}=IFCCSHAPEPROFILEDEF(.AREA.,'Declared area',#");
            let suffix = format!(",2.0,4.5,0.125,{slots});");
            assert!(p21
                .lines()
                .any(|line| line.starts_with(&prefix) && line.ends_with(&suffix)));
            assert!(p21.contains(&format!("{solid}=IFCEXTRUDEDAREASOLID({profile},")));
            assert_eq!(p21.matches("IFCCSHAPEPROFILEDEF(").count(), 2);
        }
    }

    fn check_c_attachment_bound(
        governed_field: &str,
        tested_side: &str,
        extent: u64,
        measure: u64,
        radius_wall: Option<u64>,
        referred_rule: Option<&str>,
    ) {
        let mut authored = authored_c_sweep();
        let fields = &mut authored[1].fields;
        fields.insert("Depth".into(), json!(u64::MAX));
        fields.insert("Width".into(), json!(u64::MAX));
        fields.insert(tested_side.into(), json!(extent));
        fields.insert(governed_field.into(), json!(measure));
        if let Some(wall) = radius_wall {
            fields.insert("WallThickness".into(), json!(wall));
        }
        let mut out = Writer::new();
        let mut ids = Ids::new();
        let native_ids = BTreeMap::new();
        let native_classes = BTreeMap::new();
        let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
            .expect("reserve exact boundary resources");
        let attached = graph.reference_swept_solid("sweep", C_OWNER);
        if let Some(rule) = referred_rule {
            let error = attached.err().expect("violated IFC bound").to_string();
            assert!(error.contains(&format!("{C_OWNER}.SweptArea.{governed_field}")));
            assert!(error.contains(rule), "{error}");
            assert!(error.ends_with(tested_side), "{error}");
        } else {
            attached.expect("published C bound permits the exact written decimals");
        }
        graph.write(&mut out).expect("independent raw codec");
        let p21 = out.finish();
        let extent_for = |side| {
            if tested_side == side {
                extent
            } else {
                u64::MAX
            }
        };
        let depth = extent_for("Depth");
        let width = extent_for("Width");
        let wall = radius_wall
            .or((governed_field == "WallThickness").then_some(measure))
            .map_or_else(|| "0.125".into(), |value| format!("{value}.0"));
        let girth = if governed_field == "Girth" {
            format!("{measure}.0")
        } else {
            "0.25".into()
        };
        let radius = if governed_field == "InternalFilletRadius" {
            format!("{measure}.0")
        } else {
            "$".into()
        };
        let suffix = format!(",{depth}.0,{width}.0,{wall},{girth},{radius});");
        assert!(p21
            .lines()
            .any(|line| { line.contains("=IFCCSHAPEPROFILEDEF(") && line.ends_with(&suffix) }));
    }

    #[test]
    fn c_profile_strict_girth_and_wall_bounds_are_exact_on_each_side() {
        for (field, side, rule) in [
            ("Girth", "Depth", "IfcCShapeProfileDef.ValidGirth"),
            (
                "WallThickness",
                "Width",
                "IfcCShapeProfileDef.ValidWallThickness",
            ),
            (
                "WallThickness",
                "Depth",
                "IfcCShapeProfileDef.ValidWallThickness",
            ),
        ] {
            for value in [2_u64, 4_503_599_627_370_496, u64::MAX / 2] {
                let expected = 2 * value;
                check_c_attachment_bound(field, side, expected + 1, value, None, None);
                for bad in [expected, expected - 1] {
                    check_c_attachment_bound(field, side, bad, value, None, Some(rule));
                }
            }
            // The doubled measure is greater than the largest u64 side.
            // For a wall both sides fail, so Width is reported first.
            if field == "Girth" || side == "Width" {
                check_c_attachment_bound(field, side, u64::MAX, u64::MAX / 2 + 1, None, Some(rule));
            }
        }
    }

    #[test]
    fn c_profile_radius_bound_is_inclusive_on_each_side_without_rounded_subtraction() {
        let field = "InternalFilletRadius";
        let rule = "IfcCShapeProfileDef.ValidInternalFilletRadius";
        for side in ["Width", "Depth"] {
            for (wall, radius) in [
                (1_u64, 1_u64),
                (4_503_599_627_370_496, 1),
                (u64::MAX / 2 - 5, 5),
            ] {
                let expected = 2 * (wall + radius);
                for permitted in [expected, expected + 1] {
                    check_c_attachment_bound(field, side, permitted, radius, Some(wall), None);
                }
                check_c_attachment_bound(field, side, expected - 1, radius, Some(wall), Some(rule));
            }
        }
        // The wall itself passes both strict rules, but the radius sum
        // exceeds u64::MAX. Width is the first violated side at equal extents.
        check_c_attachment_bound(field, "Width", u64::MAX, 1, Some(u64::MAX / 2), Some(rule));
    }

    #[test]
    fn c_profile_malformed_fields_keep_the_exact_attached_path() {
        for (field, value, diagnostic) in [
            ("Depth", None, "IfcPositiveLengthMeasure"),
            ("Width", Some(Value::Null), "IfcPositiveLengthMeasure"),
            (
                "WallThickness",
                Some(json!(-0.125)),
                "IfcPositiveLengthMeasure",
            ),
            ("Girth", Some(json!(0)), "IfcPositiveLengthMeasure"),
            ("Depth", Some(json!(false)), "IfcPositiveLengthMeasure"),
            (
                "InternalFilletRadius",
                Some(json!(-0.01)),
                "IfcNonNegativeLengthMeasure",
            ),
            (
                "InternalFilletRadius",
                Some(json!("Infinity")),
                "IfcNonNegativeLengthMeasure",
            ),
            (
                "ProfileType",
                Some(json!("CURVE")),
                "SweptAreaType requires AREA",
            ),
            (
                "Position",
                Some(json!({"ref":"solid-position"})),
                "IfcAxis2Placement2D",
            ),
        ] {
            let mut authored = authored_c_sweep();
            let fields = &mut authored[1].fields;
            if let Some(value) = value {
                fields.insert(field.into(), value);
            } else {
                fields.remove(field);
            }
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve C input before native slot validation");
            let error = graph
                .reference_swept_solid("sweep", C_OWNER)
                .err()
                .expect("reject malformed C profile")
                .to_string();
            assert!(error.contains(&format!("{C_OWNER}.SweptArea.{field}")));
            assert!(error.contains(diagnostic), "{error}");
        }
    }

    const T_OWNER: &str = "objects[1].reference_swept_solid";
    const T_OPTIONAL: [&str; 5] = [
        "FilletRadius",
        "FlangeEdgeRadius",
        "WebEdgeRadius",
        "WebSlope",
        "FlangeSlope",
    ];

    #[test]
    fn t_profile_attachment_preserves_each_optional_slot_and_reserved_identity() {
        let supplied = [
            (json!(10), "10.0"),
            (json!(20), "20.0"),
            (json!(30), "30.0"),
            (json!(-0.025), "-0.025"),
            (json!(0.04), "0.04"),
        ];
        let mut cases = vec![
            std::array::from_fn(|_| None),
            std::array::from_fn(|_| Some((Value::Null, "$"))),
            std::array::from_fn(|_| Some((json!(0), "0.0"))),
        ];
        for (index, value) in supplied.iter().enumerate() {
            let mut isolated = std::array::from_fn(|_| None);
            isolated[index] = Some(value.clone());
            cases.push(isolated);
        }
        cases.push(supplied.map(Some));
        for extras in cases {
            let mut authored = authored_t_sweep();
            let mut tokens = ["$"; T_OPTIONAL.len()];
            for (index, (name, value)) in T_OPTIONAL.into_iter().zip(extras).enumerate() {
                if let Some((value, token)) = value {
                    authored[1].fields.insert(name.into(), value);
                    tokens[index] = token;
                }
            }
            let mut twin = authored[1].clone();
            twin.key = Some("separate-equal-t-section".into());
            authored.push(twin);
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve exact T resources");
            let profile = graph
                .entity_reference("section", "IfcProfileDef", "material profile")
                .expect("resolve the T profile through the same IFC base type");
            let distinct = graph
                .entity_reference(
                    "separate-equal-t-section",
                    "IfcProfileDef",
                    "material profile",
                )
                .expect("resolve the different authored key");
            assert_ne!(profile.to_string(), distinct.to_string());
            let solid = graph
                .entity_reference("sweep", "IfcExtrudedAreaSolid", "raw alias")
                .expect("existing authored extrusion");
            let attached = graph
                .reference_swept_solid("sweep", T_OWNER)
                .expect("T permits FlangeThickness above half the depth");
            assert_eq!(attached.to_string(), solid.to_string());
            graph.write(&mut out).expect("write original reservations");
            let p21 = out.finish();
            let prefix = format!("{profile}=IFCTSHAPEPROFILEDEF(.AREA.,'Declared area',#");
            let suffix = format!(",2.0,4.5,0.375,1.5,{});", tokens.join(","));
            assert!(p21
                .lines()
                .any(|line| line.starts_with(&prefix) && line.ends_with(&suffix)));
            assert!(p21.contains(&format!("{solid}=IFCEXTRUDEDAREASOLID({profile},")));
            assert_eq!(p21.matches("IFCTSHAPEPROFILEDEF(").count(), 2);
        }
    }

    #[test]
    fn t_profile_strict_bounds_use_exact_factor_one_for_both_published_rules() {
        for (extent, thickness, rule) in [
            (
                "Depth",
                "FlangeThickness",
                "IfcTShapeProfileDef.ValidFlangeThickness requires FlangeThickness < Depth",
            ),
            (
                "FlangeWidth",
                "WebThickness",
                "IfcTShapeProfileDef.ValidWebThickness requires WebThickness < FlangeWidth",
            ),
        ] {
            for value in [2_u64, 9_007_199_254_740_992, u64::MAX - 1] {
                for (limit, permitted) in [(value + 1, true), (value, false), (value - 1, false)] {
                    let mut authored = authored_t_sweep();
                    let fields = &mut authored[1].fields;
                    fields.insert(extent.into(), json!(limit));
                    fields.insert(thickness.into(), json!(value));
                    let mut out = Writer::new();
                    let mut ids = Ids::new();
                    let native_ids = BTreeMap::new();
                    let native_classes = BTreeMap::new();
                    let graph =
                        prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                            .expect("reserve exact boundary resources");
                    let attached = graph.reference_swept_solid("sweep", T_OWNER);
                    if permitted {
                        attached.expect("strictly ordered exact written decimals");
                    } else {
                        let error = attached.err().expect("strict IFC bound").to_string();
                        assert!(error.contains(&format!("{T_OWNER}.SweptArea.{thickness}")));
                        assert!(error.contains(rule), "{error}");
                    }
                    graph
                        .write(&mut out)
                        .expect("unchanged independent raw path");
                    let p21 = out.finish();
                    let extent_token = format!(",{limit}.0,");
                    let thickness_token = format!(",{value}.0,");
                    assert!(p21.lines().any(|line| {
                        line.contains("=IFCTSHAPEPROFILEDEF(")
                            && line.contains(&extent_token)
                            && line.contains(&thickness_token)
                    }));
                }
            }
        }
    }

    #[test]
    fn t_profile_rejects_bad_fields_by_their_own_slots() {
        for (field, value, diagnostic) in [
            ("Depth", None, "IfcPositiveLengthMeasure"),
            ("FlangeWidth", Some(Value::Null), "IfcPositiveLengthMeasure"),
            (
                "WebThickness",
                Some(json!(-0.01)),
                "IfcPositiveLengthMeasure",
            ),
            (
                "FlangeThickness",
                Some(json!(0.0)),
                "IfcPositiveLengthMeasure",
            ),
            ("Depth", Some(json!(true)), "IfcPositiveLengthMeasure"),
            (
                "FilletRadius",
                Some(json!(-0.01)),
                "IfcNonNegativeLengthMeasure",
            ),
            (
                "FlangeEdgeRadius",
                Some(json!(false)),
                "IfcNonNegativeLengthMeasure",
            ),
            (
                "WebEdgeRadius",
                Some(json!("Infinity")),
                "IfcNonNegativeLengthMeasure",
            ),
            ("WebSlope", Some(json!([0.025])), "IfcPlaneAngleMeasure"),
            ("FlangeSlope", Some(json!("NaN")), "IfcPlaneAngleMeasure"),
            (
                "ProfileType",
                Some(json!("CURVE")),
                "SweptAreaType requires AREA",
            ),
            (
                "Position",
                Some(json!({"ref":"solid-position"})),
                "IfcAxis2Placement2D",
            ),
        ] {
            let mut authored = authored_t_sweep();
            let fields = &mut authored[1].fields;
            fields.insert("WebSlope".into(), json!(-0.025));
            fields.insert("FlangeSlope".into(), json!(0.04));
            if let Some(value) = value {
                fields.insert(field.into(), value);
            } else {
                fields.remove(field);
            }
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve T before attachment validation");
            let error = graph
                .reference_swept_solid("sweep", T_OWNER)
                .err()
                .expect("reject malformed authored T slot")
                .to_string();
            assert!(error.contains(&format!("{T_OWNER}.SweptArea.{field}")));
            assert!(error.contains(diagnostic), "{error}");
        }
    }

    const U_OWNER: &str = "objects[1].reference_swept_solid";

    #[test]
    fn u_profile_attachment_preserves_optional_slots_and_exact_resource_ids() {
        for (fields, extras) in [
            (vec![], "$,$,$"),
            (
                vec![
                    ("FilletRadius", Value::Null),
                    ("EdgeRadius", Value::Null),
                    ("FlangeSlope", Value::Null),
                ],
                "$,$,$",
            ),
            (
                vec![
                    ("FilletRadius", json!(0)),
                    ("EdgeRadius", json!(0)),
                    ("FlangeSlope", json!(0)),
                ],
                "0.0,0.0,0.0",
            ),
            (
                vec![
                    ("FilletRadius", json!(10)),
                    ("EdgeRadius", json!(20)),
                    ("FlangeSlope", json!(-0.025)),
                ],
                "10.0,20.0,-0.025",
            ),
            (
                vec![("EdgeRadius", json!(0.01)), ("FlangeSlope", json!(0.025))],
                "$,0.01,0.025",
            ),
        ] {
            let mut authored = authored_u_sweep();
            for (field, value) in fields {
                authored[1].fields.insert(field.into(), value);
            }
            let mut distinct = authored[1].clone();
            distinct.key = Some("equal-but-distinct-section".into());
            authored.push(distinct);
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve the authored U records");
            let profile = graph
                .entity_reference("section", "IfcProfileDef", "material profile use")
                .expect("the same authored profile resolves through its base type");
            let twin = graph
                .entity_reference(
                    "equal-but-distinct-section",
                    "IfcProfileDef",
                    "other authored material profile",
                )
                .expect("equal data still has a separate authored key");
            assert_ne!(profile.to_string(), twin.to_string());
            let solid = graph
                .entity_reference("sweep", "IfcExtrudedAreaSolid", "raw alias use")
                .expect("resolve the authored extrusion");
            let attached = graph
                .reference_swept_solid("sweep", U_OWNER)
                .expect("validate the exact U attachment");
            assert_eq!(attached.to_string(), solid.to_string());
            graph.write(&mut out).expect("write the original raw IDs");
            let p21 = out.finish();
            let prefix = format!("{profile}=IFCUSHAPEPROFILEDEF(.AREA.,'Declared area',#");
            let suffix = format!(",2.0,4.5,0.375,0.125,{extras});");
            assert!(p21
                .lines()
                .any(|line| line.starts_with(&prefix) && line.ends_with(&suffix)));
            assert!(p21.contains(&format!("{solid}=IFCEXTRUDEDAREASOLID({profile},")));
            assert_eq!(p21.matches("IFCUSHAPEPROFILEDEF(").count(), 2);
        }
    }

    #[test]
    fn u_profile_checks_both_strict_rules_against_exact_written_decimals() {
        const LIMIT: u64 = 9_007_199_254_740_992;
        for (side, thickness, amount, rule) in [
            (
                "Depth",
                "FlangeThickness",
                LIMIT / 2,
                "IfcUShapeProfileDef.ValidFlangeThickness",
            ),
            (
                "FlangeWidth",
                "WebThickness",
                LIMIT,
                "IfcUShapeProfileDef.ValidWebThickness",
            ),
        ] {
            for (bound, valid) in [(LIMIT + 1, true), (LIMIT, false), (LIMIT - 1, false)] {
                let mut authored = authored_u_sweep();
                let fields = &mut authored[1].fields;
                fields.insert(side.into(), json!(bound));
                fields.insert(thickness.into(), json!(amount));
                let mut out = Writer::new();
                let mut ids = Ids::new();
                let native_ids = BTreeMap::new();
                let native_classes = BTreeMap::new();
                let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                    .expect("reserve the exact near-boundary resources");
                let answer = graph.reference_swept_solid("sweep", U_OWNER);
                if valid {
                    answer.expect("strictly ordered exact decimals admit the attachment");
                } else {
                    let error = answer.err().expect("strict IFC bound").to_string();
                    assert!(error.contains(&format!("{U_OWNER}.SweptArea.{thickness}")));
                    assert!(error.contains(rule), "{error}");
                }
                // The raw graph keeps its independent record behavior.
                graph
                    .write(&mut out)
                    .expect("write the unmodified raw record");
                let p21 = out.finish();
                let bound_token = format!(",{bound}.0,");
                let amount_token = format!(",{amount}.0,");
                assert!(p21.lines().any(|line| {
                    line.contains("=IFCUSHAPEPROFILEDEF(")
                        && line.contains(&bound_token)
                        && line.contains(&amount_token)
                }));
            }
        }
    }

    #[test]
    fn u_profile_refuses_wrong_slots_with_indexed_diagnostics() {
        for (field, value, diagnostic) in [
            ("Depth", None, "IfcPositiveLengthMeasure"),
            ("FlangeWidth", Some(Value::Null), "IfcPositiveLengthMeasure"),
            (
                "WebThickness",
                Some(json!(-0.01)),
                "IfcPositiveLengthMeasure",
            ),
            (
                "FlangeThickness",
                Some(json!(0.0)),
                "IfcPositiveLengthMeasure",
            ),
            ("Depth", Some(json!(true)), "IfcPositiveLengthMeasure"),
            (
                "FilletRadius",
                Some(json!(-0.01)),
                "IfcNonNegativeLengthMeasure",
            ),
            (
                "EdgeRadius",
                Some(json!("Infinity")),
                "IfcNonNegativeLengthMeasure",
            ),
            ("FlangeSlope", Some(json!([0.025])), "IfcPlaneAngleMeasure"),
            (
                "ProfileType",
                Some(json!("CURVE")),
                "SweptAreaType requires AREA",
            ),
            (
                "Position",
                Some(json!({"ref":"solid-position"})),
                "IfcAxis2Placement2D",
            ),
        ] {
            let mut authored = authored_u_sweep();
            let fields = &mut authored[1].fields;
            if let Some(value) = value {
                fields.insert(field.into(), value);
            } else {
                fields.remove(field);
            }
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve U input before native slot validation");
            let error = graph
                .reference_swept_solid("sweep", U_OWNER)
                .err()
                .expect("refuse the invalid U attachment")
                .to_string();
            assert!(error.contains(&format!("{U_OWNER}.SweptArea.{field}")));
            assert!(error.contains(diagnostic), "{error}");
        }
    }

    const L_OWNER: &str = "objects[1].reference_swept_solid";

    fn l_attachment_error(authored: &[AuthoredRecord]) -> String {
        let mut out = Writer::new();
        let mut ids = Ids::new();
        let native_ids = BTreeMap::new();
        let native_classes = BTreeMap::new();
        let graph = prepare(&mut out, &mut ids, authored, &native_ids, &native_classes)
            .expect("reserve the authored L fixture before typed attachment checks");
        graph
            .reference_swept_solid("sweep", L_OWNER)
            .err()
            .expect("reject malformed L profile attachment")
            .to_string()
    }

    #[test]
    fn l_profile_attachment_preserves_absent_or_authored_slots_and_exact_reused_ids() {
        for (fields, width, extras) in [
            (vec![], "$", "$,$,$"),
            (
                vec![("Width", Value::Null), ("LegSlope", Value::Null)],
                "$",
                "$,$,$",
            ),
            (
                vec![
                    ("Width", json!(4.5)),
                    ("FilletRadius", json!(0)),
                    ("EdgeRadius", json!(0)),
                    ("LegSlope", json!(0)),
                ],
                "4.5",
                "0.0,0.0,0.0",
            ),
            // EXPRESS supplies no further bounds on these radii or slope.
            (
                vec![
                    ("Width", json!(4.5)),
                    ("FilletRadius", json!(10)),
                    ("EdgeRadius", json!(20)),
                    ("LegSlope", json!(-0.025)),
                ],
                "4.5",
                "10.0,20.0,-0.025",
            ),
        ] {
            let mut authored = authored_l_sweep();
            authored[1].fields.remove("Width");
            for (field, value) in fields {
                authored[1].fields.insert(field.into(), value);
            }
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve the authored L fixture");
            let original_profile = graph
                .entity_reference("section", "IfcProfileDef", "old material profile use")
                .expect("native material resolves the same exact profile");
            let original_solid = graph
                .entity_reference("sweep", "IfcExtrudedAreaSolid", "raw alias use")
                .expect("raw extrusion resolves before the attachment");
            let attached = graph.reference_swept_solid("sweep", L_OWNER).unwrap();
            assert_eq!(attached.to_string(), original_solid.to_string());
            graph
                .write(&mut out)
                .expect("serialize original raw reservations");
            let p21 = out.finish();
            let prefix = format!("{original_profile}=IFCLSHAPEPROFILEDEF(.AREA.,'Declared area',#");
            let suffix = format!(",2.0,{width},0.125,{extras});");
            assert!(p21
                .lines()
                .any(|line| line.starts_with(&prefix) && line.ends_with(&suffix)));
            assert!(p21.contains(&format!(
                "{original_solid}=IFCEXTRUDEDAREASOLID({original_profile},"
            )));
            assert_eq!(p21.matches("IFCLSHAPEPROFILEDEF(").count(), 1);
        }
    }

    #[test]
    fn l_profile_valid_thickness_compares_both_sides_in_exact_wire_decimals() {
        const THICKNESS: u64 = 9_007_199_254_740_992;
        for side in ["Depth", "Width"] {
            for (limit, valid) in [
                (THICKNESS + 1, true),
                (THICKNESS, false),
                (THICKNESS - 1, false),
            ] {
                let mut authored = authored_l_sweep();
                let fields = &mut authored[1].fields;
                fields.insert("Depth".into(), json!(THICKNESS + 10));
                fields.insert("Width".into(), json!(THICKNESS + 10));
                fields.insert("Thickness".into(), json!(THICKNESS));
                fields.insert(side.into(), json!(limit));
                let mut out = Writer::new();
                let mut ids = Ids::new();
                let native_ids = BTreeMap::new();
                let native_classes = BTreeMap::new();
                let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                    .expect("reserve both authored near-boundary L profile lengths");
                let answer = graph.reference_swept_solid("sweep", L_OWNER);
                if valid {
                    answer.expect("adjacent large decimal values are strictly ordered");
                } else {
                    let error = answer.err().expect("strict thickness bound").to_string();
                    assert!(error.contains(&format!("{L_OWNER}.SweptArea.Thickness")));
                    assert!(error.contains(&format!(
                        "IfcLShapeProfileDef.ValidThickness requires Thickness < {side}"
                    )));
                }
                // These checks are scoped to attachment. The independent raw
                // graph remains serializable, with its original decimal tokens.
                graph
                    .write(&mut out)
                    .expect("unchanged independent raw writer");
                let p21 = out.finish();
                let limit_token = format!(",{limit}.0,");
                let suffix = format!(",{THICKNESS}.0,$,$,$);");
                assert!(p21.lines().any(|line| {
                    line.contains("=IFCLSHAPEPROFILEDEF(")
                        && line.contains(&limit_token)
                        && line.ends_with(&suffix)
                }));
            }
        }
    }

    #[test]
    fn l_profile_attachment_refuses_malformed_fields_with_the_exact_path() {
        for (name, value, diagnostic) in [
            ("Depth", None, "IfcPositiveLengthMeasure"),
            ("Thickness", Some(Value::Null), "IfcPositiveLengthMeasure"),
            ("Depth", Some(json!(0.0)), "IfcPositiveLengthMeasure"),
            ("Thickness", Some(json!(-0.125)), "IfcPositiveLengthMeasure"),
            ("Width", Some(json!(false)), "IfcPositiveLengthMeasure"),
            ("Width", Some(json!(0)), "IfcPositiveLengthMeasure"),
            ("Width", Some(json!("1.0")), "IfcPositiveLengthMeasure"),
            (
                "FilletRadius",
                Some(json!(-0.01)),
                "IfcNonNegativeLengthMeasure",
            ),
            (
                "EdgeRadius",
                Some(json!("Infinity")),
                "IfcNonNegativeLengthMeasure",
            ),
            ("LegSlope", Some(json!("NaN")), "IfcPlaneAngleMeasure"),
            (
                "ProfileType",
                Some(json!("CURVE")),
                "SweptAreaType requires AREA",
            ),
            (
                "Position",
                Some(json!({"ref":"solid-position"})),
                "expected authored IfcAxis2Placement2D",
            ),
        ] {
            let mut authored = authored_l_sweep();
            if let Some(value) = value {
                authored[1].fields.insert(name.into(), value);
            } else {
                authored[1].fields.remove(name);
            }
            let error = l_attachment_error(&authored);
            assert!(
                error.contains(&format!("{L_OWNER}.SweptArea.{name}")),
                "{error}"
            );
            assert!(error.contains(diagnostic), "{error}");
        }
    }

    const HOLLOW_OWNER: &str = "objects[1].reference_swept_solid";

    fn check_hollow_rectangle_attachment(authored: &[AuthoredRecord]) -> Result<Id, ExportError> {
        let mut out = Writer::new();
        let mut ids = Ids::new();
        let native_ids = BTreeMap::new();
        let native_classes = BTreeMap::new();
        prepare(&mut out, &mut ids, authored, &native_ids, &native_classes)?
            .reference_swept_solid("sweep", HOLLOW_OWNER)
    }

    #[test]
    fn hollow_rectangle_attachment_keeps_exact_ids_and_independent_radius_slots() {
        for (inner, outer, expected) in [
            (None, None, "$,$"),
            (Some(Value::Null), Some(Value::Null), "$,$"),
            (Some(json!(0)), Some(json!(0)), "0.0,0.0"),
            (Some(json!(0)), Some(Value::Null), "0.0,$"),
            (Some(Value::Null), Some(json!(0)), "$,0.0"),
            (Some(json!(0.25)), None, "0.25,$"),
            (None, Some(json!(0.375)), "$,0.375"),
            (Some(json!(0.25)), Some(json!(0.375)), "0.25,0.375"),
        ] {
            let mut authored = authored_hollow_rectangle_sweep();
            for (field, value) in [("InnerFilletRadius", inner), ("OuterFilletRadius", outer)] {
                if let Some(value) = value {
                    authored[1].fields.insert(field.into(), value);
                }
            }
            let mut equal_profile = authored[1].clone();
            equal_profile.key = Some("equal-hollow-profile".into());
            authored.push(equal_profile);
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve exact profiles and solid");
            let solid = graph
                .reference_swept_solid("sweep", HOLLOW_OWNER)
                .expect("same authored solid accepts independent radius slots");
            let lookup = |alias, class| {
                graph
                    .entity_reference(alias, class, "hollow rectangle attachment")
                    .expect("exact record ID exists")
            };
            let section = lookup("section", "IfcProfileDef");
            let other = lookup("equal-hollow-profile", "IfcProfileDef");
            assert_ne!(section.to_string(), other.to_string());
            let profile_position = lookup("profile-position", "IfcAxis2Placement2D");
            let solid_position = lookup("solid-position", "IfcAxis2Placement3D");
            let direction = lookup("sweep-direction", "IfcDirection");
            graph.write(&mut out).expect("write the original raw links");
            let p21 = out.finish();
            for id in [section, other] {
                assert!(p21.contains(&format!(
                    "{id}=IFCRECTANGLEHOLLOWPROFILEDEF(.AREA.,'Declared area',{profile_position},4.5,2.0,0.125,{expected});"
                )));
            }
            assert!(p21.contains(&format!(
                "{solid}=IFCEXTRUDEDAREASOLID({section},{solid_position},{direction},4.25);"
            )));
            assert_eq!(p21.matches("=IFCRECTANGLEHOLLOWPROFILEDEF(").count(), 2);
            assert!(!p21.contains("=IFCMATERIAL"));
        }
    }

    #[test]
    fn hollow_rectangle_three_exact_rules_check_each_side() {
        for side in ["XDim", "YDim"] {
            for (field, rule, smaller, equal, larger, equality_valid) in [
                (
                    "WallThickness",
                    "ValidWallThickness",
                    0.24999999999999997,
                    0.25,
                    0.25000000000000006,
                    false,
                ),
                (
                    "InnerFilletRadius",
                    "ValidInnerRadius",
                    0.20999999999999996,
                    0.21,
                    0.21000000000000002,
                    true,
                ),
                (
                    "OuterFilletRadius",
                    "ValidOuterRadius",
                    0.24999999999999997,
                    0.25,
                    0.25000000000000006,
                    true,
                ),
            ] {
                for (value, valid) in [(smaller, true), (equal, equality_valid), (larger, false)] {
                    let mut authored = authored_hollow_rectangle_sweep();
                    let short = &mut authored[1].fields;
                    short.insert("XDim".into(), json!(0.8));
                    short.insert("YDim".into(), json!(0.8));
                    short.insert("WallThickness".into(), json!(0.04));
                    short.insert(side.into(), json!(0.5));
                    short.insert(field.into(), json!(value));
                    let result = check_hollow_rectangle_attachment(&authored);
                    if valid {
                        result.expect("valid exact IFC hollow boundary");
                    } else {
                        let error = result
                            .err()
                            .expect("published bound must reject")
                            .to_string();
                        assert!(error.contains(&format!("{HOLLOW_OWNER}.SweptArea.{field}")));
                        assert!(error.contains(&format!("IfcRectangleHollowProfileDef.{rule}")));
                        assert!(error.ends_with(side), "{error}");
                    }
                }
            }
        }
    }

    #[test]
    fn hollow_rectangle_uses_exact_large_decimals_in_all_three_rules() {
        const BIG: u64 = 9_007_199_254_740_993;
        // These wall and inner/outer controls have distinct written integers
        // but equal f64 bounds, so a float comparison alone cannot pass.
        let wall = BIG + 2;
        let cases = [
            ("WallThickness", wall, wall, 2 * wall, 2 * wall + 1),
            ("InnerFilletRadius", BIG, 4, 2 * BIG + 7, 2 * BIG + 8),
            ("OuterFilletRadius", 1, BIG, 2 * BIG - 1, 2 * BIG),
        ];
        for side in ["XDim", "YDim"] {
            for (field, thickness, value, invalid_side, valid_side) in cases {
                assert_eq!(invalid_side as f64, valid_side as f64, "{field}");
                for (length, valid) in [(invalid_side, false), (valid_side, true)] {
                    let mut authored = authored_hollow_rectangle_sweep();
                    for (field, value) in [
                        ("XDim", 2 * BIG + 100),
                        ("YDim", 2 * BIG + 100),
                        ("WallThickness", thickness),
                        (side, length),
                        (field, value),
                    ] {
                        authored[1].fields.insert(field.into(), json!(value));
                    }
                    let result = check_hollow_rectangle_attachment(&authored);
                    if valid {
                        result.expect("valid large written decimal");
                    } else {
                        let error = result
                            .err()
                            .expect("invalid large written decimal")
                            .to_string();
                        assert!(error.contains(&format!("{HOLLOW_OWNER}.SweptArea.{field}")));
                        assert!(error.ends_with(side), "{error}");
                    }
                }
            }
        }
    }

    #[test]
    fn hollow_rectangle_checks_required_positive_and_supplied_nonnegative_measures() {
        for field in ["XDim", "YDim", "WallThickness"] {
            for bad in [
                None,
                Some(Value::Null),
                Some(json!(0)),
                Some(json!(-0.2)),
                Some(json!("0.2")),
                Some(json!(false)),
            ] {
                let mut authored = authored_hollow_rectangle_sweep();
                if let Some(bad) = bad {
                    authored[1].fields.insert(field.into(), bad);
                } else {
                    authored[1].fields.remove(field);
                }
                let error = check_hollow_rectangle_attachment(&authored)
                    .err()
                    .expect("required positive measure is missing or invalid")
                    .to_string();
                assert!(error.contains(&format!("{HOLLOW_OWNER}.SweptArea.{field}")));
                assert!(error.contains("IfcPositiveLengthMeasure"));
            }
        }
        for field in ["InnerFilletRadius", "OuterFilletRadius"] {
            for bad in [json!(-0.2), json!("0.2"), json!(true), json!([]), json!({})] {
                let mut authored = authored_hollow_rectangle_sweep();
                authored[1].fields.insert(field.into(), bad);
                let error = check_hollow_rectangle_attachment(&authored)
                    .err()
                    .expect("supplied optional radius must be finite and nonnegative")
                    .to_string();
                assert!(error.contains(&format!("{HOLLOW_OWNER}.SweptArea.{field}")));
                assert!(error.contains("IfcNonNegativeLengthMeasure"));
            }
        }
    }

    #[test]
    fn hollow_rectangle_preserves_allowed_wire_when_contours_cross() {
        let mut authored = authored_hollow_rectangle_sweep();
        for (field, value) in [
            ("XDim", 0.42),
            ("YDim", 0.28),
            ("WallThickness", 0.015),
            ("InnerFilletRadius", 0.0),
            ("OuterFilletRadius", 0.13),
        ] {
            authored[1].fields.insert(field.into(), json!(value));
        }
        let mut out = Writer::new();
        let mut ids = Ids::new();
        let native_ids = BTreeMap::new();
        let native_classes = BTreeMap::new();
        let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
            .expect("reserve the author's graph");
        graph
            .reference_swept_solid("sweep", HOLLOW_OWNER)
            .expect("all stated IFC numeric rules pass");
        graph.write(&mut out).expect("preserve the supplied fields");
        assert!(out.finish().contains(",0.42,0.28,0.015,0.0,0.13);"));
    }

    #[test]
    fn unattached_raw_hollow_rectangle_keeps_previous_wire_path() {
        let mut authored = authored_hollow_rectangle_sweep();
        // Valid wire types; the attached-only rule would reject this equality.
        authored[1].fields.insert("WallThickness".into(), json!(1));
        let mut out = Writer::new();
        let mut ids = Ids::new();
        let native_ids = BTreeMap::new();
        let native_classes = BTreeMap::new();
        let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
            .expect("reserve raw records");
        graph
            .write(&mut out)
            .expect("do not impose attachment rules on raw records");
        let p21 = out.finish();
        assert!(p21.contains("=IFCRECTANGLEHOLLOWPROFILEDEF("));
        assert!(p21.contains(",4.5,2.0,1.0,$,$);"));
        assert!(!p21.contains("=IFCSHAPEREPRESENTATION("));
    }

    #[test]
    fn rounded_rectangle_reuses_exact_profile_and_solid_ids() {
        let mut authored = authored_rounded_sweep();
        let mut equal_profile = authored[1].clone();
        equal_profile.key = Some("same-fields-other-profile".into());
        authored.push(equal_profile);
        let mut out = Writer::new();
        let mut ids = Ids::new();
        let native_ids = BTreeMap::new();
        let native_classes = BTreeMap::new();
        let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
            .expect("reserve the two explicitly authored profiles");
        let solid = graph
            .reference_swept_solid("sweep", "objects[0].reference_swept_solid")
            .expect("validate the existing solid with both placements");
        let lookup = |alias, class| {
            graph
                .entity_reference(alias, class, "rounded graph")
                .expect("resolve the source record exactly")
        };
        let section = lookup("section", "IfcProfileDef");
        let other = lookup("same-fields-other-profile", "IfcProfileDef");
        assert_ne!(section.to_string(), other.to_string());
        let profile_position = lookup("profile-position", "IfcAxis2Placement2D");
        let solid_position = lookup("solid-position", "IfcAxis2Placement3D");
        let direction = lookup("sweep-direction", "IfcDirection");
        graph
            .write(&mut out)
            .expect("encode only the authored graph");
        let p21 = out.finish();
        for id in [section, other] {
            assert!(p21.contains(&format!(
                "{id}=IFCROUNDEDRECTANGLEPROFILEDEF(.AREA.,'Declared area',{profile_position},4.5,2.0,0.375);"
            )));
        }
        assert!(p21.contains(&format!(
            "{solid}=IFCEXTRUDEDAREASOLID({section},{solid_position},{direction},4.25);"
        )));
        assert!(p21.contains(&format!("{direction}=IFCDIRECTION((3.0,1.0,-4.0));")));
        assert_eq!(p21.matches("=IFCROUNDEDRECTANGLEPROFILEDEF(").count(), 2);
        assert!(!p21.contains("=IFCMATERIAL"));
    }

    #[test]
    fn rounded_rectangle_valid_radius_is_inclusive_for_both_sides() {
        const OWNER: &str = "objects[1].reference_swept_solid";
        for (x, y, radius, violated_side) in [
            (0.2, 0.3, 0.09999999999999999, None),
            (0.2, 0.3, 0.1, None),
            (0.2, 0.3, 0.10000000000000002, Some("XDim")),
            (0.3, 0.2, 0.09999999999999999, None),
            (0.3, 0.2, 0.1, None),
            (0.3, 0.2, 0.10000000000000002, Some("YDim")),
            (0.2, 0.2, 0.1, None),
        ] {
            let mut authored = authored_rounded_sweep();
            for (field, value) in [("XDim", x), ("YDim", y), ("RoundingRadius", radius)] {
                authored[1].fields.insert(field.into(), json!(value));
            }
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve finite positive source values");
            let result = graph.reference_swept_solid("sweep", OWNER);
            if let Some(side) = violated_side {
                let error = result
                    .err()
                    .expect("reject the first larger written decimal")
                    .to_string();
                assert!(error.contains(&format!("{OWNER}.SweptArea.RoundingRadius")));
                assert!(error.contains(&format!(
                    "IfcRoundedRectangleProfileDef.ValidRadius requires 2 * RoundingRadius <= {side}"
                )));
            } else {
                result.expect("accept exact equality or a smaller positive radius");
            }
        }
    }

    #[test]
    fn rounded_rectangle_valid_radius_distinguishes_large_written_decimals() {
        const RADIUS: u64 = 9_007_199_254_740_993;
        const EQUAL: u64 = 2 * RADIUS;
        const BELOW: u64 = EQUAL - 1;
        const ABOVE: u64 = EQUAL + 4;
        assert_eq!(EQUAL as f64, BELOW as f64);
        for (x, y, violated_side) in [
            (EQUAL, ABOVE, None),
            (BELOW, ABOVE, Some("XDim")),
            (ABOVE, EQUAL, None),
            (ABOVE, BELOW, Some("YDim")),
        ] {
            let mut authored = authored_rounded_sweep();
            for (field, n) in [("XDim", x), ("YDim", y), ("RoundingRadius", RADIUS)] {
                authored[1].fields.insert(field.into(), json!(n));
            }
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve exact large integer tokens");
            let result = graph.reference_swept_solid("sweep", "objects[0].reference_swept_solid");
            if let Some(side) = violated_side {
                let error = result
                    .err()
                    .expect("equal f64 values are not equal decimals");
                assert!(error.to_string().contains(&format!("<= {side}")));
            } else {
                result.expect("accept the exact authored bound");
                graph
                    .write(&mut out)
                    .expect("write the integers without rounding");
                let suffix = format!(",{x}.0,{y}.0,{RADIUS}.0);");
                assert!(out.finish().lines().any(|line| {
                    line.contains("=IFCROUNDEDRECTANGLEPROFILEDEF(") && line.ends_with(&suffix)
                }));
            }
        }
    }

    #[test]
    fn rounded_rectangle_rejects_missing_or_malformed_fields_with_path() {
        const OWNER: &str = "objects[1].reference_swept_solid";
        for (field, value, diagnostic) in [
            ("XDim", None, "IfcPositiveLengthMeasure"),
            ("YDim", Some(json!(false)), "IfcPositiveLengthMeasure"),
            ("RoundingRadius", None, "IfcPositiveLengthMeasure"),
            (
                "RoundingRadius",
                Some(Value::Null),
                "IfcPositiveLengthMeasure",
            ),
            (
                "RoundingRadius",
                Some(json!(0.0)),
                "IfcPositiveLengthMeasure",
            ),
            (
                "RoundingRadius",
                Some(json!(-0.2)),
                "IfcPositiveLengthMeasure",
            ),
            (
                "RoundingRadius",
                Some(json!("0.2")),
                "IfcPositiveLengthMeasure",
            ),
            (
                "ProfileType",
                Some(json!("CURVE")),
                "SweptAreaType requires AREA",
            ),
            (
                "Position",
                Some(json!({"ref":"solid-position"})),
                "expected authored IfcAxis2Placement2D",
            ),
        ] {
            let mut authored = authored_rounded_sweep();
            if let Some(value) = value {
                authored[1].fields.insert(field.into(), value);
            } else {
                authored[1].fields.remove(field);
            }
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve the raw records before validating the attachment");
            let error = graph
                .reference_swept_solid("sweep", OWNER)
                .err()
                .expect("reject invalid authored rounded data")
                .to_string();
            assert!(
                error.contains(&format!("{OWNER}.SweptArea.{field}")),
                "{error}"
            );
            assert!(error.contains(diagnostic), "{error}");
        }
    }

    #[test]
    fn rounded_rectangle_without_attachment_keeps_the_existing_raw_wire_path() {
        let mut authored = authored_rounded_sweep();
        authored[1]
            .fields
            .insert("RoundingRadius".into(), json!(1.125));
        let mut out = Writer::new();
        let mut ids = Ids::new();
        let native_ids = BTreeMap::new();
        let native_classes = BTreeMap::new();
        let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
            .expect("reserve the independent raw records");
        let error = graph
            .reference_swept_solid("sweep", "objects[0].reference_swept_solid")
            .err()
            .expect("the attached path must check the IFC bound");
        assert!(error.to_string().contains(
            "IfcRoundedRectangleProfileDef.ValidRadius requires 2 * RoundingRadius <= YDim"
        ));
        let section = graph
            .entity_reference("section", "IfcRectangleProfileDef", "raw rectangle alias")
            .expect("raw profile aliases still resolve by subtype");
        let solid = graph
            .entity_reference("sweep", "IfcExtrudedAreaSolid", "raw solid alias")
            .expect("the same raw graph can still resolve its explicitly authored extrusion");
        graph
            .write(&mut out)
            .expect("raw wire path does not check this WHERE rule");
        let p21 = out.finish();
        assert!(p21.contains(&format!("{solid}=IFCEXTRUDEDAREASOLID({section},")));
        assert!(p21.lines().any(|line| {
            line.starts_with(&format!("{section}=IFCROUNDEDRECTANGLEPROFILEDEF("))
                && line.ends_with(",4.5,2.0,1.125);")
        }));
    }

    fn authored_circular_sweep(hollow: bool) -> Vec<AuthoredRecord> {
        let mut authored = authored_sweep();
        let profile = &mut authored[1];
        profile.fields.remove("XDim");
        profile.fields.remove("YDim");
        profile.fields.insert("Radius".into(), json!(0.375));
        profile.entity = if hollow {
            profile.fields.insert("WallThickness".into(), json!(0.0625));
            "IfcCircleHollowProfileDef"
        } else {
            "IfcCircleProfileDef"
        }
        .into();
        authored
    }

    #[test]
    fn circular_sweeps_reuse_the_authored_profile_and_preserve_optional_placement() {
        for (hollow, keep_position) in [(false, true), (true, true), (true, false)] {
            let mut authored = authored_circular_sweep(hollow);
            if !keep_position {
                authored[1].fields.insert("Position".into(), Value::Null);
            }
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve exact shape, position and aliased profile");
            let solid = graph
                .reference_swept_solid("sweep", "objects[1].reference_swept_solid")
                .expect("resolve the circular profile in the attached extrusion");
            let profile = graph
                .entity_reference("section", "IfcProfileDef", "material_profile")
                .expect("the same source can be reused by an authored material member");
            let position = if keep_position {
                graph
                    .entity_reference(
                        "profile-position",
                        "IfcAxis2Placement2D",
                        "profile position",
                    )
                    .expect("reuse the same authored 2D placement")
                    .to_string()
            } else {
                "$".into()
            };
            graph.write(&mut out).expect("emit the existing graph once");
            let p21 = out.finish();
            let expected = if hollow {
                format!("{profile}=IFCCIRCLEHOLLOWPROFILEDEF(.AREA.,'Declared area',{position},0.375,0.0625);")
            } else {
                format!("{profile}=IFCCIRCLEPROFILEDEF(.AREA.,'Declared area',{position},0.375);")
            };
            assert!(p21.contains(&expected), "{expected}\n{p21}");
            assert!(p21.contains(&format!("{solid}=IFCEXTRUDEDAREASOLID({profile},")));
            assert_eq!(p21.matches("PROFILEDEF(").count(), 1);
            assert!(!p21.contains("=IFCMATERIAL"));
        }
    }

    #[test]
    fn hollow_circle_wr1_compares_exact_written_decimals_and_has_no_tolerance() {
        for (radius, wall, valid) in [
            (json!(u64::MAX), json!(u64::MAX - 1), true),
            (json!(u64::MAX - 1), json!(u64::MAX), false),
            (json!(0.375), json!(0.375), false),
            (json!(0.37500000000000006), json!(0.375), true),
        ] {
            let mut authored = authored_circular_sweep(true);
            authored[1].fields.insert("Radius".into(), radius.clone());
            authored[1]
                .fields
                .insert("WallThickness".into(), wall.clone());
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve two positive source values");
            let result = graph.reference_swept_solid("sweep", "objects[1].reference_swept_solid");
            if valid {
                result.expect("the first written decimal above the thickness is valid");
                graph
                    .write(&mut out)
                    .expect("preserve the two distinct written dimensions");
                let expected = |v: Value| {
                    if let Some(n) = v.as_u64() {
                        format!("{n}.0")
                    } else {
                        v.to_string()
                    }
                };
                let line_suffix = format!(",{},{});", expected(radius), expected(wall));
                assert!(out.finish().lines().any(|line| {
                    line.contains("=IFCCIRCLEHOLLOWPROFILEDEF(") && line.ends_with(&line_suffix)
                }));
            } else {
                let error = result.err().expect("equal or greater thickness fails WR1");
                assert!(error.to_string().contains("IfcCircleHollowProfileDef.WR1"));
            }
        }
    }

    #[test]
    fn circular_sweeps_reject_invalid_profile_kind_dimensions_and_placement() {
        const OWNER: &str = "objects[1].reference_swept_solid";
        for (hollow, field, value, diagnostic) in [
            (
                false,
                "ProfileType",
                Some(json!("CURVE")),
                "SweptAreaType requires AREA",
            ),
            (false, "Radius", None, "IfcPositiveLengthMeasure"),
            (
                false,
                "Radius",
                Some(json!(0.0)),
                "IfcPositiveLengthMeasure",
            ),
            (
                true,
                "Radius",
                Some(json!(-0.02)),
                "IfcPositiveLengthMeasure",
            ),
            (
                true,
                "Radius",
                Some(json!("Infinity")),
                "IfcPositiveLengthMeasure",
            ),
            (true, "WallThickness", None, "IfcPositiveLengthMeasure"),
            (
                true,
                "WallThickness",
                Some(Value::Null),
                "IfcPositiveLengthMeasure",
            ),
            (
                true,
                "WallThickness",
                Some(json!(-0.0625)),
                "IfcPositiveLengthMeasure",
            ),
            (
                true,
                "WallThickness",
                Some(json!(0)),
                "IfcPositiveLengthMeasure",
            ),
            (
                true,
                "WallThickness",
                Some(json!(0.75)),
                "IfcCircleHollowProfileDef.WR1",
            ),
            (
                false,
                "Position",
                Some(json!({"ref":"solid-position"})),
                "expected authored IfcAxis2Placement2D",
            ),
        ] {
            let mut authored = authored_circular_sweep(hollow);
            if let Some(value) = value {
                authored[1].fields.insert(field.into(), value);
            } else {
                authored[1].fields.remove(field);
            }
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve the source graph before the typed attachment check");
            let error = graph
                .reference_swept_solid("sweep", OWNER)
                .err()
                .expect("reject invalid authored circle/extrusion fields")
                .to_string();
            assert!(
                error.contains(&format!("{OWNER}.SweptArea.{field}")),
                "{error}"
            );
            assert!(error.contains(diagnostic), "{diagnostic}\n{error}");
        }
    }

    #[test]
    fn arbitrary_closed_polygon_reuses_the_original_extrusion_and_profile() {
        let mut authored = authored_circular_sweep(false);
        let rows: Vec<AuthoredRecord> = serde_json::from_str(include_str!(
            "../tests/fixtures/raw-closed-profile-contrast.json"
        ))
        .expect("authored closed 2D raw profile");
        authored.splice(1..2, rows);
        let mut out = Writer::new();
        let mut ids = Ids::new();
        let native_ids = BTreeMap::new();
        let native_classes = BTreeMap::new();
        let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
            .expect("reserve a valid raw arbitrary closed profile");
        let bound = graph
            .reference_swept_solid("sweep", "objects[1].reference_swept_solid")
            .expect("attach the authored 2D closed polygon");
        let raw_id = graph
            .entity_reference("sweep", "IfcExtrudedAreaSolid", "raw sweep")
            .expect("look up the original extrusion");
        assert!(bound == raw_id, "retain the original STEP record");
        graph
            .write(&mut out)
            .expect("emit the original authored graph");
        let file = out.finish();
        assert_eq!(file.matches("=IFCARBITRARYCLOSEDPROFILEDEF(").count(), 1);
        assert_eq!(file.matches("=IFCPOLYLINE(").count(), 1);
    }

    fn authored_i_sweep() -> Vec<AuthoredRecord> {
        let mut authored = authored_sweep();
        let profile = &mut authored[1];
        profile.entity = "IfcIShapeProfileDef".into();
        profile.fields.remove("XDim");
        profile.fields.remove("YDim");
        for (field, value) in [
            ("OverallWidth", json!(4.5)),
            ("OverallDepth", json!(2)),
            ("WebThickness", json!(0.5)),
            ("FlangeThickness", json!(0.25)),
            ("FilletRadius", json!(0.1)),
            ("FlangeEdgeRadius", json!(0.05)),
            ("FlangeSlope", json!(-0.125)),
        ] {
            profile.fields.insert(field.into(), value);
        }
        authored
    }

    #[test]
    fn reference_sweep_keeps_both_exact_profile_classes_and_supplied_i_fields() {
        for authored in [authored_sweep(), authored_i_sweep()] {
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve the source solid and profile once");
            let solid = graph
                .reference_swept_solid("sweep", "objects[1].reference_swept_solid")
                .expect("accept both supported exact classes");
            let profile = graph
                .entity_reference("section", "IfcProfileDef", "material_profile")
                .expect("another consumer can reuse the same authored profile");
            let position = graph
                .entity_reference(
                    "profile-position",
                    "IfcAxis2Placement2D",
                    "profile position",
                )
                .expect("resolve the same authored local frame");
            graph.write(&mut out).expect("emit the existing graph once");
            let p21 = out.finish();
            let expected = if authored[1].entity == "IfcIShapeProfileDef" {
                format!("{profile}=IFCISHAPEPROFILEDEF(.AREA.,'Declared area',{position},4.5,2.0,0.5,0.25,0.1,0.05,-0.125);")
            } else {
                format!(
                    "{profile}=IFCRECTANGLEPROFILEDEF(.AREA.,'Declared area',{position},4.5,2.0);"
                )
            };
            assert!(p21.contains(&expected), "{expected}\n{p21}");
            assert!(p21.contains(&format!("{solid}=IFCEXTRUDEDAREASOLID({profile},")));
            assert_eq!(p21.matches("PROFILEDEF(").count(), 1);
            assert!(!p21.contains("=IFCMATERIAL"));
        }
    }

    #[test]
    fn i_profile_optionals_only_write_authored_values_and_no_radius_is_inferred() {
        for optional in [None, Some(Value::Null), Some(json!(0))] {
            let mut authored = authored_i_sweep();
            for field in ["FilletRadius", "FlangeEdgeRadius", "FlangeSlope"] {
                if let Some(value) = &optional {
                    authored[1].fields.insert(field.into(), value.clone());
                } else {
                    authored[1].fields.remove(field);
                }
            }
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve I-profile without assumed optional geometry");
            graph
                .reference_swept_solid("sweep", "objects[1].reference_swept_solid")
                .expect("unset and zero are distinct valid authoring choices");
            graph
                .write(&mut out)
                .expect("preserve absence versus explicit zero");
            let p21 = out.finish();
            let ending = if optional.as_ref().is_some_and(|v| !v.is_null()) {
                ",4.5,2.0,0.5,0.25,0.0,0.0,0.0);"
            } else {
                ",4.5,2.0,0.5,0.25,$,$,$);"
            };
            assert!(p21
                .lines()
                .any(|line| line.contains("=IFCISHAPEPROFILEDEF(") && line.ends_with(ending)));
        }
    }

    #[test]
    fn i_profile_rejects_broken_express_bounds_and_wrong_optional_types() {
        const OWNER: &str = "objects[1].reference_swept_solid";
        for (field, value, diagnostic) in [
            ("ProfileType", json!("CURVE"), "SweptAreaType requires AREA"),
            ("OverallWidth", json!(0), "IfcPositiveLengthMeasure"),
            ("OverallDepth", json!(-1), "IfcPositiveLengthMeasure"),
            ("WebThickness", json!(null), "IfcPositiveLengthMeasure"),
            (
                "FlangeThickness",
                json!("Infinity"),
                "IfcPositiveLengthMeasure",
            ),
            ("WebThickness", json!(4.5), "ValidWebThickness"),
            ("WebThickness", json!(4.6), "ValidWebThickness"),
            ("FlangeThickness", json!(1), "ValidFlangeThickness"),
            ("FlangeThickness", json!(1.1), "ValidFlangeThickness"),
            ("FilletRadius", json!(-0.01), "IfcNonNegativeLengthMeasure"),
            (
                "FilletRadius",
                json!(0.7500000000000001),
                "ValidFilletRadius",
            ),
            ("FilletRadius", json!("NaN"), "IfcNonNegativeLengthMeasure"),
            (
                "FlangeEdgeRadius",
                json!(-0.01),
                "IfcNonNegativeLengthMeasure",
            ),
            (
                "FlangeEdgeRadius",
                json!({"unit":"m","value":0.1}),
                "IfcNonNegativeLengthMeasure",
            ),
            ("FlangeSlope", json!("NaN"), "IfcPlaneAngleMeasure"),
        ] {
            let mut authored = authored_i_sweep();
            authored[1].fields.insert(field.into(), value);
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve the supplied data before validating the attachment");
            let error = graph
                .reference_swept_solid("sweep", OWNER)
                .err()
                .expect("reject malformed I geometry or a violated IFC bound")
                .to_string();
            assert!(
                error.contains(&format!("{OWNER}.SweptArea.{field}")),
                "{error}"
            );
            assert!(error.contains(diagnostic), "{diagnostic}\n{error}");
        }
    }

    #[test]
    fn i_profile_where_uses_exact_wire_decimals_for_both_fillet_bounds() {
        for ([width, depth, web, flange, fillet], valid) in [
            ([0.3, 0.7, 0.1, 0.15, 0.1], true),
            ([0.3, 0.7, 0.1, 0.15, 0.10000000000000002], false),
            ([0.5, 0.3, 0.1, 0.1, 0.05], true),
            ([0.5, 0.3, 0.1, 0.1, 0.05000000000000001], false),
            ([1.0, f64::MAX, 0.1, 8e307, 0.05], true),
        ] {
            let mut authored = authored_i_sweep();
            for (field, value) in [
                ("OverallWidth", width),
                ("OverallDepth", depth),
                ("WebThickness", web),
                ("FlangeThickness", flange),
                ("FilletRadius", fillet),
            ] {
                authored[1].fields.insert(field.into(), json!(value));
            }
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve finite supplied geometry");
            let result = graph.reference_swept_solid("sweep", "objects[1].reference_swept_solid");
            if valid {
                result.expect("accept an exact boundary or representable limit");
            } else {
                let error = result
                    .err()
                    .expect("reject the first larger written decimal");
                assert!(error.to_string().contains("ValidFilletRadius"));
            }
        }
    }

    fn authored_z_sweep() -> Vec<AuthoredRecord> {
        let mut authored = authored_sweep();
        authored[1].entity = "IfcZShapeProfileDef".into();
        let fields = &mut authored[1].fields;
        fields.remove("XDim");
        fields.remove("YDim");
        for (field, value) in [
            ("Depth", 0.36),
            ("FlangeWidth", 0.24),
            ("WebThickness", 0.03),
            ("FlangeThickness", 0.04),
        ] {
            fields.insert(field.into(), json!(value));
        }
        authored
    }

    #[test]
    fn z_shape_preserves_exact_step_order_optional_radii_and_record_ids() {
        for (fillet, edge, expected, positioned) in [
            (None, None, "$,$", true),
            (Some(Value::Null), Some(json!(0)), "$,0.0", true),
            (Some(json!(0)), Some(Value::Null), "0.0,$", false),
            (Some(json!(0)), Some(json!(0)), "0.0,0.0", true),
            (Some(json!(0.008)), Some(json!(0.004)), "0.008,0.004", true),
            (Some(json!(1.25)), Some(json!(2.5)), "1.25,2.5", true),
        ] {
            let mut authored = authored_z_sweep();
            let fields = &mut authored[1].fields;
            // This formally allowed ratio is not a promise that a reader meshes it.
            fields.insert("WebThickness".into(), json!(0.26));
            for (key, value) in [("FilletRadius", fillet), ("EdgeRadius", edge)] {
                if let Some(value) = value {
                    fields.insert(key.into(), value);
                }
            }
            if !positioned {
                fields.remove("Position");
                fields.remove("ProfileName");
            }
            let mut twin = authored[1].clone();
            twin.key = Some("distinct-equal-z".into());
            authored.push(twin);
            let mut writer = Writer::new();
            let mut ids = Ids::new();
            let empty = BTreeMap::new();
            let classes = BTreeMap::new();
            let records = prepare(&mut writer, &mut ids, &authored, &empty, &classes).unwrap();
            let sweep = records
                .reference_swept_solid("sweep", "objects[0].reference_swept_solid")
                .unwrap();
            let profile = records
                .entity_reference("section", "IfcProfileDef", "shared material profile")
                .unwrap();
            let other = records
                .entity_reference(
                    "distinct-equal-z",
                    "IfcProfileDef",
                    "other material profile",
                )
                .unwrap();
            assert_ne!(profile.to_string(), other.to_string());
            let (name, position) = if positioned {
                (
                    "'Declared area'",
                    records
                        .entity_reference("profile-position", "IfcAxis2Placement2D", "profile pose")
                        .unwrap()
                        .to_string(),
                )
            } else {
                ("$", "$".into())
            };
            records.write(&mut writer).unwrap();
            let spf = writer.finish();
            for p in [profile, other] {
                assert!(spf.contains(&format!(
                    "{p}=IFCZSHAPEPROFILEDEF(.AREA.,{name},{position},0.36,0.24,0.26,0.04,{expected});"
                )));
            }
            assert!(spf.contains(&format!("{sweep}=IFCEXTRUDEDAREASOLID({profile},")));
            assert!(!spf.contains("=IFCUSHAPEPROFILEDEF("));
        }
    }

    #[test]
    fn z_shape_applies_only_strict_exact_flange_half_depth_rule() {
        const PATH: &str = "objects[0].reference_swept_solid";
        for (depth, flange, accepted) in [
            (json!(0.36), json!(0.17999999999999997), true),
            (json!(0.36), json!(0.18), false),
            (json!(0.36), json!(0.18000000000000002), false),
            (
                json!(18014398509481985_u64),
                json!(9007199254740992_u64),
                true,
            ),
            (
                json!(18014398509481984_u64),
                json!(9007199254740992_u64),
                false,
            ),
            (
                json!(18014398509481985_u64),
                json!(9007199254740993_u64),
                false,
            ),
            (json!(1.7e308), json!(9e307), false),
            (json!(1.5e-323), json!(5e-324), true),
        ] {
            let mut authored = authored_z_sweep();
            authored[1].fields.insert("Depth".into(), depth.clone());
            authored[1]
                .fields
                .insert("FlangeThickness".into(), flange.clone());
            let mut writer = Writer::new();
            let mut ids = Ids::new();
            let empty = BTreeMap::new();
            let classes = BTreeMap::new();
            let records = prepare(&mut writer, &mut ids, &authored, &empty, &classes).unwrap();
            let result = records.reference_swept_solid("sweep", PATH);
            if accepted {
                assert!(result.is_ok(), "exact depth {depth}, flange {flange}");
            } else {
                let reason = result.err().expect("Z flange rule must reject").to_string();
                assert!(reason.contains(&format!("{PATH}.SweptArea.FlangeThickness")));
                assert!(reason.contains("IfcZShapeProfileDef.ValidFlangeThickness"));
            }
        }
    }

    #[test]
    fn z_shape_reports_exact_required_optional_measure_and_area_errors() {
        const PATH: &str = "objects[0].reference_swept_solid";
        for (field, value, expected) in ["Depth", "FlangeWidth", "WebThickness", "FlangeThickness"]
            .into_iter()
            .flat_map(|field| {
                [
                    None,
                    Some(Value::Null),
                    Some(json!(0)),
                    Some(json!(-1)),
                    Some(json!("1")),
                ]
                .into_iter()
                .map(move |value| (field, value, "IfcPositiveLengthMeasure"))
            })
            .chain(
                ["FilletRadius", "EdgeRadius"]
                    .into_iter()
                    .flat_map(|field| {
                        [json!(-0.002), json!(true), json!("0"), json!([])]
                            .into_iter()
                            .map(move |value| (field, Some(value), "IfcNonNegativeLengthMeasure"))
                    }),
            )
            .chain([
                (
                    "ProfileType",
                    Some(json!("CURVE")),
                    "SweptAreaType requires AREA",
                ),
                (
                    "Position",
                    Some(json!({"ref":"solid-position"})),
                    "IfcAxis2Placement2D",
                ),
            ])
        {
            let mut authored = authored_z_sweep();
            let fields = &mut authored[1].fields;
            if let Some(value) = value {
                fields.insert(field.into(), value);
            } else {
                fields.remove(field);
            }
            let mut writer = Writer::new();
            let mut ids = Ids::new();
            let empty = BTreeMap::new();
            let classes = BTreeMap::new();
            let records = prepare(&mut writer, &mut ids, &authored, &empty, &classes).unwrap();
            let error = records
                .reference_swept_solid("sweep", PATH)
                .err()
                .expect("invalid Z profile must be refused")
                .to_string();
            assert!(
                error.contains(&format!("{PATH}.SweptArea.{field}")),
                "{error}"
            );
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn z_shape_raw_graph_does_not_require_native_attachment_or_create_a_representation() {
        let mut authored = authored_z_sweep();
        authored[1].fields.remove("Position");
        authored[1].fields.insert("EdgeRadius".into(), json!(0));
        let mut writer = Writer::new();
        let mut ids = Ids::new();
        let empty = BTreeMap::new();
        let classes = BTreeMap::new();
        let records = prepare(&mut writer, &mut ids, &authored, &empty, &classes).unwrap();
        records.write(&mut writer).unwrap();
        let spf = writer.finish();
        assert!(spf
            .contains("IFCZSHAPEPROFILEDEF(.AREA.,'Declared area',$,0.36,0.24,0.03,0.04,$,0.0);"));
        assert!(spf.contains("=IFCEXTRUDEDAREASOLID("));
        assert!(!spf.contains("=IFCSHAPEREPRESENTATION("));
        assert!(!spf.contains("PLANEANGLEUNIT"));
    }

    fn authored_trapezium_sweep() -> Vec<AuthoredRecord> {
        let mut authored = authored_sweep();
        authored[1].entity = "IfcTrapeziumProfileDef".into();
        authored[1].fields.remove("XDim");
        for (field, value) in [
            ("BottomXDim", 0.42),
            ("TopXDim", 0.26),
            ("YDim", 0.28),
            ("TopXOffset", 0.08),
        ] {
            authored[1].fields.insert(field.into(), json!(value));
        }
        authored
    }

    #[test]
    fn raw_trapezium_keeps_its_schema_graph_without_attachment() {
        let authored = authored_trapezium_sweep();
        let mut out = Writer::new();
        let mut ids = Ids::new();
        let native_ids = BTreeMap::new();
        let native_classes = BTreeMap::new();
        let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
            .expect("reserve the authored subtype");
        graph
            .write(&mut out)
            .expect("leave the raw schema graph independent");
        let p21 = out.finish();
        assert!(p21.contains("=IFCTRAPEZIUMPROFILEDEF("));
        assert!(p21.contains(",0.42,0.26,0.28,0.08);"));
    }

    #[test]
    fn trapezium_keeps_signed_offsets_width_order_class_and_reserved_ids() {
        for (bottom, top, y, offset, position, offset_token) in [
            (0.42, 0.26, 0.28, 0.08, true, "0.08"),
            (0.42, 0.26, 0.28, -0.34, true, "-0.34"),
            (0.42, 0.26, 0.28, 0.52, true, "0.52"),
            (0.24, 0.6, 0.28, 0.0, true, "0.0"),
            (0.42, 0.42, 0.28, 0.0, false, "0.0"),
        ] {
            let mut authored = authored_trapezium_sweep();
            let fields = &mut authored[1].fields;
            fields.insert("BottomXDim".into(), json!(bottom));
            fields.insert("TopXDim".into(), json!(top));
            fields.insert("YDim".into(), json!(y));
            fields.insert("TopXOffset".into(), json!(offset));
            if !position {
                fields.remove("Position");
                fields.remove("ProfileName");
            }
            let mut twin = authored[1].clone();
            twin.key = Some("separate-equal-trapezium".into());
            authored.push(twin);
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve exact authored trapezium records");
            let sweep = graph
                .reference_swept_solid("sweep", "objects[1].reference_swept_solid")
                .expect("all published positive widths and finite signed offsets qualify");
            let actual = graph
                .entity_reference("section", "IfcProfileDef", "material profile")
                .unwrap();
            let other = graph
                .entity_reference(
                    "separate-equal-trapezium",
                    "IfcProfileDef",
                    "distinct profile",
                )
                .unwrap();
            assert_ne!(actual.to_string(), other.to_string());
            let (name, pose) = if position {
                (
                    "'Declared area'",
                    graph
                        .entity_reference("profile-position", "IfcAxis2Placement2D", "profile pose")
                        .unwrap()
                        .to_string(),
                )
            } else {
                ("$", "$".into())
            };
            graph.write(&mut out).unwrap();
            let spf = out.finish();
            for id in [actual, other] {
                assert!(spf.contains(&format!(
                    "{id}=IFCTRAPEZIUMPROFILEDEF(.AREA.,{name},{pose},{bottom},{top},{y},{offset_token});"
                )));
            }
            assert!(spf.contains(&format!("{sweep}=IFCEXTRUDEDAREASOLID({actual},")));
            assert!(!spf.contains("=IFCRECTANGLEPROFILEDEF("));
        }
    }

    #[test]
    fn trapezium_checks_three_positive_lengths_and_one_required_signed_length() {
        const OWNER: &str = "objects[1].reference_swept_solid";
        for (field, value, reason) in ["BottomXDim", "TopXDim", "YDim"]
            .into_iter()
            .flat_map(|field| {
                [
                    None,
                    Some(Value::Null),
                    Some(json!(0.0)),
                    Some(json!(-0.02)),
                    Some(json!(true)),
                    Some(json!("0.02")),
                ]
                .into_iter()
                .map(move |value| (field, value, "IfcPositiveLengthMeasure"))
            })
            .chain(
                [
                    None,
                    Some(Value::Null),
                    Some(json!(false)),
                    Some(json!("0")),
                    Some(json!([0])),
                ]
                .into_iter()
                .map(|value| ("TopXOffset", value, "IfcLengthMeasure")),
            )
            .chain([
                (
                    "ProfileType",
                    Some(json!("CURVE")),
                    "SweptAreaType requires AREA",
                ),
                (
                    "Position",
                    Some(json!({"ref":"solid-position"})),
                    "IfcAxis2Placement2D",
                ),
            ])
        {
            let mut authored = authored_trapezium_sweep();
            if let Some(value) = value {
                authored[1].fields.insert(field.into(), value);
            } else {
                authored[1].fields.remove(field);
            }
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph =
                prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes).unwrap();
            let error = graph
                .reference_swept_solid("sweep", OWNER)
                .err()
                .unwrap()
                .to_string();
            assert!(
                error.contains(&format!("{OWNER}.SweptArea.{field}")),
                "{error}"
            );
            assert!(error.contains(reason), "{error}");
        }
    }

    #[test]
    fn reference_sweep_reuses_the_original_solid_profile_placements_and_signed_values() {
        let authored = authored_sweep();
        let mut out = Writer::new();
        let mut ids = Ids::new();
        let native_ids = BTreeMap::new();
        let native_classes = BTreeMap::new();
        let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
            .expect("reserve solid, profile and all typed reference keys");
        let solid = graph
            .reference_swept_solid("sweep", "objects[0].reference_swept_solid")
            .expect("resolve the authored oblique negative-Z solid");
        assert_eq!(
            solid.to_string(),
            graph
                .reference_swept_solid("sweep", "objects[1].reference_swept_solid")
                .expect("reuse the same solid record")
                .to_string()
        );
        let get_id = |key, class| {
            graph
                .entity_reference(key, class, "sweep graph")
                .expect("resolve original record id")
        };
        let profile = get_id("section", "IfcProfileDef");
        let space_dir = get_id("sweep-direction", "IfcDirection");
        let space_position = get_id("solid-position", "IfcAxis2Placement3D");
        let plan_position = get_id("profile-position", "IfcAxis2Placement2D");
        let x_y_z = get_id("xyz", "IfcCartesianPoint");
        let x_y = get_id("xy", "IfcCartesianPoint");
        let axis = get_id("axis", "IfcDirection");
        let ref3 = get_id("ref3", "IfcDirection");
        let ref2 = get_id("ref2", "IfcDirection");
        graph
            .write(&mut out)
            .expect("emit all raw rows exactly once");
        let p21 = out.finish();
        for expected in [
            format!("{solid}=IFCEXTRUDEDAREASOLID({profile},{space_position},{space_dir},4.25);"),
            format!(
                "{profile}=IFCRECTANGLEPROFILEDEF(.AREA.,'Declared area',{plan_position},4.5,2.0);"
            ),
            format!("{space_position}=IFCAXIS2PLACEMENT3D({x_y_z},{axis},{ref3});"),
            format!("{plan_position}=IFCAXIS2PLACEMENT2D({x_y},{ref2});"),
            format!("{space_dir}=IFCDIRECTION((3.0,1.0,-4.0));"),
            format!("{x_y_z}=IFCCARTESIANPOINT((-0.5,2.0,0.25));"),
            format!("{x_y}=IFCCARTESIANPOINT((-0.125,0.375));"),
            format!("{axis}=IFCDIRECTION((0.0,0.0,4.0));"),
            format!("{ref3}=IFCDIRECTION((0.0,2.0,1.0));"),
            format!("{ref2}=IFCDIRECTION((2.0,-3.0));"),
        ] {
            assert!(p21.contains(&expected), "{expected}\n{p21}");
        }
        assert_eq!(p21.matches("=IFCEXTRUDEDAREASOLID(").count(), 1);
        assert_eq!(p21.matches("=IFCRECTANGLEPROFILEDEF(").count(), 1);
        assert!(!p21.contains("=IFCMATERIAL"));
    }

    #[test]
    fn reference_sweep_keeps_null_or_omitted_positions_and_directions_unset() {
        for explicit_null in [false, true] {
            let mut authored = authored_sweep();
            for (record, field) in [
                (0, "Position"),
                (1, "Position"),
                (3, "Axis"),
                (3, "RefDirection"),
                (4, "RefDirection"),
            ] {
                if explicit_null {
                    authored[record]
                        .fields
                        .insert(field.to_owned(), Value::Null);
                } else {
                    authored[record].fields.remove(field);
                }
            }
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve source graph with absent fields");
            let profile = graph
                .entity_reference("section", "IfcRectangleProfileDef", "SweptArea")
                .expect("reference the unchanged profile");
            let direction = graph
                .entity_reference("sweep-direction", "IfcDirection", "ExtrudedDirection")
                .expect("reference the unchanged direction");
            let solid = graph
                .reference_swept_solid("sweep", "objects[0].reference_swept_solid")
                .expect("optional placements are not needed");
            graph
                .write(&mut out)
                .expect("write without fabricating fields");
            let p21 = out.finish();
            assert!(p21.contains(&format!(
                "{solid}=IFCEXTRUDEDAREASOLID({profile},$,{direction},4.25);"
            )));
            assert!(p21.contains("=IFCRECTANGLEPROFILEDEF(.AREA.,'Declared area',$,4.5,2.0);"));

            authored[0]
                .fields
                .insert("Position".to_owned(), json!({"ref":"solid-position"}));
            authored[1]
                .fields
                .insert("Position".to_owned(), json!({"ref":"profile-position"}));
            let mut out = Writer::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve placements with omitted frame directions");
            graph
                .reference_swept_solid("sweep", "objects[0].reference_swept_solid")
                .expect("2D and 3D placements may omit directions");
            let x_y_z = graph
                .entity_reference("xyz", "IfcCartesianPoint", "solid location")
                .expect("read unchanged solid point");
            let x_y = graph
                .entity_reference("xy", "IfcCartesianPoint", "profile location")
                .expect("read unchanged profile point");
            graph
                .write(&mut out)
                .expect("write unchanged authored placements");
            let p21 = out.finish();
            assert!(p21.contains(&format!("=IFCAXIS2PLACEMENT3D({x_y_z},$,$);")));
            assert!(p21.contains(&format!("=IFCAXIS2PLACEMENT2D({x_y},$);")));
        }
    }

    #[test]
    fn reference_sweep_rejects_bad_nested_shapes_dimensions_directions_and_axes() {
        const OWNER: &str = "objects[1].reference_swept_solid";
        for (index, field, value, diagnostic) in [
            (0, "SweptArea", json!({"ref":"xyz"}), ".SweptArea: reference"),
            (1, "ProfileType", json!("CURVE"), ".SweptArea.ProfileType"),
            (1, "XDim", json!(0), ".SweptArea.XDim: IfcPositiveLengthMeasure"),
            (1, "YDim", json!(-2), ".SweptArea.YDim: IfcPositiveLengthMeasure"),
            (0, "Depth", json!(0), ".Depth: IfcPositiveLengthMeasure"),
            (0, "Depth", json!("Infinity"), ".Depth: IfcPositiveLengthMeasure"),
            (2, "DirectionRatios", json!([1, 0]), ".ExtrudedDirection.DirectionRatios: expected 3"),
            (2, "DirectionRatios", json!([1, -3, 0]), "requires nonzero local Z"),
            (2, "DirectionRatios", json!([0, 0, 0]), ".ExtrudedDirection.DirectionRatios: IfcDirection.MagnitudeGreaterZero"),
            (0, "Position", json!({"ref":"profile-position"}), "expected authored IfcAxis2Placement3D"),
            (1, "Position", json!({"ref":"solid-position"}), "expected authored IfcAxis2Placement2D"),
            (5, "Coordinates", json!([0, 0]), ".Position.Location.Coordinates: expected exactly three"),
            (6, "Coordinates", json!([0, 0, 0]), ".SweptArea.Position.Location.Coordinates: expected exactly two"),
            (9, "DirectionRatios", json!([0, 0]), ".SweptArea.Position.RefDirection.DirectionRatios: IfcDirection.MagnitudeGreaterZero"),
            (9, "DirectionRatios", json!([0, "NaN"]), ".SweptArea.Position.RefDirection.DirectionRatios: expected 2"),
            (3, "Axis", Value::Null, "AxisAndRefDirProvision"),
            (3, "RefDirection", Value::Null, "AxisAndRefDirProvision"),
            (7, "DirectionRatios", json!([0, 1]), ".Position.Axis.DirectionRatios: expected 3"),
            (8, "DirectionRatios", json!([0, 0, 10]), "AxisToRefDirPosition"),
            (8, "DirectionRatios", json!([0, 0, -10]), "AxisToRefDirPosition"),
        ] {
            let mut authored = authored_sweep();
            authored[index].fields.insert(field.to_owned(), value);
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve before shape-role validation");
            let error = graph
                .reference_swept_solid("sweep", OWNER)
                .err()
                .expect("reject invalid authored extrusion data")
                .to_string();
            assert!(error.contains(OWNER), "{error}");
            assert!(error.contains(diagnostic), "{diagnostic}\n{error}");
        }
    }

    #[test]
    fn reference_sweep_distinguishes_rectangular_taper_from_straight_role() {
        let mut authored = authored_sweep();
        authored[0].entity = "IfcExtrudedAreaSolidTapered".into();
        authored[0]
            .fields
            .insert("EndSweptArea".into(), json!({"ref":"taper-end"}));
        let mut end = authored[1].clone();
        end.key = Some("taper-end".into());
        end.fields.insert("XDim".into(), json!(2.25));
        end.fields.insert("YDim".into(), json!(1));
        authored.push(end);
        let mut out = Writer::new();
        let mut ids = Ids::new();
        let native_ids = BTreeMap::new();
        let native_classes = BTreeMap::new();
        let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
            .expect("reserve the separately authored tapered extrusion");
        let (geometry, rep_type) = graph
            .reference_swept_solid_in_units(
                "sweep",
                "objects[1].reference_swept_solid",
                IfcLength::Metre,
            )
            .expect("attach the rectangular taper")
            .geometry_and_type();
        assert_eq!(rep_type, "AdvancedSweptSolid");
        assert!(
            graph
                .reference_swept_solid("sweep", "objects[1].reference_swept_solid")
                .unwrap()
                == geometry
        );
        let error = graph
            .reference_swept_solid("missing", "objects[1].reference_swept_solid")
            .err()
            .expect("lookup requires the exact authored key");
        assert!(error
            .to_string()
            .contains("unknown authored IFC record reference"));
        graph
            .write(&mut out)
            .expect("keep the generic tapered solid export");
        assert_eq!(
            out.finish()
                .matches("=IFCEXTRUDEDAREASOLIDTAPERED(")
                .count(),
            1
        );
    }

    #[test]
    fn exact_decimal_predicate_rejects_retained_underflow_and_extreme_exponents() {
        let written = ScaledRatio::from_written_number;
        assert!(written("-0.000e-2147483648", -0.0).is_some_and(ScaledRatio::is_zero));
        assert!(written("0.0e99999999999999999999", 0.0).is_some_and(ScaledRatio::is_zero));
        assert!(written("-1e-400", -0.0).is_none());
        assert!(written("1e-2147483648", 0.0).is_none());
        assert!(written("0.1e-2147483648", f64::MIN_POSITIVE).is_none());
        assert!(written("1000e2147483647", f64::MAX).is_none());
        assert!(written("1e309", f64::INFINITY).is_none());
        assert!(written("1e309", f64::MAX).is_none());
    }

    #[test]
    fn exact_decimal_predicate_keeps_finite_boundary_and_integer_written_values() {
        let least = ScaledRatio::from_number(&Number::from_f64(f64::from_bits(1)).unwrap())
            .expect("pinned smallest nonzero f64");
        assert_eq!((least.significand, least.exponent), (5, -324));
        let highest = ScaledRatio::from_number(&Number::from_f64(f64::MAX).unwrap())
            .expect("pinned largest finite f64");
        assert_eq!(highest.exponent + highest.significand.ilog10() as i32, 308);
        let int = ScaledRatio::from_number(&Number::from(9_007_199_254_741_011_u64))
            .expect("exact authored u64");
        assert_eq!((int.significand, int.exponent), (9_007_199_254_741_011, 0));
    }

    #[test]
    fn scaled_cross_minors_preserve_the_nonzero_test_at_numeric_limits() {
        let scaled = |value: Value| {
            ScaledRatio::from_number(value.as_number().expect("a JSON number"))
                .expect("a finite signed ratio")
        };
        let zero = ScaledRatio::ZERO;
        let huge = scaled(json!(f64::MAX));
        let tiny = scaled(json!(f64::from_bits(1)));
        assert!(nonparallel([huge, tiny, zero], [huge, zero, zero]));
        assert!(!nonparallel(
            [huge, tiny, zero],
            [
                scaled(json!(-f64::MAX)),
                scaled(json!(-f64::from_bits(1))),
                zero
            ]
        ));
        let max_int = scaled(json!(u64::MAX));
        let next_int = scaled(json!(u64::MAX - 1));
        assert!(nonparallel(
            [max_int, next_int, zero],
            [max_int, max_int, zero]
        ));
        assert!(!nonparallel(
            [scaled(json!(2)), scaled(json!(4.0)), scaled(json!(-2))],
            [scaled(json!(1.0)), scaled(json!(2)), scaled(json!(-1.0))]
        ));
    }

    #[test]
    fn reference_sweep_checks_parallelism_of_decimal_tokens_actually_written() {
        const OWNER: &str = "objects[1].reference_swept_solid";
        for (reference_y, parallel) in [(0.9, true), (0.9000000000000001, false)] {
            let mut authored = authored_sweep();
            authored[7]
                .fields
                .insert("DirectionRatios".into(), json!([0.1, 0.3, 0.0]));
            authored[8]
                .fields
                .insert("DirectionRatios".into(), json!([0.3, reference_y, 0.0]));
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve a decimal-axis input");
            let result = graph.reference_swept_solid("sweep", OWNER);
            if parallel {
                let error = result
                    .err()
                    .expect("exact decimal vectors are parallel")
                    .to_string();
                assert!(error.contains("AxisToRefDirPosition"), "{error}");
            } else {
                result.expect("one differing decimal digit makes these axes nonparallel");
                graph
                    .write(&mut out)
                    .expect("keep the exact decimal input ratios");
                let p21 = out.finish();
                assert!(p21.contains("=IFCDIRECTION((0.1,0.3,0.0));"));
                assert!(p21.contains("=IFCDIRECTION((0.3,0.9000000000000001,0.0));"));
            }
        }
    }

    fn authored_polyline() -> Vec<AuthoredRecord> {
        serde_json::from_str(
            r#"[
                {"key":"p1","entity":"IfcCartesianPoint","fields":{"Coordinates":[-30.5,20,7.25]}},
                {"key":"line","entity":"IfcPolyline","fields":{
                    "Points":[{"ref":"p3"},{"ref":"p1"},{"ref":"p2"},{"ref":"p3"}]
                }},
                {"key":"p2","entity":"IfcCartesianPoint","fields":{"Coordinates":[-40,20,17.5]}},
                {"key":"p3","entity":"IfcCartesianPoint","fields":{"Coordinates":[130,200.5,-12.25]}}
            ]"#,
        )
        .expect("decode one polyline with explicitly ordered aliases")
    }

    fn authored_plan_polyline() -> Vec<AuthoredRecord> {
        let mut authored = authored_polyline();
        for (index, xy) in [
            (0, json!([-30.5, 20])),
            (2, json!([-40, 20])),
            (3, json!([130, 200.5])),
        ] {
            authored[index].fields.insert("Coordinates".to_owned(), xy);
        }
        authored
    }

    #[test]
    fn footprint_keeps_the_same_curve_order_and_explicit_open_or_closed_path() {
        for closed in [false, true] {
            let mut authored = authored_plan_polyline();
            if !closed {
                authored[1]
                    .fields
                    .get_mut("Points")
                    .and_then(Value::as_array_mut)
                    .expect("the fixture contains an authored ordered list")
                    .truncate(3);
            }
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve the source curve and points");
            let get_id = |key| {
                graph
                    .entity_reference(key, "IfcCartesianPoint", "line.Points")
                    .expect("resolve the exact point record")
            };
            let [p1, p2, p3] = [get_id("p1"), get_id("p2"), get_id("p3")];
            let exact = |path| {
                let FootprintCurve::Direct(line) = graph
                    .footprint_polyline("line", path, IfcLength::Metre)
                    .expect("resolve the authored 2D polyline")
                else {
                    panic!("a plain polyline remains a direct item");
                };
                line
            };
            let line = exact("objects[1].footprint_polyline");
            assert_eq!(
                line.to_string(),
                exact("objects[3].footprint_polyline").to_string()
            );
            graph
                .write(&mut out)
                .expect("emit the referenced rows once");
            let p21 = out.finish();
            let expected = if closed {
                format!("{line}=IFCPOLYLINE(({p3},{p1},{p2},{p3}));")
            } else {
                format!("{line}=IFCPOLYLINE(({p3},{p1},{p2}));")
            };
            assert_eq!(p21.matches("=IFCPOLYLINE(").count(), 1);
            assert_eq!(p21.matches("=IFCCARTESIANPOINT(").count(), 3);
            assert!(p21.contains(&expected), "{p21}");
            assert!(p21.contains(&format!("{p1}=IFCCARTESIANPOINT((-30.5,20.0));")));
            assert!(p21.contains(&format!("{p2}=IFCCARTESIANPOINT((-40.0,20.0));")));
            assert!(p21.contains(&format!("{p3}=IFCCARTESIANPOINT((130.0,200.5));")));
        }
    }

    #[test]
    fn footprint_rejects_mixed_dimensions_nonnumeric_coordinates_and_wrong_classes() {
        const OWNER: &str = "objects[1].footprint_polyline";
        for (index, field, value, key, diagnostic) in [
            (
                2,
                "Coordinates",
                json!([-40, 20, 1]),
                "line",
                ".Points[2].Coordinates: expected exactly two",
            ),
            (
                3,
                "Coordinates",
                json!([130, "NaN"]),
                "line",
                ".Points[0].Coordinates: expected exactly two",
            ),
            (
                0,
                "Coordinates",
                json!([-30.5, 20]),
                "p1",
                "expected authored IfcPolyline",
            ),
            (
                1,
                "Points",
                json!([{"ref":"line"},{"ref":"p1"}]),
                "line",
                "expected authored IfcCartesianPoint",
            ),
            (
                1,
                "Points",
                json!([{"ref":"p1","other":"key"},{"ref":"p3"}]),
                "line",
                ".Points[0]: expected exactly",
            ),
        ] {
            let mut authored = authored_plan_polyline();
            authored[index].fields.insert(field.to_owned(), value);
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve the raw curve and points");
            let error = graph
                .footprint_polyline(key, OWNER, IfcLength::Metre)
                .err()
                .expect("reject malformed raw geometry used as the FootPrint")
                .to_string();
            assert!(error.contains(OWNER), "{error}");
            assert!(error.contains(diagnostic), "{error}");
        }
    }

    #[test]
    fn footprint_does_not_change_raw_3d_polylines_or_the_reference_path() {
        let authored = authored_polyline();
        let mut out = Writer::new();
        let mut ids = Ids::new();
        let native_ids = BTreeMap::new();
        let native_classes = BTreeMap::new();
        let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
            .expect("reserve the authored three-dimensional graph");
        let error = graph
            .footprint_polyline("line", "objects[1].footprint_polyline", IfcLength::Metre)
            .err()
            .expect("do not project a 3D curve into a 2D FootPrint");
        assert!(error.to_string().contains(".Points[0].Coordinates"));
        let line = graph
            .reference_polyline("line", "objects[1].reference_polyline")
            .expect("the same source can still resolve as a 3D Reference");
        graph
            .write(&mut out)
            .expect("the existing raw graph can still emit the curve unchanged");
        assert!(out.finish().contains(&format!("{line}=IFCPOLYLINE(")));
    }

    #[test]
    fn reference_polyline_preserves_the_authored_curve_and_ordered_point_ids() {
        let authored = authored_polyline();
        let mut out = Writer::new();
        let mut ids = Ids::new();
        let native_ids = BTreeMap::new();
        let native_classes = BTreeMap::new();
        let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
            .expect("reserve the source curve and points");
        let line = graph
            .reference_polyline("line", "objects[1].reference_polyline")
            .expect("resolve the authored 3D polyline");
        let get_id = |key| {
            graph
                .entity_reference(key, "IfcCartesianPoint", "line.Points")
                .expect("resolve the exact point record")
        };
        let [p1, p2, p3] = [get_id("p1"), get_id("p2"), get_id("p3")];
        let repeated = graph
            .reference_polyline("line", "objects[3].reference_polyline")
            .expect("reuse the same curve");
        assert_eq!(line.to_string(), repeated.to_string());
        graph
            .write(&mut out)
            .expect("emit the referenced rows once");
        let p21 = out.finish();
        assert_eq!(p21.matches("=IFCPOLYLINE(").count(), 1);
        assert_eq!(p21.matches("=IFCCARTESIANPOINT(").count(), 3);
        assert!(p21.contains(&format!("{line}=IFCPOLYLINE(({p3},{p1},{p2},{p3}));")));
        assert!(p21.contains(&format!("{p1}=IFCCARTESIANPOINT((-30.5,20.0,7.25));")));
        assert!(p21.contains(&format!("{p2}=IFCCARTESIANPOINT((-40.0,20.0,17.5));")));
        assert!(p21.contains(&format!("{p3}=IFCCARTESIANPOINT((130.0,200.5,-12.25));")));
    }

    #[test]
    fn reference_polyline_rejects_bad_items_and_dimensions() {
        const OWNER: &str = "objects[1].reference_polyline";
        for (record, field, value, key, diagnostic) in [
            (
                1,
                "Points",
                json!([{"ref":"p1"}]),
                "p1",
                "expected authored IfcPolyline",
            ),
            (
                1,
                "Points",
                json!([]),
                "missing",
                "unknown authored IFC record reference",
            ),
            (
                1,
                "Points",
                json!([{"ref":"p1"}]),
                "line",
                ".Points: IfcPolyline requires at least two",
            ),
            (
                1,
                "Points",
                json!(null),
                "line",
                ".Points: IfcPolyline requires at least two",
            ),
            (
                1,
                "Points",
                json!([{"ref":"p1"},{"ref":"p2","step":3}]),
                "line",
                ".Points[1]: expected exactly",
            ),
            (
                1,
                "Points",
                json!([{"ref":"p1"},null]),
                "line",
                ".Points[1]: expected exactly",
            ),
            (
                1,
                "Points",
                json!([{"ref":"p1"},{"ref":"missing"}]),
                "line",
                ".Points[1]: unknown authored IFC record reference",
            ),
            (
                1,
                "Points",
                json!([{"ref":"p1"},{"ref":"line"}]),
                "line",
                "expected authored IfcCartesianPoint",
            ),
            (
                3,
                "Coordinates",
                json!([1, 2]),
                "line",
                ".Points[0].Coordinates: expected exactly three",
            ),
            (
                2,
                "Coordinates",
                json!([1, 2, 3, 4]),
                "line",
                ".Points[2].Coordinates: expected exactly three",
            ),
            (
                2,
                "Coordinates",
                json!([1, 2, "NaN"]),
                "line",
                ".Points[2].Coordinates: expected exactly three",
            ),
        ] {
            let mut authored = authored_polyline();
            authored[record].fields.insert(field.to_owned(), value);
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve raw rows before attachment-specific validation");
            let error = graph
                .reference_polyline(key, OWNER)
                .err()
                .expect("reject malformed raw geometry used as the attached 3D polyline")
                .to_string();
            assert!(error.contains(OWNER), "{error}");
            assert!(error.contains(diagnostic), "{error}");
        }
    }

    #[test]
    fn reference_polyline_does_not_change_the_unattached_2d_raw_graph() {
        let mut authored = authored_polyline();
        for index in [0, 2, 3] {
            authored[index]
                .fields
                .insert("Coordinates".to_owned(), json!([index, index + 10]));
        }
        let mut out = Writer::new();
        let mut ids = Ids::new();
        let native_ids = BTreeMap::new();
        let native_classes = BTreeMap::new();
        let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
            .expect("reserve the authored two-dimensional graph");
        let error = graph
            .reference_polyline("line", "objects[1].reference_polyline")
            .err()
            .expect("a 2D curve cannot be used in the attachment's Curve3D slot");
        assert!(error.to_string().contains(".Points[0].Coordinates"));
        graph
            .write(&mut out)
            .expect("the same valid 2D raw curve can still be emitted independently");
        let p21 = out.finish();
        assert_eq!(p21.matches("=IFCPOLYLINE(").count(), 1);
        assert!(p21.contains("=IFCCARTESIANPOINT((3.0,13.0));"));
    }

    fn authored_box_and_corner() -> Vec<AuthoredRecord> {
        serde_json::from_str(
            r#"[
                {"key":"box","entity":"IfcBoundingBox","fields":{
                    "Corner":{"ref":"corner"},"XDim":1000.125,"YDim":250,"ZDim":3.5
                }},
                {"key":"corner","entity":"IfcCartesianPoint","fields":{
                    "Coordinates":[-250.5,124.5,30.125]
                }}
            ]"#,
        )
        .expect("decode one box and a forward corner alias")
    }

    #[test]
    fn authored_box_resolves_to_one_id_and_keeps_supplied_geometry() {
        let authored = authored_box_and_corner();
        let mut out = Writer::new();
        let mut ids = Ids::new();
        let native_ids = BTreeMap::new();
        let native_classes = BTreeMap::new();
        let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
            .expect("reserve the existing authored box and corner");
        let bounds = graph
            .bounding_box("box", "objects[0].bounding_box")
            .expect("resolve the authored box");
        let repeated = graph
            .bounding_box("box", "objects[1].bounding_box")
            .expect("reuse the same box ID");
        let corner = graph
            .entity_reference("corner", "IfcCartesianPoint", "box.Corner")
            .expect("resolve the existing corner");
        assert_eq!(bounds.to_string(), repeated.to_string());
        graph.write(&mut out).expect("emit the authored rows once");
        let p21 = out.finish();
        assert_eq!(p21.matches("=IFCBOUNDINGBOX(").count(), 1);
        assert!(p21.contains(&format!(
            "{bounds}=IFCBOUNDINGBOX({corner},1000.125,250.0,3.5);"
        )));
        assert_eq!(p21.matches("=IFCCARTESIANPOINT(").count(), 1);
        assert!(p21.contains(&format!(
            "{corner}=IFCCARTESIANPOINT((-250.5,124.5,30.125));"
        )));
    }

    #[test]
    fn bounding_box_rejects_non_box_targets_and_raw_step_ids() {
        let authored = authored_box_and_corner();
        let mut out = Writer::new();
        let mut ids = Ids::new();
        let native_ids = BTreeMap::from([("native-project", out.reserve())]);
        let native_classes = BTreeMap::from([("native-project", "IfcProject")]);
        let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
            .expect("reserve the authored records");
        for (key, diagnostic) in [
            ("corner", "IfcCartesianPoint"),
            ("native-project", "IfcProject"),
            ("no-box", "unknown authored IFC record reference"),
            ("#2", "unknown authored IFC record reference"),
        ] {
            let error = graph
                .bounding_box(key, "objects[1].bounding_box")
                .err()
                .expect("fail without replacing the input with a synthetic resource")
                .to_string();
            assert!(error.contains("objects[1].bounding_box"), "{error}");
            assert!(error.contains("IfcBoundingBox"), "{error}");
            assert!(error.contains(diagnostic), "{error}");
        }
    }

    #[test]
    fn bounding_box_rejects_invalid_corner_and_measurements() {
        for (record, field, value, diagnostic) in [
            (0, "Corner", json!(null), ".Corner: expected exactly"),
            (0, "Corner", json!({"ref":"missing"}), ".Corner: unknown"),
            (
                0,
                "Corner",
                json!({"ref":"corner","step":2}),
                ".Corner: expected exactly",
            ),
            (
                0,
                "Corner",
                json!({"ref":"box"}),
                "expected authored IfcCartesianPoint",
            ),
            (
                1,
                "Coordinates",
                json!([0, 0]),
                ".Corner.Coordinates: expected exactly three",
            ),
            (
                1,
                "Coordinates",
                json!([0, 1, "NaN"]),
                ".Corner.Coordinates: expected exactly three",
            ),
            (0, "XDim", json!(0), ".XDim: IfcPositiveLengthMeasure"),
            (0, "YDim", json!(-1), ".YDim: IfcPositiveLengthMeasure"),
            (
                0,
                "ZDim",
                json!("Infinity"),
                ".ZDim: IfcPositiveLengthMeasure",
            ),
        ] {
            let mut authored = authored_box_and_corner();
            authored[record].fields.insert(field.to_owned(), value);
            let mut out = Writer::new();
            let mut ids = Ids::new();
            let native_ids = BTreeMap::new();
            let native_classes = BTreeMap::new();
            let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
                .expect("reserve raw rows before attachment-specific validation");
            let error = graph
                .bounding_box("box", "objects[1].bounding_box")
                .err()
                .expect("reject malformed raw geometry used as the attached box")
                .to_string();
            assert!(error.contains("objects[1].bounding_box"), "{error}");
            assert!(error.contains(diagnostic), "{error}");
        }
    }

    #[test]
    fn prepared_profile_reference_checks_the_exact_ifc_subtype() {
        let authored: Vec<AuthoredRecord> = serde_json::from_str(
            r#"[
               {"key":"rectangle","entity":"IfcRectangleProfileDef",
                "fields":{"ProfileType":"AREA","XDim":0.4,"YDim":0.2}},
               {"key":"circle","entity":"IfcCircleProfileDef",
                "fields":{"ProfileType":"AREA","Radius":0.05}},
               {"key":"combined","entity":"IfcCompositeProfileDef",
                "fields":{"ProfileType":"AREA","Profiles":[{"ref":"rectangle"},{"ref":"circle"}]}}
            ]"#,
        )
        .expect("decode exact profile records");
        let mut out = Writer::new();
        let mut ids = Ids::new();
        let native_ids = BTreeMap::new();
        let native_classes = BTreeMap::new();
        let graph = prepare(&mut out, &mut ids, &authored, &native_ids, &native_classes)
            .expect("reserve the authored profiles");
        let rectangle = graph
            .entity_reference("rectangle", "IfcProfileDef", "profiles[0].profile")
            .expect("accept the rectangle as a profile definition");
        let composite = graph
            .entity_reference(
                "combined",
                "IfcCompositeProfileDef",
                "set.composite_profile",
            )
            .expect("accept the explicitly authored composite");
        assert_ne!(rectangle.to_string(), composite.to_string());
        let wrong = graph
            .entity_reference(
                "rectangle",
                "IfcCompositeProfileDef",
                "set.composite_profile",
            )
            .err()
            .expect("reject a plain rectangle for the composite slot");
        assert!(wrong
            .to_string()
            .contains("expected IfcCompositeProfileDef"));
        let missing = graph
            .entity_reference("not-an-alias", "IfcProfileDef", "profiles[1].profile")
            .err()
            .expect("reject an unknown explicit record key");
        assert!(missing.to_string().contains("profiles[1].profile"));
        graph
            .write(&mut out)
            .expect("encode the same reserved profiles");
        let p21 = out.finish();
        assert_eq!(p21.matches("IFCRECTANGLEPROFILEDEF(").count(), 1);
        assert_eq!(p21.matches("IFCCOMPOSITEPROFILEDEF(").count(), 1);
    }

    #[test]
    fn prepared_aliases_share_ids_and_use_the_published_object_select() {
        let records: Vec<AuthoredRecord> = serde_json::from_str(
            r#"[
                {"key":"property","entity":"IfcPropertyReferenceValue","fields":{
                    "Name":"Source record","PropertyReference":{"ref":"manual"}
                }},
                {"key":"manual","entity":"IfcDocumentReference","fields":{
                    "Location":"not-present/manual.pdf","Name":"Model manual"
                }},
                {"key":"origin","entity":"IfcCartesianPoint","fields":{"Coordinates":[0,0]}}
            ]"#,
        )
        .expect("decode concrete records and a forward alias");
        let mut out = Writer::new();
        let mut ids = Ids::new();
        let native_id = out.reserve();
        let native_ids = BTreeMap::from([("native-slab", native_id)]);
        let native_classes = BTreeMap::from([("native-slab", "IfcSlab")]);
        let prepared = prepare(&mut out, &mut ids, &records, &native_ids, &native_classes)
            .expect("prepare author resource aliases");
        let manual = prepared
            .object_reference("manual", "sets[0].reference")
            .expect("IfcDocumentReference is an IfcExternalReference subtype");
        let same = prepared
            .object_reference("manual", "sets[1].reference")
            .expect("resolve the same authored resource again");
        assert_eq!(manual.to_string(), same.to_string());
        for (alias, diagnostic) in [
            (
                "origin",
                "IfcCartesianPoint is not in IfcObjectReferenceSelect",
            ),
            ("native-slab", "IfcSlab is not in IfcObjectReferenceSelect"),
            ("Model manual", "unresolved IFC record reference"),
            ("not-present/manual.pdf", "unresolved IFC record reference"),
        ] {
            let failure = prepared
                .object_reference(alias, "sets[2].reference")
                .err()
                .expect("reject classes outside the select or unregistered aliases");
            let message = failure.to_string();
            assert!(message.contains("sets[2].reference"), "{message}");
            assert!(message.contains(diagnostic), "{message}");
        }
        prepared
            .write(&mut out)
            .expect("emit the planned graph once");
        let text = out.finish();
        assert_eq!(text.matches("=IFCDOCUMENTREFERENCE(").count(), 1);
        assert!(text.contains(&format!(
            "{manual}=IFCDOCUMENTREFERENCE('not-present/manual.pdf',"
        )));
        assert!(text.contains(&format!(
            "=IFCPROPERTYREFERENCEVALUE('Source record',$,$,{manual});"
        )));
    }

    #[test]
    fn invalid_graph_attributes_do_not_emit_any_prepared_entity() {
        let records: Vec<AuthoredRecord> = serde_json::from_str(
            r#"[
                {"key":"manual","entity":"IfcDocumentReference","fields":{
                    "Location":"manual.pdf","Name":"Manual"
                }},
                {"entity":"IfcCartesianPoint","fields":{}}
            ]"#,
        )
        .expect("decode structurally valid authoring");
        let mut out = Writer::new();
        let mut ids = Ids::new();
        let native_ids = BTreeMap::new();
        let native_classes = BTreeMap::new();
        let prepared = prepare(&mut out, &mut ids, &records, &native_ids, &native_classes)
            .expect("reserve slots before validating field values");
        prepared
            .object_reference("manual", "sets[0].reference")
            .expect("reservation is already visible to native references");
        let error = prepared
            .write(&mut out)
            .expect_err("missing a required field in the second record");
        assert!(error.to_string().contains(".fields.Coordinates"), "{error}");
        let text = out.finish();
        assert!(!text.contains("=IFCDOCUMENTREFERENCE("));
        assert!(!text.contains("=IFCCARTESIANPOINT("));
    }

    #[test]
    fn rejects_duplicate_fields_and_nested_reference_selectors() {
        for input in [
            r#"{"entity":"IfcGroup","fields":{"Name":"first","Name":"replacement"}}"#,
            r#"{"entity":"IfcRelAssignsToGroup","fields":{"RelatingGroup":{"ref":"one","ref":"two"}}}"#,
            r#"{"entity":"IfcPropertySingleValue","fields":{"NominalValue":{"as":"IfcLabel","value":"one","value":"two"}}}"#,
        ] {
            let error = serde_json::from_str::<AuthoredRecord>(input).unwrap_err();
            assert!(error.to_string().contains("duplicate key"), "{error}");
        }
    }

    #[test]
    fn retains_signed_and_unsigned_integer_fields() {
        let record: AuthoredRecord = serde_json::from_str(
            r#"{"entity":"Example","key":null,"fields":{"High":18446744073709551615,"Low":-9223372036854775808,"Missing":null}}"#,
        )
        .unwrap();
        assert_eq!(record.key, None);
        assert_eq!(record.fields["High"].as_u64(), Some(u64::MAX));
        assert_eq!(record.fields["Low"].as_i64(), Some(i64::MIN));
        assert!(record.fields["Missing"].is_null());
    }
}
