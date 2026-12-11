# Exact circular inner void on a slab Reference profile

This synthetic fixture uses the existing combined-house floor, openings, roof and room. Only its separate analytic `Reference/SweptSolid` has the supplied `IfcCircle` inner loop and its exact 2D placement. The source slab's Body, separate opening and associations remain unchanged.

Run `sculta-ifc export --script model.sculta --out model.ifc`. Inspect the circle radius, 2D frame and the Reference representation independently from the Body. The fixture establishes IFC export behavior, not a construction or simulation specification. See [Profile with voids](../../../reference-extrusion.md#polygon-profile-with-voids).
