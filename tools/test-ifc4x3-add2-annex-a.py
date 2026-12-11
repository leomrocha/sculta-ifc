#!/usr/bin/env python3
"""Check the Annex A index against the released XML, without importing its generator."""

import argparse
from collections import Counter
import hashlib
from io import BytesIO
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from xml.etree import ElementTree
from zipfile import ZipFile

DIR = Path(__file__).resolve().parent
SCHEMA = DIR.parent / "schema"
SCRIPT = DIR / "generate-ifc4x3-add2-annex-a.py"
CATALOG = SCHEMA / "ifc4x3-add2-annex-a.json"
WIRE = SCHEMA / "ifc4x3-add2-wire.json"
RELEASE_PIN = "4b21cb2f18deb458357d80a6659dce060d4a6af49dfc6181c134fa5552e1e5e1"
ANNEX_PIN = "0e2f4c117cc9439bba23f44600c0e1a97bf248eeffc05376fcc5e03dd6d9d8e3"
EXPRESS_PIN = "f67c8762b13a099c28082061e6f16b9ef1284ceec34069792afc702725675860"
ANNEX_PATH = "IFC4_3/HTML/annex-a-psd.zip"
EXPRESS_PATH = "IFC4_3/HTML/IFC4X3_ADD2.exp"
LEXICAL_URL = "https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/"


class AnnexTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.catalog = json.loads(CATALOG.read_bytes())
        cls.wire = json.loads(WIRE.read_bytes())
        cls.catalog_rows = cls.catalog["templates"]
        with ZipFile(cls.archive) as source:
            cls.annex_bytes = source.read(ANNEX_PATH)
            cls.exp = source.read(EXPRESS_PATH)
            cls.release_members = set(source.namelist())
        with ZipFile(BytesIO(cls.annex_bytes)) as annex:
            cls.xml = {path: annex.read(path) for path in annex.namelist()}

    def member(self, template, name):
        return next(row for row in self.catalog_rows[template]["members"] if row["name"] == name)

    def test_exact_published_inventory_provenance_and_member_order(self):
        actual = self.catalog
        self.assertEqual(actual["schema"], "IFC4X3_ADD2")
        self.assertEqual(actual["release"], "IFC 4.3.2.0")
        self.assertEqual(actual["source"]["release_archive"]["sha256"], RELEASE_PIN)
        self.assertEqual(hashlib.sha256(self.archive.read_bytes()).hexdigest(), RELEASE_PIN)
        self.assertEqual(actual["source"]["annex_archive"]["member"], ANNEX_PATH)
        self.assertEqual(actual["source"]["annex_archive"]["sha256"], ANNEX_PIN)
        self.assertEqual(hashlib.sha256(self.annex_bytes).hexdigest(), ANNEX_PIN)
        self.assertEqual(actual["source"]["express_sha256"], EXPRESS_PIN)
        self.assertEqual(hashlib.sha256(self.exp).hexdigest(), EXPRESS_PIN)
        self.assertEqual(set(self.catalog_rows), {n.removesuffix(".xml") for n in self.xml})
        self.assertEqual(len(self.xml), 760)
        self.assertEqual(list(self.catalog_rows), sorted(self.catalog_rows))
        self.assertEqual(list(actual["enumerations"]), sorted(actual["enumerations"]))

        kinds, groups, props, quantities, enum_lists = Counter(), Counter(), Counter(), Counter(), {}
        for file, payload in self.xml.items():
            root = ElementTree.fromstring(payload)
            name = root.findtext("Name")
            row = self.catalog_rows[name]
            path = f"IFC4_3/HTML/lexical/{name}.htm"
            self.assertIn(path, self.release_members)
            self.assertEqual(row["source"], {
                "member": file, "sha256": hashlib.sha256(payload).hexdigest(),
                "url": LEXICAL_URL + f"{name}.htm",
            })
            self.assertEqual(root.find("IfcVersion").get("version"), actual["schema"])
            self.assertEqual(row["template_type"], root.get("templatetype"))
            groups[row["template_type"]] += 1
            applicable = [t.text for t in root.findall("ApplicableClasses/ClassName")]
            self.assertEqual(row["applies_to"], applicable)
            self.assertEqual(row["applicable_type_value"], root.findtext("ApplicableTypeValue"))
            self.assertEqual(set(row), {"source", "kind", "template_type", "applies_to", "applicable_type_value", "members"})
            is_property = root.tag == "PropertySetDef"
            self.assertEqual(row["kind"], "property_set" if is_property else "quantity_set")
            kinds[row["kind"]] += 1
            members = root.findall("PropertyDefs/PropertyDef" if is_property else "QtoDefs/QtoDef")
            self.assertEqual([x["name"] for x in row["members"]], [x.findtext("Name") for x in members])
            for indexed, original in zip(row["members"], members):
                if not is_property:
                    formal = original.findtext("QtoType")
                    self.assertEqual(indexed["form"], formal)
                    quantities[formal] += 1
                    continue
                node, = list(original.find("PropertyType"))
                props[node.tag] += 1
                self.assertEqual(indexed["form"], node.tag)
                shape = {"name", "form", "entity"}
                if node.tag == "TypePropertyEnumeratedValue":
                    original_enum = node.find("EnumList")
                    ident = original_enum.get("name")
                    options = [p.text for p in original_enum.findall("EnumItem")]
                    self.assertEqual(indexed["enum_name"], ident)
                    self.assertEqual(enum_lists.setdefault(ident, options), options)
                    shape.add("enum_name")
                elif node.tag == "TypePropertyReferenceValue":
                    self.assertEqual(indexed["reference_type"], node.get("reftype"))
                    shape.add("reference_type")
                elif node.tag == "TypePropertyTableValue":
                    self.assertEqual(indexed["defining_type"], node.find("DefiningValue/DataType").get("type"))
                    self.assertEqual(indexed["defined_type"], node.find("DefinedValue/DataType").get("type"))
                    shape |= {"defining_type", "defined_type"}
                else:
                    dt, = node.findall(".//DataType")
                    self.assertEqual(indexed["value_type"], dt.get("type"))
                    shape.add("value_type")
                self.assertEqual(set(indexed), shape)

        counts = actual["counts"]
        self.assertEqual((counts["property_sets"], counts["quantity_sets"]), (645, 115))
        self.assertEqual(kinds, {"property_set": 645, "quantity_set": 115})
        self.assertEqual((counts["properties"], counts["quantities"], counts["enumerations"]), (3_642, 346, 347))
        self.assertEqual(counts["templates_by_type"], groups)
        self.assertEqual(counts["properties_by_form"], props)
        self.assertEqual(counts["quantities_by_form"], quantities)
        self.assertEqual(actual["enumerations"], enum_lists)

    def test_exact_table_enum_reference_and_qto_examples(self):
        self.assertEqual(
            self.catalog_rows["Pset_ElementKinematics"]["applies_to"], ["IfcElement", "IfcElementType"]
        )
        self.assertEqual(self.member("Pset_ElementKinematics", "LinearPath"), {
            "name": "LinearPath", "form": "TypePropertyTableValue",
            "entity": "IfcPropertyTableValue", "defining_type": "IfcTimeMeasure",
            "defined_type": "IfcLengthMeasure",
        })
        wall = self.catalog_rows["Pset_WallCommon"]
        self.assertEqual(wall["template_type"], "PSET_TYPEDRIVENOVERRIDE")
        self.assertEqual(wall["applies_to"], ["IfcWall", "IfcWallType"])
        self.assertEqual(self.member("Pset_WallCommon", "Status"), {
            "name": "Status", "form": "TypePropertyEnumeratedValue",
            "entity": "IfcPropertyEnumeratedValue", "enum_name": "PEnum_ElementStatus",
        })
        self.assertEqual(self.catalog["enumerations"]["PEnum_ElementStatus"],
                         ["DEMOLISH", "EXISTING", "NEW", "TEMPORARY", "OTHER", "NOTKNOWN", "UNSET"])
        precast = "Pset_PrecastConcreteElementGeneral"
        self.assertTrue({"IfcWall", "IfcWallType", "IfcSlab", "IfcSlabType"} <= set(self.catalog_rows[precast]["applies_to"]))
        self.assertEqual(self.member(precast, "SupportDuringTransportDocReference"), {
            "name": "SupportDuringTransportDocReference", "form": "TypePropertyReferenceValue",
            "entity": "IfcPropertyReferenceValue", "reference_type": "IfcExternalReference",
        })
        self.assertEqual(self.catalog_rows["Pset_SlabTypeTrackSlab"]["applies_to"],
                         ["IfcSlab/TRACKSLAB", "IfcSlabType/TRACKSLAB"])
        slab = self.catalog_rows["Qto_SlabBaseQuantities"]
        self.assertEqual(slab["template_type"], "QTO_TYPEDRIVENOVERRIDE")
        self.assertEqual(slab["applies_to"], ["IfcSlab", "IfcSlabType"])
        self.assertEqual([item["name"] for item in slab["members"]], [
            "Width", "Length", "Depth", "Perimeter", "GrossArea", "NetArea",
            "GrossVolume", "NetVolume", "GrossWeight", "NetWeight",
        ])
        self.assertEqual(self.member("Qto_SlabBaseQuantities", "GrossWeight"), {
            "name": "GrossWeight", "form": "Q_WEIGHT", "entity": "IfcQuantityWeight",
            "value_type": "IfcMassMeasure", "unit_type": "MASSUNIT",
        })
        self.assertEqual(self.member("Qto_SlabBaseQuantities", "GrossArea")["unit_type"], "AREAUNIT")
        self.assertEqual(self.member("Qto_SlabBaseQuantities", "GrossVolume")["unit_type"], "VOLUMEUNIT")
        self.assertEqual(self.member("Qto_SlabBaseQuantities", "Width")["unit_type"], "LENGTHUNIT")
        count = self.member("Qto_DistributionBoardBaseQuantities", "NumberOfCircuits")
        self.assertNotIn("unit_type", count)
        self.assertEqual(count["value_type"], "IfcCountMeasure")
        self.assertEqual(self.member("Qto_LaborResourceBaseQuantities", "StandardWork")["unit_type"], "TIMEUNIT")

    def test_full_catalog_wire_cross_references(self):
        types, entities = self.wire["types"], self.wire["entities"]

        def closure(type_name):
            for variant in types.get(type_name, {}).get("select", []):
                if "select" in types.get(variant, {}):
                    yield from closure(variant)
                else:
                    yield variant

        def lineage(entity):
            while entity is not None:
                yield entity
                entity = entities[entity]["supertype"]

        values = set(closure("IfcValue"))
        references = set(closure("IfcObjectReferenceSelect"))
        qualifiers = 0
        qad = {
            "Q_TIME": ("IfcQuantityTime", "IfcTimeMeasure", "TIMEUNIT"),
            "Q_LENGTH": ("IfcQuantityLength", "IfcLengthMeasure", "LENGTHUNIT"),
            "Q_AREA": ("IfcQuantityArea", "IfcAreaMeasure", "AREAUNIT"),
            "Q_VOLUME": ("IfcQuantityVolume", "IfcVolumeMeasure", "VOLUMEUNIT"),
            "Q_WEIGHT": ("IfcQuantityWeight", "IfcMassMeasure", "MASSUNIT"),
            "Q_COUNT": ("IfcQuantityCount", "IfcCountMeasure", None),
        }
        for name, template in self.catalog_rows.items():
            self.assertIn(template["template_type"], types["IfcPropertySetTemplateTypeEnum"]["enum"])
            for token in template["applies_to"]:
                cls, *predefined = token.split("/")
                self.assertIn(cls, entities)
                if predefined:
                    val, = predefined
                    field, = [f for f in entities[cls]["fields"] if f["name"] == "PredefinedType"]
                    self.assertIn(val, types[field["type"]["named"]]["enum"])
                    qualifiers += 1
            for member in template["members"]:
                self.assertIn(member["entity"], entities)
                if template["kind"] == "quantity_set":
                    self.assertEqual((member["entity"], member["value_type"], member.get("unit_type")),
                                     qad[member["form"]])
                    self.assertIn("IfcPhysicalSimpleQuantity", lineage(member["entity"]))
                else:
                    self.assertIn("IfcSimpleProperty", lineage(member["entity"]))
                if "reference_type" in member:
                    self.assertTrue(set(lineage(member["reference_type"])) & references, name)
                for key in ("value_type", "defining_type", "defined_type"):
                    if key in member:
                        self.assertIn(member[key], values, name)
        self.assertEqual(qualifiers, 704)

    def test_reproducibility_and_fail_closed_sources(self):
        args = [sys.executable, str(SCRIPT), "--archive", str(self.archive)]
        with tempfile.TemporaryDirectory() as working:
            out = Path(working) / "catalog.json"
            original = CATALOG.read_bytes()
            subprocess.run([*args, "--out", str(out)], check=True, capture_output=True)
            self.assertEqual(out.read_bytes(), original)
            subprocess.run([*args, "--out", str(out), "--check"], check=True, capture_output=True)
            out.write_bytes(b"untouched")
            mismatch = subprocess.run([*args, "--out", str(out), "--check"], capture_output=True)
            self.assertEqual(mismatch.returncode, 1)
            self.assertIn(b"not the reproducible catalog", mismatch.stderr)
            forged = Path(working) / "invalid.zip"
            forged.write_bytes(self.annex_bytes)
            bad = subprocess.run([*args, "--archive", str(forged), "--out", str(out)], capture_output=True)
            self.assertEqual(bad.returncode, 1)
            self.assertIn(RELEASE_PIN.encode(), bad.stderr)
            bad_wire = Path(working) / "wire.json"
            wire = json.loads(WIRE.read_bytes())
            wire["types"]["IfcSlabTypeEnum"]["enum"].remove("TRACKSLAB")
            bad_wire.write_text(json.dumps(wire), encoding="utf-8")
            wrong_enum = subprocess.run([*args, "--out", str(out), "--wire", str(bad_wire)], capture_output=True)
            self.assertEqual(wrong_enum.returncode, 1)
            self.assertIn(b"invalid applicability qualifier", wrong_enum.stderr)
            self.assertEqual(out.read_bytes(), b"untouched")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--archive", required=True, type=Path, help="published IFC4.3.2.0.zip")
    options, remaining = cli.parse_known_args()
    AnnexTests.archive = options.archive.resolve()
    unittest.main(argv=[sys.argv[0], *remaining])
