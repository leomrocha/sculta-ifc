# Authored faceted curved-room boundary

Synthetic example only. The existing curved room, wall, and neighboring planar surface remain the same physical model.

- Supply the exact `IfcFaceBasedSurfaceModel` already authored in `ifc_records`. The two existing faces share their edge by referencing the same point records. Their `IfcPolyLoop` vertices are in the relating space local frame and use IFC project units.
- Use one `IfcConnectionSurfaceGeometry` with that surface in `SurfaceOnRelatingElement`. Leave `SurfaceOnRelatedElement` unset. Set the physical space boundary's native `connection_geometry_ref` to that existing connection key and `level` to `first`.
- Released [IfcRelSpaceBoundary](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelSpaceBoundary.htm) supports already-faceted geometry using [IfcFaceBasedSurfaceModel](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFaceBasedSurfaceModel.htm) for this boundary role. The exporter uses the original face set. It does not derive faces from a body, refine, rebuild, fill or merge the faces, add an intersecting boundary, or alter any placement.
- The previous exact extruded route and separate planar second-level boundary still work. Omit the alias or use null to leave a logical boundary along with the same unassigned raw resources. No receiver rendering, geometric suitability or thermal analysis is claimed.

From the staged add-on:

```sh
cargo test --locked --test faceted_curved_room_boundary --test curved_first_boundary
sculta-ifc export --script tests/fixtures/faceted-curved-room-boundary/model.sculta --out faceted-room.ifc
```
