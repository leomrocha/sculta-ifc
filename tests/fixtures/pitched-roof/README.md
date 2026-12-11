# Pitched roof, eave, and skylight opening regression

`model.sculta` is synthetic. It has no project data, simulator input, or construction recommendation.

## Authored model

- One `IfcRoof` assembly with two inclined `IfcSlab` parts and a west eave `IfcCovering`. Both slab bodies and their authored, separate Reference sweeps preserve the roof slope. The storey, assembly, occurrence frames, links, and material layer order are explicit. The layers are sets without positioned usage.
- The west slab hosts a `BODY` opening. An explicit `IfcRelFillsElement` links the skylight to it. The gross west body stays in the source and IFC. The reader subtracts the author's opening. There is no authored opening on the east panel.
- IFC `IfcRelVoidsElement.RelatingBuildingElement` and `IfcRelFillsElement.RelatedBuildingElement` both require `IfcElement`. The structural check accepts legitimate subclasses, including the native `IfcDiscreteAccessory` and untyped-proxy controls. It does not impose a roof/wall or door/window whitelist.
- Before B66, a storey as the void host, or a space as the filling, produced an IFC file with a structural schema error. B66 reports the invalid field, authored ID, and class without creating or replacing a file. No geometry, placement, opening, or hierarchy is inferred or modified by this check.

## Reproduction

Run `cargo test --locked --test roof_opening_endpoints` in the staged add-on. The independent proof requires Python 3.11 or later, NumPy, and IfcOpenShell `0.9.0.post1`:

```sh
python3 tests/check_pitched_roof_ifcopenshell.py \
  --exporter /path/to/candidate/sculta-ifc --sha256 CANDIDATE_SHA256 \
  --prior /path/to/b65/sculta-ifc --prior-sha256 B65_SHA256 \
  --fixture tests/fixtures/pitched-roof/model.sculta \
  --archive /path/to/IFC4.3.2.0.zip --out /path/to/new-proof-directory
```

The proof covers metre, millimetre via stdin, and foot-defined scenes exported to IFC metres, two valid filling-subclass contrasts, two actual invalid B65 output files and atomic refusals, and deliberate IFC mutations. Each panel's native Body and Reference volume is `4.716796875 m³`; the west panel's reader volume after the authored opening is `4.59375 m³`. The checks distinguish structural IFC typing from optional exchange-view conventions. This is not a roof design, simulation, or full IFC conformance certification.

Released IFC 4.3.2.0 references: [IfcRoof](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRoof.htm), [IfcRelVoidsElement](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelVoidsElement.htm), [IfcRelFillsElement](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelFillsElement.htm), [IfcElement](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcElement.htm), and [IfcDiscreteAccessory](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDiscreteAccessory.htm).
