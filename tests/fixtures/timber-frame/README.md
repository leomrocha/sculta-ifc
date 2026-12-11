# Existing Body maps on timber beam and column types

This synthetic export fixture uses no private files, simulators, structural loads, sizing rules, or safety criteria.

## Authored model

- Four posts and two beams are evaluated Sculta instances. They already use two IFC Body maps, one per class in this fixture. The two stock witness parts are retained as separate plain Bodies; the exporter does not replace them with maps or add them to the types.
- `types[].body_map_from_occurrence` selects one authored occurrence already assigned to each type. It binds that occurrence's exact existing IFC Body map to its `IfcBeamType` or `IfcColumnType`. Every assigned occurrence must already use the same map. Equivalent shapes with separate maps are insufficient.
- An omitted or null selection leaves `RepresentationMaps` unset on the type. The occurrences' existing mapped geometry, frames, IDs, authored profile resources, material profile relationships, and assembly links are unchanged.
- Released IFC 4.3.2.0 allows shared maps on [IfcBeamType](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcBeamType.htm) and [IfcColumnType](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcColumnType.htm), inherited through [IfcTypeProduct](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcTypeProduct.htm). The optional native binding here uses [IfcRepresentationMap](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRepresentationMap.htm) and does not infer a type or create a missing map.

## Reproduction

Run `cargo test --locked --test timber_frame_type_maps --test fenestration_type_body_maps` in the staged add-on. The independent proof requires Python 3.11 or later, NumPy, and IfcOpenShell `0.9.0.post1`:

```sh
python3 tests/check_timber_frame_type_maps_ifcopenshell.py \
  --exporter /path/to/candidate/sculta-ifc --sha256 CANDIDATE_SHA256 \
  --prior /path/to/b69/sculta-ifc --prior-sha256 B69_SHA256 \
  --fixture tests/fixtures/timber-frame/model.sculta \
  --archive /path/to/IFC4.3.2.0.zip --out /path/to/new-proof-directory
```

The proof records exact map references, changing only the explicitly bound type slots relative to B69's unbound output. It verifies world placements/geometry, stock completeness, Reference extrusions sharing the authored material profile aliases, no automatic binding, invalid requests rejected without output, and a legacy door/window control. This is not a structural analysis or full IFC conformance certification.
