# Authored beam-to-point relationship

This synthetic fixture uses the existing timber-frame geometry and separately authored analytical curve members and point nodes. It does not define a structural design, load case or support conditions.

- The original physical frame, storey containment, member placements, shared Body maps, material profiles and Reference sweeps are retained.
- The authored analytical beam centreline and column centreline use supplied edge topology. The two point connections use supplied vertex topology. Two explicit raw IFC relationships attach the column to the west point and the beam to the east point.
- The new native request records the additional link from the existing beam centreline to the existing west point. It changes no coordinates, physical joints, object placements or prior relationships. Removing the native row leaves the exact two authored raw links.
- The released [IfcRelConnectsStructuralMember](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelConnectsStructuralMember.htm) accepts a structural member and structural connection. This native slice handles curve members and point connections. The related point has an existing relationship even in the omission control, as required by [IfcStructuralConnection.ConnectsStructuralMembers](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcStructuralConnection.htm). The exporter does not invent a missing link to satisfy this inverse.
- The native link leaves the applied condition, additional conditions, supported length and condition coordinate system absent. The broader raw IFC route remains available.

From the staged, prepared add-on:

```sh
cargo test --locked --test structural_member_point
sculta-ifc export --script tests/fixtures/structural-member-point/model.sculta --out structural-member-point.ifc
```

The result contains the authored topology and relationship. It does not run or qualify a structural solver, IFC exchange view, building design or receiving application's visualization.
