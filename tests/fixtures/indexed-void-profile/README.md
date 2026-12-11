# Indexed inner loop on a slab Reference profile

`model.sculta` is a synthetic combined-house scene. Its floor has the source slab Body and the original authored service opening. The existing separate Reference extrusion has an unchanged `IfcPolyline` outer loop and two explicit inner loops: the original `IfcPolyline` and an `IfcIndexedPolyCurve` backed by its supplied 2D coordinate rows and tags. The additional analytical hole does not cut the Body or create an opening, a relationship, or any Sculta geometry.

Run `sculta-ifc export --script model.sculta --out model.ifc`. Read the slab's `Reference/SweptSolid` independently from its Body. The exact model is a test fixture, not a construction or simulation specification. See [Reference extrusion](../../../reference-extrusion.md#polygon-profile-with-voids).
