use crate::geometry::IfcLength;
use crate::model_data::ModelData;
use crate::spf::{Id, Quoted, Real, Writer};
use crate::whole_geometry::SceneBody;
use crate::ExportError;
use sculta_core::Unit;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{BuildHasher, RandomState};

/// New exchange identifiers are technical keys, not invented model identities.
/// Authored IDs are reserved before allocation. Instances with an identical
/// visible name still get distinct IDs. An anonymous ID is scoped to one write.
pub(crate) struct Ids {
    random: RandomState,
    used: BTreeSet<String>,
    next: u64,
}

impl Ids {
    pub(crate) fn new() -> Self {
        Self {
            random: RandomState::new(),
            used: BTreeSet::new(),
            next: 0,
        }
    }

    pub(crate) fn authored(&mut self, value: &str) -> Result<(), ExportError> {
        if value.len() != 22
            || !matches!(value.as_bytes().first(), Some(b'0'..=b'3'))
            || !value.bytes().all(|b| IFC_ID_ALPHABET.contains(&b))
        {
            return Err(ExportError::Manifest(format!(
                "invalid IFC GlobalId '{value}'"
            )));
        }
        if !self.used.insert(value.to_owned()) {
            return Err(ExportError::Manifest(format!(
                "duplicate IFC GlobalId '{value}'"
            )));
        }
        Ok(())
    }

    pub(crate) fn allocate(&mut self) -> String {
        loop {
            let n = self.next;
            self.next += 1;
            let make = |lane| self.random.hash_one((lane, n));
            let mut u = (u128::from(make(0)) << 64) | u128::from(make(1));
            // Set the UUID version and variant before IFC base-64 compression.
            u = (u & !(0xf_u128 << 76) & !(0x3_u128 << 62)) | (4_u128 << 76) | (2_u128 << 62);
            let name = encode_id(u);
            if self.used.insert(name.clone()) {
                return name;
            }
        }
    }

    pub(crate) fn provided_or_new(&mut self, value: &str) -> String {
        if value.is_empty() {
            self.allocate()
        } else {
            value.to_owned()
        }
    }
}

const IFC_ID_ALPHABET: &[u8; 64] =
    b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_$";

fn encode_id(mut u: u128) -> String {
    let mut result = [b'0'; 22];
    for c in result.iter_mut().rev() {
        *c = IFC_ID_ALPHABET[(u & 63) as usize];
        u >>= 6;
    }
    result.iter().map(|&c| char::from(c)).collect()
}

#[derive(Clone, Copy)]
pub(crate) struct Context {
    pub(crate) project: Id,
    pub(crate) model: Id,
    pub(crate) body: Id,
    pub(crate) length: Id,
    pub(crate) project_volume: Id,
    pub(crate) plan: Option<Id>,
    pub(crate) project_pascal: Option<Id>,
}

/// A supported, attached profile slope uses the canonical project radian.
/// The prepared graph validates the referenced records later; this preflight
/// only decides whether the project needs the unit.
fn has_attached_profile_slope(meta: &ModelData) -> bool {
    let carries_slope = |profile: &crate::AuthoredRecord| {
        let supplied = |field: &str| {
            profile
                .fields
                .get(field)
                .is_some_and(|slope| !slope.is_null())
        };
        match profile.entity.as_str() {
            "IfcIShapeProfileDef" | "IfcUShapeProfileDef" => supplied("FlangeSlope"),
            "IfcLShapeProfileDef" => supplied("LegSlope"),
            "IfcTShapeProfileDef" => supplied("WebSlope") || supplied("FlangeSlope"),
            "IfcAsymmetricIShapeProfileDef" => {
                supplied("BottomFlangeSlope") || supplied("TopFlangeSlope")
            }
            _ => false,
        }
    };
    meta.objects
        .iter()
        .any(|object| object.reference_swept_solid.is_some())
        && meta.ifc_records.iter().any(carries_slope)
        && meta
            .precise_reference_profile_indices()
            .into_iter()
            .any(|index| carries_slope(&meta.ifc_records[index]))
}

fn has_attached_revolved_angle(meta: &ModelData) -> bool {
    let attached = meta
        .objects
        .iter()
        .filter_map(|object| object.reference_swept_solid.as_ref())
        .map(|sweep| sweep.r#ref.as_str())
        .collect::<BTreeSet<_>>();
    !attached.is_empty()
        && meta.ifc_records.iter().any(|record| {
            record.entity == "IfcRevolvedAreaSolid"
                && record.key.as_deref().is_some_and(|key| attached.contains(key))
                && record.fields.get("Angle").is_some_and(|angle| angle.is_number())
        })
}

pub(crate) fn context_with(
    out: &mut Writer,
    ids: &mut Ids,
    unit: Unit,
    meta: &ModelData,
    filename: &str,
) -> Context {
    let length_unit = IfcLength::for_model(unit);
    let data = meta.project.as_ref();
    let world = axes(out, [0.0; 3]);
    let north = meta
        .true_north
        .map(|[x, y]| out.entity("IFCDIRECTION", format_args!("({},{})", Real(x), Real(y))));
    let model = out.entity(
        "IFCGEOMETRICREPRESENTATIONCONTEXT",
        format_args!(
            "$,'Model',3,{},{world},{}",
            Real(length_unit.context_precision()),
            optional_id(north)
        ),
    );
    let body = out.entity(
        "IFCGEOMETRICREPRESENTATIONSUBCONTEXT",
        format_args!("'Body','Model',*,*,*,*,{model},$,.MODEL_VIEW.,$"),
    );
    let needs_plan = meta
        .curve_representations
        .iter()
        .any(|c| c.identifier == crate::CurveRole::FootPrint)
        || meta
            .objects
            .iter()
            .any(|object| {
                object.footprint_polyline.is_some()
                    || object.annotation_fill_area_ref.is_some()
                    || object.annotation_text_ref.is_some()
            });
    let plan = needs_plan.then(|| {
        let point = out.entity("IFCCARTESIANPOINT", "(0.0,0.0)");
        let frame = out.entity("IFCAXIS2PLACEMENT2D", format_args!("{point},$"));
        out.entity(
            "IFCGEOMETRICREPRESENTATIONCONTEXT",
            format_args!(
                "$,'Plan',2,{},{frame},$",
                Real(length_unit.context_precision())
            ),
        )
    });
    let length = out.entity(
        "IFCSIUNIT",
        format_args!("*,.LENGTHUNIT.,{},.METRE.", length_unit.prefix()),
    );
    let area = out.entity("IFCSIUNIT", "*,.AREAUNIT.,$,.SQUARE_METRE.");
    let volume = out.entity("IFCSIUNIT", "*,.VOLUMEUNIT.,$,.CUBIC_METRE.");
    let mut assignment = vec![length, area, volume];
    let has_attr = |key| {
        meta.objects.iter().any(|a| a.attributes.contains_key(key))
            || meta.types.iter().any(|a| a.attributes.contains_key(key))
    };
    if has_attr("TensionForce") {
        assignment.push(out.entity("IFCSIUNIT", "*,.FORCEUNIT.,$,.NEWTON."));
    }
    let project_pascal = has_attr("PreStress").then(|| {
        let unit = out.entity("IFCSIUNIT", "*,.PRESSUREUNIT.,$,.PASCAL.");
        assignment.push(unit);
        unit
    });
    let bend_angle = meta.types.iter().any(|ty| {
        ty.attributes
            .get("BendingParameters")
            .and_then(serde_json::Value::as_array)
            .is_some_and(|p| p.iter().any(|v| v.get("angle").is_some()))
    });
    let trim_angle = meta
        .curve_representations
        .iter()
        .any(crate::CurveData::needs_plane_angle_unit);
    if bend_angle
        || trim_angle
        || has_attached_profile_slope(meta)
        || has_attached_revolved_angle(meta)
    {
        assignment.push(out.entity("IFCSIUNIT", "*,.PLANEANGLEUNIT.,$,.RADIAN."));
    }
    let units = out.entity("IFCUNITASSIGNMENT", list(&assignment));
    let contexts = std::iter::once(model).chain(plan).collect::<Vec<_>>();
    let guid = data
        .and_then(|d| d.id.as_deref())
        .map_or_else(|| ids.allocate(), str::to_owned);
    // IfcProject.HasName: a filename identifies an exchange context when its
    // source was not a named construction project.
    let name = data
        .and_then(|d| d.name.as_deref())
        .unwrap_or(if filename.is_empty() {
            "Sculta IFC exchange"
        } else {
            filename
        });
    let project = out.entity(
        "IFCPROJECT",
        format_args!(
            "{},$,{}, {},$,{}, {},{},{units}",
            Quoted(&guid),
            Quoted(name),
            optional_text(data.and_then(|d| d.description.as_deref())),
            optional_text(data.and_then(|d| d.long_name.as_deref())),
            optional_text(data.and_then(|d| d.phase.as_deref())),
            list(&contexts),
        ),
    );
    Context {
        project,
        model,
        body,
        length,
        project_volume: volume,
        plan,
        project_pascal,
    }
}

pub(crate) fn axes(out: &mut Writer, origin: [f64; 3]) -> Id {
    let [x, y, z] = origin;
    let point = out.entity(
        "IFCCARTESIANPOINT",
        format_args!("({},{},{})", Real(x), Real(y), Real(z)),
    );
    out.entity("IFCAXIS2PLACEMENT3D", format_args!("{point},$,$"))
}

pub(crate) fn list(ids: &[Id]) -> String {
    format!(
        "({})",
        ids.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(",")
    )
}

pub(crate) struct Shape {
    pub(crate) representation: Id,
    pub(crate) item: Id,
    pub(crate) face_items: Vec<Id>,
    pub(crate) extra: Vec<Id>,
}

pub(crate) struct SharedShape {
    pub(crate) map: Id,
    item: Id,
    face_items: Vec<Id>,
}

pub(crate) fn shape(out: &mut Writer, context: Id, body: &SceneBody) -> Shape {
    shape_as(out, context, "Body", body)
}

pub(crate) fn shape_as(out: &mut Writer, context: Id, label: &str, body: &SceneBody) -> Shape {
    let (representation, item, face_items) = body_representation(out, context, label, body);
    Shape {
        representation,
        item,
        face_items,
        extra: Vec::new(),
    }
}

pub(crate) fn shared_body(out: &mut Writer, context: Id, body: &SceneBody) -> SharedShape {
    let (representation, item, face_items) = body_representation(out, context, "Body", body);
    let origin = axes(out, [0.0; 3]);
    let map = out.entity(
        "IFCREPRESENTATIONMAP",
        format_args!("{origin},{representation}"),
    );
    SharedShape {
        map,
        item,
        face_items,
    }
}

/// The object placement already carries the occurrence transform. The map
/// target is identity for occurrences sharing one exact local representation.
pub(crate) fn mapped_body(out: &mut Writer, context: Id, shared: &SharedShape) -> Shape {
    let origin = out.entity("IFCCARTESIANPOINT", "(0.0,0.0,0.0)");
    let transform = out.entity(
        "IFCCARTESIANTRANSFORMATIONOPERATOR3D",
        format_args!("$,$,{origin},$,$"),
    );
    let mapping = out.entity("IFCMAPPEDITEM", format_args!("{},{transform}", shared.map));
    let representation = out.entity(
        "IFCSHAPEREPRESENTATION",
        format_args!("{context},'Body','MappedRepresentation',({mapping})"),
    );
    Shape {
        representation,
        item: shared.item,
        face_items: shared.face_items.clone(),
        extra: Vec::new(),
    }
}

fn body_representation(
    out: &mut Writer,
    context: Id,
    label: &str,
    body: &SceneBody,
) -> (Id, Id, Vec<Id>) {
    use std::fmt::Write as _;
    let mut coordinates = String::new();
    coordinates.push('(');
    for (i, p) in body.points.iter().enumerate() {
        if i > 0 {
            coordinates.push(',');
        }
        let _ = write!(coordinates, "({},{},{})", Real(p.x), Real(p.y), Real(p.z));
    }
    coordinates.push(')');
    let points = out.entity("IFCCARTESIANPOINTLIST3D", format_args!("{coordinates},$"));
    let (item, kind, face_items) = if body.faces.is_empty() {
        (points, "PointCloud", Vec::new())
    } else {
        let faces = body
            .faces
            .iter()
            .map(|indices| {
                let values = indices
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(",");
                out.entity("IFCINDEXEDPOLYGONALFACE", format_args!("({values})"))
            })
            .collect::<Vec<_>>();
        let closed = if body.closed { ".T." } else { ".F." };
        let face_list = list(&faces);
        (
            out.entity(
                "IFCPOLYGONALFACESET",
                format_args!("{points},{closed},{face_list},$"),
            ),
            "Tessellation",
            faces,
        )
    };
    let representation = out.entity(
        "IFCSHAPEREPRESENTATION",
        format_args!("{context},{},'{kind}',({item})", Quoted(label)),
    );
    (representation, item, face_items)
}

pub(crate) fn optional_id(id: Option<Id>) -> String {
    id.map(|id| id.to_string()).unwrap_or_else(|| "$".into())
}

pub(crate) fn optional_text(value: Option<&str>) -> String {
    value
        .map(|s| Quoted(s).to_string())
        .unwrap_or_else(|| "$".into())
}

pub(crate) fn group_path(names: &mut BTreeMap<String, Vec<Id>>, path: &str, member: Id) {
    names.entry(path.to_owned()).or_default().push(member);
    let mut p = path;
    while let Some((parent, _)) = p.rsplit_once('/') {
        if parent.is_empty() {
            break;
        }
        names.entry(parent.to_owned()).or_default();
        p = parent;
    }
}

pub(crate) fn write_groups(
    out: &mut Writer,
    ids: &mut Ids,
    names: BTreeMap<String, Vec<Id>>,
) -> Vec<Id> {
    let by_name = names
        .keys()
        .map(|path| {
            let group = out.entity(
                "IFCGROUP",
                format_args!("{},$,{},{},$", Quoted(&ids.allocate()), Quoted(path), "$"),
            );
            (path.as_str(), group)
        })
        .collect::<BTreeMap<_, _>>();
    for (path, members) in &names {
        let children = names
            .keys()
            .filter_map(|other| match other.rsplit_once('/') {
                Some((parent, _)) if parent == path => by_name.get(other.as_str()).copied(),
                _ => None,
            });
        let members = members.iter().copied().chain(children).collect::<Vec<_>>();
        if !members.is_empty() {
            out.entity(
                "IFCRELASSIGNSTOGROUP",
                format_args!(
                    "{},$,$,$,{},$,{group}",
                    Quoted(&ids.allocate()),
                    list(&members),
                    group = by_name[path.as_str()],
                ),
            );
        }
    }
    by_name.values().copied().collect()
}

pub(crate) fn declare(out: &mut Writer, ids: &mut Ids, project: Id, products: &[Id]) {
    if !products.is_empty() {
        out.entity(
            "IFCRELDECLARES",
            format_args!(
                "{},$,$,$,{project},{}",
                Quoted(&ids.allocate()),
                list(products)
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{
        context_with, encode_id, has_attached_profile_slope, Ids, ModelData, Unit, Writer,
    };
    use serde_json::json;

    #[test]
    fn global_ids_are_ifc_compressed_and_unique() {
        assert_eq!(encode_id(0), "0000000000000000000000");
        assert_eq!(encode_id(u128::MAX), "3$$$$$$$$$$$$$$$$$$$$$");
        let mut ids = Ids::new();
        for _ in 0..256 {
            let id = ids.allocate();
            assert_eq!(id.len(), 22);
            assert!(ids.authored(&id).is_err());
        }
    }

    #[test]
    fn radian_preflight_reads_only_the_slope_of_an_exact_attached_profile() {
        for (class, field) in [
            ("IfcIShapeProfileDef", "FlangeSlope"),
            ("IfcLShapeProfileDef", "LegSlope"),
            ("IfcUShapeProfileDef", "FlangeSlope"),
        ] {
            for (linked, value, expected) in [
                (true, json!(-0.025), true),
                (true, json!(0), true),
                (true, json!(null), false),
                (false, json!(-0.025), false),
            ] {
                let attachment = linked.then(|| json!({"ref":"sweep"}));
                let data: ModelData = serde_json::from_value(json!({
                    "objects":[{"reference_swept_solid":attachment}],
                    "ifc_records":[
                        {"key":"sweep","entity":"IfcExtrudedAreaSolid","fields":{"SweptArea":{"ref":"profile"}}},
                        {"key":"profile","entity":class,"fields":{(field):value}},
                        {"key":"unrelated","entity":"IfcLShapeProfileDef","fields":{"LegSlope":0.08}},
                        {"key":"unrelated_u","entity":"IfcUShapeProfileDef","fields":{"FlangeSlope":-0.09}}
                    ]
                })).unwrap();
                assert_eq!(
                    has_attached_profile_slope(&data),
                    expected,
                    "{class}.{field}"
                );
            }
        }
    }

    fn assert_project_radian(data: &ModelData, expected: bool) {
        let mut out = Writer::new();
        context_with(&mut out, &mut Ids::new(), Unit::Meter, data, "angles.ifc");
        let step = out.finish();
        let mut units = step
            .lines()
            .filter_map(|line| line.strip_suffix("=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);"));
        let radian = units.next();
        assert_eq!(radian.is_some(), expected);
        assert!(units.next().is_none(), "duplicated project RADIAN");
        if let Some(id) = radian {
            let assignment = step
                .lines()
                .find_map(|line| {
                    line.split_once("=IFCUNITASSIGNMENT((")
                        .and_then(|(_, members)| members.strip_suffix("));"))
                })
                .expect("project contains an IFC unit assignment");
            assert!(assignment.split(',').any(|member| member == id));
        }
    }

    #[test]
    fn t_angle_preflight_activates_either_explicit_slot_only_for_exact_attachment() {
        for (fields, linked, expected) in [
            (json!({"WebSlope":null,"FlangeSlope":0}), true, true),
            (json!({"FlangeSlope":null,"WebSlope":0}), true, true),
            (json!({"WebSlope":-0.025}), true, true),
            (json!({"FlangeSlope":0.04}), true, true),
            (json!({"WebSlope":null,"FlangeSlope":null}), true, false),
            (json!({}), true, false),
            (json!({"WebSlope":-0.025,"FlangeSlope":0.04}), false, false),
        ] {
            let t_ref = linked.then(|| json!({"ref":"t-sweep"}));
            let data: ModelData = serde_json::from_value(json!({
                "objects":[{"reference_swept_solid":t_ref},{"reference_swept_solid":{"ref":"u-sweep"}}],
                "ifc_records":[
                    {"key":"t-sweep","entity":"IfcExtrudedAreaSolid","fields":{"SweptArea":{"ref":"t"}}},
                    {"key":"t","entity":"IfcTShapeProfileDef","fields":fields},
                    {"key":"u-sweep","entity":"IfcExtrudedAreaSolid","fields":{"SweptArea":{"ref":"u"}}},
                    {"key":"u","entity":"IfcUShapeProfileDef","fields":{"FlangeSlope":null}},
                    {"key":"unrelated-t","entity":"IfcTShapeProfileDef","fields":{"WebSlope":0.25,"FlangeSlope":-0.1}}
                ]
            }))
            .expect("decode slope context fixture");
            assert_eq!(has_attached_profile_slope(&data), expected);
            assert_project_radian(&data, expected);
        }
    }

    #[test]
    fn two_t_profiles_and_an_existing_angle_share_one_project_radian_in_either_order() {
        let mut data: ModelData = serde_json::from_value(json!({
            "objects":[
                {"reference_swept_solid":{"ref":"web-sweep"}},
                {"reference_swept_solid":{"ref":"flange-sweep"}},
                {"reference_swept_solid":{"ref":"l-sweep"}}
            ],
            "ifc_records":[
                {"key":"web-sweep","entity":"IfcExtrudedAreaSolid","fields":{"SweptArea":{"ref":"web"}}},
                {"key":"web","entity":"IfcTShapeProfileDef","fields":{"WebSlope":-0.025,"FlangeSlope":null}},
                {"key":"flange-sweep","entity":"IfcExtrudedAreaSolid","fields":{"SweptArea":{"ref":"flange"}}},
                {"key":"flange","entity":"IfcTShapeProfileDef","fields":{"WebSlope":null,"FlangeSlope":0}},
                {"key":"l-sweep","entity":"IfcExtrudedAreaSolid","fields":{"SweptArea":{"ref":"l"}}},
                {"key":"l","entity":"IfcLShapeProfileDef","fields":{"LegSlope":0.03}}
            ],
            "types":[{"ifc_class":"IfcReinforcingBarType","name":"Bend angle context",
                "attributes":{"BendingParameters":[{"angle":0.5}]}}]
        }))
        .expect("decode shared angle context fixture");
        assert_project_radian(&data, true);
        data.objects.reverse();
        data.ifc_records.reverse();
        assert_project_radian(&data, true);
    }

    #[test]
    fn asymmetric_i_angle_slots_are_independent_and_require_exact_attachment() {
        for (fields, linked, expected) in [
            (
                json!({"BottomFlangeSlope":null,"TopFlangeSlope":0}),
                true,
                true,
            ),
            (
                json!({"TopFlangeSlope":null,"BottomFlangeSlope":0}),
                true,
                true,
            ),
            (json!({"BottomFlangeSlope":-0.025}), true, true),
            (json!({"TopFlangeSlope":0.04}), true, true),
            (
                json!({"BottomFlangeSlope":null,"TopFlangeSlope":null}),
                true,
                false,
            ),
            (json!({}), true, false),
            (
                json!({"BottomFlangeSlope":-0.025,"TopFlangeSlope":0.04}),
                false,
                false,
            ),
        ] {
            let a_ref = linked.then(|| json!({"ref":"a-sweep"}));
            let data: ModelData = serde_json::from_value(json!({
                "objects":[{"reference_swept_solid":a_ref},{"reference_swept_solid":{"ref":"i-sweep"}}],
                "ifc_records":[
                    {"key":"a-sweep","entity":"IfcExtrudedAreaSolid","fields":{"SweptArea":{"ref":"a"}}},
                    {"key":"a","entity":"IfcAsymmetricIShapeProfileDef","fields":fields},
                    {"key":"i-sweep","entity":"IfcExtrudedAreaSolid","fields":{"SweptArea":{"ref":"i"}}},
                    {"key":"i","entity":"IfcIShapeProfileDef","fields":{"FlangeSlope":null}},
                    {"key":"unrelated-a","entity":"IfcAsymmetricIShapeProfileDef",
                        "fields":{"BottomFlangeSlope":0.25,"TopFlangeSlope":-0.1}}
                ]
            }))
            .expect("decode asymmetric-I slope context fixture");
            assert_eq!(has_attached_profile_slope(&data), expected);
            assert_project_radian(&data, expected);
        }
    }

    #[test]
    fn both_asymmetric_i_angles_share_the_existing_symmetric_i_project_radian() {
        let mut data: ModelData = serde_json::from_value(json!({
            "objects":[
                {"reference_swept_solid":{"ref":"a-sweep"}},
                {"reference_swept_solid":{"ref":"i-sweep"}}
            ],
            "ifc_records":[
                {"key":"a-sweep","entity":"IfcExtrudedAreaSolid","fields":{"SweptArea":{"ref":"a"}}},
                {"key":"a","entity":"IfcAsymmetricIShapeProfileDef",
                    "fields":{"BottomFlangeSlope":-0.025,"TopFlangeSlope":0.04}},
                {"key":"i-sweep","entity":"IfcExtrudedAreaSolid","fields":{"SweptArea":{"ref":"i"}}},
                {"key":"i","entity":"IfcIShapeProfileDef","fields":{"FlangeSlope":0.03}}
            ],
            "types":[{"ifc_class":"IfcReinforcingBarType","name":"Bend angle context",
                "attributes":{"BendingParameters":[{"angle":0.5}]}}]
        }))
        .expect("decode shared asymmetric-I angle context fixture");
        assert_project_radian(&data, true);
        data.objects.reverse();
        data.ifc_records.reverse();
        assert_project_radian(&data, true);
    }

    #[test]
    fn translated_occurrences_share_geometry_without_sharing_identity() {
        let mut scene = sculta_core::Scene::new();
        sculta_lang::eval_script_typed(
            &mut scene,
            sculta_lang::Dialect::Pipe,
            "_prototype = box(1,2,3)\ninst(_prototype, at=[(1,2,3),(10,20,30)], name=\"piece\")",
        )
        .expect("evaluate instance fixture");
        let bytes = crate::export_scene_ifc(&scene, "instances.ifc").expect("export whole scene");
        let file = String::from_utf8(bytes).expect("IFC writer produced UTF-8");
        assert_eq!(file.matches("=IFCREPRESENTATIONMAP(").count(), 1);
        assert_eq!(file.matches("=IFCMAPPEDITEM(").count(), 2);
        assert_eq!(file.matches("=IFCBUILDINGELEMENTPROXY(").count(), 2);
        assert!(file.contains("'piece_0'") && file.contains("'piece_1'"));
    }
}
