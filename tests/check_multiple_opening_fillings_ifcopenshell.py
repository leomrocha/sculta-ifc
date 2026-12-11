#!/usr/bin/env python3
"""Read back authored door/transom filling relationships from actual IFC4X3_ADD2."""
import argparse
import hashlib
import json
from pathlib import Path
import re

import ifcopenshell as ifc
import ifcopenshell.validate as validator
from ifcopenshell.util import placement, unit
import numpy as np

from check_combined_house_ifcopenshell import (
    IFC_METRES, PINNED_READER, SCENE_METRES, close, export, mesh, require, sha,
)

HEADER = "# sculta-ifc:begin v1\n"
FOOTER = "# sculta-ifc:end\n"
CLASSES = {
    1: "IfcProject", 2: "IfcBuilding", 3: "IfcBuildingStorey", 4: "IfcSpace",
    5: "IfcWall", 6: "IfcOpeningElement", 7: "IfcDoor", 8: "IfcWindow",
    15: "IfcRelAggregates", 16: "IfcRelAggregates", 17: "IfcRelAggregates",
    18: "IfcRelContainedInSpatialStructure", 20: "IfcRelVoidsElement",
    21: "IfcRelFillsElement", 22: "IfcRelFillsElement",
}
FRAMES = {
    2: [12, 10, 0], 3: [0, 0, 0], 4: [0, 0, 0], 5: [0, 0, 0],
    6: [2, 0, .25], 7: [2, 0, .25], 8: [2, 0, 2],
}
BODIES = {
    4: ([0, 0, 0], [4, 4, 3], 48),
    5: ([0, -.125, 0], [4, .125, 3], 2.296875),
    6: ([1.375, -.25, .25], [2.625, .25, 2.5], 1.40625),
    7: ([1.375, -.0625, .25], [2.625, .0625, 2], .2734375),
    8: ([1.375, -.0625, 2], [2.625, .0625, 2.5], .078125),
}


def guid(number):
    return f"0Y{number:020d}"


def raw(number, filler):
    return {"entity": "IfcRelFillsElement", "fields": {
        "GlobalId": guid(number),
        "RelatingOpeningElement": {"ref": guid(6)},
        "RelatedBuildingElement": {"ref": guid(filler)},
    }}


def source_parts(template, length):
    geometry, annotation = template.split(HEADER)
    payload, _ = annotation.split(FOOTER)
    data = json.loads("\n".join(line[2:] for line in payload.splitlines()))
    factor = SCENE_METRES[length]
    if length != "m":
        def lengths(match):
            args = []
            for field in match[2].split(","):
                key, sep, value = field.rpartition("=")
                args.append(f"{key}{sep}{float(value)/factor:.17g}")
            return match[1] + "(" + ",".join(args) + ")"
        geometry = re.sub(r"\b(box|move)\(([^()]+)\)", lengths, geometry)
        geometry = geometry.replace('units("m")', f'units("{length}")')
        for obj in data["objects"]:
            obj["placement"]["origin"] = [value / factor for value in obj["placement"]["origin"]]
            for field in ("overall_width", "overall_height"):
                if field in obj:
                    obj[field] /= factor
    return geometry, data


def write_source(path, geometry, data):
    path.write_text(geometry + HEADER + "# " + json.dumps(data) + "\n" + FOOTER)
    return path


def variant(template, length, mode, path):
    geometry, data = source_parts(template, length)
    opening = data["openings"][0]
    entries = opening["fillings"]
    if mode != "native":
        opening["filling"] = entries[0]
        if mode == "mixed":
            opening["fillings"] = entries[1:]
        else:
            del opening["fillings"]
        if mode == "raw":
            data["ifc_records"] = [raw(22, 8)]
        if mode == "empty":
            opening["fillings"] = []
        if mode == "null":
            opening["fillings"] = None
    return write_source(path, geometry, data)


def readback(path, scale, multiple, native_transom, do_mesh=True):
    model = ifc.open(path)
    require(model.schema_identifier == "IFC4X3_ADD2", "wrong IFC schema")
    roots = model.by_type("IfcRoot")
    authored = {row.GlobalId: row.is_a() for row in roots if re.fullmatch(r"0Y[0-9]{20}", row.GlobalId)}
    expected = {guid(n): cls for n, cls in CLASSES.items() if n != 22 or multiple}
    require(authored == expected, "changed authored identity/class/record set")
    require(len({row.GlobalId for row in roots}) == len(roots), "duplicate IFC GlobalId")
    generated = [row for row in roots if row.GlobalId not in authored]
    require({row.is_a() for row in generated} == {
        "IfcPropertySet", "IfcRelDefinesByProperties", "IfcRelDeclares",
    }, "unexpected generated IFC root")
    require({row.Name for row in generated if row.is_a("IfcPropertySet")} == {
        "ScultaSourceIdentity", "ScultaSourceGeometry", "ScultaSourceAppearance",
    }, "unexpected generated property family")
    close(unit.calculate_unit_scale(model), scale, "wrong IFC length units")
    at = lambda n: model.by_guid(guid(n))
    containment = at(18)
    require(containment.RelatingStructure == at(3)
            and tuple(containment.RelatedElements) == (at(5), at(7), at(8))
            and len(model.by_type("IfcRelContainedInSpatialStructure")) == 1,
            "changed explicit storey containment")
    for rel, parent, child in [(15, 1, 2), (16, 2, 3), (17, 3, 4)]:
        row = at(rel)
        require(row.RelatingObject == at(parent) and tuple(row.RelatedObjects) == (at(child),),
                "changed project/building/storey/room structure")
    void = at(20)
    opening = at(6)
    require(tuple(model.by_type("IfcRelVoidsElement")) == (void,)
            and void.RelatingBuildingElement == at(5)
            and void.RelatedOpeningElement == opening
            and tuple(at(5).HasOpenings) == (void,),
            "changed one-cut host/opening relationship")
    rels = [(21, 7), (22, 8)] if multiple else [(21, 7)]
    require(tuple(model.by_type("IfcRelFillsElement")) == tuple(at(n) for n, _ in rels)
            and set(opening.HasFillings) == {at(n) for n, _ in rels},
            "changed opening filling count/order/inverse")
    for n, filler in rels:
        row = at(n)
        require(row.RelatingOpeningElement == opening and row.RelatedBuildingElement == at(filler)
                and tuple(at(filler).FillsVoids) == (row,),
                "changed author-defined filling pair")
    if not multiple:
        require(not at(8).FillsVoids, "invented unauthored transom filling")
    require(at(7).ObjectPlacement.PlacementRelTo == opening.ObjectPlacement,
            "changed door placement parent")
    require(at(8).ObjectPlacement.PlacementRelTo ==
            (opening.ObjectPlacement if native_transom else at(3).ObjectPlacement),
            "changed transom placement parent")
    for n, expected_origin in FRAMES.items():
        frame = placement.get_local_placement(at(n).ObjectPlacement)
        close(frame[:3, 3] * scale, expected_origin, f"changed world placement {n}")
        close(frame[:3, :3], np.eye(3), f"changed world orientation {n}")
    for n, tag, height in [(7, "Door", 1.75), (8, "Transom", .5)]:
        obj = at(n)
        require(obj.Tag == tag, "changed door/transom tag")
        close([obj.OverallWidth * scale, obj.OverallHeight * scale], [1.25, height],
              "changed explicitly authored filling dimensions")
    geometry = {}
    for n, (lo, hi, volume) in BODIES.items():
        obj = at(n)
        reps = [(r.RepresentationIdentifier, r.RepresentationType) for r in obj.Representation.Representations]
        require(reps == [("Body", "Tessellation")], "changed representation role")
        if do_mesh:
            vertices, _, actual = mesh(obj, True)
            bounds = [vertices.min(axis=0).tolist(), vertices.max(axis=0).tolist()]
            close(bounds, [lo, hi], f"changed world Body bounds {n}")
            close(actual, volume, f"changed world Body volume {n}")
            geometry[str(n)] = {"bounds_m": bounds, "volume_m3": actual}
    if do_mesh:
        log = validator.json_logger()
        validator.validate(model, log, express_rules=True)
        require(not log.statements, f"schema/EXPRESS findings: {log.statements}")
    return model, {"authored": authored, "express_findings": 0, "body": geometry,
                   "void_ids": [guid(20)], "fills": [[guid(n), guid(f)] for n, f in rels],
                   "transom_placement_parent": guid(6 if native_transom else 3),
                   "authored_world_origins_m": FRAMES, "metres_per_ifc_unit": scale}


def normalized(model, path):
    text = re.sub(r"FILE_NAME\([^\n]*\);", "FILE_NAME(<fixture>);", path.read_text(), count=1)
    for row in model.by_type("IfcRoot"):
        if not re.fullmatch(r"0Y[0-9]{20}", row.GlobalId):
            text = text.replace("'" + row.GlobalId + "'", "'<GENERATED>'")
    return hashlib.sha256(text.encode()).hexdigest()


def export_checked(exe, src, path, stdin=False):
    result = export(exe, src, path, stdin)
    require(result.returncode == 0 and path.is_file(), f"{src}: {result.stderr.decode()}")


def atomic_refusal(exe, src, directory, why):
    path = directory / "must-not-write.ifc"
    result = export(exe, src, path)
    diagnostic = result.stderr.decode().strip()
    require(result.returncode != 0 and not path.exists() and why in diagnostic,
            f"missing refusal or wrong diagnostic {src}: {diagnostic}")
    sentinel = b"existing output must not change\n"
    path.write_bytes(sentinel)
    second = export(exe, src, path)
    require(second.returncode != 0 and why in second.stderr.decode()
            and path.read_bytes() == sentinel, f"invalid source overwrote {path}")
    path.unlink()
    return {"diagnostic": diagnostic, "source_sha256": sha(src), "existing_output_preserved": True}


def mutants(source, directory):
    directory.mkdir()
    outcomes = {}
    for label, why in [
        ("remove-transom-filling", "changed authored identity"),
        ("second-filling-assigned-to-door", "changed author-defined filling pair"),
        ("copy-host-void", "unexpected generated IFC root"),
        ("use-wrong-transom-frame", "changed transom placement parent"),
        ("move-transom-body-and-placement", "changed world placement 8"),
        ("omit-transom-containment", "changed explicit storey containment"),
    ]:
        model = ifc.open(source)
        at = lambda n: model.by_guid(guid(n))
        if label == "remove-transom-filling":
            model.remove(at(22))
        elif label == "second-filling-assigned-to-door":
            at(22).RelatedBuildingElement = at(7)
        elif label == "copy-host-void":
            model.create_entity("IfcRelVoidsElement", GlobalId=ifc.guid.new(),
                                RelatingBuildingElement=at(5), RelatedOpeningElement=at(6))
        elif label == "use-wrong-transom-frame":
            at(8).ObjectPlacement.PlacementRelTo = at(3).ObjectPlacement
        elif label == "move-transom-body-and-placement":
            at(8).ObjectPlacement.RelativePlacement.Location.Coordinates = (0., 0., 2.)
        elif label == "omit-transom-containment":
            at(18).RelatedElements = (at(5), at(7))
        path = directory / (label + ".ifc")
        model.write(path)
        try:
            readback(path, 1., True, True, do_mesh=False)
        except AssertionError as error:
            require(why in str(error), f"{label}: {error}")
            outcomes[label] = {"diagnostic": str(error), "ifc_sha256": sha(path)}
        else:
            raise AssertionError(f"mutation survived: {label}")
    return outcomes


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("exporter", "prior", "fixture", "out"):
        parser.add_argument("--" + key, required=True, type=Path)
    for key in ("sha256", "prior-sha256"):
        parser.add_argument("--" + key, required=True)
    arg = parser.parse_args()
    require(ifc.version == PINNED_READER, "unpinned reader version")
    require(sha(arg.exporter) == arg.sha256 and sha(arg.prior) == arg.prior_sha256, "incorrect ELF pin")
    arg.out.mkdir()
    template = arg.fixture.read_text()
    paired = {}
    for label, length, mode, oldmode, stdin in [
        ("metre-native", "m", "native", "raw", False),
        ("millimetre-native", "mm", "native", "raw", False),
        ("feet-native", "ft", "native", "raw", False),
        ("metre-mixed-stdin", "m", "mixed", "raw", True),
        ("metre-unchanged-legacy", "m", "single", "single", False),
        ("metre-unchanged-raw", "m", "raw", "raw", False),
        ("metre-empty-list", "m", "empty", "single", False),
        ("metre-null-list", "m", "null", "single", False),
    ]:
        case = arg.out / label
        case.mkdir()
        old = case / "prior"
        old.mkdir()
        src = variant(template, length, mode, case / "model.sculta")
        ref = variant(template, length, oldmode, old / "model.sculta")
        result, baseline = case / "house.ifc", old / "house.ifc"
        export_checked(arg.exporter, src, result, stdin)
        export_checked(arg.prior, ref, baseline, stdin)
        scale = IFC_METRES[length]
        source_native = mode in ("native", "mixed")
        multiple = mode in ("native", "mixed", "raw")
        m, read = readback(result, scale, multiple, source_native)
        previous, prev_read = readback(baseline, scale, multiple, False)
        check_read = dict(read, transom_placement_parent=guid(3), body={})
        require(check_read == dict(prev_read, body={}), f"{label}: native/legacy IFC graph changed")
        for key in read["body"]:
            for measure in ("bounds_m", "volume_m3"):
                close(read["body"][key][measure], prev_read["body"][key][measure],
                      f"{label}: physical geometry difference {key} {measure}")
        digest, olddigest = normalized(m, result), normalized(previous, baseline)
        if not source_native:
            require(digest == olddigest, f"{label}: changed pre-existing wire")
        paired[label] = {"source_sha256": sha(src), "prior_source_sha256": sha(ref),
                         "ifc_sha256": sha(result), "prior_ifc_sha256": sha(baseline),
                         "normalized_ifc_sha256": digest, "prior_normalized_ifc_sha256": olddigest,
                         "unchanged_wire_required": not source_native, "readback": read,
                         "prior_readback": prev_read}
        print(label, "passed", flush=True)

    refusals = arg.out / "rejected"
    refusals.mkdir()
    prior_native = atomic_refusal(arg.prior, arg.out / "metre-native" / "model.sculta",
                                  refusals, "unknown field")
    require("fillings" in prior_native["diagnostic"], "prior failed for a different field")
    invalid = {}
    for label, why in [
        ("duplicate-listed", "IfcElement.FillsVoids"),
        ("duplicate-listed-and-singular", "IfcElement.FillsVoids"),
        ("duplicate-listed-and-raw", "IfcElement.FillsVoids"),
        ("wrong-class", "an IfcElement is required"),
        ("self-filling", "distinct from its opening and host"),
        ("wrong-form", "invalid annotation JSON"),
    ]:
        geometry, meta = source_parts(template, "m")
        opening = meta["openings"][0]
        if label == "duplicate-listed":
            opening["fillings"][1]["id"] = guid(7)
        elif label == "duplicate-listed-and-singular":
            opening["filling"] = {"id": guid(8), "fills_id": guid(24)}
        elif label == "duplicate-listed-and-raw":
            meta["ifc_records"] = [raw(24, 8)]
        elif label == "wrong-class":
            opening["fillings"][1]["id"] = guid(4)
        elif label == "self-filling":
            opening["fillings"][1]["id"] = guid(6)
        elif label == "wrong-form":
            opening["fillings"] = {"id": guid(8)}
        src = write_source(refusals / (label + ".sculta"), geometry, meta)
        invalid[label] = atomic_refusal(arg.exporter, src, refusals, why)
    mutations = mutants(arg.out / "metre-native" / "house.ifc", arg.out / "mutations")
    require(sha(arg.exporter) == arg.sha256 and sha(arg.prior) == arg.prior_sha256,
            "ELFs changed during proof")
    report = {"reader": ifc.version, "candidate_sha256": arg.sha256, "prior_sha256": arg.prior_sha256,
              "fixture_sha256": sha(arg.fixture), "qualified": True, "paired": paired,
              "actual_ifc_mutations": mutations, "atomic_refusals": invalid,
              "prior_native_refusal": prior_native, "one_opening_multiple_fillings": True}
    (arg.out / "report.json").write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
    print(len(paired), "actual IFC pairs;", len(mutations), "mutations;",
          len(invalid), "atomic native refusals and one prior native refusal")


if __name__ == "__main__":
    main()
