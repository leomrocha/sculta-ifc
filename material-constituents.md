# Authored IFC material constituents

`material_constituent_sets` is optional metadata in the model's existing IFC annotation block. A constituent records an authored material role, for example a frame or glazing. It does not create a part, a window, or a shape representation. It does not move, partition, or replace a geometric Body.

Materials are defined once in `materials`. Every constituent's `material_key` is an exact key into that list. Reusing the key in another constituent or a different material assignment references the same `IfcMaterial` record. A material key is local to the model annotation: it is not an IFC GlobalId, a catalog entry, a path, or a URL. Export does not look up, fetch, or infer a material.

## Model annotation

```text
units("m")
panel = box(1.2, 0.12, 1.05)
spacer = box(0.1, 0.1, 0.1) | move(2, 0, 0)
# sculta-ifc:begin v1
# {
#   "objects": [{
#     "select":{"kind":"part","name":"panel"},
#     "id":"0000000000000000000001",
#     "ifc_class":"IfcWindow"
#   }],
#   "materials": [
#     {"key":"frame","name":"Frame aluminium","description":"Author's frame description","category":"metal"},
#     {"key":"glass","name":"Clear glass","category":"glass"}
#   ],
#   "material_constituent_sets": [{
#     "name":"Panel material roles",
#     "object_ids":["0000000000000000000001"],
#     "constituents":[
#       {"material_key":"frame","name":"Framing","fraction":0.18,"category":"frame"},
#       {"material_key":"glass","name":"Glazing","fraction":0.76,"category":"glazing"}
#     ]
#   }]
# }
# sculta-ifc:end
```

The example explicitly classifies `panel` as a window. The material set does not classify it. The unannotated `spacer` stays in the export and has no material association from this set. The fractions are preserved as supplied even though they sum to 0.94. They are unitless; an omitted fraction is unset, not zero. The exporter neither calculates fractions from geometry nor normalizes them.

| Input | IFC mapping |
|---|---|
| `materials[].description` | Optional `IfcMaterial.Description` (`IfcText`). |
| `materials[].category` | Optional `IfcMaterial.Category` (`IfcLabel`). Distinct from a constituent category. |
| Set `name`, `description` | Optional `IfcMaterialConstituentSet.Name` and `.Description`. |
| Set `constituents` | `IfcMaterialConstituentSet.MaterialConstituents`. Omit or set to `null` to leave it unset. An authored array must have at least one entry. The IFC set is unordered, not a series of physical layers. |
| Constituent `material_key` | Required reference to an authored `IfcMaterial`. |
| Constituent `name`, `description`, `category`, `fraction` | Optional `IfcMaterialConstituent` attributes. Fraction, when present, is an `IfcNormalisedRatioMeasure` between 0 and 1 inclusive. |
| Set `object_ids` | Nonempty list: one `IfcRelAssociatesMaterial` links the listed valid authored targets to the set. Omitted or empty: no association. |
| Set `relationship_id` | Optional stable GlobalId for that relationship, allowed only with a nonempty target list. When it is omitted for an association, the exporter generates a technical relationship ID. Material resources and constituent sets do not have GlobalIds. |

Names and categories are IFC labels, limited to 255 Unicode code points. A description is IFC text with no IFC label-length limit. The exporter separately checks the Part 21 encoded field limit. An omitted or `null` optional text or fraction stays unset. The [authoring schema](schema/model-data-v1.json) checks input shape; the exporter also checks the referenced identities and allowed IFC roles.

Targets are explicit GlobalIds of native model-authored occurrences or reusable types. The allowed IFC classes are `IfcElement`, `IfcElementType`, `IfcStructuralMember`, and `IfcPort` or their subtypes, excluding `IfcFeatureElementSubtraction` and `IfcVirtualElement`.

- An occurrence and its type can each be addressed explicitly. The exporter does not copy a type's material association to its occurrences.
- Target IDs must be unique within each `object_ids` list. An `IfcBuiltElement` occurrence, such as a window or slab, allows at most one material association under `MaxOneMaterialAssociation`. If native direct, layer or constituent data would exceed that limit, the exporter reports the conflict and writes no file.
- Distinct valid associations on other target classes are preserved. IFC record annotations use their own explicit reference path; the native count check covers the native authoring fields.

Constituent sets differ from ordered `layer_assignments`. They do not have an axis, sense, offset, or thickness, and do not implement `IfcMaterialLayerSetUsage`.

## Standard

- [IfcMaterial](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMaterial.htm)
- [IfcMaterialConstituent](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMaterialConstituent.htm)
- [IfcMaterialConstituentSet](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMaterialConstituentSet.htm)
- [IfcRelAssociatesMaterial](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelAssociatesMaterial.htm)
- [IfcBuiltElement](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcBuiltElement.htm)
