# Independent whole-model IFC qualification

The test inputs are public and synthetic. The test scripts use Python only in a local test environment. They are not dependencies of the Rust exporter. They do not contact an IFC validation service, use private files, or assert software certification or a Model View Definition.

## Reproduce

Run in this directory. Build the public Rust `sculta-ifc` binary separately and pass its location explicitly. The runner freezes and hashes one binary before issuing the no-manifest CLI commands.

```sh
export UV_CACHE_DIR="$PWD/.uv-cache"
uv venv --python 3.12 .venv
uv pip sync --require-hashes --only-binary=:all: --python .venv/bin/python requirements.lock
export PYTHONDONTWRITEBYTECODE=1 OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1

.venv/bin/python generate_cases.py --analytic --native-sharing --optional-ifc \
  --seeds 1777 2341 3863 5233 6151 7561 8803 10181 12041
.venv/bin/python generate_annotations.py --native-sharing

.venv/bin/python run_whole.py --exporter /path/to/sculta-ifc \
  --out-dir qualification-unannotated --require-appearance
.venv/bin/python run_whole.py --exporter /path/to/sculta-ifc \
  --fixtures annotations --out-dir qualification-annotations --require-appearance --no-controls
.venv/bin/python verify_annotation_controls.py \
  --qualification-dir qualification-annotations --out-dir qualification-annotation-controls
```

Output directories must be new and inside this public package. To bind a run to a known candidate, supply `--expected-binary-sha256 HASH` to both `run_whole.py` commands. Set `--parallel 1` for one validator process. The default uses separate processes because the IfcOpenShell EXPRESS checker has evaluation settings shared within a process. Fixed geometry case names and optional authoring fixture names can be selected with `--only`.

The runner invokes only `sculta-ifc export --script SCRIPT --out FILE.ifc` for positive exports. The optional JSON is part of the source script's versioned comments, not a sidecar or inventory filter. To inspect one file:

```sh
.venv/bin/python check_whole.py /path/to/whole.ifc --expected fixtures/occurrence-name-collision/oracle.json \
  --require-appearance
```

## Independent oracles

- Fourteen fixed and nine seeded cases cover empty scenes, local-only helpers, neutral slabs/plates, nested groups, native shared geometry for translated instances, open OBJ, asymmetric reflection, metre/millimetre/foot coordinates, retained/deleted Boolean tools, and IFC optional values. Independent matrices and closed-form volumes/areas come from authored literals and seeded parameter generation, not from an exporter report.
- The visible IFC name `gear_0` occurs more than once. Match the multiset by name, group, type, world coordinates, topology and unique occurrence GlobalId. Match lightweight occurrence translations in the IFC placements and their rotated/scaled source points in local coordinates where the encoding permits it. Do not equate a neutral product name with a typed wall, slab or other structural element.
- Read IFC with IfcOpenShell/OpenCascade. Separate SPF grammar, IFC4X3_ADD2 schema/implemented EXPRESS, source graph, and geometry gates. The runtime reader computes actual edge incidence, shell orientation, area, volume, and positions. Inspect the closure flag when a tessellated/open body provides one. The primary numerical tolerance is 0.000001 m for coordinates and 0.000001 in SI for fixture surface/volume measurements.
- Treat group paths as authored nesting, not building/storey containment. Whole-model default output supplies one project context without fabricating a site, building, storey or wall. Physical composition is not inferred from a source rendering-material name.
- The optional-value witness validates a bodyless authored zone without type or name and one authored second-level boundary without geometry or partner. The fixture checks the room→slab relation and its inverses; only required boundary enums receive `NOTDEFINED`.
- Nine annotated cases include source selector disambiguation, original typed source identity on renamed occurrences, randomized exact whole-Body selection sets with overlaps, a native shared shape with independent occurrence layers, visually identical excluded instances and style-map readback. The material tests cover positioned wall layers, ordered-only roof sets, one expressly assigned single material, unmaterialized air and ventilated cavities, and a zero-thickness solid membrane. One labelled solid membrane omits Material and retains its explicit solid flag without inventing a material or classifying it as a cavity.
- The analytic witness compares a real native faceted cylinder under nonuniform instance transforms with a separately decoded exact source-cylinder radius, original feet and TRS, typed source vertices and face data, and each described native-face→source-polygon link. It does not interpret typed source metadata as an IFC parametric BRep.
- The seeded author tests measure ordered thickness/sense/offset, long-run reference axis and actual Body extents in m/mm. They inspect physical `IfcMaterial` bindings, an explicitly authored density, and absence of unsupplied material properties. `IfcMaterial` and individual layers are not IFC root objects; occurrence and association GlobalIds are checked where authored.
- Controls separately break SPF grammar, schema field typing and an EXPRESS entity WHERE rule. Additional valid-syntax mutations omit or duplicate geometry, add a building, change units/transforms, introduce false closure or grouping/leakage, redirect layer roles, drop a zero membrane, add a material to the air cavity, add an un-authored material edge, change displayed opacity or invent an original source name. Invalid input tests require a diagnostic and no new IFC; an occupied output path retains its existing bytes.

[IfcBuildingElementProxy](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcBuildingElementProxy.htm) · [IfcRelAssignsToGroup](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelAssignsToGroup.htm) · [IfcRepresentationMap](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRepresentationMap.htm) · [IfcPresentationLayerAssignment](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPresentationLayerAssignment.htm) · [IfcMaterialLayer](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMaterialLayer.htm) · [IfcSpatialZone](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcSpatialZone.htm) · [IfcRelSpaceBoundary2ndLevel](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelSpaceBoundary2ndLevel.htm)
