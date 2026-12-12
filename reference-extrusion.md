# Attach an authored IFC Reference swept-area solid

## Exporter input

`objects[].reference_swept_solid: {"ref":"author-key"}` references the exact
authored `IfcExtrudedAreaSolid`, `IfcExtrudedAreaSolidTapered`, or supported
`IfcFixedReferenceSweptAreaSolid`, `IfcRevolvedAreaSolid` or `IfcSurfaceCurveSweptAreaSolid`
in [`ifc_records`](schema-records.md). The owner
must be an evaluated Sculta occurrence with an IFC Body and local placement.
The selector identifies the owner without filtering the scene. Omit the
field or use `null` to leave the occurrence unchanged.

This is an exporter contract. The add-on's `schema` command displays the
input shape. This feature does not define a metadata-writing command,
editor workflow, or automatic agent discovery. Verification uses
programmatically generated synthetic fixtures.


## Authored revolved reference solid

An existing occurrence with a Body and placement can use
`reference_swept_solid: {"ref":"<authored solid key>"}` to attach a partial
[`IfcRevolvedAreaSolid`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRevolvedAreaSolid.htm)
as a separate `Reference/SweptSolid`. Supply an exact `IfcRectangleProfileDef`
or [`IfcCircleHollowProfileDef`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCircleHollowProfileDef.htm)
with `ProfileType: "AREA"`, an explicit `IfcAxis1Placement` with 3D Cartesian
origin and 3D nonzero direction in the solid-local XY plane, and a supplied
`Angle` strictly between zero and one complete rotation. The hollow
section has an authored positive outer `Radius` and positive
`WallThickness` smaller than that radius (WR1). The axis must not cross
the section's interior. Boundary tangency does not cross the interior.
For the hollow section this comparison uses the exact emitted decimal
coordinates and radius, including for an oblique axis. The existing
rectangle check uses finite binary floating-point geometry and does not
certify near-boundary topology at machine precision. Optional profile
and solid placements are copied when supplied. No shape is reconstructed.
The authored lengths use IFC project length units and `Angle` uses project
radians. The native attachment adds the explicit RADIAN project unit via
the existing unit writer; it does not convert the angle or unitless ratios
or add a duplicate unit. An unattached raw record does not change project
units. The Body, Axis, placement, ports and systems are not regenerated.
None of these checks determines the design or fit of a duct bend.

## Fields and units

| Record | Accepted input |
| --- | --- |
| `IfcExtrudedAreaSolid` | Exact entity, with `SweptArea`, `ExtrudedDirection`, finite positive `Depth`, and optional `Position`. A straight extrusion writes `Reference/SweptSolid`. |
| `IfcExtrudedAreaSolidTapered` | Exact entity, with the same direction, depth and optional solid position fields. Supply exact `IfcRectangleProfileDef` records for both `SweptArea` and `EndSweptArea`. This form writes `Reference/AdvancedSweptSolid`. |
| `SweptArea` | Exact `IfcRectangleProfileDef`, `IfcRoundedRectangleProfileDef`, `IfcRectangleHollowProfileDef`, symmetric `IfcIShapeProfileDef`, `IfcCircleProfileDef`, `IfcCircleHollowProfileDef`, `IfcLShapeProfileDef`, `IfcUShapeProfileDef`, `IfcTShapeProfileDef`, `IfcCShapeProfileDef`, `IfcAsymmetricIShapeProfileDef`, `IfcEllipseProfileDef`, `IfcTrapeziumProfileDef`, `IfcZShapeProfileDef`, `IfcArbitraryClosedProfileDef`, or `IfcArbitraryProfileDefWithVoids`, with `ProfileType: "AREA"`. A parameterized profile accepts an optional 2D `Position`. Other profile classes are outside this attachment. |
| Rectangular profile | Finite positive `XDim` and `YDim`. |
| Rounded rectangular profile | Finite positive `XDim`, `YDim`, and `RoundingRadius`. See the IFC bounds below. |
| Hollow rectangular profile | Finite positive `XDim`, `YDim`, and `WallThickness`. Optional finite nonnegative `InnerFilletRadius` and `OuterFilletRadius`. See the IFC bounds below. |
| Symmetric I-profile | Equal top and bottom flanges centered on the web. Finite positive `OverallWidth` along profile X and `OverallDepth` along profile Y, plus `WebThickness` and `FlangeThickness`. See the IFC bounds below. |
| Arbitrary closed outline | An authored `OuterCurve` reference to a closed 2D `IfcPolyline` or `IfcIndexedPolyCurve`. See [straight polygon checks](#arbitrary-closed-polygon-checks), [one indexed circular arc](#one-indexed-circular-arc-with-a-straight-return), and the [separate voided profile route](#polygon-profile-with-voids). |
| Circular profile | Finite positive `Radius`. |
| Hollow circular profile | Finite positive `Radius` and `WallThickness`, with `WallThickness < Radius`. |
| L-shaped profile | Finite positive `Depth` along profile Y and `Thickness`. Optional finite positive `Width` along profile X. Optional finite nonnegative `FilletRadius` and `EdgeRadius`. Optional finite signed `LegSlope`. See the IFC bounds below. |
| U-shaped profile | Finite positive `Depth` along profile Y, `FlangeWidth` along profile X, `WebThickness`, and `FlangeThickness`. Optional finite nonnegative `FilletRadius` and `EdgeRadius`. Optional finite signed `FlangeSlope`. See the IFC bounds below. |
| T-shaped profile | Finite positive `Depth` along profile Y, `FlangeWidth` along profile X, `WebThickness`, and `FlangeThickness`. Optional finite nonnegative `FilletRadius`, `FlangeEdgeRadius`, and `WebEdgeRadius`. Optional finite signed `WebSlope` and `FlangeSlope`. See the IFC slot order and bounds below. |
| C-shaped profile | Finite positive `Depth` along profile Y, `Width` along profile X, `WallThickness`, and `Girth`. Optional finite nonnegative `InternalFilletRadius`. See the IFC slot order and bounds below. |
| Asymmetric I-profile | Separate top and bottom flange widths, thicknesses, fillets, edge radii and slopes. `TopFlangeThickness` is optional. See the IFC slot order and bounds below. |
| Z-shaped profile | Required positive `Depth`, `FlangeWidth`, `WebThickness`, and `FlangeThickness`. Optional nonnegative `FilletRadius` and `EdgeRadius`. See the IFC slot order and bound below. |
| `ExtrudedDirection` | `IfcDirection` with three finite ratios and a nonzero **local Z** ratio. Ratios need not have unit magnitude. Both signs and oblique directions are retained. The exporter keeps the supplied ratios. |
| Solid `Position` | Optional `IfcAxis2Placement3D` with a finite XYZ origin. `Axis` and `RefDirection` are either both absent or both present as nonzero finite 3D directions. If present, they must not be parallel or antiparallel. |
| Profile `Position` | Optional `IfcAxis2Placement2D` with a finite XY origin. Its optional `RefDirection` has two finite ratios and nonzero magnitude. |

The solid frame is relative to the occurrence, and the profile frame is
in the solid's local XY plane. An omitted solid position uses the
occurrence's coordinate system. An omitted profile position centers
the profile in that plane with no rotation. Omitted values remain unset
in IFC; the exporter does not write a position to express the IFC default.

Raw coordinates, dimensions, radii, and extrusion depth are already in the
**IFC project length unit**. Millimetre, centimetre, and micrometre scenes
retain those length units. Metre, inch, and foot scenes use metres for
IFC project lengths. Native geometry and occurrence `placement.origin`
still use the **Sculta scene length unit**. Direction ratios are dimensionless.

### Rectangular taper

- Supply both section records and their identifiers. Each section is an exact `IfcRectangleProfileDef` with `ProfileType: "AREA"`, positive `XDim` and `YDim`, and an optional 2D placement. The end dimensions and frame are not copied from the start.
- [IfcExtrudedAreaSolidTapered](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcExtrudedAreaSolidTapered.htm) requires compatible end and start sections. [IfcTaperedSweptAreaProfiles](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcTaperedSweptAreaProfiles.htm) permits this exact same-class pair. Other taper profile combinations remain on the raw record route.
- The [released shape representation rule](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcShapeRepresentationTypes.htm) requires `AdvancedSweptSolid` for this taper attachment; it is excluded from `SweptSolid`. The add-on uses the existing Reference context. It does not replace, recalculate, or add a Body, Axis, placement, or member.
- Rendering behavior varies by receiver. The fixture checks the emitted profile data and the independent world Body separately from the Reference mesh. It does not compute load, strength, or section suitability.

### Fixed-reference arc for rectangular and hollow circular profiles

- To attach a curved reference, supply an exact
  [IfcFixedReferenceSweptAreaSolid](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFixedReferenceSweptAreaSolid.htm).
  Supply one of these exact profiles as `SweptArea`: `IfcRectangleProfileDef`,
  [`IfcRectangleHollowProfileDef`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRectangleHollowProfileDef.htm), or
  [`IfcCircleHollowProfileDef`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCircleHollowProfileDef.htm).
  Use `ProfileType: "AREA"`, positive dimensions and an optional 2D placement.
  The solid's 3D placement is also optional.
- A hollow circular section preserves the supplied `Radius` and `WallThickness`
  in project length units. The IFC `IfcCircleHollowProfileDef.WR1` rule requires
  `0 < WallThickness < Radius`. Source decimal values and both supplied placements
  are retained. The exporter derives no profile, dimensions, material, or angle unit.
- A hollow rectangular section preserves the supplied `WallThickness` and optional
  `InnerFilletRadius` and `OuterFilletRadius`. The same released wall and fillet
  rules as for straight hollow profiles apply. An explicit zero radius remains
  zero; omitted and null radii remain unset. These fields use the project
  length unit and must retain the authored decimal values. The exporter
  neither derives the wall or fillets nor generates a new profile.
- `Directrix` references one `IfcIndexedPolyCurve` with a 3D point list and
  exactly one typed `IfcArcIndex`. Its three authored indices define an
  arc in a coordinate plane. Supply a nonzero `FixedReference` along the
  perpendicular coordinate axis. Either sign and the authored ratio
  magnitude are retained; the direction is not calculated. The three
  points must be noncoincident and noncollinear at IFC context precision.
- Omit or set to null `StartParam` and `EndParam`. Keep `SelfIntersect`
  omitted, null or false. This native slice is narrower than the released
  [bounded directrix rule](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDirectrixCurveSweptAreaSolid.htm).
  Other valid fixed-reference solids remain on the schema-driven record
  route. This slice does not reinterpret or discard flags, indices,
  coordinates, profile placement or lengths.
- The exporter writes the original solid as `Reference/AdvancedSweptSolid`.
  It keeps the existing Body, Axis, placement, ports, and connections.
  It does not derive the bend from them or compute air flow, duct sizing
  or a new Body. The exact linked numeric fields must keep their authored value.
  Readback of this reference does not certify receiver support for other shapes.

### Surface-curve arc on an authored plane

- Supply an authored [IfcSurfaceCurveSweptAreaSolid](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcSurfaceCurveSweptAreaSolid.htm), its `IfcRectangleHollowProfileDef` or [`IfcCircleHollowProfileDef`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCircleHollowProfileDef.htm) with `ProfileType: "AREA"`, and `ReferenceSurface` pointing to an authored `IfcPlane`.
- A rectangular section keeps its supplied dimensions, wall and optional fillets under the existing hollow-rectangle checks. A circular section keeps its supplied radius and wall thickness. The `IfcCircleHollowProfileDef.WR1` check requires `0 < WallThickness < Radius`. Geometry and plane placement rules are the same for both sections.
- The plane's authored `IfcAxis2Placement3D` supplies a 3D location. Supply `Axis` and `RefDirection` together, or leave both unset. The native route accepts a signed normal along a coordinate axis. Unset axes are interpreted for the plane check without adding them to the output. The signed authored normal and in-plane reference direction remain unchanged.
- Supply one untrimmed indexed circular arc in 3D. Its three active points lie in the authored plane, in their shared object frame before the optional solid placement. Unused rows and tags remain in the point bank. The attachment checks exact source decimals for the selected resources and does not rotate, project or reconstruct them. Other surfaces and directrices can use the existing IFC record route.
- The exporter writes the supplied solid as `Reference/AdvancedSweptSolid`. Body, Axis, placement, ports and connections remain separate. This does not compute flow, sizing or a new Body. The exact coordinate-axis plane check defines this native attachment, not a tolerance rule for all permitted IFC surfaces.

### Arbitrary closed polygon checks

- [IfcArbitraryClosedProfileDef](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcArbitraryClosedProfileDef.htm) requires a closed, non-self-intersecting two-dimensional outer curve.
- The original `IfcPolyline` route uses explicitly authored `IfcCartesianPoint` records in the supplied order. Their references and wire values, including the closing point, remain unchanged.
- The [`IfcIndexedPolyCurve`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcIndexedPolyCurve.htm) route uses an explicitly supplied [`IfcCartesianPointList2D`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCartesianPointList2D.htm). The original points, optional tags and optional `SelfIntersect` value remain unchanged.
- For `IfcPolyline` or implicit `IfcIndexedPolyCurve` (`Segments` omitted or null), repeat the exact first coordinates at the end. Implicit indexed curves follow `CoordList` order.
- For an explicit straight indexed outline, supply a nonempty `Segments` list of [`IfcLineIndex`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcLineIndex.htm) values. Each supplies at least two one-based indices into `CoordList`. The start index of each later segment equals the preceding end index. The final index equals the first index. Equal coordinates stored at different indices do not close this explicit curve.
- Use the solid's local XY plane and IFC project length units. Both windings and all explicitly stored points and indices remain on the wire, including any unused point. The traversed loop cannot repeat consecutive vertices, overlap, cross itself or have zero area.
- 3D points stay outside these typed outline forms. Indexed inner voids have the separately scoped rules below. The exporter does not close an outline, infer boundaries, or change the Body, Axis, placement, or occurrence selection.

### One indexed circular arc with a straight return

- On the same exact `IfcArbitraryClosedProfileDef`, author one [IfcArcIndex](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcArcIndex.htm) with its start, on-arc, and end indices in the 2D point list. The points must be distinct and noncollinear at IFC context precision. Use the existing authored `IfcLineIndex` segments for the return. The segment sequence must be consecutive and the final authored index must equal its first index.
- Supply either the direct closing chord or a simple connected straight return on the opposite side of the chord from the authored on-arc point. The chord separates the boundaries; it is not inserted into the exported curve. Omit `SelfIntersect`, set it to null, or set it to false. The authoring route does not sample the arc or replace it with line segments.
- The independent syntax records, point and tag order, exact closing index, sweep position, direction and depth remain authored. This attachment is separate `Reference/SweptSolid`, not a new Body, opening or cut. Multiple arcs and other curved returns stay outside this typed slice. Voids with an explicitly authored untrimmed circle have the separate rule below. The raw IFC record path remains unchanged.

### Polygon profile with voids

- An exact [IfcArbitraryProfileDefWithVoids](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcArbitraryProfileDefWithVoids.htm)
  accepts the same simple, explicitly closed 2D `IfcPolyline` for its
  `OuterCurve` and at least one explicitly authored `InnerCurves` member.
- Inner curves may mix the existing 2D `IfcPolyline` with
  [`IfcIndexedPolyCurve`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcIndexedPolyCurve.htm)
  over an exact `IfcCartesianPointList2D`. For an indexed hole, omit `Segments`
  or set it to null so the supplied points trace consecutive straight edges.
  The first and last coordinates must match exactly, and consecutive points
  cannot coincide at IFC context precision. `SelfIntersect` may be left unset
  or explicitly false. Supplied point order and tags are retained.
- An inner curve may also be an exact untrimmed
  [`IfcCircle`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCircle.htm)
  with its authored positive radius and `IfcAxis2Placement2D` on the same
  profile plane. The exact center and any supplied 2D reference direction are
  retained. They use the existing profile local XY frame and IFC project length
  units. The output stays analytic; no point list is generated.
- Every inner curve lies strictly inside the outer curve. Distinct curve
  boundaries cannot cross or touch at the IFC context precision of `1e-8 m`,
  expressed in IFC project length units. Inner curves cannot enclose each other.
  A circular hole is checked using its authored center and radius, including
  against polygon or circular siblings. The exporter never samples it.
- The exporter retains each loop's coordinates, point references, closure, and
  winding. The IFC `InnerCurves` set retains the supplied serialization order;
  that order has no meaning in IFC. The exporter does not cut the Body or add
  opening objects or relationships. A model opening must already be authored
  separately if the model requires one.
- Explicit indexed segments, other curved or inferred holes, and an indexed
  outer curve are outside this typed voided attachment. Raw IFC graph serialization
  is unchanged.

### Rounded rectangle checks

- `IfcRoundedRectangleProfileDef` inherits `XDim` and `YDim` from
  `IfcRectangleProfileDef`. `RoundingRadius` applies to all four corners.
  All three fields are required `IfcPositiveLengthMeasure` values in
  the IFC project length unit.

- `IfcRoundedRectangleProfileDef.ValidRadius` requires
  `2 × RoundingRadius ≤ XDim` and `2 × RoundingRadius ≤ YDim`.
  The exporter compares the exact authored decimals. Equality with
  either or both bounds is valid. Zero radius is invalid.

- The exporter keeps the supplied profile, name, optional 2D placement,
  dimensions, and radius. It does not choose a radius or convert
  the profile to a plain rectangle. The raw record path is unchanged.

### Hollow rectangle checks

- `IfcRectangleHollowProfileDef` inherits the full outer dimensions
  `XDim` and `YDim` from `IfcRectangleProfileDef`. Those dimensions and
  `WallThickness` are required `IfcPositiveLengthMeasure` values. The
  two optional radii use `IfcNonNegativeLengthMeasure`. All five lengths
  use the IFC project length unit.

- Omit a radius or use `null` to leave its Part 21 field unset (`$`).
  Explicit zero stays numeric zero. Supply either radius, both, or neither.
  The exporter does not copy one radius to the other, calculate a radius
  from the wall thickness, or add a default.

- The exporter compares the exact authored decimals. Let `t` be
  `WallThickness`, `ri` be `InnerFilletRadius`, and `ro` be
  `OuterFilletRadius`. Each test applies to **both** `XDim` and `YDim`:

| IFC rule | Test for each dimension `L` |
| --- | --- |
| `ValidWallThickness` | `2 × t < L`. Equality fails. |
| `ValidInnerRadius` | If `ri` is supplied, `2 × t + 2 × ri ≤ L`. Equality is valid. |
| `ValidOuterRadius` | If `ro` is supplied, `2 × ro ≤ L`. Equality is valid. |

- The three rules constrain individual dimensions. They do not compare
  the radii to each other or test whether the boundaries cross. The
  exporter keeps the supplied values and the original Body.

### Symmetric I-profile checks

- `WebThickness < OverallWidth`.
- `2 × FlangeThickness < OverallDepth`.
- `FilletRadius`, when supplied, is finite, nonnegative, and no greater
  than both `(OverallWidth − WebThickness) / 2` and
  `(OverallDepth − 2 × FlangeThickness) / 2`.
- `FlangeEdgeRadius`, when supplied, is finite and nonnegative. It is
  separate from the web-to-flange fillet. The fillet bound does not apply
  to this edge radius.
- `FlangeSlope`, when supplied on the attached I-profile, is a finite
  signed `IfcPlaneAngleMeasure` already in radians. The exporter preserves
  the value. The project has one radian assignment, including when a
  native curve or reinforcement angle also needs it. The exporter does
  not convert from Sculta placement degrees.
  An omitted or null slope remains unset and does not add a unit by
  itself. An unattached raw profile does not trigger this binding.
  An optional radius can also be explicitly zero or left unset.

### Circular profile checks

- `IfcCircleProfileDef.Radius` is a required `IfcPositiveLengthMeasure`.
  The hollow profile inherits this outer radius and requires a separate
  `WallThickness` of the same measure type.
- `IfcCircleHollowProfileDef.WR1` requires `WallThickness < Radius`.
  Equality is invalid. The inner radius of the annulus is `Radius − WallThickness`;
  the exporter does not infer a wall thickness or treat an invalid annulus
  as a solid circle.

### Elliptical profile checks

- `SemiAxis1` is the radius along profile-local X. `SemiAxis2` is the radius
  along profile-local Y. Both are required positive lengths in IFC Project
  units. Supply the axes in the authored order.

- Either radius can be larger. Equal radii retain the `IfcEllipseProfileDef`
  class. The exporter preserves both values and the optional 2D `Position`.
  This profile adds no angle unit.

- Example record fields for radii of 0.33 m along X and 0.11 m along Y in a
  Project whose length unit is metre: `{"ProfileType":"AREA","SemiAxis1":0.33,"SemiAxis2":0.11}`.
  Use the authored profile key as the solid's `SweptArea` reference. This
  attaches the solid to `Reference/SweptSolid` and leaves the occurrence's
  existing `Body` unchanged.

### Trapezium profile checks

- `BottomXDim` and `TopXDim` are the widths along profile-local X. `YDim` is
  the distance between those edges along profile-local Y. Supply three
  positive lengths in IFC Project units.

- `TopXOffset` is the signed displacement from the bottom-left corner to
  the top-left corner along profile-local X. Supply a finite length with
  either sign or zero. The exporter keeps the supplied value
  and does not limit an overhang or add an angle unit.

- The profile origin is the centre of its bounding box. Optional `Position`
  sets its 2D frame. Equal widths at zero offset keep the trapezium class.

- Example record fields in a metre Project: `{"ProfileType":"AREA","BottomXDim":0.42,"TopXDim":0.26,"YDim":0.28,"TopXOffset":-0.34}`.
  Reference the profile key from the solid's `SweptArea`. The solid attaches
  to `Reference/SweptSolid`; the occurrence's `Body` stays unchanged.

- IFC4X3_ADD2 includes this class and marks it deprecated. The exporter
  preserves it when authored, without replacing it with another profile class.

### L-profile checks

- `IfcLShapeProfileDef.ValidThickness` requires `Thickness < Depth` and,
  when supplied, `Thickness < Width`. Equality fails. The exporter
  compares the exact authored decimals. IFC4 removed the `Width ≤ Depth`
  rule. The exporter preserves both axes and lengths.

- Provide `Width` when known. Omission or `null` leaves its Part 21 field
  unset (`$`). The exporter does not copy `Depth` to `Width`.

- `FilletRadius` and `EdgeRadius` are independent. Omission or `null`
  leaves each field unset. Explicit zero stays zero. All profile lengths
  use the IFC project length unit. The profile origin is the bounding box
  center. Optional `Position` uses the 2D frame described above.

- `LegSlope` is the slope of each leg's inner face. Supply it in radians,
  with either sign or zero. An explicit slope on the attached profile uses
  the one canonical Project RADIAN assignment. An unset slope or slope on
  an unattached raw profile does not trigger an assignment.

### U-profile checks

- `IfcUShapeProfileDef.ValidFlangeThickness` requires
  `2 × FlangeThickness < Depth`.

- `IfcUShapeProfileDef.ValidWebThickness` requires
  `WebThickness < FlangeWidth`.

- Equality fails in both rules. The exporter compares the exact authored
  decimals. There is no additional relation between width and depth and
  no additional bound on a supplied radius or slope.

- The origin is the bounding box center. The web is on local `−X` and runs
  along Y. The flanges extend toward local `+X`, where the section opens.
  Optional `Position` uses the 2D frame described above.

- `FilletRadius` at the inside web/flange corners and `EdgeRadius` at the
  inner flange tips are independent. Omission or `null` leaves either
  field unset. Explicit zero stays zero. All lengths use the IFC project
  length unit.

- Supply `FlangeSlope` in radians, with either sign or zero. An explicit
  slope on the attached U-profile uses the same Project RADIAN assignment
  as other native angles. An absent/null slope or an unattached raw
  U-profile does not trigger that assignment.

### Z-profile fields and checks

The [IFC4X3_ADD2 Z-profile definition and figure](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcZShapeProfileDef.htm)
give the Part 21 field order:

| Slot | IFC field | Value |
| ---: | --- | --- |
| 1 | `ProfileType` | `AREA` for this attachment. |
| 2 | `ProfileName` | Optional label. |
| 3 | `Position` | Optional 2D placement in the solid's local XY plane. |
| 4 | `Depth` | Required positive web depth. |
| 5 | `FlangeWidth` | Required positive width of a flange, as dimensioned in the released figure. |
| 6 | `WebThickness` | Required positive web thickness. |
| 7 | `FlangeThickness` | Required positive flange thickness. |
| 8 | `FilletRadius` | Optional nonnegative radius at the web/flange joins. |
| 9 | `EdgeRadius` | Optional nonnegative radius at the flange tips. |

- `IfcZShapeProfileDef.ValidFlangeThickness` is the sole local EXPRESS
  rule: `2 * FlangeThickness < Depth`. Equality fails. The exporter
  compares the exact authored decimals and reports a value it cannot write
  unchanged. No web-to-width relation or additional radius bound is imposed.
- Both optional radii are independent. Omission or `null` writes an unset
  slot; explicit zero stays zero. All six fields are in IFC Project length
  units. No angle field or angle unit is added for this profile.
- The origin is the bounding box center in the released definition. The
  profile's optional 2D `Position` supplies its local frame. The
  existing raw graph, profile aliases, solid placement, and occurrence Body
  are not rewritten. A raw profile without a native attachment stays on
  the existing raw path.
- The selected profile is written as `IfcZShapeProfileDef`, not approximated.
  IFC wire and EXPRESS checks do not assert that a reader can mesh it or
  interprets its dimensions as shown in the released figure.

### T-profile fields and checks

The `IfcTShapeProfileDef` Part 21 slots are in this order:

| Slot | IFC field | Value |
| ---: | --- | --- |
| 1 | `ProfileType` | `AREA` for this attachment. |
| 2 | `ProfileName` | Optional label. |
| 3 | `Position` | Optional `IfcAxis2Placement2D` in the solid's local XY plane. |
| 4 | `Depth` | Required positive full Y span. |
| 5 | `FlangeWidth` | Required positive full X span. |
| 6 | `WebThickness` | Required positive web thickness. |
| 7 | `FlangeThickness` | Required positive flange thickness. |
| 8 | `FilletRadius` | Optional nonnegative radius at the web/flange joins. |
| 9 | `FlangeEdgeRadius` | Optional nonnegative radius at the flange tips. |
| 10 | `WebEdgeRadius` | Optional nonnegative radius at the free web end. |
| 11 | `WebSlope` | Optional signed angle in radians. |
| 12 | `FlangeSlope` | Optional signed angle in radians. |

- `IfcTShapeProfileDef.ValidFlangeThickness` requires
  `FlangeThickness < Depth`. The bound uses the **full** depth.

- `IfcTShapeProfileDef.ValidWebThickness` requires
  `WebThickness < FlangeWidth`.

- Both bounds are strict and use the exact authored decimals. All seven
  length fields use the IFC project length unit. The exporter adds no
  width/depth ordering, radius cap, or slope limit.

- The origin is the bounding box center. The flange is on local `+Y`
  and runs along X. The web is centered on X and extends toward local
  `−Y`. Optional `Position` supplies the 2D frame.

- The three radii and two slopes are independent. Omission or `null`
  leaves a slot unset. Explicit zero stays zero. Either attached,
  non-null slope uses the one Project RADIAN assignment. An unattached
  raw T-profile stays on the existing raw record path and does not
  trigger that assignment.

- The [released attribute table and figure](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcTShapeProfileDef.htm)
  give different descriptions for the slope names: the table describes
  `WebSlope` as a flange slope and `FlangeSlope` as a web slope, while
  Figure A places `WebSlope` at the web. Use the exact formal slot names
  above. The exporter preserves each value and sign in its own slot,
  without swapping or deriving either angle.

### C-profile fields and checks

The `IfcCShapeProfileDef` Part 21 slots are in this order:

| Slot | IFC field | Value |
| ---: | --- | --- |
| 1 | `ProfileType` | `AREA` for this attachment. |
| 2 | `ProfileName` | Optional label. |
| 3 | `Position` | Optional `IfcAxis2Placement2D` in the solid's local XY plane. |
| 4 | `Depth` | Required positive full Y span. |
| 5 | `Width` | Required positive full X span. |
| 6 | `WallThickness` | Required positive uniform wall thickness. |
| 7 | `Girth` | Required positive lip dimension, measured in Y from the outer flange face toward the center. |
| 8 | `InternalFilletRadius` | Optional nonnegative inside bend radius. |

| IFC rule | Exact comparison |
| --- | --- |
| `ValidGirth` | `2 × Girth < Depth`. Equality fails. |
| `ValidWallThickness` | `2 × WallThickness < Width` and `2 × WallThickness < Depth`. Equality fails on either side. |
| `ValidInternalFilletRadius` | When supplied, `2 × WallThickness + 2 × InternalFilletRadius ≤ Width` and `≤ Depth`. Equality is valid on either or both sides. |

- These checks use the exact authored decimals. The exporter adds no
  width/depth order or requirement that `Girth` exceed `WallThickness`.

- The origin is the bounding box center. The web is on local `−X` and
  the opening faces local `+X`. The two lips point toward the center
  along Y. Optional `Position` supplies the 2D frame.

- Use the IFC project length unit for all five lengths. Omit
  `InternalFilletRadius` or use `null` to leave it unset. Explicit
  zero stays zero. There is no authored external-radius or slope slot.
  The attachment adds no angle or new project unit.

### Asymmetric I-profile fields and checks

`IfcAsymmetricIShapeProfileDef` and symmetric `IfcIShapeProfileDef`
are separate subclasses of `IfcParameterizedProfileDef` in IFC4. The
asymmetric profile keeps its own class and its 15 Part 21 slots:

| Slot | IFC field | Value |
| ---: | --- | --- |
| 1 | `ProfileType` | `AREA` for this attachment. |
| 2 | `ProfileName` | Optional label. |
| 3 | `Position` | Optional `IfcAxis2Placement2D` in the solid's local XY plane. |
| 4 | `BottomFlangeWidth` | Required positive full X span of the bottom flange. |
| 5 | `OverallDepth` | Required positive full Y span. |
| 6 | `WebThickness` | Required positive web thickness. |
| 7 | `BottomFlangeThickness` | Required positive thickness. |
| 8 | `BottomFlangeFilletRadius` | Optional nonnegative radius at the bottom flange/web joins. |
| 9 | `TopFlangeWidth` | Required positive full X span of the top flange. |
| 10 | `TopFlangeThickness` | Optional positive thickness. Supply it when known. |
| 11 | `TopFlangeFilletRadius` | Optional nonnegative radius at the top flange/web joins. |
| 12 | `BottomFlangeEdgeRadius` | Optional nonnegative radius at the tips on the upper face of the bottom flange. |
| 13 | `BottomFlangeSlope` | Optional signed angle in radians on the upper faces of the bottom flange. |
| 14 | `TopFlangeEdgeRadius` | Optional nonnegative radius at the tips on the lower face of the top flange. |
| 15 | `TopFlangeSlope` | Optional signed angle in radians on the lower faces of the top flange. |

| IFC rule | Exact comparison |
| --- | --- |
| `ValidBottomFilletRadius` | When supplied, `WebThickness + 2 × BottomFlangeFilletRadius ≤ BottomFlangeWidth`. |
| `ValidFlangeThickness` | When top thickness is supplied, `BottomFlangeThickness + TopFlangeThickness < OverallDepth`. When top thickness is unset, skip this rule. |
| `ValidTopFilletRadius` | When supplied, `WebThickness + 2 × TopFlangeFilletRadius ≤ TopFlangeWidth`. |
| `ValidWebThickness` | `WebThickness < BottomFlangeWidth` and independently `WebThickness < TopFlangeWidth`. |

- These checks use the exact authored decimals. Fillet equality is
  valid. Web or supplied flange-sum equality is invalid. The exporter
  adds no vertical fillet bound, separate edge-radius bound, or width
  order between the flanges.

- Use the IFC project length unit for all lengths. The origin is the
  bounding box center, with the top flange at local `+Y`, the bottom
  flange at local `−Y`, and the web centered on X. The exporter keeps
  all supplied dimensions and does not move the origin to the centroid.

- Omission or `null` leaves each optional slot unset. The four radii
  and both slopes can independently be zero. A supplied top thickness
  must be positive. The exporter does not infer a top thickness or copy
  any value between the top and bottom fields.

- `BottomFlangeSlope` and `TopFlangeSlope` preserve each signed value in
  its own slot. Either attached, non-null slope uses the existing
  Project RADIAN assignment. If both are supplied, they use the same
  unit. An unattached raw profile or two unset slopes do not trigger it.

For profiles linked through `reference_swept_solid`, the CLI checks
the source decimal values of the I-profile dimensions, radii, and slope,
the circular profiles' `Radius` and hollow `WallThickness`, the rounded
rectangle's `XDim`, `YDim`, and `RoundingRadius`, all supplied hollow
rectangle lengths, all supplied L-, U-, and T-profile dimensions,
radii, and slopes, all supplied C-profile lengths, and all supplied
asymmetric I-profile dimensions, radii, and slopes. Export fails
if a numeric value cannot be written
without changing its decimal
value, including input underflow to zero or rounding to a different value.
Equivalent spellings such as `0.100` and `1e-1` are accepted as the same
value. The error identifies the exact input path, for example
`ifc_records[2].fields.WallThickness`. This check does not extend to
unattached raw records or the plain `IfcRectangleProfileDef` path.

The JSON Schema checks the structure of the occurrence key. The exporter
checks the target entity, required dimensions, IFC profile bounds,
and references and frames. These are scoped IFC validity checks, not a
claim that every valid profile is suitable for engineering use or that
every viewer constructs its geometry.

## Runnable rounded rectangle example

Save as `rounded-reference.sculta`. Run the following command with a new
output path:

```sh
sculta-ifc export --script rounded-reference.sculta --out rounded-reference.ifc
```

```text
units("mm")
panel = box(600, 400, 40, z0=0)
spacer = box(80, 60, 30, z0=0) | move(850, 0, 0)
# sculta-ifc:begin v1
# {
#   "objects": [{
#     "select":{"kind":"part","name":"panel"},
#     "id":"0000000000000000001801",
#     "reference_swept_solid":{"ref":"panel-sweep"}
#   }],
#   "ifc_records": [
#     {"key":"panel-sweep","entity":"IfcExtrudedAreaSolid","fields":{
#       "SweptArea":{"ref":"rounded-section"},
#       "ExtrudedDirection":{"ref":"sweep-direction"},"Depth":1200}},
#     {"key":"rounded-section","entity":"IfcRoundedRectangleProfileDef","fields":{
#       "ProfileType":"AREA","XDim":420,"YDim":280,"RoundingRadius":50}},
#     {"key":"sweep-direction","entity":"IfcDirection","fields":{
#       "DirectionRatios":[0,0,1]}}
#   ]
# }
# sculta-ifc:end
```

The profile is `420 mm × 280 mm` with a `50 mm` corner radius. The
Reference extrusion depth is `1200 mm` along local `+Z`. The IFC project
unit is millimetre. Both parts keep their Bodies. Only `panel` receives
the Reference extrusion; it does not require a material, a named IFC
element class, or a spatial hierarchy. The example supplies neither a
profile position nor a solid position; both slots stay unset.

## Runnable hollow rectangle example

Save as `hollow-reference.sculta`. Run the following command with a new
output path:

```sh
sculta-ifc export --script hollow-reference.sculta --out hollow-reference.ifc
```

```text
units("mm")
frame = box(600, 400, 40, z0=0)
cover = box(80, 60, 30, z0=0) | move(850, 0, 0)
# sculta-ifc:begin v1
# {
#   "objects": [{
#     "select":{"kind":"part","name":"frame"},
#     "id":"0000000000000000001901",
#     "reference_swept_solid":{"ref":"frame-sweep"}
#   }],
#   "ifc_records": [
#     {"key":"frame-sweep","entity":"IfcExtrudedAreaSolid","fields":{
#       "SweptArea":{"ref":"hollow-section"},
#       "ExtrudedDirection":{"ref":"sweep-direction"},"Depth":1200}},
#     {"key":"hollow-section","entity":"IfcRectangleHollowProfileDef","fields":{
#       "ProfileType":"AREA","XDim":420,"YDim":280,"WallThickness":40,
#       "InnerFilletRadius":15,"OuterFilletRadius":60}},
#     {"key":"sweep-direction","entity":"IfcDirection","fields":{
#       "DirectionRatios":[0,0,1]}}
#   ]
# }
# sculta-ifc:end
```

The dimensions are in millimetres. The outer section is `420 mm × 280 mm`,
the wall is `40 mm`, and the independently supplied inner and outer radii
are `15 mm` and `60 mm`. The two section boundaries do not cross.

Both parts keep their Bodies. Only `frame` receives the `1,200 mm` Reference
extrusion along local `+Z`. The hole belongs to that Reference and does not
cut the Body. The input supplies no material or optional placement. The
comma in `1,200 mm` is the thousands separator; the JSON literal is `1200`.

## Runnable L-profile example

Save as `l-reference.sculta`. Run the following command with a new output
path:

```sh
sculta-ifc export --script l-reference.sculta --out l-reference.ifc
```

```text
units("mm")
angle = extrude2d([(-210,-180), (210,-180), (210,-140), (-170,-140), (-170,180), (-210,180)], 0, 60)
spacer = box(80, 60, 30, z0=0) | move(620, 0, 0)
# sculta-ifc:begin v1
# {
#   "objects": [{
#     "select":{"kind":"part","name":"angle"},
#     "id":"0000000000000000002701",
#     "reference_swept_solid":{"ref":"angle-sweep"}
#   }],
#   "ifc_records": [
#     {"key":"angle-sweep","entity":"IfcExtrudedAreaSolid","fields":{
#       "SweptArea":{"ref":"angle-section"},
#       "ExtrudedDirection":{"ref":"down"},"Depth":1500}},
#     {"key":"angle-section","entity":"IfcLShapeProfileDef","fields":{
#       "ProfileType":"AREA","Depth":360,"Width":420,"Thickness":40}},
#     {"key":"down","entity":"IfcDirection","fields":{"DirectionRatios":[0,0,-1]}}
#   ]
# }
# sculta-ifc:end
```

- The authored section spans `420 mm` on X and `360 mm` on Y, with
  `40 mm` thickness.

- The Reference extrudes `1,500 mm` along local `−Z`. The comma is the
  thousands separator; the JSON literal is `1500`. The Sculta Body
  extrudes `60 mm` along local `+Z` and stays unchanged. The spacer also
  keeps its Body.

- The input supplies neither placement, radius, slope, material, nor
  spatial hierarchy. The exporter leaves those inputs unset. The IFC
  profile comes from `angle-section`, not from the Sculta polygon.

## Runnable U-profile example

Save as `u-reference.sculta`. Run the following command with a new output
path:

```sh
sculta-ifc export --script u-reference.sculta --out u-reference.ifc
```

```text
units("mm")
channel = extrude2d([(-200,-160), (200,-160), (200,-110), (-160,-110), (-160,110), (200,110), (200,160), (-200,160)], 0, 60)
spacer = box(80, 60, 30, z0=0) | move(620, 0, 0)
# sculta-ifc:begin v1
# {
#   "objects": [{
#     "select":{"kind":"part","name":"channel"},
#     "id":"0000000000000000002801",
#     "reference_swept_solid":{"ref":"channel-sweep"}
#   }],
#   "ifc_records": [
#     {"key":"channel-sweep","entity":"IfcExtrudedAreaSolid","fields":{
#       "SweptArea":{"ref":"channel-section"},
#       "ExtrudedDirection":{"ref":"down"},"Depth":1200}},
#     {"key":"channel-section","entity":"IfcUShapeProfileDef","fields":{
#       "ProfileType":"AREA","Depth":320,"FlangeWidth":400,
#       "WebThickness":40,"FlangeThickness":50}},
#     {"key":"down","entity":"IfcDirection","fields":{"DirectionRatios":[0,0,-1]}}
#   ]
# }
# sculta-ifc:end
```

- The section spans `400 mm` on X and `320 mm` on Y. Web thickness is
  `40 mm`; flange thickness is `50 mm`. The open side is local `+X`.

- The Reference extrudes `1,200 mm` along local `−Z`. The comma is the
  thousands separator; the JSON literal is `1200`. The Sculta Body
  extrudes `60 mm` along local `+Z` and stays unchanged. The spacer also
  keeps its Body.

- The input supplies no optional IFC position, radius, slope, material,
  or spatial hierarchy. No such input is required. The IFC section
  comes from `channel-section`, not from the Sculta polygon.

## Runnable T-profile example

Save as `t-reference.sculta`. Run the following command with a new output
path:

```sh
sculta-ifc export --script t-reference.sculta --out t-reference.ifc
```

```text
units("mm")
tee = extrude2d([(-30,-150), (30,-150), (30,-30), (180,-30), (180,150), (-180,150), (-180,-30), (-30,-30)], 0, 60)
spacer = box(80, 60, 30, z0=0) | move(620, 0, 0)
# sculta-ifc:begin v1
# {
#   "objects": [{
#     "select":{"kind":"part","name":"tee"},
#     "id":"0000000000000000002901",
#     "reference_swept_solid":{"ref":"tee-sweep"}
#   }],
#   "ifc_records": [
#     {"key":"tee-sweep","entity":"IfcExtrudedAreaSolid","fields":{
#       "SweptArea":{"ref":"tee-section"},
#       "ExtrudedDirection":{"ref":"down"},"Depth":1100}},
#     {"key":"tee-section","entity":"IfcTShapeProfileDef","fields":{
#       "ProfileType":"AREA","Depth":300,"FlangeWidth":360,
#       "WebThickness":60,"FlangeThickness":180}},
#     {"key":"down","entity":"IfcDirection","fields":{"DirectionRatios":[0,0,-1]}}
#   ]
# }
# sculta-ifc:end
```

- The section spans `360 mm` on X and `300 mm` on Y. Web thickness is
  `60 mm` and flange thickness is `180 mm`. The flange thickness is
  greater than half the depth and less than the full depth.

- The Reference extrudes `1,100 mm` along local `−Z`. The comma is the
  thousands separator; the JSON literal is `1100`. The Sculta Body
  extrudes `60 mm` along local `+Z` and stays unchanged. The spacer also
  keeps its Body.

- The input requires no material, optional IFC position, radius, slope,
  or spatial hierarchy. The IFC section comes from `tee-section`.

## Runnable C-profile example

Save as `c-reference.sculta`. Run the following command with a new output
path:

```sh
sculta-ifc export --script c-reference.sculta --out c-reference.ifc
```

```text
units("mm")
lipped = extrude2d([(-140,-180), (140,-180), (140,-108), (115,-108), (115,-155), (-115,-155), (-115,155), (115,155), (115,108), (140,108), (140,180), (-140,180)], 0, 60)
spacer = box(80, 60, 30, z0=0) | move(620, 0, 0)
# sculta-ifc:begin v1
# {
#   "objects": [{
#     "select":{"kind":"part","name":"lipped"},
#     "id":"0000000000000000003001",
#     "reference_swept_solid":{"ref":"lipped-sweep"}
#   }],
#   "ifc_records": [
#     {"key":"lipped-sweep","entity":"IfcExtrudedAreaSolid","fields":{
#       "SweptArea":{"ref":"lipped-section"},
#       "ExtrudedDirection":{"ref":"down"},"Depth":1300}},
#     {"key":"lipped-section","entity":"IfcCShapeProfileDef","fields":{
#       "ProfileType":"AREA","Depth":360,"Width":280,
#       "WallThickness":25,"Girth":72}},
#     {"key":"down","entity":"IfcDirection","fields":{"DirectionRatios":[0,0,-1]}}
#   ]
# }
# sculta-ifc:end
```

- The section spans `280 mm` on X and `360 mm` on Y. Wall thickness is
  `25 mm`; each lip measures `72 mm` in Y from the outer flange face.
  The radius is omitted to leave the slot unset.

- The Reference extrudes `1,300 mm` along local `−Z`. The comma is the
  thousands separator; the JSON literal is `1300`. The original
  `60 mm` Sculta Body, spacer Body, and both placements stay unchanged.

- The input requires no material, optional IFC position, or spatial
  hierarchy. The IFC section comes from `lipped-section`.

## Runnable asymmetric I-profile example

Save as `asymmetric-i-reference.sculta`. Run the following command
with a new output path:

```sh
sculta-ifc export --script asymmetric-i-reference.sculta --out asymmetric-i-reference.ifc
```

```text
units("mm")
section_i = extrude2d([(-130,-180), (130,-180), (130,-130), (15,-130), (15,145), (80,145), (80,180), (-80,180), (-80,145), (-15,145), (-15,-130), (-130,-130)], 0, 60)
spacer = box(80, 60, 30, z0=0) | move(620, 0, 0)
# sculta-ifc:begin v1
# {
#   "objects": [{
#     "select":{"kind":"part","name":"section_i"},
#     "id":"0000000000000000003101",
#     "reference_swept_solid":{"ref":"i-sweep"}
#   }],
#   "ifc_records": [
#     {"key":"i-sweep","entity":"IfcExtrudedAreaSolid","fields":{
#       "SweptArea":{"ref":"asymmetric-i"},
#       "ExtrudedDirection":{"ref":"down"},"Depth":1500}},
#     {"key":"asymmetric-i","entity":"IfcAsymmetricIShapeProfileDef","fields":{
#       "ProfileType":"AREA","BottomFlangeWidth":260,"OverallDepth":360,
#       "WebThickness":30,"BottomFlangeThickness":50,
#       "TopFlangeWidth":160,"TopFlangeThickness":35}},
#     {"key":"down","entity":"IfcDirection","fields":{"DirectionRatios":[0,0,-1]}}
#   ]
# }
# sculta-ifc:end
```

- The bottom flange is `260 mm` wide and `50 mm` thick. The top flange
  is `160 mm` wide and `35 mm` thick. Overall depth is `360 mm`;
  web thickness is `30 mm`.

- The Reference extrudes `1,500 mm` along local `−Z`. The comma is the
  thousands separator; the JSON literal is `1500`. The original
  `60 mm` Sculta Body, spacer Body, and both placements stay unchanged.

- The IFC section comes from `asymmetric-i`. The example does not
  supply radii, slopes, optional IFC positions, material, or spatial
  hierarchy. Those inputs are not required.

## IFC output and independent geometry

- The occurrence retains one `IfcProductDefinitionShape`. The new
  `IfcShapeRepresentation` holds the exact authored solid with identifier
  `Reference` and type `SweptSolid` in the shared
  `Reference` / `Model` / `MODEL_VIEW` context.
- An existing `Reference/Curve3D` stays separate, even on the same
  occurrence. Existing Body, Axis, Box and FootPrint representations
  and the occurrence placement stay unchanged. The Reference is not
  used for voiding and need not be displayed by a viewer. The exporter
  neither derives it from the Body nor requires it to match the Body.
- A [material profile](material-profiles.md) may refer to the exact same
  profile key as the extrusion. The material profile and `SweptArea` then
  link to one IFC profile entity. Equal names or dimensions do not make
  two separate profile records identical. No material assignment or
  physical material is required. Material usage `CardinalPoint` does
  not transform the supplied solid.
- Geometry qualification is separate from checking the IFC fields. For a
  sharp symmetric I-profile, the section area is
  `2 × OverallWidth × FlangeThickness + WebThickness × (OverallDepth − 2 × FlangeThickness)`.
  For a profile with four circular root fillets of radius `r`, no flange
  edge rounding and no slope, the four fillets add `(4 − π) × r²`.
  Swept volume is the section area times `Depth` times the absolute
  local Z component of the normalized extrusion direction. An independent
  reader can compare those values, transformed vertices/extents, and
  curve approximation tolerance. Reading back `FlangeEdgeRadius` or
  `FlangeSlope` proves preservation of the IFC fields, not independent
  geometry qualification for those combinations.
- A circular section has area `π × Radius²`. A hollow circular section has
  area `π × (Radius² − (Radius − WallThickness)²)`, with concentric outer
  and inner boundaries. The same swept-volume relation applies. Equal
  outer extents alone do not prove a hollow profile: check both section
  boundaries, cross-section area and volume in independent readback, with
  curve or tessellation tolerance recorded separately from IFC validity.
- For a rounded rectangular section, the area is
  `XDim × YDim − (4 − π) × RoundingRadius²`. Apply the same swept-volume
  relation. Check the corner radii, area and volume separately from the
  outer extents. A plain rectangle can have the same extents.
- At exact rounded rectangle radius equality, Part 21 can retain the
  valid authored numbers. IfcOpenShell 0.9.0.post1 with OpenCascade did
  not construct the Reference geometry in the half-short-side and square
  equality cases. Those cases verify the wire and the IFC bound, not
  geometry generation. The exporter keeps the radius unchanged.
- For a hollow rectangle with nested boundaries and supplied radii, apply
  the rounded rectangle area formula to the outer dimensions and outer
  radius. Subtract the area from the inner dimensions `XDim − 2 × t` and
  `YDim − 2 × t` and the inner radius. Multiply by the perpendicular cap
  separation. Check both cap boundaries and their nesting before using
  this area difference as a volume check.
- In hollow rectangle calibration, IfcOpenShell 0.9.0.post1 with OpenCascade
  did not construct the selected shape for tested inner-radius and
  outer-radius equality cases. A separate crossing-boundary case passed
  the IFC numeric rules and returned triangles, but its cap boundaries
  did not form two valid loops. The equality results identify a reader
  limit. The crossing result shows that numeric validation does not
  establish a nested hole. The exporter keeps the supplied profile in
  both cases without filling the hole.
- For a sharp, unsloped L with supplied width `W`, depth `D`, and thickness
  `t`, section area is `t × (W + D − t)`. Use the same swept-volume relation.
  Check six cap corners and both local extents. A volume match alone does
  not verify orientation or dimensions.
- In L-profile calibration, IfcOpenShell 0.9.0.post1 with OpenCascade read
  unset Width as equal legs. The stored Width was still unset. A separate
  large-radius case passed the IFC field checks but the reader returned
  extents beyond the supplied width and depth. Treat this as a reader
  geometry limit. The exporter keeps the supplied radii and dimensions.
- For a sharp, unsloped U, let `W = FlangeWidth`, `D = Depth`,
  `tw = WebThickness` and `tf = FlangeThickness`. Section area is
  `tw × D + 2 × tf × (W − tw)`. Apply the same swept-volume relation.
  Check all eight cap corners and the open side before comparing volume.
- In U-profile calibration, IfcOpenShell 0.9.0.post1 with OpenCascade
  returned a mesh for a large-radius case that satisfied the formal IFC
  rules, but the mesh was not a closed oriented shell. This is a separate
  reader geometry limit. The exporter keeps the authored radii.
- For a sharp, unsloped T let `W = FlangeWidth`, `D = Depth`,
  `tw = WebThickness` and `tf = FlangeThickness`. Section area is
  `W × tf + tw × (D − tf)`. Apply the same swept-volume relation.
  Check all eight cap corners and the flange at local `+Y`.
- In T-profile calibration, IfcOpenShell 0.9.0.post1 with OpenCascade
  changed the web when `WebSlope` changed and the flange when
  `FlangeSlope` changed. For the tested flange, a supplied `0.025 rad`
  gave a measured rise/run of about `0.02143`, different from
  `tan(0.025) ≈ 0.02501`. A separate large-radius case passed the formal
  IFC checks. The reader returned a cap spanning `0.47 m × 0.42 m`
  instead of the authored `0.24 m × 0.36 m`, so its geometry failed
  qualification. These results describe that reader, not exporter
  rules. The exporter keeps the supplied angles and radii.
- For a sharp C-profile with `Girth > WallThickness`, let `W = Width`,
  `D = Depth`, `t = WallThickness` and `g = Girth`. The section area is
  `t × D + 2 × t × (W − t) + 2 × t × (g − t)`. Use the same
  swept-volume relation. This formula applies to that sharp geometry;
  it does not add an IFC constraint on `Girth`. Check the 12 cap corners
  and the tip positions on both lips.
- IfcOpenShell 0.9.0.post1 with OpenCascade read an unset radius as sharp
  in the C-profile calibration. With explicit zero, the same reader
  made rounded outside bends using the wall thickness as their radius.
  The exporter keeps these two IFC inputs distinct and does not add an
  outside radius.
- In the same calibration, separate exact width-bound and depth-bound
  equality cases for `InternalFilletRadius` passed formal IFC checks
  but returned no usable reader mesh. Both are valid IFC inputs.
  The exporter keeps the supplied values without adjusting the radius
  to fit a reader.
- For a sharp asymmetric I with both thicknesses supplied, let
  `Bw` and `Bt` be the bottom flange width and thickness, and
  `Tw` and `Tt` the top flange width and thickness.
  Section area is `Bw × Bt + Tw × Tt + WebThickness × (OverallDepth − Bt − Tt)`.
  Apply the same swept-volume relation. Check all 12 corners on each cap
  and verify the top and bottom widths separately.
- IfcOpenShell 0.9.0.post1 with OpenCascade used the bottom thickness for
  an unset top thickness in calibration. The IFC field remained unset.
  In a separate case with the bottom thicker than half the depth, this
  reader fallback produced overlapping flanges without a distinct web.
  That input passed the formal IFC checks because the flange-sum rule
  is conditional on a supplied top thickness.
- The same reader returned no usable geometry for separate valid bottom
  and top fillet equality cases. These are formal IFC and wire cases,
  not geometry qualification. The exporter does not add a top thickness
  or reduce either radius to fit a reader.
- At exact decimal fillet-bound equality, the pinned qualification reader
  (IfcOpenShell 0.9.0.post1) may report `ValidFilletRadius` because binary
  floating-point arithmetic rounds the half-clearance down. The equality
  test independently compares the exact numbers written in Part 21 to
  both IFC bounds. This distinction applies to that boundary test; it does
  not waive reader diagnostics in general.

## IFC 4.3.2.0 references

- [Reference SweptSolid Geometry](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/concepts/Product_Shape/Product_Geometric_Representation/Reference_Geometry/Reference_SweptSolid_Geometry/content.html)
- [IfcExtrudedAreaSolid](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcExtrudedAreaSolid.htm),
  [IfcRectangleProfileDef](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRectangleProfileDef.htm),
  [IfcRoundedRectangleProfileDef](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRoundedRectangleProfileDef.htm),
  [IfcRectangleHollowProfileDef](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRectangleHollowProfileDef.htm),
  [IfcIShapeProfileDef](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcIShapeProfileDef.htm),
  [IfcCircleProfileDef](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCircleProfileDef.htm),
  [IfcCircleHollowProfileDef](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCircleHollowProfileDef.htm),
  [IfcLShapeProfileDef](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcLShapeProfileDef.htm),
  [IfcUShapeProfileDef](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcUShapeProfileDef.htm),
  [IfcTShapeProfileDef](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcTShapeProfileDef.htm),
  [IfcCShapeProfileDef](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCShapeProfileDef.htm#Figure-8.15.3.5.A-C-shape-profile),
  [IfcAsymmetricIShapeProfileDef](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcAsymmetricIShapeProfileDef.htm#Figure-8.15.3.4.A-Asymmetric-I-shape-profile),
  [IfcEllipseProfileDef](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcEllipseProfileDef.htm),
  [IfcTrapeziumProfileDef](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcTrapeziumProfileDef.htm),
  and [IfcZShapeProfileDef](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcZShapeProfileDef.htm)
- [IfcAxis2Placement3D](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcAxis2Placement3D.htm)
  and [IfcAxis2Placement2D](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcAxis2Placement2D.htm)
- [Annex E.4.4 Beam Varying Cardinal Points](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/annex_e/building-elements/beam-varying-cardinal-points.html)
  shows a shared material profile and extruded `Body`. It is not a
  Reference representation example.
