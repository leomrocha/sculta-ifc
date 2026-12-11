#!/usr/bin/env python3
"""Compare authored FurnitureType against prior raw IFC and the same room geometry."""
import argparse
import hashlib
import json
from pathlib import Path
import re
from zipfile import ZipFile

import ifcopenshell as ifc
import ifcopenshell.validate
from ifcopenshell.util import placement, unit
import numpy as np

from check_combined_house_ifcopenshell import (
    IFC_METRES, PINNED_READER, SCENE_METRES, close, export, mesh, require, sha,
)

MARKER = "# sculta-ifc:begin v1\n"
PRODUCTS = {2: "IfcBuilding", 3: "IfcBuildingStorey", 4: "IfcSpace", 5: "IfcFurniture",
            6: "IfcFurniture", 7: "IfcFurniture", 8: "IfcFurniture"}
SHAPES = {4: ((2., 2., 0.), (4., 4., 2.5), 0), 5: ((.875, 1.25, 0.), (.5, .375, .75), 90),
          6: ((1.75, 1.25, 0.), (.5, .375, .75), 0), 7: ((2.25, 2.25, 0.), (.75, .625, .375), 0),
          8: ((.75, 2.75, 0.), (.375, .75, .875), 0)}
TYPES = {25: ("Reading chair type", "FACTORY", "CHAIR", None, [5, 6]),
         27: ("Table construction type", "SITE", None, None, [7]),
         29: ("Unassigned example type", "NOTDEFINED", "USERDEFINED", "Example fixture subtype", [])}


def guid(n):
    return f"{'0g' if n == 6 else '0G'}{(5 if n == 6 else n):020d}"


def by_num(rows, n):
    return next(row for row in rows if row["id"] == guid(n))


def raw_record(item):
    fields = {"GlobalId": item["id"], "Name": item["name"],
              "AssemblyPlace": item["attributes"]["AssemblyPlace"]}
    for native, raw in [("predefined_type", "PredefinedType"), ("element_type", "ElementType")]:
        if native in item:
            fields[raw] = item[native]
    return {"key": "type-" + item["id"], "entity": "IfcFurnitureType", "fields": fields}


def raw_assignment(target, members, relid):
    return {"entity": "IfcRelDefinesByType", "fields": {
        "GlobalId": relid, "RelatingType": {"ref": target},
        "RelatedObjects": [{"ref": member} for member in members],
    }}


def parse(source):
    code, tail = source.split(MARKER)
    before = tail.split("# sculta-ifc:end", 1)[0]
    return code, json.loads("\n".join(line[2:] for line in before.splitlines()))


def render(source, lengths="m", form="native", invalid=None):
    code, m = parse(source)
    raw = m["ifc_records"]
    if form == "native-null":
        m["types"][1]["predefined_type"] = None
    if form == "mixed":
        table = m["types"][1]
        raw.append(raw_assignment(table["id"], table.pop("occurrence_ids"), table.pop("relationship_id")))
    if form in ("raw", "raw-null"):
        if form == "raw-null":
            m["types"][1]["predefined_type"] = None
        stored = m.pop("types")
        for item in stored:
            record = raw_record(item)
            raw.append(record)
            if item.get("occurrence_ids"):
                raw.append(raw_assignment(record["key"], item["occurrence_ids"], item["relationship_id"]))
        raw.append({"entity": "IfcRelDeclares", "fields": {
            "RelatingContext": {"ref": guid(1)},
            "RelatedDefinitions": [{"ref": "type-" + item["id"]} for item in stored],
        }})
    if form == "standalone":
        m.pop("types")
    if invalid == "missing-assembly":
        m["types"][0].pop("attributes")
    if invalid == "null-assembly":
        m["types"][0]["attributes"]["AssemblyPlace"] = None
    if invalid == "unknown-assembly":
        m["types"][0]["attributes"]["AssemblyPlace"] = "SHOP"
    if invalid == "wrong-occurrence":
        m["types"][0]["occurrence_ids"] = [guid(4)]
    if invalid == "native-double-enum":
        m["types"][1]["predefined_type"] = "NOTDEFINED"
    if invalid == "raw-double-enum":
        next(row for row in raw if row.get("key") == "type-" + guid(27))["fields"]["PredefinedType"] = "TABLE"
    if invalid == "raw-native-double-enum":
        m["types"][1]["predefined_type"] = "TABLE"
    if invalid == "wrong-raw-type":
        raw.extend([
            {"key": "wrong-class", "entity": "IfcBeamType",
             "fields": {"GlobalId": guid(34), "Name": "Wrong type", "PredefinedType": "BEAM"}},
            raw_assignment("wrong-class", [guid(8)], guid(35)),
        ])
    if invalid == "mixed-duplicate":
        raw.append(raw_assignment(guid(25), [guid(6)], guid(35)))
    if invalid == "custom-without-label":
        m["types"][2].pop("element_type")

    if lengths != "m":
        scene, wire = SCENE_METRES[lengths], IFC_METRES[lengths]
        code = code.replace('units("m")', f'units("{lengths}")')
        numeric = r"(?<![A-Za-z0-9_])(?:\d+(?:\.\d+)?|\.\d+)(?![A-Za-z0-9_])"
        code = "\n".join(re.sub(numeric, lambda m: f"{float(m[0])/scene:.17g}", line)
                         if not line.startswith("#") else line for line in code.splitlines()) + "\n"
        for item in m["objects"]:
            item["placement"]["origin"] = [v / scene for v in item["placement"]["origin"]]
        for record in raw:
            if record["entity"] == "IfcCartesianPoint":
                record["fields"]["Coordinates"] = [v / wire for v in record["fields"]["Coordinates"]]
            for field in ("XDim", "YDim", "Depth"):
                if field in record["fields"]:
                    record["fields"][field] /= wire
    return code + MARKER + "# " + json.dumps(m, separators=(",", ":")) + "\n# sculta-ifc:end\n"


def express(model):
    log = ifcopenshell.validate.json_logger()
    ifcopenshell.validate.validate(model, log, express_rules=True)
    return log.statements


def metrics(model, lengths, typed, geometry=True):
    require(model.schema_identifier == "IFC4X3_ADD2", "wrong schema")
    roots = {item.GlobalId: item for item in model.by_type("IfcRoot")}
    require(len(roots) == len(model.by_type("IfcRoot")), "duplicate root GUID")
    g = lambda n: roots.get(guid(n))
    require({x.GlobalId: x.is_a() for x in model.by_type("IfcProduct")}
            == {guid(n): c for n, c in PRODUCTS.items()}, "added, dropped or retyped product")
    require(g(1).is_a() == "IfcProject", "project changed")
    for rel, parent, child in [(15, 1, 2), (16, 2, 3), (17, 3, 4)]:
        row = g(rel)
        require(row.is_a() == "IfcRelAggregates" and row.RelatingObject == g(parent)
                and tuple(row.RelatedObjects) == (g(child),), "changed spatial aggregation")
    contains = g(18)
    require(contains.is_a() == "IfcRelContainedInSpatialStructure" and contains.RelatingStructure == g(4)
            and set(contains.RelatedElements) == {g(n) for n in range(5, 9)},
            "changed room containment")
    require(len(model.by_type("IfcRelContainedInSpatialStructure")) == 1, "invented containment")
    require(not model.by_type("IfcRepresentationMap"), "invented representation map")
    require(not model.by_type("IfcRelConnectsElements"), "invented element connection")
    require(len(model.by_type("IfcMaterial")) == 1, "changed material count")
    material = g(32)
    require(material.is_a() == "IfcRelAssociatesMaterial"
            and tuple(material.RelatedObjects) == (g(8),)
            and material.RelatingMaterial.Name == "Recorded sample material", "changed material assignment")
    occurrence_enums = {5: None, 6: None, 7: "TABLE", 8: "SHELF"}
    for n, expected in occurrence_enums.items():
        require(g(n).PredefinedType == expected, "changed occurrence enum")
    require({n: g(n).Tag for n in range(5, 9)}
            == {5: "A-1", 6: "A-2", 7: "T-1", 8: "S-1"}, "changed authored tags")

    type_bindings = {}
    types = model.by_type("IfcFurnitureType")
    all_types = model.by_type("IfcElementType")
    bindings = model.by_type("IfcRelDefinesByType")
    declarations = model.by_type("IfcRelDeclares")
    declared_types = [set(d.RelatedDefinitions) for d in declarations if any(
        item.is_a("IfcFurnitureType") for item in d.RelatedDefinitions)]
    if typed:
        require({x.GlobalId for x in types} == {guid(n) for n in TYPES} and len(all_types) == len(TYPES),
                "added or dropped type")
        require({x.GlobalId for x in bindings} == {guid(26), guid(28)}, "wrong type relationship set")
        require(declared_types == [set(types)], "changed type declaration")
        for n, (name, assembly, classification, user_value, items) in TYPES.items():
            ty = g(n)
            require(ty.Name == name and ty.AssemblyPlace == assembly, "changed type name or assembly place")
            require(ty.PredefinedType == classification and ty.ElementType == user_value,
                    "changed optional type classification")
            require(ty.RepresentationMaps is None, "invented type map")
            if items:
                rel = g(n + 1)
                require(rel.RelatingType == ty and set(rel.RelatedObjects) == {g(i) for i in items},
                        "changed type relationship content")
                require(all(tuple(g(i).IsTypedBy) == (rel,) for i in items), "extra or lost member type")
            type_bindings[guid(n)] = {"assembly_place": assembly, "type_enum": classification,
                                      "element_type": user_value, "member_ids": [guid(i) for i in items]}
        require(not g(8).IsTypedBy and not g(29).Types, "invented standalone or unassigned type binding")
    else:
        require(not all_types and not bindings and not declared_types, "invented furniture type without authored types")

    scale = unit.calculate_unit_scale(model)
    close(scale, IFC_METRES[lengths], "changed IFC unit")
    shape_report = {}
    for n, (center, dims, orientation) in SHAPES.items():
        obj = g(n)
        reps = {r.RepresentationIdentifier: r for r in obj.Representation.Representations}
        require(set(reps) == ({"Body", "Reference"} if n == 7 else {"Body"}), "changed Body or Reference")
        require(reps["Body"].RepresentationType == "Tessellation", "changed furniture Body representation")
        mat = placement.get_local_placement(obj.ObjectPlacement)
        want_origin = (0, 0, 0) if n == 4 else center
        close(mat[:3, 3] * scale, want_origin, "changed occurrence origin")
        angle = np.deg2rad(orientation)
        close(mat[:3, :3], [[np.cos(angle), -np.sin(angle), 0], [np.sin(angle), np.cos(angle), 0], [0, 0, 1]],
              "changed occurrence orientation")
        if geometry:
            verts, faces, vol = mesh(obj, True)
            close(vol, np.prod(dims), "changed Body volume")
            lo = [center[0]-dims[0]/2, center[1]-dims[1]/2, center[2]]
            hi = [center[0]+dims[0]/2, center[1]+dims[1]/2, center[2]+dims[2]]
            bounds = [verts.min(axis=0).tolist(), verts.max(axis=0).tolist()]
            close(bounds, [lo, hi], "changed Body bounds")
            shape_report[guid(n)] = {"volume_m3": vol, "bounds_m": bounds,
                                     "sha256": hashlib.sha256(verts.tobytes()+faces.tobytes()).hexdigest()}
        if n == 7:
            ref = reps["Reference"]
            require(ref.RepresentationType == "SweptSolid" and len(ref.Items) == 1, "changed Reference")
            solid = ref.Items[0]
            profile = solid.SweptArea
            require(solid.is_a() == "IfcExtrudedAreaSolid" and profile.is_a() == "IfcRectangleProfileDef"
                    and profile.ProfileType == "AREA" and profile.ProfileName == "Table section", "changed table profile")
            close(np.array([profile.XDim, profile.YDim, solid.Depth]) * scale, dims, "changed table profile dimensions")
            if geometry:
                _, _, volume = mesh(solid)
                close(volume, np.prod(dims), "changed table Reference volume")
                shape_report[guid(n)]["reference_volume_m3"] = volume
    require(len(model.by_type("IfcRectangleProfileDef")) == 1, "changed Reference profile count")
    return {"units_metres": scale, "types": type_bindings, "occurrence_enum": occurrence_enums, "shapes": shape_report}


def normalized_step(model, path):
    authored = {guid(n) for n in (1, *PRODUCTS, 15, 16, 17, 18, 25, 26, 27, 28, 29, 32)}
    text = re.sub(r"(FILE_NAME\('[^']*',)'[^']*'", r"\1'<UTC>'", path.read_text(), count=1)
    for item in model.by_type("IfcRoot"):
        if item.GlobalId not in authored:
            text = text.replace("'" + item.GlobalId + "'", "'<GENERATED>'")
    return hashlib.sha256(text.encode()).hexdigest()


def mutants(original, out):
    out.mkdir()
    controls = {
        "changed-assembly": "changed type name or assembly place",
        "forced-type-default": "changed optional type classification",
        "missing-member": "changed type relationship content",
        "wrong-type-endpoint": "changed type relationship content",
        "moved-table": "changed occurrence origin",
        "lost-reference": "changed Body or Reference",
        "lost-standalone-enum": "changed occurrence enum",
        "wrong-container": "changed room containment",
    }
    result = {}
    for tag, text in controls.items():
        m = ifc.open(original)
        g = lambda n: m.by_guid(guid(n))
        if tag == "changed-assembly":
            g(25).AssemblyPlace = "SITE"
        if tag == "forced-type-default":
            g(27).PredefinedType = "NOTDEFINED"
        if tag == "missing-member":
            g(26).RelatedObjects = [g(5)]
        if tag == "wrong-type-endpoint":
            g(28).RelatingType = g(25)
        if tag == "moved-table":
            loc = g(7).ObjectPlacement.RelativePlacement.Location
            x, y, z = loc.Coordinates
            loc.Coordinates = [x+.125, y, z]
        if tag == "lost-reference":
            rep = g(7).Representation
            rep.Representations = [r for r in rep.Representations if r.RepresentationIdentifier != "Reference"]
        if tag == "lost-standalone-enum":
            g(8).PredefinedType = None
        if tag == "wrong-container":
            g(18).RelatingStructure = g(3)
        dest = out / (tag + ".ifc")
        m.write(dest)
        try:
            metrics(ifc.open(dest), "m", True, False)
        except AssertionError as error:
            require(text in str(error), f"{tag}: {error}")
            result[tag] = {"ifc_sha256": sha(dest), "diagnostic": str(error)}
        else:
            raise AssertionError(f"reader test missed IFC mutation: {tag}")
    return result


def refusal(exe, text, directory, request, diagnostic):
    directory.mkdir()
    src, dest = directory/"model.sculta", directory/"forbidden.ifc"
    src.write_text(text)
    result = export(exe, src, dest)
    message = result.stderr.decode().strip()
    require(result.returncode != 0 and not dest.exists() and diagnostic in message, f"{request}: {message}")
    dest.write_text("existing output sentinel")
    repeat = export(exe, src, dest)
    require(repeat.returncode != 0 and repeat.stderr == result.stderr
            and dest.read_text() == "existing output sentinel", f"changed existing destination: {request}")
    dest.unlink()
    return {"source_sha256": sha(src), "diagnostic": message,
            "fresh_output_absent": True, "existing_output_preserved": True}


def b71_contrasts(a, source):
    out = a.out/"prior-invalid"
    out.mkdir()
    missing = refusal(a.prior, source, out/"missing-native", "B71 native type", "unsupported reusable IFC type 'IfcFurnitureType'")
    path = out/"wrong-raw"
    path.mkdir()
    src, dest = path/"model.sculta", path/"room.ifc"
    src.write_text(render(source, form="raw", invalid="wrong-raw-type"))
    result = export(a.prior, src, dest)
    require(result.returncode == 0 and dest.is_file(), "could not reproduce B71 wrong raw target")
    log = express(ifc.open(dest))
    findings = [(row.get("attribute"), row.get("message", "").splitlines()[0]) for row in log]
    require(len(findings) == 1 and findings[0][0] == "IfcFurniture.CorrectTypeAssigned",
            f"unexpected B71 invalid IFC EXPRESS results: {findings}")
    return {"unsupported_native": missing, "wrong_raw_target": {"source_sha256": sha(src), "ifc_sha256": sha(dest),
            "express_findings": findings}}


def official(path):
    names = ("IfcFurnitureType", "IfcFurniture", "IfcFurnitureTypeEnum", "IfcAssemblyPlaceEnum", "IfcFurnishingElementType")
    with ZipFile(path) as archive:
        return {name: hashlib.sha256(archive.read("IFC4_3/HTML/lexical/" + name + ".htm")).hexdigest()
                for name in names}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exporter", "prior", "fixture", "archive", "out"):
        parser.add_argument("--"+name, type=Path, required=True)
    parser.add_argument("--sha256", required=True)
    parser.add_argument("--prior-sha256", required=True)
    a = parser.parse_args()
    require(ifc.version == PINNED_READER, "wrong independent reader")
    require(sha(a.exporter) == a.sha256 and sha(a.prior) == a.prior_sha256, "incorrect exact ELF")
    a.out.mkdir()
    source = a.fixture.read_text()
    paired = {}
    for label, lengths, new_form, old_form, stdin in [
        ("native-metre", "m", "native", "raw", False),
        ("native-millimetre", "mm", "native", "raw", True),
        ("native-foot", "ft", "native", "raw", False),
        ("native-null", "m", "native-null", "raw-null", True),
        ("mixed", "m", "mixed", "raw", True),
        ("raw-unchanged", "m", "raw-null", "raw-null", True),
        ("standalone-unchanged", "m", "standalone", "standalone", False),
    ]:
        d = a.out / label
        d.mkdir()
        (d/"prior").mkdir()
        current_in, prior_in = d/"model.sculta", d/"prior"/"model.sculta"
        current_in.write_text(source if label == "native-metre" else render(source, lengths, new_form))
        prior_in.write_text(render(source, lengths, old_form))
        files = [d/"room.ifc", d/"prior"/"room.ifc"]
        for exe, src, dst in zip((a.exporter, a.prior), (current_in, prior_in), files):
            run = export(exe, src, dst, stdin)
            require(run.returncode == 0 and dst.is_file(), f"{label} {dst}: {run.stderr.decode()}")
        current, previous = [ifc.open(x) for x in files]
        results = [metrics(model, lengths, new_form != "standalone") for model in (current, previous)]
        require(results[0] == results[1], f"{label}: different geometry, units, identities or authored types")
        findings = [express(model) for model in (current, previous)]
        require(not any(findings), f"{label}: schema/EXPRESS findings: {findings}")
        unchanged = label in ("raw-unchanged", "standalone-unchanged")
        proofs = [normalized_step(model, path) for model, path in zip((current, previous), files)]
        if unchanged:
            require(proofs[0] == proofs[1], f"{label}: STEP changed")
        paired[label] = {"source_sha256": sha(current_in), "prior_source_sha256": sha(prior_in),
                         "ifc_sha256": sha(files[0]), "prior_ifc_sha256": sha(files[1]),
                         "normalized_ifc_sha256": proofs[0], "prior_normalized_ifc_sha256": proofs[1],
                         "unchanged_step_required": unchanged, "readback": results[0],
                         "express_findings": [0, 0]}
        print(label, "passed", flush=True)

    rejected = {}
    out = a.out/"rejected"
    out.mkdir()
    for key, form, diagnostic in [
        ("missing-assembly", "native", "attributes.AssemblyPlace: required"),
        ("null-assembly", "native", "attributes.AssemblyPlace: required"),
        ("unknown-assembly", "native", "invalid attributes.AssemblyPlace 'SHOP'"),
        ("wrong-occurrence", "native", "expected IfcFurniture"),
        ("native-double-enum", "native", "that defines PredefinedType"),
        ("raw-double-enum", "raw", "that defines PredefinedType"),
        ("raw-native-double-enum", "mixed", "that defines PredefinedType"),
        ("wrong-raw-type", "raw", "expected IfcFurnitureType"),
        ("mixed-duplicate", "native", "already has a type"),
        ("custom-without-label", "native", "element_type"),
    ]:
        rejected[key] = refusal(a.exporter, render(source, form=form, invalid=key), out/key, key, diagnostic)
    changes = mutants(a.out/"native-metre"/"room.ifc", a.out/"mutations")
    contrasts = b71_contrasts(a, source)
    require(sha(a.exporter) == a.sha256 and sha(a.prior) == a.prior_sha256, "ELF pin changed during proof")
    report = {"qualified": True, "reader": ifc.version, "candidate_sha256": a.sha256,
              "prior_sha256": a.prior_sha256, "fixture_sha256": sha(a.fixture), "official_archive_sha256": sha(a.archive),
              "official_sources": official(a.archive), "paired": paired, "actual_ifc_mutations": changes,
              "prior_contrasts": contrasts, "rejected": rejected}
    (a.out/"report.json").write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
    print(f"{len(paired)} paired models; {len(changes)} mutated IFC files; {len(rejected)} atomic input refusals")


if __name__ == "__main__":
    main()
