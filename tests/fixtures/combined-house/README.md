# Combined house IFC regression

`model.sculta` is a synthetic fixture. It uses no project or simulator files. The dimensions are test inputs, not construction instructions.

## Composition

- One `7 m × 5 m` envelope with a floor slab, four walls, and a flat roof. The top of the floor is at `z = 0.25 m`; the roof base is at `z = 3 m`.
- The front wall has two `BODY` openings and their separate door and window fillings. It has an authored Axis.
- The slab has a pre-cut `0.5 m × 0.375 m` service opening, a `REFERENCE` opening relationship, and a separate Reference extrusion with an authored polygon void.
- The flat roof has a tessellated Body and a separate no-hole polygon Reference extrusion.
- Project, building, storey and room relationships are authored. The `THERMAL` spatial zone names the authored room through a reference; it does not reparent the room or add geometry.
- All 15 products, the project, and the 10 relationships in the authored fixture have explicit IFC GlobalIds. The existing exporter also writes technical source provenance properties.

## Native test

Run `cargo test --locked --test combined_house` in a prepared standalone `sculta-ifc` crate. The test calls the CLI with a file and via stdin, rebinds the window to a new Sculta part name with the original GlobalId, and checks that an invalid host cannot write a file.

## Independent reader check

`tests/check_combined_house_ifcopenshell.py` requires Python 3.11 or later, NumPy, and IfcOpenShell `0.9.0.post1`. Supply both candidate and predecessor ELF hashes. The output path must not exist.

```sh
python3 tests/check_combined_house_ifcopenshell.py \
  --exporter /path/to/candidate/sculta-ifc --sha256 CANDIDATE_SHA256 \
  --prior /path/to/predecessor/sculta-ifc --prior-sha256 PREDECESSOR_SHA256 \
  --fixture tests/fixtures/combined-house/model.sculta --out /path/to/new-proof-directory
```

The check compares actual IFC products, IDs, relationships, placements, curve coordinates, units, schema/EXPRESS, geometry bounds, and volumes. It checks files authored in metres, millimetres, and feet. A Sculta model in feet exports IFC lengths in metres. The proof includes IFC mutations that exercise the check and the original files for inspection.

The floor, front wall gross/net, and roof readback volumes are `8.703125 m³`, `4.8125 / 3.74609375 m³`, and `4.375 m³`, respectively. The room geometry is `80.4375 m³`. The test does not run a building simulator, qualify an IFC exchange view, or establish whole-standard coverage.
