# Furnished room IFC fixture

## Purpose

This fixture tests two native reusable furniture types with assignments to existing furniture, one unassigned reusable type, and one untyped shelf. The model uses only synthetic data.

## Authored contents

- One building, one storey, and one room. The room contains all four furniture occurrences.
- Two chairs have distinct GlobalIds that differ only by letter case. Their type sets `AssemblyPlace = FACTORY` and `PredefinedType = CHAIR`. The two occurrences have no classification value of their own.
- The table type sets `AssemblyPlace = SITE` and leaves its classification unset. The table occurrence retains `PredefinedType = TABLE` and its Reference extrusion and section.
- The unassigned type sets `AssemblyPlace = NOTDEFINED`, `PredefinedType = USERDEFINED`, and an explicit `ElementType`.
- The shelf stays untyped. It retains its classification and its material association.

## Checks

The Rust tests check wire attribute order, exact labels, native/raw type ownership, and field diagnostics. The independent IfcOpenShell test compares the native route to the prior schema-record route and replays unchanged raw and untyped inputs. It checks GlobalIds, type membership, space containment, geometry, placement, units, and absence of added representation maps.

Relevant IFC definitions: [IfcFurnitureType](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFurnitureType.htm), [IfcFurniture](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFurniture.htm), [IfcFurnitureTypeEnum](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFurnitureTypeEnum.htm), and [IfcAssemblyPlaceEnum](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcAssemblyPlaceEnum.htm).
