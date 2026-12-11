"""Verify optional literal quantity metadata with the CLI and IfcOpenShell."""

import math
from pathlib import Path
import subprocess
import sys
import tempfile

import ifcopenshell
import ifcopenshell.validate


FIXTURE = Path(__file__).with_name("slab-methods.sculta")


def export(exporter, work, name, source):
    script = work / f"{name}.sculta"
    script.write_text(source, encoding="utf-8")
    target = script.with_suffix(".ifc")
    subprocess.run([exporter, "export", "--script", script, "--out", target], check=True)
    model = ifcopenshell.open(target)
    assert model.schema_identifier == "IFC4X3_ADD2"
    for express in (False, True):
        logger = ifcopenshell.validate.json_logger()
        ifcopenshell.validate.validate(model, logger, express_rules=express)
        assert not logger.statements, logger.statements
    return model


def root(model, suffix):
    return model.by_guid(str(suffix).zfill(22))


def metres_scene(source):
    for original, replacement in (
        ('units("mm")', 'units("m")'),
        ("box(3000, 2000, 200)", "box(3, 2, 0.2)"),
        ("box(100, 100, 100)", "box(0.1, 0.1, 0.1)"),
        ('"value":200', '"value":0.2'),
        ('"value":6000000', '"value":6'),
        ('"value":1200000000', '"value":1.2'),
    ):
        source = source.replace(original, replacement, 1)
    return source


def literal_quantity(model, prefix):
    slab = root(model, 10)
    slab_type = root(model, 20)
    shared = root(model, 30)
    relation = root(model, 31)
    type_only = root(model, 40)
    assert len(model.by_type("IfcSlab")) == 1
    proxy, = model.by_type("IfcBuildingElementProxy")
    assert proxy.Name == "unannotated" and proxy.Representation is not None
    assert not [
        rel for rel in proxy.IsDefinedBy if rel.RelatingPropertyDefinition.is_a("IfcElementQuantity")
    ]
    assert slab.Representation is not None
    assert set(slab_type.HasPropertySets) == {shared, type_only}
    assert relation.RelatedObjects == (slab,) and relation.RelatingPropertyDefinition == shared
    assert tuple(
        rel for rel in model.by_type("IfcRelDefinesByProperties")
        if rel.RelatingPropertyDefinition.is_a("IfcElementQuantity")
    ) == (relation,)
    assert type_only.MethodOfMeasurement is None

    project, = model.by_type("IfcProject")
    units = {unit.UnitType: unit for unit in project.UnitsInContext.Units}
    assert units["LENGTHUNIT"].Name == "METRE" and units["LENGTHUNIT"].Prefix == prefix
    assert units["AREAUNIT"].Name == "SQUARE_METRE" and units["AREAUNIT"].Prefix is None
    assert units["VOLUMEUNIT"].Name == "CUBIC_METRE" and units["VOLUMEUNIT"].Prefix is None

    assert shared.Name == "Qto_SlabBaseQuantities"
    assert shared.MethodOfMeasurement == "  Bilan de l'été  "
    quantities = {q.Name: q for q in shared.Quantities}
    assert set(quantities) == {"Width", "NetArea", "NetVolume"}
    width = quantities["Width"]
    assert width.is_a("IfcQuantityLength") and width.Unit is None
    assert width.LengthValue == (200.0 if prefix == "MILLI" else 0.2)
    assert width.Formula == "width is l'épaisseur"
    area = quantities["NetArea"]
    assert area.is_a("IfcQuantityArea") and area.Unit is None
    assert math.isclose(area.AreaValue, 6, rel_tol=1e-12) and area.Formula == "6 / 0"
    volume = quantities["NetVolume"]
    assert volume.is_a("IfcQuantityVolume") and volume.Unit is None
    assert math.isclose(volume.VolumeValue, 1.2, rel_tol=1e-12) and volume.Formula is None

    trial = {q.Name: q for q in type_only.Quantities}
    for name, kind, value, formula, unit_type, unit_name, unit_prefix in (
        ("TrialWidth", "Length", 150, r"literal: x\y", "LENGTHUNIT", "METRE", "MILLI"),
        ("TrialArea", "Area", 250, "", "AREAUNIT", "SQUARE_METRE", "MILLI"),
        ("TrialVolume", "Volume", 180, "   ", "VOLUMEUNIT", "CUBIC_METRE", "MILLI"),
        ("PanelCount", "Count", 7, "count / 0", None, None, None),
        ("FixtureMass", "Weight", 8.5, "  author estimate  ", "MASSUNIT", "GRAM", "KILO"),
        ("TrialDuration", "Time", 2.5, "t_start - t_end", "TIMEUNIT", "SECOND", None),
        ("ScoreDelta", "Number", -2.25, "the literal is not a number", None, None, None),
        ("UnsetTrialFormula", "Number", 0, None, None, None, None),
    ):
        q = trial[name]
        assert q.is_a("IfcQuantity" + kind) and getattr(q, kind + "Value") == value
        assert q.Formula == formula
        if unit_type is None:
            assert q.Unit is None
        else:
            assert (q.Unit.UnitType, q.Unit.Name, q.Unit.Prefix) == (
                unit_type, unit_name, unit_prefix
            )
    assert len(model.by_type("IfcPhysicalSimpleQuantity")) == 11


def main(exporter, work):
    source = FIXTURE.read_text(encoding="utf-8")
    literal_quantity(export(exporter, work, "slab-mm", source), "MILLI")
    literal_quantity(export(exporter, work, "slab-m", metres_scene(source)), None)
    scene_only = source.split("# sculta-ifc:begin", 1)[0]
    plain = export(exporter, work, "slab-unannotated", scene_only)
    assert len(plain.by_type("IfcBuildingElementProxy")) == 2
    assert not plain.by_type("IfcElementQuantity")

    invalid = work / "too-long.sculta"
    invalid.write_text(source.replace("6 / 0", "é" * 256, 1), encoding="utf-8")
    failed = invalid.with_suffix(".ifc")
    result = subprocess.run(
        [exporter, "export", "--script", invalid, "--out", failed],
        capture_output=True,
        text=True,
    )
    assert result.returncode != 0 and not failed.exists(), result
    assert "quantities[0].quantities[1].formula" in result.stderr, result
    print("IFC4X3_ADD2: literal quantities validated in mm and m, plus omission and rejection.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        main(Path(sys.argv[1]).resolve(), Path(directory))
