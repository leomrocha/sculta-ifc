"""Independently read back the optional IFC4X3_ADD2 expansion catalog.

Run with an installed IfcOpenShell and an already compiled sculta-ifc binary.
The exporter and normal Rust checks do not require Python or IfcOpenShell.
"""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

import ifcopenshell
import ifcopenshell.validate


def write_case(folder, catalog):
    """Create one occurrence per class and one assigned type per mapped class."""
    objects = []
    ids = {}
    for number, (name, spec) in enumerate(catalog["occurrences"].items(), 1):
        ids[name] = f"{number:022d}"
        attrs = {
            label: entry["enum"][0]
            for label, entry in spec["attributes"].items()
            if entry["required"]
        }
        record = {"ifc_class": name, "id": ids[name], "name": name, "attributes": attrs}
        if spec.get("placement", {}).get("required"):
            record["placement"] = {"origin": [1.25, 2.5, 4.0]}
        objects.append(record)
    start = len(objects) + 1
    types = [
        {
            "ifc_class": name,
            "id": f"{number:022d}",
            "name": name,
            "occurrence_ids": [ids[spec["occurrence"]]],
        }
        for number, (name, spec) in enumerate(catalog["types"].items(), start)
    ]
    for row in types:
        predefined = catalog["types"][row["ifc_class"]].get("predefined_type") or {}
        if predefined.get("requiredInModelData"):
            row["predefined_type"] = predefined["enum"][0]
    doc = folder / "expanded.sculta"
    doc.write_text(
        'units("m")\n'
        '# sculta-ifc:begin v1\n'
        f'# {json.dumps({"objects": objects, "types": types}, ensure_ascii=True)}\n'
        '# sculta-ifc:end\n',
        encoding="utf-8",
    )
    return doc


def read_case(ifc_path, catalog):
    model = ifcopenshell.open(ifc_path)
    for section in ("occurrences", "types"):
        for name in catalog[section]:
            found = model.by_type(name, include_subtypes=False)
            if len(found) != 1:
                raise RuntimeError(f"{name}: expected one IFC instance, got {len(found)}")
    links = model.by_type("IfcRelDefinesByType")
    if len(links) != len(catalog["types"]):
        raise RuntimeError("The number of native IFC type assignments changed.")
    for link in links:
        type_class = link.RelatingType.is_a()
        expected = catalog["types"][type_class]["occurrence"]
        actual = [obj.is_a() for obj in link.RelatedObjects]
        if actual != [expected]:
            raise RuntimeError(f"{type_class}: expected [{expected}], got {actual}")
    logger = ifcopenshell.validate.json_logger()
    ifcopenshell.validate.validate(model, logger, express_rules=True)
    if logger.statements:
        raise RuntimeError("\n".join(str(s) for s in logger.statements))
    print(
        f"{len(catalog['occurrences'])} occurrence classes and "
        f"{len(catalog['types'])} assigned reusable type classes: "
        "zero IfcOpenShell schema and EXPRESS diagnostics."
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exporter", type=Path, required=True)
    args = parser.parse_args()
    exporter = args.exporter.resolve(strict=True)
    catalog_path = Path(__file__).resolve().parents[1] / "schema" / "wide-occurrences-v1.json"
    catalog = json.loads(catalog_path.read_text(encoding="utf-8"))
    with tempfile.TemporaryDirectory(prefix="sculta-expanded-readback-") as work:
        folder = Path(work)
        source = write_case(folder, catalog)
        output = folder / "expanded.ifc"
        subprocess.run(
            [exporter, "export", "--script", source, "--out", output],
            check=True,
        )
        read_case(output, catalog)


if __name__ == "__main__":
    main()
