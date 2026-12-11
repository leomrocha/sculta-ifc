# Authored IFC material profiles

`material_profile_sets` is optional model metadata. A profile identifies an authored cross-section definition and, optionally, a material from the same model. It does not create, trim, reposition or otherwise change a Sculta Body. A model does not need a beam, column, material, or profile set to export.

Put the profile definitions in `ifc_records` and give each required definition a local `key`. A material profile's `profile: {"ref":"key"}` uses that exact authored `IfcProfileDef` record. The exporter uses the record once, even if several material profiles refer to it. `composite_profile`, when supplied, must reference an authored `IfcCompositeProfileDef`; the exporter does not construct a section from the member list. The record's coordinates and dimensions are already in their applicable IFC units, as in [schema-driven records](schema-records.md).

## Example

Save this model as `beam-profiles.sculta` and run `sculta-ifc export --script beam-profiles.sculta --out beam-profiles.ifc`.

```text
units("m")
beam = box(0.20, 0.30, 2.4, z0=0)
spacer = box(0.10, 0.10, 0.10) | move(2, 0, 0)
# sculta-ifc:begin v1
# {
#   "objects": [
#     {"select":{"kind":"part","name":"beam"},"id":"0000000000000000000001","ifc_class":"IfcBeam"}
#   ],
#   "types": [{
#     "id":"0000000000000000000002","ifc_class":"IfcBeamType",
#     "name":"Test beam type","predefined_type":"BEAM",
#     "occurrence_ids":["0000000000000000000001"]
#   }],
#   "materials": [{"key":"steel","name":"Author's steel","category":"metal"}],
#   "ifc_records": [
#     {"key":"section-rectangle","entity":"IfcRectangleProfileDef","fields":{
#       "ProfileType":"AREA","ProfileName":"Rectangular section","XDim":0.20,"YDim":0.30}},
#     {"key":"section-circle","entity":"IfcCircleProfileDef","fields":{
#       "ProfileType":"AREA","ProfileName":"Round section","Radius":0.04,"Position":{"ref":"circle-position"}}},
#     {"key":"circle-position","entity":"IfcAxis2Placement2D","fields":{"Location":{"ref":"circle-origin"}}},
#     {"key":"circle-origin","entity":"IfcCartesianPoint","fields":{"Coordinates":[0.32,0]}},
#     {"key":"section-composite","entity":"IfcCompositeProfileDef","fields":{
#       "ProfileType":"AREA","Profiles":[{"ref":"section-rectangle"},{"ref":"section-circle"}]}}
#   ],
#   "material_profile_sets": [{
#     "name":"Two authored sections",
#     "object_ids":["0000000000000000000002"],
#     "profiles":[
#       {"profile":{"ref":"section-rectangle"},"material_key":"steel",
#        "name":"Main section","priority":0,"offset_values":[-0.05,0.10]},
#       {"profile":{"ref":"section-circle"},"name":"Secondary section"}
#     ],
#     "composite_profile":{"ref":"section-composite"},
#     "usages":[{
#       "object_ids":["0000000000000000000001"],
#       "cardinal_point":5,"reference_extent":2.4
#     }]
#   }]
# }
# sculta-ifc:end
```

The rectangular profile appears first, with the original authored steel record and two signed offsets. The second profile has no material, priority or offsets. The composite uses the two explicit profile definitions. One material relation links the authored type to the plain set. Another links the beam occurrence to its usage of that same set. Neither the beam nor the unannotated spacer is recreated or repositioned by the metadata.

## Fields and associations

| Input | Meaning |
|---|---|
| Set `profiles` | Required nonempty list of material profiles. IFC stores `MaterialProfiles : LIST [1:?]` in the same order. |
| Profile `profile` | Required `{"ref":"key"}` to an authored concrete `IfcProfileDef` or subtype. |
| Profile `material_key` | Optional exact key into `materials`; reuse references the same `IfcMaterial`. No material, catalog, or file lookup is performed. |
| Profile `priority` | Optional integer from 0 to 100 inclusive. An absent priority stays unset and differs from an authored zero. |
| Profile `offset_values` | Optional pair of signed scene lengths. The first is relative to the lower longitudinal position, the second to the upper position. Writes `IfcMaterialProfileWithOffsets.OffsetValues` in that order. Omit or use `null` to keep a plain `IfcMaterialProfile`. |
| Set `composite_profile` | Optional explicit reference to an existing `IfcCompositeProfileDef`. |
| Set or profile `name`, profile `category` | Optional IFC labels, at most 255 Unicode code points. |
| Set or profile `description` | Optional IFC text. It has no IFC label-length limit; the exporter separately checks the Part 21 encoded field limit. |
| Set `object_ids` | Optional explicit list of native authored target GlobalIds. Nonempty creates one `IfcRelAssociatesMaterial` linking those targets to the set; omitted or empty leaves the set unassociated. |
| Set `relationship_id` | Optional authored GlobalId of the relationship, allowed only with a nonempty target list. When omitted for an association, a technical ID is generated. The profiles and profile set are not IFC root records. |

An omitted or `null` optional profile value stays unset. The [authoring schema](schema/model-data-v1.json) checks input shape; the exporter resolves reference keys and checks IFC classes and relationships.

- Association targets are native authored occurrences or reusable types. Eligible roles are `IfcElement`, `IfcElementType`, `IfcStructuralMember`, and `IfcPort` or their subtypes, excluding `IfcFeatureElementSubtraction` and `IfcVirtualElement`. The convenience field does not target arbitrary `ifc_records` objects.
- IDs must be unique within one `object_ids` list. An `IfcBuiltElement` occurrence (for example a beam, wall or window) has at most one material association under the published `MaxOneMaterialAssociation` rule. The exporter checks this for conflicting native assignments. Type and occurrence targets are independent; assigning the type does not write new associations to its occurrences.
- Ordered material layers and constituent sets remain separate optional features.

## Occurrence usage

Each entry in the optional `usages` list describes one profile set usage. A plain usage writes `IfcMaterialProfileSetUsage`. The usage references its original native profile set IFC record. An omitted or `null` list, or an empty list, emits no usage.

| Input | Meaning |
|---|---|
| Usage `object_ids` | Nonempty list of eligible native `IfcElement` occurrences (not void or virtual elements). Ports and reusable types are supported for eligible plain-set associations, not this usage path. |
| Usage `relationship_id` | Optional stable GlobalId for the occurrence association. If omitted, the exporter generates a technical ID for the explicit association. |
| Usage `cardinal_point` | Optional integer greater than zero. IFC describes meanings for indices 1 through 19 but its formal rule has no upper limit. No alignment is calculated. |
| Usage `reference_extent` | Finite positive scene length when supplied. Required on each usage if any profile in the set supplies offsets. No default from the body's size or offset lengths. |

Each usage must have an association: the published inverse `IfcMaterialUsageDefinition.AssociatedTo` is `SET [1:?]`. A missing or empty target list is rejected. Use the plain set's `object_ids` for direct type associations. The published [Annex E Structural Curve Member example](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/annex_e/structural-analysis-model/structural-curve-member.html) also uses profile usage with a structural member. Structural-member occurrence classes are not mapped by the native Sculta occurrence path in this checkpoint.

Offsets and reference extent use the declared scene length unit and are converted once to the IFC project length unit. The input pair is not padded or sorted, and zero is not substituted for omission. A plain set with offsets and no usages does not require an extent. If a usage is present, the published `IfcMaterialProfileSetUsage.ReferenceExtent` definition requires an authored extent when the set has a profile with offsets.

The author is responsible for making the model geometry and reference axis compatible with the supplied section and usage. This feature preserves metadata without moving geometry or adding a new section or axis representation. It does not generate a swept section Body.

## Tapered occurrence usage

- In a native profile set's usage, give `end_profile_set_key` to write [IfcMaterialProfileSetUsageTapering](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMaterialProfileSetUsageTapering.htm). The enclosing set is `ForProfileSet` at the start. Give the end set an explicit local `key`. The usage references that existing set as `ForProfileEndSet`.
- Keys are unique, nonblank, and case-sensitive. They do not appear in IFC. The end set can precede or follow the start set. An explicit reference to the same set is valid. The exporter does not duplicate that IFC record or choose a set by IFC name.
- Optional `cardinal_end_point` is a positive integer and requires an end set. The start and end cardinal fields remain independent. Omission or null does not supply a cardinal value or choose an end set.
- The existing extent rule applies to offsets in the start set. The exporter does not compute an extent, material, section, axis, placement, or Body from this usage. The supplied profile definitions remain separate from any existing representation and are not rewritten.
- An omitted or null end key keeps the existing single-set path. A key on an otherwise unchanged set does not modify its IFC record. For raw IFC authoring, the existing schema-record route is unchanged.

## IFC 4.3.2.0 references

- [IfcMaterialProfile](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMaterialProfile.htm)
- [IfcMaterialProfileSet](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMaterialProfileSet.htm)
- [IfcMaterialProfileWithOffsets](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMaterialProfileWithOffsets.htm)
- [IfcMaterialProfileSetUsage](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMaterialProfileSetUsage.htm)
- [IfcMaterialUsageDefinition](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMaterialUsageDefinition.htm)
- [IfcCardinalPointReference](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCardinalPointReference.htm)
- [IfcProfileDef](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcProfileDef.htm)
- [IfcCompositeProfileDef](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCompositeProfileDef.htm)
- [IfcRelAssociatesMaterial](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelAssociatesMaterial.htm)
- [IfcBuiltElement](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcBuiltElement.htm)
