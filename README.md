# Sculta IFC export

`sculta-ifc` is an opt-in Rust library and command. It writes the evaluated
Sculta scene as STEP text (`.ifc`) under buildingSMART
[IFC 4.3.2.0](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/),
schema `IFC4X3_ADD2`.

## Export a model

Build from this checkout:

```sh
cargo build --locked --release
cargo test --locked
target/release/sculta-ifc export --script model.sculta --out model.ifc
```

`Cargo.toml` pins `sculta-core` and `sculta-lang` to the same
[Sculta commit](https://github.com/leomrocha/sculta/commit/00e82449f6bc806a746f0d839e329c84250fed1c).
The first build needs access to those Git dependencies and the Rust registry.

If you already have that exact Sculta checkout and the Rust dependencies in
your Cargo cache, build without fetching the Sculta repository:

```sh
python3 tools/stage-standalone.py --base /path/to/sculta --out /path/to/new-ifc-build
cd /path/to/new-ifc-build
cargo metadata --offline --format-version 1 > /dev/null
cargo build --locked --offline --release
```

Generated reports and checkpoint ZIPs go under `reports/` and
`checkpoints/`. Git ignores both directories. A source checkpoint ZIP
contains the commit's tracked files only.

The exporter reads every evaluated named part and every lightweight scene
instance. It does not merge them into one part or ask for a selection,
manifest, wall, room, building, or storey. A file context, unit records,
placements, and IFC identifiers encode the scene. When a project name
is absent, the output filename labels the exchange context. This does
not add a building or change the source model.

The output path must be new. A file is published only after the complete
encoding has succeeded. `--script -` reads Sculta-Pipe from stdin and
does not read disk assets. For a script path, relative asset imports
resolve inside the directory containing the script. The destination path
is still relative to the directory where you invoked the command.

## What the exporter writes

- **Geometry:** native scene polygons, open surfaces, closed meshes, and
  point geometry. World placement, units, and each instance are retained.
  Instances with the same prototype and matching local geometry use a shared
  IFC representation map. Each instance retains its placement, identity,
  and presentation-layer memberships.
  Curved evaluated meshes use tessellation. If the scene stores analytic
  surface descriptors, they and the source face references are preserved
  separately in typed `ScultaSourceGeometry` properties. This does not
  turn the body into an IFC parametric BRep.
- **Organization:** source group paths and their memberships; authored
  assembly, nesting, and containment relationships. An untyped shape is
  exported using an IFC proxy without assigning it a use or function. No
  construction hierarchy is inferred from Sculta group names.
- **Appearance:** authored face colors and opacity, with exact source
  material slot assignments, face tags, corner colors, and UV data in
  typed `ScultaSourceAppearance` properties as applicable. A reader may
  display standard face styles without interpreting those source
  properties. Sculta's built-in fallback does not become an authored
  construction material or thermal property.
- **IFC data:** authored building and spatial objects; thermal and
  other spatial zones; physical and virtual space boundaries; hosts,
  openings, doors, windows, and fills; presentation layers; individual
  materials and ordered construction layers; thermal and glazing values.
  Also supported are additional element classes, reusable type
  assignments, classifications, typed quantities, true north and map
  conversion, and distribution systems, ports, and connections.
- **Layer details:** presentation layers refer to each occurrence's
  shape representation, not its shared source geometry. Ordered material
  stacks retain order, the supplied layer thicknesses, cavities and
  membranes. Non-positioned stacks can be attached without replacing the
  body. An authored positional usage requires a compatible body and
  reference axis; an incompatible mapping is reported without replacing
  the shape or dropping the supplied placement.

## Optional model data

Existing scripts export without any IFC annotations. To author IFC
properties, put the optional annotation block in the script. It does not
filter the model. See [field definitions and examples](model-data.md).

```sh
target/release/sculta-ifc schema
```

The CLI prints the [JSON Schema](schema/model-data-v1.json).
MCP clients can use the schema file or the add-on's schema command. This
standalone build does not change the Sculta MCP server.

- [Native curves](curves.md): Axis, FootPrint and Reference, including
  explicitly trimmed circles and ellipses.
- [Authored bounding boxes](bounding-box.md): attach a Box without changing the existing Body.
- [Authored Reference polylines](reference-polyline.md): attach a named 3D polyline without changing the existing Body.
- [Authored FootPrint polylines](footprint-polyline.md): attach a named 2D polyline in the Plan context without changing the existing Body.
- [Authored Reference extrusions](reference-extrusion.md): attach a
  rectangular, rounded rectangular, hollow rectangular, symmetric or asymmetric I,
  circular, hollow circular, elliptical, trapezium, L-shaped, U-shaped,
  T-shaped, C-shaped, or Z-shaped profile extrusion without changing the existing Body.
- [Authored Reference swept disks](reference-swept-disk.md): attach a solid or hollow round sweep along one straight 3D segment without changing the existing Body.
- [Native property sets](PROPERTY-SETS.md): single, list, bounded,
  enumerated, table, reference and complex properties on occurrences and reusable types.
- [Material constituents](material-constituents.md): explicit material roles
  and fractions, separate from positioned construction layers.
- [Material profiles](material-profiles.md): materials linked to authored cross-sections.
- [Material properties](material-properties.md): additional typed single
  values on the same IFC material, including all nine `Pset_MaterialOptical`
  members: three transmittance, two emissivity, and four reflectance
  properties. Front and back retain the material source's labels. The
  five `Pset_MaterialHygroscopic` members cover two vapor resistance
  factors, isothermal moisture capacity, vapor permeability, and
  moisture diffusivity.
- [Annex A discovery](annex-a.md): standard property and quantity definitions.
  `sculta-ifc schema --annex` lists templates without changing the model.
- [Document and library references](wide-references.md): authored
  provenance without opening or fetching any resource.
- [Occurrence attribute catalog](schema/wide-occurrences-v1.json):
  class-specific fields, units, and enumeration choices.
- [Schema-driven records](schema-records.md): additional model-authored
  IFC entities and relationships. `sculta-ifc schema --wire` prints the
  IFC field and type dictionary used for these records.
- [Coverage and checkpoint process](IFC-COVERAGE-PROCESS.md) and
  [Sculta base bugs](BASE-CODE-BUGS.md).


The add-on does not ship a materials database, a list of physical
materials, or default physical material values. Add material data to your
model only when it belongs there. The exporter writes the values you supply; it does not
look up values or calculate missing thermal properties.

Authored IFC GlobalIds are kept. IDs allocated for anonymous objects or
relationships are exchange identifiers, not a promise of identity
between edits or exports. Put a GlobalId on a model object when your
workflow needs to reference it or track it across files.

## Verification

From the standalone build directory, run:

    cargo test --locked --offline --release

The latest checkpoint identifies the tested add-on commit, exact unchanged
Sculta dependency, frozen binary hash, coverage entries, and readback
test results. Only those entries are credited as tested.

The exporter checks whether it can encode the supplied facts. It does not
check whether the design is complete, repair the model, infer a thermal
boundary, or run a simulation. The [independent qualification tests](tests/qualification/README.md)
read files back and compare them to the source objects, geometry and metadata.

This is not IFC import, support for every IFC entity, or certification
for a buildingSMART model view. IFC4X3_ADD2 STEP text is the output format.

## Apply a patch to the Git checkpoint

Extract the Git checkpoint ZIP. It contains the `.git` directory and the
tracked source files. Keep `.git` and do not run `git init` again.

1. Run `git rev-parse HEAD`. It must match the patch's base commit.
2. Apply updates in order. To reproduce the published commit IDs, use:

   ```sh
   git -c user.name=Codex -c user.email=codex@openai.com am --committer-date-is-author-date /path/to/update.patch
   ```

   These options apply only to this command. They do not change your Git configuration.
3. Run `cargo test --locked` from the repository root.

If `git am` reports a conflict, abort with `git am --abort` before using a
different checkpoint or updating local changes. If you have an older
source-only ZIP without `.git`, start from the Git checkpoint ZIP instead.
