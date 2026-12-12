# Attach an authored IFC Reference swept disk

## Input and output

- Set `objects[].reference_swept_disk_solid` to `{"ref":"pipe-sweep"}`. Use the exact key of an authored `IfcSweptDiskSolid` or supported `IfcSweptDiskSolidPolygonal` in `ifc_records`.
- Select an evaluated occurrence with a Body and a placement. Omit the field or use null to leave the occurrence unchanged. The field is an export input, not a command that edits the model.
- Export attaches the original IFC item as a separate `Reference` representation of type `AdvancedSweptSolid`. The existing Body, Axis, placement, ports, and other representations are retained. The exporter does not replace or cut the Body.

## Geometry contract

| IFC field | Input |
|---|---|
| `Directrix` | For `IfcSweptDiskSolid`: a two-point `IfcPolyline`, an `IfcIndexedPolyCurve` with one circular arc or the straight-arc-straight form below, or the parameter-trimmed `IfcLine` below. A nondegenerate open `IfcPolyline` with at least three ordered 3D points or open `IfcIndexedPolyCurve` with at least two ordered 3D points and no explicit `Segments` for the polygonal attachment. All use occurrence-local 3D coordinates. |
| `Radius` | Required finite outer radius greater than zero. |
| `InnerRadius` | Optional finite radius greater than zero and less than the outer radius. An omitted or null value leaves a solid disk. |
| `FilletRadius` | Optional for either supported polygonal directrix. Omit it or use null when no fillet was authored. |
| `StartParam`, `EndParam` | Omit or set to null. The start and end of the bounded Directrix supply the sweep bounds. |

Coordinates and radii use the **IFC project length unit**, not the Sculta input unit where the two differ. If the project uses millimetres, a radius of 8 means 8 mm. Supply all dimensions directly; the exporter does not derive radii, hollowing, paths, or flow data. It refuses to attach a linked decimal that would change value in the output.

### Straight Directrix

Supply an `IfcPolyline` with two distinct authored `IfcCartesianPoint` endpoints. The exporter keeps both endpoints and their order.

### Parameter-trimmed line Directrix

1. Supply an [`IfcTrimmedCurve`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcTrimmedCurve.htm) with an exact [`IfcLine`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcLine.htm) as `BasisCurve`. The line references a 3D Cartesian point and a vector with a nonzero 3D direction and positive magnitude in the IFC project length unit. Direction ratios do not need to have unit length.

2. Supply `MasterRepresentation: "PARAMETER"` and `SenseAgreement: true`. In `Trim1` and `Trim2`, supply one `{"as":"IfcParameterValue","value":number}` each, with `Trim1 < Trim2`. The signed parameters are dimensionless and have no `[0, 1]` restriction.

3. Keep the solid's own `StartParam` and `EndParam` unset or null. The existing trim resource provides the sweep bounds; the exporter neither computes nor changes them. With line point `P`, vector magnitude `M`, and normalized direction `D`, parameter `u` denotes `P + u × M × D`.

These limits apply to this attachment only. Other trim forms remain available through the schema-driven record path.

### Circular Directrix

1. Supply an `IfcCartesianPointList3D` with the authored coordinates.

2. Reference it as `IfcIndexedPolyCurve.Points` and set `Segments` to one typed arc, for example `[{"as":"IfcArcIndex","value":[3,1,2]}]`.

3. The three one-based indices select the start, an intermediate point on the arc, and the end, in that order. Use noncollinear points within the IFC representation context precision (1e-8 m, expressed in project units). For numerical stability, place the intermediate point near the middle of the arc, as described in the IFC specification.

4. Specify a disk `Radius` smaller than the radius of the circle defined by those points. Omit `SelfIntersect`, use null, or set it to false. The exporter keeps the supplied indices, coordinates, and optional point tags; it does not construct an arc or change any geometry.

### Straight-arc-straight Directrix

1. Supply one `IfcCartesianPointList3D` and three ordered `IfcIndexedPolyCurve.Segments`: a two-index `IfcLineIndex`, a three-index minor `IfcArcIndex`, and a two-index `IfcLineIndex`.

2. Use the exact preceding end index as the next start index. The path stays open. The straight runs must follow the arc tangent at both joins, in the forward direction and within the IFC context precision.

3. Author a disk `Radius` strictly smaller than the arc radius. Omit `SelfIntersect`, use null, or set it to false. Keep trims unset. The exporter attaches the authored resource and preserves its coordinates, indices and tags.

This is the tangent form in [IfcSweptDiskSolid Figure 8.8.3.43.A](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcSweptDiskSolid.htm). The check does not qualify arbitrary sweeps or miters. Use the existing schema-driven record route for other IFC forms.

### Polygonal Directrix

- Supply an authored [IfcSweptDiskSolidPolygonal](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcSweptDiskSolidPolygonal.htm). Omit `FilletRadius` or use null when the model specifies no fillet.
- A plain `IfcPolyline` refers to at least three finite local 3D Cartesian points in their authored order. The existing three-point route still checks an open bend at IFC context precision (`1e-8 m`). Longer paths keep every point and its original decimal value. This open route does not accept a repeated vertex, closed path or consecutive points coincident at that precision. It does not test arbitrary sweep intersections or miters.
- The indexed route references an authored `IfcCartesianPointList3D` with at least two finite local 3D points. IFC implicitly joins the points in their supplied order when `Segments` is omitted or null. The writer emits no indices, does not copy the point list, and preserves optional tags and unset/null/false `SelfIntersect`. An explicit true flag, repeated vertex, closed path or consecutive points coincident at the context precision are outside this open attachment. The checks do not qualify arbitrary sweep intersections or miters.
- On either supported polygonal directrix, a supplied `FilletRadius` must be a nonnegative length that is at least `Radius` (EXPRESS `CorrectRadii`).
- IFC §8.8.3.44.1 states separately for the plain polyline that the radius cannot exceed either end segment length or half any inner segment length. This attachment applies the same check to the implicit straight segments of an indexed polyline. Equality is allowed. A two-point indexed path has one segment and no inner segment or transition. The exporter checks the supplied radius against that segment and writes the radius unchanged.
- The original raw resource, Body, Axis, pose and relationships are retained. The exporter writes the supplied radius without changing coordinates or constructing fillet geometry. Other paths may use [schema-driven records](schema-records.md) under the released IFC rules. IfcOpenShell 0.9.0.post1 read the fillet and passed EXPRESS validation on the tested fixture but did not render its Reference. That reader result applies to the fixture.

Other curve forms and explicit trims on the solid's own `StartParam` and `EndParam` fields remain outside this attachment.
The schema-driven IFC record path remains available.

Sources: [IfcSweptDiskSolid](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcSweptDiskSolid.htm), [IfcIndexedPolyCurve](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcIndexedPolyCurve.htm), [IfcArcIndex](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcArcIndex.htm), [IFC4X3_ADD2 representation type function](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcShapeRepresentationTypes.htm).
