# Authored renovation objective association

This synthetic fixture uses the existing gable roof, tiled eave and hosted skylight. It does not evaluate a regulation or qualify a design.

- The source defines two separate `IfcObjective` resources in `ifc_records`.
- One typed association explicitly binds the retention objective to the authored roof assembly and skylight. The association has its own optional Name, Description and Intent. The second objective is unassociated.
- IFC4X3_ADD2 [IfcRelAssociatesConstraint](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelAssociatesConstraint.htm) stores the resources and target roles. [IfcObjective](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcObjective.htm) is the existing qualitative record. This add-on route attaches that record without interpreting its text or measuring an outcome.
- The model's roof, material layers, skylight, opening, placement, representations and cut are retained. The association never changes them. Dropping the association retains both original objectives.

From the staged add-on:

```sh
cargo test --locked --test design_objective_association
sculta-ifc export --script tests/fixtures/design-objective-association/model.sculta --out design-objective-association.ifc
```
