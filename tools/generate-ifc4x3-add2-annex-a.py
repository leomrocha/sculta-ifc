#!/usr/bin/env python3
"""Index the pinned IFC4X3_ADD2 Annex A PSD/QTO assets without copying prose.

Only Python's standard library is needed. No network access. The catalog is for
discovery: it is not an IFC project validator and has no physical default values.
"""

import argparse
from collections import Counter
import hashlib
from io import BytesIO
import json
from pathlib import Path
import re
import sys
from xml.etree import ElementTree as ET
from zipfile import BadZipFile, ZipFile

RELEASE = "IFC 4.3.2.0"
SCHEMA = "IFC4X3_ADD2"
COMMIT = "afb4ed40e086a702f907ac03b96d9f0c8f9d548c"
SOURCE_URL = "https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/"
ARCHIVE_URL = (
    "https://raw.githubusercontent.com/buildingSMART/Standards-builds/"
    f"{COMMIT}/IFC/RELEASE/IFC4_3/IFC4.3.2.0.zip"
)
ARCHIVE_NAME = "IFC4.3.2.0.zip"
ARCHIVE_SHA256 = "4b21cb2f18deb458357d80a6659dce060d4a6af49dfc6181c134fa5552e1e5e1"
ANNEX_MEMBER = "IFC4_3/HTML/annex-a-psd.zip"
ANNEX_SHA256 = "0e2f4c117cc9439bba23f44600c0e1a97bf248eeffc05376fcc5e03dd6d9d8e3"
EXPRESS_MEMBER = "IFC4_3/HTML/IFC4X3_ADD2.exp"
EXPRESS_SHA256 = "f67c8762b13a099c28082061e6f16b9ef1284ceec34069792afc702725675860"
SCHEMA_DIR = Path(__file__).resolve().parents[1] / "schema"
DEFAULT_WIRE = SCHEMA_DIR / "ifc4x3-add2-wire.json"
DEFAULT_OUT = SCHEMA_DIR / "ifc4x3-add2-annex-a.json"

PROPERTY_FORMS = {
    # XML member form: (exact native record, XML children in source order).
    "TypePropertySingleValue": ("IfcPropertySingleValue", ("DataType",)),
    "TypePropertyListValue": ("IfcPropertyListValue", ("ListValue",)),
    "TypePropertyBoundedValue": ("IfcPropertyBoundedValue", ("DataType",)),
    "TypePropertyEnumeratedValue": ("IfcPropertyEnumeratedValue", ("EnumList",)),
    "TypePropertyTableValue": ("IfcPropertyTableValue", ("Expression", "DefiningValue", "DefinedValue")),
    "TypePropertyReferenceValue": ("IfcPropertyReferenceValue", ()),
}

QUANTITY_FORMS = {
    # QTO kind: (exact native record, exact measure slot name).
    "Q_LENGTH": ("IfcQuantityLength", "LengthValue"),
    "Q_AREA": ("IfcQuantityArea", "AreaValue"),
    "Q_VOLUME": ("IfcQuantityVolume", "VolumeValue"),
    "Q_WEIGHT": ("IfcQuantityWeight", "WeightValue"),
    "Q_TIME": ("IfcQuantityTime", "TimeValue"),
    "Q_COUNT": ("IfcQuantityCount", "CountValue"),
    "Q_NUMBER": ("IfcQuantityNumber", "NumberValue"),
}
IDENTIFIER = re.compile(r"[A-Za-z][A-Za-z0-9_]*")


class CatalogError(ValueError):
    """Unexpected material in the published archive or the IFC wire catalog."""


def need(test, message):
    if not test:
        raise CatalogError(message)


def digest(payload):
    return hashlib.sha256(payload).hexdigest()


def verify_pin(payload, expected, label):
    actual = digest(payload)
    need(actual == expected, f"{label}: expected SHA-256 {expected}; got {actual}")


def named(text, label):
    need(text is not None and IDENTIFIER.fullmatch(text), f"{label}: missing or invalid formal name")
    return text


def single_child(parent, name, label):
    found = parent.findall(name)
    need(len(found) == 1, f"{label}: expected one {name}; found {len(found)}")
    return found[0]


def names_are_unique(names, label):
    need(len(names) == len(set(names)), f"{label}: repeated member or name")


class Wire:
    def __init__(self, value):
        need(value.get("schema") == SCHEMA, "wire catalog has the wrong schema")
        need(value.get("source_sha256") == EXPRESS_SHA256, "wire catalog has the wrong EXPRESS source pin")
        self.entities = value["entities"]
        self.types = value["types"]

    def is_subtype(self, actual, expected):
        visited = set()
        while actual is not None:
            need(actual not in visited, f"cycle in wire catalog subtype chain at {actual}")
            need(actual in self.entities, f"unknown IFC entity {actual}")
            if actual == expected:
                return True
            visited.add(actual)
            actual = self.entities[actual]["supertype"]
        return False

    def select_options(self, name, visiting=frozenset()):
        need(name not in visiting, f"cycle in wire catalog select {name}")
        for value in self.types[name]["select"]:
            if "select" in self.types.get(value, {}):
                yield from self.select_options(value, visiting | {name})
            else:
                yield value

    def field(self, entity, attr):
        fields = [f for f in self.entities[entity]["fields"] if f["name"] == attr]
        need(len(fields) == 1, f"wire {entity}.{attr}: expected one field")
        return fields[0]

    def applicability(self, token, template):
        entity, separator, predefined = token.partition("/")
        need(entity in self.entities, f"{template}: unknown applicable entity {entity}")
        if separator:
            enum = self.field(entity, "PredefinedType")["type"]["named"]
            need(predefined in self.types[enum]["enum"], f"{template}: invalid applicability qualifier {token}")


def definition(batch, name):
    return single_child(batch, name, batch.tag).text


def property_member(node, location, wire, value_names, ref_names, enumerations):
    name = named(definition(node, "Name"), location)
    at = f"{location}.{name}"
    shape = list(single_child(node, "PropertyType", at))
    need(len(shape) == 1, f"{at}: expected exactly one formal property shape")
    shape = shape[0]
    form = shape.tag
    need(form in PROPERTY_FORMS, f"{at}: unexpected property form {form}")
    entity, children = PROPERTY_FORMS[form]
    need(tuple(c.tag for c in shape) == children, f"{at}: unrecognized {form} child shape")
    need(wire.is_subtype(entity, "IfcSimpleProperty"), f"{at}: unexpected IFC property entity {entity}")
    row = {"name": name, "form": form, "entity": entity}

    def value_type(container, label):
        element = single_child(container, "DataType", label)
        value = named(element.get("type"), label)
        need(value in value_names, f"{label}: {value} is outside IfcValue")
        return value

    if form == "TypePropertyReferenceValue":
        value = named(shape.get("reftype"), at)
        need(any(wire.is_subtype(value, base) for base in ref_names),
             f"{at}: {value} is outside IfcObjectReferenceSelect")
        row["reference_type"] = value
    elif form == "TypePropertyEnumeratedValue":
        enum = single_child(shape, "EnumList", at)
        enum_name = named(enum.get("name"), at)
        need(len(enum) and all(choice.tag == "EnumItem" and choice.text is not None for choice in enum),
             f"{at}: missing/malformed enumeration members")
        values = [choice.text for choice in enum]
        names_are_unique(values, at)
        previous = enumerations.setdefault(enum_name, values)
        need(previous == values, f"{at}: conflicting ordered enumeration {enum_name}")
        row["enum_name"] = enum_name
    elif form == "TypePropertyTableValue":
        expression = single_child(shape, "Expression", at)
        need(not (expression.text or "").strip(), f"{at}: unhandled authored XML table expression")
        row["defining_type"] = value_type(single_child(shape, "DefiningValue", at), at + " defining column")
        row["defined_type"] = value_type(single_child(shape, "DefinedValue", at), at + " defined column")
    else:
        container = single_child(shape, "ListValue", at) if form == "TypePropertyListValue" else shape
        row["value_type"] = value_type(container, at)
    return row


def quantity_member(node, location, wire, express):
    name = named(definition(node, "Name"), location)
    form = named(definition(node, "QtoType"), f"{location}.{name}")
    need(form in QUANTITY_FORMS, f"{location}.{name}: unknown QTO kind {form}")
    entity, measure = QUANTITY_FORMS[form]
    need(wire.is_subtype(entity, "IfcPhysicalSimpleQuantity"), f"unexpected quantity entity {entity}")
    value_type = wire.field(entity, measure)["type"]["named"]
    row = {"name": name, "form": form, "entity": entity, "value_type": value_type}

    # The Annex QTO XML has no units. Only surface the named-unit kind already
    # required by the formal entity WHERE clause, never a project/default unit.
    match = re.search(rf"(?ms)^ENTITY {entity}\b(.*?)^END_ENTITY\s*;", express)
    need(match, f"missing formal quantity definition for {entity}")
    body = match[1]
    units = re.findall(r"\.Unit\.UnitType\s*=\s*IfcUnitEnum\.([A-Z]+)", body)
    need(len(units) <= 1, f"ambiguous formal unit kind for {entity}")
    if units:
        need(units[0] in wire.types["IfcUnitEnum"]["enum"], f"unknown formal unit kind {units[0]}")
        row["unit_type"] = units[0]
    return row


def collect_catalog(packed, wire_json):
    verify_pin(packed, ARCHIVE_SHA256, ARCHIVE_NAME)
    with ZipFile(BytesIO(packed)) as archive:
        annex_bytes = archive.read(ANNEX_MEMBER)
        express_bytes = archive.read(EXPRESS_MEMBER)
        archive_members = set(archive.namelist())
    verify_pin(annex_bytes, ANNEX_SHA256, ANNEX_MEMBER)
    verify_pin(express_bytes, EXPRESS_SHA256, EXPRESS_MEMBER)
    express = express_bytes.decode("utf-8")
    wire = Wire(wire_json)
    value_names = set(wire.select_options("IfcValue"))
    ref_names = set(wire.select_options("IfcObjectReferenceSelect"))
    legal_kinds = set(wire.types["IfcPropertySetTemplateTypeEnum"]["enum"])
    legal_qto_forms = set(wire.types["IfcSimplePropertyTemplateTypeEnum"]["enum"])
    need(set(QUANTITY_FORMS) <= legal_qto_forms, "QTO kinds differ from formal template kinds")

    templates = {}
    enumerations = {}
    groups = Counter()
    prop_counts = Counter()
    quantity_counts = Counter()
    template_counts = Counter()
    with ZipFile(BytesIO(annex_bytes)) as annex:
        names_are_unique(annex.namelist(), ANNEX_MEMBER)
        for member in sorted(annex.namelist()):
            need(member.endswith(".xml") and "/" not in member and "\\" not in member,
                 f"unexpected XML member: {member}")
            payload = annex.read(member)
            root = ET.fromstring(payload)
            name = named(definition(root, "Name"), member)
            version = single_child(root, "IfcVersion", member).get("version")
            need(version == SCHEMA and member == f"{name}.xml", f"{member}: mismatched IFC release or name")
            kinds = {"PropertySetDef": "property_set", "QtoSetDef": "quantity_set"}
            need(root.tag in kinds, f"{member}: unexpected XML root {root.tag}")
            kind = kinds[root.tag]
            pset = kind == "property_set"
            template_type = named(root.get("templatetype"), member)
            need(template_type in legal_kinds and template_type.startswith("PSET_" if pset else "QTO_"),
                 f"{member}: invalid template type {template_type}")
            classes = single_child(root, "ApplicableClasses", member)
            need(len(classes) and all(c.tag == "ClassName" and c.text for c in classes),
                 f"{member}: invalid or missing applicable classes")
            applies_to = [c.text for c in classes]
            for token in applies_to:
                wire.applicability(token, name)
            raw_applicability = definition(root, "ApplicableTypeValue")
            need(raw_applicability == ",".join(applies_to),
                 f"{member}: applicable classes differ from ApplicableTypeValue")
            owners, child_name = ("PropertyDefs", "PropertyDef") if pset else ("QtoDefs", "QtoDef")
            children = single_child(root, owners, member)
            need(len(children) and all(child.tag == child_name for child in children),
                 f"{member}: missing or unexpected member definitions")
            if pset:
                members = [property_member(c, name, wire, value_names, ref_names, enumerations) for c in children]
                prop_counts.update(c["form"] for c in members)
            else:
                members = [quantity_member(c, name, wire, express) for c in children]
                quantity_counts.update(c["form"] for c in members)
            names_are_unique([c["name"] for c in members], member)
            need(name not in templates, f"duplicate template name {name}")
            need(f"IFC4_3/HTML/lexical/{name}.htm" in archive_members,
                 f"{member}: released lexical page not found")
            templates[name] = {
                "kind": kind, "template_type": template_type,
                "applies_to": applies_to, "applicable_type_value": raw_applicability,
                "source": {"member": member, "sha256": digest(payload), "url": f"{SOURCE_URL}lexical/{name}.htm"},
                "members": members,
            }
            groups[kind] += 1
            template_counts[template_type] += 1

    return {
        "schema": SCHEMA, "release": RELEASE,
        "source": {
            "publisher_commit": COMMIT,
            "release_archive": {"filename": ARCHIVE_NAME, "sha256": ARCHIVE_SHA256, "url": ARCHIVE_URL},
            "annex_archive": {"member": ANNEX_MEMBER, "sha256": ANNEX_SHA256, "url": f"{SOURCE_URL}annex-a-psd.zip"},
            "express_sha256": EXPRESS_SHA256,
        },
        "counts": {
            "property_sets": groups["property_set"], "quantity_sets": groups["quantity_set"],
            "properties": sum(prop_counts.values()), "quantities": sum(quantity_counts.values()),
            "enumerations": len(enumerations), "templates_by_type": dict(sorted(template_counts.items())),
            "properties_by_form": dict(sorted(prop_counts.items())), "quantities_by_form": dict(sorted(quantity_counts.items())),
        },
        "templates": dict(sorted(templates.items())), "enumerations": dict(sorted(enumerations.items())),
    }


def render(catalog):
    # One line per template or enumeration; stable in source/order reviews.
    def value(item):
        return json.dumps(item, separators=(",", ":"), ensure_ascii=True, allow_nan=False)

    def declarations(group):
        return ",\n".join(f"    {value(key)}: {value(item)}" for key, item in group.items())

    return (
        "{\n"
        + "".join(f"  {value(key)}: {value(catalog[key])},\n"
                  for key in ("schema", "release", "source", "counts"))
        + '  "templates": {\n' + declarations(catalog["templates"]) + "\n  },\n"
        + '  "enumerations": {\n' + declarations(catalog["enumerations"]) + "\n  }\n}\n"
    ).encode("ascii")


def main(argv=None):
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--archive", required=True, type=Path, help="published IFC4.3.2.0.zip")
    cli.add_argument("--wire", default=DEFAULT_WIRE, type=Path, help="pinned IFC4X3_ADD2 wire catalog")
    cli.add_argument("--out", default=DEFAULT_OUT, type=Path, help="generated discovery catalog path")
    cli.add_argument("--check", action="store_true", help="compare only; never modify the catalog")
    options = cli.parse_args(argv)
    try:
        catalog = collect_catalog(options.archive.read_bytes(), json.loads(options.wire.read_bytes()))
        expected = render(catalog)
        if options.check:
            need(options.out.read_bytes() == expected, f"{options.out} is not the reproducible catalog")
        else:
            options.out.write_bytes(expected)
    except (OSError, ValueError, BadZipFile, KeyError, ET.ParseError) as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1
    counts = catalog["counts"]
    print(f"{SCHEMA}: {counts['property_sets']} Psets, {counts['quantity_sets']} QTO sets, "
          f"{counts['properties']} properties, {counts['quantities']} quantities, "
          f"{counts['enumerations']} enumerations; {len(expected)} bytes, SHA-256 {digest(expected)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
