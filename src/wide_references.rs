//! Optional author-supplied IFC document and library provenance.
//!
//! The values are copied into IFC records. A location is never opened,
//! resolved, copied, or fetched by this writer.
use crate::spf::{Id, Quoted, Writer};
use crate::whole::{list, optional_id, optional_text, Ids};
use crate::ExportError;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

/// Mergeable Draft 2020-12 properties and definitions for the annotation schema.
pub fn schema_fragment() -> &'static str {
    include_str!("../schema/wide-references-v1.json")
}

/// A document or library, optionally with item references to its information.
/// The IFC information/reference records are not IfcRoot and have no GlobalIds.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum ReferenceData {
    Document {
        information: Option<DocumentInformation>,
        association: Option<ReferenceAssociation>,
        #[serde(default)]
        references: Vec<DocumentReference>,
    },
    Library {
        information: Option<LibraryInformation>,
        association: Option<ReferenceAssociation>,
        #[serde(default)]
        references: Vec<LibraryReference>,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReferenceAssociation {
    pub id: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub related_ids: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentInformation {
    pub identification: String,
    pub name: String,
    pub description: Option<String>,
    pub location: Option<String>,
    pub purpose: Option<String>,
    pub intended_use: Option<String>,
    pub scope: Option<String>,
    pub revision: Option<String>,
    pub creation_time: Option<String>,
    pub last_revision_time: Option<String>,
    pub electronic_format: Option<String>,
    pub valid_from: Option<String>,
    pub valid_until: Option<String>,
    pub confidentiality: Option<DocumentConfidentiality>,
    pub status: Option<DocumentStatus>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum DocumentConfidentiality {
    Confidential,
    Personal,
    Public,
    Restricted,
    Userdefined,
    Notdefined,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum DocumentStatus {
    Draft,
    Final,
    Finaldraft,
    Revision,
    Notdefined,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentReference {
    pub location: Option<String>,
    pub identification: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub association: Option<ReferenceAssociation>,
    pub associations: Option<Vec<ReferenceAssociation>>,
}

impl DocumentReference {
    fn associations(&self) -> impl Iterator<Item = &ReferenceAssociation> {
        self.association
            .iter()
            .chain(self.associations.iter().flatten())
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LibraryInformation {
    pub name: String,
    pub version: Option<String>,
    pub version_date: Option<String>,
    pub location: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LibraryReference {
    pub location: Option<String>,
    pub identification: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub language: Option<String>,
    pub association: Option<ReferenceAssociation>,
}

impl ReferenceData {
    fn associations(&self) -> impl Iterator<Item = &ReferenceAssociation> {
        let (direct, document, library) = match self {
            Self::Document {
                association,
                references,
                ..
            } => (association.as_ref(), references.as_slice(), &[][..]),
            Self::Library {
                association,
                references,
                ..
            } => (association.as_ref(), &[][..], references.as_slice()),
        };
        direct
            .into_iter()
            .chain(document.iter().flat_map(DocumentReference::associations))
            .chain(
                library
                    .iter()
                    .filter_map(|entry| entry.association.as_ref()),
            )
    }
}

/// Authored relationship GlobalIds. Resource keys, URIs and item names never
/// enter the IFC identity allocator.
pub fn authored_ids(data: &[ReferenceData]) -> impl Iterator<Item = &str> {
    data.iter()
        .flat_map(ReferenceData::associations)
        .filter_map(|a| a.id.as_deref())
}

/// Structural and lexical validation independent of the model's endpoint map.
pub fn validate(data: &[ReferenceData]) -> Result<(), ExportError> {
    let mut ids = BTreeSet::new();
    for (i, record) in data.iter().enumerate() {
        let at = format!("references[{i}]");
        match record {
            ReferenceData::Document {
                information,
                association,
                references,
            } => {
                record_presence(
                    information.is_some(),
                    association.is_some(),
                    references.is_empty(),
                    &at,
                )?;
                if let Some(info) = information {
                    let at = format!("{at}.information");
                    short(Some(&info.identification), &at, "identification")?;
                    short(Some(&info.name), &at, "name")?;
                    short(info.revision.as_deref(), &at, "revision")?;
                    short(info.electronic_format.as_deref(), &at, "electronic_format")?;
                    date(info.creation_time.as_deref(), true, &at, "creation_time")?;
                    date(
                        info.last_revision_time.as_deref(),
                        true,
                        &at,
                        "last_revision_time",
                    )?;
                    date(info.valid_from.as_deref(), false, &at, "valid_from")?;
                    date(info.valid_until.as_deref(), false, &at, "valid_until")?;
                }
                for (j, item) in references.iter().enumerate() {
                    let at = format!("{at}.references[{j}]");
                    if information.is_some() && item.name.is_some() {
                        return Err(error(format!(
                            "{at}: a linked IfcDocumentReference cannot carry name"
                        )));
                    }
                    if information.is_none() && item.name.is_none() {
                        return Err(error(format!(
                            "{at}: a standalone IfcDocumentReference requires name"
                        )));
                    }
                    external(
                        item.identification.as_deref(),
                        item.location.as_deref(),
                        item.name.as_deref(),
                        &at,
                    )?;
                }
            }
            ReferenceData::Library {
                information,
                association,
                references,
            } => {
                record_presence(
                    information.is_some(),
                    association.is_some(),
                    references.is_empty(),
                    &at,
                )?;
                if let Some(info) = information {
                    let at = format!("{at}.information");
                    short(Some(&info.name), &at, "name")?;
                    short(info.version.as_deref(), &at, "version")?;
                    date(info.version_date.as_deref(), true, &at, "version_date")?;
                }
                for (j, item) in references.iter().enumerate() {
                    let at = format!("{at}.references[{j}]");
                    external(
                        item.identification.as_deref(),
                        item.location.as_deref(),
                        item.name.as_deref(),
                        &at,
                    )?;
                    short(item.language.as_deref(), &at, "language")?;
                }
            }
        }
        for association in record.associations() {
            short(association.name.as_deref(), &at, "association.name")?;
            if let Some(id) = &association.id {
                if !canonical_id(id) {
                    return Err(error(format!("{at}: invalid association GlobalId '{id}'")));
                }
                if !ids.insert(id.as_str()) {
                    return Err(error(format!(
                        "{at}: duplicate association GlobalId '{id}'"
                    )));
                }
            }
            if association.related_ids.is_empty() {
                return Err(error(format!("{at}: related_ids cannot be empty")));
            }
            let mut endpoints = BTreeSet::new();
            for id in &association.related_ids {
                if !canonical_id(id) {
                    return Err(error(format!(
                        "{at}: related_ids contains invalid GlobalId '{id}'"
                    )));
                }
                if !endpoints.insert(id.as_str()) {
                    return Err(error(format!("{at}: related_ids repeats GlobalId '{id}'")));
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn write(
    out: &mut Writer,
    ids: &mut Ids,
    data: &[ReferenceData],
    by_id: &BTreeMap<&str, Id>,
) -> Result<(), ExportError> {
    validate(data)?;
    for (i, record) in data.iter().enumerate() {
        for association in record.associations() {
            for id in &association.related_ids {
                if !by_id.contains_key(id.as_str()) {
                    return Err(error(format!(
                        "references[{i}].association.related_ids references unknown object or definition '{id}'"
                    )));
                }
            }
        }
    }

    for record in data {
        match record {
            ReferenceData::Document {
                information,
                association,
                references,
            } => {
                const REL: &str = "IFCRELASSOCIATESDOCUMENT";
                let information = information
                    .as_ref()
                    .map(|value| document_information(out, value));
                if let (Some(information), Some(association)) = (information, association) {
                    association_record(out, ids, by_id, REL, association, information);
                }
                for value in references {
                    let item = out.entity(
                        "IFCDOCUMENTREFERENCE",
                        format_args!(
                            "{},{},{},{},{}",
                            optional_text(value.location.as_deref()),
                            optional_text(value.identification.as_deref()),
                            optional_text(value.name.as_deref()),
                            optional_text(value.description.as_deref()),
                            optional_id(information),
                        ),
                    );
                    for association in value.associations() {
                        association_record(out, ids, by_id, REL, association, item);
                    }
                }
            }
            ReferenceData::Library {
                information,
                association,
                references,
            } => {
                const REL: &str = "IFCRELASSOCIATESLIBRARY";
                let information = information
                    .as_ref()
                    .map(|value| library_information(out, value));
                if let (Some(information), Some(association)) = (information, association) {
                    association_record(out, ids, by_id, REL, association, information);
                }
                for value in references {
                    let item = out.entity(
                        "IFCLIBRARYREFERENCE",
                        format_args!(
                            "{},{},{},{},{},{}",
                            optional_text(value.location.as_deref()),
                            optional_text(value.identification.as_deref()),
                            optional_text(value.name.as_deref()),
                            optional_text(value.description.as_deref()),
                            optional_text(value.language.as_deref()),
                            optional_id(information),
                        ),
                    );
                    if let Some(association) = &value.association {
                        association_record(out, ids, by_id, REL, association, item);
                    }
                }
            }
        }
    }
    Ok(())
}

fn document_information(out: &mut Writer, data: &DocumentInformation) -> Id {
    let confidentiality = match data.confidentiality {
        None => "$",
        Some(DocumentConfidentiality::Confidential) => ".CONFIDENTIAL.",
        Some(DocumentConfidentiality::Personal) => ".PERSONAL.",
        Some(DocumentConfidentiality::Public) => ".PUBLIC.",
        Some(DocumentConfidentiality::Restricted) => ".RESTRICTED.",
        Some(DocumentConfidentiality::Userdefined) => ".USERDEFINED.",
        Some(DocumentConfidentiality::Notdefined) => ".NOTDEFINED.",
    };
    let status = match data.status {
        None => "$",
        Some(DocumentStatus::Draft) => ".DRAFT.",
        Some(DocumentStatus::Final) => ".FINAL.",
        Some(DocumentStatus::Finaldraft) => ".FINALDRAFT.",
        Some(DocumentStatus::Revision) => ".REVISION.",
        Some(DocumentStatus::Notdefined) => ".NOTDEFINED.",
    };
    out.entity(
        "IFCDOCUMENTINFORMATION",
        format_args!(
            "{},{},{},{},{},{},{},{},$,$,{},{},{},{},{},{confidentiality},{status}",
            Quoted(&data.identification),
            Quoted(&data.name),
            optional_text(data.description.as_deref()),
            optional_text(data.location.as_deref()),
            optional_text(data.purpose.as_deref()),
            optional_text(data.intended_use.as_deref()),
            optional_text(data.scope.as_deref()),
            optional_text(data.revision.as_deref()),
            optional_text(data.creation_time.as_deref()),
            optional_text(data.last_revision_time.as_deref()),
            optional_text(data.electronic_format.as_deref()),
            optional_text(data.valid_from.as_deref()),
            optional_text(data.valid_until.as_deref()),
        ),
    )
}

fn library_information(out: &mut Writer, data: &LibraryInformation) -> Id {
    out.entity(
        "IFCLIBRARYINFORMATION",
        format_args!(
            "{},{},$,{},{},{}",
            Quoted(&data.name),
            optional_text(data.version.as_deref()),
            optional_text(data.version_date.as_deref()),
            optional_text(data.location.as_deref()),
            optional_text(data.description.as_deref()),
        ),
    )
}

fn association_record(
    out: &mut Writer,
    ids: &mut Ids,
    by_id: &BTreeMap<&str, Id>,
    rel: &str,
    association: &ReferenceAssociation,
    source: Id,
) {
    // All endpoints have already been checked before any write.
    let endpoints = association
        .related_ids
        .iter()
        .map(|id| by_id[id.as_str()])
        .collect::<Vec<_>>();
    let generated;
    let guid = if let Some(id) = &association.id {
        id
    } else {
        generated = ids.allocate();
        &generated
    };
    out.entity(
        rel,
        format_args!(
            "{},$,{},{},{},{source}",
            Quoted(guid),
            optional_text(association.name.as_deref()),
            optional_text(association.description.as_deref()),
            list(&endpoints),
        ),
    );
}

fn error(message: impl Into<String>) -> ExportError {
    ExportError::Manifest(message.into())
}

fn canonical_id(id: &str) -> bool {
    id.len() == 22
        && matches!(id.as_bytes().first(), Some(b'0'..=b'3'))
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$'))
}

fn record_presence(
    information: bool,
    association: bool,
    empty_items: bool,
    at: &str,
) -> Result<(), ExportError> {
    if !information && (association || empty_items) {
        return Err(error(format!(
            "{at}: use information for a direct association, or supply an item reference"
        )));
    }
    Ok(())
}

fn external(
    identification: Option<&str>,
    location: Option<&str>,
    name: Option<&str>,
    at: &str,
) -> Result<(), ExportError> {
    if identification.is_none() && location.is_none() && name.is_none() {
        return Err(error(format!(
            "{at}: an IFC external reference requires identification, location, or name"
        )));
    }
    short(identification, at, "identification")?;
    short(name, at, "name")
}

fn short(value: Option<&str>, at: &str, field: &str) -> Result<(), ExportError> {
    if value.is_some_and(|value| value.chars().count() > 255) {
        return Err(error(format!(
            "{at}.{field} exceeds the IFC 255-character limit"
        )));
    }
    Ok(())
}

fn date(value: Option<&str>, datetime: bool, at: &str, field: &str) -> Result<(), ExportError> {
    if value.is_some_and(|value| !date_lexical(value, datetime)) {
        return Err(error(format!(
            "{at}.{field} is not a valid {}",
            if datetime { "IfcDateTime" } else { "IfcDate" }
        )));
    }
    Ok(())
}

/// ISO date/date-time lexical subset documented by IfcDate / IfcDateTime.
/// Check components without rewriting, resolving any zone, or imposing a year cap.
fn date_lexical(value: &str, datetime: bool) -> bool {
    let year_start = value.strip_prefix('-').unwrap_or(value);
    let Some((year, rest)) = year_start.split_once('-') else {
        return false;
    };
    if year.len() < 4
        || (year.len() > 4 && year.starts_with('0'))
        || !year.bytes().all(|c| c.is_ascii_digit())
        || year.bytes().all(|c| c == b'0')
    {
        return false;
    }
    let bytes = rest.as_bytes();
    if bytes.get(2) != Some(&b'-') {
        return false;
    }
    let (Some(month), Some(day)) = (pair(bytes.get(..2)), pair(bytes.get(3..5))) else {
        return false;
    };
    let y = year.bytes().fold(0_u32, |acc, digit| {
        (acc * 10 + u32::from(digit - b'0')) % 400
    });
    let leap = y % 4 == 0 && (y % 100 != 0 || y == 0);
    let last = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return false,
    };
    if day == 0 || day > last {
        return false;
    }
    let tail = &bytes[5..];
    if !datetime {
        return zone(tail);
    }

    if tail.first() != Some(&b'T') || tail.get(3) != Some(&b':') || tail.get(6) != Some(&b':') {
        return false;
    }
    let (Some(hour), Some(minute), Some(second)) = (
        pair(tail.get(1..3)),
        pair(tail.get(4..6)),
        pair(tail.get(7..9)),
    ) else {
        return false;
    };
    if hour > 24 || minute > 59 || second > 59 {
        return false;
    }
    let body = &tail[9..];
    let (f, tail) = if let Some(fraction) = body.strip_prefix(b".") {
        let length = fraction
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        if length == 0 {
            return false;
        }
        fraction.split_at(length)
    } else {
        (&[][..], body)
    };
    (hour < 24 || (minute == 0 && second == 0 && f.iter().all(|&b| b == b'0'))) && zone(tail)
}

fn pair(bytes: Option<&[u8]>) -> Option<u8> {
    let [a, b] = bytes? else { return None };
    (a.is_ascii_digit() && b.is_ascii_digit()).then(|| (a - b'0') * 10 + (b - b'0'))
}

fn zone(bytes: &[u8]) -> bool {
    match bytes {
        [] | [b'Z'] => true,
        [b'+' | b'-', h1, h2, b':', m1, m2] => {
            matches!(
                (pair(Some(&[*h1, *h2])), pair(Some(&[*m1, *m2]))),
                (Some(0..=13), Some(0..=59)) | (Some(14), Some(0))
            )
        }
        _ => false,
    }
}
