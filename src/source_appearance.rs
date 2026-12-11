//! Serialize appearance already stored in Sculta. These values describe rendering,
//! not material composition, heat transfer, or other physical properties.

use crate::{
    spf::{Id, Quoted, Real, Writer},
    whole::{list, Ids},
    whole_geometry::SceneBody,
    ExportError,
};
use sculta_core::{
    instancing::Trs, mesh::DEFAULT_SMOOTH_ANGLE_DEG, AnalyticSurface, Material, Pivot, PolyMesh,
    Unit,
};
use std::collections::BTreeMap;

pub(crate) fn write(
    out: &mut Writer,
    ids: &mut Ids,
    product: Id,
    mesh: &PolyMesh,
    body: Option<&SceneBody>,
    shape_item: Option<Id>,
    face_items: &[Id],
) -> Result<(), ExportError> {
    let default = Material::default();
    let mut properties = Vec::new();
    let mut source_slots = Vec::with_capacity(mesh.faces.len());
    for (index, face) in mesh.faces.iter().enumerate() {
        let slot = usize::from(face.mat_id);
        let material = material_at(mesh, &default, slot);
        // A mesh with no material table uses the implicit default, slot 0.
        if material.is_none() && !(mesh.materials.is_empty() && slot == 0) {
            return Err(ExportError::Geometry(format!(
                "source occurrence {product}: face {} refers to missing material slot {slot}",
                index + 1
            )));
        }
        source_slots.push(material.flatten().map(|_| slot));
    }

    if let Some(body) = body {
        if !face_items.is_empty() && face_items.len() != body.faces.len() {
            return Err(ExportError::Geometry(format!(
                "source occurrence {product}: IFC face records do not match prepared geometry"
            )));
        }
        if let Some(shape_item) = shape_item {
            let face_slots = body
                .face_materials
                .iter()
                .map(|&index| {
                    material_at(mesh, &default, index)
                        .flatten()
                        .filter(|material| has_native_rgba(material))
                        .map(|_| index)
                })
                .collect::<Vec<_>>();
            write_native(out, mesh, shape_item, face_items, &face_slots);
        }

        if !face_items.is_empty()
            && !body
                .source_face_indices
                .iter()
                .copied()
                .eq(0..mesh.faces.len())
        {
            properties.push(list_value(
                out,
                "IfcFaceSourceIndices",
                body.source_face_indices
                    .iter()
                    .map(|index| candidate_integer(index + 1)),
            ));
        }
    }

    // IFC's standard style model cannot represent every Sculta render attribute.
    // Preserve the actual stored source data as typed user properties rather
    // than inventing a physical IFC material or approximating the source values.
    for (slot, material) in mesh.materials.iter().enumerate() {
        if material == &default {
            continue;
        }
        let rgba = finite_values(product, "material RGBA", material.color)?;
        let emissive = finite_values(product, "material emissive RGB", material.emissive)?;
        let mut fields = vec![
            scalar(out, "SourceSlot", &candidate_integer(slot + 1)),
            scalar(out, "Name", &format!("IFCTEXT({})", Quoted(&material.name))),
            real_list(out, "DisplayRGBA", rgba),
            real_list(out, "EmissiveDisplayRGB", emissive),
        ];
        for (name, value) in [
            ("Metallic", material.metallic),
            ("Roughness", material.roughness),
            ("EmissiveStrength", material.emissive_strength),
            ("Transmission", material.transmission),
            ("IndexOfRefraction", material.ior),
        ] {
            let [value] = finite_values(product, name, [value])?;
            fields.push(scalar(out, name, &format!("IFCREAL({})", Real(value))));
        }
        fields.push(scalar(
            out,
            "DoubleSided",
            if material.double_sided {
                "IFCBOOLEAN(.T.)"
            } else {
                "IFCBOOLEAN(.F.)"
            },
        ));
        properties.push(complex(
            out,
            &format!("SourceMaterial{}", slot + 1),
            "ScultaRenderMaterial",
            &fields,
        ));
    }
    if source_slots.iter().any(Option::is_some) {
        properties.push(list_value(
            out,
            "SourceFaceMaterialSlots",
            source_slots
                .into_iter()
                .map(|slot| candidate_integer(slot.map_or(0, |value| value + 1))),
        ));
    }

    for (index, face) in mesh.faces.iter().enumerate() {
        if face.tags.is_empty() && face.uvs.is_empty() && face.colors.is_empty() {
            continue;
        }
        let mut fields = vec![list_value(
            out,
            "SourceCornerVertexIndices",
            face.verts.iter().map(|v| candidate_integer(v + 1)),
        )];
        if !face.tags.is_empty() {
            fields.push(list_value(
                out,
                "Tags",
                face.tags
                    .iter()
                    .map(|tag| format!("IFCTEXT({})", Quoted(tag.as_ref()))),
            ));
        }
        if !face.uvs.is_empty() {
            let uv = face
                .uvs
                .iter()
                .map(|&pair| finite_values(product, "source corner UV", pair))
                .collect::<Result<Vec<_>, _>>()?;
            fields.push(real_list(out, "CornerUV", uv.into_iter().flatten()));
        }
        if !face.colors.is_empty() {
            let colors = face
                .colors
                .iter()
                .map(|&rgba| finite_values(product, "source corner RGBA", rgba))
                .collect::<Result<Vec<_>, _>>()?;
            fields.push(real_list(out, "CornerRGBA", colors.into_iter().flatten()));
        }
        properties.push(complex(
            out,
            &format!("SourceFace{}", index + 1),
            "ScultaFaceAppearance",
            &fields,
        ));
    }

    if mesh.smooth_angle_deg != Some(DEFAULT_SMOOTH_ANGLE_DEG) {
        match mesh.smooth_angle_deg {
            Some(degrees) if degrees.is_finite() => {
                // This is a source model setting explicitly measured in degrees.
                properties.push(scalar(
                    out,
                    "SmoothAngleDegrees",
                    &format!("IFCREAL({})", Real(degrees)),
                ));
            }
            None => properties.push(scalar(out, "FlatShading", "IFCBOOLEAN(.T.)")),
            _ => {
                return Err(ExportError::Geometry(format!(
                    "source occurrence {product}: smoothing angle is not finite"
                )));
            }
        }
    }
    if !mesh.weighted_normals {
        properties.push(scalar(out, "WeightedNormals", "IFCBOOLEAN(.F.)"));
    }
    if let Some(pivot) = mesh.pivot {
        match pivot {
            Pivot::Point(point) => {
                if point.iter().any(|value| !value.is_finite()) {
                    return Err(ExportError::Geometry(format!(
                        "source occurrence {product}: source pivot is not finite"
                    )));
                }
                properties.push(real_list(out, "PivotInSourceUnits", point));
            }
            mode => properties.push(scalar(
                out,
                "SourcePivotMode",
                &format!("IFCTEXT({})", Quoted(&mode.label())),
            )),
        }
    }

    if !properties.is_empty() {
        property_set(out, ids, product, "ScultaSourceAppearance", &properties);
    }
    Ok(())
}

/// Store the exact analytic descriptors and their source topology alongside the
/// IFC geometry. This is a typed user property set, not an IFC parametric BRep.
/// Descriptors and source vertices are in the prototype mesh frame; a separate
/// source TRS specifies how that frame was placed before IFC re-basing.
///
/// In `ScultaSourceGeometry`, XYZ coordinates are consecutive triples in
/// `SourceLengthUnitSymbol`. The prototype-to-source-world transform applies
/// component scale, XYZW quaternion rotation, then translation in that unit.
/// Polygon corner counts split the flat list of one-based vertex indices.
/// Surface slots are one-based; 0 and unknown sense mean no surface reference.
/// `IfcFaceSourceIndices` maps each native tessellated face to its one-based
/// source polygon, including multiple triangles from one nonplanar polygon.
pub(crate) fn write_analytic_geometry(
    out: &mut Writer,
    ids: &mut Ids,
    product: Id,
    mesh: &PolyMesh,
    (trs, unit): (Trs, Unit),
    body: Option<&SceneBody>,
    has_ifc_faces: bool,
) -> Result<(), ExportError> {
    if mesh.surfaces.is_empty() && mesh.faces.iter().all(|face| face.surface.is_none()) {
        return Ok(());
    }

    for (index, face) in mesh.faces.iter().enumerate() {
        if let Some(surface) = face.surface {
            if surface.id as usize >= mesh.surfaces.len() {
                return Err(ExportError::Geometry(format!(
                    "source occurrence {product}: face {} refers to missing analytic surface slot {}",
                    index + 1,
                    u64::from(surface.id) + 1
                )));
            }
        }
    }

    let mut properties = vec![
        scalar(
            out,
            "SourceLengthUnitSymbol",
            &format!("IFCTEXT({})", Quoted(unit.symbol())),
        ),
        checked_real(out, product, "SourceMetresPerUnit", unit.meters_per_unit())?,
        checked_real_list(out, product, "SourceTranslationXYZ", trs.translation)?,
        checked_real_list(out, product, "SourceRotationQuaternionXYZW", trs.rotation)?,
        checked_real_list(out, product, "SourceScaleXYZ", trs.scale)?,
    ];

    if !mesh.verts.is_empty() {
        properties.push(checked_real_list(
            out,
            product,
            "SourceVertexCoordinatesXYZ",
            mesh.verts.iter().flat_map(|point| point.to_array()),
        )?);
    }
    if !mesh.faces.is_empty() {
        properties.push(list_value(
            out,
            "SourcePolygonCornerCounts",
            mesh.faces
                .iter()
                .map(|face| candidate_integer(face.verts.len())),
        ));
        properties.push(list_value(
            out,
            "SourcePolygonVertexIndices",
            mesh.faces
                .iter()
                .flat_map(|face| face.verts.iter())
                .map(|&index| candidate_integer(index + 1)),
        ));
        properties.push(list_value(
            out,
            "SourcePolygonSurfaceSlots",
            mesh.faces.iter().map(|face| {
                candidate_integer(face.surface.map_or(0, |surface| surface.id as usize + 1))
            }),
        ));
        properties.push(list_value(
            out,
            "SourcePolygonSurfaceSense",
            mesh.faces.iter().map(|face| {
                match face.surface.map(|surface| surface.same_sense) {
                    Some(true) => "IFCLOGICAL(.T.)",
                    Some(false) => "IFCLOGICAL(.F.)",
                    None => "IFCLOGICAL(.U.)",
                }
                .to_owned()
            }),
        ));
    }
    if has_ifc_faces {
        if let Some(body) = body {
            if !body.source_face_indices.is_empty() {
                properties.push(list_value(
                    out,
                    "IfcFaceSourceIndices",
                    body.source_face_indices
                        .iter()
                        .map(|index| candidate_integer(index + 1)),
                ));
            }
        }
    }
    for (index, surface) in mesh.surfaces.iter().enumerate() {
        properties.push(analytic_surface(out, product, index + 1, *surface)?);
    }
    property_set(out, ids, product, "ScultaSourceGeometry", &properties);
    Ok(())
}

fn analytic_surface(
    out: &mut Writer,
    product: Id,
    slot: usize,
    surface: AnalyticSurface,
) -> Result<Id, ExportError> {
    // Explicit exhaustive mapping: a future Sculta primitive cannot silently
    // fall through to a label with lost parameters.
    let (kind, position_name, position, axis_name, axis, reference, dimensions) = match surface {
        AnalyticSurface::Plane {
            origin,
            normal,
            ref_dir,
        } => ("Plane", "Origin", origin, "Normal", normal, ref_dir, vec![]),
        AnalyticSurface::Cylinder {
            origin,
            axis,
            ref_dir,
            radius,
        } => (
            "Cylinder",
            "Origin",
            origin,
            "Axis",
            axis,
            ref_dir,
            vec![("Radius", radius)],
        ),
        AnalyticSurface::Cone {
            origin,
            axis,
            ref_dir,
            base_radius,
            semi_angle,
        } => (
            "Cone",
            "Origin",
            origin,
            "Axis",
            axis,
            ref_dir,
            vec![
                ("BaseRadius", base_radius),
                ("SemiAngleRadians", semi_angle),
            ],
        ),
        AnalyticSurface::Sphere {
            center,
            axis,
            ref_dir,
            radius,
        } => (
            "Sphere",
            "Center",
            center,
            "Axis",
            axis,
            ref_dir,
            vec![("Radius", radius)],
        ),
        AnalyticSurface::Torus {
            center,
            axis,
            ref_dir,
            major_radius,
            minor_radius,
        } => (
            "Torus",
            "Center",
            center,
            "Axis",
            axis,
            ref_dir,
            vec![("MajorRadius", major_radius), ("MinorRadius", minor_radius)],
        ),
    };
    let mut properties = vec![
        scalar(out, "SourceSlot", &candidate_integer(slot)),
        scalar(out, "Kind", &format!("IFCTEXT({})", Quoted(kind))),
    ];
    for (name, value) in [
        (position_name, position),
        (axis_name, axis),
        ("ReferenceDirection", reference),
    ] {
        if !value.is_finite() {
            return Err(geometry_value_error(
                product,
                &format!("analytic surface {slot} {name}"),
            ));
        }
        properties.push(real_list(out, name, value.to_array()));
    }
    for (name, value) in dimensions {
        if !value.is_finite() {
            return Err(geometry_value_error(
                product,
                &format!("analytic surface {slot} {name}"),
            ));
        }
        properties.push(scalar(out, name, &format!("IFCREAL({})", Real(value))));
    }
    Ok(complex(
        out,
        &format!("SurfaceSlot{slot}"),
        "ScultaAnalyticSurface",
        &properties,
    ))
}

fn checked_real(out: &mut Writer, product: Id, field: &str, value: f64) -> Result<Id, ExportError> {
    if !value.is_finite() {
        return Err(geometry_value_error(product, field));
    }
    Ok(scalar(out, field, &format!("IFCREAL({})", Real(value))))
}

fn checked_real_list(
    out: &mut Writer,
    product: Id,
    field: &str,
    values: impl IntoIterator<Item = f64>,
) -> Result<Id, ExportError> {
    let values = values.into_iter().collect::<Vec<_>>();
    if values.iter().any(|value| !value.is_finite()) {
        return Err(geometry_value_error(product, field));
    }
    Ok(real_list(out, field, values))
}

fn geometry_value_error(product: Id, field: &str) -> ExportError {
    ExportError::Geometry(format!(
        "source occurrence {product}: {field} contains a non-finite value"
    ))
}

/// Outer Option signals an absent slot; inner Option omits the exact fallback
/// stored by the engine before a partial material assignment. A literally
/// identical authored fallback has no separate provenance in the evaluated mesh.
fn material_at<'a>(
    mesh: &'a PolyMesh,
    default: &Material,
    slot: usize,
) -> Option<Option<&'a Material>> {
    mesh.materials
        .get(slot)
        .map(|material| (material != default).then_some(material))
}

fn has_native_rgba(material: &Material) -> bool {
    material
        .color
        .iter()
        .all(|value| (0.0..=1.0).contains(value))
}

fn write_native(
    out: &mut Writer,
    mesh: &PolyMesh,
    shape_item: Id,
    face_items: &[Id],
    slots: &[Option<usize>],
) {
    let Some(Some(first)) = slots.first() else {
        if !face_items.is_empty() {
            write_per_face_styles(out, mesh, face_items, slots);
        }
        return;
    };

    if face_items.is_empty() {
        // An analytic representation has no per-face STEP item on which to hang
        // a native style. A uniform source material is safe to apply to its body.
        if slots.iter().all(|slot| *slot == Some(*first)) {
            let style = surface_style(out, &mesh.materials[*first]);
            out.entity("IFCSTYLEDITEM", format_args!("{shape_item},({style}),$"));
        }
        return;
    }

    let opacity = mesh.materials[*first].color[3];
    if slots.iter().all(|slot| {
        slot.is_some_and(|slot| mesh.materials[slot].color[3].to_bits() == opacity.to_bits())
    }) {
        let mut palette = BTreeMap::new();
        let mut colors = Vec::new();
        let mut indices = Vec::with_capacity(slots.len());
        for slot in slots.iter().flatten() {
            let index = palette.entry(*slot).or_insert_with(|| {
                let [r, g, b, _] = mesh.materials[*slot].color.map(f64::from);
                colors.push(format!("({},{},{})", Real(r), Real(g), Real(b)));
                colors.len()
            });
            indices.push(index.to_string());
        }
        let colors = colors.join(",");
        let index = indices.join(",");
        let palette = out.entity("IFCCOLOURRGBLIST", format_args!("({colors})"));
        out.entity(
            "IFCINDEXEDCOLOURMAP",
            format_args!(
                "{shape_item},{},{palette},({index})",
                Real(f64::from(opacity))
            ),
        );
    } else {
        write_per_face_styles(out, mesh, face_items, slots);
    }
}

fn write_per_face_styles(
    out: &mut Writer,
    mesh: &PolyMesh,
    face_items: &[Id],
    slots: &[Option<usize>],
) {
    let mut styles = BTreeMap::new();
    for (face, slot) in face_items.iter().zip(slots) {
        if let Some(slot) = slot {
            let style = *styles
                .entry(*slot)
                .or_insert_with(|| surface_style(out, &mesh.materials[*slot]));
            out.entity("IFCSTYLEDITEM", format_args!("{face},({style}),$"));
        }
    }
}

fn surface_style(out: &mut Writer, material: &Material) -> Id {
    let [r, g, b, a] = material.color.map(f64::from);
    let color = out.entity(
        "IFCCOLOURRGB",
        format_args!("$,{},{},{}", Real(r), Real(g), Real(b)),
    );
    let shading = out.entity(
        "IFCSURFACESTYLESHADING",
        format_args!("{color},{}", Real(1.0 - a)),
    );
    let side = if material.double_sided {
        ".BOTH."
    } else {
        ".POSITIVE."
    };
    out.entity("IFCSURFACESTYLE", format_args!("$,{side},({shading})"))
}

fn scalar(out: &mut Writer, name: &str, value: &str) -> Id {
    out.entity(
        "IFCPROPERTYSINGLEVALUE",
        format_args!("{},$,{value},$", Quoted(name)),
    )
}

fn complex(out: &mut Writer, name: &str, usage: &str, properties: &[Id]) -> Id {
    let values = list(properties);
    out.entity(
        "IFCCOMPLEXPROPERTY",
        format_args!("{},$,{},{}", Quoted(name), Quoted(usage), values),
    )
}

fn property_set(out: &mut Writer, ids: &mut Ids, product: Id, name: &str, properties: &[Id]) {
    let properties = list(properties);
    let set = out.entity(
        "IFCPROPERTYSET",
        format_args!(
            "{},$,{},$,{properties}",
            Quoted(&ids.allocate()),
            Quoted(name)
        ),
    );
    out.entity(
        "IFCRELDEFINESBYPROPERTIES",
        format_args!("{},$,$,$,({product}),{set}", Quoted(&ids.allocate())),
    );
}

fn candidate_integer(value: usize) -> String {
    format!("IFCINTEGER({value})")
}

fn list_value(out: &mut Writer, name: &str, values: impl IntoIterator<Item = String>) -> Id {
    let values = values.into_iter().collect::<Vec<_>>().join(",");
    out.entity(
        "IFCPROPERTYLISTVALUE",
        format_args!("{},$,({values}),$", Quoted(name)),
    )
}

fn real_list(out: &mut Writer, name: &str, values: impl IntoIterator<Item = f64>) -> Id {
    list_value(
        out,
        name,
        values
            .into_iter()
            .map(|value| format!("IFCREAL({})", Real(value))),
    )
}

fn finite_values<const N: usize>(
    product: Id,
    field: &str,
    values: [f32; N],
) -> Result<[f64; N], ExportError> {
    if values.iter().any(|value| !value.is_finite()) {
        return Err(ExportError::Geometry(format!(
            "source occurrence {product}: {field} contains a non-finite value"
        )));
    }
    Ok(values.map(f64::from))
}

#[cfg(test)]
mod tests {
    use super::{write, write_analytic_geometry};
    use crate::{spf::Writer, whole::Ids, whole_geometry::prepare};
    use sculta_core::{
        instancing::Trs, math::Vec3, primitives::make_cylinder, AnalyticSurface, Material,
        PolyMesh, SurfaceRef, Unit,
    };

    fn two_faces() -> PolyMesh {
        let mut mesh = PolyMesh::new();
        mesh.verts = vec![Vec3::ZERO, Vec3::X, Vec3::X + Vec3::Y, Vec3::Y];
        mesh.add_face([0, 1, 2].as_slice(), 0, None);
        mesh.add_face([0, 2, 3].as_slice(), 0, None);
        mesh
    }

    fn material(name: &str, color: [f32; 4]) -> Material {
        Material {
            name: name.into(),
            color,
            ..Material::default()
        }
    }

    fn run(mesh: &PolyMesh) -> Result<String, String> {
        let body = prepare(mesh, Trs::IDENTITY, Unit::Meter, "test appearance")
            .map_err(|error| error.to_string())?;
        let mut out = Writer::new();
        let mut ids = Ids::new();
        // Reserve placeholder STEP IDs; these unit tests assert on the values
        // and targets emitted by the appearance writer. The whole-scene
        // integration tests supply the full geometry and read it independently.
        let shape = out.reserve();
        let product = out.reserve();
        let faces = (0..mesh.faces.len())
            .map(|_| out.reserve())
            .collect::<Vec<_>>();
        write(
            &mut out,
            &mut ids,
            product,
            mesh,
            body.as_ref(),
            Some(shape),
            &faces,
        )
        .map_err(|error| error.to_string())?;
        Ok(out.finish())
    }

    #[test]
    fn leaves_implicit_appearance_unset() {
        let mesh = two_faces();
        let text = run(&mesh).expect("implicit material must not need a palette");
        assert!(!text.contains("IFCINDEXEDCOLOURMAP"));
        assert!(!text.contains("IFCSTYLEDITEM"));
        assert!(!text.contains("ScultaSourceAppearance"));
        assert!(!text.contains("IFCMATERIAL"));
    }

    #[test]
    fn uses_exact_palette_associations_for_all_authored_flat_colors() {
        let mut mesh = two_faces();
        mesh.materials = vec![
            material("Author's red", [0.75, 0.125, 0.25, 0.5]),
            material("Green", [0.25, 0.5, 0.125, 0.5]),
        ];
        mesh.faces[1].mat_id = 1;
        let text = run(&mesh).expect("finite palette");
        assert!(text.contains("=IFCCOLOURRGBLIST(((0.75,0.125,0.25),(0.25,0.5,0.125)))"));
        let color_map = text
            .lines()
            .find(|line| line.contains("=IFCINDEXEDCOLOURMAP("))
            .expect("one face-indexed color map");
        assert!(color_map.contains("IFCINDEXEDCOLOURMAP(#1,0.5,"));
        assert!(color_map.ends_with(",(1,2));"));
        assert!(text.contains("IFCTEXT('Author''s red')"));
        assert!(text.contains("'SourceFaceMaterialSlots',$,(IFCINTEGER(1),IFCINTEGER(2)),$"));
        assert!(!text.contains("IFCMATERIAL"));
    }

    #[test]
    fn keeps_default_face_unstyled_and_preserves_corner_values() {
        let mut mesh = two_faces();
        mesh.materials = vec![
            Material::default(),
            material("Authored", [0.125, 0.75, 0.5, 0.25]),
        ];
        mesh.faces[0].mat_id = 1;
        mesh.faces[0].add_tag("user tag");
        mesh.faces[0].uvs = vec![[0.0, 0.125], [0.0, 1.0], [1.0, 1.0]];
        mesh.faces[0].colors = vec![
            [0.0, 0.25, 0.5, 1.0],
            [0.25, 0.5, 0.75, 0.5],
            [0.75, 1.0, 0.25, 0.25],
        ];
        let text = run(&mesh).expect("partial authored appearance");
        let styles = text
            .lines()
            .filter(|line| line.contains("=IFCSTYLEDITEM("))
            .collect::<Vec<_>>();
        assert_eq!(styles.len(), 1);
        assert!(styles[0].contains("IFCSTYLEDITEM(#3,"));
        assert!(!text.contains("IFCINDEXEDCOLOURMAP"));
        assert!(!text.contains("IFCTEXT('default')"));
        assert!(text.contains("CornerUV',$,(IFCREAL(0.0),IFCREAL(0.125)"));
        assert!(text.contains("CornerRGBA',$,(IFCREAL(0.0),IFCREAL(0.25)"));
        assert!(text.contains("IFCTEXT('user tag')"));
        assert!(text.contains("SourceFaceMaterialSlots',$,(IFCINTEGER(2),IFCINTEGER(0))"));
    }

    #[test]
    fn reports_nonfinite_source_appearance() {
        let mut mesh = two_faces();
        mesh.faces[0].uvs = vec![[0.0, f32::NAN], [0.0, 1.0], [1.0, 1.0]];
        let error = run(&mesh).expect_err("non-finite UV may not be omitted");
        assert!(error.contains("source occurrence #2: source corner UV"));
    }

    fn run_analytic(mesh: &PolyMesh, trs: Trs, unit: Unit) -> Result<String, String> {
        let body =
            prepare(mesh, trs, unit, "analytic test shape").map_err(|error| error.to_string())?;
        let mut out = Writer::new();
        let mut ids = Ids::new();
        let product = out.reserve();
        write_analytic_geometry(
            &mut out,
            &mut ids,
            product,
            mesh,
            (trs, unit),
            body.as_ref(),
            true,
        )
        .map_err(|error| error.to_string())?;
        Ok(out.finish())
    }

    #[test]
    fn round_trips_original_cylinder_descriptor_and_prototype_frame() {
        let mut mesh = make_cylinder(2.5, 6.25, 32, 0);
        let cylindrical_slot = mesh
            .surfaces
            .iter()
            .position(|surface| matches!(surface, AnalyticSurface::Cylinder { .. }))
            .expect("32 segments gives a source analytic cylinder");
        mesh.faces[0].surface = Some(SurfaceRef::new(cylindrical_slot as u32, false));
        mesh.faces[1].surface = None;
        let trs = Trs::from_translation_rot_deg_scale(
            Vec3::new(15.0, -5.0, 3.0),
            Vec3::new(0.0, 90.0, 0.0),
            Vec3::new(-2.0, 3.0, 4.0),
        );
        let text = run_analytic(&mesh, trs, Unit::Foot).expect("exact source descriptor");
        assert!(text.contains("'ScultaSourceGeometry'"));
        assert!(text.contains("'SourceLengthUnitSymbol',$,IFCTEXT('ft')"));
        assert!(text.contains("'SourceMetresPerUnit',$,IFCREAL(0.3048)"));
        assert!(
            text.contains("'SourceTranslationXYZ',$,(IFCREAL(15.0),IFCREAL(-5.0),IFCREAL(3.0))")
        );
        assert!(text.contains("'SourceScaleXYZ',$,(IFCREAL(-2.0),IFCREAL(3.0),IFCREAL(4.0))"));
        assert!(text.contains("'SourceRotationQuaternionXYZW'"));
        assert!(text.contains("'Kind',$,IFCTEXT('Cylinder')"));
        assert!(text.contains("'Radius',$,IFCREAL(2.5)"));
        assert!(text.contains("'SourcePolygonSurfaceSlots',$,(IFCINTEGER("));
        assert!(text.contains("'SourcePolygonSurfaceSense',$,(IFCLOGICAL(.F.),IFCLOGICAL(.U.)"));
        assert!(text.contains("'IfcFaceSourceIndices',$,(IFCINTEGER(1),IFCINTEGER(2)"));
        assert!(!text.contains("IFCCYLINDRICALSURFACE"));
        assert!(!text.contains("IFCMATERIAL"));
    }

    #[test]
    fn keeps_unused_descriptors_without_inventing_face_geometry() {
        let mut mesh = PolyMesh::new();
        mesh.surfaces = vec![
            AnalyticSurface::cone(Vec3::ZERO, Vec3::Z, 1.5, 0.125),
            AnalyticSurface::sphere(Vec3::X, 2.0),
            AnalyticSurface::torus(Vec3::Y, Vec3::Z, 4.0, 0.5),
        ];
        let text =
            run_analytic(&mesh, Trs::IDENTITY, Unit::Meter).expect("source data is sufficient");
        assert!(text.contains("'Kind',$,IFCTEXT('Cone')"));
        assert!(text.contains("'SemiAngleRadians',$,IFCREAL(0.125)"));
        assert!(text.contains("'Kind',$,IFCTEXT('Sphere')"));
        assert!(text.contains("'Kind',$,IFCTEXT('Torus')"));
        assert!(text.contains("'MajorRadius',$,IFCREAL(4.0)"));
        assert!(!text.contains("'SourcePolygonCornerCounts'"));
        assert!(!text.contains("IFCSHAPEREPRESENTATION"));
    }

    #[test]
    fn reports_dangling_analytic_reference_instead_of_dropping_it() {
        let mut mesh = two_faces();
        mesh.faces[0].surface = Some(SurfaceRef::new(u32::MAX, true));
        let error = run_analytic(&mesh, Trs::IDENTITY, Unit::Meter)
            .expect_err("missing descriptor must be reported");
        assert!(error.contains("face 1 refers to missing analytic surface slot 4294967296"));
    }
}
