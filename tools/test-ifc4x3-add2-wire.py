#!/usr/bin/env python3
"""Check generation, exact official inventory, and important IFC-SPF wire slots."""

import argparse
from collections import Counter
import importlib.util
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest

TOOLS = Path(__file__).resolve().parent
SCRIPT = TOOLS / "generate-ifc4x3-add2-wire.py"
CATALOG = TOOLS.parent / "schema" / "ifc4x3-add2-wire.json"
PIN = "f67c8762b13a099c28082061e6f16b9ef1284ceec34069792afc702725675860"

spec = importlib.util.spec_from_file_location("gen_ifc4x3_add2_wire", SCRIPT)
gen = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = gen
spec.loader.exec_module(gen)


class WireCatalogTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.official = cls.express.read_text(encoding="utf-8")
        cls.catalog = json.loads(CATALOG.read_bytes())
        cls.entities = cls.catalog["entities"]
        cls.types = cls.catalog["types"]

    def field(self, entity, name):
        return next(field for field in self.entities[entity]["fields"] if field["name"] == name)

    def test_exact_published_inventory_and_closed_graph(self):
        self.assertEqual(self.catalog["schema"], "IFC4X3_ADD2")
        self.assertEqual(self.catalog["source_sha256"], PIN)
        self.assertEqual(
            set(self.entities),
            set(re.findall(r"^ENTITY\s+(Ifc[A-Za-z0-9_]+)\b", self.official, re.M)),
        )
        self.assertEqual(
            set(self.types),
            set(re.findall(r"^TYPE\s+(Ifc[A-Za-z0-9_]+)\b", self.official, re.M)),
        )
        self.assertEqual(len(self.entities), 876)
        self.assertEqual(sum(entity["abstract"] for entity in self.entities.values()), 133)
        self.assertEqual(
            Counter(next(iter(value)) for value in self.types.values()),
            {"alias": 132, "enum": 243, "select": 61},
        )
        self.assertEqual(list(self.entities), sorted(self.entities))
        self.assertEqual(list(self.types), sorted(self.types))
        named = set(self.entities) | set(self.types)

        def visit(expr):
            if "named" in expr:
                self.assertIn(expr["named"], named)
            elif "scalar" in expr:
                self.assertIn(expr["scalar"], ("BINARY", "BOOLEAN", "INTEGER", "LOGICAL", "NUMBER", "REAL", "STRING"))
            else:
                aggregate = expr["aggregate"]
                self.assertIn(aggregate["kind"], ("ARRAY", "BAG", "LIST", "SET"))
                self.assertIsInstance(aggregate["lower"], int)
                self.assertTrue(aggregate["upper"] is None or aggregate["upper"] >= aggregate["lower"])
                if aggregate["kind"] == "SET":
                    self.assertTrue(aggregate["unique"])
                visit(aggregate["element"])

        for name, entity in self.entities.items():
            parent = entity["supertype"]
            seen = {name}
            field_names = [field["name"] for field in entity["fields"]]
            self.assertEqual(len(field_names), len(set(field_names)), name)
            if parent:
                inherited = [field["name"] for field in self.entities[parent]["fields"]]
                self.assertEqual(field_names[: len(inherited)], inherited, name)
            while parent:
                self.assertNotIn(parent, seen)
                seen.add(parent)
                parent = self.entities[parent]["supertype"]
            for field in entity["fields"]:
                visit(field["type"])

        for value in self.types.values():
            if "select" in value:
                self.assertTrue(set(value["select"]) <= named)
            if "alias" in value:
                visit(value["alias"])

    def test_inherited_order_optional_flags_and_derived_redeclarations(self):
        self.assertTrue(self.entities["IfcRoot"]["abstract"])
        self.assertFalse(self.entities["IfcWall"]["abstract"])
        self.assertEqual(self.entities["IfcWall"]["supertype"], "IfcBuiltElement")
        self.assertEqual(
            [x["name"] for x in self.entities["IfcWall"]["fields"]],
            ["GlobalId", "OwnerHistory", "Name", "Description", "ObjectType", "ObjectPlacement",
             "Representation", "Tag", "PredefinedType"],
        )
        self.assertEqual(
            self.field("IfcWall", "GlobalId"),
            {"name": "GlobalId", "optional": False, "derived": False,
             "type": {"named": "IfcGloballyUniqueId"}},
        )
        self.assertTrue(self.field("IfcWall", "ObjectPlacement")["optional"])
        self.assertEqual(
            self.field("IfcSIUnit", "Dimensions"),
            {"name": "Dimensions", "optional": False, "derived": True,
             "type": {"named": "IfcDimensionalExponents"}},
        )
        self.assertEqual(
            [field["name"] for field in self.entities["IfcSIUnit"]["fields"]],
            ["Dimensions", "UnitType", "Prefix", "Name"],
        )
        self.assertEqual(
            {name: [f["name"] for f in data["fields"] if f["derived"]]
             for name, data in self.entities.items() if any(f["derived"] for f in data["fields"])},
            {
                "IfcGeometricRepresentationSubContext": [
                    "CoordinateSpaceDimension", "Precision", "WorldCoordinateSystem", "TrueNorth",
                ],
                "IfcMirroredProfileDef": ["Operator"],
                "IfcOrientedEdge": ["EdgeStart", "EdgeEnd"],
                "IfcSIUnit": ["Dimensions"],
            },
        )
        self.assertTrue(self.field("IfcGeometricRepresentationSubContext", "Precision")["optional"])
        self.assertFalse(self.field("IfcGeometricRepresentationContext", "Precision")["derived"])
        # IfcBSplineCurve intrinsic Derive attrs and IfcRoot inverses are not SPF slots.
        self.assertNotIn("ControlPoints", [f["name"] for f in self.entities["IfcBSplineCurve"]["fields"]])
        self.assertNotIn("HasAssignments", [f["name"] for f in self.entities["IfcWall"]["fields"]])

    def test_nesting_cardinality_uniqueness_and_scalar_width(self):
        self.assertEqual(self.types["IfcBinary"], {"alias": {"scalar": "BINARY"}})
        self.assertEqual(self.types["IfcLogical"], {"alias": {"scalar": "LOGICAL"}})
        self.assertEqual(self.types["IfcGloballyUniqueId"], {"alias": {"scalar": "STRING", "width": 22, "fixed": True}})
        self.assertEqual(self.types["IfcLabel"], {"alias": {"scalar": "STRING", "width": 255}})
        self.assertEqual(self.types["IfcPositiveLengthMeasure"], {"alias": {"named": "IfcLengthMeasure"}})
        self.assertEqual(self.types["IfcValue"]["select"], ["IfcDerivedMeasureValue", "IfcMeasureValue", "IfcSimpleValue"])
        self.assertIn("IfcBinary", self.types["IfcSimpleValue"]["select"])
        self.assertEqual(self.types["IfcSpaceTypeEnum"]["enum"][:3], ["BERTH", "EXTERNAL", "GFA"])
        self.assertEqual(
            self.types["IfcComplexNumber"]["alias"]["aggregate"],
            {"kind": "ARRAY", "lower": 1, "upper": 2, "unique": False,
             "element_optional": False, "element": {"scalar": "REAL"}},
        )
        self.assertEqual(self.types["IfcArcIndex"]["alias"]["aggregate"]["upper"], 3)
        self.assertIsNone(self.types["IfcLineIndex"]["alias"]["aggregate"]["upper"])
        inside = self.field("IfcIndexedPolygonalFaceWithVoids", "InnerCoordIndices")["type"]["aggregate"]
        self.assertEqual((inside["kind"], inside["lower"], inside["upper"], inside["unique"]),
                         ("LIST", 1, None, False))
        self.assertEqual(
            inside["element"]["aggregate"],
            {"kind": "LIST", "lower": 3, "upper": None, "unique": True,
             "element_optional": False, "element": {"named": "IfcPositiveInteger"}},
        )
        set_of_units = self.field("IfcUnitAssignment", "Units")["type"]["aggregate"]
        self.assertEqual((set_of_units["kind"], set_of_units["lower"], set_of_units["unique"]),
                         ("SET", 1, True))
        # Unused parameter flags still round-trip in the declaration parser.
        optional = gen.source_type("ARRAY [2:5] OF OPTIONAL UNIQUE BINARY(31) FIXED")["aggregate"]
        self.assertTrue(optional["unique"] and optional["element_optional"])
        self.assertEqual(optional["element"], {"scalar": "BINARY", "width": 31, "fixed": True})
        self.assertFalse(gen.source_type("BAG [0:?] OF STRING")["aggregate"]["unique"])

    def test_cli_reproduces_bytes_and_check_does_not_overwrite(self):
        args = [sys.executable, str(SCRIPT), "--express", str(self.express)]
        released = CATALOG.read_bytes()
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / "new.json"
            result = subprocess.run([*args, "--out", str(output)], capture_output=True, check=True)
            self.assertIn(b"876 entities, 436 defined types", result.stdout)
            self.assertEqual(output.read_bytes(), released)
            subprocess.run([*args, "--out", str(output), "--check"], capture_output=True, check=True)
            output.write_bytes(b"edited")
            mismatch = subprocess.run([*args, "--out", str(output), "--check"], capture_output=True)
            self.assertEqual(mismatch.returncode, 1)
            self.assertIn(b"not the reproducible catalog", mismatch.stderr)
            self.assertEqual(output.read_bytes(), b"edited")
            forged = Path(temporary) / "IFC4X3_ADD2.exp"
            forged.write_text(self.official + "\n", encoding="utf-8")
            wrong_pin = subprocess.run(
                [sys.executable, str(SCRIPT), "--express", str(forged), "--out", str(output)],
                capture_output=True,
            )
            self.assertEqual(wrong_pin.returncode, 1)
            self.assertIn(PIN.encode(), wrong_pin.stderr)
            self.assertEqual(output.read_bytes(), b"edited")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--express", type=Path, required=True, help="published IFC4X3_ADD2.exp")
    options, remaining = cli.parse_known_args()
    WireCatalogTests.express = options.express.resolve()
    unittest.main(argv=[sys.argv[0], *remaining])
