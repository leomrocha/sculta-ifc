//! Strict typed values for the published IFC4X3_ADD2 Part 21 field catalog.
//!
//! This layer serializes the declared wire types. It does not evaluate arbitrary
//! EXPRESS WHERE, UNIQUE, DERIVE, or global RULE expressions.

use crate::spf::{Id, Quoted};
use crate::ExportError;
use serde::de::{Error as _, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::{Number, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

const MAX_PART21_STRING_OCTETS: usize = 32_769;
const CATALOG: &str = include_str!("../schema/ifc4x3-add2-wire.json");
const EXPRESS_SHA256: &str = "f67c8762b13a099c28082061e6f16b9ef1284ceec34069792afc702725675860";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Schema {
    schema: String,
    source_sha256: String,
    #[serde(deserialize_with = "unique_map")]
    entities: BTreeMap<String, Entity>,
    #[serde(deserialize_with = "unique_map")]
    types: BTreeMap<String, TypeDefinition>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Entity {
    #[serde(deserialize_with = "present_option")]
    supertype: Option<String>,
    #[serde(rename = "abstract")]
    pub(crate) is_abstract: bool,
    pub(crate) fields: Vec<Field>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Field {
    pub(crate) name: String,
    pub(crate) optional: bool,
    pub(crate) derived: bool,
    #[serde(rename = "type")]
    expr: Expr,
}

#[derive(Deserialize, PartialEq)]
#[serde(untagged)]
enum Expr {
    Named(Named),
    Scalar(Primitive),
    Aggregate(Aggregated),
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Named {
    named: String,
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Primitive {
    scalar: Scalar,
    width: Option<usize>,
    #[serde(default)]
    fixed: bool,
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Aggregated {
    aggregate: Aggregate,
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Aggregate {
    kind: AggregateKind,
    lower: i64,
    #[serde(deserialize_with = "present_option")]
    upper: Option<i64>,
    unique: bool,
    element_optional: bool,
    element: Box<Expr>,
}

#[derive(Clone, Copy, PartialEq, Deserialize, Debug)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum AggregateKind {
    List,
    Set,
    Array,
    Bag,
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum Scalar {
    Binary,
    Boolean,
    Integer,
    Logical,
    Number,
    Real,
    String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum TypeDefinition {
    Alias(Alias),
    Enum(Enumerated),
    Select(Selected),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Alias {
    alias: Expr,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Enumerated {
    #[serde(rename = "enum")]
    choices: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selected {
    select: Vec<String>,
}

impl Schema {
    pub(crate) fn load() -> Result<&'static Self, ExportError> {
        static WIRE: OnceLock<Result<Schema, String>> = OnceLock::new();
        WIRE.get_or_init(|| Self::decode(CATALOG))
            .as_ref()
            .map_err(|message| invalid("IFC4X3_ADD2 wire catalog", message))
    }

    fn decode(source: &str) -> Result<Self, String> {
        let schema: Self = serde_json::from_str(source).map_err(|error| error.to_string())?;
        schema.validate()?;
        Ok(schema)
    }

    pub(crate) fn entity(&self, name: &str) -> Option<&Entity> {
        self.entities.get(name)
    }

    pub(crate) fn is_subtype(&self, actual: &str, expected: &str) -> bool {
        let mut current = self.entities.get_key_value(actual);
        while let Some((name, entity)) = current {
            if name == expected {
                return true;
            }
            current = entity
                .supertype
                .as_deref()
                .and_then(|parent| self.entities.get_key_value(parent));
        }
        false
    }

    pub(crate) fn encode<'r>(
        &self,
        field: &Field,
        value: &Value,
        path: &str,
        resolve: impl Fn(&str) -> Option<(Id, &'r str)>,
    ) -> Result<String, ExportError> {
        if field.derived {
            return Err(invalid(path, "derived IFC field must be omitted"));
        }
        if value.is_null() {
            if field.optional {
                return Ok("$".into());
            }
            return Err(invalid(path, "required IFC field cannot be null"));
        }
        self.encode_expr(&field.expr, value, path, &resolve)
            .map(|encoded| encoded.text)
    }

    fn validate(&self) -> Result<(), String> {
        if self.schema != crate::SCHEMA || self.source_sha256 != EXPRESS_SHA256 {
            return Err(
                "schema identifier or published EXPRESS digest differs from the pin".into(),
            );
        }
        if self.entities.is_empty() || self.types.is_empty() {
            return Err("entity or type catalog is empty".into());
        }
        let mut names = BTreeSet::new();
        for name in self.entities.keys().chain(self.types.keys()) {
            if !identifier(name) || !names.insert(name.to_ascii_uppercase()) {
                return Err(format!("invalid or repeated declaration name {name:?}"));
            }
        }
        for (name, entity) in &self.entities {
            let mut fields = BTreeSet::new();
            for field in &entity.fields {
                if !identifier(&field.name) || !fields.insert(field.name.to_ascii_uppercase()) {
                    return Err(format!(
                        "{name}: invalid or repeated field {:?}",
                        field.name
                    ));
                }
                self.validate_expr(&field.expr)
                    .map_err(|err| format!("{name}.{}: {err}", field.name))?;
            }
            let mut seen = BTreeSet::from([name.as_str()]);
            let mut current = entity;
            while let Some(parent) = current.supertype.as_deref() {
                if !seen.insert(parent) {
                    return Err(format!("{name}: supertype cycle at {parent}"));
                }
                let supertype = self
                    .entities
                    .get(parent)
                    .ok_or_else(|| format!("{name}: undeclared supertype {parent}"))?;
                if current.fields.len() < supertype.fields.len()
                    || !current.fields.iter().zip(&supertype.fields).all(|(a, b)| {
                        a.name == b.name
                            && a.expr == b.expr
                            && a.optional == b.optional
                            && (!b.derived || a.derived)
                    })
                {
                    return Err(format!(
                        "{name}: invalid inherited Part 21 slots from {parent}"
                    ));
                }
                current = supertype;
            }
        }
        let mut complete = BTreeSet::new();
        for (name, ty) in &self.types {
            match ty {
                TypeDefinition::Alias(alias) => self
                    .validate_expr(&alias.alias)
                    .map_err(|err| format!("{name}: {err}"))?,
                TypeDefinition::Enum(item) => {
                    let mut seen = BTreeSet::new();
                    if item.choices.is_empty()
                        || !item.choices.iter().all(|choice| {
                            identifier(choice)
                                && !choice.bytes().any(|b| b.is_ascii_lowercase())
                                && seen.insert(choice)
                        })
                    {
                        return Err(format!("{name}: invalid or repeated enum choice"));
                    }
                }
                TypeDefinition::Select(item) => {
                    let mut seen = BTreeSet::new();
                    if item.select.is_empty() {
                        return Err(format!("{name}: SELECT has no members"));
                    }
                    for entry in &item.select {
                        if !self.declared(entry) || !seen.insert(entry) {
                            return Err(format!(
                                "{name}: unknown or repeated SELECT member {entry}"
                            ));
                        }
                    }
                }
            }
            self.validate_type_graph(name, &mut BTreeSet::new(), &mut complete)?;
        }
        Ok(())
    }

    fn declared(&self, name: &str) -> bool {
        self.entities.contains_key(name) || self.types.contains_key(name)
    }

    fn validate_expr(&self, expr: &Expr) -> Result<(), String> {
        match expr {
            Expr::Named(value) => {
                if !self.declared(&value.named) {
                    return Err(format!("undeclared type {}", value.named));
                }
            }
            Expr::Scalar(value) => {
                if value.width == Some(0)
                    || (value.fixed && value.width.is_none())
                    || (value.width.is_some()
                        && !matches!(value.scalar, Scalar::String | Scalar::Binary))
                {
                    return Err("unsupported scalar width or FIXED declaration".into());
                }
            }
            Expr::Aggregate(value) => {
                let a = &value.aggregate;
                match a.kind {
                    AggregateKind::Array if a.exact_array_size().is_none() => {
                        return Err("ARRAY requires finite valid index bounds".into());
                    }
                    AggregateKind::Array => {}
                    _ if a.lower < 0 || a.upper.is_some_and(|upper| upper < a.lower) => {
                        return Err("aggregate cardinality bounds are invalid".into());
                    }
                    _ => {}
                }
                if (a.element_optional && a.kind != AggregateKind::Array)
                    || (a.kind == AggregateKind::Set && !a.unique)
                    || (a.kind == AggregateKind::Bag && a.unique)
                {
                    return Err("aggregate OPTIONAL or UNIQUE modifier is invalid".into());
                }
                self.validate_expr(&a.element)?;
            }
        }
        Ok(())
    }

    // Entity links do not recurse here: runtime record graphs may reference one
    // another. Only definitions of values and subtypes must be acyclic.
    fn validate_type_graph<'s>(
        &'s self,
        name: &'s str,
        active: &mut BTreeSet<&'s str>,
        complete: &mut BTreeSet<&'s str>,
    ) -> Result<(), String> {
        if complete.contains(name) || self.entities.contains_key(name) {
            return Ok(());
        }
        if !active.insert(name) {
            return Err(format!("value type declaration cycle at {name}"));
        }
        match self.types.get(name) {
            Some(TypeDefinition::Alias(alias)) => {
                let mut leaf = &alias.alias;
                while let Expr::Aggregate(value) = leaf {
                    leaf = &value.aggregate.element;
                }
                if let Expr::Named(child) = leaf {
                    self.validate_type_graph(&child.named, active, complete)?;
                }
            }
            Some(TypeDefinition::Select(item)) => {
                for child in &item.select {
                    self.validate_type_graph(child, active, complete)?;
                }
            }
            Some(TypeDefinition::Enum(_)) => {}
            None => return Err(format!("undeclared value type {name}")),
        }
        active.remove(name);
        complete.insert(name);
        Ok(())
    }

    fn encode_expr<'r>(
        &self,
        expr: &Expr,
        value: &Value,
        path: &str,
        resolve: &impl Fn(&str) -> Option<(Id, &'r str)>,
    ) -> Result<Encoded, ExportError> {
        match expr {
            Expr::Named(item) => self.encode_named(&item.named, value, path, resolve),
            Expr::Scalar(item) => item.encode(value, path),
            Expr::Aggregate(item) => self.encode_aggregate(&item.aggregate, value, path, resolve),
        }
    }

    fn encode_named<'r>(
        &self,
        name: &str,
        value: &Value,
        path: &str,
        resolve: &impl Fn(&str) -> Option<(Id, &'r str)>,
    ) -> Result<Encoded, ExportError> {
        if self.entities.contains_key(name) {
            let (id, actual) =
                self.resolve_reference(reference_key(value, path)?, path, resolve)?;
            if !self.is_subtype(actual, name) {
                return Err(invalid(
                    path,
                    format!("expected {name}, reference is {actual}"),
                ));
            }
            return Ok(Encoded::atom(id.to_string()));
        }
        match self.types.get(name) {
            Some(TypeDefinition::Alias(alias)) => {
                if name == "IfcGloballyUniqueId" && !value.as_str().is_some_and(valid_global_id) {
                    return Err(invalid(
                        path,
                        "expected a canonical 22-character IFC GlobalId",
                    ));
                }
                self.encode_expr(&alias.alias, value, path, resolve)
            }
            Some(TypeDefinition::Enum(enumerated)) => {
                let token = value.as_str().ok_or_else(|| {
                    invalid(path, format!("expected an exact {name} enum string"))
                })?;
                if !enumerated.choices.iter().any(|choice| choice == token) {
                    return Err(invalid(
                        path,
                        format!("{token:?} is not a {name} enum choice"),
                    ));
                }
                Ok(Encoded::atom(format!(".{token}.")))
            }
            Some(TypeDefinition::Select(_)) => self.encode_select(name, value, path, resolve),
            None => Err(invalid(path, format!("undeclared IFC type {name:?}"))),
        }
    }

    fn encode_select<'r>(
        &self,
        name: &str,
        value: &Value,
        path: &str,
        resolve: &impl Fn(&str) -> Option<(Id, &'r str)>,
    ) -> Result<Encoded, ExportError> {
        if let Some(fields) = value.as_object() {
            if fields.contains_key("ref") {
                let id = self.select_reference(name, reference_key(value, path)?, path, resolve)?;
                return Ok(Encoded::atom(id.to_string()));
            }
            if let (2, Some(selected), Some(nested)) = (
                fields.len(),
                fields.get("as").and_then(Value::as_str),
                fields.get("value"),
            ) {
                if !self.select_contains(name, selected, false) {
                    return Err(invalid(
                        path,
                        format!("{selected:?} is not a concrete value type in {name}"),
                    ));
                }
                let encoded =
                    self.encode_named(selected, nested, &format!("{path}.value"), resolve)?;
                return Ok(Encoded {
                    text: format!("{}({})", selected.to_ascii_uppercase(), encoded.text),
                    key: Key::Typed(selected.to_owned(), Box::new(encoded.key)),
                });
            }
        }
        Err(invalid(
            path,
            format!("expected {name} as {{\"ref\":\"id\"}} or {{\"as\":\"IfcType\",\"value\":…}}"),
        ))
    }

    fn select_contains(&self, select: &str, target: &str, entity_reference: bool) -> bool {
        let mut pending = vec![select];
        let mut seen = BTreeSet::new();
        while let Some(name) = pending.pop() {
            if !seen.insert(name) {
                continue;
            }
            match self.types.get(name) {
                Some(TypeDefinition::Select(members)) => {
                    pending.extend(members.select.iter().map(String::as_str));
                }
                Some(_) if !entity_reference && name == target => return true,
                None if entity_reference && self.is_subtype(target, name) => return true,
                _ => {}
            }
        }
        false
    }

    pub(crate) fn select_reference<'r>(
        &self,
        select: &str,
        key: &str,
        path: &str,
        resolve: &impl Fn(&str) -> Option<(Id, &'r str)>,
    ) -> Result<Id, ExportError> {
        let (id, actual) = self.resolve_reference(key, path, resolve)?;
        if !self.select_contains(select, actual, true) {
            return Err(invalid(
                path,
                format!("reference class {actual} is not in {select}"),
            ));
        }
        Ok(id)
    }

    fn resolve_reference<'r>(
        &self,
        key: &str,
        path: &str,
        resolve: &impl Fn(&str) -> Option<(Id, &'r str)>,
    ) -> Result<(Id, &'r str), ExportError> {
        let (id, actual) = resolve(key)
            .ok_or_else(|| invalid(path, format!("unresolved IFC record reference {key:?}")))?;
        if !self.entity(actual).is_some_and(|entry| !entry.is_abstract) {
            return Err(invalid(
                path,
                format!("reference has undeclared or abstract class {actual:?}"),
            ));
        }
        Ok((id, actual))
    }

    fn encode_aggregate<'r>(
        &self,
        aggregate: &Aggregate,
        value: &Value,
        path: &str,
        resolve: &impl Fn(&str) -> Option<(Id, &'r str)>,
    ) -> Result<Encoded, ExportError> {
        let values = value.as_array().ok_or_else(|| {
            invalid(
                path,
                format!("expected JSON array for {:?}", aggregate.kind),
            )
        })?;
        aggregate.check_len(values.len(), path)?;
        let mut parts = Vec::with_capacity(values.len());
        for (index, item) in values.iter().enumerate() {
            let child = format!("{path}[{index}]");
            let item = if item.is_null() {
                if !aggregate.element_optional {
                    return Err(invalid(&child, "aggregate item cannot be null"));
                }
                Encoded {
                    text: "$".into(),
                    key: Key::Absent,
                }
            } else {
                self.encode_expr(&aggregate.element, item, &child, resolve)?
            };
            parts.push(item);
        }
        if aggregate.unique {
            let mut seen = BTreeMap::new();
            for (index, part) in parts.iter().enumerate() {
                // An absent ARRAY slot is not a value and cannot be a duplicate.
                if part.key != Key::Absent {
                    if let Some(previous) = seen.insert(&part.key, index) {
                        return Err(invalid(
                            &format!("{path}[{index}]"),
                            format!(
                                "duplicate {:?} item (first at index {previous})",
                                aggregate.kind
                            ),
                        ));
                    }
                }
            }
        }
        let mut text = String::from("(");
        let mut keys = Vec::with_capacity(parts.len());
        for (index, part) in parts.into_iter().enumerate() {
            if index > 0 {
                text.push(',');
            }
            text.push_str(&part.text);
            keys.push(part.key);
        }
        text.push(')');
        // Preserve the supplied wire order. Equality of nested SET/BAG values
        // is order-independent; sorting only their keys detects duplicates.
        if matches!(aggregate.kind, AggregateKind::Set | AggregateKind::Bag) {
            keys.sort_unstable();
        }
        Ok(Encoded {
            text,
            key: Key::Aggregate(keys),
        })
    }
}

impl Aggregate {
    fn exact_array_size(&self) -> Option<usize> {
        let upper = self.upper?;
        let size = upper.checked_sub(self.lower)?.checked_add(1)?;
        usize::try_from(size).ok().filter(|&size| size > 0)
    }

    fn check_len(&self, len: usize, path: &str) -> Result<(), ExportError> {
        match self.kind {
            AggregateKind::Array => {
                let size = self
                    .exact_array_size()
                    .ok_or_else(|| invalid(path, "invalid ARRAY index bounds"))?;
                if len != size {
                    return Err(invalid(
                        path,
                        format!("ARRAY requires {size} items, got {len}"),
                    ));
                }
            }
            _ => {
                let len =
                    i64::try_from(len).map_err(|_| invalid(path, "aggregate is too large"))?;
                if len < self.lower || self.upper.is_some_and(|upper| len > upper) {
                    let upper = self
                        .upper
                        .map_or_else(|| "?".into(), |value| value.to_string());
                    return Err(invalid(
                        path,
                        format!(
                            "{:?} requires {}:{upper} items, got {len}",
                            self.kind, self.lower
                        ),
                    ));
                }
            }
        }
        Ok(())
    }
}

impl Primitive {
    fn encode(&self, value: &Value, path: &str) -> Result<Encoded, ExportError> {
        match self.scalar {
            Scalar::Binary => {
                let bits = value
                    .as_str()
                    .ok_or_else(|| invalid(path, "expected a BINARY bit string"))?;
                if !bits.bytes().all(|bit| matches!(bit, b'0' | b'1')) {
                    return Err(invalid(path, "BINARY bit string accepts only 0 and 1"));
                }
                self.check_width(bits.len(), path)?;
                Ok(Encoded::atom(binary_token(bits)))
            }
            Scalar::Boolean => value
                .as_bool()
                .map(logic_value)
                .ok_or_else(|| invalid(path, "expected JSON boolean")),
            Scalar::Logical => match (value.as_bool(), value.as_str()) {
                (Some(yes), _) => Ok(logic_value(yes)),
                (_, Some("TRUE")) => Ok(logic_value(true)),
                (_, Some("FALSE")) => Ok(logic_value(false)),
                (_, Some("UNKNOWN")) => Ok(Encoded::atom(".U.".into())),
                _ => Err(invalid(
                    path,
                    "expected LOGICAL as boolean or TRUE, FALSE, or UNKNOWN",
                )),
            },
            Scalar::Integer => {
                let number = value
                    .as_number()
                    .filter(|number| is_integer(number))
                    .ok_or_else(|| {
                        invalid(
                            path,
                            "expected an integer in the supported JSON integer range",
                        )
                    })?;
                Ok(encode_number(number, false))
            }
            Scalar::Real | Scalar::Number => {
                let number = value
                    .as_number()
                    .filter(|number| number.as_f64().is_some_and(f64::is_finite))
                    .ok_or_else(|| invalid(path, "expected a finite number"))?;
                Ok(encode_number(number, self.scalar == Scalar::Real))
            }
            Scalar::String => {
                let text = value
                    .as_str()
                    .ok_or_else(|| invalid(path, "expected a string"))?;
                self.check_width(text.chars().count(), path)?;
                let encoded = Quoted(text).to_string();
                // ISO 10303-21 §6.4.3.5 counts the quoted wire representation.
                if encoded.len() > MAX_PART21_STRING_OCTETS {
                    return Err(invalid(path, format!(
                        "Part 21 string exceeds {MAX_PART21_STRING_OCTETS} encoded octets including quotes; got {}", encoded.len()
                    )));
                }
                Ok(Encoded::atom(encoded))
            }
        }
    }

    fn check_width(&self, width: usize, path: &str) -> Result<(), ExportError> {
        if let Some(limit) = self.width {
            if width > limit || (self.fixed && width != limit) {
                let spec = if self.fixed { "exactly" } else { "at most" };
                let unit = if self.scalar == Scalar::Binary {
                    "bits"
                } else {
                    "characters"
                };
                return Err(invalid(
                    path,
                    format!("expected {spec} {limit} {unit}, got {width}"),
                ));
            }
        }
        Ok(())
    }
}

struct Encoded {
    text: String,
    key: Key,
}

impl Encoded {
    fn atom(text: String) -> Self {
        Self {
            key: Key::Atom(text.clone()),
            text,
        }
    }
}

#[derive(Eq, Ord, PartialEq, PartialOrd)]
enum Key {
    Absent,
    Atom(String),
    Numeric(String),
    Typed(String, Box<Key>),
    Aggregate(Vec<Key>),
}

fn logic_value(yes: bool) -> Encoded {
    Encoded::atom(if yes { ".T." } else { ".F." }.into())
}

fn is_integer(number: &Number) -> bool {
    number.is_i64() || number.is_u64()
}

fn encode_number(number: &Number, force_real: bool) -> Encoded {
    let source = number.to_string();
    let key = Key::Numeric(numeric_identity(&source));
    let text = if !force_real && is_integer(number) {
        source
    } else {
        real_token(&source)
    };
    Encoded { text, key }
}

/// Render a validated decimal token as an exact STEP REAL.
pub(crate) fn real_token(source: &str) -> String {
    let (mantissa, exponent) = source.split_once(['e', 'E']).unwrap_or((source, ""));
    let mut result = String::with_capacity(source.len() + 2);
    result.push_str(mantissa);
    if !mantissa.contains('.') {
        result.push_str(".0");
    }
    if !exponent.is_empty() {
        result.push('E');
        result.push_str(exponent);
    }
    result
}

// Compare exact decimal values retained by serde_json, independently of STEP
// real formatting. Never round integer references or counts through f64.
fn numeric_identity(source: &str) -> String {
    let (signed, exponent) = source.split_once(['e', 'E']).unwrap_or((source, ""));
    let exponent = exponent.parse::<i64>().unwrap_or(0);
    let (sign, mantissa) = signed
        .strip_prefix('-')
        .map_or(("", signed), |part| ("-", part));
    let (before, after) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{before}{after}");
    let significant = digits.trim_start_matches('0');
    if significant.is_empty() {
        return "0".into();
    }
    let trimmed = significant.trim_end_matches('0');
    let places = exponent - after.len() as i64 + (significant.len() - trimmed.len()) as i64;
    format!("{sign}{trimmed}e{places}")
}

/// ISO 10303-21 §6.4.6: one hex digit for the left padding count, then the
/// hexadecimal value. Authored leading zero bits are preserved.
fn binary_token(bits: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let padding = (4 - bits.len() % 4) % 4;
    let mut result = String::with_capacity(bits.len().div_ceil(4) + 3);
    result.push('"');
    result.push(char::from(HEX[padding]));
    let mut nibble = 0;
    let mut filled = padding;
    for bit in bits.bytes() {
        nibble = (nibble << 1) | usize::from(bit == b'1');
        filled += 1;
        if filled == 4 {
            result.push(char::from(HEX[nibble]));
            nibble = 0;
            filled = 0;
        }
    }
    result.push('"');
    result
}

fn reference_key<'a>(value: &'a Value, path: &str) -> Result<&'a str, ExportError> {
    value
        .as_object()
        .filter(|fields| fields.len() == 1)
        .and_then(|fields| fields.get("ref"))
        .and_then(Value::as_str)
        .filter(|key| !key.is_empty())
        .ok_or_else(|| invalid(path, "expected exactly {\"ref\":\"id\"}"))
}

fn identifier(input: &str) -> bool {
    input
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphabetic)
        && input
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn valid_global_id(value: &str) -> bool {
    value.len() == 22
        && matches!(value.as_bytes().first(), Some(b'0'..=b'3'))
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$'))
}

fn invalid(path: &str, message: impl std::fmt::Display) -> ExportError {
    ExportError::Manifest(format!("{path}: {message}"))
}

fn present_option<'de, D, V>(deserializer: D) -> Result<Option<V>, D::Error>
where
    D: Deserializer<'de>,
    V: Deserialize<'de>,
{
    Option::deserialize(deserializer)
}

fn unique_map<'de, D, V>(deserializer: D) -> Result<BTreeMap<String, V>, D::Error>
where
    D: Deserializer<'de>,
    V: Deserialize<'de>,
{
    struct UniqueMap<V>(std::marker::PhantomData<V>);
    impl<'de, V: Deserialize<'de>> Visitor<'de> for UniqueMap<V> {
        type Value = BTreeMap<String, V>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a map of unique IFC declarations")
        }

        fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Self::Value, A::Error> {
            let mut map = BTreeMap::new();
            while let Some((name, value)) = access.next_entry::<String, V>()? {
                match map.entry(name) {
                    std::collections::btree_map::Entry::Vacant(slot) => {
                        slot.insert(value);
                    }
                    std::collections::btree_map::Entry::Occupied(slot) => {
                        return Err(A::Error::custom(format!(
                            "duplicate declaration {:?}",
                            slot.key()
                        )));
                    }
                }
            }
            Ok(map)
        }
    }
    deserializer.deserialize_map(UniqueMap(std::marker::PhantomData))
}

#[cfg(test)]
mod tests {
    use super::{binary_token, numeric_identity, Field, Schema, CATALOG, EXPRESS_SHA256};
    use crate::spf::{Id, Writer};
    use serde_json::{json, Value};

    const PATH: &str = "ifc_records[0].fields.input";

    fn catalog() -> &'static Schema {
        Schema::load().expect("generated IFC4X3_ADD2 Part 21 catalog must be valid")
    }

    fn field(entity: &str, name: &str) -> &'static Field {
        catalog()
            .entity(entity)
            .expect("standard entity must be declared")
            .fields
            .iter()
            .find(|candidate| candidate.name == name)
            .expect("standard explicit field must be declared")
    }

    fn encode<'r>(
        entity: &str,
        name: &str,
        value: Value,
        resolve: impl Fn(&str) -> Option<(Id, &'r str)>,
    ) -> String {
        catalog()
            .encode(field(entity, name), &value, PATH, resolve)
            .expect("value and catalog field must agree")
    }

    fn error<'r>(
        entity: &str,
        name: &str,
        value: Value,
        resolve: impl Fn(&str) -> Option<(Id, &'r str)>,
    ) -> String {
        catalog()
            .encode(field(entity, name), &value, PATH, resolve)
            .expect_err("invalid value must not serialize")
            .to_string()
    }

    fn absent(_: &str) -> Option<(Id, &'static str)> {
        None
    }

    fn parse_field(expr: Value) -> Field {
        serde_json::from_value(
            json!({"name":"Field", "optional":false, "derived":false, "type":expr}),
        )
        .expect("test field expression must parse")
    }

    fn agg(
        kind: &str,
        lower: i64,
        upper: Option<i64>,
        unique: bool,
        optional: bool,
        element: Value,
    ) -> Value {
        json!({"aggregate":{"kind":kind,"lower":lower,"upper":upper,"unique":unique,
                             "element_optional":optional,"element":element}})
    }

    #[test]
    fn complete_catalog_is_pinned_and_preserves_inherited_derived_slots() {
        let schema = catalog();
        assert_eq!(schema.entities.len(), 876);
        assert_eq!(schema.types.len(), 436);
        assert_eq!(schema.source_sha256, EXPRESS_SHA256);
        assert!(
            schema
                .entity("IfcProduct")
                .expect("declared entity")
                .is_abstract
        );
        assert!(schema.is_subtype("IfcWall", "IfcRoot"));
        assert!(!schema.is_subtype("IfcRoot", "IfcWall"));
        assert!(!schema.is_subtype("AnyEntity", "AnyEntity"));
        assert!(field("IfcSIUnit", "Dimensions").derived);
        assert!(error("IfcSIUnit", "Dimensions", Value::Null, absent).contains("must be omitted"));
        assert!(!field("IfcNamedUnit", "Dimensions").derived);
        assert_eq!(encode("IfcWall", "Name", Value::Null, absent), "$");
        assert!(error("IfcWall", "GlobalId", Value::Null, absent).contains("cannot be null"));
    }

    #[test]
    fn strict_catalog_rejects_duplicate_declarations_cycles_and_tampering() {
        fn message(source: &str) -> String {
            Schema::decode(source).err().expect("invalid catalog")
        }
        assert!(message(&CATALOG.replacen(EXPRESS_SHA256, "bad", 1)).contains("digest"));
        let mut graph = serde_json::from_str::<Value>(CATALOG).expect("valid embedded JSON");
        let compact = graph.to_string();
        let duplicate = compact.replacen(
            "\"entities\":{",
            "\"entities\":{\"IfcRoot\":{\"supertype\":null,\"abstract\":true,\"fields\":[]},",
            1,
        );
        assert_ne!(compact, duplicate);
        assert!(message(&duplicate).contains("duplicate declaration"));
        graph["types"]["IfcBinary"] = json!({"select":["IfcSimpleValue"]});
        assert!(message(&graph.to_string()).contains("value type declaration cycle"));
        graph["types"]["IfcBinary"] = json!({"alias":{"scalar":"BINARY"}});
        graph["types"]["IfcBinary"]["other"] = json!("unexpected key");
        assert!(message(&graph.to_string()).contains("TypeDefinition"));
        graph["types"]["IfcBinary"] = json!({"alias":{"scalar":"BINARY"}});
        graph["entities"]["IfcRoot"]["supertype"] = json!("IfcWall");
        // Bad inheritance may be rejected before the full cycle is traversed.
        let failure = message(&graph.to_string());
        assert!(
            failure.contains("cycle") || failure.contains("invalid inherited"),
            "{failure}"
        );
    }

    #[test]
    fn strings_are_quoted_and_count_characters_not_utf8_bytes() {
        let injection = "x');#900=IFCWALL();\\\n😀";
        let value = encode("IfcWall", "Name", json!(injection), absent);
        assert_eq!(value, r"'x'');#900=IFCWALL();\\\X\0A\X4\0001F600\X0\'");
        assert!(
            encode("IfcWall", "Name", json!("é".repeat(255)), absent).starts_with("'\\X2\\00E9")
        );
        assert!(error("IfcWall", "Name", json!("é".repeat(256)), absent)
            .contains("at most 255 characters"));
        assert!(error(
            "IfcWall",
            "Name",
            json!({"as":"IfcLabel","value":"ignored"}),
            absent
        )
        .contains("expected a string"));
        let guid = "0yA_M0000000$000000000";
        assert_eq!(
            encode("IfcWall", "GlobalId", json!(guid), absent),
            format!("'{guid}'")
        );
        assert!(error(
            "IfcWall",
            "GlobalId",
            json!(format!("4{}", &guid[1..])),
            absent
        )
        .contains("canonical 22-character"));
    }

    #[test]
    fn part21_maximum_string_length_counts_wire_bytes_and_quotes() {
        let encode_text = |text| encode("IfcWall", "Description", json!(text), absent);
        assert_eq!(encode_text("a".repeat(32_767)).len(), 32_769);
        assert_eq!(
            encode_text(format!("{}a", "'".repeat(16_383))).len(),
            32_769
        );
        for text in ["a".repeat(32_768), format!("{}ab", "'".repeat(16_383))] {
            assert!(
                error("IfcWall", "Description", json!(text), absent).contains(
                    "Part 21 string exceeds 32769 encoded octets including quotes; got 32770"
                )
            );
        }
    }

    #[test]
    fn exact_enumerations_booleans_and_three_valued_logical() {
        assert_eq!(
            encode("IfcWall", "PredefinedType", json!("MOVABLE"), absent),
            ".MOVABLE."
        );
        for bad in [".MOVABLE.", "movable", "MOVABLE.);#2=", "NOT_A_MEMBER"] {
            assert!(error("IfcWall", "PredefinedType", json!(bad), absent)
                .contains("not a IfcWallTypeEnum enum choice"));
        }
        assert_eq!(
            encode("IfcBlobTexture", "RepeatS", json!(true), absent),
            ".T."
        );
        assert!(error("IfcBlobTexture", "RepeatS", json!("TRUE"), absent).contains("JSON boolean"));
        for (in_value, expected) in [
            (json!(true), ".T."),
            (json!("TRUE"), ".T."),
            (json!("FALSE"), ".F."),
            (json!("UNKNOWN"), ".U."),
        ] {
            assert_eq!(
                encode(
                    "IfcPropertySingleValue",
                    "NominalValue",
                    json!({"as":"IfcLogical","value":in_value}),
                    absent
                ),
                format!("IFCLOGICAL({expected})")
            );
        }
    }

    #[test]
    fn finite_numbers_use_typed_step_lexemes_without_integer_rounding() {
        let value = |kind, v| json!({"as":kind,"value":v});
        let nominal = |v| encode("IfcPropertySingleValue", "NominalValue", v, absent);
        assert_eq!(
            nominal(value("IfcInteger", json!(u64::MAX))),
            "IFCINTEGER(18446744073709551615)"
        );
        assert_eq!(
            nominal(value("IfcReal", json!(u64::MAX))),
            "IFCREAL(18446744073709551615.0)"
        );
        assert_eq!(nominal(value("IfcReal", json!(1e80))), "IFCREAL(1.0E+80)");
        assert_eq!(
            nominal(value("IfcNumericMeasure", json!(42))),
            "IFCNUMERICMEASURE(42)"
        );
        for unacceptable in [json!("1e1000"), json!(1.0), json!(true)] {
            assert!(error(
                "IfcPropertySingleValue",
                "NominalValue",
                value("IfcInteger", unacceptable),
                absent
            )
            .contains("fields.input.value: expected an integer"));
        }
        let too_large: Result<Value, _> = serde_json::from_str("1e1000");
        assert!(too_large.is_err());
        assert_eq!(numeric_identity("1.230e5"), numeric_identity("123000"));
        assert_eq!(numeric_identity("-0.00"), numeric_identity("0.0"));
        assert_ne!(
            numeric_identity("9007199254740992"),
            numeric_identity("9007199254740993")
        );
    }

    #[test]
    fn binary_uses_padding_count_not_byte_alignment() {
        for (bits, expected) in [
            ("", "\"0\""),
            ("0", "\"30\""),
            ("1", "\"31\""),
            ("111011", "\"23B\""),
            ("100100101010", "\"092A\""),
            ("101", "\"15\""),
            ("10111", "\"317\""),
            ("00001111", "\"00F\""),
            ("100000001", "\"3101\""),
        ] {
            assert_eq!(binary_token(bits), expected);
            assert_eq!(
                encode("IfcBlobTexture", "RasterCode", json!(bits), absent),
                expected
            );
            assert_eq!(
                encode(
                    "IfcPropertySingleValue",
                    "NominalValue",
                    json!({"as":"IfcBinary","value":bits}),
                    absent
                ),
                format!("IFCBINARY({expected})")
            );
        }
        assert!(
            error("IfcBlobTexture", "RasterCode", json!("01\"#9"), absent)
                .contains("accepts only 0 and 1")
        );
    }

    #[test]
    fn nested_select_requires_concrete_type_and_exact_wrapper() {
        assert_eq!(
            encode(
                "IfcPropertySingleValue",
                "NominalValue",
                json!({"as":"IfcLabel","value":"plain"}),
                absent
            ),
            "IFCLABEL('plain')"
        );
        assert_eq!(
            encode(
                "IfcPropertySingleValue",
                "NominalValue",
                json!({"as":"IfcComplexNumber","value":[2,3.5]}),
                absent
            ),
            "IFCCOMPLEXNUMBER((2.0,3.5))"
        );
        for bad in [
            json!({"as":"IfcSimpleValue","value":{"as":"IfcLabel","value":"not concrete"}}),
            json!({"as":"IFCLABEL","value":"wrong case"}),
            json!({"as":"IfcLabel) #99=","value":"typed token injection"}),
            json!({"as":"IfcWallTypeEnum","value":"MOVABLE"}),
        ] {
            assert!(error("IfcPropertySingleValue", "NominalValue", bad, absent)
                .contains("not a concrete value type in IfcValue"));
        }
        for bad in [
            json!("IFCLABEL('raw')"),
            json!({"as":"IfcLabel", "value":"text", "extra":1}),
        ] {
            assert!(error("IfcPropertySingleValue", "NominalValue", bad, absent)
                .contains("expected IfcValue as"));
        }
        assert!(error(
            "IfcPropertySingleValue",
            "NominalValue",
            json!({"as":"IfcComplexNumber","value":[2,3,7]}),
            absent
        )
        .contains("ARRAY requires 2 items, got 3"));
    }

    #[test]
    fn resolver_checks_entity_select_and_actual_concrete_descendant() {
        let mut out = Writer::new();
        let id = out.reserve();
        let resolve = |key: &str| match key {
            "pset" => Some((id, "IfcPropertySet")),
            "wall" => Some((id, "IfcWall")),
            "abstract" => Some((id, "IfcRoot")),
            "unknown" => Some((id, "UnknownType")),
            _ => None,
        };
        assert_eq!(
            encode(
                "IfcRelDefinesByProperties",
                "RelatingPropertyDefinition",
                json!({"ref":"pset"}),
                resolve
            ),
            "#1"
        );
        assert_eq!(
            encode(
                "IfcRelAggregates",
                "RelatingObject",
                json!({"ref":"wall"}),
                resolve
            ),
            "#1"
        );
        assert!(error(
            "IfcRelDefinesByProperties",
            "RelatingPropertyDefinition",
            json!({"ref":"wall"}),
            resolve
        )
        .contains("IfcWall is not in IfcPropertySetDefinitionSelect"));
        for bad in ["abstract", "unknown"] {
            assert!(error(
                "IfcRelAggregates",
                "RelatingObject",
                json!({"ref":bad}),
                resolve
            )
            .contains("undeclared or abstract"));
        }
        for bad in [
            json!("#1"),
            json!({"ref":"wall","as":"IfcWall"}),
            json!({"ref":1}),
        ] {
            assert!(error("IfcRelAggregates", "RelatingObject", bad, resolve)
                .contains("expected exactly"));
        }
        assert!(error(
            "IfcRelAggregates",
            "RelatingObject",
            json!({"ref":"missing"}),
            resolve
        )
        .contains("unresolved IFC record reference"));
        assert!(error(
            "IfcRelConnectsElements",
            "RelatingElement",
            json!({"ref":"pset"}),
            resolve
        )
        .contains("expected IfcElement, reference is IfcPropertySet"));
    }

    #[test]
    fn set_and_unique_list_detect_reference_aliases() {
        let mut out = Writer::new();
        let first = out.reserve();
        let second = out.reserve();
        let resolve = |key: &str| match key {
            "a" | "alias" => Some((first, "IfcGridAxis")),
            "b" => Some((second, "IfcGridAxis")),
            "host" | "host-alias" => Some((first, "IfcWall")),
            _ => None,
        };
        assert_eq!(
            encode(
                "IfcGrid",
                "UAxes",
                json!([{"ref":"b"},{"ref":"a"}]),
                resolve
            ),
            "(#2,#1)"
        );
        assert!(error(
            "IfcGrid",
            "UAxes",
            json!([{"ref":"a"},{"ref":"alias"}]),
            resolve
        )
        .contains("input[1]: duplicate List item (first at index 0)"));
        assert!(error(
            "IfcRelAggregates",
            "RelatedObjects",
            json!([{"ref":"host"},{"ref":"host-alias"}]),
            resolve
        )
        .contains("duplicate Set item"));
        assert!(error(
            "IfcVirtualGridIntersection",
            "IntersectingAxes",
            json!([{"ref":"a"}]),
            resolve
        )
        .contains("requires 2:2 items, got 1"));
    }

    #[test]
    fn nested_aggregate_equality_normalizes_numbers_and_only_unordered_members() {
        let schema = catalog();
        let real = json!({"scalar":"REAL"});
        let sub = agg("SET", 1, None, true, false, real.clone());
        let nested = parse_field(agg("SET", 1, None, true, false, sub));
        let result = schema
            .encode(&nested, &json!([[1, 2], [2.0, 1.0]]), PATH, absent)
            .expect_err("equal unordered sets");
        assert!(result.to_string().contains("duplicate Set item"));
        let list = agg("LIST", 1, None, false, false, real.clone());
        let distinguishes_order = parse_field(agg("SET", 1, None, true, false, list));
        assert_eq!(
            schema
                .encode(&distinguishes_order, &json!([[1, 2], [2, 1]]), PATH, absent)
                .expect("different list order"),
            "((1.0,2.0),(2.0,1.0))"
        );
        let bag = parse_field(agg("BAG", 0, Some(2), false, false, real.clone()));
        assert_eq!(
            schema
                .encode(&bag, &json!([1.0, 1]), PATH, absent)
                .expect("BAG retains duplicate"),
            "(1.0,1.0)"
        );
        let optional_array = parse_field(agg("ARRAY", -1, Some(1), true, true, real));
        assert_eq!(
            schema
                .encode(&optional_array, &json!([null, 1, null]), PATH, absent)
                .expect("three ARRAY slots including omitted"),
            "($,1.0,$)"
        );
    }
}
