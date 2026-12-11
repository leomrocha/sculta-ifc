# Authored finish quantity groups

- Reuse the house-coverings fixture geometry, spatial assignments and two cladding layers.
- The cladding occurrence receives a count and two explicitly authored quantity groups. Both groups may contain a simple entry named Surface because their parent groups differ.
- The covering type receives a separate group-only quantity set through HasPropertySets. Its value has an explicit millimetre unit.
- The source supplies all numbers, formulas, group names and Discrimination labels. None of the quantities are computed from the layers or geometry.
- The independent test compares the native route to the prior schema-record route and reads the whole IFC. It also checks that previous flat, schema-record and omitted inputs export as before.

Reference: [IfcPhysicalComplexQuantity](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPhysicalComplexQuantity.htm), [IfcElementQuantity](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcElementQuantity.htm), and [IfcUniqueQuantityNames](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcUniqueQuantityNames.htm).
