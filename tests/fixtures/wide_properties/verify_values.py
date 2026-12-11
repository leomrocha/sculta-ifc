"""Generate and independently read an IFC file exercising every property value and unit."""

import json
from pathlib import Path
import random
import subprocess
import sys
import tempfile

import ifcopenshell
import ifcopenshell.validate


TEXT = {
    "label": "Measure label",
    "text": "Étude de l'objet",
    "identifier": "A-302",
    "boolean": True,
    "logical": "unknown",
    "integer": -17,
    "count": 20,
}
SCALARS = {
    "real": "IfcReal",
    "ratio": "IfcRatioMeasure",
    "normalised_ratio": "IfcNormalisedRatioMeasure",
    "length": "IfcLengthMeasure",
    "positive_length": "IfcPositiveLengthMeasure",
    "non_negative_length": "IfcNonNegativeLengthMeasure",
    "area": "IfcAreaMeasure",
    "volume": "IfcVolumeMeasure",
    "mass": "IfcMassMeasure",
    "time": "IfcTimeMeasure",
    "plane_angle": "IfcPlaneAngleMeasure",
    "force": "IfcForceMeasure",
    "pressure": "IfcPressureMeasure",
    "energy": "IfcEnergyMeasure",
    "power": "IfcPowerMeasure",
    "thermodynamic_temperature": "IfcThermodynamicTemperatureMeasure",
    "thermal_transmittance": "IfcThermalTransmittanceMeasure",
    "thermal_conductivity": "IfcThermalConductivityMeasure",
}
TYPES = {
    "label": "IfcLabel",
    "text": "IfcText",
    "identifier": "IfcIdentifier",
    "boolean": "IfcBoolean",
    "logical": "IfcLogical",
    "integer": "IfcInteger",
    "count": "IfcCountMeasure",
    **SCALARS,
}
# Each row gives the selected IFC measure, IFC unit dimension, and all
# accepted user symbols. Symbols are tested in the native value's unit.
UNIT_GROUPS = (
    ("length", "LENGTHUNIT", "m mm cm um µm μm km ft in"),
    ("area", "AREAUNIT", "m2 m² m^2 mm2 mm² mm^2 cm2 cm² cm^2 ft2 ft² ft^2 in2 in² in^2"),
    ("volume", "VOLUMEUNIT", "m3 m³ m^3 mm3 mm³ mm^3 cm3 cm³ cm^3 ft3 ft³ ft^3 in3 in³ in^3"),
    ("mass", "MASSUNIT", "g kg t lb"),
    ("time", "TIMEUNIT", "s min h d"),
    ("plane_angle", "PLANEANGLEUNIT", "rad deg"),
    ("force", "FORCEUNIT", "N kN"),
    ("pressure", "PRESSUREUNIT", "Pa kPa MPa"),
    ("energy", "ENERGYUNIT", "J kJ kWh"),
    ("power", "POWERUNIT", "W kW"),
    ("thermodynamic_temperature", "THERMODYNAMICTEMPERATUREUNIT", "K degC °C"),
    ("thermal_transmittance", "THERMALTRANSMITTANCEUNIT", "W/(m2*K) W/(m²·K)"),
    ("thermal_conductivity", "USERDEFINED", "W/(m*K) W/(m·K)"),
)
GUID = "0000000000000000000010"
PSET = "0000000000000000000100"


def verify(exporter, folder):
    rng = random.Random(0x54C017A)
    specs = []
    expected = {}

    def add(name, kind, value, unit=None, unit_type=None):
        data = {"kind": "single", "name": name, "value": {"type": kind, "value": value}}
        if unit is not None:
            data["unit"] = unit
        specs.append(data)
        expected[name] = TYPES[kind], ("UNKNOWN" if kind == "logical" else value), unit_type

    for kind, value in TEXT.items():
        add(kind, kind, value)
    for kind in SCALARS:
        add(kind, kind, rng.randrange(1, 16) / 16)
    for group, dimension, symbols in UNIT_GROUPS:
        for index, symbol in enumerate(symbols.split()):
            add(f"{dimension}_{index}", group, rng.randrange(1, 16) / 16, symbol, dimension)

    meta = {
        "objects": [{"select": {"kind": "part", "name": "sample"}, "id": GUID}],
        "property_sets": [{"id": PSET, "name": "ValueDomainProbe", "object_ids": [GUID], "properties": specs}],
    }
    script = folder / "values.sculta"
    model = folder / "values.ifc"
    script.write_text(
        "sample = box(1, 1, 1)\n# sculta-ifc:begin v1\n# "
        + json.dumps(meta, ensure_ascii=False)
        + "\n# sculta-ifc:end\n",
        encoding="utf-8",
    )
    subprocess.run([exporter, "export", "--script", script, "--out", model], check=True)
    file = ifcopenshell.open(model)
    for express in (False, True):
        logger = ifcopenshell.validate.json_logger()
        ifcopenshell.validate.validate(file, logger, express_rules=express)
        assert not logger.statements, logger.statements
    actual = {prop.Name: prop for prop in file.by_guid(PSET).HasProperties}
    assert set(actual) == set(expected)
    for name, (entity, value, dimension) in expected.items():
        prop = actual[name]
        assert prop.NominalValue.is_a(entity), name
        assert prop.NominalValue.wrappedValue == value, name
        assert (prop.Unit.UnitType if prop.Unit is not None else None) == dimension, name
    assert not file.by_type("IfcMaterial")
    print(
        f"{len(TYPES)} value types and {len(specs) - len(TYPES)} explicit unit symbols: "
        "exact values read back; zero schema and EXPRESS diagnostics"
    )


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as work:
        verify(Path(sys.argv[1]).resolve(), Path(work))
