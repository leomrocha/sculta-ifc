#!/usr/bin/env python3
"""Read architectural design grids and compare the prior schema-record route."""
import argparse
import hashlib
import json
from pathlib import Path
import re
from zipfile import ZipFile

import ifcopenshell as ifc
from ifcopenshell.util import placement, unit
import numpy as np
from check_combined_house_ifcopenshell import (
    IFC_METRES, PINNED_READER, SCENE_METRES, close, export, mesh, require, sha,
)
from check_house_coverings_ifcopenshell import BOUNDS, FRAME, MATERIALS, PRODUCTS, express

MARKER = "# sculta-ifc:begin v1\n"
GRIDS = {
    50: ("Authored plan grid", "RECTANGULAR", (2., 1., 1.25), 90, [
        [("A", True, [[0, 0], [4, 0]]), ("B", False, [[0, 2], [4, 2]])],
        [("1", True, [[0, 0], [0, 2]]), ("2", False, [[4, 0], [4, 2]])],
        None,
    ]),
    52: ("Authored standalone three-family grid", "TRIANGULAR", (7., 5., 2.5), -90, [
        [("T", True, [[-2, 0], [2, 0]])],
        [(None, False, [[-1, -1.7320508075688772], [1, 1.7320508075688772]])],
        [("", True, [[1, -1.7320508075688772], [-1, 1.7320508075688772]])],
    ]),
}


def guid(n):
    return f"0F{n:020d}"


def ref(alias):
    return {"ref": alias}


def raw(entity, key=None, **fields):
    return {"entity": entity, **({"key": key} if key else {}), "fields": fields}


def raw_grids(m, length_units):
    records = []
    written_scale = SCENE_METRES[length_units] / IFC_METRES[length_units]
    for grid in m["objects"][-2:]:
        key = "raw-" + grid["id"]
        authored_sets = grid["grid_axes"]
        lists = {}
        for direction, field in (("u", "UAxes"), ("v", "VAxes"), ("w", "WAxes")):
            axes = authored_sets.get(direction)
            if axes is None:
                continue
            axis_refs = []
            for n, axis in enumerate(axes):
                axis_key = f"{key}-{direction}{n}"
                point_refs = []
                for i, point in enumerate(axis["points"]):
                    point_key = f"{axis_key}-pt{i}"
                    records.append(raw("IfcCartesianPoint", point_key,
                                       Coordinates=[v * written_scale for v in point]))
                    point_refs.append(ref(point_key))
                curve = f"{axis_key}-curve"
                records.append(raw("IfcPolyline", curve, Points=point_refs))
                fields = {"AxisTag": axis["axis_tag"]} if axis.get("axis_tag") is not None else {}
                records.append(raw("IfcGridAxis", axis_key, AxisCurve=ref(curve),
                                   SameSense=axis["same_sense"], **fields))
                axis_refs.append(ref(axis_key))
            lists[field] = axis_refs
        place = grid["placement"]
        records.extend([
            raw("IfcCartesianPoint", key+"-origin", Coordinates=[v * written_scale for v in place["origin"]]),
            raw("IfcDirection", key+"-z", DirectionRatios=[0, 0, 1]),
            raw("IfcDirection", key+"-x", DirectionRatios={90: [0, 1, 0], -90: [0, -1, 0]}[place["rotation_deg"]]),
            raw("IfcAxis2Placement3D", key+"-frame", Location=ref(key+"-origin"),
                Axis=ref(key+"-z"), RefDirection=ref(key+"-x")),
            raw("IfcLocalPlacement", key+"-where", RelativePlacement=ref(key+"-frame")),
        ])
        enum = {"PredefinedType": grid["predefined_type"]} if grid.get("predefined_type") else {}
        records.append(raw("IfcGrid", key, GlobalId=grid["id"], Name=grid["name"], ObjectPlacement=ref(key+"-where"),
                           **lists, **enum))
    m["objects"] = m["objects"][:-2]
    relation = m["relationships"].pop()
    require(relation["id"] == guid(51), "wrong raw containment source")
    records.append(raw("IfcRelContainedInSpatialStructure", GlobalId=relation["id"],
                       RelatingStructure=ref(relation["relating_id"]),
                       RelatedElements=[ref("raw-"+r) for r in relation["related_ids"]]))
    m["ifc_records"] = records


def render(source, form="grids", lengths="m", want_raw=False, invalid=None):
    code, tail = source.split(MARKER)
    payload = tail.split("# sculta-ifc:end", 1)[0]
    m = json.loads("\n".join(line[2:] for line in payload.splitlines()))
    plan = m["objects"][-2]
    axes = plan["grid_axes"]
    if form == "null-w-and-type":
        axes["w"] = None
        plan["predefined_type"] = None
    if form == "literal-tags":
        axes["u"][0]["axis_tag"] = " B "
        axes["u"][1]["axis_tag"] = " B "
    if form == "plain":
        m["objects"] = m["objects"][:-2]
        m["relationships"].pop()
    if lengths != "m":
        scene = SCENE_METRES[lengths]
        code = code.replace('units("m")', f'units("{lengths}")')
        pattern = r"(?<![A-Za-z0-9_])(?:\d+(?:\.\d+)?|\.\d+)(?![A-Za-z0-9_])"
        code = "\n".join(re.sub(pattern, lambda a: f"{float(a[0])/scene:.17g}", line)
                         for line in code.splitlines()) + "\n"
        for item in m["objects"]:
            if "placement" in item:
                item["placement"]["origin"] = [v/scene for v in item["placement"]["origin"]]
            for group in item.get("grid_axes", {}).values():
                for axis in group or []:
                    axis["points"] = [[v/scene for v in point] for point in axis["points"]]
        for stack in m["layer_assignments"]:
            for layer in stack["layers"]:
                layer["thickness"] /= scene
    if want_raw:
        raw_grids(m, lengths)
    if invalid == "missing-placement":
        plan.pop("placement")
    if invalid == "no-axis-family":
        plan.pop("grid_axes")
    if invalid == "empty-u":
        axes["u"] = []
    if invalid == "empty-w":
        axes["w"] = []
    if invalid == "short-curve":
        axes["v"][0]["points"] = [[0, 0]]
    if invalid == "3d-curve":
        axes["v"][0]["points"] = [[0, 0, 0], [0, 2, 0]]
    if invalid == "missing-sense":
        axes["v"][0].pop("same_sense")
    if invalid == "wrong-class":
        plan["ifc_class"] = "IfcBuilding"
    if invalid == "unsupported-enum":
        plan["predefined_type"] = "PARALLEL"
    if invalid == "prior-class":
        for grid in m["objects"][-2:]:
            grid.pop("grid_axes")
    return code + MARKER + "# " + json.dumps(m, separators=(",", ":")) + "\n# sculta-ifc:end\n"


def grid_metrics(model, dimensions, form, native):
    grids = model.by_type("IfcGrid")
    axes = model.by_type("IfcGridAxis")
    if form == "plain":
        require(not grids and not axes, "invented grid")
        return {}
    g = lambda n: model.by_guid(guid(n))
    require({x.GlobalId for x in grids} == {guid(n) for n in GRIDS} and len(grids) == 2, "wrong grid identities")
    require(len(axes) == 7, "lost, reused or extra axes")
    require(not model.by_type("IfcGridPlacement"), "invented grid placement of another product")
    contains = g(51)
    require(contains.RelatingStructure == g(3) and tuple(contains.RelatedElements) == (g(50),)
            and tuple(g(50).ContainedInStructure) == (contains,)
            and not g(52).ContainedInStructure, "changed authored grid containment")
    factor = IFC_METRES[dimensions]
    result = {}
    seen = set()
    for no, (name, kind, center, angle, groups) in GRIDS.items():
        grid = g(no)
        require(grid.Name == name, "changed grid name")
        expected_kind = None if no == 50 and form == "null-w-and-type" else kind
        require(grid.PredefinedType == expected_kind, "invented or changed grid enum")
        require(grid.Representation is None, "invented grid Body or shape")
        local = grid.ObjectPlacement
        require(local.is_a() == "IfcLocalPlacement", "changed grid placement type")
        expected_parent = g(3).ObjectPlacement if native and no == 50 else None
        require(local.PlacementRelTo == expected_parent, "changed authored placement frame")
        matrix = placement.get_local_placement(local)
        close(matrix[:3, 3] * factor, center, "changed grid origin")
        yaw = np.deg2rad(angle)
        close(matrix[:3, :3], [[np.cos(yaw), -np.sin(yaw), 0],
                              [np.sin(yaw), np.cos(yaw), 0], [0, 0, 1]], "changed grid orientation")
        read = {}
        for i, (name_, expected) in enumerate(zip(("UAxes", "VAxes", "WAxes"), groups)):
            items = getattr(grid, name_)
            if expected is None:
                require(items is None, "invented optional W axes")
                continue
            require(items is not None and len(items) == len(expected), "changed axis family length")
            family = []
            for j, (actual, (tag, sense, points)) in enumerate(zip(items, expected)):
                if form == "literal-tags" and no == 50 and i == 0:
                    tag = " B "
                require(actual.is_a() == "IfcGridAxis" and actual.AxisTag == tag, "changed axis tag or order")
                require(actual.SameSense is sense, "changed authored SameSense")
                require(actual.id() not in seen, "merged distinct authored axes")
                seen.add(actual.id())
                require(actual.AxisCurve.is_a() == "IfcPolyline", "changed axis curve class")
                xy = [point.Coordinates for point in actual.AxisCurve.Points]
                require(len(xy) == len(points) and all(len(point) == 2 for point in xy), "axis is not an authored 2D polyline")
                close(np.array(xy)*factor, points, "changed local 2D axis coordinates")
                world_input = np.column_stack((np.array(xy)*factor, np.zeros(len(xy))))
                world = world_input @ matrix[:3, :3].T + matrix[:3, 3]*factor
                wanted_world = np.column_stack((points, np.zeros(len(points)))) @ matrix[:3, :3].T + center
                close(world, wanted_world, "changed world grid coordinates")
                family.append({"tag": actual.AxisTag, "same_sense": actual.SameSense,
                               "local_points_m": (np.array(xy)*factor).tolist(), "world_points_m": world.tolist()})
            read[name_] = family
        result[guid(no)] = {"name": name, "predefined": expected_kind, "world_origin_m": center,
                            "rotation_deg": angle, "axes": read}
    return result


def house_metrics(model, dimensions, form):
    require(model.schema_identifier == "IFC4X3_ADD2", "wrong IFC schema")
    roots = {item.GlobalId: item for item in model.by_type("IfcRoot")}
    g = lambda n: roots.get(guid(n))
    require(len(roots) == len(model.by_type("IfcRoot")), "duplicate GUID")
    expected = {guid(n): c for n, c in PRODUCTS.items()}
    if form != "plain":
        expected.update({guid(n): "IfcGrid" for n in GRIDS})
    require({p.GlobalId: p.is_a() for p in model.by_type("IfcProduct")} == expected,
            "changed existing house inventory")
    for rel, parent, child in [(15, 1, 2), (16, 2, 3), (17, 3, 4), (20, 5, 6)]:
        row = g(rel)
        require(row.is_a() == "IfcRelAggregates" and row.RelatingObject == g(parent)
                and tuple(row.RelatedObjects) == (g(child),), "changed existing house decomposition")
    require(len(model.by_type("IfcRelAggregates")) == 4, "added house decomposition")
    for rel, parent, child in [(18, 4, 7), (19, 3, 5), (21, 4, 6)]:
        row = g(rel)
        require(row.RelatingStructure == g(parent) and tuple(row.RelatedElements) == (g(child),),
                "changed existing house spatial relations")
    expect_contains = {guid(18), guid(19)} | ({guid(51)} if form != "plain" else set())
    require({x.GlobalId for x in model.by_type("IfcRelContainedInSpatialStructure")} == expect_contains,
            "invented containment")
    require({mat.Name for mat in model.by_type("IfcMaterial")} == MATERIALS, "changed existing materials")
    layer = g(32)
    require(tuple(layer.RelatedObjects) == (g(6),) and
            [x.Material.Name for x in layer.RelatingMaterial.MaterialLayers] ==
            ["Recorded face material", "Recorded backing material"], "changed existing layers")
    require(tuple(g(26).RelatedObjects) == (g(6),) and g(26).RelatingType == g(25),
            "changed existing covering type assignment")
    factor = unit.calculate_unit_scale(model)
    close(factor, IFC_METRES[dimensions], "changed unit")
    shapes = {}
    for n, (origin, parent, rotation) in FRAME.items():
        obj = g(n)
        local = obj.ObjectPlacement
        require(local.PlacementRelTo == (g(parent).ObjectPlacement if parent else None), "changed existing house frames")
        matrix = placement.get_local_placement(local)
        close(matrix[:3, 3]*factor, origin, "changed existing house origin")
        if n in BOUNDS:
            points, faces, volume = mesh(obj, True)
            bounds = [points.min(axis=0).tolist(), points.max(axis=0).tolist()]
            close(bounds, BOUNDS[n], "changed existing house geometry")
            shapes[n] = {"mesh_sha256": hashlib.sha256(points.tobytes()+faces.tobytes()).hexdigest(),
                         "bounds_m": bounds, "volume_m3": volume}
    return {"project_length_metres": factor, "existing_house_bodies": shapes}


def normalize(model, file):
    keep = {guid(n) for n in (1, *PRODUCTS, *range(15, 22), 25, 26, 29, 32, 33, 50, 51, 52)}
    data = re.sub(r"(FILE_NAME\('[^']*',)'[^']*'", r"\1'<UTC>'", file.read_text(), count=1)
    for obj in model.by_type("IfcRoot"):
        if obj.GlobalId not in keep:
            data = data.replace("'" + obj.GlobalId + "'", "'<GENERATED>'")
    return hashlib.sha256(data.encode()).hexdigest()


def mutants(source, out):
    out.mkdir()
    controls = {
        "reordered-axes": "changed axis tag or order", "flipped-sense": "changed authored SameSense",
        "changed-axis-tag": "changed axis tag or order", "invented-w": "invented optional W axes",
        "3d-axis": "axis is not an authored 2D polyline", "moved-origin": "changed grid origin",
        "redirected-containment": "changed authored grid containment", "invented-body": "invented grid Body or shape",
        "moved-axis-point": "changed local 2D axis coordinates",
    }
    out_data = {}
    for name, why in controls.items():
        m = ifc.open(source)
        g = lambda n: m.by_guid(guid(n))
        plan = g(50)
        if name == "reordered-axes":
            plan.UAxes = tuple(reversed(plan.UAxes))
        if name == "flipped-sense":
            plan.UAxes[1].SameSense = True
        if name == "changed-axis-tag":
            g(52).WAxes[0].AxisTag = None
        if name == "invented-w":
            plan.WAxes = g(52).WAxes
        if name == "3d-axis":
            point = plan.UAxes[0].AxisCurve.Points[0]
            x,y = point.Coordinates
            point.Coordinates = (x,y,1.)
        if name == "moved-origin":
            point = plan.ObjectPlacement.RelativePlacement.Location
            x,y,z = point.Coordinates
            point.Coordinates = (x+.125,y,z)
        if name == "redirected-containment":
            g(51).RelatingStructure = g(4)
        if name == "invented-body":
            plan.Representation = g(5).Representation
        if name == "moved-axis-point":
            point = plan.UAxes[0].AxisCurve.Points[0]
            x,y = point.Coordinates
            point.Coordinates = (x+.125,y)
        target = out/(name+".ifc")
        m.write(target)
        try:
            grid_metrics(ifc.open(target), "m", "grids", True)
        except AssertionError as failure:
            require(why in str(failure), f"{name}: {failure}")
            out_data[name] = {"ifc_sha256": sha(target), "diagnostic": str(failure)}
        else:
            raise AssertionError(f"missed altered IFC {name}")
    return out_data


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
    names = ("IfcGrid", "IfcGridAxis", "IfcGridTypeEnum", "IfcPositioningElement", "IfcPolyline",
             "IfcRelContainedInSpatialStructure")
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
        ("native-m", "m", "grids", False, True, False), ("native-mm", "mm", "grids", False, True, True),
        ("native-ft", "ft", "grids", False, True, False),
        ("null-w-and-type", "m", "null-w-and-type", False, True, True),
        ("literal-tags", "m", "literal-tags", False, True, False),
        ("raw-exact", "m", "grids", True, True, True), ("plain-exact", "m", "plain", False, False, False),
    ]:
        d = a.out/name
        d.mkdir()
        (d/"prior").mkdir()
        house, grids, inputs, files, models = [], [], [], [], []
        for exe, sub, want_raw in [(a.exporter, "", new_raw), (a.prior, "prior", old_raw)]:
            p = d/sub
            script, result = p/"model.sculta", p/"house.ifc"
            script.write_text(source if name == "native-m" and not sub else render(source, form, dims, want_raw))
            command = export(exe, script, result, stdin)
            require(command.returncode == 0 and result.is_file(), f"{name} {sub}: {command.stderr.decode()}")
            m = ifc.open(result)
            house.append(house_metrics(m, dims, form))
            grids.append(grid_metrics(m, dims, form, not want_raw))
            inputs.append(sha(script)); files.append(result); models.append(m)
            findings = express(m)
            require(not findings, f"{name} {sub}: IFC schema/EXPRESS finding: {findings}")
        digests = [normalize(m, p) for m, p in zip(models, files)]
        identical = name in ("raw-exact", "plain-exact")
        require(house[0] == house[1] and (not identical or digests[0] == digests[1]),
                f"{name}: existing house or prior raw wire changed")
        paired[name] = {"input_sha256": inputs[0], "prior_input_sha256": inputs[1], "ifc_sha256": sha(files[0]),
                        "prior_ifc_sha256": sha(files[1]), "normalized_ifc_sha256": digests[0],
                        "prior_normalized_ifc_sha256": digests[1], "wire_unchanged_required": identical,
                        "native_or_current_grids": grids[0], "prior_grids": grids[1], "house": house[0],
                        "express_findings": [0, 0]}
        print(name, "passed", flush=True)
    rejected_path = a.out/"rejected"
    rejected_path.mkdir()
    bad = {
        "missing-placement": "IfcPositioningElement.HasPlacement", "no-axis-family": "needs authored U and V axis lists",
        "empty-u": "grid_axes.u", "empty-w": "grid_axes.w", "short-curve": "needs at least two points",
        "3d-curve": "expected exactly two coordinates", "missing-sense": "same_sense", "wrong-class": "grid_axes requires ifc_class IfcGrid",
        "unsupported-enum": "invalid PredefinedType",
    }
    failures = {name: refuse(a.exporter, render(source, invalid=name), rejected_path/name, diagnostic)
                for name, diagnostic in bad.items()}
    prior = refuse(a.prior, render(source, invalid="prior-class"), a.out/"prior-rejection",
                   "unsupported IFC4X3_ADD2 occurrence class 'IfcGrid'")
    changed = mutants(a.out/"native-m"/"house.ifc", a.out/"mutations")
    require(sha(a.exporter) == a.sha256 and sha(a.prior) == a.prior_sha256, "ELF pin changed")
    result = {"qualified": True, "reader": ifc.version, "candidate_sha256": a.sha256,
              "prior_sha256": a.prior_sha256, "fixture_sha256": sha(a.fixture), "official_archive_sha256": sha(a.archive),
              "official_sources": source_refs(a.archive), "paired": paired, "actual_ifc_mutations": changed,
              "prior_rejection": prior, "rejected": failures}
    (a.out/"report.json").write_text(json.dumps(result, indent=2, sort_keys=True) + "\n")
    print(f"{len(paired)} paired models; {len(changed)} IFC mutations; {len(failures)} atomic input refusals")


if __name__ == "__main__":
    main()
