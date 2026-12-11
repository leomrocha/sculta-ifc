#!/usr/bin/env python3
"""Verify an authored IFC4X3_ADD2 rectangular taper attachment and independent Body."""
import argparse
from collections import Counter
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
DECIMAL = re.compile(r"(?<![A-Za-z0-9_])[-+]?(?:\d+(?:\.\d*)?|\.\d+)(?![A-Za-z0-9_])")
CLASSES = {1:"IfcProject",2:"IfcBuilding",3:"IfcBuildingStorey",4:"IfcColumn",5:"IfcBeam",
           20:"IfcRelAggregates",21:"IfcRelAggregates",22:"IfcRelContainedInSpatialStructure"}
FRAMES = {2:[12,10,0],3:[0,0,0],4:[2,1,.125],5:[2,1,3.125]}


def g(n):
    return f"0V{n:020d}"


def case_source(template, length, mode, invalid=None):
    geometry, annotation = template.split(HEADER)
    payload = annotation.split(FOOTER)[0]
    value = json.loads("\n".join(line[2:] for line in payload.splitlines()))
    objects, records = value["objects"], value["ifc_records"]
    shape, start, end, direction, solid_point, _ = records
    if mode in ("raw","raw-offset","raw-nonunit","plain"):
        del objects[2]["reference_swept_solid"]
    if mode == "plain":
        value["ifc_records"] = []
    if mode == "null":
        objects[2]["reference_swept_solid"] = None
    if mode == "straight":
        shape["entity"] = "IfcExtrudedAreaSolid"
        del shape["fields"]["EndSweptArea"]
        del records[2]
    if mode in ("offset","raw-offset"):
        end["fields"]["Position"] = {"ref":"end-frame"}
        records.extend([
            {"key":"end-origin","entity":"IfcCartesianPoint","fields":{"Coordinates":[.125,-.0625]}},
            {"key":"end-frame","entity":"IfcAxis2Placement2D","fields":{"Location":{"ref":"end-origin"}}},
        ])
    if mode in ("nonunit","raw-nonunit"):
        direction["fields"]["DirectionRatios"] = [0,0,2]
    if invalid == "missing-end":
        del shape["fields"]["EndSweptArea"]
    elif invalid == "unknown-end":
        shape["fields"]["EndSweptArea"] = {"ref":"missing-end"}
    elif invalid == "wrong-end-class":
        end["entity"] = "IfcCircleProfileDef"
        end["fields"] = {"ProfileType":"AREA","Radius":.125}
    elif invalid == "end-not-area":
        end["fields"]["ProfileType"] = "CURVE"
    elif invalid == "zero-end-x":
        end["fields"]["XDim"] = 0
    elif invalid == "end-placement-3d":
        end["fields"]["Position"] = {"ref":"raw-frame"}
    elif invalid == "zero-depth":
        shape["fields"]["Depth"] = 0
    elif invalid == "inplane-direction":
        direction["fields"]["DirectionRatios"] = [1,0,0]
    factor = SCENE_METRES[length]
    native = IFC_METRES[length]
    if length != "m":
        geometry = DECIMAL.sub(lambda m: format(float(m[0])/factor, ".17g"), geometry)
        geometry = geometry.replace('units("m")', f'units("{length}")')
        for obj in objects:
            obj["placement"]["origin"] = [p/factor for p in obj["placement"]["origin"]]
        for row in value["ifc_records"]:
            fields = row["fields"]
            for field in ("XDim","YDim","Depth"):
                if field in fields:
                    fields[field] /= native
            if row["entity"] == "IfcCartesianPoint":
                fields["Coordinates"] = [p/native for p in fields["Coordinates"]]
    return geometry + HEADER + "# " + json.dumps(value) + "\n" + FOOTER


def unique_volume(vertices, faces):
    triples = {}
    for a,b,c in faces:
        orientation = int(a),int(b),int(c)
        triples.setdefault(tuple(sorted(orientation)),orientation)
    edges = Counter(tuple(sorted((a,b))) for face in triples.values()
                    for a,b in zip(face,face[1:]+face[:1]))
    require(set(edges.values()) == {2}, "reference geometry is not closed after cap de-duplication")
    volume = abs(sum(float(np.dot(vertices[a],np.cross(vertices[b],vertices[c])))
                     for a,b,c in triples.values()))/6
    return volume,len(triples)


def solid_readback(taper, scale, offset, nonunit, read_mesh):
    report = {}
    for profile, name, xy, origin in [
        (taper.SweptArea,"Start rectangle",[.75,.5],None),
        (taper.EndSweptArea,"End rectangle",[.375,.25],[.125,-.0625] if offset else None),
    ]:
        require(profile.is_a()=="IfcRectangleProfileDef" and profile.ProfileType=="AREA",
                "changed rectangular AREA profile")
        require(profile.ProfileName==name,"changed start/end topology assignment")
        close(np.array([profile.XDim,profile.YDim])*scale,xy,"changed authored profile dimensions")
        if origin is None:
            require(profile.Position is None,"invented profile position")
        else:
            require(profile.Position is not None and profile.Position.RefDirection is None,
                    "changed authored end profile position")
            close(np.array(profile.Position.Location.Coordinates)*scale,origin,"moved end profile frame")
        report[name] = {"dimensions_m":xy,"origin_m":origin}
    close(taper.Depth*scale,3.,"changed authored taper depth")
    require(taper.Position is not None and taper.Position.Axis is None
            and taper.Position.RefDirection is None,"changed optional solid frame slots")
    close(np.array(taper.Position.Location.Coordinates)*scale,[0,0,0],"changed solid frame location")
    ratio = [0,0,2 if nonunit else 1]
    require(tuple(taper.ExtrudedDirection.DirectionRatios)==tuple(ratio),"changed direction ratios")
    report.update(depth_m=3., direction=ratio)
    if read_mesh and not nonunit:
        vertices,faces,reader_volume = mesh(taper,True)
        start = sorted((x,y) for x,y,z in vertices if abs(z)<2e-8)
        end = sorted((x,y) for x,y,z in vertices if abs(z-3)<2e-8)
        offset_xy = [.125,-.0625] if offset else [0,0]
        close(start,sorted((x,y) for x in (-.375,.375) for y in (-.25,.25)),
              "changed start corner set")
        close(end,sorted((x+offset_xy[0],y+offset_xy[1])
                         for x in (-.1875,.1875) for y in (-.125,.125)),
              "changed end corner set")
        precise,distinct = unique_volume(vertices,faces)
        close(precise,.65625,"independent de-duplicated closed taper volume")
        report["reader_geometry"]={"meshed_vertices":len(vertices),"reported_triangles":len(faces),
                            "distinct_triangles":distinct,"direct_reported_volume_m3":reader_volume,
                            "deduplicated_volume_m3":precise}
    return report


def graph(path, length, mode, detailed=True):
    model = ifc.open(path)
    scale = IFC_METRES[length]
    require(model.schema_identifier=="IFC4X3_ADD2","wrong IFC schema")
    close(unit.calculate_unit_scale(model),scale,"wrong model unit")
    def at(n):
        return model.by_guid(g(n))
    roots = model.by_type("IfcRoot")
    found = {row.GlobalId:row.is_a() for row in roots if re.fullmatch(r"0V[0-9]{20}",row.GlobalId)}
    require(found=={g(n):cls for n,cls in CLASSES.items()},"changed authored occurrence/relationship identities")
    generated = [row for row in roots if row.GlobalId not in found]
    require({row.is_a() for row in generated}=={"IfcPropertySet","IfcRelDefinesByProperties","IfcRelDeclares"},
            "unexpected generated IFC root")
    require(len(model.by_type("IfcColumn"))==len(model.by_type("IfcBeam"))==1,"invented building member")
    for rel,parent,child in [(20,1,2),(21,2,3)]:
        row=at(rel)
        require(row.RelatingObject==at(parent) and tuple(row.RelatedObjects)==(at(child),),
                "changed authored spatial structure")
    require(at(22).RelatingStructure==at(3) and tuple(at(22).RelatedElements)==(at(4),at(5)),
            "changed original storey containment")
    for k,target in FRAMES.items():
        frame = placement.get_local_placement(at(k).ObjectPlacement)
        close(frame[:3,3]*scale,target,"changed authored world placement")
        close(frame[:3,:3],np.eye(3),"changed authored world orientation")
    info, body = {}, {}
    for k in (4,5):
        row=at(k)
        rep=row.Representation.Representations
        expected=[("Body","Tessellation")]
        if k==4 and mode in ("native","offset","nonunit"):
            expected.append(("Reference","AdvancedSweptSolid"))
        if k==4 and mode=="straight":
            expected.append(("Reference","SweptSolid"))
        require([(v.RepresentationIdentifier,v.RepresentationType) for v in rep]==expected,
                "changed Body or Reference representation type")
        require(len(rep[0].Items)==1 and rep[0].Items[0].is_a("IfcTessellatedFaceSet"),
                "changed native Body representation item")
        if detailed:
            vertices,faces,vo=mesh(rep[0].Items[0],True)
            bounds=[vertices.min(axis=0).tolist(),vertices.max(axis=0).tolist()]
            body[k]=(vertices,faces)
            info[str(k)]={"local_bounds_m":bounds,"body_volume_m3":vo,"faces":len(faces)}
    taper_objects = model.by_type("IfcExtrudedAreaSolidTapered")
    expect_taper = mode not in ("plain","straight")
    require(len(taper_objects)==int(expect_taper),"lost or duplicated authored taper resource")
    report={"family":found,"unit_scale_m":scale,"bodies":info,"world_origins_m":FRAMES}
    if expect_taper:
        taper=taper_objects[0]
        links=[row for row in model.get_inverse(taper) if row.is_a("IfcShapeRepresentation")]
        if mode in ("native","offset","nonunit"):
            ref=at(4).Representation.Representations[1]
            require(links==[ref] and tuple(ref.Items)==(taper,),"wrong exact taper Reference binding")
        else:
            require(not links,"invented a taper Reference on a raw model")
        report["taper"]=solid_readback(taper,scale,"offset" in mode,"nonunit" in mode,detailed)
    if detailed:
        log=validator.json_logger()
        validator.validate(path,log,express_rules=True)
        require(not log.statements,f"schema/EXPRESS findings: {log.statements}")
        report["express_findings"]=0
    return model,report,body


def normalized(model,path):
    text=re.sub(r"FILE_NAME\([^\n]*\);","FILE_NAME(<fixture>);",path.read_text(),count=1)
    for row in model.by_type("IfcRoot"):
        if not re.fullmatch(r"0V[0-9]{20}",row.GlobalId):
            text=text.replace("'"+row.GlobalId+"'","'<GENERATED>'")
    return hashlib.sha256(text.encode()).hexdigest()


def succeeded(exe,source,path,stdin):
    ret=export(exe,source,path,stdin)
    require(ret.returncode==0 and path.is_file(),f"{source}: {ret.stderr.decode()}")


def refused(exe,source,directory,why):
    target=directory/"must-not-write.ifc"
    first=export(exe,source,target)
    diagnostic=first.stderr.decode().strip()
    require(first.returncode!=0 and not target.exists() and why in diagnostic,
            f"missing refusal or wrong diagnostic {source}: {diagnostic}")
    text=b"existing output must not change\n"
    target.write_bytes(text)
    second=export(exe,source,target)
    require(second.returncode!=0 and why in second.stderr.decode()
            and target.read_bytes()==text,f"invalid source overwrote {target}")
    target.unlink()
    return {"diagnostic":diagnostic,"source_sha256":sha(source),"existing_output_preserved":True}


def mutate(path,out):
    out.mkdir()
    controls = [
        ("tapertype-as-straight","changed Body or Reference representation type"),
        ("wrong-end-size","changed authored profile dimensions"),
        ("discard-reference","changed Body or Reference representation type"),
        ("replace-native-body","changed native Body representation item"),
        ("move-native-column","changed authored world placement"),
        ("lose-native-containment","changed original storey containment"),
    ]
    reply={}
    for label,why in controls:
        model=ifc.open(path)
        root=model.by_guid(g(4))
        representation=root.Representation
        body,reference=representation.Representations
        solid=reference.Items[0]
        if label=="tapertype-as-straight":
            reference.RepresentationType="SweptSolid"
        elif label=="wrong-end-size":
            solid.EndSweptArea.XDim=.5
        elif label=="discard-reference":
            representation.Representations=(body,)
        elif label=="replace-native-body":
            body.Items=reference.Items
        elif label=="move-native-column":
            point=root.ObjectPlacement.RelativePlacement.Location
            x,y,z=point.Coordinates
            point.Coordinates=(x+.125,y,z)
        elif label=="lose-native-containment":
            model.by_guid(g(22)).RelatedElements=(model.by_guid(g(5)),)
        dest=out/(label+".ifc")
        model.write(dest)
        try:
            graph(dest,"m","native",detailed=False)
        except AssertionError as error:
            require(why in str(error),f"{label}: {error}")
            control={"diagnostic":str(error),"ifc_sha256":sha(dest)}
        else:
            raise AssertionError(f"mutation survived: {label}")
        if label=="tapertype-as-straight":
            log=validator.json_logger()
            validator.validate(dest,log,express_rules=True)
            finding=next((x for x in log.statements if "CorrectItemsForType" in str(x)),None)
            require(finding is not None,"independent IFC EXPRESS missed incorrect taper representation")
            control["express_rule"]="IfcShapeRepresentation.CorrectItemsForType"
        reply[label]=control
    return reply


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    for key in ("exporter","prior","out","fixture"):
        parser.add_argument("--"+key,type=Path,required=True)
    for key in ("sha256","prior-sha256"):
        parser.add_argument("--"+key,required=True)
    arg=parser.parse_args()
    require(ifc.version==PINNED_READER,"unexpected reader")
    require(sha(arg.exporter)==arg.sha256 and sha(arg.prior)==arg.prior_sha256,"ELF pin changed")
    arg.out.mkdir()
    fixture=arg.fixture.read_text()
    paired={}
    for label,length,now,old,stdin in [
        ("metre-taper","m","native","raw",False),
        ("millimetre-taper","mm","native","raw",False),
        ("feet-taper-stdin","ft","native","raw",True),
        ("separate-end-frame","m","offset","raw-offset",False),
        ("nonunit-direction-wire","m","nonunit","raw-nonunit",False),
        ("straight-additive-role","m","straight","straight",False),
        ("raw-unchanged","m","raw","raw",False),
        ("null-unchanged","m","null","raw",False),
        ("plain-unchanged","m","plain","plain",False),
    ]:
        stage=arg.out/label
        stage.mkdir()
        (stage/"prior").mkdir()
        current, previous=stage/"model.sculta",stage/"prior/model.sculta"
        current.write_text(case_source(fixture,length,now))
        previous.write_text(case_source(fixture,length,old))
        output, earlier=stage/"model.ifc",stage/"prior/model.ifc"
        succeeded(arg.exporter,current,output,stdin)
        succeeded(arg.prior,previous,earlier,stdin)
        m,r,mesh_now=graph(output,length,now)
        prev,r_old,mesh_old=graph(earlier,length,old)
        for k, (points,faces) in mesh_now.items():
            old_points,old_faces=mesh_old[k]
            close(points,old_points,f"{label}: original Body vertices changed {k}")
            require(np.array_equal(faces,old_faces),f"{label}: original Body topology changed {k}")
        require(r==r_old,f"{label}: prior identity, authored resource or Body properties changed")
        digest,old_digest=normalized(m,output),normalized(prev,earlier)
        unchanged=now not in ("native","offset","nonunit")
        if unchanged:
            require(digest==old_digest,f"{label}: prior wire changed")
        paired[label]={"source_sha256":sha(current),"prior_source_sha256":sha(previous),
                       "ifc_sha256":sha(output),"prior_ifc_sha256":sha(earlier),
                       "normalized_ifc_sha256":digest,"prior_normalized_ifc_sha256":old_digest,
                       "unchanged_wire_required":unchanged,"readback":r,"prior_readback":r_old}
        print(label,"passed",flush=True)
    directory=arg.out/"rejected"
    directory.mkdir()
    contrast=refused(arg.prior,arg.out/"metre-taper/model.sculta",directory,
                     "has IFC class IfcExtrudedAreaSolidTapered")
    failures={}
    for label,why in [
        ("missing-end",".EndSweptArea"),("unknown-end","unknown authored IFC record reference"),
        ("wrong-end-class","expected authored IfcRectangleProfileDef"),
        ("end-not-area",".EndSweptArea.ProfileType"),("zero-end-x",".EndSweptArea.XDim"),
        ("end-placement-3d",".EndSweptArea.Position"),("zero-depth",".Depth"),
        ("inplane-direction","requires nonzero local Z"),
    ]:
        src=directory/(label+".sculta")
        src.write_text(case_source(fixture,"m","native",label))
        failures[label]=refused(arg.exporter,src,directory,why)
    mutations=mutate(arg.out/"metre-taper/model.ifc",arg.out/"mutations")
    require(sha(arg.exporter)==arg.sha256 and sha(arg.prior)==arg.prior_sha256,"ELF changed during proof")
    report={"reader":ifc.version,"candidate_sha256":arg.sha256,"prior_sha256":arg.prior_sha256,
            "fixture_sha256":sha(arg.fixture),"qualified":True,"paired":paired,
            "actual_ifc_mutations":mutations,"atomic_refusals":failures,"prior_native_refusal":contrast,
            "direction_check":"Exact authored ratios only for non-unit input; pinned reader multiplies extent by ratio norm.",
            "cap_reader_check":"Pinned reader may triangulate caps twice; the verifier reports raw and deduplicated values."}
    (arg.out/"report.json").write_text(json.dumps(report,indent=2,sort_keys=True)+"\n")
    print(len(paired),"paired exports;",len(failures),"native atomic refusals;",len(mutations),"IFC mutations")


if __name__=="__main__":
    main()
