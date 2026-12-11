# Schema-driven IFC records

`ifc_records` adds model-authored records to the normal IFC export. It does
not replace an evaluated part, change its geometry, or select which parts
the exporter writes. A scene without this field uses the normal export.

## Author records

1. Read the field names, types and optional flags with `sculta-ifc schema
   --wire`. The dictionary comes from the IFC 4.3.2.0 EXPRESS schema.
2. Set `entity` to an exact concrete IFC entity name. Put its EXPRESS
   attribute names and values in `fields`. Include inherited attributes as
   applicable. Attribute order in JSON is unrestricted.
3. Use an optional `key` to name the record inside this model. References
   use `{"ref":"key"}`. The target may occur later in the input. References
   can also use an authored GlobalId from the normal export inventory:
   an occurrence, a project, a zone, a reusable type, or a system.
   A [native reference property](PROPERTY-SETS.md) can refer to an explicit
   resource record by the same `ref` key. Both paths use the same IFC record.
4. Use an authored `GlobalId` to preserve identity across exports. An
   `IfcRoot` without a GlobalId receives a technical exchange ID. A separate
   `IfcProject` record would duplicate the file's existing project; use
   `project` for the file context.

## Example

This example records an approval on a part. The other part remains in the
export without an approval. The input supplies all approval facts.

```text
units("m")
base = box(2, 1, 0.1)
spacer = box(0.1, 0.1, 0.1)
# sculta-ifc:begin v1
# {
#   "objects": [{
#     "select": {"kind":"part", "name":"base"},
#     "id":"0000000000000000000001"
#   }],
#   "ifc_records": [
#     {"entity":"IfcRelAssociatesApproval", "fields":{
#       "RelatedObjects":[{"ref":"0000000000000000000001"}],
#       "RelatingApproval":{"ref":"approval-a"}
#     }},
#     {"key":"approval-a", "entity":"IfcApproval", "fields":{
#       "Identifier":"A-001", "Status":"Accepted"
#     }}
#   ]
# }
# sculta-ifc:end
```

## Encode values

| IFC field type | JSON value |
|---|---|
| String, integer, real, boolean | JSON string, integer, number or boolean, respectively. |
| `LOGICAL` | JSON boolean or one of `"TRUE"`, `"FALSE"`, `"UNKNOWN"`. |
| `BINARY` | JSON string of literal `0` and `1` bits. Leading zero bits are retained. |
| Enumeration | Exact enumeration name, such as `"JOIST"`, without STEP periods. |
| Entity or entity member of a select | `{"ref":"key-or-GlobalId"}`. |
| Non-entity member of a select | `{"as":"IfcLabel","value":"north"}`. The member must be declared by the select or a nested select. |
| List, set, array, bag | JSON array. For an ordered type, order is retained. |
| Optional field | Omit it or use `null`. An explicit `null` is not a value for a required field. |
| Derived field | Omit it. The exporter writes the STEP derived marker where required. |

The exporter uses the authored data as IFC values. A length in an
`ifc_records` field is already in its applicable IFC unit, including
explicit unit references where applicable. These records do not apply
Sculta geometry conversions to lengths, orientations, or coordinates.
Use the established native annotations for fields that accept Sculta
scene coordinates and carry out the corresponding conversion.

For `INTEGER`, the JSON input accepts signed and unsigned 64-bit values.
IfcOpenShell 0.9.0.post1 was checked at both signed 64-bit limits. It read
the exported unsigned maximum as a floating-point number and rounded it.
Other readers can have different integer limits.

For `BINARY`, the writer pads on the left as defined by
[ISO 10303-21:2016, §6.4.6](https://www.steptools.com/stds/step/IS_final_p21e3.html#clause-6-4-6).
A separate decoder checks exact bits. The tested IfcOpenShell version can
misread lengths that are not a multiple of four bits. No extra bits are
added to the authored value to work around that reader behavior.

## Verification scope

- The wire dictionary lists declarations and field types from the standard.
- A successful structural encoding checks slots, values and references. It
  does not establish that each concept or each EXPRESS rule passed a test.
- Test each feature with the geometry, values, relations and units required
  by that feature. See the [coverage process](IFC-COVERAGE-PROCESS.md).
- Run `python tests/fixtures/schema_records/verify_readback.py
  target/release/sculta-ifc` from the staged add-on to repeat the reference
  and value fixture with IfcOpenShell installed.
- The [pinned IFC release](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/)
  defines the underlying semantics.
