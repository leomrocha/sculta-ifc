use crate::{
    boundary::PlaneLoop,
    geometry::{IfcLength, LocalFrame},
    ifc,
    model_data::{
        AuthoredGeometryReference, ModelData, ObjectData, Occurrence, OccurrenceKind,
        PortFrameData, RelationshipData, RelationshipKind,
    },
    occurrence,
    schema_records::{
        authored_reference_alias, AuthoredRecord, FootprintCurve, PreparedRecords, ShapeAspectOwner,
    },
    schema_values::Schema,
    source_appearance,
    spf::{Id, Quoted, Real, Writer},
    whole::{self, Ids, Shape},
    whole_geometry::{self, SceneBody},
    whole_materials, whole_semantics, CurveRole, ExportError, OpeningMode, SpaceBoundaryLevel,
};
use sculta_core::{instancing::SceneExportNode, math::Vec3, Scene, Unit};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

struct ModelObject<'s, 'd> {
    guid: String,
    class: &'d str,
    data: Option<&'d ObjectData>,
    node: Option<&'s SceneExportNode<'s>>,
    body: Option<SceneBody>,
    world: LocalFrame,
    at: Option<Id>,
}

#[derive(Clone, Copy)]
struct PendingAnnotation<'a> {
    fill_key: Option<&'a str>,
    text_key: Option<&'a str>,
    representation: Id,
}

struct PendingShape<'a> {
    definition: Id,
    representations: Vec<Id>,
    box_key: Option<&'a str>,
    reference_key: Option<&'a str>,
    footprint_key: Option<&'a str>,
    annotation: Option<PendingAnnotation<'a>>,
    swept_solid_key: Option<&'a str>,
    swept_disk_key: Option<&'a str>,
    clearance_surfaces: Option<&'a [AuthoredGeometryReference]>,
    native_reference: Option<NativeCurves>,
    native_footprint: Option<NativeCurves>,
    owner: &'a str,
}

struct NativeCurves {
    representation: Id,
    items: Vec<Id>,
}

fn invalid(message: impl Into<String>) -> ExportError {
    ExportError::Manifest(message.into())
}

fn map_error(e: crate::model_data::ModelDataError) -> ExportError {
    invalid(e.to_string())
}

fn zero() -> LocalFrame {
    LocalFrame {
        origin: Vec3::ZERO,
        yaw: 0.0,
    }
}

pub(crate) fn export(
    scene: &Scene,
    meta: &ModelData,
    filename: &str,
) -> Result<Vec<u8>, ExportError> {
    meta.validate().map_err(map_error)?;
    let mut ids = Ids::new();
    for guid in meta.authored_ids() {
        ids.authored(guid)?;
    }

    let nodes = scene.placed_nodes().collect::<Vec<_>>();
    let part_count = scene.part_names().len();
    let inventory = nodes
        .iter()
        .enumerate()
        .map(|(i, node)| Occurrence {
            kind: if i < part_count {
                OccurrenceKind::Part
            } else {
                OccurrenceKind::Instance
            },
            name: node.name,
            group: node.group,
        })
        .collect::<Vec<_>>();
    let matched = meta.match_objects(&inventory).map_err(map_error)?;
    let mut plans = Vec::new();
    for (i, (node, data)) in nodes.iter().zip(matched).enumerate() {
        let detail = format!("occurrence {} '{}'", i + 1, node.name);
        let body = whole_geometry::prepare(node.mesh, node.trs, scene.unit, &detail)?;
        plans.push(plan(&mut ids, scene.unit, Some(node), data, body));
    }
    for data in meta.objects.iter().filter(|o| o.select.is_none()) {
        plans.push(plan(&mut ids, scene.unit, None, Some(data), None));
    }

    let mut out = Writer::whole_model(filename);
    let ctx = whole::context_with(&mut out, &mut ids, scene.unit, meta, filename);
    let mut curves_by_id: BTreeMap<&str, Vec<&crate::CurveData>> = BTreeMap::new();
    for curve in &meta.curve_representations {
        curves_by_id
            .entry(curve.element_id.as_str())
            .or_default()
            .push(curve);
    }

    let plan_index = plans
        .iter()
        .enumerate()
        .map(|(i, p)| (p.guid.clone(), i))
        .collect::<BTreeMap<_, _>>();
    let mut parents = vec![None; plans.len()];
    let mut qualified_by_aggregate = BTreeSet::new();
    for r in meta
        .relationships
        .iter()
        .filter(|r| r.kind == RelationshipKind::Contains)
        .chain(meta.relationships.iter().filter(|r| {
            matches!(
                r.kind,
                RelationshipKind::Aggregates | RelationshipKind::Nests
            )
        }))
    {
        for member in &r.related_ids {
            if r.kind == RelationshipKind::Aggregates {
                qualified_by_aggregate.insert(member.as_str());
            }
            add_parent(&mut parents, &plan_index, member, &r.relating_id);
        }
    }
    // Raw storey-to-room records supply decomposition, not a placement frame.
    include_raw_room_aggregates(
        &meta.ifc_records,
        &plans,
        &plan_index,
        &mut qualified_by_aggregate,
    )?;
    for opening in &meta.openings {
        add_parent(&mut parents, &plan_index, &opening.id, &opening.host_id);
        for filling in opening.authored_fillings() {
            let child = plan_index
                .get(&filling.id)
                .ok_or_else(|| invalid(format!("unknown filling '{}'", filling.id)))?;
            // Filling placement uses the opening when authored as a void/fill
            // pair; its containment relationship is still emitted verbatim.
            parents[*child] = plan_index.get(&opening.id).copied();
        }
    }
    for projection in &meta.projections {
        // Express the existing world frame relative to the authored host;
        // the relationship does not modify either body's world geometry.
        add_parent(
            &mut parents,
            &plan_index,
            &projection.projection_id,
            &projection.host_id,
        );
    }
    for relation in meta
        .relationships
        .iter()
        .filter(|r| r.kind == RelationshipKind::AdheresTo)
    {
        for member in &relation.related_ids {
            // Express the existing world frame relative to the authored host.
            // The relationship does not modify either body's world geometry.
            add_parent(&mut parents, &plan_index, member, &relation.relating_id);
        }
    }
    let configured_ports = plans
        .iter()
        .enumerate()
        .filter_map(|(i, p)| Some((i, p.data?.port_frame.as_ref()?)))
        .collect::<BTreeMap<_, _>>();
    if !configured_ports.is_empty() {
        let authored_nests = meta
            .relationships
            .iter()
            .filter(|r| r.kind == RelationshipKind::Nests)
            .flat_map(|r| {
                r.related_ids
                    .iter()
                    .map(|child| (child.as_str(), r.relating_id.as_str()))
            })
            .collect::<BTreeMap<_, _>>();
        for (&i, frame) in &configured_ports {
            let port = &plans[i].guid;
            let host = plan_index
                .get(frame.host_id.as_str())
                .copied()
                .ok_or_else(|| {
                    invalid(format!(
                        "port '{port}'.port_frame host '{}' is not an authored occurrence",
                        frame.host_id
                    ))
                })?;
            if !occurrence::lookup(plans[host].class)
                .is_ok_and(occurrence::Class::is_distribution_element)
            {
                return Err(invalid(format!(
                    "port '{port}'.port_frame host '{}' must be an IfcDistributionElement occurrence",
                    frame.host_id
                )));
            }
            if authored_nests.get(port.as_str()).copied() != Some(frame.host_id.as_str()) {
                return Err(invalid(format!(
                    "port '{port}'.port_frame requires an authored nests relationship from '{}'",
                    frame.host_id
                )));
            }
            if curves_by_id.contains_key(port.as_str()) {
                return Err(invalid(format!(
                    "port '{port}'.port_frame does not support native curve representations"
                )));
            }
            // The chosen owner is explicit even if the same IFC product
            // also has an authored spatial reference or containment.
            parents[i] = Some(host);
        }
        // A legacy child frame is expressed from a world yaw. It must not
        // use an independently authored 3D port frame as its parent.
        if let Some(parent) = parents
            .iter()
            .flatten()
            .find(|p| configured_ports.contains_key(*p))
        {
            return Err(invalid(format!(
                "port '{}'.port_frame does not support placement children",
                plans[*parent].guid
            )));
        }
    }
    check_cycles(&parents)?;
    for (i, p) in plans.iter_mut().enumerate() {
        if p.body.is_some()
            || curves_by_id.contains_key(p.guid.as_str())
            || p.world.origin != Vec3::ZERO
            || p.data.and_then(|m| m.placement.as_ref()).is_some()
            || configured_ports.contains_key(&i)
        {
            p.at = Some(out.reserve());
        }
    }
    for (i, p) in plans.iter().enumerate() {
        if let Some(id) = p.at {
            if let Some(frame) = configured_ports.get(&i) {
                let parent = parents[i].and_then(|j| plans[j].at).ok_or_else(|| {
                    invalid(format!(
                        "port '{}'.port_frame host '{}' has no existing placement",
                        p.guid, frame.host_id
                    ))
                })?;
                let axes = port_frame_axes(&mut out, frame, scene.unit, &p.guid)?;
                out.entity_at(id, "IFCLOCALPLACEMENT", format_args!("{parent},{axes}"));
                continue;
            }
            let parent = parents[i].and_then(|j| plans[j].at.map(|at| (at, plans[j].world)));
            let frame = parent.map_or(p.world, |(_, relative)| LocalFrame {
                origin: relative.inverse_apply(p.world.origin),
                yaw: p.world.yaw - relative.yaw,
            });
            if !frame.origin.is_finite() || !frame.yaw.is_finite() {
                return Err(ExportError::Geometry(format!(
                    "placement for '{}' is not representable in its authored parent frame",
                    p.guid,
                )));
            }
            let axes = frame_axes(&mut out, frame);
            out.entity_at(
                id,
                "IFCLOCALPLACEMENT",
                format_args!("{},{axes}", whole::optional_id(parent.map(|x| x.0))),
            );
        }
    }

    let mut by_id = BTreeMap::<&str, Id>::new();
    let mut classes = BTreeMap::<&str, &str>::new();
    if let Some(id) = meta.project.as_ref().and_then(|p| p.id.as_deref()) {
        by_id.insert(id, ctx.project);
        classes.insert(id, "IfcProject");
    }
    let mut authored_shapes = BTreeMap::new();
    let mut groups = BTreeMap::new();
    let mut definitions = Vec::new();
    let mut root_spaces = Vec::new();
    let mut reference_context = None;
    let mut axis_context = None;
    let mut footprint_context = None;
    let mut scene_maps: BTreeMap<_, Vec<_>> = BTreeMap::new();
    let has_mapped_types = meta
        .types
        .iter()
        .any(|t| t.body_map_from_occurrence.is_some());
    let mut mapped_bodies = BTreeMap::new();
    let mut pending_shapes = Vec::new();
    let mut shape_aspect_owners = Vec::new();

    for (index, p) in plans.iter().enumerate() {
        let mut style_on_shape = true;
        let mode = meta
            .openings
            .iter()
            .find(|o| o.id == p.guid)
            .map(|o| o.mode);
        let box_key = p
            .data
            .and_then(|m| m.bounding_box.as_ref())
            .map(|value| value.r#ref.as_str());
        let reference_key = p
            .data
            .and_then(|m| m.reference_polyline.as_ref())
            .map(|value| value.r#ref.as_str());
        let footprint_key = p
            .data
            .and_then(|m| m.footprint_polyline.as_ref())
            .map(|value| value.r#ref.as_str());
        let swept_solid_key = p
            .data
            .and_then(|m| m.reference_swept_solid.as_ref())
            .map(|value| value.r#ref.as_str());
        let swept_disk_key = p
            .data
            .and_then(|m| m.reference_swept_disk_solid.as_ref())
            .map(|value| value.r#ref.as_str());
        let annotation_fill_key = p
            .data
            .and_then(|m| m.annotation_fill_area_ref.as_ref())
            .map(|value| value.r#ref.as_str());
        let annotation_text_key = p
            .data
            .and_then(|m| m.annotation_text_ref.as_ref())
            .map(|value| value.r#ref.as_str());
        for (field, key) in [
            ("annotation_fill_area_ref", annotation_fill_key),
            ("annotation_text_ref", annotation_text_key),
        ] {
            if key.is_none() {
                continue;
            }
            let at = format!("occurrence '{}'.{field}", p.guid);
            if p.class != "IfcAnnotation" {
                return Err(invalid(format!("{at} requires an authored IfcAnnotation")));
            }
            if p.at.is_none() || p.data.and_then(|m| m.placement.as_ref()).is_none() {
                return Err(invalid(format!("{at} requires an authored annotation placement")));
            }
        }
        let clearance_surfaces = p.data.and_then(|m| m.clearance_surfaces.as_deref());
        if clearance_surfaces.is_some() {
            let path = format!("occurrence '{}'.clearance_surfaces", p.guid);
            if !Schema::load()?.is_subtype(p.class, "IfcDistributionFlowElement") {
                return Err(invalid(format!("{path} requires an IfcDistributionFlowElement")));
            }
            if p.at.is_none() {
                return Err(invalid(format!("{path} requires an existing occurrence placement")));
            }
        }
        let native_curves = curves_by_id.get(p.guid.as_str());
        if let Some(field) = box_key
            .map(|_| "bounding_box")
            .or_else(|| reference_key.map(|_| "reference_polyline"))
            .or_else(|| footprint_key.map(|_| "footprint_polyline"))
            .or_else(|| swept_solid_key.map(|_| "reference_swept_solid"))
            .or_else(|| swept_disk_key.map(|_| "reference_swept_disk_solid"))
        {
            if !Schema::load()?.is_subtype(p.class, "IfcProduct") {
                return Err(invalid(format!(
                    "occurrence '{}'.{field} requires an IFC Product",
                    p.guid
                )));
            }
            if p.node.is_none()
                || p.body.is_none()
                || p.at.is_none()
                || mode == Some(OpeningMode::Reference)
            {
                return Err(invalid(format!(
                    "occurrence '{}'.{field} requires an evaluated native occurrence with an existing Body and placement",
                    p.guid
                )));
            }
        }
        let shape = if let Some(body) = p.body.as_ref() {
            if body.points.iter().any(|point| !point.is_finite()) {
                return Err(ExportError::Geometry(format!(
                    "coordinates for '{}' are not representable in its authored frame",
                    p.guid,
                )));
            }
            if let Some(geometry) =
                whole_materials::prepare(meta, &p.guid, p.class, body, scene.unit)?
            {
                if geometry.wall_axis.is_some() && axis_context.is_none() {
                    axis_context = Some(subcontext(
                        &mut out,
                        ctx.model,
                        "Axis",
                        "Model",
                        ".GRAPH_VIEW.",
                    ));
                }
                let s = ifc::write_layered_body(&mut out, ctx.body, axis_context, &geometry)?;
                Some(Shape {
                    representation: s.representation,
                    item: s.item,
                    face_items: Vec::new(),
                    extra: s.axis.into_iter().collect(),
                })
            } else if mode == Some(OpeningMode::Reference) {
                let sub = *reference_context.get_or_insert_with(|| {
                    subcontext(&mut out, ctx.model, "Reference", "Model", ".MODEL_VIEW.")
                });
                Some(whole::shape_as(&mut out, sub, "Reference", body))
            } else if let Some(node) = p
                .node
                .filter(|_| index >= part_count && !body.faces.is_empty())
            {
                let maps = scene_maps
                    .entry(std::sync::Arc::as_ptr(node.mesh))
                    .or_default();
                if let Some((_, shared)) =
                    maps.iter()
                        .find(|(reference, _): &&(usize, whole::SharedShape)| {
                            plans[*reference].body.as_ref().is_some_and(|previous| {
                                previous.points == body.points
                                    && previous.faces == body.faces
                                    && previous.closed == body.closed
                            })
                        })
                {
                    style_on_shape = false;
                    if has_mapped_types {
                        mapped_bodies.insert(p.guid.as_str(), shared.map);
                    }
                    Some(whole::mapped_body(&mut out, ctx.body, shared))
                } else {
                    let shared = whole::shared_body(&mut out, ctx.body, body);
                    if has_mapped_types {
                        mapped_bodies.insert(p.guid.as_str(), shared.map);
                    }
                    let shape = whole::mapped_body(&mut out, ctx.body, &shared);
                    maps.push((index, shared));
                    Some(shape)
                }
            } else {
                Some(whole::shape(&mut out, ctx.body, body))
            }
        } else {
            if whole_materials::requires_positioned_body(meta, &p.guid) {
                return Err(invalid(format!(
                    "positioned material layers for '{}' require occurrence geometry",
                    p.guid
                )));
            }
            None
        };
        let mut reps = Vec::new();
        if let Some(s) = shape.as_ref() {
            reps.push(s.representation);
            reps.extend(s.extra.iter().copied());
        }
        let mut native_reference = None;
        let mut native_footprint = None;
        if let Some(curves) = native_curves {
            for data in curves {
                let (parent, sub) = match data.identifier {
                    CurveRole::Axis => (ctx.model, &mut axis_context),
                    CurveRole::Reference => (ctx.model, &mut reference_context),
                    CurveRole::FootPrint => (
                        ctx.plan
                            .ok_or_else(|| invalid("FootPrint requires a plan context"))?,
                        &mut footprint_context,
                    ),
                };
                let role = data.identifier;
                let context = *sub.get_or_insert_with(|| {
                    subcontext(
                        &mut out,
                        parent,
                        role.as_str(),
                        role.context_type(),
                        role.target_view(),
                    )
                });
                let merge = match role {
                    CurveRole::Reference if reference_key.is_some() => Some(&mut native_reference),
                    CurveRole::FootPrint if footprint_key.is_some() => Some(&mut native_footprint),
                    _ => None,
                };
                if let Some(merge) = merge {
                    let (_, mut items) =
                        crate::wide_curves::write_items(&mut out, scene.unit, data)?;
                    if role == CurveRole::FootPrint {
                        // Keep each authored native FootPrint group as the
                        // exact same IfcGeometricCurveSet in the merged shape.
                        let set = out.entity("IFCGEOMETRICCURVESET", whole::list(&items));
                        items = vec![set];
                    }
                    // Keep the first native role slot in the PDS and
                    // preserve the prior allocation point for each native
                    // wrapper. Extra reserved IDs remain unreferenced; all
                    // native items and the exact raw item use one wrapper.
                    let representation = out.reserve();
                    let slot = merge.get_or_insert_with(|| {
                        reps.push(representation);
                        NativeCurves {
                            representation,
                            items: Vec::new(),
                        }
                    });
                    slot.items.extend(items);
                } else {
                    reps.push(crate::wide_curves::write(
                        &mut out, context, scene.unit, data,
                    )?);
                }
            }
        }
        let annotation = (annotation_fill_key.is_some() || annotation_text_key.is_some()).then(|| {
            let representation = out.reserve();
            reps.push(representation);
            PendingAnnotation {
                fill_key: annotation_fill_key,
                text_key: annotation_text_key,
                representation,
            }
        });
        let definition = if box_key.is_some()
            || reference_key.is_some()
            || footprint_key.is_some()
            || swept_solid_key.is_some()
            || swept_disk_key.is_some()
            || annotation.is_some()
            || clearance_surfaces.is_some()
        {
            // Keep the existing PDS ID allocation and late raw-record
            // preparation. Only this explicitly annotated PDS is deferred.
            let id = out.reserve();
            pending_shapes.push(PendingShape {
                definition: id,
                representations: std::mem::take(&mut reps),
                box_key,
                reference_key,
                footprint_key,
                annotation,
                swept_solid_key,
                swept_disk_key,
                clearance_surfaces,
                native_reference,
                native_footprint,
                owner: &p.guid,
            });
            Some(id)
        } else {
            (!reps.is_empty()).then(|| {
                out.entity(
                    "IFCPRODUCTDEFINITIONSHAPE",
                    format_args!("$,$,{}", whole::list(&reps)),
                )
            })
        };
        if let Some(aspects) = p
            .data
            .and_then(|object| object.shape_aspects.as_deref())
            .filter(|aspects| !aspects.is_empty())
        {
            let at = format!("occurrence '{}'.shape_aspects", p.guid);
            let owner = definition.ok_or_else(|| {
                invalid(format!("{at} requires an existing IfcProductDefinitionShape"))
            })?;
            let class = occurrence::lookup(p.class)?;
            if !Schema::load()?.is_subtype(class.name, "IfcProduct") {
                return Err(invalid(format!("{at} requires an authored IfcProduct occurrence")));
            }
            for (i, aspect) in aspects.iter().enumerate() {
                shape_aspect_owners.push((aspect.r#ref.as_str(), owner, format!("{at}[{i}].ref")));
            }
        }
        let product = occurrence::write(
            &mut out,
            p.data,
            &p.guid,
            p.node.map(|node| node.name),
            p.at,
            definition,
            IfcLength::model_scale(scene.unit),
        )?;
        let guid = p.guid.as_str();
        by_id.insert(guid, product);
        classes.insert(guid, p.class);
        if occurrence::is_spatial_structure(p.class) {
            if !qualified_by_aggregate.contains(guid) {
                root_spaces.push(product);
            }
        } else {
            definitions.push(product);
        }
        if let Some(s) = &shape {
            authored_shapes.insert(guid, vec![s.representation]);
        } else if !reps.is_empty() {
            authored_shapes.insert(guid, reps);
        }
        if let Some(annotation) = annotation {
            authored_shapes
                .entry(guid)
                .or_default()
                .push(annotation.representation);
        }
        if let Some(node) = p.node {
            if p.data
                .and_then(|m| m.name.as_deref())
                .is_some_and(|name| name != node.name)
            {
                source_name(&mut out, &mut ids, product, node.name);
            }
            source_appearance::write(
                &mut out,
                &mut ids,
                product,
                node.mesh,
                p.body.as_ref(),
                shape.as_ref().filter(|_| style_on_shape).map(|s| s.item),
                shape.as_ref().map_or(&[], |s| s.face_items.as_slice()),
            )?;
            source_appearance::write_analytic_geometry(
                &mut out,
                &mut ids,
                product,
                node.mesh,
                (node.trs, scene.unit),
                p.body.as_ref(),
                shape.as_ref().is_some_and(|s| !s.face_items.is_empty()),
            )?;
            if let Some(path) = node.group.filter(|p| !p.is_empty()) {
                whole::group_path(&mut groups, path, product);
            }
        }
    }
    if !root_spaces.is_empty() {
        aggregate(&mut out, &ids.allocate(), ctx.project, &root_spaces);
    }

    // Zones express authored group membership; no new zones are inferred.
    let mut auto_zone_ids = Vec::new();
    for zone in &meta.zones {
        let id = ids.provided_or_new(&zone.id);
        let zone_record = out.entity(
            "IFCSPATIALZONE",
            format_args!(
                "{},$,{},$,{},$,$,{},{}",
                Quoted(&id),
                whole::optional_text((!zone.name.is_empty()).then_some(zone.name.as_str())),
                whole::optional_text(zone.object_type.as_deref()),
                whole::optional_text(zone.long_name.as_deref()),
                zone.predefined_type.map_or("$", crate::ZoneType::spf_token)
            ),
        );
        definitions.push(zone_record);
        auto_zone_ids.push((id, zone_record));
    }
    for (id, step) in &auto_zone_ids {
        by_id.insert(id, *step);
        classes.insert(id, "IfcSpatialZone");
    }
    for (zone, (_, target)) in meta.zones.iter().zip(&auto_zone_ids) {
        let related = resolve_all(&by_id, &zone.space_ids, "zone membership")?;
        if !related.is_empty() {
            reference(
                &mut out,
                &ids.provided_or_new(&zone.reference_id),
                *target,
                &related,
                None,
                None,
            );
        }
    }

    definitions.extend(whole::write_groups(&mut out, &mut ids, groups));
    whole::declare(&mut out, &mut ids, ctx.project, &definitions);
    whole_semantics::reserve(&mut out, meta, &mut by_id, &mut classes)?;
    let deferred_asset_groups = relations(&mut out, &mut ids, meta, &by_id, &classes)?;
    apertures(&mut out, &mut ids, meta, &by_id, &classes)?;
    crate::projections::write(&mut out, &mut ids, &meta.projections, &by_id)?;
    let deferred_boundaries = boundaries(&mut out, &mut ids, meta, &by_id, &classes, scene.unit)?;
    let deferred_direct_volumes = crate::connections::write_element_connections(
        &mut out,
        &mut ids,
        &meta.element_connections,
        &by_id,
        scene.unit,
    )?;
    crate::connections::write_path_connections(
        &mut out,
        &mut ids,
        &meta.path_connections,
        &by_id,
        scene.unit,
    )?;
    let deferred_realizing_volumes = crate::connections::write_realizing_element_connections(
        &mut out,
        &mut ids,
        &meta.realizing_element_connections,
        &by_id,
        scene.unit,
    )?;
    let deferred_interferences = crate::connections::write_element_interferences(
        &mut out,
        &mut ids,
        &meta.element_interferences,
        &by_id,
        scene.unit,
    )?;
    let deferred_flow_controls = crate::connections::write_flow_controls(
        &mut out,
        &mut ids,
        &meta.flow_control_connections,
        &by_id,
    )?;
    for layer in &meta.presentation_layers {
        let mut assigned = Vec::new();
        for id in &layer.product_ids {
            let shapes = authored_shapes.get(id.as_str()).ok_or_else(|| {
                invalid(format!(
                    "presentation layer '{}': no shape for '{id}'",
                    layer.name
                ))
            })?;
            assigned.extend_from_slice(shapes);
        }
        out.entity(
            "IFCPRESENTATIONLAYERASSIGNMENT",
            format_args!(
                "{},{},{},{}",
                Quoted(&layer.name),
                whole::optional_text(layer.description.as_deref()),
                whole::list(&assigned),
                whole::optional_text(layer.identifier.as_deref())
            ),
        );
    }
    let mut records =
        crate::schema_records::prepare(&mut out, &mut ids, &meta.ifc_records, &by_id, &classes)?;
    for (key, owner, at) in shape_aspect_owners {
        records.bind_shape_aspect_owner(
            key,
            ShapeAspectOwner::ProductDefinitionShape(owner),
            &at,
        )?;
    }
    for boundary in deferred_boundaries {
        let conn = records.authored_space_boundary_connection(
            boundary.key,
            &boundary.at,
            boundary.kind,
            boundary.level,
            boundary.standalone,
            IfcLength::for_model(scene.unit),
        )?;
        out.entity_at(
            boundary.id,
            boundary.entity,
            format_args!("{},{conn},{}", boundary.prefix, boundary.suffix),
        );
    }
    crate::connections::write_deferred_element_connection_volumes(
        &mut out,
        &records,
        deferred_direct_volumes,
    )?;
    crate::connections::write_deferred_realizing_connection_volumes(
        &mut out,
        &records,
        deferred_realizing_volumes,
    )?;
    crate::connections::write_deferred_interference_volumes(
        &mut out,
        &records,
        deferred_interferences,
    )?;
    crate::connections::write_deferred_flow_controls(&mut out, &records, deferred_flow_controls)?;
    write_performance_history_assignments(&mut out, &mut ids, meta, &records)?;
    write_task_assignments(&mut out, &mut ids, meta, &records)?;
    write_factored_group_assignments(&mut out, &mut ids, meta, &records)?;
    write_asset_groups(&mut out, &mut ids, deferred_asset_groups, &records)?;
    write_structural_member_connections(&mut out, &mut ids, meta, &records)?;
    write_objective_associations(&mut out, &mut ids, meta, &records)?;
    records.validate_native_type_bindings(&meta.types, &meta.objects)?;
    write_shape_attachments(
        &mut out,
        ctx,
        reference_context,
        footprint_context,
        pending_shapes,
        &records,
        IfcLength::for_model(scene.unit),
    )?;
    let materials = whole_materials::write(
        &mut out,
        &mut ids,
        meta,
        scene.unit,
        whole_materials::ExistingUnits::from_project(ctx, scene.unit),
        &records,
    )?;
    whole_semantics::write(
        &mut out,
        &mut ids,
        meta,
        whole_semantics::SemanticContext {
            ifc: ctx,
            unit: scene.unit,
            mapped_bodies: &mapped_bodies,
        },
        &mut records,
        materials,
    )?;
    crate::wide_references::write(&mut out, &mut ids, &meta.references, &by_id)?;
    records.write(&mut out)?;
    Ok(out.finish().into_bytes())
}

fn write_shape_attachments(
    out: &mut Writer,
    ctx: whole::Context,
    mut reference_context: Option<Id>,
    mut footprint_context: Option<Id>,
    pending: Vec<PendingShape<'_>>,
    records: &PreparedRecords<'_, '_>,
    project_length: IfcLength,
) -> Result<(), ExportError> {
    let mut box_context = None;
    let mut clearance_context = None;
    let mut annotation_context = None;
    for mut item in pending {
        if let Some(key) = item.box_key {
            let path = format!("occurrence '{}'.bounding_box.ref", item.owner);
            let geometry = records.bounding_box(key, &path)?;
            let context = *box_context
                .get_or_insert_with(|| subcontext(out, ctx.model, "Box", "Model", ".MODEL_VIEW."));
            item.representations.push(out.entity(
                "IFCSHAPEREPRESENTATION",
                format_args!("{context},'Box','BoundingBox',({geometry})"),
            ));
        }
        if let Some(key) = item.reference_key {
            let path = format!("occurrence '{}'.reference_polyline", item.owner);
            let geometry = records.reference_polyline(key, &path)?;
            let role = CurveRole::Reference;
            let context = attached_reference_context(out, ctx.model, &mut reference_context);
            write_curve_attachment(
                out,
                context,
                role,
                "Curve3D",
                geometry,
                item.native_reference,
                &mut item.representations,
            );
        }
        if let Some(key) = item.footprint_key {
            let path = format!("occurrence '{}'.footprint_polyline", item.owner);
            let curve = records.footprint_polyline(key, &path, project_length)?;
            let role = CurveRole::FootPrint;
            let plan = ctx
                .plan
                .ok_or_else(|| invalid("FootPrint requires a plan context"))?;
            let context = *footprint_context.get_or_insert_with(|| {
                subcontext(
                    out,
                    plan,
                    role.as_str(),
                    role.context_type(),
                    role.target_view(),
                )
            });
            let geometry = match curve {
                FootprintCurve::Direct(id) => id,
                FootprintCurve::IndexedSegments(id) => {
                    out.entity("IFCGEOMETRICCURVESET", format_args!("({id})"))
                }
            };
            write_curve_attachment(
                out,
                context,
                role,
                "GeometricCurveSet",
                geometry,
                item.native_footprint,
                &mut item.representations,
            );
        }
        if let Some(key) = item.swept_solid_key {
            let path = format!("occurrence '{}'.reference_swept_solid", item.owner);
            let (geometry, representation_type) = records
                .reference_swept_solid_in_units(key, &path, project_length)?
                .geometry_and_type();
            let context = attached_reference_context(out, ctx.model, &mut reference_context);
            // A solid is a separate representation from any Reference
            // curves. The author supplies the item and all its coordinates.
            item.representations.push(out.entity(
                "IFCSHAPEREPRESENTATION",
                format_args!("{context},'Reference','{representation_type}',({geometry})"),
            ));
        }
        if let Some(key) = item.swept_disk_key {
            let path = format!("occurrence '{}'.reference_swept_disk_solid", item.owner);
            let geometry = records.reference_swept_disk_solid(key, &path, project_length)?;
            let context = attached_reference_context(out, ctx.model, &mut reference_context);
            item.representations.push(out.entity(
                "IFCSHAPEREPRESENTATION",
                format_args!("{context},'Reference','AdvancedSweptSolid',({geometry})"),
            ));
        }
        if let Some(annotation) = item.annotation {
            let mut items = Vec::with_capacity(2);
            if let Some(key) = annotation.fill_key {
                let path = format!("occurrence '{}'.annotation_fill_area_ref", item.owner);
                items.push(records.annotation_fill_area(key, &path, project_length)?);
            }
            if let Some(key) = annotation.text_key {
                let path = format!("occurrence '{}'.annotation_text_ref", item.owner);
                items.push(records.annotation_text(key, &path)?);
            }
            let plan = ctx
                .plan
                .ok_or_else(|| invalid("Annotation requires a plan context"))?;
            let context = *annotation_context
                .get_or_insert_with(|| subcontext(out, plan, "Annotation", "Plan", ".PLAN_VIEW."));
            out.entity_at(
                annotation.representation,
                "IFCSHAPEREPRESENTATION",
                format_args!("{context},'Annotation','Annotation2D',{}", whole::list(&items)),
            );
        }
        if let Some(surfaces) = item.clearance_surfaces {
            let mut items = Vec::with_capacity(surfaces.len());
            for (i, surface) in surfaces.iter().enumerate() {
                let path = format!("occurrence '{}'.clearance_surfaces[{i}].ref", item.owner);
                items.push(records.clearance_plane_surface(&surface.r#ref, &path)?);
            }
            let context = *clearance_context.get_or_insert_with(|| {
                subcontext(out, ctx.model, "Clearance", "Model", ".MODEL_VIEW.")
            });
            item.representations.push(out.entity(
                "IFCSHAPEREPRESENTATION",
                format_args!("{context},'Clearance','Surface3D',{}", whole::list(&items)),
            ));
        }
        out.entity_at(
            item.definition,
            "IFCPRODUCTDEFINITIONSHAPE",
            format_args!("$,$,{}", whole::list(&item.representations)),
        );
    }
    Ok(())
}

fn attached_reference_context(out: &mut Writer, model: Id, current: &mut Option<Id>) -> Id {
    let role = CurveRole::Reference;
    *current.get_or_insert_with(|| {
        subcontext(
            out,
            model,
            role.as_str(),
            role.context_type(),
            role.target_view(),
        )
    })
}

fn write_curve_attachment(
    out: &mut Writer,
    context: Id,
    role: CurveRole,
    kind: &str,
    geometry: Id,
    native: Option<NativeCurves>,
    representations: &mut Vec<Id>,
) {
    let role = Quoted(role.as_str());
    let kind = Quoted(kind);
    if let Some(mut slot) = native {
        slot.items.push(geometry);
        out.entity_at(
            slot.representation,
            "IFCSHAPEREPRESENTATION",
            format_args!("{context},{role},{kind},{}", whole::list(&slot.items)),
        );
    } else {
        representations.push(out.entity(
            "IFCSHAPEREPRESENTATION",
            format_args!("{context},{role},{kind},({geometry})"),
        ));
    }
}

fn source_name(out: &mut Writer, ids: &mut Ids, product: Id, name: &str) {
    let value = out.entity(
        "IFCPROPERTYSINGLEVALUE",
        format_args!("'SourceOccurrenceName',$,IFCTEXT({}),$", Quoted(name)),
    );
    crate::materials::occurrence_pset(
        out,
        "ScultaSourceIdentity",
        &ids.allocate(),
        &ids.allocate(),
        product,
        &[value],
    );
}

fn plan<'s, 'd>(
    ids: &mut Ids,
    unit: Unit,
    node: Option<&'s SceneExportNode<'s>>,
    data: Option<&'d ObjectData>,
    mut body: Option<SceneBody>,
) -> ModelObject<'s, 'd> {
    let source_origin = body.as_ref().map(|b| b.origin).unwrap_or_else(|| {
        node.map_or(Vec3::ZERO, |n| {
            Vec3::from_array(n.trs.translation) * IfcLength::model_scale(unit)
        })
    });
    let world = data.and_then(|m| m.placement.as_ref()).map_or(
        LocalFrame {
            origin: source_origin,
            ..zero()
        },
        |m| LocalFrame::from_metadata(m, unit),
    );
    if let Some(b) = body.as_mut() {
        if world.origin != b.origin || world.yaw != 0.0 {
            for p in &mut b.points {
                *p = world.inverse_apply(*p + b.origin);
            }
            b.origin = world.origin;
        }
    }
    ModelObject {
        guid: data
            .and_then(|m| m.id.as_deref())
            .map_or_else(|| ids.allocate(), str::to_owned),
        class: data
            .and_then(|m| m.ifc_class.as_deref())
            .unwrap_or("IfcBuildingElementProxy"),
        data,
        node,
        body,
        world,
        at: None,
    }
}

fn include_raw_room_aggregates<'a>(
    records: &'a [AuthoredRecord],
    plans: &[ModelObject<'_, '_>],
    indices: &BTreeMap<String, usize>,
    qualified: &mut BTreeSet<&'a str>,
) -> Result<(), ExportError> {
    let has_authored_class = |id: &str, class| {
        indices.get(id).is_some_and(|&i| {
            let plan = &plans[i];
            plan.class == class && plan.data.and_then(|d| d.id.as_deref()) == Some(id)
        })
    };
    for (i, record) in records.iter().enumerate() {
        if record.entity != "IfcRelAggregates" {
            continue;
        }
        let parent = record
            .fields
            .get("RelatingObject")
            .and_then(authored_reference_alias);
        if !parent.is_some_and(|id| has_authored_class(id, "IfcBuildingStorey")) {
            continue;
        }
        // The raw writer retains responsibility for field syntax, types, and references.
        let Some(members) = record
            .fields
            .get("RelatedObjects")
            .and_then(Value::as_array)
        else {
            continue;
        };
        let mut this_record = BTreeSet::new();
        for (j, child) in members.iter().enumerate() {
            if let Some(room) =
                authored_reference_alias(child).filter(|id| has_authored_class(id, "IfcSpace"))
            {
                if this_record.insert(room) && qualified.contains(room) {
                    return Err(invalid(format!(
                        "ifc_records[{i}] (IfcRelAggregates).fields.RelatedObjects[{j}]: room '{room}' already has an authored aggregate (IfcObjectDefinition.Decomposes allows at most one)"
                    )));
                }
            }
        }
        qualified.extend(this_record);
    }
    Ok(())
}

fn add_parent(
    parents: &mut [Option<usize>],
    indices: &BTreeMap<String, usize>,
    child: &str,
    parent: &str,
) {
    if let (Some(&c), Some(&p)) = (indices.get(child), indices.get(parent)) {
        // All authored relations are still written. Only one can be the
        // coordinate frame: assembly or host takes precedence over containment.
        parents[c] = Some(p);
    }
}

fn check_cycles(parents: &[Option<usize>]) -> Result<(), ExportError> {
    let mut done = vec![false; parents.len()];
    let mut visiting = vec![false; parents.len()];
    for i in 0..parents.len() {
        let mut path = Vec::new();
        let mut key = Some(i);
        while let Some(k) = key {
            if done[k] {
                break;
            }
            if visiting[k] {
                return Err(invalid("cycle in authored placement relationships"));
            }
            visiting[k] = true;
            path.push(k);
            key = parents[k];
        }
        for k in path {
            done[k] = true;
            visiting[k] = false;
        }
    }
    Ok(())
}

fn frame_axes(out: &mut Writer, frame: LocalFrame) -> Id {
    if frame.yaw == 0.0 {
        return whole::axes(out, frame.origin.to_array());
    }
    let [x, y, z] = frame.origin.to_array();
    let xyz = out.entity(
        "IFCCARTESIANPOINT",
        format_args!("({},{},{})", Real(x), Real(y), Real(z)),
    );
    let z_dir = out.entity("IFCDIRECTION", "(0.0,0.0,1.0)");
    let (sin, cos) = frame.yaw.sin_cos();
    let x_dir = out.entity(
        "IFCDIRECTION",
        format_args!("({},{},0.0)", Real(cos), Real(sin)),
    );
    out.entity("IFCAXIS2PLACEMENT3D", format_args!("{xyz},{z_dir},{x_dir}"))
}

fn port_frame_axes(
    out: &mut Writer,
    frame: &PortFrameData,
    unit: Unit,
    guid: &str,
) -> Result<Id, ExportError> {
    let origin = frame.origin.map(|c| c * IfcLength::model_scale(unit));
    if origin.iter().any(|c| !c.is_finite()) {
        return Err(ExportError::Geometry(format!(
            "port '{guid}'.port_frame origin is not representable in project units"
        )));
    }
    let directions = frame
        .directions()
        .map_err(|why| invalid(format!("port '{guid}'.port_frame: {why}")))?;
    let Some((axis, reference)) = directions else {
        return Ok(whole::axes(out, origin));
    };
    let [x, y, z] = origin;
    let location = out.entity(
        "IFCCARTESIANPOINT",
        format_args!("({},{},{})", Real(x), Real(y), Real(z)),
    );
    let [x, y, z] = axis;
    let axis = out.entity(
        "IFCDIRECTION",
        format_args!("({},{},{})", Real(x), Real(y), Real(z)),
    );
    let [x, y, z] = reference;
    let reference = out.entity(
        "IFCDIRECTION",
        format_args!("({},{},{})", Real(x), Real(y), Real(z)),
    );
    Ok(out.entity(
        "IFCAXIS2PLACEMENT3D",
        format_args!("{location},{axis},{reference}"),
    ))
}

fn subcontext(
    out: &mut Writer,
    parent: Id,
    label: &str,
    context_type: &str,
    view: &'static str,
) -> Id {
    out.entity(
        "IFCGEOMETRICREPRESENTATIONSUBCONTEXT",
        format_args!(
            "{},{},*,*,*,*,{parent},$,{view},$",
            Quoted(label),
            Quoted(context_type)
        ),
    )
}

fn resolve(index: &BTreeMap<&str, Id>, id: &str, field: &str) -> Result<Id, ExportError> {
    index
        .get(id)
        .copied()
        .ok_or_else(|| invalid(format!("{field}: no emitted record for '{id}'")))
}

fn resolve_all(
    index: &BTreeMap<&str, Id>,
    ids: &[String],
    field: &str,
) -> Result<Vec<Id>, ExportError> {
    ids.iter().map(|id| resolve(index, id, field)).collect()
}

fn aggregate(out: &mut Writer, guid: &str, relating: Id, related: &[Id]) {
    out.entity(
        "IFCRELAGGREGATES",
        format_args!("{},$,$,$,{relating},{}", Quoted(guid), whole::list(related)),
    );
}

fn reference(
    out: &mut Writer,
    guid: &str,
    relating: Id,
    related: &[Id],
    name: Option<&str>,
    description: Option<&str>,
) {
    out.entity(
        "IFCRELREFERENCEDINSPATIALSTRUCTURE",
        format_args!(
            "{},$,{},{},{},{relating}",
            Quoted(guid),
            whole::optional_text(name),
            whole::optional_text(description),
            whole::list(related),
        ),
    );
}

fn validate_native_zone_groups(
    meta: &ModelData,
    classes: &BTreeMap<&str, &str>,
) -> Result<(), ExportError> {
    let mut zone_children: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (index, relation) in meta.relationships.iter().enumerate() {
        let group = relation.relating_id.as_str();
        if relation.kind != RelationshipKind::Groups || classes.get(group) != Some(&"IfcZone") {
            continue;
        }
        for (member_index, member) in relation.related_ids.iter().enumerate() {
            match classes.get(member.as_str()).copied().unwrap_or("") {
                "IfcSpace" | "IfcSpatialZone" => {}
                "IfcZone" => {
                    zone_children.entry(group).or_default().insert(member);
                }
                class => {
                    return Err(invalid(format!(
                        "relationships[{index}].related_ids[{member_index}]: '{member}' is {class}; IfcZone.WR1 requires IfcSpace, IfcZone or IfcSpatialZone"
                    )));
                }
            }
        }
    }

    // Grouping is not a spatial hierarchy. Several zones may share the same
    // child. Detect only cycles, as specified by the published application rule.
    let mut complete = BTreeSet::new();
    for group in zone_children.keys().copied() {
        let mut active = BTreeSet::new();
        let mut visit = vec![(group, false)];
        while let Some((id, exiting)) = visit.pop() {
            if exiting {
                active.remove(id);
                complete.insert(id);
            } else if !complete.contains(id) {
                if !active.insert(id) {
                    return Err(invalid(format!(
                        "IfcZone grouping contains a cycle at '{id}'"
                    )));
                }
                visit.push((id, true));
                if let Some(children) = zone_children.get(id) {
                    visit.extend(children.iter().rev().map(|&child| (child, false)));
                }
            }
        }
    }
    Ok(())
}

fn validate_grid_positioning_dependency(
    row: &crate::model_data::RelationshipData,
    classes: &BTreeMap<&str, &str>,
    index: usize,
) -> Result<(), ExportError> {
    let at = format!("relationships[{index}]");
    if !classes
        .get(row.relating_id.as_str())
        .is_some_and(|class| class.eq_ignore_ascii_case("IfcGrid"))
    {
        return Err(invalid(format!(
            "{at}.relating_id requires an authored IfcGrid occurrence; got '{}'",
            row.relating_id
        )));
    }
    let schema = Schema::load()?;
    for (i, id) in row.related_ids.iter().enumerate() {
        let class = classes.get(id.as_str()).copied().unwrap_or("");
        if !occurrence::lookup(class).is_ok_and(|class| schema.is_subtype(class.name, "IfcProduct"))
        {
            return Err(invalid(format!(
                "{at}.related_ids[{i}] requires an authored IfcProduct occurrence; got '{id}' of type '{class}'"
            )));
        }
    }
    Ok(())
}

struct DeferredAssetGroup<'data> {
    index: usize,
    row: &'data RelationshipData,
}

fn relations<'data>(
    out: &mut Writer,
    ids: &mut Ids,
    meta: &'data ModelData,
    by_id: &BTreeMap<&str, Id>,
    classes: &BTreeMap<&str, &str>,
) -> Result<Vec<DeferredAssetGroup<'data>>, ExportError> {
    validate_native_zone_groups(meta, classes)?;
    let authored_assets = meta.authored_asset_ids();
    let mut deferred_assets = Vec::new();
    for (index, r) in meta.relationships.iter().enumerate() {
        if r.kind == RelationshipKind::Groups && authored_assets.contains(r.relating_id.as_str()) {
            deferred_assets.push(DeferredAssetGroup { index, row: r });
            continue;
        }
        if matches!(
            r.kind,
            RelationshipKind::AssignsHistoryToEquipment
                | RelationshipKind::AssignsHistoryToSpaces
                | RelationshipKind::AssignsProductsToTask
                | RelationshipKind::GroupsByFactor
                | RelationshipKind::ConnectsStructuralMemberToPoint
                | RelationshipKind::ConnectsStructuralMemberToCurve
        ) {
            continue;
        }
        if r.kind == RelationshipKind::PositionsProductsByGrid {
            validate_grid_positioning_dependency(r, classes, index)?;
        }
        if r.kind == RelationshipKind::AssignsToProduct {
            validate_product_view_assignment(r, classes, index)?;
        }
        let parent = resolve(by_id, &r.relating_id, "relationship source")?;
        let children = resolve_all(by_id, &r.related_ids, "relationship targets")?;
        let guid = r.id.clone().unwrap_or_else(|| ids.allocate());
        let child_list = whole::list(&children);
        let parent_class = classes.get(r.relating_id.as_str()).copied().unwrap_or("");
        if matches!(
            r.kind,
            RelationshipKind::Contains | RelationshipKind::References
        ) && !occurrence::is_spatial(parent_class)
        {
            return Err(invalid(format!(
                "relationship '{guid}' requires an IfcSpatialElement parent, got '{parent_class}'"
            )));
        }
        if r.kind == RelationshipKind::Groups
            && !occurrence::lookup(parent_class).is_ok_and(occurrence::Class::is_group)
        {
            return Err(invalid(format!(
                "relationship '{guid}' requires an IfcGroup parent, got '{parent_class}'"
            )));
        }
        if r.kind == RelationshipKind::AssignsSystemsToPort && parent_class != "IfcDistributionPort"
        {
            return Err(invalid(format!(
                "relationship '{guid}' assigns_systems_to_port requires an IfcDistributionPort relating_id, got '{parent_class}'"
            )));
        }
        for id in &r.related_ids {
            let class = classes.get(id.as_str()).copied().unwrap_or("");
            let product = occurrence::lookup(class).is_ok_and(|c| !c.is_group());
            let spatial_structure = occurrence::is_spatial_structure(class);
            let group = occurrence::lookup(class).is_ok_and(occurrence::Class::is_group);
            let allowed = match r.kind {
                RelationshipKind::Aggregates if spatial_structure => {
                    parent_class == "IfcProject" || occurrence::is_spatial_structure(parent_class)
                }
                RelationshipKind::Aggregates => class != "IfcProject",
                RelationshipKind::Contains => product && !spatial_structure,
                RelationshipKind::References => {
                    (group || product) && (!spatial_structure || class == "IfcSpace")
                }
                RelationshipKind::Groups
                | RelationshipKind::Nests
                | RelationshipKind::PositionsProductsByGrid
                | RelationshipKind::AssignsToProduct => true,
                RelationshipKind::AssignsSystemsToPort => {
                    if !matches!(class, "IfcDistributionSystem" | "IfcDistributionCircuit") {
                        return Err(invalid(format!(
                            "relationship '{guid}' assigns_systems_to_port requires an IfcDistributionSystem or IfcDistributionCircuit related_id, got '{id}' of type '{class}'"
                        )));
                    }
                    true
                }
                // Exact host and related classes were validated on authored
                // objects before resolving their emitted STEP identities.
                RelationshipKind::AdheresTo => class == "IfcSurfaceFeature",
                RelationshipKind::AssignsHistoryToEquipment
                | RelationshipKind::AssignsHistoryToSpaces
                | RelationshipKind::AssignsProductsToTask
                | RelationshipKind::GroupsByFactor
                | RelationshipKind::ConnectsStructuralMemberToPoint
                | RelationshipKind::ConnectsStructuralMemberToCurve => {
                    unreachable!("relationship resolves after raw record reservation")
                }
            };
            if !allowed {
                return Err(invalid(format!(
                    "relationship '{guid}' cannot encode {:?} target '{id}' of type '{class}'",
                    r.kind,
                )));
            }
        }
        match r.kind {
            RelationshipKind::Aggregates => aggregate(out, &guid, parent, &children),
            RelationshipKind::Contains => {
                out.entity(
                    "IFCRELCONTAINEDINSPATIALSTRUCTURE",
                    format_args!(
                        "{},$,{},{},{child_list},{parent}",
                        Quoted(&guid),
                        whole::optional_text(r.name.as_deref()),
                        whole::optional_text(r.description.as_deref()),
                    ),
                );
            }
            RelationshipKind::References => reference(
                out,
                &guid,
                parent,
                &children,
                r.name.as_deref(),
                r.description.as_deref(),
            ),
            RelationshipKind::Groups => group_assignment(out, &guid, parent, &child_list),
            RelationshipKind::AssignsSystemsToPort | RelationshipKind::AssignsToProduct => {
                out.entity(
                    "IFCRELASSIGNSTOPRODUCT",
                    format_args!("{},$,$,$,{child_list},$,{parent}", Quoted(&guid)),
                );
            }
            RelationshipKind::Nests => {
                out.entity(
                    "IFCRELNESTS",
                    format_args!("{},$,$,$,{parent},{child_list}", Quoted(&guid)),
                );
            }
            RelationshipKind::AdheresTo => {
                out.entity(
                    "IFCRELADHERESTOELEMENT",
                    format_args!("{},$,$,$,{parent},{child_list}", Quoted(&guid)),
                );
            }
            RelationshipKind::PositionsProductsByGrid => {
                out.entity(
                    "IFCRELPOSITIONS",
                    format_args!("{},$,$,$,{parent},{child_list}", Quoted(&guid)),
                );
            }
            RelationshipKind::AssignsHistoryToEquipment
            | RelationshipKind::AssignsHistoryToSpaces
            | RelationshipKind::AssignsProductsToTask
            | RelationshipKind::GroupsByFactor
            | RelationshipKind::ConnectsStructuralMemberToPoint
            | RelationshipKind::ConnectsStructuralMemberToCurve => {
                unreachable!("relationship resolves after raw record reservation")
            }
        }
    }
    Ok(deferred_assets)
}

fn group_assignment(out: &mut Writer, guid: &str, group: Id, child_list: &str) {
    out.entity(
        "IFCRELASSIGNSTOGROUP",
        format_args!("{},$,$,$,{child_list},$,{group}", Quoted(guid)),
    );
}

/// Resolve the exact authored IfcAsset only after schema-record handles exist.
/// Other groups keep the existing native emission path.
fn write_asset_groups(
    out: &mut Writer,
    ids: &mut Ids,
    deferred: Vec<DeferredAssetGroup<'_>>,
    records: &PreparedRecords<'_, '_>,
) -> Result<(), ExportError> {
    if deferred.is_empty() {
        return Ok(());
    }
    let schema = Schema::load()?;
    for DeferredAssetGroup { index, row } in deferred {
        let at = format!("relationships[{index}]");
        let group = records.entity_reference(
            &row.relating_id,
            "IfcAsset",
            &format!("{at}.relating_id"),
        )?;
        let members = row
            .related_ids
            .iter()
            .enumerate()
            .map(|(i, id)| {
                let field = format!("{at}.related_ids[{i}]");
                let class = records.native_classes().get(id.as_str()).copied().unwrap_or("");
                if !schema.is_subtype(class, "IfcObjectDefinition") {
                    return Err(invalid(format!(
                        "{field}: '{id}' has class '{class}'; requires an existing authored native IfcObjectDefinition"
                    )));
                }
                resolve(records.native_ids(), id, &field)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let guid = row.id.clone().unwrap_or_else(|| ids.allocate());
        group_assignment(out, &guid, group, &whole::list(&members));
    }
    Ok(())
}

fn validate_product_view_assignment(
    relation: &crate::model_data::RelationshipData,
    classes: &BTreeMap<&str, &str>,
    index: usize,
) -> Result<(), ExportError> {
    let schema = Schema::load()?;
    let at = format!("relationships[{index}]");
    let parent = relation.relating_id.as_str();
    let class = classes.get(parent).copied().unwrap_or("");
    if !schema.is_subtype(class, "IfcProduct") && !schema.is_subtype(class, "IfcTypeProduct") {
        return Err(invalid(format!(
            "{at}.relating_id: '{parent}' has class '{class}'; requires an authored IfcProduct or IfcTypeProduct"
        )));
    }
    for (i, child) in relation.related_ids.iter().enumerate() {
        let class = classes.get(child.as_str()).copied().unwrap_or("");
        if !schema.is_subtype(class, "IfcProduct") {
            return Err(invalid(format!(
                "{at}.related_ids[{i}]: '{child}' has class '{class}'; requires an authored IfcProduct occurrence"
            )));
        }
    }
    Ok(())
}

/// Resolve a distinct authored weighted assignment after native and raw
/// GlobalIds are available. Plain groups never go through this writer.
fn write_factored_group_assignments(
    out: &mut Writer,
    ids: &mut Ids,
    meta: &ModelData,
    records: &PreparedRecords<'_, '_>,
) -> Result<(), ExportError> {
    for (index, row) in meta.relationships.iter().enumerate() {
        if row.kind != RelationshipKind::GroupsByFactor {
            continue;
        }
        let at = format!("relationships[{index}]");
        let factor = row.factor.as_ref().ok_or_else(|| {
            invalid(format!("{at}: groups_by_factor requires one explicit factor"))
        })?;
        let group = records.entity_reference(
            &row.relating_id,
            "IfcGroup",
            &format!("{at}.relating_id"),
        )?;
        let members = row
            .related_ids
            .iter()
            .enumerate()
            .map(|(i, id)| {
                records.entity_reference(
                    id,
                    "IfcObjectDefinition",
                    &format!("{at}.related_ids[{i}]"),
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        let guid = row.id.clone().unwrap_or_else(|| ids.allocate());
        out.entity(
            "IFCRELASSIGNSTOGROUPBYFACTOR",
            format_args!(
                "{},$,$,$,{},$,{group},{}",
                Quoted(&guid),
                whole::list(&members),
                factor.step()
            ),
        );
    }
    Ok(())
}

/// Link an authored curve member to the requested authored connection.
/// Do not create analytical objects or conditions to complete the graph.
fn write_structural_member_connections(
    out: &mut Writer,
    ids: &mut Ids,
    meta: &ModelData,
    records: &PreparedRecords<'_, '_>,
) -> Result<(), ExportError> {
    for (i, row) in meta.relationships.iter().enumerate() {
        let Some(class) = row.kind.structural_connection_class() else {
            continue;
        };
        let at = format!("relationships[{i}]");
        let [connection_id] = row.related_ids.as_slice() else {
            return Err(invalid(format!(
                "{at}.related_ids: supply exactly one authored {class} GlobalId"
            )));
        };
        let member = records.entity_reference(
            &row.relating_id,
            "IfcStructuralCurveMember",
            &format!("{at}.relating_id"),
        )?;
        let connection =
            records.entity_reference(connection_id, class, &format!("{at}.related_ids[0]"))?;
        let condition = row
            .applied_condition_ref
            .as_ref()
            .map(|reference| {
                records.entity_reference(
                    &reference.ref_key,
                    "IfcBoundaryNodeCondition",
                    &format!("{at}.applied_condition_ref"),
                )
            })
            .transpose()?;
        let frame = row
            .condition_coordinate_system_ref
            .as_ref()
            .map(|reference| {
                records.point_condition_frame(
                    &reference.ref_key,
                    &format!("{at}.condition_coordinate_system_ref"),
                )
            })
            .transpose()?;
        let guid = row.id.clone().unwrap_or_else(|| ids.allocate());
        let length = row
            .supported_length
            .as_ref()
            .map_or("$", crate::model_data::SupportedLength::step);
        out.entity(
            "IFCRELCONNECTSSTRUCTURALMEMBER",
            format_args!(
                "{},$,$,$,{member},{connection},{},$,{length},{}",
                Quoted(&guid),
                whole::optional_id(condition),
                whole::optional_id(frame),
            ),
        );
    }
    Ok(())
}

/// Attach an authored qualitative objective to the selected native products.
fn write_objective_associations(
    out: &mut Writer,
    ids: &mut Ids,
    meta: &ModelData,
    records: &PreparedRecords<'_, '_>,
) -> Result<(), ExportError> {
    let Some(rows) = meta.objective_associations.as_deref() else {
        return Ok(());
    };
    if rows.is_empty() {
        return Ok(());
    }
    let schema = Schema::load()?;
    for (i, row) in rows.iter().enumerate() {
        let at = format!("objective_associations[{i}]");
        let objective = records.entity_reference(
            &row.objective_ref.r#ref,
            "IfcObjective",
            &format!("{at}.objective_ref.ref"),
        )?;
        let related = row
            .related_ids
            .iter()
            .enumerate()
            .map(|(index, id)| {
                let field = format!("{at}.related_ids[{index}]");
                let class = records.native_classes().get(id.as_str()).copied().unwrap_or("");
                if !schema.is_subtype(class, "IfcProduct") {
                    return Err(invalid(format!(
                        "{field} requires an existing authored native IfcProduct; got '{id}' of type '{class}'"
                    )));
                }
                resolve(records.native_ids(), id, &field)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let guid = row.id.clone().unwrap_or_else(|| ids.allocate());
        out.entity(
            "IFCRELASSOCIATESCONSTRAINT",
            format_args!(
                "{},$,{},{},{},{},{objective}",
                Quoted(&guid),
                whole::optional_text(row.name.as_deref()),
                whole::optional_text(row.description.as_deref()),
                whole::list(&related),
                whole::optional_text(row.intent.as_deref()),
            ),
        );
    }
    Ok(())
}

/// Link already-authored tasks and native products once their IFC handles
/// are reserved. Neither the work task nor the product graph is constructed here.
fn write_task_assignments(
    out: &mut Writer,
    ids: &mut Ids,
    meta: &ModelData,
    records: &PreparedRecords<'_, '_>,
) -> Result<(), ExportError> {
    for (i, row) in meta.relationships.iter().enumerate() {
        if row.kind != RelationshipKind::AssignsProductsToTask {
            continue;
        }
        let at = format!("relationships[{i}]");
        let task = records.entity_reference(
            &row.relating_id,
            "IfcTask",
            &format!("{at}.relating_id"),
        )?;
        let products = row
            .related_ids
            .iter()
            .enumerate()
            .map(|(index, id)| {
                records.entity_reference(
                    id,
                    "IfcProduct",
                    &format!("{at}.related_ids[{index}]"),
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        let measure = row
            .quantity_in_process_ref
            .as_ref()
            .map(|reference| {
                records.authored_task_quantity(
                    &reference.ref_key,
                    &format!("{at}.quantity_in_process_ref"),
                )
            })
            .transpose()?;
        let guid = row.id.clone().unwrap_or_else(|| ids.allocate());
        out.entity(
            "IFCRELASSIGNSTOPROCESS",
            format_args!(
                "{},$,{},$,{},$,{task},{}",
                Quoted(&guid),
                whole::optional_text(row.operation.as_deref()),
                whole::list(&products),
                whole::optional_id(measure),
            ),
        );
    }
    Ok(())
}

// The history lives in authored schema records. Resolve its existing handle
// after reservation, without changing how unrelated native or raw rows write.
fn write_performance_history_assignments(
    out: &mut Writer,
    ids: &mut Ids,
    meta: &ModelData,
    records: &PreparedRecords<'_, '_>,
) -> Result<(), ExportError> {
    for (i, row) in meta.relationships.iter().enumerate() {
        let Some(target_class) = row.kind.performance_history_target_class() else {
            continue;
        };
        let at = format!("relationships[{i}]");
        let history = records.entity_reference(
            &row.relating_id,
            "IfcPerformanceHistory",
            &format!("{at}.relating_id"),
        )?;
        let targets = row
            .related_ids
            .iter()
            .enumerate()
            .map(|(index, id)| {
                records.entity_reference(
                    id,
                    target_class,
                    &format!("{at}.related_ids[{index}]"),
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        let guid = row.id.clone().unwrap_or_else(|| ids.allocate());
        out.entity(
            "IFCRELASSIGNSTOCONTROL",
            format_args!("{},$,$,$,{},$,{history}", Quoted(&guid), whole::list(&targets)),
        );
    }
    Ok(())
}

fn apertures(
    out: &mut Writer,
    ids: &mut Ids,
    meta: &ModelData,
    by_id: &BTreeMap<&str, Id>,
    classes: &BTreeMap<&str, &str>,
) -> Result<(), ExportError> {
    for (&id, &class) in classes {
        if matches!(class, "IfcOpeningElement" | "IfcVoidingFeature")
            && !meta.openings.iter().any(|o| o.id == id)
        {
            return Err(invalid(format!(
                "{class} '{id}' requires its authored host relationship"
            )));
        }
    }
    for o in &meta.openings {
        let opening = resolve(by_id, &o.id, "opening")?;
        let host = resolve(by_id, &o.host_id, "opening host")?;
        out.entity(
            "IFCRELVOIDSELEMENT",
            format_args!(
                "{},$,{},{},{host},{opening}",
                Quoted(&ids.provided_or_new(&o.voids_id)),
                whole::optional_text(o.voids_name.as_deref()),
                whole::optional_text(o.voids_description.as_deref()),
            ),
        );
        for f in o.authored_fillings() {
            let fill = resolve(by_id, &f.id, "opening filling")?;
            out.entity(
                "IFCRELFILLSELEMENT",
                format_args!(
                    "{},$,{},{},{opening},{fill}",
                    Quoted(&ids.provided_or_new(&f.fills_id)),
                    whole::optional_text(f.name.as_deref()),
                    whole::optional_text(f.description.as_deref()),
                ),
            );
        }
    }
    Ok(())
}

struct DeferredBoundary<'data> {
    id: Id,
    entity: &'static str,
    level: SpaceBoundaryLevel,
    standalone: bool,
    key: &'data str,
    kind: crate::BoundaryKind,
    at: String,
    prefix: String,
    suffix: String,
}

fn boundaries<'data>(
    out: &mut Writer,
    ids: &mut Ids,
    meta: &'data ModelData,
    by_id: &BTreeMap<&str, Id>,
    classes: &BTreeMap<&str, &str>,
    unit: Unit,
) -> Result<Vec<DeferredBoundary<'data>>, ExportError> {
    let mut deferred = Vec::new();
    let step = meta
        .space_boundaries
        .iter()
        .map(|b| (b.id.as_str(), out.reserve()))
        .collect::<Vec<_>>();
    let index = step
        .iter()
        .filter(|(k, _)| !k.is_empty())
        .copied()
        .collect::<BTreeMap<_, _>>();
    let parents = meta
        .space_boundaries
        .iter()
        .filter_map(|b| b.parent_boundary_id.as_deref())
        .collect::<BTreeSet<_>>();
    let partners = meta
        .space_boundaries
        .iter()
        .filter_map(|b| b.corresponding_id.as_deref())
        .collect::<BTreeSet<_>>();
    for (row, (b, (_, rel))) in meta.space_boundaries.iter().zip(step.iter()).enumerate() {
        let conn = if b.connection_geometry_ref.is_some() {
            None
        } else {
            let relating = PlaneLoop::new(b, unit)?;
            let related = PlaneLoop::on_related_element(b, unit)?;
            relating
                .as_ref()
                .map(|p| ifc::write_connection_surface_geometry(out, p, related.as_ref()))
        };
        let space = resolve(by_id, &b.space_id, "boundary space")?;
        let element = resolve(by_id, &b.element_id, "boundary element")?;
        let class = classes.get(b.element_id.as_str()).copied().unwrap_or("");
        let is_virtual = class == "IfcVirtualElement";
        if !occurrence::lookup(class).is_ok_and(occurrence::Class::is_element)
            || (b.kind == crate::BoundaryKind::Physical && is_virtual)
            || (b.kind == crate::BoundaryKind::Virtual
                && !is_virtual
                && class != "IfcOpeningElement")
        {
            return Err(invalid(format!(
                "boundary '{}' cannot encode {} related element '{}'",
                b.id,
                b.kind.spf_token(),
                b.element_id,
            )));
        }
        let parent = b
            .parent_boundary_id
            .as_deref()
            .map(|id| resolve(&index, id, "parent boundary"))
            .transpose()?;
        let other = b
            .corresponding_id
            .as_deref()
            .map(|id| resolve(&index, id, "corresponding boundary"))
            .transpose()?;
        let minimum =
            if b.level_type.is_some() || other.is_some() || partners.contains(b.id.as_str()) {
                SpaceBoundaryLevel::Second
            } else if parent.is_some() || parents.contains(b.id.as_str()) {
                SpaceBoundaryLevel::First
            } else {
                SpaceBoundaryLevel::Base
            };
        let level = b.level.unwrap_or(minimum);
        if level < minimum {
            return Err(invalid(format!(
                "boundary '{}' level {:?} cannot retain authored links or type; requires at least {:?}",
                b.id, level, minimum
            )));
        }
        let (entity, name) = match level {
            SpaceBoundaryLevel::Base => ("IFCRELSPACEBOUNDARY", "$"),
            SpaceBoundaryLevel::First => ("IFCRELSPACEBOUNDARY1STLEVEL", "'1stLevel'"),
            SpaceBoundaryLevel::Second => ("IFCRELSPACEBOUNDARY2NDLEVEL", "'2ndLevel'"),
        };
        let prefix = format!(
            "{},$,{name},{},{space},{element}",
            Quoted(&ids.provided_or_new(&b.id)),
            whole::optional_text(b.level_type.map(crate::BoundaryType::label)),
        );
        let mut suffix = format!("{},{}", b.kind.spf_token(), b.exposure.spf_token());
        if level >= SpaceBoundaryLevel::First {
            suffix.push(',');
            suffix.push_str(&whole::optional_id(parent));
        }
        if level == SpaceBoundaryLevel::Second {
            suffix.push(',');
            suffix.push_str(&whole::optional_id(other));
        }
        if let Some(reference) = &b.connection_geometry_ref {
            let at = format!("space_boundaries[{row}].connection_geometry_ref");
            if !matches!(level, SpaceBoundaryLevel::First | SpaceBoundaryLevel::Second)
                || b.level != Some(level)
            {
                return Err(invalid(format!("{at} requires explicit level: first or second")));
            }
            // Only the explicit alias path waits for the authored record pass.
            // Its stable STEP ID is already available to other boundary links.
            deferred.push(DeferredBoundary {
                id: *rel,
                entity,
                level,
                standalone: parent.is_none()
                    && other.is_none()
                    && !parents.contains(b.id.as_str())
                    && !partners.contains(b.id.as_str()),
                key: &reference.r#ref,
                kind: b.kind,
                at,
                prefix,
                suffix,
            });
        } else {
            out.entity_at(
                *rel,
                entity,
                format_args!("{prefix},{},{suffix}", whole::optional_id(conn)),
            );
        }
    }
    Ok(deferred)
}
