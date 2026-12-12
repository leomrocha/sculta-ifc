# Attach an authored IFC FootPrint curve

## Input

- `objects[].footprint_polyline: {"ref":"author-key"}` attaches an existing `IfcPolyline` or `IfcIndexedPolyCurve` from [`ifc_records`](schema-records.md). The target occurrence must be an evaluated Sculta part or instance that exports an `IfcProduct` with a Body and local placement. The existing `select` field identifies the occurrence receiving the metadata; it does not select objects for export.

- `IfcPolyline.Points` references at least two authored `IfcCartesianPoint` records. Each point has exactly two finite coordinates. The exporter keeps the original polyline ID, point IDs and point order.

- For `IfcIndexedPolyCurve`, `Points` references an existing `IfcCartesianPointList2D` with at least two finite XY pairs. Omit `Segments` or use `null` for straight segments traversing those points in their supplied order. For an explicit sequence, supply connected [`IfcLineIndex`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcLineIndex.htm) or [`IfcArcIndex`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcArcIndex.htm) segments, for example `[{"as":"IfcArcIndex","value":[2,4,1]},{"as":"IfcLineIndex","value":[1,3]}]`. Each start index must match the preceding end index. Consecutive points on a line must be distinct at IFC context precision. An arc uses exactly three indices for its start, intermediate point, and end. These points must be distinct and noncollinear at IFC context precision. Unused rows and their tags stay in the bank. The exporter does not replace an arc with chords. The existing inline and raw routes are unchanged. The exporter reuses the curve and point list without copying them and retains any supplied `TagList`, `SelfIntersect` and index order. All serialized XY values keep their authored decimal value.

- An open path stays open. For a closed path, explicitly repeat the first point reference at the end of `IfcPolyline.Points`, or repeat the first XY pair at the end of an implicit `IfcCartesianPointList2D.CoordList`. An explicit indexed path closes when its final index equals its first index. Equal XY coordinates at different endpoint indices do not close that path. The exporter neither projects a 3D path to 2D nor adds a closing segment.

- Raw point coordinates use the occurrence's IFC local XY frame and the **output IFC project length unit**. Do not convert them a second time. Native [`curve_representations`](curves.md) instead take coordinates in the **Sculta scene length unit**.

- Omit the field or use `null` to skip this attachment. Existing native FootPrint curves still export. The exporter does not infer a FootPrint from a Body.

## Runnable example

Save as `authored-footprint.sculta`. Run `sculta-ifc export --script authored-footprint.sculta --out authored-footprint.ifc` with a new output path.

```text
units("ft")
bracket = box(2, 1, 1.5, z0=0) | rot(0, 0, 90) | move(4, -2, 0.5)
cover = box(2, 1, 0.25, z0=0) | move(-3, 4, 0)
# sculta-ifc:begin v1
# {
#   "objects": [
#     {"select":{"kind":"part","name":"bracket"},"id":"0000000000000000000101",
#      "placement":{"origin":[4,-2,0.5],"rotation_deg":90},
#      "footprint_polyline":{"ref":"open-path"}},
#     {"select":{"kind":"part","name":"cover"},"id":"0000000000000000000102",
#      "placement":{"origin":[-3,4,0],"rotation_deg":0},
#      "footprint_polyline":{"ref":"closed-path"}}
#   ],
#   "ifc_records": [
#     {"key":"open-path","entity":"IfcPolyline","fields":{
#       "Points":[{"ref":"point-a"},{"ref":"point-b"},{"ref":"point-c"}]}},
#     {"key":"closed-path","entity":"IfcPolyline","fields":{
#       "Points":[{"ref":"point-a"},{"ref":"point-b"},{"ref":"point-c"},{"ref":"point-a"}]}},
#     {"key":"point-a","entity":"IfcCartesianPoint","fields":{"Coordinates":[-0.3048,-0.1524]}},
#     {"key":"point-b","entity":"IfcCartesianPoint","fields":{"Coordinates":[0.3048,-0.1524]}},
#     {"key":"point-c","entity":"IfcCartesianPoint","fields":{"Coordinates":[0.1524,0.1524]}}
#   ],
#   "curve_representations": [{
#     "element_id":"0000000000000000000101","identifier":"FootPrint",
#     "curves":[{"kind":"IfcPolyline","points":[[0,0],[1,0],[1,0.5]]}]
#   }]
# }
# sculta-ifc:end
```

The scene and `placement.origin` use feet. The IFC project length unit is metre. The raw point coordinates are already in metres. After applying the bracket's IFC occurrence rotation and translation, the three raw path vertices have these XY coordinates in metres (decimal point notation):

1. `[1.3716, -0.9144]`

2. `[1.3716, -0.3048]`

3. `[1.0668, -0.4572]`

The bracket's native 2D curve uses feet; its second point `[1, 0]` writes as `[0.3048, 0]` m in the same local XY frame. The cover has the separate closed path. Its first and last points are the same IFC point record. The example uses explicit footprint paths and keeps both Bodies.

## IFC output

- Each occurrence receiving this attachment retains one `IfcProductDefinitionShape`. Its FootPrint uses `RepresentationIdentifier='FootPrint'` and `RepresentationType='GeometricCurveSet'`. A plain polyline or an indexed curve with absent or null `Segments` remains a direct item. An explicit indexed path reuses its authored `IfcIndexedPolyCurve` inside one `IfcGeometricCurveSet` as specified by the [FootPrint GeomSet PolyCurve concept](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/concepts/Product_Shape/Product_Geometric_Representation/FootPrint_Geometry/FootPrint_GeomSet_Geometry/FootPrint_GeomSet_PolyCurve_Geometry/content.html). Existing native FootPrint groups stay separate in the same representation, and layers still point to the exact resources they named. IFC defines `Items` as a set; the authored geometry keeps its ordered coordinate and index lists.

- FootPrint representations use the shared 2D `Plan` parent context and the `FootPrint` subcontext with target view `PLAN_VIEW`. These contexts are written only when explicit native or attached FootPrint data uses them. Existing Body, Axis, Reference and Box data remain separate.

- The [authoring schema](schema/model-data-v1.json) checks the structure of the optional key. The exporter resolves the exact resource key, validates the occurrence and verifies the point types, count and dimensions. Invalid attachments fail before publication. This feature does not infer elevation, an inner or outer boundary role, or display behavior in a particular viewer.

## Check the authoring schema

Run from the add-on source directory with Python and `jsonschema` available. These Draft 2020-12 checks cover the field shape. Graph resolution and geometry validation run at export.

```sh
python3 - <<'PY'
import json
from pathlib import Path
from jsonschema import Draft202012Validator

schema = json.loads(Path("schema/model-data-v1.json").read_text())
Draft202012Validator.check_schema(schema)
validator = Draft202012Validator(schema)
owner = {"select": {"kind": "part", "name": "bracket"}}
path = {"ref": "open-path"}
cases = [
    (owner, True),
    ({**owner, "footprint_polyline": None}, True),
    ({"ifc_class": "IfcBeam", "footprint_polyline": None}, True),
    ({**owner, "footprint_polyline": path}, True),
    ({"ifc_class": "IfcBeam", "footprint_polyline": path}, False),
    ({"ifc_class": "IfcBeam", "select": None, "footprint_polyline": path}, False),
    ({**owner, "footprint_polyline": {}}, False),
    ({**owner, "footprint_polyline": {"ref": " "}}, False),
    ({**owner, "footprint_polyline": {"ref": 1}}, False),
    ({**owner, "footprint_polyline": {**path, "extra": True}}, False),
]
for obj, expected in cases:
    assert validator.is_valid({"objects": [obj]}) == expected, obj
PY
```

Published IFC 4.3.2.0 references: [FootPrint Geometry](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/concepts/Product_Shape/Product_Geometric_Representation/FootPrint_Geometry/content.html), [IfcPolyline](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPolyline.htm), [IfcIndexedPolyCurve](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcIndexedPolyCurve.htm), [IfcCartesianPointList2D](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCartesianPointList2D.htm), and [IfcShapeRepresentationTypes](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcShapeRepresentationTypes.htm).
