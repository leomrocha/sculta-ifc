# Author native IFC curves

The optional `curve_representations` annotation adds IFC shapes to an authored occurrence. It does not select objects for export or replace their evaluated Sculta bodies. Use the existing occurrence's GlobalId in `element_id`.

| Identifier | Curve coordinates | IFC representation | Context |
|---|---|---|---|
| `Axis` | 2D or 3D, all items same dimension | `Curve2D` or `Curve3D` | Model / Graph view |
| `FootPrint` | 2D | `GeometricCurveSet`, containing an `IfcGeometricCurveSet` | Plan / Plan view |
| `Reference` | 3D | `Curve3D` | Model / Model view |

Coordinates use the occurrence's IFC local frame. Coordinates and lengths use the Sculta scene unit; direction ratios are unitless. Two-dimensional coordinates use the occurrence's local XY plane. The exporter applies the IFC file's unit encoding without modifying the underlying Sculta scene.

## Fields

- **IfcPolyline:** `points` is an ordered list of at least two two- or three-component coordinates. For a closed path, repeat the first coordinate as the last.

- **IfcIndexedPolyCurve:** `points` has the same dimension rule. Optional `segments` describes line and circular-arc segments by one-based point indices. Each `IfcLineIndex` has at least two indices. Each `IfcArcIndex` has exactly three indices: start, point on arc, and end. Consecutive segments share an endpoint index. Arc points must be non-collinear at the IFC context precision of 0.00000001 m. Without `segments`, the point list describes a polyline. `self_intersect` is optional and is never inferred.

- **IfcCircle:** `center` is a two- or three-component coordinate. `radius` is a positive length.

- **IfcEllipse:** `center` is a two- or three-component coordinate. `semi_axis1` and `semi_axis2` are positive lengths. The orientation of the first semi-axis is the conic's reference direction.

- **Conic orientation:** In 2D, optional `ref_direction` has two components. In 3D, optional `axis` and `ref_direction` both have three components and must either both be present or both be absent. Specified directions must be nonzero; 3D axis and reference directions must not be parallel.

- **IfcTrimmedCurve:** Supply an authored `basis` of kind `IfcCircle` or `IfcEllipse` with the same fields as a standalone conic. The trim makes the result bounded. Do not supply an already-bounded curve as its basis.

An `Axis` representation takes bounded curves: `IfcPolyline`, `IfcIndexedPolyCurve` or `IfcTrimmedCurve`. A full, untrimmed circle or ellipse is supported only in `FootPrint` and `Reference`. This is IFC schema export, not a claim of conformance to a particular model view.

## Trimmed conics

Provide one or two choices in each of `trim1` and `trim2`. A choice is:

- `{"kind":"IfcParameterValue","value":90,"angle_unit":"degree"}` or another finite angle with unit `degree` or `radian`.
- `{"kind":"IfcCartesianPoint","coordinates":[0,1]}`. The coordinates are in the occurrence IFC local frame (not the conic's parameter coordinates) and use the declared scene length unit. Use the same dimensionality as the basis.

A trim with two choices must have one of each kind. The Cartesian point must be on the conic; when both forms are present they must identify the same point. The exporter checks those geometric conditions at the IFC context precision of 0.00000001 m, allowing for floating-point roundoff. It does not move a supplied point to fit the curve.

Provide `sense_agreement` explicitly. `true` follows the basis direction; `false` runs opposite to it. On a closed basis, the sense and the two trimming locations determine the traversed arc. The endpoints are not sorted. When both ends supply parameters, they must be different on the closed conic: 0 and 360 degrees refer to the same point, not a full-circle trim. Provide `master_representation` as `CARTESIAN`, `PARAMETER`, or `UNSPECIFIED`. It expresses a preference where both choices are supplied, not a requirement for a second choice where only one is supplied.

The IFC project unit for these angular parameters is radian. Input degrees are converted once. Cartesian coordinates, radii and semi-axes convert separately as lengths. Direction ratios are unitless. A curve with only Cartesian trims does not require the exporter to add a plane-angle unit. The exporter does not infer a trim from a mesh, use it to clip the Body, or create geometry for another occurrence.

## Example

Put this member in the [optional model data](model-data.md) object. The object with the supplied GlobalId must already exist in the source model:

```json
"curve_representations": [
  {
    "element_id": "0000000000000000000101",
    "identifier": "Axis",
    "curves": [
      {
        "kind": "IfcIndexedPolyCurve",
        "points": [[0, 0], [4, 0], [5, 1], [4, 2]],
        "segments": [
          {"kind": "IfcLineIndex", "indices": [1, 2]},
          {"kind": "IfcArcIndex", "indices": [2, 3, 4]}
        ]
      }
    ]
  }
]
```

## Trimmed conic example

Save this as `trimmed-conic.sculta` and run `sculta-ifc export --script trimmed-conic.sculta --out trimmed-conic.ifc`.

```text
units("m")
disk = cyl(1, 0.20)
spacer = box(0.10, 0.10, 0.10) | move(2, 0, 0)
# sculta-ifc:begin v1
# {
#   "objects": [
#     {"select":{"kind":"part","name":"disk"},"id":"0000000000000000000101"}
#   ],
#   "curve_representations": [{
#     "element_id":"0000000000000000000101",
#     "identifier":"FootPrint",
#     "curves":[{
#       "kind":"IfcTrimmedCurve",
#       "basis":{"kind":"IfcCircle","center":[0,0],"radius":1},
#       "trim1":[
#         {"kind":"IfcParameterValue","value":0,"angle_unit":"radian"},
#         {"kind":"IfcCartesianPoint","coordinates":[1,0]}
#       ],
#       "trim2":[{"kind":"IfcParameterValue","value":90,"angle_unit":"degree"}],
#       "sense_agreement":true,
#       "master_representation":"PARAMETER"
#     }]
#   }]
# }
# sculta-ifc:end
```

The example adds an authored quarter circle from (1, 0) to (0, 1) in the disk's 2D FootPrint. The IFC parameter at the second endpoint is π/2 radians. The disk and spacer still export their original geometric Bodies.

See the [export and readback fixture](tests/fixtures/wide_curves/source.sculta) for a Body with all three separate representation identifiers and a curve-only authored object.

Sources: [IFC4X3_ADD2 EXPRESS](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/annex-a-express.html), [Axis geometry](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/concepts/Product_Shape/Product_Geometric_Representation/Axis_Geometry/content.html), [FootPrint geometry](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/concepts/Product_Shape/Product_Geometric_Representation/FootPrint_Geometry/FootPrint_GeomSet_Geometry/content.html), [indexed polycurve](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcIndexedPolyCurve.htm).

Trim sources: [IfcTrimmedCurve](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcTrimmedCurve.htm), [IfcTrimmingSelect](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcTrimmingSelect.htm), [IfcTrimmingPreference](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcTrimmingPreference.htm), [Annex E.11.1 degrees](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/annex_e/trimmed-curve-parameters/curve-parameters-in-degrees.html), [Annex E.11.2 radians](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/annex_e/trimmed-curve-parameters/curve-parameters-in-radians.html). Those examples are informative. This feature covers explicit circle/ellipse trimming in the listed representations; it does not establish support for arbitrary trimmed basis curves, BRep construction, or a particular model view.
