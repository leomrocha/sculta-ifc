# Two-room space-boundary regression

This synthetic fixture uses no private files, simulator inputs, or design criteria. Lengths in `model.sculta` are metres.

## Authored model

- Two room solids are separated by an authored `IfcWall` with two ordered material layers. The window has its own `BODY` opening and filling relationship. Nothing in this test infers a boundary, a room, a layer, or a material property.
- Both wall faces have explicit corresponding `IfcRelSpaceBoundary2ndLevel` pairs. Both window faces have their own corresponding pair and an authored `ParentBoundary` on the same side. The wall parent is not clipped by the window boundary.
- The full fixture describes each interface in both local scopes: the room and the related wall or window. The reconstructed world coordinates agree. The room frames differ, so an incorrectly substituted frame would be detected.
- A supplied loop must bound one region. B67 serialized a crossing loop in either scope. IfcOpenShell schema and EXPRESS validation did not report it, but the actual STEP curve crossed itself; in this fixture the reader triangulated that curve as `4.125 m²`. That is a reader observation, not an accepted interpretation of the supplied region. B68 rejects the malformed authored polygon before writing or replacing an IFC file.
- Concave regions and ordinary collinear intermediate vertices remain valid. Repeat adjacent points are ignored only in the topology check; output vertices and winding are unchanged. The exporter does not cut the parent, repair a loop, or make up geometry for omitted scopes.

## Reproduction

Run `cargo test --locked --test envelope_boundary_regions` in the staged add-on. The independent proof requires Python 3.11 or later, NumPy, and IfcOpenShell `0.9.0.post1`:

```sh
python3 tests/check_two_room_envelope_ifcopenshell.py \
  --exporter /path/to/candidate/sculta-ifc --sha256 CANDIDATE_SHA256 \
  --prior /path/to/b67/sculta-ifc --prior-sha256 B67_SHA256 \
  --fixture tests/fixtures/two-room-envelope/model.sculta \
  --archive /path/to/IFC4.3.2.0.zip --out /path/to/new-proof-directory
```

The full wall boundary is `16.5 m²` on each side. Each separately linked window boundary is `1.40625 m²`. The wall Body is `4.125 m³` before opening subtraction; independent readback of the wall with its authored opening yields `3.7734375 m³`. The tests cover model and IFC units, both local frames, legitimate concavity and intentional omissions, actual malformed IFC curves, and atomic refusals. They do not establish thermal calculation results, exchange-view suitability, or full IFC conformance.

Released IFC 4.3.2.0 references: [IfcCurveBoundedPlane](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCurveBoundedPlane.htm), [IfcRelSpaceBoundary2ndLevel](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelSpaceBoundary2ndLevel.htm), [IfcConnectionSurfaceGeometry](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcConnectionSurfaceGeometry.htm), and [IfcMaterialLayerSetUsage](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMaterialLayerSetUsage.htm).
