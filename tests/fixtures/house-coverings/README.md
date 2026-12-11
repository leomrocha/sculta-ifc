# House covering export fixture

- An authored building and storey each retain their placement. The room holds an authored ceiling; the storey holds an authored wall.
- The wall aggregates an authored cladding with two ordered material layers. The room references that cladding without adding containment.
- The cladding has a reusable type with `PredefinedType = CLADDING`. The untyped ceiling has its own `PredefinedType = CEILING` and material. A separate trim has no geometry, placement, material, or type.
- The standard fixture adds no openings, positioned layer usage, deprecated links, or extra geometry. A separate control confirms an explicitly authored older relationship still exports through the generic schema-record route.
- The verifier compares IFC exported by both releases in metres, millimetres, and feet. It checks placement, geometry, material order and memberships, modern links, type ownership, and unchanged IFC-SPF apart from generated GUIDs and header time.

References: [IfcCovering](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCovering.htm), [IfcCoveringType](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCoveringType.htm), [IfcCoveringTypeEnum](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCoveringTypeEnum.htm).
