#!/usr/bin/env python3
"""Independent IFC4X3_ADD2 readback of the combined-house Sculta fixture."""
import argparse
from decimal import Decimal
import hashlib
import json
from pathlib import Path
import re
import subprocess

import ifcopenshell as ifc
import ifcopenshell.geom
import ifcopenshell.validate
from ifcopenshell.util import placement, unit
from ifcopenshell.util.shape import get_faces, get_vertices, get_volume
import numpy as np

PINNED_READER = "0.9.0.post1"
SCENE_METRES = {"m": 1., "mm": .001, "ft": .3048}
IFC_METRES = {"m": 1., "mm": .001, "ft": 1.}
CLASSES = {1:"IfcProject", 2:"IfcBuilding", 3:"IfcBuildingStorey", 4:"IfcSlab", 5:"IfcWall", 6:"IfcWall",
           7:"IfcWall", 8:"IfcWall", 9:"IfcRoof", 10:"IfcOpeningElement", 11:"IfcDoor", 12:"IfcOpeningElement",
           13:"IfcWindow", 14:"IfcOpeningElement", 15:"IfcSpace", 16:"IfcSpatialZone",
           21:"IfcRelAggregates", 22:"IfcRelAggregates", 23:"IfcRelAggregates", 24:"IfcRelContainedInSpatialStructure",
           25:"IfcRelVoidsElement", 26:"IfcRelFillsElement", 27:"IfcRelVoidsElement", 28:"IfcRelFillsElement",
           29:"IfcRelVoidsElement", 30:"IfcRelReferencedInSpatialStructure"}
PANEL_BOUNDS = {
    4:([0,0,0],[7,5,.25]), 5:([0,0,.25],[7,.25,3]), 6:([0,4.75,.25],[7,5,3]),
    7:([0,.25,.25],[.25,4.75,3]), 8:([6.75,.25,.25],[7,4.75,3]), 9:([0,0,3],[7,5,3.125]),
    10:([.9375,-.125,.25],[2.0625,.375,2.375]), 11:([.9375,.0625,.25],[2.0625,.1875,2.375]),
    12:([4.125,-.125,1.125],[5.625,.375,2.375]), 13:([4.125,.0625,1.125],[5.625,.1875,2.375]),
    14:([5.5,3.8125,-.375],[6,4.1875,.625]), 15:([.25,.25,.25],[6.75,4.75,3]),
}
PLACEMENTS = {
    2:([12,9,0],-90), 3:([0,0,.25],90), 4:([1,2,0],90), 5:([1,0,.25],0), 6:([7,5,.25],180),
    7:([0,.25,.25],90), 8:([7,4.75,.25],-90), 9:([0,0,3],0), 11:([1.5,.125,.25],0),
    13:([4.875,.125,1.125],0), 15:([.25,.25,.25],0),
}
ROLES = {4:{"Body":"Tessellation","Reference":"SweptSolid"},
         5:{"Body":"Tessellation","Axis":"Curve3D"},
         9:{"Body":"Tessellation","Reference":"SweptSolid"},
         14:{"Reference":"Tessellation"}}
BODY_VOLUME = {n:float(np.prod(np.subtract(hi,lo))) for n,(lo,hi) in PANEL_BOUNDS.items()}
BODY_VOLUME[4] -= .5 * .375 * .25
NET_FRONT = BODY_VOLUME[5] - (1.125*2.125+1.5*1.25)*.25


def guid(n):
    return f"0h{n:020d}"


def require(condition, label):
    if not condition:
        raise AssertionError(label)


def close(got, expected, label):
    require(np.allclose(got,expected,rtol=0,atol=2e-8),f"{label}: {got} != {expected}")


def sha(file):
    with file.open("rb") as f:
        return hashlib.file_digest(f,"sha256").hexdigest()


def source_variant(source, dimensions, rebind=False, bad_host=False):
    opening = "# sculta-ifc:begin v1\n"
    code, meta = source.split(opening)
    payload = meta.split("# sculta-ifc:end",1)[0]
    data = json.loads("\n".join(line[2:] for line in payload.splitlines()))
    sc, native = SCENE_METRES[dimensions], IFC_METRES[dimensions]
    if dimensions != "m":
        def lengths(match):
            args = []
            for field in match[2].split(','):
                key,sep,n = field.rpartition('=')
                args.append(f"{key}{sep}{float(n)/sc:.17g}")
            return match[1]+"("+",".join(args)+")"
        code = re.sub(r"\b(box|move)\(([^()]+)\)",lengths,code).replace('units("m")',f'units("{dimensions}")')
        for entry in data["objects"]:
            if "placement" in entry:
                entry["placement"]["origin"]=[x/sc for x in entry["placement"]["origin"]]
            for field in ("overall_height","overall_width"):
                if field in entry:
                    entry[field] /= sc
        for entry in data["curve_representations"]:
            for line in entry["curves"]:
                line["points"] = [[x/sc for x in point] for point in line["points"]]
        for row in data["ifc_records"]:
            if row["entity"]=="IfcCartesianPoint":
                row["fields"]["Coordinates"]=[x/native for x in row["fields"]["Coordinates"]]
            elif row["entity"]=="IfcExtrudedAreaSolid":
                row["fields"]["Depth"]/=native
    if rebind:
        code=code.replace("window_fill","window_review")
        window=next(row for row in data["objects"] if row["id"]==guid(13))
        window["select"]["name"]="window_review"
        window["name"]="Front window reviewed"
    if bad_host:
        data["openings"][0]["host_id"]=guid(99)
    return code+opening+"# "+json.dumps(data)+"\n# sculta-ifc:end\n"


def export(exe,src,dst,stdin=False):
    return subprocess.run([exe,"export","--script","-" if stdin else src,"--out",dst],
                          input=src.read_bytes() if stdin else None,capture_output=True,timeout=60)


def mesh(entity, world=False):
    settings=ifcopenshell.geom.settings()
    if world:
        settings.set("use-world-coords",True)
    shape=ifcopenshell.geom.create_shape(settings,entity)
    geom=shape.geometry if hasattr(shape,"geometry") else shape
    return get_vertices(geom),get_faces(geom),float(get_volume(geom))


def exact_points(wire, curve, expected_local, to_m):
    require(len(curve.Points)==len(expected_local), "wrong authored polygon point count")
    for point, expected in zip(curve.Points, expected_local):
        token=wire[str(point.id())]
        value=[Decimal(x) for x in token.split(",")]
        close(np.array(point.Coordinates)*to_m,expected,"profile coordinates changed")
        require(value==[Decimal(str(x))/Decimal(str(to_m)) for x in expected],"profile STEP decimal changed")


def metrics(model,path,length_system,window_name="Front window", geometry=True):
    require(model.schema_identifier=="IFC4X3_ADD2","wrong FILE_SCHEMA")
    expected={guid(i):cls for i,cls in CLASSES.items()}
    authored_products={guid(i):CLASSES[i] for i in range(2,17)}
    require({e.GlobalId:e.is_a() for e in model.by_type("IfcProduct")}==authored_products,"added, lost, or retyped an authored product")
    roots={e.GlobalId:e for e in model.by_type("IfcRoot")}
    require(len(roots)==len(model.by_type("IfcRoot")),"duplicated GlobalId")
    require(all(g in roots and roots[g].is_a()==cl for g,cl in expected.items()),"missing authored GlobalId or wrong IFC class")
    generated=[e for g,e in roots.items() if g not in expected]
    require({e.is_a() for e in generated}=={"IfcPropertySet","IfcRelDefinesByProperties","IfcRelDeclares"},"unexpected generated IFC root")
    generated_props={e.Name for e in generated if e.is_a("IfcPropertySet")}
    require(generated_props=={"ScultaSourceIdentity","ScultaSourceGeometry","ScultaSourceAppearance"},"unexpected generated property family")
    obj=lambda n:model.by_guid(guid(n))
    to_m=unit.calculate_unit_scale(model)
    close(to_m,IFC_METRES[length_system],"IFC length conversion")
    for number,parent,child in [(21,1,2),(22,2,3),(23,3,15)]:
        r=obj(number)
        require(r.RelatingObject==obj(parent) and tuple(r.RelatedObjects)==(obj(child),),"changed project/building/storey/room aggregation")
    spatial=obj(24)
    require(spatial.RelatingStructure==obj(3) and set(spatial.RelatedElements)=={obj(i) for i in [4,5,6,7,8,9,11,13]},
            "changed explicit storey containment")
    for number,host,opening in [(25,5,10),(27,5,12),(29,4,14)]:
        r=obj(number)
        require(r.RelatingBuildingElement==obj(host) and r.RelatedOpeningElement==obj(opening),"changed opening host or aperture")
    for number,opening,filling in [(26,10,11),(28,12,13)]:
        r=obj(number)
        require(r.RelatingOpeningElement==obj(opening) and r.RelatedBuildingElement==obj(filling),"changed opening filling")
    zone, zone_link=obj(16),obj(30)
    require(zone.PredefinedType=="THERMAL" and zone.Representation is None,"changed authored thermal zone type or attached geometry")
    require(zone_link.RelatingStructure==zone and tuple(zone_link.RelatedElements)==(obj(15),),"changed authored thermal room membership")
    require(obj(13).Name==window_name,"window name/selector rebind failed")
    for n in (11,13):
        close([obj(n).OverallWidth*to_m,obj(n).OverallHeight*to_m],{11:[1.125,2.125],13:[1.5,1.25]}[n],"door or window dimensions")
    frames={}
    for n,(xyz,degrees) in PLACEMENTS.items():
        frame=placement.get_local_placement(obj(n).ObjectPlacement)
        close(frame[:3,3]*to_m,xyz,f"changed occurrence placement {n}")
        a=np.radians(degrees); dy, dx=np.sin(a),np.cos(a)
        close(frame[:3,:3],[[dx,-dy,0],[dy,dx,0],[0,0,1]],f"changed occurrence rotation {n}")
        frames[n]={"origin_m":(frame[:3,3]*to_m).tolist(),"yaw_deg":degrees}
    roles={n:{r.RepresentationIdentifier:r for r in obj(n).Representation.Representations} for n in range(4,16)}
    for n,mapping in roles.items():
        require(len(mapping)==len(obj(n).Representation.Representations),f"duplicate representation role {n}")
        require({r:v.RepresentationType for r,v in mapping.items()}==ROLES.get(n,{"Body":"Tessellation"}),f"changed representation role {n}")
    local=np.array([p.Coordinates for p in roles[5]["Axis"].Items[0].Points])*to_m
    front_transform=placement.get_local_placement(obj(5).ObjectPlacement)
    axis=(local @ front_transform[:3,:3].T + front_transform[:3,3]*to_m)
    close(axis,[[0,.125,.25],[7,.125,.25]],"front wall Axis moved")
    wire_points=dict(re.findall(r"(?m)^#(\d+)=IFCCARTESIANPOINT\(\(([^()]+)\)\);$",path.read_text()))
    polygons={4:[[-2,1],[-2,-6],[3,-6],[3,1],[-2,1]],9:[[0,0],[7,0],[7,5],[0,5],[0,0]]}
    for n,cls in [(4,"IfcArbitraryProfileDefWithVoids"),(9,"IfcArbitraryClosedProfileDef")]:
        solid=roles[n]["Reference"].Items[0]
        profile=solid.SweptArea
        require(profile.is_a()==cls and profile.ProfileType=="AREA",f"wrong authored profile {n}")
        require(profile.OuterCurve.is_a()=="IfcPolyline" and len(profile.OuterCurve.Points)==5,f"wrong authored polygon {n}")
        require((profile.OuterCurve.Points[0].id()==profile.OuterCurve.Points[-1].id()) == (n==9), f"closing point alias changed {n}")
        exact_points(wire_points,profile.OuterCurve,polygons[n],to_m)
    floor=roles[4]["Reference"].Items[0].SweptArea
    require(len(floor.InnerCurves)==1 and len(floor.InnerCurves[0].Points)==5,"wrong service void count/closure")
    exact_points(wire_points,floor.InnerCurves[0],[[1.8125,-4.5],[2.1875,-4.5],[2.1875,-5],[1.8125,-5],[1.8125,-4.5]],to_m)
    report={"project_length_m_per_unit":to_m,"authored_roots":sorted(expected),"authored_products":sorted(authored_products),
            "generated_property_names":sorted(generated_props),"placements":frames,"world_axis_m":axis.tolist(),"geometry":{}}
    if geometry:
        for n,r in roles.items():
            body=next(iter(r.values())) if n==14 else r["Body"]
            vertices,faces,volume=mesh(body.Items[0])
            close(volume,BODY_VOLUME[n],f"wrong geometry volume {n}")
            frame=placement.get_local_placement(obj(n).ObjectPlacement)
            xyz=vertices@frame[:3,:3].T+frame[:3,3]*to_m
            close([xyz.min(axis=0),xyz.max(axis=0)],PANEL_BOUNDS[n],f"wrong geometry bounds {n}")
            geom={"volume_m3":volume,"world_bounds_m":[xyz.min(axis=0).tolist(),xyz.max(axis=0).tolist()],
                  "body_mesh_sha256":hashlib.sha256(vertices.tobytes()+faces.tobytes()).hexdigest()}
            if n in (4,9):
                _,_,volume_ref=mesh(r["Reference"].Items[0]); close(volume_ref,BODY_VOLUME[n],f"wrong Reference volume {n}")
                geom["reference_volume_m3"]=volume_ref
            if n in (4,5):
                _,_,net=mesh(obj(n),True)
                close(net,NET_FRONT if n==5 else BODY_VOLUME[n],f"wrong hosted-opening geometry {n}")
                geom["reader_occurrence_volume_m3"]=net
            report["geometry"][n]=geom
        log=ifcopenshell.validate.json_logger();ifcopenshell.validate.validate(model,log,express_rules=True)
        require(not log.statements,f"schema/EXPRESS: {log.statements}")
        report["express_issue_count"]=0
    return report


def normalized(model,path):
    text=path.read_text()
    text=re.sub(r"(FILE_NAME\('[^']*',)'[^']*'",r"\1'<UTC>'",text,count=1)
    keep={guid(n) for n in CLASSES}
    for row in model.by_type("IfcRoot"):
        if row.GlobalId not in keep:
            text=text.replace("'"+row.GlobalId+"'","'<GENERATED>'")
    return hashlib.sha256(text.encode()).hexdigest()


def changes(source,out):
    out.mkdir()
    result={}
    for label,why in [("missing-roof-reference","changed representation role"),("rehost-window","changed opening host"),
                      ("rebind-door-filling","changed opening filling"),("moved-floor","changed occurrence placement"),
                      ("empty-zone-membership","changed authored thermal room membership"),("added-wall","added, lost, or retyped")]:
        m=ifc.open(source);g=lambda n:m.by_guid(guid(n))
        if label=="missing-roof-reference": g(9).Representation.Representations=g(9).Representation.Representations[:1]
        if label=="rehost-window": g(27).RelatingBuildingElement=g(6)
        if label=="rebind-door-filling": g(26).RelatedBuildingElement=g(13)
        if label=="moved-floor":
            point=g(4).ObjectPlacement.RelativePlacement.Location
            x,y,z=point.Coordinates; point.Coordinates=(x+.125,y,z)
        if label=="empty-zone-membership": g(30).RelatedElements=(g(3),)
        if label=="added-wall": m.create_entity("IfcWall",GlobalId=guid(61),Name="unexpected wall")
        path=out/(label+".ifc");m.write(path)
        try:
            metrics(ifc.open(path),path,"m",geometry=False)
        except AssertionError as error:
            require(why in str(error),f"{label}: {error}");result[label]={"diagnostic":str(error),"ifc_sha256":sha(path)}
        else:
            raise AssertionError(f"missed mutated IFC file: {label}")
    return result


def main():
    cli=argparse.ArgumentParser(description=__doc__)
    for field in ("exporter","prior","out","fixture"):
        cli.add_argument("--"+field,type=Path,required=True)
    for field in ("sha256","prior-sha256"):
        cli.add_argument("--"+field,required=True)
    a=cli.parse_args()
    a.out.mkdir()
    require(ifc.version==PINNED_READER,"unexpected reader version")
    require(sha(a.exporter)==a.sha256 and sha(a.prior)==a.prior_sha256,"incorrect ELF pin")
    source=a.fixture.read_text()
    paired={}
    for name,length_system,stdin,rebind in [("metre-file","m",False,False),("metre-stdin","m",True,False),
                                           ("millimetre-file","mm",False,False),("foot-file","ft",False,False),
                                           ("window-rebound","m",True,True)]:
        case=a.out/name;case.mkdir();pr=case/"prior";pr.mkdir()
        program=source if length_system=="m" and not rebind else source_variant(source,length_system,rebind)
        src=case/"model.sculta";src.write_text(program)
        new,prev=case/"house.ifc",pr/"house.ifc"
        for exe,path in [(a.exporter,new),(a.prior,prev)]:
            result=export(exe,src,path,stdin)
            require(result.returncode==0 and path.is_file(),f"{name}: {result.stderr.decode()}")
        m,old=ifc.open(new),ifc.open(prev)
        window="Front window reviewed" if rebind else "Front window"
        actual,baseline=metrics(m,new,length_system,window),metrics(old,prev,length_system,window)
        require(actual==baseline,"independent candidate/predecessor geometry or IFC graph changed")
        a_hash,b_hash=normalized(m,new),normalized(old,prev)
        require(a_hash==b_hash,"candidate/predecessor wire changed")
        paired[name]={"source_sha256":sha(src),"ifc_sha256":sha(new),"prior_ifc_sha256":sha(prev),
                      "normalized_ifc_sha256":a_hash,"readback":actual}
        print(name, actual["geometry"][5]["reader_occurrence_volume_m3"], flush=True)
    metre=paired["metre-file"]
    require(metre["normalized_ifc_sha256"]==paired["metre-stdin"]["normalized_ifc_sha256"],"file/stdin normalized results differ")
    ifc_mutations=changes(a.out/"metre-file"/"house.ifc",a.out/"mutations")
    bad=a.out/"bad-host.sculta";bad.write_text(source_variant(source,"m",bad_host=True))
    unexpected=a.out/"bad-host.ifc"
    error=export(a.exporter,bad,unexpected)
    require(error.returncode!=0 and not unexpected.exists() and guid(99) in error.stderr.decode(),"bad host created IFC or no diagnostic")
    unexpected.write_text("existing file")
    error2=export(a.exporter,bad,unexpected)
    require(error2.returncode!=0 and unexpected.read_text()=="existing file","bad host overwrote existing IFC")
    unexpected.unlink()
    require(sha(a.exporter)==a.sha256 and sha(a.prior)==a.prior_sha256,"ELF changed during proof")
    report={"reader":ifc.version,"candidate_sha256":a.sha256,"prior_sha256":a.prior_sha256,
            "fixture_sha256":sha(a.fixture),"qualified":True,"paired":paired,"actual_ifc_mutations":ifc_mutations,
            "invalid_host":error.stderr.decode().strip(),"existing_output_preserved":True}
    (a.out/"report.json").write_text(json.dumps(report,indent=2,sort_keys=True)+"\n")
    print(len(paired),"paired IFC exports;",len(ifc_mutations),"mutated IFC files detected; 1 atomic refusal")


if __name__=="__main__":
    main()
