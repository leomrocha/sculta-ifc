# Authored documents and libraries

Optional `references` records in a Sculta-Pipe IFC annotation block record provenance. They do not change geometry, discover files, embed documents, open local paths, or fetch URLs. The exporter writes supplied location strings into native IFC4X3_ADD2 records. An IFC consumer controls whether it opens them.

Each document or library record can carry its information, item references, or both. Add `association` to an information or item reference to link it to already authored IFC GlobalIds. An association without an explicit `id` gets a generated technical GlobalId. Information and item references are not IFC root entities and do not have GlobalIds.

| Authored shape | Native IFC mapping |
|---|---|
| `kind: "document"`, `information` | `IfcDocumentInformation`: required identification and name; optional description, location, purpose, intended use, scope, revision, creation and last revision times, electronic format, validity dates, confidentiality and status. |
| Document item in `references` | `IfcDocumentReference`: optional identification, location and description; enclosing information supplies `ReferencedDocument`. A linked item must omit name and supply identification or location. A standalone item must supply its own name. |
| A document association | `IfcRelAssociatesDocument`, relating its enclosing information or item to the supplied `related_ids`. |
| `kind: "library"`, `information` | `IfcLibraryInformation`: required name; optional version, version date, location and description. |
| Library item in `references` | `IfcLibraryReference`: name, identification, location, description and language when supplied. At least one of identification, location or name is required. Enclosing information supplies `ReferencedLibrary`. |
| A library association | `IfcRelAssociatesLibrary`, relating the information or item to the supplied `related_ids`. |

On a document item only, `associations` can hold multiple explicit relationships
to the same `IfcDocumentReference`. Each item uses the existing association
fields: optional `id`, `name` and `description`, with required `related_ids`.
For example, one equipment manual can have separate relationships to a fan type
and to two installed fans, each with its own relationship ID and name. The
document record is written once. If both forms are supplied, the singular
`association` is written first, then the authored array in order. An omitted,
null or empty `associations` adds no relationship. The writer does not merge
distinct relationships or document items. Document information and library
association forms are unchanged.

Rooted association `name` and `description` are optional and distinct from resource names. Endpoint IDs can name authored IFC objects and types through `IfcDefinitionSelect`. Unknown endpoints, duplicate related IDs, malformed dates and invalid standard item shapes reject export. Dates and timestamps use the IFC `IfcDate` and `IfcDateTime` lexical forms; examples are `2024-02-29` and `2024-02-29T13:20:00.125+01:00`. Date/time components are validated, but the original text, precision and offset are emitted unchanged. A missing value stays unset.

Actor resources such as authors/editors and publishers, document hierarchy relationships, and document bytes are outside this increment. Their attrs are left unset where optional. No author, editor, publisher, location, file type, revision or dates are invented.

The authoring schema definitions are in [wide-references-v1.json](schema/wide-references-v1.json). [Synthetic model](tests/fixtures/wide_references/source.sculta). The formal names, selects and attributes match the [buildingSMART IFC 4.3.2.0 release](https://ifc43-docs.standards.buildingsmart.org/IFC/RELEASE/IFC4x3/HTML/).
