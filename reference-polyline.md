# Attach an authored IFC Reference polyline

`objects[].reference_polyline` optionally attaches an existing authored
`IfcPolyline` to an evaluated Sculta part or instance. The occurrence must
already export an `IfcProduct` with a Body and local placement. The field
does not create, remove, or move an occurrence or change its geometric Body.

Use `{"ref":"key"}` with the exact local key of an `IfcPolyline` in
[`ifc_records`](schema-records.md). Its `Points` must reference at least two
authored `IfcCartesianPoint` records in order, each with three finite
coordinates. The exporter reuses those records and preserves their order.
It does not sort, move, or close the polyline. To supply a closed path,
repeat the first point at the end of the list.

Raw coordinates are already in the output IFC project's length unit and in
the selected occurrence's IFC local frame. The exporter does not scale
them again. This differs from native [`curve_representations`](curves.md),
whose coordinates are authored in Sculta scene units.

## Example

Save this as `authored-reference.sculta` and run
`sculta-ifc export --script authored-reference.sculta --out authored-reference.ifc`.

```text
units("ft")
bracket = box(2, 1, 1.5, z0=0) | rot(0, 0, 90) | move(4, -2, 0.5)
spacer = box(0.25, 0.25, 0.25) | move(0, 3, 0)
# sculta-ifc:begin v1
# {
#   "objects": [
#     {"select":{"kind":"part","name":"bracket"},"id":"0000000000000000000101",
#      "placement":{"origin":[4,-2,0.5],"rotation_deg":90},
#      "bounding_box":{"ref":"bracket-box"},"reference_polyline":{"ref":"bracket-path"}},
#     {"select":{"kind":"part","name":"spacer"},"id":"0000000000000000000102"}
#   ],
#   "ifc_records": [
#     {"key":"bracket-box","entity":"IfcBoundingBox","fields":{
#       "Corner":{"ref":"point-a"},"XDim":0.6096,"YDim":0.3048,"ZDim":0.4572}},
#     {"key":"bracket-path","entity":"IfcPolyline","fields":{
#       "Points":[{"ref":"point-a"},{"ref":"point-b"},{"ref":"point-c"}]}},
#     {"key":"point-a","entity":"IfcCartesianPoint","fields":{"Coordinates":[-0.3048,-0.1524,0]}},
#     {"key":"point-b","entity":"IfcCartesianPoint","fields":{"Coordinates":[0.3048,-0.1524,0.1524]}},
#     {"key":"point-c","entity":"IfcCartesianPoint","fields":{"Coordinates":[0.1524,0.1524,0.3048]}}
#   ],
#   "curve_representations": [
#     {"element_id":"0000000000000000000101","identifier":"Reference",
#      "curves":[{"kind":"IfcPolyline","points":[[0,0,0],[1,0,0]]}]},
#     {"element_id":"0000000000000000000102","identifier":"Reference",
#      "curves":[{"kind":"IfcPolyline","points":[[0,0,0],[0.125,0,0.25]]}]}
#   ]
# }
# sculta-ifc:end
```

The modeling operations and `placement.origin` are in feet. The IFC project
length unit is metre. The raw Box and bracket path are already in metres.
The path's first point is the same authored record as the Box corner.
The occurrence's 90° rotation about Z and translation map the three local
vertices to these world coordinates, in metres:

1. `[1.3716, -0.9144, 0.1524]`
2. `[1.3716, -0.3048, 0.3048]`
3. `[1.0668, -0.4572, 0.4572]`

The bracket also has a native Reference curve. Its second local point
`[1, 0, 0]` ft writes as `[0.3048, 0, 0]` m. The two bracket curves share
one Reference representation. The spacer has its own Reference
representation: its second local point `[0.125, 0, 0.25]` ft writes as
`[0.0381, 0, 0.0762]` m. Both original Bodies and the bracket's
[Box](bounding-box.md) remain in the file.

## Attachment and validation

The occurrence retains one `IfcProductDefinitionShape` and one Reference
`IfcShapeRepresentation` of type `Curve3D`. If the occurrence has native
Reference curves, the exporter writes all of them and the exact authored
polyline into the same representation. Native items are written first in
the STEP text, followed by the raw item. IFC defines [`Items`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRepresentation.htm)
as an unordered set; each polyline still has its own ordered point list.

Each occurrence has its own Reference representation. Reference
representations use the shared Model subcontext `Reference` with target
view `MODEL_VIEW`. The attachment does not affect an existing Axis,
FootPrint, or Box. Omit the field or use `null` to skip this attachment
and leave any native Reference unchanged.

The [authoring schema](schema/model-data-v1.json) checks the structure of the
optional key. The exporter checks owner eligibility, the referenced record
types, and point count and dimensions. This feature does not assert how
a reader displays Reference geometry or support every Reference item type.

Published IFC 4.3.2.0 references: [Reference Geometry](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/concepts/Product_Shape/Product_Geometric_Representation/Reference_Geometry/content.html),
[IfcPolyline](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPolyline.htm),
[IfcShapeRepresentation](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcShapeRepresentation.htm),
and [IfcShapeRepresentationTypes](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcShapeRepresentationTypes.htm).
