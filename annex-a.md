# IFC Annex A property and quantity definitions

`sculta-ifc schema --annex` prints the [Annex A dictionary](schema/ifc4x3-add2-annex-a.json).
The dictionary indexes the [published IFC 4.3.2.0 Annex A files](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/annex-a.html).
It does not add properties, quantities, units, material values, or objects
to a model.

## Use in a reader, client, or agent

1. Find the exact template in `templates`. Look at `template_type` and
   `applies_to` before using its member names. Preserve any explicit
   predefined-type qualifier after `/`.
2. Read the member's `form` and IFC value types. For a table, the defining
   and defined columns can have different types. For an enumerated member,
   read the name and ordered choices from `enumerations`.
3. Use the existing [native properties and quantities](model-data.md#authoring-record-families)
   for their supported forms, or use [schema-driven records](schema-records.md)
   to write explicit IFC entities, values and references. Keep the units and
   values from the model. A template describes a property, not what value to
   put in it.
4. Read `source.member`, `source.sha256` and `source.url` in a template to
   identify the exact published XML and documentation.

For example, `Pset_ElementKinematics.LinearPath` is a table with
`IfcTimeMeasure` in the defining column and `IfcLengthMeasure` in the defined
column. Supply the two lists and, where needed, two unit symbols. The
exporter does not apply the path to the model. It does not evaluate the
expression or interpolation in the table.

## Quantity fields

- `method_of_measurement` is the optional label on the quantity set.
- `formula` is the optional label on a simple quantity. It does not replace
  `value` and is not executed. Both labels are limited to 255 characters.
- An occurrence receives its authored set via
  `IfcRelDefinesByProperties`. A native reusable type stores its authored set
  in `HasPropertySets`. The writer does not copy values across those levels.
- The exported quantity named `Weight` in the published templates is an
  IFC mass quantity measured in a mass unit. A unit force value is not a
  mass value.

The dictionary lists template definitions. Individual tests cover specific
set members, their type or occurrence roles, and the values in their source
fixtures. See [coverage and checkpoints](IFC-COVERAGE-PROCESS.md).
