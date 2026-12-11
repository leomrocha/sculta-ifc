"""Read back the synthetic provenance IFC with IfcOpenShell; no external I/O."""
import sys

import ifcopenshell
import ifcopenshell.validate


def main(path):
    model = ifcopenshell.open(path)
    assert model.schema_identifier == "IFC4X3_ADD2"
    evidence = ifcopenshell.validate.json_logger()
    ifcopenshell.validate.validate(model, evidence, express_rules=True)
    assert not evidence.statements, evidence.statements

    def one(name):
        values = model.by_type(name)
        assert len(values) == 1, (name, values)
        return values[0]

    def by_identification(name, identifier):
        values = [item for item in model.by_type(name) if item.Identification == identifier]
        assert len(values) == 1
        return values[0]

    def related(rel):
        return {entry.GlobalId for entry in rel.RelatedObjects}

    document = one("IfcDocumentInformation")
    assert document.Identification == "DOC-A/45"
    assert document.Name == "Owner's hérité plan"
    assert document.Description == "Unmodified source description."
    assert document.Location == "https://example.invalid/plan%20A.pdf"
    assert document.Purpose == "Record wall placement"
    assert document.IntendedUse == "For comparison"
    assert document.Scope == "Wall only"
    assert document.Revision == "R-2"
    assert document.DocumentOwner is None and document.Editors is None
    assert document.CreationTime == "2024-02-29T11:12:13.125+01:00"
    assert document.LastRevisionTime == "2024-03-01T10:11:12Z"
    assert document.ElectronicFormat == "application/pdf"
    assert document.ValidFrom == "2024-02-29Z"
    assert document.ValidUntil == "2030-12-31"
    assert document.Confidentiality == "RESTRICTED"
    assert document.Status == "FINALDRAFT"
    assert len(document.HasDocumentReferences) == 2

    project = "0000000000000000000010"
    wall = "0000000000000000000011"
    wall_type = "0000000000000000000012"
    doc_info = model.by_guid("0000000000000000000020")
    assert doc_info.is_a("IfcRelAssociatesDocument")
    assert doc_info.Name == "Approved provenance"
    assert doc_info.Description == "Author supplied"
    assert doc_info.RelatingDocument == document
    assert related(doc_info) == {project, wall_type}

    doc_item = by_identification("IfcDocumentReference", "p-03")
    assert doc_item.Name is None and doc_item.ReferencedDocument == document
    assert doc_item.Location == "unmounted/vol-a.pdf#page=3"
    assert doc_item.Description == "Drawing"
    doc_relation, = doc_item.DocumentRefForObjects
    assert related(doc_relation) == {wall}
    standalone_doc, = [item for item in model.by_type("IfcDocumentReference")
                        if item.ReferencedDocument is None]
    assert standalone_doc.Name == "Standalone note"

    library = one("IfcLibraryInformation")
    assert library.Name == "Test library β"
    assert library.Version == "2024.2"
    assert library.Publisher is None
    assert library.VersionDate == "2024-05-06T13:14:15"
    assert library.Location == "../nonexistent/fittings"
    assert library.Description == "Type catalog"
    lib_info = model.by_guid("0000000000000000000021")
    assert lib_info.is_a("IfcRelAssociatesLibrary")
    assert lib_info.RelatingLibrary == library
    assert related(lib_info) == {wall_type}
    lib_item = by_identification("IfcLibraryReference", "W-7")
    assert lib_item.Name == "Wall assembly"
    assert lib_item.Location == "https://example.invalid/lib#W-7"
    assert lib_item.ReferencedLibrary == library
    assert lib_item.Language == "fr-CA"
    assert lib_item.Description == "Structure record"
    lib_relation, = lib_item.LibraryRefForObjects
    assert related(lib_relation) == {wall, wall_type}
    standalone_lib = by_identification("IfcLibraryReference", "external-enum-7")
    assert standalone_lib.ReferencedLibrary is None

    assert len(model.by_type("IfcRelAssociatesDocument")) == 3
    assert len(model.by_type("IfcRelAssociatesLibrary")) == 3
    assert len({rel.GlobalId for rel in model.by_type("IfcRelAssociates")}) == 6
    assert len(model.by_type("IfcBuildingElementProxy")) == 1
    print("IFC4X3_ADD2 provenance: exact attributes, 6 joins and schema/EXPRESS pass")


if __name__ == "__main__":
    main(sys.argv[1])
