# Architectural design grid fixture

- Keep the existing house-covering model, its rooms, wall, ceiling layers, materials, and containment.
- Add a two-family rectangular grid and a three-family triangular grid. All points, list order, axis labels, and sense values are authored.
- The rectangular grid is assigned to the storey. The triangular grid has no spatial container. Neither grid has a Body or causes any other product to use a grid placement.
- The independent checker compares the native route to the prior schema-record route in metres, millimetres, and feet. It verifies axes and placement data. CAD viewer rendering is outside the check.

Standard: [IfcGrid](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcGrid.htm), [IfcGridAxis](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcGridAxis.htm), and [IfcPositioningElement](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPositioningElement.htm).
