# Two-storey stair export fixture

This synthetic fixture uses existing add-on features. It has no project data, simulator data, or code intended to design a stair or guardrail.

## Authored model

- One representation-free `IfcStair` is contained by the lower storey and referenced by the upper storey. A separate `IfcRelAggregates` has two `IfcStairFlight` parts, an `IfcSlab` of type `LANDING`, and an `IfcRailing` of type `GUARDRAIL`.
- The stair and its members have explicit placement frames. Both eight-rise flight bodies, the mid-landing and the rail keep their world positions after IFC local placements are assigned. The upper slab already has the stairwell cut; the separate opening uses `REFERENCE` mode.
- The stair, both flights, and the rail have authored reusable type assignments. The flight geometry, rise and tread data, and rail values are supplied in the fixture. The exporter does not infer a product, property, frame, relationship, dimension, or rule.
- A test removes the stair's authored frame. With no parent frame or stair representation supplied, it stays unset. Child placement becomes absolute, but the four child world meshes and volumes remain unchanged. The IFC `IfcStair` placement page describes relative placement of members as a restriction an exchange view or implementation agreement may impose. Author the stair frame when that restriction applies; this export does not add one.

## Official IFC references

- [IfcStair](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcStair.htm), [IfcStairFlight](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcStairFlight.htm), [IfcRailing](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRailing.htm), [IfcRelAggregates](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelAggregates.htm), and [IfcRelReferencedInSpatialStructure](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelReferencedInSpatialStructure.htm).
- The released [Pset_StairFlightCommon table](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_StairFlightCommon.htm) spells `NumberOfRiser` in the singular. The older `IfcStairFlight.NumberOfRisers` entity attribute is a different field. The fixture supplies the four flight measures through the property set and leaves the four deprecated entity slots unset. This does not change the add-on's legacy attribute path.
- [Pset_RailingCommon](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_RailingCommon.htm): the fixture sets `Height = 0.9375 m` and `IsExternal = false`. They are authored product data, not compliance checks.

## Reproduction

Run `cargo test --locked --test two_storey_stair` in a prepared standalone `sculta-ifc` crate. For the independent readback use Python 3.11 or later, NumPy and IfcOpenShell `0.9.0.post1`:

```sh
python3 tests/check_two_storey_stair_ifcopenshell.py \
  --exporter /path/to/candidate/sculta-ifc --sha256 CANDIDATE_SHA256 \
  --prior /path/to/predecessor/sculta-ifc --prior-sha256 PREDECESSOR_SHA256 \
  --fixture tests/fixtures/two-storey-stair/model.sculta \
  --archive /path/to/IFC4.3.2.0.zip --out /path/to/new-proof-directory
```

The reader checks metres, millimetres, feet-based Sculta input exported in metres, and the omitted-frame case. It compares exact authored products, types, properties and links, schema/EXPRESS, world frames, geometry bounds and volumes, and deliberate IFC mutations. The two flight volumes are each `2.1357421875 m³`; the pre-cut upper floor is `6.9921875 m³`. The test does not certify stair dimensions, code compliance, interoperability with every reader or exchange view, or the full IFC standard.
