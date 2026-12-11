# Attach an authored IFC bounding box

`objects[].bounding_box` optionally attaches an existing authored
`IfcBoundingBox` to an evaluated Sculta part or instance. Use an occurrence
that exports an `IfcProduct` with an existing Body and local placement. The field does not
create a product, geometry, placement, or bounds.

Use `{"ref":"key"}` with the exact local key of an `IfcBoundingBox` in
[`ifc_records`](schema-records.md). Its `Corner` must reference an
`IfcCartesianPoint` with exactly three coordinates. Each of `XDim`, `YDim`
and `ZDim` must be finite and positive. Box axes are the positive axes of the selected
occurrence's IFC local frame. The author supplies the lower corner and
dimensions; the exporter does not calculate the box or check that it encloses
the Body.

Omitting `bounding_box` or setting it to `null` does not attach a Box. An
unknown key, wrong resource type, or incompatible owner is an export error.
Keys address the authored record, not a STEP line number, a path or a URL.

## Example

Save this as `authored-box.sculta` and run
`sculta-ifc export --script authored-box.sculta --out authored-box.ifc`.

```text
units("ft")
bracket = box(2, 1, 1.5, z0=0) | rot(0, 0, 90) | move(4, -2, 0.5)
spacer = box(0.25, 0.25, 0.25) | move(0, 3, 0)
# sculta-ifc:begin v1
# {
#   "objects": [{
#     "select":{"kind":"part","name":"bracket"},
#     "id":"0000000000000000000101",
#     "placement":{"origin":[4,-2,0.5],"rotation_deg":90},
#     "bounding_box":{"ref":"bracket-box"}
#   }],
#   "ifc_records": [
#     {"key":"bracket-box","entity":"IfcBoundingBox","fields":{
#       "Corner":{"ref":"bracket-box-corner"},"XDim":0.6096,"YDim":0.3048,"ZDim":0.4572}},
#     {"key":"bracket-box-corner","entity":"IfcCartesianPoint","fields":{
#       "Coordinates":[-0.3048,-0.1524,0]}}
#   ]
# }
# sculta-ifc:end
```

The modeling operations and authored `placement.origin` are in feet. The
IFC project length unit for this scene is metre. The raw Box and Corner numbers
are **already in metres** and are not scaled again. Applying the occurrence's
existing placement maps the supplied local corner to
`[1.3716, -0.9144, 0.1524]` m in world coordinates. The unannotated spacer
retains its own Body with no Box attachment.

## IFC records

The selected product retains its existing placement, Body and other
representations. Its same `IfcProductDefinitionShape` also contains the added
shape with identifier `Box` and type `BoundingBox`. That shape contains one
item: the exact authored box record. It uses a `Box` subcontext under the
existing 3D Model context, with target view `MODEL_VIEW`. When multiple authored boxes are attached, these
representations share that subcontext. The Body is not replaced or restyled.

The [authoring schema](schema/model-data-v1.json) checks the structure of the
optional key. The exporter checks the resolved record types, dimensions, and
owner. This feature does not define whether a particular IFC reader displays
or consumes Box geometry.

Published IFC 4.3.2.0 references: [Box Geometry](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/concepts/Product_Shape/Product_Geometric_Representation/Box_Geometry/content.html),
[IfcBoundingBox](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcBoundingBox.htm),
and [IfcShapeRepresentation](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcShapeRepresentation.htm).
