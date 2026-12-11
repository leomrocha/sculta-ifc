# Two-storey IFC coordinate metadata fixture

- Model contents: one building, two named storeys and rooms, and one wall. The wall is contained by the lower storey and explicitly referenced by the upper storey.
- Authored local values: separate rotations and placements, short and long names, elevations, and true north.
- Authored map values: one projected CRS with synthetic datums, one unit scale, one rotation and translation, and three dimensionless source-axis factors. The model is not located on a real map.
- The independent test checks ordered factors, translation, rotation, units, and a forward/inverse reader round trip on the nonsingular samples. With a zero factor, it checks forward transformation and file encoding only.
- Changing or omitting the factors must not affect the local scene. The test compares IFC output to the prior ordinary map conversion in metres, millimetres, and feet. With no georeferencing, the exporter adds no CRS or operation.

Standard: [IfcMapConversionScaled](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMapConversionScaled.htm), [IfcMapConversion](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMapConversion.htm).
