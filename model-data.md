# Optional IFC model data

`sculta-ifc` exports the evaluated Sculta-Pipe scene to buildingSMART IFC 4.3.2.0 (`IFC4X3_ADD2`). The scene is the geometry input. Use a single `.sculta` file; the whole-model command does not need a sidecar manifest. A plain script needs no IFC annotations.

```sh
target/release/sculta-ifc export --script model.sculta --out model.ifc
target/release/sculta-ifc schema > sculta-ifc-model-data-v1.json
target/release/sculta-ifc schema --wire > ifc4x3-add2-wire.json
target/release/sculta-ifc schema --annex > ifc4x3-add2-annex-a.json
```

The schema command is read-only. It prints [JSON Schema Draft 2020-12](schema/model-data-v1.json) for the annotation JSON, with marker and target schema information in `x-sculta-ifc`. Validate this JSON without connecting to an IFC service. The default Sculta CLI, MCP, HTTP and WASM builds do not change. Rust clients can call `sculta_ifc::model_data::model_data_schema()` directly. JSON structural validation is not a geometry or IFC conformance test; it cannot establish that a scene contains a selected occurrence.

### Discovery from tools and agents

Read the schema files or invoke the add-on's schema commands from the tool or agent. The model-data schema describes the comment block. The EXPRESS wire dictionary describes IFC entities, fields and types for `ifc_records`. The [Annex A dictionary](annex-a.md) lists standard property and quantity templates. These commands do not evaluate the model. The add-on does not modify the Sculta MCP server. See the [standalone build instructions](README.md#export-a-model).

## Edit metadata in place

```text
units("m")
north_wall = box(4, 0.20, 3)
beam = box(2, 0.16, 0.22)
# sculta-ifc:begin v1
# {
#   "objects": [
#     {
#       "select": {"kind":"part","name":"north_wall"},
#       "ifc_class": "IfcWall",
#       "id": "0000000000000000000001",
#       "name": "North wall"
#     }
#   ]
# }
# sculta-ifc:end
```

One optional block is allowed. Both markers must be standalone `#` comments; prefix each JSON line with `#`. Indentation and CRLF files are accepted. Markers in Sculta strings or trailing comments are not directives; `//` is not Sculta-Pipe comment syntax. Unknown keys, unknown versions and malformed blocks are errors for the IFC exporter. Regular Sculta execution treats the block as comments and does not change.

The wall is enriched. The unannotated beam stays in the inventory and is exported. An annotation cannot exclude an occurrence or change a source transform. Optional authored placement is an IFC reference frame in scene-world coordinates with positive Z rotation in degrees, not a second geometry transformation. The writer expresses that frame relative to the actual authored IFC association when needed.

### Choose exactly one occurrence

| Field | Rule |
|---|---|
| `kind` | `part` for a named baked part or `instance` for a lightweight placement. |
| `name` | Exact and case-sensitive displayed occurrence name. An instance set with multiple members normally uses names such as `pin_0`. |
| `group` | Optional exact normalized Sculta group path; matching only, not a new group. |
| `ordinal` | Optional zero-based index among same kind/name candidates after group filtering, in Sculta placed-node order. |

Without an ordinal the selector must match exactly one occurrence. A stale selector, ambiguous selector or two annotations for the same occurrence is an error. When two instance sets display the same name, group first if it makes them distinct. The ordinal may change if colliding placements are added, deleted or reordered. Keep an authored IFC GlobalId for persistent identity across edits; the selector is a binding, not that identity. [Synthetic selector example](tests/fixtures/whole_model_data/model.sculta).

Without `select`, an object record declares an authored entity with an explicit `ifc_class` (for example a storey or distribution port with no scene geometry). An ID is needed only for a persistent identity or to name a relationship endpoint. An author may omit unused technical IDs. Authored IDs are the exact case-sensitive 22 IFC characters, not numeric row IDs or material keys.

## Authoring record families

| Key | Purpose |
|---|---|
| `project`, `objects` | Optional project labels and occurrence semantics. Authored details such as Tag and PredefinedType are distinct from source display names and mesh tags. No required wall, site, building or storey. |
| `relationships` | Explicit directed `kind`, `relating_id`, and `related_ids`. Supported kinds are `aggregates`, `nests`, `contains`, `references`, `groups`, `groups_by_factor`, `adheres_to`, `assigns_systems_to_port`, `assigns_history_to_equipment`, `assigns_history_to_spaces`, `positions_products_by_grid`, `assigns_products_to_task`, `connects_structural_member_to_point`, and `connects_structural_member_to_curve`. A relationship targets authored GlobalIds. |
| `objective_associations` | Explicit qualitative design objectives attached to existing native products. No objective is evaluated. |
| `classification_associations` | Attach existing authored classification reference resources to explicit native products or product types. No catalog lookup or automatic assignment. |
| `approval_associations` | Link existing authored approval records to explicitly selected native products or product types. No review or approval is performed. |
| `element_connections` | Authored [direct element connections](#direct-element-connections), for example a wall bearing on an authored slab surface or a point where an eave meets a roof panel. |
| `path_connections` | Authored [IFC path connections](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelConnectsPathElements.htm), for example wall corners and T-junctions. See the fields below. The geometry of the joined elements does not change. |
| `realizing_element_connections` | Authored element connections realized by existing objects, for example two plates joined by specified bolts. Can include authored points, a planar interface, 3D connection polylines, or an existing authored volume. |
| `element_interferences` | Authored [interference links](#element-interferences) between two physical elements or two spatial elements. No overlap is computed. |
| `zones` | Authored `IfcSpatialZone` type and explicit member spaces. Membership does not reparent rooms. See [room group versus spatial zone](#room-group-versus-spatial-zone). |
| `presentation_layers` | Named presentation membership referencing authored occurrence IDs. In IFC this binds shape representations, not construction layers or thermal properties. |
| `space_boundaries` | Authored endpoints, optional space-local polygon, classifications, parent and corresponding boundary. A polygon can supply its normal through its point order. A relationship may omit geometry or a corresponding boundary; the exporter does not infer a partner or enforce boundary coverage. An explicit first-level row may instead reference one authored extruded or already-faceted space-side connection resource. |
| `openings` | Explicit opening or voiding feature occurrence, its host ID, and `BODY` or `REFERENCE` mode. Optional `voids_name` and `voids_description` describe only the host relationship. Fillings are available for `IfcOpeningElement` only. See [opening host text](#opening-host-text), [opening fillings](#opening-fillings) and [voiding features](#voiding-features). |
| `projections` | Authored [projection elements and host links](#architectural-projections), for example a separate solid pilaster attached to a wall. |
| `materials`, `material_assignments`, `layer_assignments` | Authored physical materials, optional direct assignment, or ordered layer membership. Source styles and author physics are separate. No catalog, guessed properties, or name matching. See [material layer metadata](#material-layer-metadata) and [material layer edge offsets](#material-layer-edge-offsets). |
| `element_thermal` | Authored assembly U-value on an existing wall, slab, roof, window, door or curtain wall. On a door or window, SHGC, visible light transmittance and direct solar transmittance are separate fields. |
| `types`, `classifications`, `quantities` | Authored type definitions and assignments, external classification identifiers, and explicit typed quantities. No inferred class or quantity. |
| `true_north`, `georeferencing` | Optional nonzero model-space 2D direction; authored projected CRS and map conversion are separate and optional. Coordinates are map coordinates; scale maps one source scene unit to map units. |
| `systems`, `port_connections` | Authored distribution systems, explicit spatial service references and distribution-port connections. Omit `systems[].member_ids` or use `[]` for a system without assignment. Supply `assignment_id` only with at least one member. The exporter infers no members, containment or port ownership. |
| `flow_control_connections` | Authored [sensing and control links](#flow-control-connections) between existing distribution occurrences. |
| `ifc_records` | Additional IFC records with exact EXPRESS field names, typed values and references. See [schema-driven records](schema-records.md). |

### Voiding features

- In `objects`, use [`IfcVoidingFeature`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcVoidingFeature.htm) for an explicitly modelled subtraction feature, such as a notch. Supply its authored GlobalId, optional predefined type, and its own geometry or placement when present.

- In `openings`, identify that feature once and supply the existing host element's GlobalId and the desired mode. The add-on writes one [`IfcRelVoidsElement`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelVoidsElement.htm). Use `BODY` for the supplied cutter Body and a host whose authored geometry does not include that cut. Use `REFERENCE` for the existing reference-only export of a supplied cutter alongside a host that already contains the cut. The add-on does not cut or resize the original host.

- The IFC [subtraction feature rules](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFeatureElementSubtraction.htm) require one host and exclude using the feature as a host for another cut or as a filling. The feature cannot have direct spatial containment. `IfcRelFillsElement` supports an `IfcOpeningElement` as its opening; it does not support an `IfcVoidingFeature`.

- Omit both filling fields for an authored voiding feature. Legacy opening and raw IFC paths remain available. The feature does not imply a design, member capacity, or receiver-specific result.

### Opening host text

- Optional `openings[].voids_name` and `openings[].voids_description` map to the existing [IfcRelVoidsElement](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelVoidsElement.htm) `Name` and `Description` only. They do not name the host, opening, voiding feature or its fillings.
- Name accepts up to 255 Unicode characters. Description is IFC text. Omit a field or use null to leave it unset; an authored empty string stays empty. Text does not change the supplied IDs, placement, shape, cut mode or existing filling links.

### Opening fillings

- Declare the actual host, opening, and filling occurrences in `objects`. The host and each filling must resolve to an authored `IfcElement` occurrence; the opening must be an `IfcOpeningElement`.
- Use `openings[].filling` for one authored filling, or `openings[].fillings` for a list. Each item has `id` and optional `fills_id`. For example, use the authored door and its separate transom window as two list items.
- Either form can carry optional `name` and `description` for its exact `IfcRelFillsElement.Name` and `.Description`. These fields describe only that relationship, not the opening, door or window product. Name accepts up to 255 Unicode characters; Description is IFC text. Omit a field or use null to leave it unset; an authored empty string stays empty. No text is inferred.
- If both fields are supplied, the exporter writes the singular entry first, then the list in its authored order. Omit the list or use `null` or `[]` to preserve the singular behavior.
- The exporter writes one [IfcRelFillsElement](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelFillsElement.htm) per pair. An [IfcOpeningElement](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcOpeningElement.htm) can have multiple fillings; any one [IfcElement](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcElement.htm) can fill at most one opening. Do not assign a filling from either native field again through `ifc_records`, even to the same opening. Use distinct filling elements for separate links.
- The authored opening still has exactly one native host relationship. Adding a filling does not add another cut, move world geometry, or infer a door, window, or containment relationship. This describes IFC4X3_ADD2, not a model view or receiver that imposes a smaller subset.

`systems[].long_name` writes the optional [IfcDistributionSystem.LongName](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDistributionSystem.htm) label independently of `name`. Omit it or use `null` to leave it unset. An authored string, including an empty string or surrounding spaces, is preserved. Limit: 255 Unicode characters.

The JSON schema describes how to encode authoring data. The exporter checks the applicable IFC classes, enum members, references and geometry. If it cannot encode an authored field in a supported IFC entity, it should fail with a diagnostic, not silently lose that field. Canonical model concepts are defined in the [buildingSMART IFC 4.3.2.0 documentation](https://ifc43-docs.standards.buildingsmart.org/IFC/RELEASE/IFC4x3/HTML/).

Use [`objects[].reference_swept_disk_solid`](reference-swept-disk.md) to attach a separately authored solid or hollow swept disk to an existing Body. It does not derive a sweep from an Axis, a Body, or a port.

### Authored curtain wall U-value

- Give the GlobalId of an existing native `IfcCurtainWall` in `element_thermal[].element_id`. Supply the assembly value as `common.u_value_w_m2_k` in W/(m²·K), with optional `pset_id` and `relationship_id`. The exporter writes `ThermalTransmittance` in [`Pset_CurtainWallCommon`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_CurtainWallCommon.htm) as an `IfcThermalTransmittanceMeasure` with that unit, even when the model geometry uses millimetres.
- On the same occurrence, supply this set through only one route: `element_thermal`, `property_sets`, or `ifc_records`. A separate occurrence or type can use its own set with the same IFC name. The exporter reports a decimal it cannot write without changing its value.
- This field attaches to the occurrence, not its type, glazing, or constituent parts. The exporter keeps the supplied value and existing geometry and relationships. It does not derive the assembly value, assign a material, or create optical data. Omit the row if there is no authored value. The schema-record and door/window glazing paths stay separate.

### Ventilation duct sealant

- In an authored `Pset_DistributionSystemTypeVentilation` on an existing
  `systems[]` entry with `predefined_type: "VENTILATION"`, use an optional
  top-level member:
  `{"kind":"material_reference","name":"DuctSealant","material_key":"sealant-a"}`.
- `material_key` is an exact, case-sensitive `materials[].key`. It identifies the
  existing `IfcMaterial` record, including when the same material is already
  used in an authored material association. This property does not assign that
  material to a duct or fitting. Leave it out when no sealant reference was
  authored. Optional `specification` and `usage_name` keep their existing IFC
  text roles. No nominal value, unit, or duplicate material is added.
- `kind: "reference"` with `property_reference: {"ref":"record-key"}` still uses
  the existing authored record route. Its omission/null behavior is unchanged.
- References: [Pset_DistributionSystemTypeVentilation §6.2.4.20](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_DistributionSystemTypeVentilation.htm),
  [IfcPropertyReferenceValue §8.16.3.11](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPropertyReferenceValue.htm),
  [IfcObjectReferenceSelect §8.16.2.2](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcObjectReferenceSelect.htm).

### Equipment clearance surfaces

- `objects[].clearance_surfaces` is optional. Its distinct aliases refer to authored IfcRectangularTrimmedSurface records with IfcPlane bases. Values, trim senses, placement, and axes stay as authored. Use the equipment occurrence's local IFC project units, not world coordinates.
- The equipment must already have an IFC placement from a selected occurrence or authored placement. A Body is optional. When supplied, the exporter adds one separate Clearance/Surface3D representation without replacing Body or Reference.
- Omit the field or use null to leave Clearance absent. An explicit empty list cannot form an IFC representation. No surface, envelope, spacing, relationship, or clash result is generated.
- Reference: [IFC Clearance Geometry §4.1.7.1.6](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/concepts/Product_Shape/Product_Geometric_Representation/Clearance_Geometry/content.html), [IfcShapeRepresentation](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcShapeRepresentation.htm), [IfcRectangularTrimmedSurface](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRectangularTrimmedSurface.htm).

### Authored product shape aspects

- Use `objects[].shape_aspects` to attach existing authored [`IfcShapeAspect`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcShapeAspect.htm) records. Each entry is `{"ref":"record-key"}`, using the exact key from `ifc_records`.
- The occurrence must already have an [`IfcProductDefinitionShape`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcProductDefinitionShape.htm). Leave the aspect's `PartOfProductDefinitionShape` unset. The exporter writes this one owner reference. It rejects a second attachment or replacement of an existing owner.
- Supply each aspect's shape representations, name, optional description, and IFC logical value in the authored record. Keep the shape representation models owned by the aspect, separate from models owned directly by a product definition or a representation map. See [`IfcShapeModel.WR11`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcShapeModel.htm).
- To identify parts for [`IfcMaterialConstituent`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMaterialConstituent.htm), supply the same authored name on the constituent and corresponding shape aspect, for example `Glazing`. The exporter adds no label, material, shape, instance or placement, and does not change the existing Body. Omit the list or supply null or an empty list for the previous behavior.

### Host-relative distribution port frame

- Use `port_frame` on an authored IfcDistributionPort with an explicit GlobalId and no selected Body. `host_id` is the existing placed IfcDistributionElement occurrence linked by the exact authored nests relationship. `origin` is in that host's local coordinates using the scene length unit.
- Supply `axis` (local Z) and `ref_direction` (local X reference) as two finite, nonzero, nonparallel unitless vectors, or omit both. Direction ratios may be rescaled by a positive factor without changing direction. If omitted, IFC leaves both fields unset.
- Use `port_frame` or the existing world-space `placement`, not both. This native route supports ports with no placement children or native curve representations. It does not create a host placement, shape, nest, system, or connection. The raw IFC record path is unchanged.
- See [IfcDistributionPort placement use](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDistributionPort.htm), [IfcLocalPlacement](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcLocalPlacement.htm), and [IfcAxis2Placement3D](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcAxis2Placement3D.htm).

### Authored product view assignment

- Use `relationships[].kind: "assigns_to_product"` for an explicit [IfcRelAssignsToProduct](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelAssignsToProduct.htm) between existing authored construction views. Supply an `IfcProduct` or `IfcTypeProduct` GlobalId as `relating_id` and existing `IfcProduct` occurrence GlobalIds in `related_ids`. For example, assign a separate precast assembly to its architectural slab view. This does not aggregate, contain, place, type, or add geometry to a product. The separate systems-to-port authoring kind is unchanged.

### Authored structural member connections

- Use `relationships[].kind: "connects_structural_member_to_point"` for an explicit [IfcRelConnectsStructuralMember](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelConnectsStructuralMember.htm). Put the existing authored `IfcStructuralCurveMember` GlobalId in `relating_id`. Put exactly one existing authored `IfcStructuralPointConnection` GlobalId in `related_ids`. Define the analytical objects separately in `ifc_records`.
- Use `relationships[].kind: "connects_structural_member_to_curve"` for the same member role and exactly one existing authored [IfcStructuralCurveConnection](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcStructuralCurveConnection.htm) GlobalId in `related_ids`. For example, connect an existing analytical beam member to an already authored line along a bearing edge. This exports only the explicit link, not a new support or a change to either item.
- Both routes write the member as `RelatingStructuralMember` and the connection as `RelatedStructuralConnection`. The point route can also put an authored [IfcBoundaryNodeCondition](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcBoundaryNodeCondition.htm) or [IfcBoundaryNodeConditionWarping](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcBoundaryNodeConditionWarping.htm) in `AppliedCondition`: set `applied_condition_ref` to an exact `{"ref":"key"}` for that existing `ifc_records` record. Leave it omitted or null to leave the slot unset. This is the link's condition; any condition authored on the point itself stays separate.
- On the point route, `condition_coordinate_system_ref` can reference an authored [IfcAxis2Placement3D](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcAxis2Placement3D.htm) from `ifc_records`. It writes `ConditionCoordinateSystem` in the relating member's local frame, independently of any condition on the link or the node. Omit it or use null to leave the slot unset. The exporter keeps the supplied origin and directions; it does not compute a world frame.
- On the curve route, set `supported_length` to an authored JSON number for the length or width along the connection. The exporter writes the decimal value to `SupportedLength` in the IFC project length unit; it does not calculate the value from either object. Omit it or use null to leave it unset.
- The curve route leaves `AppliedCondition` and `ConditionCoordinateSystem` unset. Both routes leave `AdditionalConditions` unset. The point route leaves `SupportedLength` unset. The schema-record route is unchanged.
- Omit the row to omit this link. Other authored links remain as supplied. The exporter does not invent analytical nodes, geometry, conditions, loads or analysis models. It does not change the physical model or run a structural analysis. [Synthetic point fixture](tests/fixtures/structural-member-point/README.md) and [line fixture](tests/fixtures/structural-member-curve/README.md).

### Authored design objective associations

- Define an existing [IfcObjective](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcObjective.htm) with an explicit key in `ifc_records`. Use that exact key in `objective_associations[].objective_ref.ref`.
- Give existing native `IfcProduct` occurrence GlobalIds in `related_ids`. For example, link an authored renovation objective to the roof assembly and its existing skylight. Each supplied row writes one [IfcRelAssociatesConstraint](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelAssociatesConstraint.htm); two rows may share a resource without merging their relationships.
- Supply optional association `id`, `name`, `description`, or `intent` only when authored. The association metadata is separate from objective metadata. Name and Intent accept up to 255 Unicode characters, with authored empty labels distinct from omission. Omitted or null metadata stays unset. An omitted or null list, or an empty list, adds no association.
- This native route preserves the objective and products. It does not evaluate the objective, generate criteria, modify geometry or infer other associations. The raw record path remains available for other IFC constraint resources and endpoints. [Synthetic roof and skylight test](tests/fixtures/design-objective-association/README.md).

### Authored classification reference associations

- Define a concrete [`IfcClassificationReference`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcClassificationReference.htm) by key in `ifc_records`. The existing authored resource can point to its catalog or a parent reference, or leave its own source unset as allowed by IFC. This attachment does not create, flatten, change, look up, or deduplicate the reference or its source hierarchy.
- In `classification_associations[]`, put the exact resource key in `reference_ref.ref`. Supply `object_ids` as one or more distinct GlobalIds of existing native `IfcProduct` occurrences or `IfcTypeProduct` definitions, such as a selected roof and its authored roof type. A type association does not add direct associations to its occurrences. Raw product and type records and unrelated endpoints remain outside this native route. For other released association roles, retain the raw schema-driven route.
- Each row writes one [`IfcRelAssociatesClassification`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelAssociatesClassification.htm). An optional explicit `id` preserves its GlobalId; omission or null uses the existing technical ID allocation. Separate authored relationships may reuse the same resource or product and are not merged. Association text is unset; reference metadata stays authored on the original records.
- Omit the list or supply null or an empty list to leave the resources unattached by this route. The existing inline `classifications` and raw `ifc_records` paths are unchanged. The association does not alter shape, containment, product classification type, or placement. [Synthetic pitched-roof example](tests/fixtures/classification-reference-association/README.md).

### Authored approval associations

- To attach an existing review record to installed equipment or a reusable product type, use `approval_associations[]` with `approval_ref: {"ref":"existing-key"}` for an already authored [`IfcApproval`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcApproval.htm) in `ifc_records`.
- Supply distinct, case-sensitive `object_ids` of existing native `IfcProduct` occurrences or `IfcTypeProduct` definitions, and the relationship's own `id`, `name`, or `description` when authored. `name` allows up to 255 Unicode characters. Omitted or null text stays unset; empty text stays empty. If the ID is omitted, only an IFC technical relationship identifier is generated.
- The exporter writes one [`IfcRelAssociatesApproval`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelAssociatesApproval.htm) for each supplied row. Separate rows can reference the same record; unused resources are unchanged. The exporter adds no approval record, status, actor, date or action, and changes no member or geometry. For other released target definitions, use the existing [schema-driven records](schema-records.md) route.

### Distribution system origin at a port

- Use `relationships[].kind: "assigns_systems_to_port"` to write an authored [IfcRelAssignsToProduct](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelAssignsToProduct.htm). Put the existing `IfcDistributionPort` GlobalId in `relating_id`. This is IFC `RelatingProduct`.
- Put one or more distinct GlobalIds for existing `IfcDistributionSystem` or `IfcDistributionCircuit` records in `related_ids`. These are IFC `RelatedObjects`. Use exact case for all IDs. An empty set or a repeated ID in the set is an error. Each authored relationship remains separate.
- A port can originate more than one authored group. The assignment adds no port, port ownership, connection, member, system, or inferred operating state. It is separate from group membership and `port_connections`.
- See [IfcDistributionSystem assignment use](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDistributionSystem.htm) and [IfcDistributionCircuit assignment use](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDistributionCircuit.htm). The broader IFC entity remains available via schema-driven `ifc_records`; this native relationship kind handles only system or circuit origins at a distribution port.

### Authored spatial containment text

- Use `relationships[].kind: "contains"` for an existing authored containment relation. Put the existing spatial element in `relating_id` and its explicitly contained products in `related_ids`.
- Supply `name` and `description` on that row to write the optional [IfcRoot fields](https://standards.buildingsmart.org/IFC/RELEASE/IFC_4_3/HTML/lexical/IfcRoot.htm) of [IfcRelContainedInSpatialStructure §5.4.3.52](https://standards.buildingsmart.org/IFC/RELEASE/IFC_4_3/HTML/lexical/IfcRelContainedInSpatialStructure.htm). Name is an IfcLabel of up to 255 Unicode characters. Description is IfcText, subject to the Part 21 encoded string length limit. Omit either field or supply null to leave its slot unset. An empty string stays empty.
- This text describes the relationship, not the storey or the contained products. It does not change membership, placement, geometry, or decomposition. Existing spatial references, automatic relationships, and raw IFC records are unchanged.

### Authored spatial reference text

- Use `relationships[].kind: "references"` to reference an existing product or group from an existing spatial element, separate from containment. For example, a stair contained in the lower storey can have a reference from the upper storey. Put the referencing spatial element in `relating_id` and the referenced members in `related_ids`.
- On that row, `name` and `description` supply the optional [`IfcRoot.Name` and `.Description`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRoot.htm) of the existing [`IfcRelReferencedInSpatialStructure`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelReferencedInSpatialStructure.htm). Name is an `IfcLabel` of up to 255 Unicode characters. Description is `IfcText`, within the standard Part 21 limit for the encoded string. Omission or null leaves that slot unset; an empty string stays empty. The text does not name either endpoint. It does not move, recontain, or reshape any member. The raw IFC, automatic zone references, and separate system service routes are unchanged.
- Existing model-data JSON remains valid without these fields. Rust callers constructing `model_data::RelationshipData` with a struct literal must supply the two new fields (for example, `name: None, description: None`).

### Authored grid positioning dependency

- Use `relationships[].kind: "positions_products_by_grid"` to write [`IfcRelPositions`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelPositions.htm). Put the existing authored [`IfcGrid`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcGrid.htm) GlobalId in `relating_id`. This is IFC `RelatingPositioningElement`.
- Put one or more distinct GlobalIds for existing authored [`IfcProduct`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcProduct.htm) occurrences in `related_ids`. These are IFC `RelatedProducts`. A grid cannot refer to itself in this relationship. Separate authored relationships may refer to the same product.
- This relationship records the supplied dependency only. It does not choose an axis, compute a grid intersection, generate `IfcGridPlacement`, reparent a product, or change its placement, Body, or containment. The raw `ifc_records` route remains available for other IFC positioning elements.

### Authored equipment history assignment

- Use `relationships[].kind: "assigns_history_to_equipment"` to emit
  [IfcRelAssignsToControl](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelAssignsToControl.htm).
  Supply the exact `fields.GlobalId` of an already authored
  [IfcPerformanceHistory](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPerformanceHistory.htm)
  in `ifc_records` as `relating_id`. That history is IFC `RelatingControl`.
- Put one or more distinct GlobalIds for existing native
  `IfcDistributionElement` occurrences in `related_ids`. These are IFC
  `RelatedObjects`. A pump or pipe segment can be a target; a reusable type,
  port, room or system is outside this native route. IDs are case-sensitive.
- Keep the history, its lifecycle phase, and any observations authored
  separately. Omit the relationship to leave the history unassigned. The
  exporter adds no history record, observation, control behavior, placement,
  equipment, port or system. The generic `ifc_records` route is unchanged.
- See [IfcPerformanceHistory §5.2.3.1](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPerformanceHistory.htm)
  and [IfcRelAssignsToControl §5.1.3.23](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelAssignsToControl.htm).
  Here the IFC word “Control” names the assignment entity; this use records a
  history association.

### Authored room history assignment

- Use `relationships[].kind: "assigns_history_to_spaces"` to link one existing
  authored `IfcPerformanceHistory` record to one or more existing native
  `IfcSpace` occurrences. Supply its exact `fields.GlobalId` in `relating_id`
  and distinct room GlobalIds in `related_ids`. A room needs no selected Body.
- Each authored row writes one `IfcRelAssignsToControl` with those roles. A
  separate `assigns_history_to_equipment` row can reuse the same history with
  its own relationship ID and equipment targets. Provide separate native rows
  for rooms and equipment. The existing raw route permits other IFC roles and
  optional relationship text.
- The export makes no history, reading, unit, control behavior, room, or
  spatial link. Optional authored time series and property sets stay on
  the supplied history. Omit the relationship to leave that history unassigned.
- See [IfcPerformanceHistory §5.2.3.1](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPerformanceHistory.htm),
  [IfcRelAssignsToControl §5.1.3.23](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelAssignsToControl.htm),
  and [Pset_SpaceThermalPHistory §7.5.4.90](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_SpaceThermalPHistory.htm).

### Authored group factor

- Set `relationships[].kind` to `groups_by_factor` to write
  [`IfcRelAssignsToGroupByFactor`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelAssignsToGroupByFactor.htm).
- Set `relating_id` to the exact GlobalId of an existing `IfcGroup` or
  subtype. Set `related_ids` to one or more distinct GlobalIds of existing
  `IfcObjectDefinition` members. Do not list the group itself. The endpoints
  may be native objects or authored IFC records with explicit GlobalIds.
- Supply `factor` as one JSON number. It is an
  [`IfcRatioMeasure`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRatioMeasure.htm)
  on the assignment. Zero, signed values and values above one are retained.
  Omission and null fail. No unit, total, balancing calculation or inferred
  membership is added. The exporter leaves `RelatedObjectsType` unset.
- An ordinary `groups` row written without a factor keeps its existing
  behavior. This relationship is in the release; its presence does not
  imply support in every IFC subset or receiver.

### Room group versus spatial zone

- Write an [IfcZone](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcZone.htm) with `objects[].ifc_class: "IfcZone"`. This IFC class has no shape or placement. Supply no occurrence selector, placement, or predefined type. Use optional `name`, `object_type`, and `long_name` as authored. `long_name` is an optional IFC label of at most 255 characters; a supplied empty label is distinct from an omitted label.

- Use `relationships[].kind: "groups"` to write [IfcRelAssignsToGroup](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelAssignsToGroup.htm). The `relating_id` is the group zone. The `related_ids` identify authored `IfcSpace`, `IfcZone`, or `IfcSpatialZone` records allowed by `IfcZone.WR1`. Omit the relationship for a zone without members.

- A room can belong to more than one group. An authored group's members can include another group zone. A group cannot contain itself, and the published application rule excludes indirect cycles. This does not move, contain, or reparent rooms.

- [IfcSpatialZone](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcSpatialZone.htm) is a separate spatial class with optional placement and geometry. Existing spatial-zone and generic group routes do not change. No zone name implies a thermal model, hierarchy, or membership.

### Authored asset groups

- To group modeled items under an existing [IfcAsset §6.4.3.1](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcAsset.htm), declare the asset in `ifc_records` and give it an explicit IFC GlobalId. For example, an existing roof assembly and skylight may be grouped as one asset for maintenance.
- Use `relationships[].kind: "groups"`, set `relating_id` to that GlobalId, and name the existing native `IfcObjectDefinition` members in `related_ids`. Supply a nonempty list of distinct IDs. The optional relationship `id` preserves an authored GlobalId. Do not use a file-local alias in place of the asset GlobalId.
- The exporter writes one [IfcRelAssignsToGroup §5.1.3.24](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelAssignsToGroup.htm). One item may belong to multiple groups. Omitting the relationship leaves the asset unassigned. The exporter does not create an asset, find members, compute costs, copy an owner, move or recontain geometry, or change existing group and raw record behavior.

### Material layer metadata

- Use `element_id` for an occurrence, or set `type_id` to the GlobalId of an existing authored `IfcElementType` for an unpositioned layer set. Supply exactly one target. The type gets one authored [`IfcRelAssociatesMaterial`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelAssociatesMaterial.htm). This does not add occurrence associations, and an existing authored occurrence material remains the override.
- With `type_id`, omit `axis`, `sense`, `offset`, `wall_axis`, `reference_extent`, and `layers[].offsets`. The type association remains unpositioned.

- To use the exact authored set on one positioned `IfcWall`, `IfcSlab`, or `IfcPlate`, supply `element_id`, `from_type_id`, `axis`, `sense`, and `offset`. `from_type_id` is the GlobalId of its explicitly assigned `IfcWallType`, `IfcSlabType`, or `IfcPlateType`. Use `axis: "AXIS2"` on a wall or `axis: "AXIS3"` on a slab or plate. Slab and plate offsets are relative to the extrusion base, as in literal usage. `wall_axis` applies only to a wall. Supply `reference_extent` only when authored.

- Omit `layers` or use `[]` for reuse. Omit usage-side set `name` and `description`; those remain on the source type set. The selected type must have one ordinary authored layer set. Each selected occurrence gets its own [IfcMaterialLayerSetUsage](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMaterialLayerSetUsage.htm) with `ForLayerSet` pointing to the same set as the type association. The exporter does not copy layers or infer reuse for other occurrences.

- The existing layer fit check runs on the explicit usage and selected stack. A slab in this positioned route uses the existing rectangular swept Body without a wall Axis. A requested Body map still requires an existing shared native map; the export reports a conflict when the positioned Body and map cannot both be preserved. Other material associations, mapped-only output and the raw record route remain unchanged.

- Use `layer_assignments[].description` to supply [`IfcMaterialLayerSet.Description`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMaterialLayerSet.htm) for the whole layer set, including a set referenced by `IfcMaterialLayerSetUsage`. It is IFC text, separate from the set name and any `layers[].description`. An empty string stays empty. Omit the field or use `null` to leave it unset.

- Use `layer_assignments[].layers[].description` for the layer's IFC `Description` and `category` for its IFC `Category`. The add-on keeps the supplied text. The category limit is 255 characters.

- Use `layer_assignments[].layers[].priority` to write the layer's IFC `Priority`. [IfcMaterialLayer.NormalizedPriority](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMaterialLayer.htm) requires an integer from 0 through 100. An explicit 0 is a value; it differs from omission.

- Omit a field or use `null` to leave it unset. An authored empty description or category stays empty. This applies to both an ordinary layer and a layer with edge offsets.

- The exporter writes the supplied layer data. It does not choose priorities, calculate layer intersections, or change Body, Axis, placement, layer order, materials, thickness, ventilation or offsets.

### Authored positioned plate layers

- To position a supplied layer set on an existing [`IfcPlate`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPlate.htm), give its exact `element_id`, a nonempty literal `layers` list, `axis: "AXIS3"`, `sense`, and `offset`. Omit `wall_axis`. Literal layers remain independent of any plate type association. To reference the exact set on the assigned `IfcPlateType`, use `from_type_id` instead of literal layers. See [IfcPlate §6.1.3.20.6, Figure F](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPlate.htm#6.1.3.20.6-Concept-usage).
- AXIS3 is the plate's local Z, not a world direction. Offset is measured from the authored body's extrusion profile plane. The add-on uses the existing perpendicular rectangular swept Body encoding and checks that the supplied layer thicknesses, sense, and offset span that body. It retains the solid's geometry and the occurrence placement. No wall Axis, layer, geometry cut, type, or material value is inferred.
- This native route requires an existing representable rectangular solid. A missing, perforated, or unsupported body is not converted to a box. The swept solid has no separate IFC faces for per-face styles; the existing source-appearance metadata remains available. Unpositioned layers, wall/slab usage and shared layer sets, and authored raw IFC records remain separate and unchanged. See [IfcMaterialLayerSetUsage §8.10.3.8](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMaterialLayerSetUsage.htm).

### Material layer edge offsets

- Use `layer_assignments[].layers[].offsets` to write [IfcMaterialLayerWithOffsets](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMaterialLayerWithOffsets.htm). The two entries in `values` are signed lengths in the scene unit. The first is relative to the lower edge; the second is relative to the upper edge.

- Supply the offset `direction` as `AXIS1`, `AXIS2`, or `AXIS3` on the existing local frame. This axis must differ from the stacking `axis`. For example, an explicitly modelled wall can have stacking axis `AXIS2` and cladding edge offsets along `AXIS3`.

- Supply `layer_assignments[].reference_extent` for the positioned [IfcMaterialLayerSetUsage](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMaterialLayerSetUsage.htm). The value is an authored positive length. The released IFC application rules require it when a layer has edge offsets. The IFC schema leaves it optional for ordinary layer usage.

- Use the existing `axis`, `sense`, and `offset` fields for the stack placement. Edge offsets do not change layer order, material, thickness or ventilation. The add-on does not infer a reference extent, move or cut a Body or Axis, or add a layer.

- Omit `offsets` or use `null` to keep the ordinary layer. Omit `reference_extent` or use `null` to keep the ordinary usage slot unset when there is no offset layer.

### Space boundary coordinates

- A supplied polygon on either scope must bound one planar region. The writer
  refuses a self-crossing or collapsed outline and retains the authored order,
  winding, and coordinates of valid outlines. Concave loops and straight
  sequences with intermediate vertices are supported. Omitted geometry stays unset.

- `polygon` and its optional `normal` describe the interface in the relating space's local frame.
- `surface_on_related_element` optionally describes that same interface in the related element's local frame. It has a required `polygon` and an optional `normal`. It requires the space-local polygon.
- Both polygons use scene length units. The exporter writes them as the two surfaces of one [IfcConnectionSurfaceGeometry](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcConnectionSurfaceGeometry.htm). Author both descriptions of the same interface. The exporter does not infer, move, or reconcile them.
- Omit the field for a space-only surface. Omit both polygons for a relationship without geometry.

### Direct element connections

- Supply distinct `relating_id` and `related_id` of existing IFC elements. Optional `id`, `name`, and `description` belong to the [`IfcRelConnectsElements`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelConnectsElements.htm) relationship.
- Omit `connection_geometry`, `connection_curve_geometry`, `connection_point_geometry`, and `connection_volume_ref` for a relationship without geometry. Supply at most one non-null form. For a planar surface use `connection_geometry` with `surface_on_relating_element` and optionally `surface_on_related_element`. When both surfaces are supplied, author both descriptions of the same interface.
- A surface is one simple planar outer `polygon` with at least three distinct 3D vertices, in the corresponding element's local frame and scene length units. An optional nonzero `normal` defines its orientation; omission uses the authored vertex order. The polygon may repeat its first vertex at the end.
- The exporter writes the supplied outlines as [`IfcCurveBoundedPlane`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCurveBoundedPlane.htm) in [`IfcConnectionSurfaceGeometry`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcConnectionSurfaceGeometry.htm). It does not infer a second surface or move, trim, or combine either Body.
- Each endpoint surface may supply `inner_boundaries`: an array of closed planar loops in the same element-local frame and scene length units as its outer polygon. Each loop has at least three distinct points and may repeat the first point at the end. An omitted, null, or empty array adds no inner boundary.
- With inner boundaries, the IFC region lies on the `N × T` side of each directed boundary. In the plane's right-handed two-dimensional coordinates, list the outer loop counterclockwise and each inner loop clockwise. The exporter keeps authored loop and point order. Inner loops must lie strictly inside the outer loop and must not intersect, touch, or nest.
- This field describes the contact surface. It does not require or generate an opening or change an existing `IfcRelVoidsElement`. Author interior boundaries separately for both endpoint frames when both surfaces are supplied.

- For a roof ridge, valley, or another linear interface, use `connection_curve_geometry` with `curve_on_relating_element` and optionally `curve_on_related_element`. Each is an ordered polyline of at least two 3D points in its own element's local frame and scene length units. Consecutive points must be distinct. A closed polyline may repeat its first point at the end.
- This form writes [`IfcConnectionCurveGeometry`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcConnectionCurveGeometry.htm) with authored `IfcPolyline` records. The exporter leaves an omitted related curve unset. It does not derive points from the bodies, reconcile the endpoint curves, change a placement, or edit the bodies.

- For an explicitly modelled point contact, supply `connection_point_geometry.point_on_relating_element` as Cartesian `[x, y, z]`. Supply `point_on_related_element` only if it exists in the authored data. Each point is in its own element-local frame and in scene length units. The exporter writes plain [`IfcConnectionPointGeometry`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcConnectionPointGeometry.htm); the optional related point remains unset when omitted. This form does not select a point, match the two points, move either Body, or add a fastener.

- For a supplied contact volume, set `connection_volume_ref: {"ref":"volume-key"}`
  to one existing authored [IfcConnectionVolumeGeometry](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcConnectionVolumeGeometry.htm)
  in `ifc_records`. The required relating solid or shell and optional related
  solid or shell stay in their supplied endpoint frames. Use this field
  instead of the point, curve, or surface fields; omission or null leaves it unset.
  The exporter does not create, align, or calculate the volume or change either Body.
  Rust callers constructing `ElementConnection` by literal can set
  `connection_volume_ref: None` for previous behavior.

### Path connections

- `relating_id` and `related_id` are distinct authored element GlobalIds. An optional `id` identifies the relationship itself. Omitting `id` lets the exporter allocate it.
- Supply `relating_connection_type` and `related_connection_type` separately. The IFC values are `ATSTART`, `ATEND`, `ATPATH`, and `NOTDEFINED`.
- `relating_priorities` and `related_priorities` are ordered lists of integers from 0 to 100. Omission writes an empty list. No layer priority is inferred.
- Optional `connection_geometry` supplies `curve_on_relating_element` and, optionally, `curve_on_related_element`. Each is a 2D polyline in its element's local XY frame and scene length units. Neither curve is reconstructed from the wall mesh.
- The connection does not trim, merge, or move a wall. Supply the actual wall geometry separately.

### Existing task assignments

- Use `relationships[].kind: "assigns_products_to_task"` to write one [IfcRelAssignsToProcess](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelAssignsToProcess.htm). Set relating_id to an explicitly authored [IfcTask](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcTask.htm) GlobalId in ifc_records. Set related_ids to the existing native IfcProduct occurrence GlobalIds on which the task operates.
- Optional `operation` writes the authored IFC Name as an IfcLabel. Omission or null leaves Name unset. Different tasks may refer to the same product.
- Optional `quantity_in_process_ref: {"ref":"<key>"}` binds the existing [IfcMeasureWithUnit](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMeasureWithUnit.htm) record with that exact key in `ifc_records` to `QuantityInProcess`. Supply both the measure's `ValueComponent` and its `UnitComponent` in the raw record. The exporter keeps both as authored, independent of the IFC project unit. Omission or null leaves `QuantityInProcess` unset. Do not supply this reference on any other native relationship kind.
- This links task and product records. It does not derive quantities from geometry, calculate or convert values, generate units or tasks, schedule work, change containment or modify products. Raw IFC process links remain available and unchanged.

### Existing 2D annotation fill area

- On an authored `IfcAnnotation` with an explicit placement, set `annotation_fill_area_ref: {"ref":"<authored key>"}`. The key names an existing [IfcAnnotationFillArea](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcAnnotationFillArea.htm) in `ifc_records`. The exporter references that exact area in `Annotation/Annotation2D` under the project's shared 2D Plan context, as specified for [IfcAnnotation](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcAnnotation.htm).
- Supply the outer ring as a separately authored closed 2D `IfcPolyline`. Each optional inner ring can be a closed 2D `IfcPolyline` or an existing [IfcIndexedPolyCurve](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcIndexedPolyCurve.htm) using an authored `IfcCartesianPointList2D`.
- For implicit indices, omit `Segments` or use null and repeat the exact first XY pair at the end. For explicit indices, supply consecutive straight [IfcLineIndex](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcLineIndex.htm) groups. Each shared endpoint uses the same index, and the final index equals the starting index. The exporter keeps the sequence, winding and all point-bank rows, including unused rows. Explicit arcs and 3D points are outside this attachment.
- Coordinates use the annotation's local XY frame and IFC project length units. The exporter checks simple rings, exact closure and the published interior, nonintersection and non-nesting rules. It reuses the supplied records and keeps IDs, point order, original winding, optional indexed `TagList` and `SelfIntersect`. A fill ring cannot declare self-intersection.
- This field does not fill or cut the building model, create a hatch or other style, move the annotation, infer an inner ring, or modify any Body or existing FootPrint. If the area already has an authored raw style or the annotation has an authored presentation layer, those explicit links stay separate.
- Omit or set the field to null to leave the existing annotation unchanged. Existing standalone raw area records are not automatically attached. Validation qualifies the IFC data and exact planar region, not hatch rendering in a particular viewer.

### Existing 2D annotation text

- On an authored IfcAnnotation with an explicit placement, set `annotation_text_ref: {"ref":"<authored key>"}`. The key names an existing [IfcTextLiteralWithExtent](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcTextLiteralWithExtent.htm) in ifc_records. The exporter attaches that exact text item in Annotation/Annotation2D under the project's shared 2D Plan context. If annotation_fill_area_ref is also supplied, both existing items share the same representation.
- Supply the literal, 2D placement, writing path, plain IfcPlanarExtent, and published [IfcBoxAlignment](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcBoxAlignment.htm) explicitly. Coordinates and extent sizes use annotation-local IFC project length units. The optional direction may stay unset in IfcAxis2Placement2D.
- No text, box, placement, font, style or physical change is generated. Any authored style remains a separate raw IFC link. Omit the field or use null to leave prior behavior unchanged. The IFC text record and its attachment are validated; viewer text display is separate.

### Existing authored first-level boundary surface

- Set `space_boundaries[].level: "first"` and `connection_geometry_ref: {"ref":"<authored key>"}` to retain one authored [IfcConnectionSurfaceGeometry](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcConnectionSurfaceGeometry.htm). Leave the related-element side of that resource unset.
- The existing [IfcSurfaceOfLinearExtrusion](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcSurfaceOfLinearExtrusion.htm) route uses a CURVE profile and positive depth. For a PHYSICAL first-level boundary that is already faceted, the relating space-side resource may instead be an authored [IfcFaceBasedSurfaceModel](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFaceBasedSurfaceModel.htm) with its supplied face sets, faces and loops. That resource is not tessellated by the exporter.
- For a planar circular region, supply an existing [IfcCurveBoundedPlane](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCurveBoundedPlane.htm) with its authored `IfcPlane` and 3D basis, one exact authored 2D [IfcCircle](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCircle.htm) outer curve, and an empty `InnerBoundaries` list. The circle center uses the plane's 2D coordinates. The exporter keeps offsets, radius and directions and does not sample the curve or compute area.
- For a straight polygonal region, supply a closed [IfcPolyline](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPolyline.htm) in the authored plane's 2D UV frame and IFC project length units. Use ordered 2D Cartesian points and close at the exact first coordinates. Supply `InnerBoundaries: []` for a region without holes, or an explicit list of authored closed 2D `IfcPolyline` inner rings. Each ring must lie within the outer ring; the rings must not touch, cross, overlap, or enclose each other at IFC context precision. The exporter keeps the ring and point references, order, winding, UV values, and plane directions. A surface inner ring is separate from a child space-boundary relation: no hole is inferred from a door, window, child boundary, or slab opening. See [IfcCurveBoundedPlane §8.9.3.26](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCurveBoundedPlane.htm).
- For an indexed outer boundary, supply an existing closed 2D `IfcIndexedPolyCurve` with an `IfcCartesianPointList2D` and an explicit empty `InnerBoundaries` list. Give coordinates in the authored plane's UV frame in IFC project length units. The exporter keeps all authored point rows, optional `TagList`, winding, `SelfIntersect` when false or omitted, and the current plane and boundary references.
- For implicit indices, omit `Segments` or use null and repeat the first exact UV pair as the last row. For explicit indices, specify ordered straight [IfcLineIndex](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcLineIndex.htm) groups; each group's final index equals the next group's first index, and the final index of the last group equals the first index of the first group. Endpoints of each used edge must differ at IFC context precision. The exporter checks one simple region, keeps unused point-bank rows and does not reorder points, groups or indices. Circular arc segments are outside this attachment. See [IfcIndexedPolyCurve §8.9.3.35](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcIndexedPolyCurve.htm).
- Use this alias instead of `polygon`, `normal` and `surface_on_related_element`. The raw resource coordinates already use IFC project length units and the relating space local frame. The exporter does not generate, copy or alter geometry, move a product, pair boundaries, cut a host, or add an opening.
- The [IfcRelSpaceBoundary geometry use definitions](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelSpaceBoundary.htm) allow these surfaces at first level. These routes do not change the planar second-level path. Omit the alias or use null for existing logical or polygon behavior. The raw schema-record route is unchanged.
- The pinned IfcOpenShell 0.9.0.post1 reader triangulated the sample authored faceted surface and did not triangulate the prior extruded sample. This is a readback observation for the [synthetic curved-room fixture](tests/fixtures/faceted-curved-room-boundary/README.md), not a receiver rendering, geometric suitability or thermal simulation claim.

### Existing authored second-level polygonal boundary

- Set `space_boundaries[].level` to `"second"` and supply the existing `connection_geometry_ref` alias for a space-side [IfcConnectionSurfaceGeometry](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcConnectionSurfaceGeometry.htm). Its relating surface must be one [IfcCurveBoundedPlane](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCurveBoundedPlane.htm) with an authored plane basis, one closed 2D outer polygon and an explicit `InnerBoundaries` list.
- For a standalone second-level boundary, a closed 2D `IfcPolyline` outer ring may have separate closed 2D `IfcPolyline` inner rings. The native attachment requires a boundary without parent, child, or corresponding links in either direction. Other native second-level attachments use `InnerBoundaries: []`. The exporter reads the provided loops at IFC context precision and keeps their points, references, order, and winding.
- A geometric inner ring on a surface is separate from a child boundary relationship. For a window, door or opening child boundary, the [IFC second-level relationship description](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelSpaceBoundary2ndLevel.htm) describes the parent's full overlapping boundary. No child boundary, parent cut, material, or physical opening is derived. The standalone limit applies to this native route; authored raw IFC records are unchanged.
- Supply UV coordinates in the authored plane and IFC project length units. For an `IfcPolyline` or an `IfcIndexedPolyCurve` with omitted or null `Segments`, repeat the first exact UV coordinate at the end.
- For explicit indexed segments, use ordered `IfcLineIndex` groups in an existing `IfcCartesianPointList2D`. Join groups with the same terminal/start index and close at the first index. Omit or set `SelfIntersect` to null or false. The exporter keeps the entire point list and tags, group order, indices, curve and plane.
- Leave the related-element side unset. Do not combine this alias with an inline polygon, normal or related-element surface.
- For a room separated by a wall or window, keep each supplied `corresponding_id` and `parent_boundary_id` on its exact [IfcRelSpaceBoundary2ndLevel](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelSpaceBoundary2ndLevel.htm). The exporter does not choose, pair or reparent boundaries, infer openings, or modify any geometry. Omit the alias or set it to null for prior behavior.

### Connections using other elements

- Each [IfcRelConnectsWithRealizingElements](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelConnectsWithRealizingElements.htm) refers to two distinct existing `IfcElement` occurrences by `relating_id` and `related_id`.
- `realizing_element_ids` is a nonempty set of case-sensitive authored element GlobalIds. For a bolted joint, refer to the specific `IfcMechanicalFastener` occurrences supplied in the model. Order is not part of the IFC relationship.
- An optional `connection_type` is an IFC label, not a predefined type. Omission leaves it unset.
- Omit or set to null `connection_geometry`, `connection_surface_geometry`, and `connection_curve_geometry` to export the relationship without geometry. Only one non-null form is allowed because IFC has one `ConnectionGeometry` slot. The relationship does not create, fit, resize, or merge plates, holes, fasteners, or other objects.
- In `connection_geometry`, supply `point_on_relating_element` as a Cartesian `[x, y, z]` in the relating element's local frame. Optional `point_on_related_element` is in the related element's local frame. Both use scene length units. [IfcConnectionPointGeometry](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcConnectionPointGeometry.htm) describes one physical point. When both points are supplied, author matching world positions. When the related point is omitted, IFC uses that element's origin; the exporter leaves the attribute unset.
- For an offset connection, supply `eccentricity` to select [IfcConnectionPointEccentricity](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcConnectionPointEccentricity.htm). Use `eccentricity: {}` with two displaced points, or supply `eccentricity.offsets` as `[x, y, z]` in scene length units. The signed vector runs **from the related point to the relating point, in the relating element's axes**. If the related point is omitted, the three offsets are required. If both representations are supplied, author consistent values; IFC gives the two points precedence. The exporter converts units, preserves the supplied fields, and does not infer a point, reconcile values, or move any geometry.
- For a planar interface, supply `connection_surface_geometry` with `surface_on_relating_element` and optionally `surface_on_related_element`. Use the same `polygon`, optional `normal`, and optional `inner_boundaries` fields as for [direct element connections](#direct-element-connections), including the loop winding rules. Each outline and interior loop uses scene length units and its own endpoint frame. Omission, null, or an empty list adds no interior boundary. The exporter leaves an omitted related surface unset. The exporter writes [`IfcConnectionSurfaceGeometry`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcConnectionSurfaceGeometry.htm) and preserves the same authored realizing element IDs. The relation geometry does not create, trim, or edit the connected products, fasteners, or their Bodies. No contact patch or hole is derived from those products.

- For a linear interface with existing realizing elements, supply `connection_curve_geometry.curve_on_relating_element` and, if authored, `curve_on_related_element`. Each is an ordered polyline of at least two distinct consecutive 3D points, using scene length units in its own endpoint frame. The exporter writes [IfcConnectionCurveGeometry](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcConnectionCurveGeometry.htm), preserving the supplied point order, connector IDs, and missing related curve. It does not derive, match or reorder the two curves, change a Body or create a connector.

### Published door lining properties

- Use the top-level `property_sets` route with the exact set name [`Pset_DoorLiningProperties`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_DoorLiningProperties.htm). Set `object_ids` to authored `IfcDoor`, `IfcDoorType`, `IfcMember`, or `IfcMemberType` targets. A type receives the set through `HasPropertySets`. A separate set on an occurrence can provide authored overrides without changing its type.
- Published members use `kind: "single"`. Use `positive_length` for `LiningDepth`, `ThresholdDepth`, `CasingThickness`, and `CasingDepth`; `non_negative_length` for lining, threshold, and transom thicknesses; and `length` for transom, lining, threshold, and panel offsets. Match the names in the [Annex A catalog](annex-a.md).
- Nominal values stay optional. Values without explicit units use the IFC project length unit; use `unit: "ft"` where a value was authored in feet and the IFC project unit differs. The deprecated entity's pairing rules do not apply to the current property set.
- Existing custom properties and the separate legacy compatibility route retain their behavior. The exporter does not infer a lining or change a door, opening, or placement.

### Door type lining properties (legacy compatibility)

- IFC 4.3.2.0 deprecates the entity. Use [`Pset_DoorLiningProperties`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_DoorLiningProperties.htm) in the normal type property-set route for new files. Select this compatibility route only when the receiving workflow requires the deprecated entity.
- Optional `types[].door_lining` attaches [`IfcDoorLiningProperties`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDoorLiningProperties.htm) to the authored `IfcDoorType.HasPropertySets`. It does not create an occurrence-level property relationship or replace other type property sets. Optional `id`, `name`, and `description` identify the lining property set itself.
- Lining, threshold and transom thicknesses accept zero. Lining and threshold depths and casing dimensions must be positive. Offsets can be signed. All supplied lengths use scene units.
- `lining_depth` requires `lining_thickness` (WR31); `threshold_depth` requires `threshold_thickness` (WR32). Supply both `transom_offset` and `transom_thickness` or neither (WR33), and both `casing_depth` and `casing_thickness` or neither (WR34).
- `lining_offset`, `threshold_offset`, `lining_to_panel_offset_x`, and `lining_to_panel_offset_y` are independent optional lengths. Omitted values remain unset. The deprecated `ShapeAspectStyle` field remains unset.
- This route writes data only. It does not change doors, wall openings, body geometry, or placement, and does not infer a lining from an opening or wall depth.

### Published window lining properties

- Use the top-level `property_sets` route with the exact set name [`Pset_WindowLiningProperties`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_WindowLiningProperties.htm). Set `object_ids` to authored `IfcWindow`, `IfcWindowType`, `IfcMember`, or `IfcMemberType` targets. A type receives the set through `HasPropertySets`; an occurrence receives its authored property relationship.
- Published members use `kind: "single"`. Use `positive_length` for `LiningDepth`; `non_negative_length` for lining, transom and mullion thicknesses; `normalised_ratio` for the four numbered transom/mullion offsets; and `length` for the three signed length offsets. Match the names in the [Annex A catalog](annex-a.md).
- Nominal values stay optional. Ratios are dimensionless and take no explicit unit. Generic length properties without an explicit unit use the project IFC length unit. For a length authored in feet, explicitly use `unit: "ft"` where the IFC project unit differs.
- Existing custom member names, unannotated geometry, and other property sets keep their behavior. The exporter does not infer a member, enforce dependency rules from the deprecated entity, or regenerate a window body.

### Published door panel properties

- Use the top-level `property_sets` route with the exact set name [`Pset_DoorPanelProperties`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_DoorPanelProperties.htm). Target an authored `IfcDoor`, `IfcPlate`, `IfcDoorType`, or `IfcPlateType`. An occurrence uses its property relationship. A type uses `HasPropertySets`.
- Use `kind: "single"` and value type `positive_length` for `PanelDepth`. Without an explicit unit, use the IFC project length unit. Use `unit` when the authored depth uses a different length unit.
- Use `kind: "single"` and value type `normalised_ratio` for `PanelWidth`. Use a ratio from 0 to 1 without an explicit unit.
- Use `kind: "enumerated"` for `PanelOperation` and `PanelPosition`. Give the enumeration its exact published name, [`PEnum_DoorPanelOperationEnum`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/PEnum_DoorPanelOperationEnum.htm) or [`PEnum_DoorPanelPositionEnum`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/PEnum_DoorPanelPositionEnum.htm). Provide the full list of exact IFC labels from the [Annex A catalog](annex-a.md) without a unit. Put only the authored selections in the property-level `values` field. The exporter leaves their order unchanged.
- Omit a member or its nominal value or selection when the model does not provide it. Custom member names keep the generic property behavior. This route does not create door panels, change geometry, choose an operation or position, or write the deprecated `IfcDoorPanelProperties` entity.

### Published window panel properties

- Use the top-level `property_sets` route with the exact set name [`Pset_WindowPanelProperties`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_WindowPanelProperties.htm). Target an authored `IfcPlate`, `IfcWindow`, `IfcPlateType`, or `IfcWindowType`. An occurrence uses its property relationship. A type uses `HasPropertySets`.
- Use `kind: "single"` and value type `positive_length` for `FrameDepth` and `FrameThickness`. Values without an explicit unit use the IFC project length unit. Use `unit` when the authored value uses a different length unit.
- Use `kind: "enumerated"` for `OperationType` and `PanelPosition`. Give the enumeration its exact published name, [`PEnum_WindowPanelOperationEnum`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/PEnum_WindowPanelOperationEnum.htm) or [`PEnum_WindowPanelPositionEnum`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/PEnum_WindowPanelPositionEnum.htm). Provide the full list of exact IFC labels from the [Annex A catalog](annex-a.md) without a unit. Put only the authored selections in the property-level `values` field. Both orders are preserved.
- Omit a member or its nominal value or selection when the model does not provide it. Custom member names keep the generic property behavior. This route does not create window panels, change geometry, choose an operation or position, or write the deprecated `IfcWindowPanelProperties` entity.

### Door type and operation

- An untyped [IfcDoor](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDoor.htm) may supply its own `predefined_type` and `door_operation_type`. Both values may be omitted. An operation of `USERDEFINED` may carry `user_defined_operation_type` if authored.
- For an authored [IfcDoorType](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDoorType.htm), supply both `types[].predefined_type` and `types[].operation_type`. The latter writes IFC's `OperationType`. `NOTDEFINED` is written only if supplied. `USERDEFINED` classification requires `element_type`; `USERDEFINED` operation permits an optional `user_defined_operation_type`. These are separate fields.
- When the native door has an assigned `IfcDoorType`, leave its occurrence classification, operation, and user operation label unset. This applies to native and schema-record type assignments to native doors. See [Table 6.1.3.16.J](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDoor.htm#Table-6.1.3.16.J). Width, height, geometry, material, and host and opening links remain as authored.

### Window type and partitioning

- An untyped [IfcWindow](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcWindow.htm) may supply `objects[].predefined_type` and `objects[].window_partitioning_type`. The optional `objects[].user_defined_partitioning_type` applies only to `USERDEFINED` partitioning. A window does not require a type.
- For an authored [IfcWindowType](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcWindowType.htm), set `types[].predefined_type` and `types[].operation_type` explicitly. For windows, `operation_type` maps to IFC `PartitioningType`. Use `NOTDEFINED` only when authored. The optional `types[].user_defined_operation_type` applies only to a `USERDEFINED` partition and does not describe the window classification. `types[].element_type` applies to a `USERDEFINED` classification, as required by IFC. `types[].parameter_takes_precedence` is optional.
- A native window assigned to an `IfcWindowType` must omit or use null for the occurrence classification, partition and user partition label. This covers native and schema-record type assignments targeting a native window. A conflicting input returns a diagnostic; the exporter does not discard the supplied attributes. Window dimensions, shape, placement, opening and material links use the authored values.

### Authored reusable type tag

- Set optional `types[].tag` to supply the existing [`IfcTypeProduct.Tag`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcTypeProduct.htm) slot. For example, use an article or family code on a window or door type. `IfcLabel` permits up to 255 Unicode characters. Omission or null leaves the slot unset. An empty string stays empty.
- The type tag is separate from `objects[].tag` on installed occurrences, the type name, and the GlobalId. The exporter does not infer a tag, copy it between type and occurrence, use it to identify or coalesce a type, or change representation maps, properties, materials, or type links.
- Existing JSON without this field remains valid. Rust callers using a `model_data::TypeData` struct literal must supply the added field, for example `tag: None`.

### Building element part occurrence and type classification

- [IfcBuildingElementPart](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcBuildingElementPart.htm) can describe an authored component such as a precast panel or an insulation panel. An untyped part may omit `objects[].predefined_type`. If it explicitly supplies `USERDEFINED`, supply `objects[].object_type`.
- [IfcBuildingElementPartType](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcBuildingElementPartType.htm) requires an explicit `types[].predefined_type` even with no assigned parts. Its `USERDEFINED` requires `types[].element_type`.
- For an assigned native building element part, supply the classification on the assigned `IfcBuildingElementPartType`, or supply the type classification as explicit `NOTDEFINED` and classify the occurrence. The explicit occurrence value stays independent. An occurrence classification paired with any other type enum is a conflict. This applies to authored native and schema-record type links targeting the native part. See [IFC 4.3.2.0 Object Typing §4.1.6.1](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/concepts/Object_Definition/Object_Typing/content.html).
- The exporter does not infer, transfer or discard classifications, choose parts for a wall, or change existing geometry, materials, placement or decomposition. Pure schema-record authoring remains unchanged.

### Shading device occurrence and type classification

- An untyped [IfcShadingDevice](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcShadingDevice.htm) may leave its classification unset. To classify it, supply `objects[].predefined_type`: `AWNING`, `JALOUSIE`, `SHUTTER`, `USERDEFINED`, or `NOTDEFINED`. With `USERDEFINED`, supply `objects[].object_type`.
- An authored [IfcShadingDeviceType](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcShadingDeviceType.htm) needs an explicit `types[].predefined_type`, even without assigned devices. Supply `NOTDEFINED` only if intended. With `USERDEFINED`, supply `types[].element_type`.
- A native shading device assigned to an `IfcShadingDeviceType` leaves `objects[].predefined_type` omitted or null. The type supplies the classification. This applies when a native type or an `ifc_records` type relation is assigned to the native occurrence. The exporter reports conflicting fields or assignments without dropping a value or supplying a default. See [IFC 4.3.2.0 Table 6.1.3.33.D](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcShadingDevice.htm#Table-6.1.3.33.D).
- Shared Body maps, placements, and authored facade relationships keep their existing behavior. Pure schema-record authoring uses the same schema-record rules as before. Classification adds no shading calculation or inferred host.

### Reuse an existing type Body map

- For an authored [`IfcDoorType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDoorType.htm), [`IfcWindowType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcWindowType.htm), [`IfcBeamType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcBeamType.htm), [`IfcColumnType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcColumnType.htm), [`IfcSlabType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcSlabType.htm), [`IfcRoofType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRoofType.htm), [`IfcRailingType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRailingType.htm), [`IfcSanitaryTerminalType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcSanitaryTerminalType.htm), [`IfcShadingDeviceType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcShadingDeviceType.htm), [`IfcAirTerminalType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcAirTerminalType.htm), [`IfcTankType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcTankType.htm), [`IfcPipeFittingType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPipeFittingType.htm), [`IfcDuctFittingType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDuctFittingType.htm), [`IfcDuctSegmentType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDuctSegmentType.htm), [`IfcPipeSegmentType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPipeSegmentType.htm), [`IfcHeatExchangerType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcHeatExchangerType.htm), [`IfcFlowMeterType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFlowMeterType.htm), [`IfcElementAssemblyType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcElementAssemblyType.htm), [`IfcSpatialZoneType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcSpatialZoneType.htm), or [`IfcSpaceType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcSpaceType.htm), set `types[].body_map_from_occurrence` to an authored GlobalId already present in that type's `occurrence_ids`.
- For repeated duct fittings, explicitly bind one assigned `IfcDuctFitting` that already uses the Body map shared with all assigned fittings. The exact map, occurrence placement, Axis, ports, connections and system assignment remain unchanged.
- For repeated pipe segments, set the selector on the authored `IfcPipeSegmentType` to an assigned `IfcPipeSegment` with the exact Body map used by all members. This does not change pipe geometry, placement, Axis, ports, connections, or system membership.
- Use evaluated Sculta instances that already export the same IFC Body map. This field attaches that exact [`IfcRepresentationMap`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRepresentationMap.htm) in `IfcTypeProduct.RepresentationMaps`. Every assigned occurrence must already use the same IFC map in its Body. Equivalent looking meshes with different existing IFC maps do not count as the same authored map.
- Occurrence placements, map transforms, opening/fill relationships, property sets, and underlying Body geometry keep their authored values. This field does not convert an ordinary Body into a mapped Body, pick a stock shape, or infer a type. Omit the field for the existing behavior.
- For repeated porch or canopy roofs, bind only the Body map already used by the explicitly assigned `IfcRoof` occurrences. The exporter keeps their placements and relationship to each storey; it does not select a roof shape or attach a map to an unassigned prototype.
- For repeated railing panels, use an authored [`IfcRailingType` §6.1.3.23](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRailingType.htm) with one selected `IfcRailing` already assigned to it. Every assigned occurrence must already use the same Body map, not only matching geometry. The map slot is optional. The exporter changes no railing, placement, containment, material, or type assignment, and performs no design check.
- For repeated sanitary terminals, this field binds the Body map already used by the selected instances to the existing authored terminal type. The attachment leaves the source part, instance placements, port ownership, port connections and system membership unchanged. It does not choose a fixture type or replace an instance shape. See [Mapped Geometry §4.1.7.1.10](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/concepts/Product_Shape/Product_Geometric_Representation/Mapped_Geometry/content.html).
- For repeated facade shutters or awnings, explicitly bind the existing shared Body map to their authored [`IfcShadingDeviceType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcShadingDeviceType.htm). The enclosing facade, any windows or openings, and the shading devices keep their existing placements and relationships. This field adds no host, optical value, or simulation result.
- For repeated grilles or diffusers, `IfcAirTerminalType` can reference one existing Body map already used by every assigned `IfcAirTerminal`. Different local maps stay separate. This does not move ports or alter duct relationships.
- For repeated assembly frames or equipment skids, [`IfcElementAssemblyType` §5.4.3.20.1](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcElementAssemblyType.htm#5.4.3.20.1-Semantic-definition) can reference an existing Body map that its assigned `IfcElementAssembly` occurrences already share. The export keeps their authored part aggregation, geometry, placements, and classification. It does not create an assembly Body, add parts, or match different source maps by dimensions.
- For repeated heat exchangers, select an assigned `IfcHeatExchanger` already using the same Body map as every other assigned occurrence. Its [type shape](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcHeatExchangerType.htm#7.5.3.44.6-Concept-usage) references that exact map. Placement, Axis, ports, connections and system membership remain as authored. This does not calculate dimensions, flow or heat transfer.
- For repeated flow meters, select an assigned `IfcFlowMeter` already using the same Body map as every other assigned occurrence. The [type shape](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFlowMeterType.htm#7.5.3.42.6-Concept-usage) references that exact map. This leaves placements, Axis, port connections, system membership and authored meter properties unchanged. It does not add a reading or compute flow.
- For repeated storage tanks, bind only the Body map already used by the authored tank instances. The type, placements, distinct port references, and system assignment stay as authored. This field neither creates nor checks storage capacity, nor adds any connection.
- For repeated floor or deck panels, an authored [`IfcSlabType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcSlabType.htm) can reference the mapped Body already shared by its assigned [`IfcSlab`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcSlab.htm) occurrences. Their classifications, placements, storey containment, and world geometry remain separate and unchanged. This route does not create slabs, calculate capacity, or supply material layers.
- For shaped zones, an authored [`IfcSpatialZoneType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcSpatialZoneType.htm) can reference the Body map that its assigned `IfcSpatialZone` occurrences already share. Their placements and authored room references stay unchanged. This does not infer zones, shapes, heat transfer, or membership. A shape-free `zones[]` entry cannot supply a Body map.
- For repeated modeled rooms, an authored [`IfcSpaceType` §5.4.3.65.6](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcSpaceType.htm#5.4.3.65.6-Concept-usage) can reference the exact Body map already used by every assigned [`IfcSpace`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcSpace.htm). Each room keeps its own identity, placement and storey aggregation. Existing space boundaries, zone references and group assignments stay as authored. This field does not create a room or zone, attach model geometry to a shape-free space, or deduce the dimensions or type of any space.
- For other explicitly authored IFC product-definition or representation-map records, use the separate [schema-record route](schema-records.md). Its behavior is unchanged.

### Authored shape aspects of a shared window Body map

- On an authored [`IfcWindowType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcWindowType.htm), use `body_map_from_occurrence` to select its existing shared Body map. Use `body_map_shape_aspects: [{"ref":"aspect-key"}]` to attach existing authored `IfcShapeAspect` records to that exact [`IfcRepresentationMap`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRepresentationMap.htm). A nonempty list requires both the WindowType and its existing Body map.
- Keep each aspect's `PartOfProductDefinitionShape` absent or null. The attachment fills that one owner slot. Explicit existing ownership and repeated attachments are refused. Each aspect keeps its authored name, description, logical flag and separate shape representations. See [`IfcProductRepresentationSelect`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcProductRepresentationSelect.htm) and [`IfcShapeModel.WR11`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcShapeModel.htm).
- The map is the owner, so the attached aspects describe the map shared by all its existing uses. The exporter does not copy aspects onto occurrences or change any mapping, Body, placement, material association or relationship record. This field does not determine appearance, material inheritance, or simulation data.
- Omit the list or use null or an empty list for the prior behavior. The existing occurrence `shape_aspects` and schema-record routes are unchanged.

### Roof occurrence and type classification

- For an untyped [IfcRoof](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRoof.htm), omit `objects[].predefined_type` or set it to null when no classification is supplied. Export any explicitly supplied [IfcRoofTypeEnum](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRoofTypeEnum.htm) value. Supply `objects[].object_type` for `USERDEFINED`.
- For `types[]`, an authored [IfcRoofType](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRoofType.htm) requires an explicit `predefined_type`. Supply `types[].element_type` for `USERDEFINED`. The exporter keeps an explicitly supplied `NOTDEFINED` and does not synthesize it from omission or null.
- When a native roof is assigned an `IfcRoofType`, leave its occurrence enum unset. IFC 4.3.2.0 Table 6.1.3.31.E keeps the classification on the type. This applies to an authored native assignment or an authored `IfcRelDefinesByType` using schema records. The exporter reports a requested second enum, including an equal one, instead of dropping a supplied value.
- The exporter does not choose a roof classification, require a type assignment, or change the authored Body, shared Body map, placements or containment. The separate entirely schema-record route keeps its existing behavior.

### Architectural projections

- Model the solid separately and identify that occurrence as [`IfcProjectionElement`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcProjectionElement.htm). Give it an authored GlobalId.
- Add a `projections` record with `projection_id` and the existing `host_id` (an `IfcElement`). Optional `id`, `name`, and `description` belong to the [`IfcRelProjectsElement`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelProjectsElement.htm) relationship. One host can have several separate projection records. Each projection has one host and no direct spatial containment.
- The relationship describes an addition. The exporter writes the two authored solids separately and leaves their world geometry unchanged. It does not create, trim, or union solids.

### Element interferences

- Supply two distinct existing IDs as `relating_id` and `related_id`.
  Use two `IfcElement` occurrences for a physical link or two
  `IfcSpatialElement` occurrences for a spatial link. The exporter
  preserves the two assigned roles.
- Supply one `implied_order` string: `"true"` sets the relating element as
  primary, `"false"` gives neither element priority, and `"unknown"` leaves
  the priority unknown. The STEP values are `.T.`, `.F.`, and `.U.`.
- Optionally supply `interference_type` as an authored IFC identifier.
- For a physical link, `interference_geometry` can reference authored
  [direct-link surface geometry](#direct-element-connections). The first
  surface is required if the geometry object is supplied. The exporter
  uses the supplied geometry in each element's local frame.
- A physical link can instead supply `interference_volume_ref: {"ref":"<key>"}`
  for one existing authored
  [IfcConnectionVolumeGeometry](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcConnectionVolumeGeometry.htm)
  in `ifc_records`. The required `VolumeOnRelatingElement` and optional
  `VolumeOnRelatedElement` preserve the authored solid or shell in each named
  element's local frame. Missing or null related volume stays unset. Supply a
  volume or surfaces, not both. The exporter only binds the supplied volume;
  it does not calculate, verify or resolve a clash, or add or alter geometry.
- For a spatial link, optionally supply `interference_space_id`. It
  references an existing native [IfcSpatialZone](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcSpatialZone.htm)
  with its authored `INTERFERENCE` classification. A native zone in
  `objects[]` or `zones[]` can be referenced. Omission or null leaves the
  relation's `InterferenceSpace` unset. This native spatial form does not
  use `interference_geometry`.
- The exporter writes [IfcRelInterferesElements](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelInterferesElements.htm)
  without computing an intersection, creating a zone, or changing either
  Body, placement or material. Other released combinations still use
  [schema-driven records](schema-records.md).

### Authored volume on a realized element connection

- Use `realizing_element_connections[].connection_volume_ref: {"ref":"<key>"}`
  to bind one already authored
  [IfcConnectionVolumeGeometry](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcConnectionVolumeGeometry.htm)
  as the connection geometry of that
  [IfcRelConnectsWithRealizingElements](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelConnectsWithRealizingElements.htm).
- Keep the required relating solid or shell and any optional related solid or shell
  in the respective supplied local frames. Select this volume or a point, surface
  or curve. Omit the alias or set it to null to leave the prior output unchanged.
- The exporter keeps the authored endpoint order and realizing elements. It does not
  compute contact or create a solid or an element. Rust callers constructing
  `RealizingElementConnection` by literal can set `connection_volume_ref: None`
  for prior behavior.

### Distribution port connections

- Add `port_connections[]` only for an authored connection between two existing `IfcDistributionPort` occurrences. Supply the distinct, case-sensitive GlobalIds in `relating_port_id` and `related_port_id`. Export writes [`IfcRelConnectsPorts`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelConnectsPorts.htm) in that order. It does not derive the roles from `port_flow_direction`.
- If an authored `IfcElement` realizes that connection, supply its exact GlobalId as `realizing_element_id`. Use `objects[].id` for a native element or `ifc_records[].fields.GlobalId` for a schema-driven element. A raw record key alone is not accepted. The exporter references that existing item and keeps its placement, geometry, and other links. Omit the field or use null to leave the IFC attribute unset.
- Optional `id`, `name`, and `description` refer to the connection. OwnerHistory is unset on this route.
- A port has at most one connection in each role: `ConnectedTo` for the first endpoint and `ConnectedFrom` for the second. One of each is allowed. A schema-driven row and a native row cannot occupy the same role for the same port. The exporter reports a conflict and leaves both authored records unchanged.
- Express authored port ownership separately with `relationships[].kind: "nests"` and the existing owner and ordered port IDs. No ports, ownership, placements, connectivity, or geometry are inferred from this connection.

### Flow control connections

- Supply the exact authored `objects[].id` of one [`IfcDistributionFlowElement`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDistributionFlowElement.htm) occurrence as `flow_element_id`. Examples: an authored duct, damper, or valve.
- In `control_element_ids`, supply one or more distinct GlobalIds of existing [`IfcDistributionControlElement`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDistributionControlElement.htm) occurrences. Use `objects[].id` for a native control or `ifc_records[].fields.GlobalId` for a schema-driven control. A raw record key alone is not accepted. The exporter keeps the existing control record. A type definition, port, or inline flow meter does not meet this role.
- Export writes [`IfcRelFlowControlElements`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelFlowControlElements.htm). A flow occurrence can have zero or one such relationship. List all of its authored controls in that one relationship. A control occurrence can appear in at most one such relationship. The exporter rejects overlap with the same occurrence in an authored `ifc_records` relationship. It does not merge or replace those relationships.
- Optional `id`, `name`, and `description` refer to the relationship. An omitted `id` receives only the required IFC technical identifier. IFC `OwnerHistory` is unset on this route. The control list is an IFC SET; it does not define operation order.
- Export adds no product, port, system, or control logic. The relationship does not change geometry, material, placements, or physical port connections. With no authored relationship, no such link is created.

### Actuator occurrences and types

- Use [`IfcActuator`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcActuator.htm) in `objects[].ifc_class` for an authored actuator. Bind existing geometry with `select`, or omit the selector for an authored occurrence without geometry. Omit `predefined_type` or set it to null to leave the occurrence attribute unset. `USERDEFINED` requires `object_type` on that occurrence.
- Use [`IfcActuatorType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcActuatorType.htm) in `types[].ifc_class` to define a reusable type. Supply a `name` and an explicit `predefined_type`, even when the value is `NOTDEFINED`. `USERDEFINED` requires `element_type` on the type. The exporter never copies an enum from a type to an occurrence or from an occurrence to its type.
- Use `types[].occurrence_ids` to bind a type to one or more exact actuator GlobalIds. A type may be unassigned. An actuator may be untyped or assigned to one actuator type. A typed actuator must omit its occurrence-level `predefined_type` or set it to null. The exporter reports a conflict rather than dropping either value. These rules also apply to a schema-driven type binding targeting a native actuator.
- Use the actuator's occurrence ID, not its type ID, in `flow_control_connections[].control_element_ids` to describe an authored actuator–valve or actuator–damper association. No extension of the valve or damper geometry and no behavior, sensor, or port is added.

### Flow instrument occurrences and types

- Use [`IfcFlowInstrument`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFlowInstrument.htm) for an authored pressure gauge, thermometer, or another instrument defined by [`IfcFlowInstrumentTypeEnum`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFlowInstrumentTypeEnum.htm). Select an existing body or leave the selector unset for an occurrence without a body. This class describes a display instrument, not an inline flow meter.
- For an untyped instrument, `predefined_type` is optional and `USERDEFINED` requires `object_type`. For [`IfcFlowInstrumentType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFlowInstrumentType.htm), supply an explicit `predefined_type`, including `NOTDEFINED` if intended. `USERDEFINED` on a type requires `element_type` on the type.
- Bind a reusable type to exact instrument occurrence IDs through `types[].occurrence_ids`, or leave it unassigned. A typed instrument uses the type's enum; its own `predefined_type` must be unset or null. The exporter reports a conflict rather than copying or dropping a supplied value. The same rules apply to a schema-driven type binding targeting a native instrument.
- If an instrument senses an authored duct, pipe, or another flow element, name the instrument's occurrence ID in `flow_control_connections[].control_element_ids`. An instrument does not need this relationship to export. The exporter adds no reading, units for a reading, calibration value, control behavior, port, or geometry.

### Distribution chamber occurrences and types

- Use [`IfcDistributionChamberElement`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDistributionChamberElement.htm) for an authored chamber, sump or trench. Without a type assignment, omit `objects[].predefined_type`, set it to null, or supply an explicit [`IfcDistributionChamberElementTypeEnum`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDistributionChamberElementTypeEnum.htm) value. `USERDEFINED` requires `objects[].object_type`.
- Use [`IfcDistributionChamberElementType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDistributionChamberElementType.htm) for a reusable type. Supply `types[].predefined_type` explicitly, including `NOTDEFINED` when intended. `USERDEFINED` requires `types[].element_type`. The type can remain unassigned.
- Bind the type through exact authored `types[].occurrence_ids`. A native chamber assigned to a type must leave its own `predefined_type` omitted or null, including when its type assignment is provided through `ifc_records`. A second value, including the same enum value, is an error. See [Table 6.2.3.1.D and CorrectTypeAssigned](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDistributionChamberElement.htm).
- This classification does not add a chamber, body, enclosure, material, property set, unit, placement, port, connection, system, or flow value. Author those items separately when applicable. Pure `ifc_records` export remains unchanged.

### Condenser occurrences and types

- Use [`IfcCondenser`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCondenser.htm) for an authored condenser. Select an existing body or omit the selector for an occurrence without a body. An untyped occurrence may have an explicit value from [`IfcCondenserTypeEnum`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCondenserTypeEnum.htm), or leave `predefined_type` unset or null. `USERDEFINED` requires `object_type`.
- For an authored [`IfcCondenserType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCondenserType.htm), supply an explicit `predefined_type`, including `NOTDEFINED` if intended. `USERDEFINED` requires `element_type`. Keep the type unassigned or bind it to exact condenser occurrence IDs through `types[].occurrence_ids`. When explicitly typed, the occurrence's own enum must stay unset, including for a schema-driven assignment to a native condenser. A supplied conflict is an error; no value is dropped or copied.
- A condenser may be the `flow_element_id` in an authored flow-control relationship, not a control endpoint. Supply any port and relationship explicitly. No model body, type, port, value, connection, or system is inferred.

### Heat exchanger occurrences and types

- An untyped [IfcHeatExchanger](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcHeatExchanger.htm) can omit `objects[].predefined_type` or set it to null. An explicit classification must be one of the [five IFC values](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcHeatExchangerTypeEnum.htm). Use `objects[].object_type` with `USERDEFINED`.
- An authored [IfcHeatExchangerType](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcHeatExchangerType.htm) requires an explicit `types[].predefined_type`, including for an unassigned type. Supply `NOTDEFINED` only when intended. Use `types[].element_type` with `USERDEFINED`.
- Assign only the matching exchanger type to a native exchanger. Leave its occurrence `predefined_type` unset or null when assigned, including when the type enum is `NOTDEFINED`. A second classification is an error, even when the values agree. Native type assignments and type relationships authored in `ifc_records` follow the same rule for native exchangers. See [IFC 4.3.2.0 Table 7.5.3.43.D](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcHeatExchanger.htm#Table-7.5.3.43.D).

### Filter classification

- An untyped [IfcFilter](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFilter.htm) can omit `objects[].predefined_type` or set it to null. Supply `objects[].object_type` with `USERDEFINED`.
- An authored [IfcFilterType](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFilterType.htm) requires an explicit `types[].predefined_type`. Supply `NOTDEFINED` only when intended, and `types[].element_type` with `USERDEFINED`. The [eight IFC labels](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFilterTypeEnum.htm) apply to both classes.
- Assign only `IfcFilterType` to a native filter. Leave the occurrence classification unset or null when the type supplies one, including `NOTDEFINED`. This applies to native assignments and existing type relationships in `ifc_records`. See [IFC 4.3.2.0 Table 7.5.3.39.D](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFilter.htm#Table-7.5.3.39.D). The exporter preserves existing Body, placement, ports, connections, and system membership.

- Body maps, placements, Axis, ports, connections and system relationships remain as authored. This adds no objects, types or classification values. Models exported entirely through `ifc_records` are unchanged.

### Cooled beam occurrences and types

- Use [`IfcCooledBeam`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCooledBeam.htm) for an authored cooled beam. Select its existing body or omit the selector for an occurrence without a body. An occurrence without a type may omit `predefined_type` or use an explicit value from [`IfcCooledBeamTypeEnum`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCooledBeamTypeEnum.htm). `USERDEFINED` requires `object_type`.
- For an authored [`IfcCooledBeamType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCooledBeamType.htm), supply `predefined_type`. Supply `NOTDEFINED` explicitly when intended. `USERDEFINED` requires `element_type`.
- Leave the type unassigned or bind it to exact occurrence IDs with `types[].occurrence_ids`. For a cooled beam with a type, leave its occurrence `predefined_type` unset or null. This includes a schema-driven `IfcRelDefinesByType` targeting a native cooled beam. An invalid type assignment or a supplied occurrence enum is reported as an error; no value is dropped.
- Author any port, flow owner association, or system membership separately. The exporter infers no body, placement, type, port, connection, system, or equipment value.

### Solar device occurrences and types

- Use [`IfcSolarDevice`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcSolarDevice.htm) for an authored solar collector or panel. Select the existing body when supplied. Without a type, the occurrence can omit `predefined_type` or use an explicit value from [`IfcSolarDeviceTypeEnum`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcSolarDeviceTypeEnum.htm). `USERDEFINED` requires `object_type`.
- For an authored [`IfcSolarDeviceType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcSolarDeviceType.htm), supply `predefined_type`, including `NOTDEFINED` when intended. `USERDEFINED` requires `element_type`.
- Leave the type unassigned or bind it to exact solar device occurrence IDs with `types[].occurrence_ids`. For an assigned occurrence, leave its own `predefined_type` unset or null. This includes a schema-driven `IfcRelDefinesByType` targeting a native solar device. An invalid assignment or supplied occurrence enum is reported as an error; no value is dropped.
- Output contains only supplied geometry, placement, ports, associations and system memberships. The exporter infers no energy performance data or system configuration.

### Pipe fitting type assignment

- An untyped [`IfcPipeFitting`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPipeFitting.htm) may supply its [`IfcPipeFittingTypeEnum`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPipeFittingTypeEnum.htm) value or leave it unset. `USERDEFINED` requires `object_type`.
- An authored [`IfcPipeFittingType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPipeFittingType.htm) requires an explicit `predefined_type`. Supply `NOTDEFINED` explicitly when intended. `USERDEFINED` requires `element_type`.
- When a native pipe fitting has a type assignment, the type must be `IfcPipeFittingType` and the occurrence's own `predefined_type` must be unset or null. This includes a schema-driven assignment to a native fitting. The exporter reports a conflicting occurrence value or wrong type. It infers no fitting shape, ports, systems, or flow values.

### Duct fitting type assignment

- An untyped [`IfcDuctFitting`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDuctFitting.htm) may supply its [`IfcDuctFittingTypeEnum`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDuctFittingTypeEnum.htm) value or leave it unset. `USERDEFINED` requires `object_type`.
- An authored [`IfcDuctFittingType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDuctFittingType.htm) requires an explicit `predefined_type`. Supply `NOTDEFINED` explicitly when intended. `USERDEFINED` requires `element_type`.
- When a native duct fitting has a type assignment, the type must be `IfcDuctFittingType` and the occurrence's own `predefined_type` must be unset or null. This includes a schema-driven assignment to a native fitting. The exporter reports a supplied occurrence enum or wrong type. It infers no fitting shape, ports, systems, or flow values.

### Furniture type assignment

- Select an existing body as `IfcFurniture`, or leave the selector unset for an occurrence without a body. Supply its authored placement and spatial containment separately.
- To define a reusable [`IfcFurnitureType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFurnitureType.htm), set `types[].ifc_class` and supply `types[].attributes.AssemblyPlace`: `FACTORY`, `SITE`, or `NOTDEFINED`. This [IFC attribute](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcAssemblyPlaceEnum.htm) is required on a furniture type. Standalone occurrences require no type or assembly location.
- Leave `types[].predefined_type` unset or null to leave its IFC field unset, or explicitly supply a value from [`IfcFurnitureTypeEnum`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFurnitureTypeEnum.htm). `USERDEFINED` requires `types[].element_type` on the type. The exporter does not choose `NOTDEFINED`.
- Leave the type unassigned or bind it to exact `IfcFurniture` occurrence IDs with `types[].occurrence_ids`. An occurrence may have one type. If that type defines `PredefinedType`, leave the occurrence's own `predefined_type` unset. If the type leaves its field unset, the occurrence may supply its own value; occurrence `USERDEFINED` requires `object_type`. The same ownership rule applies to a schema-driven assignment targeting native furniture. See [`IfcFurniture`, Table 6.4.3.2.D and CorrectTypeAssigned](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFurniture.htm).
- This route creates no furnishing body, geometry, material, spatial container, or representation map. An explicit type leaves authored occurrence geometry and placement as supplied.

### Burner occurrence and type

- Use [IfcBurner](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcBurner.htm) for an authored installed component. Select its existing Body if supplied, and supply placement and any boiler aggregation separately.
- An occurrence without a type may omit `predefined_type`, or supply USERDEFINED with `object_type` or explicitly supply NOTDEFINED. These are the two labels in [IfcBurnerTypeEnum](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcBurnerTypeEnum.htm).
- An authored [IfcBurnerType](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcBurnerType.htm) requires an explicit `predefined_type`. Type USERDEFINED requires `element_type`. Use NOTDEFINED only when authored.
- A native burner can bind an IfcBurnerType by its exact occurrence ID. If a type is assigned, leave the occurrence `predefined_type` unset; a supplied value in both records is an error. This includes a schema-driven assignment targeting a native burner. See [Table 7.5.3.9.D](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcBurner.htm#Table-7.5.3.9.D).
- A burner does not require a type, boiler, relationship, geometry, placement, ports or material. No dimensions, fuel data, operating properties or connections are inferred.

### Air-to-air heat recovery type assignment

- An authored [IfcAirToAirHeatRecovery](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcAirToAirHeatRecovery.htm)
  can leave its occurrence enum unset when untyped. An explicit occurrence enum
  is one of the [11 IFC values](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcAirToAirHeatRecoveryTypeEnum.htm).
  An occurrence with `USERDEFINED` needs its authored `object_type`.
- An authored [IfcAirToAirHeatRecoveryType](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcAirToAirHeatRecoveryType.htm)
  requires `predefined_type`; supply `NOTDEFINED` only when intended.
  `USERDEFINED` on the type needs its authored `element_type`.
- For an explicitly typed native occurrence, use its matching recovery type
  and leave the occurrence enum unset or null. A second supplied enum is an
  error even when it agrees. This includes raw association records targeting a
  native recovery occurrence. See [Table 7.5.3.5.D](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcAirToAirHeatRecovery.htm#Table-7.5.3.5.D).
- A type or attachment is optional for an occurrence. Author both ventilation
  paths, ports, their roles and connections separately if needed. This change
  does not add ports, shape, geometry, type, topology, or performance values.

### Unitary equipment type assignment

- An authored [IfcUnitaryEquipment](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcUnitaryEquipment.htm)
  can leave its occurrence enum unset when untyped. An explicit occurrence enum
  is one of the [7 IFC values](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcUnitaryEquipmentTypeEnum.htm).
  An occurrence with `USERDEFINED` needs its authored `object_type`.
- An authored [IfcUnitaryEquipmentType](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcUnitaryEquipmentType.htm)
  requires `predefined_type`. Supply `NOTDEFINED` only when intended.
  `USERDEFINED` on the type needs its authored `element_type`.
- Use the matching type for an explicitly typed native occurrence. Leave the
  occurrence enum unset or null. A second supplied enum fails even when it
  agrees. This includes raw assignments to a native occurrence. See
  [Table 7.5.3.61.D](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcUnitaryEquipment.htm#Table-7.5.3.61.D).
- A type or attachment stays optional. Author components, Body, placement,
  port roles, connections and served spaces separately. This route adds no
  equipment, ports, topology, service, pressure, or performance values.

### Air terminal classification

- An [IfcAirTerminal](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcAirTerminal.htm) without a type can omit `predefined_type`, set it to null, or supply an [IfcAirTerminalTypeEnum](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcAirTerminalTypeEnum.htm) value. Supply `object_type` for `USERDEFINED`.
- An authored [IfcAirTerminalType](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcAirTerminalType.htm) requires an explicit `predefined_type`, including `NOTDEFINED` only if intended. Supply `element_type` for `USERDEFINED`. An authored type may exist without assigned occurrences.
- For a native terminal with an assigned type, leave its own `predefined_type` unset or null. [Table 7.5.3.1.D](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcAirTerminal.htm#Table-7.5.3.1.D) keeps that value on its matching `IfcAirTerminalType`. This applies to native assignments and schema-driven assignments targeting a native terminal. A second supplied value, even if equal, is reported. The exporter keeps authored geometry, placements, ports and spatial service links. It does not infer a type or airflow.

### Fan type assignment

- An authored [IfcFan](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFan.htm)
  may leave its occurrence enum unset when untyped. An explicit occurrence enum
  is one of the [nine IFC values](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFanTypeEnum.htm).
  An occurrence with `USERDEFINED` requires its authored `object_type`.
- An authored [IfcFanType](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFanType.htm)
  requires `predefined_type`. Supply `NOTDEFINED` only when intended.
  `USERDEFINED` on the type requires its authored `element_type`.
- Use the matching type for a native fan. Leave the occurrence enum unset or
  null when assigned to a fan type. A second supplied enum fails even when it
  agrees. This includes raw assignments to a native fan. See
  [Table 7.5.3.37.D](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFan.htm#Table-7.5.3.37.D)
  and the formal `CorrectTypeAssigned` rule.
- The exporter retains the separately authored property values, units, Body,
  placement, ports, connections, and system membership. It does not choose a
  type, add equipment or connections, or calculate airflow.

### Damper type assignment

- An authored [IfcDamper](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDamper.htm)
  can supply one of the [13 IFC labels](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDamperTypeEnum.htm)
  when it has no assigned type. Its occurrence enum can also stay unset.
  An occurrence using `USERDEFINED` supplies `object_type`.
- An authored [IfcDamperType](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDamperType.htm)
  supplies `predefined_type` explicitly. Use `NOTDEFINED` only when intended.
  A type using `USERDEFINED` supplies `element_type`.
- Assign the type by occurrence GlobalId. With an assigned type, leave the
  native occurrence's own enum unset. This includes an authored
  `IfcRelDefinesByType` in `ifc_records`. A conflicting enum or wrong type
  reports the authored field; no enum or type is chosen by the exporter.
  See [Table 7.5.3.23.D](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDamper.htm#Table-7.5.3.23.D).
- The exporter retains the authored Body, placement, port relationships,
  ventilation membership, and sound-pressure properties. It does not
  calculate damper behavior or change the supplied geometry.

### Duct silencer type assignment

- An authored [IfcDuctSilencer](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDuctSilencer.htm)
  may omit its occurrence enum when untyped. An explicit occurrence enum is
  one of the [five IFC values](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDuctSilencerTypeEnum.htm).
  An occurrence with `USERDEFINED` requires its authored `object_type`.
- An authored [IfcDuctSilencerType](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDuctSilencerType.htm)
  requires `predefined_type`. Supply `NOTDEFINED` only when intended.
  `USERDEFINED` on the type requires its authored `element_type`.
- If a type is assigned to a native duct silencer, use the matching type and
  leave the occurrence enum unset or null. A second supplied enum fails even
  when it agrees. This includes raw assignments to a native occurrence. See
  [Table 7.5.3.29.D](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDuctSilencer.htm#Table-7.5.3.29.D).
- Type assignment, Body, placement, ports, duct connections and system
  membership are separately authored. This rule inserts no type, device,
  links, geometry or acoustic data.

### Flow meter type assignment

- An authored [IfcFlowMeter](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFlowMeter.htm)
  may omit its occurrence enum when untyped. An explicit occurrence enum is
  one of the [six IFC values](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFlowMeterTypeEnum.htm).
  An occurrence with `USERDEFINED` requires its authored `object_type`.
- An authored [IfcFlowMeterType](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFlowMeterType.htm)
  requires `predefined_type`. Supply `NOTDEFINED` only when intended.
  `USERDEFINED` on the type requires its authored `element_type`.
- An explicit assignment to a native flow meter needs the matching type.
  Leave the occurrence enum unset or null. A second supplied enum fails even
  when it agrees. This includes raw assignments to a native occurrence. See
  [Table 7.5.3.41.D](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFlowMeter.htm#Table-7.5.3.41.D).
- To attach an authored water-meter property to a `WATERMETER` type, use an
  existing `property_sets[]` row with its type GlobalId in `object_ids`.
  [Pset_FlowMeterTypeWaterMeter](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_FlowMeterTypeWaterMeter.htm)
  defines the enumerated `Type` property. Use its published
  [PEnum_WaterMeterType](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/PEnum_WaterMeterType.htm)
  domain and only the authored selection in the property's `values`.
  The exporter does not assign that set or a water-meter subtype by default.
- Type assignment, Body, placement, ports, pipe links and system service are
  separately authored. This rule inserts no components, links, or measurements.

### Tube bundle occurrences and types

- Use [IfcTubeBundle](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcTubeBundle.htm)
  for an authored thermal-component occurrence. Select its existing Body or
  leave the selector unset. Supply any placement and aggregation under an
  authored coil or other equipment separately.
- An untyped occurrence may omit `predefined_type`. If supplying
  [IfcTubeBundleTypeEnum](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcTubeBundleTypeEnum.htm),
  use `FINNED`, `USERDEFINED`, or `NOTDEFINED`. An occurrence with
  `USERDEFINED` needs its authored `object_type`.
- An authored [IfcTubeBundleType](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcTubeBundleType.htm)
  requires an explicit `predefined_type`. Use `NOTDEFINED` only when
  supplied. `USERDEFINED` on a type needs `element_type`. Types may be
  unassigned.
- If a type is assigned to a native bundle, it must be `IfcTubeBundleType`.
  Leave the occurrence enum unset or null. A supplied conflict is an error
  even if both enums agree. The rule also applies to an authored raw type
  association targeting a native bundle. See
  [Table 7.5.3.59.D](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcTubeBundle.htm#Table-7.5.3.59.D).
- The exporter adds no equipment, tube geometry, material, fluid values,
  controls, ports, inferred host or performance data. Existing explicit
  assemblies and the raw record route remain unchanged.

### Waste terminal type assignment

- Use [`IfcWasteTerminal`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcWasteTerminal.htm) for authored drainage terminals, including roof drains and floor waste in [`IfcWasteTerminalTypeEnum`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcWasteTerminalTypeEnum.htm). An occurrence without a type can leave its `predefined_type` unset. Occurrence `USERDEFINED` requires `object_type`.
- An authored [`IfcWasteTerminalType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcWasteTerminalType.htm) requires an explicit `predefined_type`. Supply `NOTDEFINED` explicitly when intended. Type `USERDEFINED` requires `element_type`.
- If a native waste terminal binds a type, that type must be `IfcWasteTerminalType`; leave the occurrence's own `predefined_type` unset or null. This includes a schema-driven assignment to a native waste terminal. The exporter reports a supplied occurrence enum or wrong type. See [Table 7.6.3.9.D](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcWasteTerminal.htm#Table-7.6.3.9.D).
- Author any body, roof relation, placement, ports and links separately. Label only the authored system. The exporter infers no pipe layout, connectivity, dimensions, flow or performance.

### Pump type assignment

- An untyped [`IfcPump`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPump.htm) may supply its [`IfcPumpTypeEnum`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPumpTypeEnum.htm) value or leave it unset. `USERDEFINED` requires `object_type`.
- An authored [`IfcPumpType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPumpType.htm) requires an explicit `predefined_type`. Supply `NOTDEFINED` explicitly when intended. `USERDEFINED` requires `element_type`.
- When a native pump has a type assignment, the type must be `IfcPumpType` and the occurrence's own `predefined_type` must be unset or null. This includes a schema-driven assignment to a native pump. A supplied occurrence enum or wrong type is reported as an error. See [Table 7.5.3.53.D](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPump.htm#Table-7.5.3.53.D).
- Author bodies, placements, ports, their links and system membership separately. The exporter infers no pump shape, piping or equipment performance.

### Valve type assignment

- An untyped [`IfcValve`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcValve.htm) may supply its [`IfcValveTypeEnum`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcValveTypeEnum.htm) value or leave it unset. `USERDEFINED` requires `object_type`.
- An authored [`IfcValveType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcValveType.htm) requires an explicit `predefined_type`. Supply `NOTDEFINED` explicitly when intended. `USERDEFINED` requires `element_type`.
- When a native valve has a type assignment, the type must be `IfcValveType` and the occurrence's own `predefined_type` must be unset or null. This includes a schema-driven assignment to a native valve. The exporter reports a supplied occurrence enum or wrong type. Ports, flow-control relationships and system membership remain authored separately.

### Ramp occurrence and type classification

- An untyped [`IfcRamp`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRamp.htm) can omit `predefined_type` or supply one of the released `IfcRampTypeEnum` values. An authored `USERDEFINED` on the occurrence needs its `object_type`.
- An authored [`IfcRampType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRampType.htm) needs explicit `types[].predefined_type`, even if it has no assigned ramps. `NOTDEFINED` is written only when explicitly supplied. `USERDEFINED` on the type needs its `element_type`.
- A native ramp assigned to an `IfcRampType` leaves its occurrence `predefined_type` unset. This applies to a native or schema-record assignment targeting the native ramp. See [IFC 4.3.2.0 Table 6.1.3.24.E](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRamp.htm#Table-6.1.3.24.E). Conflicts are reported; the exporter does not copy or discard a value to resolve them.
- The modeled ramp keeps its Body, placement, tags, material, containment, and other authored links. This route does not add ramp parts or calculate slope, accessibility, load, or compliance. The raw-only route and ramp-flight, stair, and railing semantics are unchanged.

### House coverings and finishes

- Use [`IfcCovering`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCovering.htm) for authored ceiling panels, flooring, cladding, insulation, or other released covering kinds. Select an existing body if the source contains one. For an occurrence with no assigned type, `predefined_type` is optional and `USERDEFINED` requires `object_type`.
- Use [`IfcCoveringType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCoveringType.htm) for an authored reusable type. Supply a `predefined_type` from [`IfcCoveringTypeEnum`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCoveringTypeEnum.htm), including `NOTDEFINED` only if intended. `USERDEFINED` requires `element_type`. The type may exist without assigned occurrences.
- Assign an occurrence to one covering type with `types[].occurrence_ids`, or leave it untyped. A typed occurrence leaves its enum unset because the type already supplies it. The exporter reports a wrong or duplicate type assignment or a second authored enum. The same rules apply to schema-record assignments targeting native coverings.
- Express spatial containment separately with `relationships[].kind: "contains"` and the authored room ID. Express element decomposition separately with `kind: "aggregates"` and the authored host ID. A covering that only references a room uses `kind: "references"`. These choices use the existing relationships. The exporter adds no host, containment, cut, or deprecated covering relationship.
- Author material associations and layer order separately. A type assignment neither changes a covering's body or placement nor adds a material or layer.

### Architectural design grids

- Use [IfcGrid](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcGrid.htm) in objects[].ifc_class. Supply placement.origin as the authored world-frame origin. placement.rotation_deg uses the existing placement syntax; its omitted value means zero rotation. [IfcPositioningElement.HasPlacement](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPositioningElement.htm) requires a grid placement.
- Supply nonempty grid_axes.u and grid_axes.v lists. Supply grid_axes.w only for an authored third axis list. Omitted or null w stays unset. Keep the authored order within each list.
- Each [IfcGridAxis](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcGridAxis.htm) takes at least two points in the grid's local XY plane and scene length units. Supply same_sense as an explicit Boolean. An optional axis_tag is written literally. Sharing positions or tags between records does not merge them. The native axis route writes polylines; other authored curve types use the schema-record route.
- The [predefined_type](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcGridTypeEnum.htm) and spatial containment are optional and explicit. This route adds no Body or display label, does not calculate grid intersections, and does not make other objects use grid placement.

### Surface features

- Use [`IfcSurfaceFeature`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcSurfaceFeature.htm) as an authored `objects[].ifc_class` for a surface mark, tag, treatment, or another type listed in the schema. `predefined_type` is optional. `USERDEFINED` requires `object_type`.
- Give the feature an authored `id`. Add one `relationships` entry with `kind: "adheres_to"`, the host `IfcElement` ID in `relating_id`, and one or more feature IDs in `related_ids`. The exporter writes [`IfcRelAdheresToElement`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelAdheresToElement.htm). Each feature uses exactly one such link and has no direct spatial containment. The host can keep its own spatial containment.
- Supply the feature's geometry through its occurrence selector, or omit `select` for a feature record without source geometry. When both elements have placements, the exporter expresses the feature's existing world frame relative to the host. It does not derive a contact surface, modify either body, or add a material or treatment value.

## Units and material semantics

- Geometry coordinates, opening/occurrence dimensions, material-layer thickness and offset, and authored placement origins use the scene's declared length unit. Coordinate data is converted once as needed for output.
- Material mass density is kg/m³; conductivity is W/(m·K); specific heat capacity is J/(kg·K); assembly thermal transmittance is W/(m²·K). Each optical ratio is in `[0, 1]`.
- Layer thickness is nonnegative. An authored zero-thickness `SOLID` can represent a membrane. `AIR_GAP` and `VENTILATED` are explicit cavity semantics and do not have a material key. A missing material key alone only means unspecified. Omitted usage (`axis`, `sense`, `offset`) leaves a plain ordered layer set; if any usage field is supplied, all three are required.
- For an authored `rotational_frequency` property, use `rev/s` for revolutions per second or `rev/min` (alias `rpm`) for revolutions per minute. For example, [pump nominal rotation speed](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_PumpTypeCommon.htm) and [fan nominal rotation speed](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_FanTypeCommon.htm) use this measure. The supplied value is unchanged; the property unit uses inverse seconds or inverse minutes. Omit the unit or set it to null to leave the override unset. No project unit or rotation speed is added. `Hz` is a separate frequency measure and unit.
- Quantities keep their supplied unit symbol. Without an explicit unit, input lengths, areas and volumes use the scene length unit and its powers. The IFC output uses the declared project length unit, m² for areas and m³ for volumes. Mass and time default to kg and s. Counts are integers. No values are inferred from geometry.
- A quantity set may include `method_of_measurement`. A simple quantity may include `formula`. The exporter keeps both as authored labels and writes the supplied `value`; it does not evaluate formulas or measure geometry.

### Grouped quantities for finishes

- Add an optional `complex_quantities` array to a quantity set. Each [`IfcPhysicalComplexQuantity`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPhysicalComplexQuantity.htm) group has an authored `name`, `discrimination`, and nonempty `quantities` list. Example: one group for each named material layer, with recorded area and volume entries. The layer names and values are supplied by the source, not read from geometry or material associations.
- A group may include `description`, `quality`, and `usage`. Its simple members use the existing quantity kinds, value, unit, and formula fields. There is one group level on this metadata route. The set may contain simple entries, groups, or both.
- Names are unique within each IFC parent set. The same simple quantity name may appear in different groups. Both typed values and their case are preserved as supplied.
- An occurrence still uses its authored `IfcRelDefinesByProperties` relationship; a type receives the existing direct `HasPropertySets` attachment. A group does not add a quantity, convert a layer to geometry, or infer values.
- Geographic axis components or `true_north` are dimensionless. Authoring either does not silently rotate or geolocate the scene.

### Scaled map conversion

- Supply `georeferencing.map_conversion.axis_factors: [x, y, z]` to write [`IfcMapConversionScaled`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMapConversionScaled.htm). Each value is the dimensionless factor for that source axis. All three are required when you use this field. Omit it or use `null` to retain [`IfcMapConversion`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMapConversion.htm).
- The IFC operation applies the existing common `scale` for units and the supplied per-axis factors before map rotation and translation. Changing the export's length units changes the unit scale as before; it does not change the supplied axis factors.
- This field writes conversion data only. It does not move, rotate or scale local geometry, alter occurrence placement or true north, or choose a CRS. The values do not establish that the map operation is suitable for a survey or has an inverse.
