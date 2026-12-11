#!/usr/bin/env python3
"""Read authored IFC coverings, compare exact prior output, and qualify refusals."""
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
PRODUCTS = {2: "IfcBuilding", 3: "IfcBuildingStorey", 4: "IfcSpace", 5: "IfcWall",
            6: "IfcCovering", 7: "IfcCovering", 8: "IfcCovering"}
FRAME = {2: ([12, 8, 0], None, 0), 3: ([0, 0, 0], 2, 0), 4: ([0, 0, 0], 3, 0),
         5: ([0, 0, 0], 3, 0), 6: ([2, -.25, 0], 5, 90), 7: ([2, 2, 2.5], 4, 0)}
BOUNDS = {4: ([0, 0, 0], [4, 4, 2.5]), 5: ([0, -.25, 0], [4, 0, 2.5]),
          6: ([0, -.375, 0], [4, -.25, 2.5]), 7: ([0, 0, 2.5], [4, 4, 2.625])}
MATERIALS = {"Recorded face material", "Recorded backing material"}


def guid(number):
    return f"0F{number:020d}"


def type_binding(product, target, rel):
    return {"entity": "IfcRelDefinesByType", "fields": {
        "GlobalId": guid(rel), "RelatedObjects": [{"ref": guid(product)}], "RelatingType": {"ref": target},
    }}


def render(source, lengths="m", form="modern"):
    code, tail = source.split(MARKER)
    payload = tail.split("# sculta-ifc:end", 1)[0]
    m = json.loads("\n".join(line[2:] for line in payload.splitlines()))
    if form == "untyped":
        m.pop("types")
    if form == "explicit-notdefined":
        m["types"][0]["predefined_type"] = "NOTDEFINED"
    if form in ("missing-type-enum", "null-type-enum", "invalid-type-enum", "custom-without-label"):
        if form == "missing-type-enum":
            m["types"][0].pop("predefined_type")
        if form == "null-type-enum":
            m["types"][0]["predefined_type"] = None
        if form == "invalid-type-enum":
            m["types"][0]["predefined_type"] = "PLASTER"
        if form == "custom-without-label":
            m["types"][1].pop("element_type")
    if form == "second-native-enum":
        m["objects"][4]["predefined_type"] = "ROOFING"
    if form == "wrong-native-occurrence":
        m["types"][0]["occurrence_ids"] = [guid(5)]
    if form in ("raw-typed", "explicit-legacy", "wrong-raw-type", "second-raw-enum"):
        right = form != "wrong-raw-type"
        m["ifc_records"] = [
            {"key": "trim-type", "entity": "IfcCoveringType" if right else "IfcBeamType", "fields": {
                "GlobalId": guid(28), "Name": "Authored trim stock" if right else "Wrong stock",
                "PredefinedType": "SKIRTINGBOARD" if right else "BEAM",
            }},
            type_binding(8, "trim-type", 30),
        ]
        if form == "second-raw-enum":
            m["objects"][6]["predefined_type"] = "MOLDING"
    if form == "duplicate-type":
        m["ifc_records"] = [type_binding(6, guid(25), 30)]
    if form == "explicit-legacy":
        m["ifc_records"].extend([
            {"entity": "IfcRelCoversSpaces", "fields": {
                "GlobalId": guid(35), "RelatingSpace": {"ref": guid(4)}, "RelatedCoverings": [{"ref": guid(8)}],
            }},
            {"entity": "IfcRelCoversBldgElements", "fields": {
                "GlobalId": guid(36), "RelatingBuildingElement": {"ref": guid(5)},
                "RelatedCoverings": [{"ref": guid(8)}],
            }},
        ])
    if lengths != "m":
        scene = SCENE_METRES[lengths]
        code = code.replace('units("m")', f'units("{lengths}")')
        pattern = r"(?<![A-Za-z0-9_])(?:\d+(?:\.\d+)?|\.\d+)(?![A-Za-z0-9_])"
        code = "\n".join(re.sub(pattern, lambda a: f"{float(a[0])/scene:.17g}", line)
                         for line in code.splitlines()) + "\n"
        for obj in m["objects"]:
            if "placement" in obj:
                obj["placement"]["origin"] = [value / scene for value in obj["placement"]["origin"]]
        for stack in m["layer_assignments"]:
            for layer in stack["layers"]:
                layer["thickness"] /= scene
    return code + MARKER + "# " + json.dumps(m, separators=(",", ":")) + "\n# sculta-ifc:end\n"


def express(model):
    log = ifcopenshell.validate.json_logger()
    ifcopenshell.validate.validate(model, log, express_rules=True)
    return [{"path": row.get("attribute"), "reason": row.get("message", "").splitlines()[0]}
            for row in log.statements]


def metrics(model, lengths, form, geometry=True):
    require(model.schema_identifier == "IFC4X3_ADD2", "wrong IFC schema")
    roots = {item.GlobalId: item for item in model.by_type("IfcRoot")}
    require(len(roots) == len(model.by_type("IfcRoot")), "duplicate GlobalId")
    g = lambda n: roots.get(guid(n))
    require({x.GlobalId: x.is_a() for x in model.by_type("IfcProduct")}
            == {guid(n): c for n, c in PRODUCTS.items()}, "added, dropped or retyped product")
    for rel, parent, child in [(15, 1, 2), (16, 2, 3), (17, 3, 4), (20, 5, 6)]:
        row = g(rel)
        require(row is not None and row.is_a() == "IfcRelAggregates" and row.RelatingObject == g(parent)
                and tuple(row.RelatedObjects) == (g(child),), "changed authored decomposition")
    require(len(model.by_type("IfcRelAggregates")) == 4, "added decomposition")
    for rel, parent, child in [(18, 4, 7), (19, 3, 5)]:
        row = g(rel)
        require(row is not None and row.is_a() == "IfcRelContainedInSpatialStructure" and row.RelatingStructure == g(parent)
                and tuple(row.RelatedElements) == (g(child),), "changed authored containment")
    require(len(model.by_type("IfcRelContainedInSpatialStructure")) == 2, "added containment")
    link = g(21)
    require(link is not None and link.is_a() == "IfcRelReferencedInSpatialStructure" and link.RelatingStructure == g(4)
            and tuple(link.RelatedElements) == (g(6),), "changed room reference")
    require(len(model.by_type("IfcRelReferencedInSpatialStructure")) == 1, "added room reference")
    for kind, number, field, target in [
        ("IfcRelCoversSpaces", 35, "RelatingSpace", 4),
        ("IfcRelCoversBldgElements", 36, "RelatingBuildingElement", 5),
    ]:
        legacy = model.by_type(kind)
        if form == "explicit-legacy":
            require(tuple(legacy) == (g(number),) and getattr(legacy[0], field) == g(target)
                    and tuple(legacy[0].RelatedCoverings) == (g(8),), "lost explicit legacy relation")
        else:
            require(not legacy, "invented legacy relation")
    require(not model.by_type("IfcRelVoidsElement") and not model.by_type("IfcOpeningElement"), "invented cut")
    require(not model.by_type("IfcMaterialLayerSetUsage"), "invented positioned layer use")
    require({row.Name for row in model.by_type("IfcMaterial")} == MATERIALS, "changed material definitions")
    stack, single = g(32), g(33)
    require(stack.is_a() == "IfcRelAssociatesMaterial" and tuple(stack.RelatedObjects) == (g(6),),
            "changed stack assignment")
    require(single.is_a() == "IfcRelAssociatesMaterial" and tuple(single.RelatedObjects) == (g(7),)
            and single.RelatingMaterial.Name == "Recorded face material", "changed ceiling material")
    layers = stack.RelatingMaterial
    require(layers.is_a() == "IfcMaterialLayerSet" and layers.LayerSetName == "Cladding stack",
            "changed authored layer set")
    require([layer.Material.Name for layer in layers.MaterialLayers]
            == ["Recorded face material", "Recorded backing material"], "changed layer order")
    scale = unit.calculate_unit_scale(model)
    close(scale, IFC_METRES[lengths], "changed IFC unit")
    close([layer.LayerThickness * scale for layer in layers.MaterialLayers], [.0625, .0625], "changed layer thickness")
    require(g(8).ObjectPlacement is None and g(8).Representation is None, "invented trim geometry or placement")
    require([g(n).PredefinedType for n in (6, 7, 8)] == [None, "CEILING", None], "changed occurrence enum")
    require([g(n).Tag for n in (6, 7, 8)] == ["CL-1", "CE-1", None], "changed authored tags")

    type_report = {}
    types = model.by_type("IfcElementType")
    relationships = model.by_type("IfcRelDefinesByType")
    typed_trim = form in ("raw-typed", "explicit-legacy")
    if form == "untyped":
        require(not types and not relationships, "invented type assignment")
    else:
        expected = {25: ("Panel type", "NOTDEFINED" if form == "explicit-notdefined" else "CLADDING", None, 26, 6),
                    29: ("Unassigned example finish", "USERDEFINED", "Sample wall finish", None, None)}
        if typed_trim:
            expected[28] = ("Authored trim stock", "SKIRTINGBOARD", None, 30, 8)
        require({item.GlobalId for item in types} == {guid(n) for n in expected}, "changed type identities")
        require({item.GlobalId for item in relationships} == {guid(26), *([guid(30)] if typed_trim else [])},
                "changed type relation identities")
        for n, (name, value, custom, rel, product) in expected.items():
            ty = g(n)
            require(ty.is_a() == "IfcCoveringType" and ty.Name == name and ty.PredefinedType == value
                    and ty.ElementType == custom, "changed authored type enum or label")
            require(ty.RepresentationMaps is None, "invented type map")
            if rel is None:
                require(not ty.Types, "assigned standalone type")
            else:
                edge = g(rel)
                require(edge.RelatingType == ty and tuple(edge.RelatedObjects) == (g(product),)
                        and tuple(g(product).IsTypedBy) == (edge,), "changed authored type members")
            type_report[guid(n)] = {"enum": ty.PredefinedType, "authored_member": guid(product) if product else None}
    require(not g(7).IsTypedBy and (typed_trim or not g(8).IsTypedBy), "invented standalone type")
    geometry_report = {}
    for n, (origin, parent, rotation) in FRAME.items():
        obj = g(n)
        local = obj.ObjectPlacement
        require(local.PlacementRelTo == (g(parent).ObjectPlacement if parent else None), "changed placement owner")
        mat = placement.get_local_placement(local)
        close(mat[:3, 3] * scale, origin, "changed world placement")
        radians = np.deg2rad(rotation)
        close(mat[:3, :3], [[np.cos(radians), -np.sin(radians), 0],
                           [np.sin(radians), np.cos(radians), 0], [0, 0, 1]], "changed world orientation")
        if n in BOUNDS:
            reps = obj.Representation.Representations
            require(len(reps) == 1 and reps[0].RepresentationIdentifier == "Body"
                    and reps[0].RepresentationType == "Tessellation", "changed Body representation")
            if geometry:
                vs, fs, volume = mesh(obj, True)
                bounds = [vs.min(axis=0).tolist(), vs.max(axis=0).tolist()]
                close(bounds, BOUNDS[n], "changed world bounds")
                close(volume, np.prod(np.subtract(BOUNDS[n][1], BOUNDS[n][0])), "changed Body volume")
                geometry_report[guid(n)] = {"bounds_m": bounds, "volume_m3": volume,
                                            "mesh_sha256": hashlib.sha256(vs.tobytes()+fs.tobytes()).hexdigest()}
    return {"types": type_report, "geometry": geometry_report, "layers": [x.Material.Name for x in layers.MaterialLayers],
            "length_unit_metres": scale, "legacy_count": 2 if form == "explicit-legacy" else 0}


def normalized_step(model, path):
    authored_ids = {guid(n) for n in (1, *PRODUCTS, *range(15, 22), 25, 26, 28, 29, 30, 32, 33, 35, 36)}
    text = re.sub(r"(FILE_NAME\('[^']*',)'[^']*'", r"\1'<UTC>'", path.read_text(), count=1)
    for item in model.by_type("IfcRoot"):
        if item.GlobalId not in authored_ids:
            text = text.replace("'" + item.GlobalId + "'", "'<GENERATED>'")
    return hashlib.sha256(text.encode()).hexdigest()


def mutants(source, out):
    out.mkdir()
    controls = {
        "changed-type-enum": "changed authored type enum or label",
        "forced-second-enum": "changed occurrence enum",
        "reordered-layer-stack": "changed layer order",
        "retyped-containment": "changed authored containment",
        "lost-decomposition": "changed authored decomposition",
        "lost-room-reference": "changed room reference",
        "moved-ceiling": "changed world placement",
        "added-legacy": "invented legacy relation",
        "wrong-ceiling-material": "changed ceiling material",
    }
    result = {}
    for name, why in controls.items():
        m = ifc.open(source)
        g = lambda n: m.by_guid(guid(n))
        if name == "changed-type-enum":
            g(25).PredefinedType = "ROOFING"
        if name == "forced-second-enum":
            g(6).PredefinedType = "ROOFING"
        if name == "reordered-layer-stack":
            materials = g(32).RelatingMaterial
            materials.MaterialLayers = tuple(reversed(materials.MaterialLayers))
        if name == "retyped-containment":
            g(18).RelatedElements = [g(6)]
        if name == "lost-decomposition":
            m.remove(g(20))
        if name == "lost-room-reference":
            m.remove(g(21))
        if name == "moved-ceiling":
            point = g(7).ObjectPlacement.RelativePlacement.Location
            x, y, z = point.Coordinates
            point.Coordinates = [x, y, z + .125]
        if name == "added-legacy":
            m.create_entity("IfcRelCoversSpaces", GlobalId=guid(35), RelatingSpace=g(4), RelatedCoverings=[g(8)])
        if name == "wrong-ceiling-material":
            g(33).RelatingMaterial = next(x for x in m.by_type("IfcMaterial") if x.Name == "Recorded backing material")
        dst = out/(name + ".ifc")
        m.write(dst)
        try:
            metrics(ifc.open(dst), "m", "modern", False)
        except AssertionError as error:
            require(why in str(error), f"{name}: {error}")
            result[name] = {"ifc_sha256": sha(dst), "diagnostic": str(error)}
        else:
            raise AssertionError(f"missed altered IFC: {name}")
    return result


def refusal(exe, model, directory, request, diagnostic):
    directory.mkdir()
    src, dst = directory/"model.sculta", directory/"forbidden.ifc"
    src.write_text(model)
    check = export(exe, src, dst)
    reason = check.stderr.decode().strip()
    require(check.returncode != 0 and not dst.exists() and diagnostic in reason, f"{request}: {reason}")
    dst.write_text("existing output sentinel")
    repeat = export(exe, src, dst)
    require(repeat.returncode != 0 and repeat.stderr == check.stderr and dst.read_text() == "existing output sentinel",
            f"changed existing destination on a {request}")
    dst.unlink()
    return {"input_sha256": sha(src), "diagnostic": reason,
            "fresh_output_absent": True, "existing_output_preserved": True}


def prior_contrasts(a, source):
    out = a.out/"prior-contrast"
    out.mkdir()
    result = {}
    for form in ("missing-type-enum", "null-type-enum", "wrong-raw-type", "second-native-enum"):
        d = out/form
        d.mkdir()
        src, dst = d/"model.sculta", d/"room.ifc"
        src.write_text(render(source, form=form))
        check = export(a.prior, src, dst)
        require(check.returncode == 0 and dst.is_file(), f"could not reproduce B73 {form}: {check.stderr.decode()}")
        m = ifc.open(dst)
        findings = express(m)
        if form in ("missing-type-enum", "null-type-enum"):
            observed = {"type_enum": m.by_guid(guid(25)).PredefinedType}
            require(observed["type_enum"] == "NOTDEFINED" and not findings, "B73 did not insert NOTDEFINED")
        if form == "wrong-raw-type":
            observed = {"type_class": m.by_guid(guid(30)).RelatingType.is_a()}
            require(observed["type_class"] == "IfcBeamType" and len(findings) == 1
                    and findings[0]["path"] == "IfcCovering.CorrectTypeAssigned", "B73 mismatch had no expected IFC finding")
        if form == "second-native-enum":
            observed = {"type_enum": m.by_guid(guid(25)).PredefinedType,
                        "occurrence_enum": m.by_guid(guid(6)).PredefinedType}
            require(observed == {"type_enum": "CLADDING", "occurrence_enum": "ROOFING"} and not findings,
                    "B73 did not emit both authored enums")
        result[form] = {"input_sha256": sha(src), "ifc_sha256": sha(dst),
                        "observed": observed, "express_findings": findings}
    return result


def sources(archive):
    names = ("IfcCovering", "IfcCoveringType", "IfcCoveringTypeEnum", "IfcRelAggregates",
             "IfcRelContainedInSpatialStructure", "IfcRelReferencedInSpatialStructure",
             "IfcRelCoversBldgElements", "IfcRelCoversSpaces")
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
    baseline = a.fixture.read_text()
    paired = {}
    for label, dimensions, form, stdin in [
        ("modern-m", "m", "modern", False), ("modern-mm", "mm", "modern", True),
        ("modern-ft", "ft", "modern", False), ("untyped", "m", "untyped", True),
        ("explicit-notdefined", "m", "explicit-notdefined", False), ("raw-typed", "m", "raw-typed", True),
        ("explicit-legacy", "m", "explicit-legacy", True),
    ]:
        d = a.out/label
        d.mkdir()
        (d/"prior").mkdir()
        model = d/"model.sculta"
        model.write_text(baseline if label == "modern-m" else render(baseline, dimensions, form))
        artifacts = [d/"room.ifc", d/"prior"/"room.ifc"]
        for exe, dst in zip((a.exporter, a.prior), artifacts):
            check = export(exe, model, dst, stdin)
            require(check.returncode == 0 and dst.is_file(), f"{label} {dst}: {check.stderr.decode()}")
        models = [ifc.open(file) for file in artifacts]
        results = [metrics(m, dimensions, form) for m in models]
        findings = [express(m) for m in models]
        fingerprints = [normalized_step(m, p) for m, p in zip(models, artifacts)]
        require(results[0] == results[1] and fingerprints[0] == fingerprints[1] and not any(findings),
                f"{label}: prior IFC changed or IFC validation found: {findings}")
        paired[label] = {"input_sha256": sha(model), "ifc_sha256": sha(artifacts[0]),
                         "prior_ifc_sha256": sha(artifacts[1]), "normalized_ifc_sha256": fingerprints[0],
                         "express_findings": [0, 0], "readback": results[0], "wire_unchanged": True}
        print(label, "passed", flush=True)

    out = a.out/"rejected"
    out.mkdir()
    rejected = {}
    for form, error in [
        ("missing-type-enum", "predefined_type: required for IfcCoveringType"),
        ("null-type-enum", "predefined_type: required for IfcCoveringType"),
        ("invalid-type-enum", "invalid PredefinedType 'PLASTER'"),
        ("wrong-native-occurrence", "expected IfcCovering"),
        ("wrong-raw-type", "expected IfcCoveringType"),
        ("second-native-enum", "Table 6.1.3.12.H"),
        ("second-raw-enum", "RelatedObjects[0]: covering"),
        ("duplicate-type", "already has a type"),
        ("custom-without-label", "element_type"),
    ]:
        rejected[form] = refusal(a.exporter, render(baseline, form=form), out/form, form, error)
    changes = mutants(a.out/"modern-m"/"room.ifc", a.out/"mutations")
    contrasts = prior_contrasts(a, baseline)
    require(sha(a.exporter) == a.sha256 and sha(a.prior) == a.prior_sha256, "ELF pin changed")
    report = {"qualified": True, "reader": ifc.version, "candidate_sha256": a.sha256,
              "prior_sha256": a.prior_sha256, "fixture_sha256": sha(a.fixture), "official_archive_sha256": sha(a.archive),
              "official_sources": sources(a.archive), "paired": paired, "actual_ifc_mutations": changes,
              "prior_contrasts": contrasts, "rejected": rejected}
    (a.out/"report.json").write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
    print(f"{len(paired)} paired models; {len(changes)} IFC mutations; {len(rejected)} atomic input refusals")


if __name__ == "__main__":
    main()
