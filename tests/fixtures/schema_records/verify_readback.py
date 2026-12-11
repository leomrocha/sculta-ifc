"""Independently verify the author/native fixture using local IfcOpenShell."""

from pathlib import Path
import subprocess
import sys
import tempfile

import ifcopenshell
import ifcopenshell.validate


def by_suffix(model, suffix):
    return model.by_guid(suffix.zfill(22))


def verify(exporter, work):
    fixture = Path(__file__).with_name("native-and-graph.sculta")
    target = work / "native-and-graph.ifc"
    subprocess.run([exporter, "export", "--script", fixture, "--out", target], check=True)

    model = ifcopenshell.open(target)
    assert model.schema_identifier == "IFC4X3_ADD2"
    for express in (False, True):
        logger = ifcopenshell.validate.json_logger()
        ifcopenshell.validate.validate(model, logger, express_rules=express)
        assert not logger.statements, logger.statements

    plate = by_suffix(model, "10")
    project = by_suffix(model, "11")
    native_type = by_suffix(model, "12")
    pset = by_suffix(model, "20")
    group = by_suffix(model, "40")
    assert list(model.by_type("IfcProject")) == [project]
    assert plate.Name == "plate" and list(model.by_type("IfcSlab")) == [plate]
    assert native_type.Name == "Native floor type"
    assert plate.IsTypedBy[0].RelatingType == native_type
    assert native_type.Types[0].RelatedObjects == (plate,)
    assert group.Name == "Disclosed group"
    assert pset.Name == "AuthorRecordProbe" and pset.Description is None
    prop, = pset.HasProperties
    assert prop.Name == "Authored label"
    assert prop.NominalValue.is_a("IfcLabel")
    assert prop.NominalValue.wrappedValue == "L’élément d'essai"
    assignment, = [r for r in plate.IsDefinedBy if r.RelatingPropertyDefinition == pset]
    assert assignment.RelatedObjects == (plate,) and len(assignment.GlobalId) == 22
    grouped, = group.IsGroupedBy
    assert grouped.RelatedObjects == (plate,) and len(grouped.GlobalId) == 22
    declared, = group.HasContext
    assert declared.RelatingContext == project and declared.RelatedDefinitions == (group,)
    assert any(point.Coordinates == (3, 2, 1) for point in model.by_type("IfcCartesianPoint"))
    measure, = model.by_type("IfcMeasureWithUnit")
    assert measure.ValueComponent.is_a("IfcLengthMeasure")
    assert measure.ValueComponent.wrappedValue == 12.5
    assert measure.UnitComponent.Name == "METRE" and measure.UnitComponent.UnitType == "LENGTHUNIT"
    assert measure.UnitComponent.Dimensions.LengthExponent == 1

    negative = work / "dangling.sculta"
    negative.write_text(
        fixture.read_text(encoding="utf-8").replace(
            '"ref":"author-set"', '"ref":"unresolved-record"', 1
        ),
        encoding="utf-8",
    )
    failed = work / "dangling.ifc"
    run = subprocess.run(
        [exporter, "export", "--script", negative, "--out", failed],
        capture_output=True,
        text=True,
    )
    assert run.returncode != 0 and not failed.exists(), run
    assert "unresolved-record" in run.stderr and "RelatingPropertyDefinition" in run.stderr, run
    print(
        "CLI graph readback passed: forward/backrefs, native endpoints, generated/authored "
        "identities, optional/derived slots, selected values, and no partial file on rejection"
    )


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as work:
        verify(Path(sys.argv[1]).resolve(), Path(work))
