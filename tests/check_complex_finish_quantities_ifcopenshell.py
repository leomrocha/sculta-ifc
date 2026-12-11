#!/usr/bin/env python3
"""Read back authored finish quantity groups and compare the prior raw route."""
import argparse
import hashlib
import json
from pathlib import Path
import re
from zipfile import ZipFile

import ifcopenshell as ifc
from check_combined_house_ifcopenshell import (
    IFC_METRES, PINNED_READER, SCENE_METRES, close, export, require, sha,
)
from check_house_coverings_ifcopenshell import express, metrics as covering_metrics

MARKER = "# sculta-ifc:begin v1\n"
UNIT_TAGS = {
    "m2": ("AREAUNIT", "SQUARE_METRE", None),
    "m3": ("VOLUMEUNIT", "CUBIC_METRE", None),
    "mm": ("LENGTHUNIT", "METRE", "MILLI"),
}
MEASURES = {
    "count": ("IfcQuantityCount", "CountValue"),
    "area": ("IfcQuantityArea", "AreaValue"),
    "volume": ("IfcQuantityVolume", "VolumeValue"),
    "length": ("IfcQuantityLength", "LengthValue"),
}


def guid(n):
    return f"0F{n:020d}"


def ref(alias):
    return {"ref": alias}


def raw(entity, key=None, **fields):
    return {"entity": entity, **({"key": key} if key else {}), "fields": fields}


def raw_quantities(m, length_units):
    records, used_units, type_sets = [], set(), {}

    def simple(quantity, key):
        entity, measure = MEASURES[quantity["kind"]]
        value = quantity["value"]
        fields = {"Name": quantity["name"], measure: value}
        if "formula" in quantity:
            fields["Formula"] = quantity["formula"]
        unit = quantity.get("unit")
        if unit is not None:
            unit_type, name, prefix = UNIT_TAGS[unit]
            alias = "unit-"+unit
            if unit not in used_units:
                records.append(raw("IfcSIUnit", alias, UnitType=unit_type, Name=name,
                                   **({"Prefix": prefix} if prefix else {})))
                used_units.add(unit)
            fields["Unit"] = ref(alias)
        elif quantity["kind"] == "length":
            fields[measure] *= SCENE_METRES[length_units] / IFC_METRES[length_units]
        records.append(raw(entity, key, **fields))
        return ref(key)

    for i, qtyset in enumerate(m.pop("quantities")):
        key = f"authored-qto-{i}"
        entries = [simple(q, f"{key}-simple-{j}") for j, q in enumerate(qtyset.get("quantities", []))]
        for j, group in enumerate(qtyset.get("complex_quantities", [])):
            alias = f"{key}-group-{j}"
            members = [simple(q, f"{alias}-member-{k}") for k, q in enumerate(group["quantities"])]
            info = {target: group[field] for field, target in (
                ("description", "Description"), ("quality", "Quality"), ("usage", "Usage"))
                if field in group}
            records.append(raw("IfcPhysicalComplexQuantity", alias, Name=group["name"],
                               Discrimination=group["discrimination"], HasQuantities=members, **info))
            entries.append(ref(alias))
        info = ({"MethodOfMeasurement": qtyset["method_of_measurement"]} if "method_of_measurement" in qtyset else {})
        records.append(raw("IfcElementQuantity", key, GlobalId=qtyset["id"],
                           Name=qtyset["name"], Quantities=entries, **info))
        for target in qtyset["object_ids"]:
            if target == guid(25):
                type_sets.setdefault(target, []).append(ref(key))
            else:
                records.append(raw("IfcRelDefinesByProperties", GlobalId=qtyset["relationship_id"],
                                   RelatedObjects=[ref(target)], RelatingPropertyDefinition=ref(key)))
    if type_sets:
        existing = m["types"].pop(0)
        require(existing["id"] == guid(25), "wrong raw type source")
        ty = "raw-covering-type"
        records.append(raw("IfcCoveringType", ty, GlobalId=existing["id"], Name=existing["name"],
                           PredefinedType=existing["predefined_type"], HasPropertySets=type_sets[existing["id"]]))
        records.append(raw("IfcRelDefinesByType", GlobalId=existing["relationship_id"],
                           RelatedObjects=[ref(g) for g in existing["occurrence_ids"]], RelatingType=ref(ty)))
        records.append(raw("IfcRelDeclares", RelatingContext=ref(guid(1)), RelatedDefinitions=[ref(ty)]))
    m["ifc_records"] = records


def render(source, form="mixed", lengths="m", want_raw=False, invalid=None):
    code, tail = source.split(MARKER)
    payload = tail.split("# sculta-ifc:end", 1)[0]
    m = json.loads("\n".join(line[2:] for line in payload.splitlines()))
    first = m["quantities"][0]["complex_quantities"][0]
    other = m["quantities"][0]["complex_quantities"][1]
    if form == "case-literal":
        first.update(discrimination="LayEr", quality="", usage="  keep  ")
        first["quantities"][1]["name"] = "surface"
    if form == "implicit":
        other["quantities"].append({"name": "Recorded finish strip", "kind": "length",
                                    "value": 1.25 if lengths == "ft" else .381/SCENE_METRES[lengths]})
    if form == "flat":
        m["quantities"].pop()
        m["quantities"][0].pop("complex_quantities")
    if form == "absent":
        m.pop("quantities")
    if invalid == "no-group-members":
        first["quantities"] = []
    if invalid == "empty-name":
        first["name"] = " "
    if invalid == "missing-discrimination":
        first.pop("discrimination")
    if invalid == "nested":
        first["complex_quantities"] = []
    if invalid == "duplicate-child":
        first["quantities"][1]["name"] = "Surface"
    if invalid == "duplicate-groups":
        other["name"] = first["name"]
    if invalid == "flat-group-same-name":
        other["name"] = "Panels"
    if invalid == "invalid-unit":
        first["quantities"][0]["unit"] = "kg"
    if invalid == "fractional-count":
        other["quantities"][0] = {"name":"Length count", "kind":"count", "value":1.5}
    if invalid == "empty-set":
        m["quantities"][0]["quantities"] = []
        m["quantities"][0]["complex_quantities"] = []
    if lengths != "m":
        scene = SCENE_METRES[lengths]
        code = code.replace('units("m")', f'units("{lengths}")')
        pattern = r"(?<![A-Za-z0-9_])(?:\d+(?:\.\d+)?|\.\d+)(?![A-Za-z0-9_])"
        code = "\n".join(re.sub(pattern, lambda a: f"{float(a[0])/scene:.17g}", line)
                         for line in code.splitlines()) + "\n"
        for item in m["objects"]:
            if "placement" in item:
                item["placement"]["origin"] = [v/scene for v in item["placement"]["origin"]]
        for stack in m["layer_assignments"]:
            for layer in stack["layers"]:
                layer["thickness"] /= scene
    if want_raw:
        raw_quantities(m, lengths)
    return code + MARKER + "# " + json.dumps(m, separators=(",", ":")) + "\n# sculta-ifc:end\n"


def quantity_metrics(model, dimensions, form):
    sets = model.by_type("IfcElementQuantity")
    groups = model.by_type("IfcPhysicalComplexQuantity")
    if form == "absent":
        require(not sets and not groups, "invented quantities")
        return {}
    g = lambda n: model.by_guid(guid(n))
    ids = {guid(40)} if form == "flat" else {guid(40), guid(42)}
    require({q.GlobalId for q in sets} == ids and len(sets) == len(ids), "changed quantity set identity")
    occ = g(40)
    require((occ.Name, occ.MethodOfMeasurement) == ("Authored finish measurements", "Fixture records only"),
            "changed quantity set name or method")
    edge = g(41)
    require(edge.is_a() == "IfcRelDefinesByProperties" and edge.RelatingPropertyDefinition == occ
            and tuple(edge.RelatedObjects) == (g(6),), "changed occurrence assignment")
    count = occ.Quantities[0]
    require(count.is_a() == "IfcQuantityCount" and count.Name == "Panels" and count.CountValue == 3
            and count.Unit is None, "changed authored count")
    result = {"occurrence_count": count.CountValue}
    if form == "flat":
        require(not groups and len(occ.Quantities) == 1, "invented quantity group")
        return result
    typ = g(42)
    require(len(groups) == 3 and tuple(g(25).HasPropertySets or ()) == (typ,), "changed direct type assignment")
    require(not any(p.RelatingPropertyDefinition == typ for p in model.by_type("IfcRelDefinesByProperties")),
            "invented occurrence relationship for type")
    require(typ.Name == "Authored type quantity group" and typ.MethodOfMeasurement is None,
            "changed type quantity set name or method")
    require([p.Name for p in occ.Quantities] == ["Panels", "Face layer", "Backing layer"]
            and [p.Name for p in typ.Quantities] == ["Catalogue dimensions"], "changed parent group membership")
    by_name = {group.Name: group for group in groups}
    expected = {
        "Face layer": ("Supplied grouping", "LayEr" if form == "case-literal" else "layer",
                       "" if form == "case-literal" else "sample",
                       "  keep  " if form == "case-literal" else "finish", [
            ("Surface", "IfcQuantityArea", "AreaValue", 8.25, "m2", "literal input"),
            ("surface" if form == "case-literal" else "Volume", "IfcQuantityVolume", "VolumeValue", 1.125, "m3", None),
        ]),
        "Backing layer": (None, "layer", None, None, [
            ("Surface", "IfcQuantityArea", "AreaValue", 7.5, "m2", None),
        ]),
        "Catalogue dimensions": (None, "profile", None, None, [
            ("Width", "IfcQuantityLength", "LengthValue", 200., "mm", None),
        ]),
    }
    if form == "implicit":
        expected["Backing layer"][4].append(("Recorded finish strip", "IfcQuantityLength", "LengthValue",
                                              .381/IFC_METRES[dimensions], None, None))
    for name, (description, discr, quality, usage, values) in expected.items():
        group = by_name[name]
        require((group.Description, group.Discrimination, group.Quality, group.Usage) == (description, discr, quality, usage),
                "changed group text")
        require([value.Name for value in group.HasQuantities] == [value[0] for value in values], "changed child membership")
        encoded = []
        for obj, (name_, cls, field, value, units, formula) in zip(group.HasQuantities, values):
            require(obj.is_a() == cls, "changed quantity type")
            close(getattr(obj, field), value, "changed authored value")
            require(obj.Formula == formula, "changed authored formula")
            if units:
                require(obj.Unit is not None and (obj.Unit.UnitType, obj.Unit.Name, obj.Unit.Prefix) == UNIT_TAGS[units],
                        "changed explicit unit")
            else:
                require(obj.Unit is None, "invented explicit unit")
            encoded.append({"name": name_, "quantity_type": cls, "value": getattr(obj, field),
                            "authored_unit": units, "formula": formula})
        result[name] = {"description": description, "discrimination": discr, "quality": quality,
                        "usage": usage, "members": encoded}
    return result


def normalized(model, path):
    authored = {guid(n) for n in (1, *range(2, 9), *range(15, 22), 25, 26, 29, 32, 33, 40, 41, 42)}
    text = re.sub(r"(FILE_NAME\('[^']*',)'[^']*'", r"\1'<UTC>'", path.read_text(), count=1)
    for obj in model.by_type("IfcRoot"):
        if obj.GlobalId not in authored:
            text = text.replace("'" + obj.GlobalId + "'", "'<GENERATED>'")
    return hashlib.sha256(text.encode()).hexdigest()


def mutants(source, out):
    out.mkdir()
    controls = {
        "lost-member": "changed child membership", "changed-discrimination": "changed group text",
        "lost-quality": "changed group text", "changed-description": "changed group text",
        "lost-unit": "changed explicit unit", "lost-type-set": "changed direct type assignment",
        "wrong-occurrence": "changed occurrence assignment", "changed-supplied-value": "changed authored value",
        "duplicate-group-name": "changed parent group membership",
    }
    results = {}
    for tag, why in controls.items():
        m = ifc.open(source)
        g = lambda n: m.by_guid(guid(n))
        face, back = (next(x for x in m.by_type("IfcPhysicalComplexQuantity") if x.Name == name)
                      for name in ("Face layer", "Backing layer"))
        if tag == "lost-member":
            face.HasQuantities = [face.HasQuantities[0]]
        if tag == "changed-discrimination":
            face.Discrimination = "assembly"
        if tag == "lost-quality":
            face.Quality = None
        if tag == "changed-description":
            face.Description = None
        if tag == "lost-unit":
            face.HasQuantities[0].Unit = None
        if tag == "lost-type-set":
            g(25).HasPropertySets = None
        if tag == "wrong-occurrence":
            g(41).RelatedObjects = [g(7)]
        if tag == "changed-supplied-value":
            face.HasQuantities[1].VolumeValue = 15.
        if tag == "duplicate-group-name":
            back.Name = face.Name
        dest = out/(tag+".ifc")
        m.write(dest)
        try:
            quantity_metrics(ifc.open(dest), "m", "mixed")
        except AssertionError as error:
            require(why in str(error), f"{tag}: {error}")
            results[tag] = {"ifc_sha256": sha(dest), "diagnostic": str(error)}
        else:
            raise AssertionError(f"missed modified IFC {tag}")
    return results


def refuse(exe, script, directory, must):
    directory.mkdir()
    source, dest = directory/"model.sculta", directory/"forbidden.ifc"
    source.write_text(script)
    failed = export(exe, source, dest)
    msg = failed.stderr.decode().strip()
    require(failed.returncode != 0 and not dest.exists() and must in msg, f"{directory.name}: {msg}")
    dest.write_text("existing output sentinel")
    second = export(exe, source, dest)
    require(second.returncode != 0 and second.stderr == failed.stderr and dest.read_text() == "existing output sentinel",
            f"changed existing destination: {directory.name}")
    dest.unlink()
    return {"input_sha256": sha(source), "diagnostic": msg, "fresh_output_absent": True,
            "existing_output_preserved": True}


def source_refs(archive):
    names = ("IfcPhysicalComplexQuantity", "IfcElementQuantity", "IfcPhysicalSimpleQuantity",
             "IfcUniqueQuantityNames", "IfcQuantityArea", "IfcQuantityLength", "IfcQuantityVolume",
             "IfcQuantityCount", "IfcRelDefinesByProperties", "IfcTypeObject")
    with ZipFile(archive) as z:
        return {name: hashlib.sha256(z.read("IFC4_3/HTML/lexical/" + name + ".htm")).hexdigest()
                for name in names}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exporter", "prior", "fixture", "archive", "out"):
        parser.add_argument("--"+name, type=Path, required=True)
    for name in ("sha256", "prior-sha256"):
        parser.add_argument("--"+name, required=True)
    a = parser.parse_args()
    require(ifc.version == PINNED_READER and sha(a.exporter) == a.sha256 and sha(a.prior) == a.prior_sha256,
            "wrong exact release or independent reader")
    a.out.mkdir()
    source = a.fixture.read_text()
    paired = {}
    for name, dims, form, new_raw, old_raw, stdin in [
        ("native-m", "m", "mixed", False, True, False), ("native-mm", "mm", "mixed", False, True, True),
        ("native-ft", "ft", "mixed", False, True, False), ("implicit-ft", "ft", "implicit", False, True, True),
        ("case-literal", "m", "case-literal", False, True, True), ("flat-exact", "m", "flat", False, False, True),
        ("raw-exact", "m", "mixed", True, True, False), ("no-quantities", "m", "absent", False, False, False),
    ]:
        d = a.out/name
        d.mkdir()
        (d/"prior").mkdir()
        results, spaces, inputs, files, models = [], [], [], [], []
        for exe, sub, want_raw in [(a.exporter, "", new_raw), (a.prior, "prior", old_raw)]:
            p = d/sub
            script, result = p/"model.sculta", p/"house.ifc"
            script.write_text(source if name == "native-m" and not sub else render(source, form, dims, want_raw))
            command = export(exe, script, result, stdin)
            require(command.returncode == 0 and result.is_file(), f"{name} {sub}: {command.stderr.decode()}")
            m = ifc.open(result)
            spaces.append(covering_metrics(m, dims, "modern"))
            results.append(quantity_metrics(m, dims, form))
            inputs.append(sha(script)); files.append(result); models.append(m)
            require(not express(m), f"{name} {sub}: IFC schema/EXPRESS finding")
        digests = [normalized(m, p) for m, p in zip(models, files)]
        identical = name in ("flat-exact", "raw-exact", "no-quantities")
        require(spaces[0] == spaces[1] and results[0] == results[1] and (not identical or digests[0] == digests[1]),
                f"{name}: unrelated geometry, assignments, materials or quantities changed")
        paired[name] = {"input_sha256": inputs[0], "prior_input_sha256": inputs[1], "ifc_sha256": sha(files[0]),
                        "prior_ifc_sha256": sha(files[1]), "normalized_ifc_sha256": digests[0],
                        "prior_normalized_ifc_sha256": digests[1], "wire_unchanged_required": identical,
                        "quantities": results[0], "house": spaces[0], "express_findings": [0, 0]}
        print(name, "passed", flush=True)
    rejected_path = a.out/"rejected"
    rejected_path.mkdir()
    bad = {
        "no-group-members": "needs at least one member", "empty-name": "complex_quantities[0].name",
        "missing-discrimination": "missing field `discrimination`", "nested": "unknown field `complex_quantities`",
        "duplicate-child": "duplicate quantity name 'Surface'", "duplicate-groups": "duplicate quantity name 'Face layer'",
        "flat-group-same-name": "duplicate quantity name 'Panels'", "invalid-unit": "complex_quantities[0].quantities[0].unit",
        "fractional-count": "requires an integer count", "empty-set": "needs at least one simple quantity or group",
    }
    refusals = {name: refuse(a.exporter, render(source, invalid=name), rejected_path/name, diagnostic)
                for name, diagnostic in bad.items()}
    contrast = refuse(a.prior, source, a.out/"prior-rejection", "unknown field `complex_quantities`")
    changed = mutants(a.out/"native-m"/"house.ifc", a.out/"mutations")
    require(sha(a.exporter) == a.sha256 and sha(a.prior) == a.prior_sha256, "ELF pin changed")
    result = {"qualified": True, "reader": ifc.version, "candidate_sha256": a.sha256,
              "prior_sha256": a.prior_sha256, "fixture_sha256": sha(a.fixture), "official_archive_sha256": sha(a.archive),
              "official_sources": source_refs(a.archive), "paired": paired, "actual_ifc_mutations": changed,
              "prior_rejection": contrast, "rejected": refusals}
    (a.out/"report.json").write_text(json.dumps(result, indent=2, sort_keys=True) + "\n")
    print(f"{len(paired)} paired models; {len(changed)} IFC mutations; {len(refusals)} atomic input refusals")


if __name__ == "__main__":
    main()
