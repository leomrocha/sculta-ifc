#!/usr/bin/env python3
"""Check authored map factors, room frames, and unchanged local IFC geometry."""
import argparse
import hashlib
import json
from pathlib import Path
import re
from zipfile import ZipFile

import ifcopenshell as ifc
import ifcopenshell.validate
from ifcopenshell.util import geolocation, placement, unit
import numpy as np

from check_combined_house_ifcopenshell import (
    IFC_METRES, PINNED_READER, SCENE_METRES, close, export, mesh, require, sha,
)

MARKER = "# sculta-ifc:begin v1\n"
BASE = (1.125, .75, 1.375)
SIGNED = (-1.25, 0., .5)
FRAMES = {
    2: ("IfcBuilding", "House", "Address-free house fixture", (10, 20, 0), 90, None),
    3: ("IfcBuildingStorey", "Lower", "Lower floor", (3, 4, 0), 0, 2),
    4: ("IfcBuildingStorey", "Upper", "Upper floor", (8, 10, 3), -90, 2),
    5: ("IfcSpace", "Reading room", "Lower reading room", (4, 5, 0), 0, 3),
    6: ("IfcSpace", "Work room", "Upper work room", (9, 11, 3), 90, 4),
    7: ("IfcWall", "Authored reference wall", None, (2, 4, 0), 0, 3),
}
BOUNDS = {5: ([2, 3, 0], [6, 7, 2.5]), 6: ([7, 9, 3], [11, 13, 5.5]),
          7: ([1.875, 2, 0], [2.125, 6, 5.5])}
OFFSET = (1234., 2345., 56.25)


def guid(n):
    return f"0Q{n:020d}"


def render(source, form="scaled", lengths="m", invalid=None):
    code, tail = source.split(MARKER)
    payload = tail.split("# sculta-ifc:end", 1)[0]
    m = json.loads("\n".join(line[2:] for line in payload.splitlines()))
    g = m["georeferencing"]["map_conversion"]
    if form == "ordinary":
        g.pop("axis_factors")
    if form == "null":
        g["axis_factors"] = None
    if form in ("identity", "ordinary-implicit-units"):
        g["scale"] = None
        if form == "identity":
            g["axis_factors"] = [1., 1., 1.]
        else:
            g.pop("axis_factors")
    if form == "signed":
        g["axis_factors"] = list(SIGNED)
    if lengths != "m":
        scene = SCENE_METRES[lengths]
        code = code.replace('units("m")', f'units("{lengths}")')
        pattern = r"(?<![A-Za-z0-9_])(?:\d+(?:\.\d+)?|\.\d+)(?![A-Za-z0-9_])"
        code = "\n".join(re.sub(pattern, lambda a: f"{float(a[0])/scene:.17g}", line)
                         for line in code.splitlines()) + "\n"
        for item in m["objects"]:
            item["placement"]["origin"] = [x/scene for x in item["placement"]["origin"]]
            if "elevation" in item:
                item["elevation"] /= scene
            for name in ("ElevationWithFlooring", "ElevationOfRefHeight"):
                if name in item.get("attributes", {}):
                    item["attributes"][name] /= scene
        if g["scale"] is not None:
            g["scale"] *= scene
    if form == "no-georef":
        m.pop("georeferencing")
    if invalid is not None:
        g["axis_factors"] = invalid
    return code + MARKER + "# " + json.dumps(m, separators=(",", ":")) + "\n# sculta-ifc:end\n"


def express(model):
    log = ifcopenshell.validate.json_logger()
    ifcopenshell.validate.validate(model, log, express_rules=True)
    return log.statements


def local_metrics(model, dimensions, geometry=True):
    require(model.schema_identifier == "IFC4X3_ADD2", "wrong IFC schema")
    roots = {item.GlobalId: item for item in model.by_type("IfcRoot")}
    g = lambda n: roots.get(guid(n))
    require(len(roots) == len(model.by_type("IfcRoot")), "duplicate GUID")
    require({x.GlobalId: x.is_a() for x in model.by_type("IfcProduct")}
            == {guid(n): row[0] for n, row in FRAMES.items()}, "added, dropped, or retyped product")
    for rel, parent, ids in [(15, 1, [2]), (16, 2, [3, 4]), (17, 3, [5]), (18, 4, [6])]:
        edge = g(rel)
        require(edge is not None and edge.RelatingObject == g(parent)
                and set(edge.RelatedObjects) == {g(n) for n in ids}, "changed spatial decomposition")
    require(len(model.by_type("IfcRelAggregates")) == 4, "added decomposition")
    for rel, owner in [(19, 3), (20, 4)]:
        edge = g(rel)
        require(edge is not None and edge.RelatingStructure == g(owner)
                and tuple(edge.RelatedElements) == (g(7),), "changed storey reference or containment")
    require(g(19).is_a() == "IfcRelContainedInSpatialStructure"
            and g(20).is_a() == "IfcRelReferencedInSpatialStructure", "changed source relation class")
    require(len(model.by_type("IfcRelContainedInSpatialStructure")) == 1
            and len(model.by_type("IfcRelReferencedInSpatialStructure")) == 1, "added spatial relation")
    scale = unit.calculate_unit_scale(model)
    close(scale, IFC_METRES[dimensions], "changed IFC project length unit")
    shapes = {}
    for n, (_, short, long, origin, rotation, parent) in FRAMES.items():
        p = g(n)
        require((p.Name, getattr(p, "LongName", None)) == (short, long), "changed supplied spatial name")
        local = p.ObjectPlacement
        require(local.PlacementRelTo == (g(parent).ObjectPlacement if parent else None), "changed placement owner")
        wcs = placement.get_local_placement(local)
        close(wcs[:3, 3] * scale, origin, "changed authored local placement")
        radians = np.deg2rad(rotation)
        close(wcs[:3, :3], [[np.cos(radians), -np.sin(radians), 0], [np.sin(radians), np.cos(radians), 0], [0, 0, 1]],
              "changed authored orientation")
        if n in BOUNDS and geometry:
            vs, fs, vol = mesh(p, True)
            bounds = [vs.min(axis=0).tolist(), vs.max(axis=0).tolist()]
            close(bounds, BOUNDS[n], "changed world bounds")
            close(vol, np.prod(np.subtract(BOUNDS[n][1], BOUNDS[n][0])), "changed world volume")
            shapes[n] = {"mesh_sha256": hashlib.sha256(vs.tobytes()+fs.tobytes()).hexdigest(),
                         "bounds_m": bounds, "volume_m3": vol}
    close([g(2).ElevationOfRefHeight * scale, g(3).Elevation * scale, g(4).Elevation * scale,
           g(5).ElevationWithFlooring * scale, g(6).ElevationWithFlooring * scale],
          [.125, 0, 3, .125, 3.25], "changed authored elevations")
    ctx = next(c for c in model.by_type("IfcGeometricRepresentationContext", include_subtypes=False)
               if c.ContextType == "Model")
    require(ctx.TrueNorth.DirectionRatios == (-1., 2.), "changed explicit true north")
    return {"geometry": shapes, "project_length_metres": scale}, ctx


def map_metrics(model, dimensions, form, ctx):
    records = model.by_type("IfcCoordinateOperation")
    if form == "no-georef":
        require(not records and not model.by_type("IfcProjectedCRS"), "invented CRS or operation")
        return {"entity": None}
    require(len(records) == 1 and len(model.by_type("IfcProjectedCRS")) == 1, "changed CRS operation count")
    op = records[0]
    factors = {"scaled": BASE, "signed": SIGNED, "identity": (1., 1., 1.)}.get(form)
    kind = "IfcMapConversionScaled" if factors is not None else "IfcMapConversion"
    require(op.is_a() == kind and op.SourceCRS == ctx, "changed model CRS operation class or source")
    crs = op.TargetCRS
    require(crs.is_a() == "IfcProjectedCRS" and
            (crs.Name, crs.GeodeticDatum, crs.VerticalDatum) ==
            ("Fixture horizontal and height", "Synthetic horizontal datum", "Synthetic vertical datum"),
            "changed supplied map CRS")
    require(crs.MapUnit.is_a() == "IfcSIUnit" and crs.MapUnit.Name == "METRE" and crs.MapUnit.Prefix is None,
            "changed supplied map unit")
    require((op.XAxisAbscissa, op.XAxisOrdinate) == (.6, .8), "changed authored map rotation")
    require((op.Eastings, op.Northings, op.OrthogonalHeight) == OFFSET, "changed authored map origin")
    scale = IFC_METRES[dimensions]
    if form in ("identity", "ordinary-implicit-units"):
        require(op.Scale is None, "invented unit scale")
    else:
        close(op.Scale, scale, "changed uniform map unit scale")
    expected = factors if factors is not None else (1., 1., 1.)
    actual = geolocation.get_helmert_transformation_parameters(model)
    require((actual.factor_x, actual.factor_y, actual.factor_z) == expected, "changed explicit axis factors or order")
    if factors is not None:
        require((op.FactorX, op.FactorY, op.FactorZ) == factors, "changed explicit axis factors or order")
    points = [FRAMES[5][3], FRAMES[6][3], (-2.5, 3.25, 1.125)]
    check = []
    for model_m in points:
        x, y, z = [v * f for v, f in zip(model_m, expected)]
        want = (OFFSET[0] + .6*x-.8*y, OFFSET[1]+.8*x+.6*y, OFFSET[2]+z)
        original = tuple(v/scale for v in model_m)
        got = geolocation.auto_xyz2enh(model, *original)
        close(got, want, "changed scale, rotation, translation or factor order")
        if all(expected):
            back = geolocation.auto_enh2xyz(model, *got)
            close(np.array(back)*scale, model_m, "changed reader map round trip")
        check.append({"source_metres": model_m, "map_metres": got})
    return {"entity": kind, "wire_scale": op.Scale, "axis_factors": factors,
            "coordinates": check, "round_trip": all(expected)}


def normalized_step(model, path, remove_factors=False):
    keep = {guid(n) for n in (1, *FRAMES, *range(15, 21))}
    text = re.sub(r"(FILE_NAME\('[^']*',)'[^']*'", r"\1'<UTC>'", path.read_text(), count=1)
    for r in model.by_type("IfcRoot"):
        if r.GlobalId not in keep:
            text = text.replace("'" + r.GlobalId + "'", "'<GENERATED>'")
    if remove_factors:
        pattern = r"(?m)^(#\d+)=IFCMAPCONVERSIONSCALED\(([^\n]+)\);$"
        text, count = re.subn(pattern, lambda m: m[1]+"=IFCMAPCONVERSION("+m[2].rsplit(',', 3)[0]+");", text)
        require(count == 1, "could not isolate exact scaled operation row")
    return hashlib.sha256(text.encode()).hexdigest()


def mutants(source, out):
    out.mkdir()
    details = {}
    controls = {
        "swapped-factors": "changed explicit axis factors", "wrong-vertical-factor": "changed explicit axis factors",
        "changed-map-rotation": "changed authored map rotation", "changed-uniform-scale": "changed uniform map unit scale",
        "changed-map-origin": "changed authored map origin", "changed-room-name": "changed supplied spatial name",
        "lost-storey-reference": "changed storey reference or containment", "changed-room-placement": "changed authored local placement",
        "changed-true-north": "changed explicit true north",
    }
    for name, why in controls.items():
        m = ifc.open(source)
        op = m.by_type("IfcMapConversionScaled")[0]
        if name == "swapped-factors":
            op.FactorX, op.FactorY = op.FactorY, op.FactorX
        if name == "wrong-vertical-factor":
            op.FactorZ = 1.75
        if name == "changed-map-rotation":
            op.XAxisAbscissa, op.XAxisOrdinate = .8, .6
        if name == "changed-uniform-scale":
            op.Scale = 2.
        if name == "changed-map-origin":
            op.Eastings += .25
        if name == "changed-room-name":
            m.by_guid(guid(6)).LongName = "Lost authored long name"
        if name == "lost-storey-reference":
            m.remove(m.by_guid(guid(20)))
        if name == "changed-room-placement":
            point = m.by_guid(guid(6)).ObjectPlacement.RelativePlacement.Location
            x, y, z = point.Coordinates
            point.Coordinates = [x, y, z+.125]
        if name == "changed-true-north":
            op.SourceCRS.TrueNorth.DirectionRatios = (2., -1.)
        dst = out/(name+".ifc")
        m.write(dst)
        try:
            altered = ifc.open(dst)
            _, ctx = local_metrics(altered, "m", False)
            map_metrics(altered, "m", "scaled", ctx)
        except AssertionError as error:
            require(why in str(error), f"{name}: {error}")
            details[name] = {"ifc_sha256": sha(dst), "diagnostic": str(error)}
        else:
            raise AssertionError(f"missed modified IFC {name}")
    return details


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
    names = ("IfcMapConversion", "IfcMapConversionScaled", "IfcCoordinateOperation", "IfcProjectedCRS",
             "IfcGeometricRepresentationContext")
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
    for name, dims, current_form, old_form, stdin in [
        ("scaled-m", "m", "scaled", "ordinary", False), ("scaled-mm", "mm", "scaled", "ordinary", True),
        ("scaled-ft", "ft", "scaled", "ordinary", False), ("signed-zero", "m", "signed", "ordinary", True),
        ("identity-no-unit-scale", "m", "identity", "ordinary-implicit-units", False),
        ("ordinary", "m", "ordinary", "ordinary", True), ("null-factors", "m", "null", "ordinary", False),
        ("no-georef", "m", "no-georef", "no-georef", True),
    ]:
        d = a.out/name
        d.mkdir()
        (d/"prior").mkdir()
        maps, locals_, inputs, files, models = [], [], [], [], []
        for exe, sub, form in [(a.exporter, "", current_form), (a.prior, "prior", old_form)]:
            p = d/sub
            script, result = p/"model.sculta", p/"house.ifc"
            script.write_text(source if name == "scaled-m" and not sub else render(source, form, dims))
            command = export(exe, script, result, stdin)
            require(command.returncode == 0 and result.is_file(), f"{name} {sub}: {command.stderr.decode()}")
            m = ifc.open(result)
            local, ctx = local_metrics(m, dims)
            maps.append(map_metrics(m, dims, form, ctx))
            locals_.append(local)
            inputs.append(sha(script))
            files.append(result)
            models.append(m)
            require(not express(m), f"{name} {sub}: IFC schema/EXPRESS finding")
        digests = [normalized_step(m, p, f["entity"] == "IfcMapConversionScaled")
                   for m, p, f in zip(models, files, maps)]
        require(locals_[0] == locals_[1] and digests[0] == digests[1], f"{name}: unrelated IFC change")
        paired[name] = {"input_sha256": inputs[0], "prior_input_sha256": inputs[1], "ifc_sha256": sha(files[0]),
                        "prior_ifc_sha256": sha(files[1]), "same_nonfactor_wire_sha256": digests[0],
                        "local": locals_[0], "map": maps[0], "prior_map": maps[1], "express_findings": [0, 0]}
        print(name, "passed", flush=True)
    strict = a.out/"rejected"
    strict.mkdir()
    bad_inputs = {"empty": [], "short": [1., 2.], "extra": [1., 2., 3., 4.], "string": [1., "two", 3.],
                  "null-component": [1., None, 3.], "object": {"x": 1, "y": 2, "z": 3}}
    rejected = {key: refuse(a.exporter, render(source, invalid=value), strict/key,
                            "georeferencing.map_conversion.axis_factors")
                for key, value in bad_inputs.items()}
    contrast = refuse(a.prior, source, a.out/"prior-rejection", "unknown field `axis_factors`")
    changed = mutants(a.out/"scaled-m"/"house.ifc", a.out/"mutations")
    require(sha(a.exporter) == a.sha256 and sha(a.prior) == a.prior_sha256, "ELF pin changed")
    result = {"qualified": True, "reader": ifc.version, "candidate_sha256": a.sha256,
              "prior_sha256": a.prior_sha256, "fixture_sha256": sha(a.fixture), "official_archive_sha256": sha(a.archive),
              "official_sources": source_refs(a.archive), "paired": paired, "actual_ifc_mutations": changed,
              "prior_rejection": contrast, "rejected": rejected}
    (a.out/"report.json").write_text(json.dumps(result, indent=2, sort_keys=True) + "\n")
    print(f"{len(paired)} paired models; {len(changed)} IFC mutations; {len(rejected)} atomic input refusals")


if __name__ == "__main__":
    main()
