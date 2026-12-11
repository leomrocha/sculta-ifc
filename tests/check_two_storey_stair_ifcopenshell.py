#!/usr/bin/env python3
"""Independent readback for an authored stair, its members and two storeys."""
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

from check_combined_house_ifcopenshell import PINNED_READER, SCENE_METRES, IFC_METRES, close, export, mesh, require, sha

CLASSES={1:"IfcProject",2:"IfcBuilding",3:"IfcBuildingStorey",4:"IfcBuildingStorey",5:"IfcSlab",6:"IfcSlab",
         7:"IfcStair",8:"IfcStairFlight",9:"IfcStairFlight",10:"IfcSlab",11:"IfcRailing",12:"IfcOpeningElement",
         21:"IfcRelAggregates",22:"IfcRelAggregates",23:"IfcRelContainedInSpatialStructure",24:"IfcRelContainedInSpatialStructure",
         25:"IfcRelAggregates",26:"IfcRelReferencedInSpatialStructure",27:"IfcRelVoidsElement",30:"IfcStairType",
         31:"IfcRelDefinesByType",32:"IfcStairFlightType",33:"IfcRelDefinesByType",34:"IfcRailingType",35:"IfcRelDefinesByType",
         36:"IfcPropertySet",37:"IfcRelDefinesByProperties",38:"IfcPropertySet",39:"IfcRelDefinesByProperties"}
NAMES={7:"TWO_STRAIGHT_RUN_STAIR",8:"STRAIGHT",9:"STRAIGHT",10:"LANDING",11:"GUARDRAIL",30:"TWO_STRAIGHT_RUN_STAIR",32:"STRAIGHT",34:"GUARDRAIL"}
MEMBERS=[8,9,10,11]
PLACEMENTS={2:([10,10,0],-90),3:([0,0,.25],90),4:([0,0,3.25],-90),7:([.5,1,.25],90),
            8:([.5,1,.25],0),9:([6.125,2.125,1.75],180),10:([2.75,1,1.5],0),11:([2.75,1,2.625],0)}
BOUNDS={5:([0,0,0],[7,5,.25]),6:([0,0,3],[7,5,3.25]),8:([.5,1,.25],[2.75,2.125,1.75]),
        9:([3.875,1,1.75],[6.125,2.125,3.25]),10:([2.75,1,1.5],[3.875,2.125,1.75]),
        11:([2.75,1,2.625],[3.875,1.0625,2.6875]),12:([.5,.9375,2.625],[6.125,2.1875,3.625])}
FLIGHT_VOL=1.125*.28125*.1875*sum(range(1,9))
VOLUMES={5:7*5*.25,6:(7*5-5.625*1.25)*.25,8:FLIGHT_VOL,9:FLIGHT_VOL,
         10:1.125*1.125*.25,11:1.125*.0625*.0625,12:5.625*1.25}


def guid(n):
    return f"0s{n:020d}"


def variant(source, dimensions, framed=True, bad=False):
    marker="# sculta-ifc:begin v1\n"
    code,tail=source.split(marker)
    payload=tail.split("# sculta-ifc:end",1)[0]
    data=json.loads("\n".join(line[2:] for line in payload.splitlines()))
    sc,wire=SCENE_METRES[dimensions],IFC_METRES[dimensions]
    if sc!=1:
        def lengths(match):
            args=[]
            for field in match[2].split(','):
                key,sep,n=field.rpartition('=')
                args.append(f"{key}{sep}{float(n)/sc:.17g}")
            return match[1]+"("+",".join(args)+")"
        code=re.sub(r"\b(box|move)\(([^()]+)\)",lengths,code).replace('units("m")',f'units("{dimensions}")')
        for entry in data["objects"]:
            if "placement" in entry:
                entry["placement"]["origin"]=[x/sc for x in entry["placement"]["origin"]]
        for entry in data["curve_representations"]:
            for curve in entry["curves"]:
                curve["points"]=[[x/sc for x in p] for p in curve["points"]]
        for props in data["property_sets"]:
            for prop in props["properties"]:
                if prop["value"]["type"]=="positive_length":
                    prop["value"]["value"]/=wire
    if not framed:
        next(o for o in data["objects"] if o["id"]==guid(7)).pop("placement")
    if bad:
        next(o for o in data["objects"] if o["id"]==guid(11))["select"]["name"]="missing_rail"
    return code+marker+"# "+json.dumps(data)+"\n# sculta-ifc:end\n"


def normalized(m,path):
    text=path.read_text()
    text=re.sub(r"(FILE_NAME\('[^']*',)'[^']*'",r"\1'<UTC>'",text,count=1)
    keep={guid(n) for n in CLASSES}
    for row in m.by_type("IfcRoot"):
        if row.GlobalId not in keep:
            text=text.replace("'"+row.GlobalId+"'","'<GENERATED>'")
    return hashlib.sha256(text.encode()).hexdigest()


def verify(m,dimensions,framed=True,geometry=True):
    require(m.schema_identifier=="IFC4X3_ADD2","wrong IFC schema")
    g=lambda n:m.by_guid(guid(n))
    authored={guid(n):t for n,t in CLASSES.items()}
    actual={x.GlobalId:x.is_a() for x in m.by_type("IfcProduct")}
    require(actual=={guid(n):CLASSES[n] for n in range(2,13)},"extra, lost or retyped product")
    root_count=m.by_type("IfcRoot"); roots={x.GlobalId:x.is_a() for x in root_count}
    require(len(roots)==len(root_count),"duplicate GlobalId")
    require(all(guid in roots and roots[guid]==kind for guid,kind in authored.items()),"wrong authored IFC root identity")
    require(set(roots[k] for k in roots.keys()-authored.keys())=={"IfcPropertySet","IfcRelDefinesByProperties","IfcRelDeclares"},"unexpected technical relationship or metadata")
    scale=unit.calculate_unit_scale(m);close(scale,IFC_METRES[dimensions],"wrong IFC length units")
    for n,label in NAMES.items():
        require(g(n).PredefinedType==label,f"changed authored predefined type {n}")
    for num,parent,children in [(21,1,[2]),(22,2,[3,4]),(25,7,MEMBERS)]:
        r=g(num)
        require(r.RelatingObject==g(parent) and set(r.RelatedObjects)=={g(x) for x in children},"changed aggregate members or parent")
    for num,parent,children in [(23,3,[5,7]),(24,4,[6])]:
        r=g(num)
        require(r.RelatingStructure==g(parent) and set(r.RelatedElements)=={g(x) for x in children},"changed contained members or parent")
    upper=g(26)
    require(upper.RelatingStructure==g(4) and tuple(upper.RelatedElements)==(g(7),),"changed upper-storey reference")
    opening=g(27)
    require(opening.RelatingBuildingElement==g(6) and opening.RelatedOpeningElement==g(12),"changed precut stairwell opening host")
    for num,ty,members in [(31,30,[7]),(33,32,[8,9]),(35,34,[11])]:
        r=g(num)
        require(r.RelatingType==g(ty) and set(r.RelatedObjects)=={g(x) for x in members},"changed authored reusable type assignment")
    for p,r,targets,values in [(36,37,[8,9],{"NumberOfRiser":("IfcCountMeasure",8),"NumberOfTreads":("IfcCountMeasure",8),
                                             "RiserHeight":("IfcPositiveLengthMeasure",.1875),"TreadLength":("IfcPositiveLengthMeasure",.28125)}),
                               (38,39,[11],{"Height":("IfcPositiveLengthMeasure",.9375),"IsExternal":("IfcBoolean",False)})]:
        props={x.Name:x for x in g(p).HasProperties}
        require(set(props)==values.keys(),"changed authored property members")
        require(g(r).RelatingPropertyDefinition==g(p) and set(g(r).RelatedObjects)=={g(x) for x in targets},"changed authored property assignment")
        for name,(nominal,value) in values.items():
            v=props[name]
            require(v.NominalValue.is_a()==nominal and v.Unit is None,"changed authored property IFC type or implicit unit")
            got=v.NominalValue.wrappedValue
            require(got==value if nominal!="IfcPositiveLengthMeasure" else abs(float(got)*scale-value)<2e-8,"changed authored property value")
    for n in [8,9]:
        r=g(n)
        require((r.NumberOfRisers,r.NumberOfTreads,r.RiserHeight,r.TreadLength)==(None,)*4,
                "legacy stair-flight slot populated instead of authored property set")
    stair=g(7)
    require(stair.Representation is None,"added a Body or representation to the decomposed stair")
    require((stair.ObjectPlacement is not None)==framed,"added or removed authored stair frame")
    if framed:
        require(stair.ObjectPlacement.PlacementRelTo==g(3).ObjectPlacement,"stair frame no longer in lower-storey frame")
    frames={}
    for n,(origin,yaw) in PLACEMENTS.items():
        if n==7 and not framed:
            continue
        f=g(n).ObjectPlacement
        if n in MEMBERS:
            require(f.PlacementRelTo==stair.ObjectPlacement,"component lost authored stair-frame binding")
        xf=placement.get_local_placement(f)
        close(xf[:3,3]*scale,origin,f"world placement moved {n}")
        theta=np.radians(yaw);dx,dy=np.cos(theta),np.sin(theta)
        close(xf[:3,:3],[[dx,-dy,0],[dy,dx,0],[0,0,1]],f"world rotation moved {n}")
        frames[n]={"origin_m":(xf[:3,3]*scale).tolist(),"yaw_deg":yaw}
    roles={n:{r.RepresentationIdentifier:r for r in g(n).Representation.Representations} for n in BOUNDS}
    for n,listed in roles.items():
        expect={"Reference":"Tessellation"} if n==12 else {"Body":"Tessellation","Axis":"Curve3D"} if n==8 else {"Body":"Tessellation"}
        require({name:r.RepresentationType for name,r in listed.items()}==expect,"changed representation role")
    axis_item=roles[8]["Axis"].Items[0]
    axis=np.array([p.Coordinates for p in axis_item.Points])*scale
    xf=placement.get_local_placement(g(8).ObjectPlacement)
    axis=axis@xf[:3,:3].T+xf[:3,3]*scale
    close(axis,[[.5,1.5625,.25],[2.75,1.5625,1.75]],"lower flight Axis moved")
    result={"products":sorted(actual),"authored_roots":sorted(authored),"world_frames":frames,
            "stair_frame_authored":framed,"project_length_m_per_unit":scale,"geometry":{},"world_axis":axis.tolist()}
    if geometry:
        for n,bounds in BOUNDS.items():
            item=next(iter(roles[n].values())).Items[0]
            if n==8: item=roles[n]["Body"].Items[0]
            v,f,volume=mesh(item)
            xf=placement.get_local_placement(g(n).ObjectPlacement)
            world=v@xf[:3,:3].T+xf[:3,3]*scale
            close([world.min(axis=0),world.max(axis=0)],bounds,f"world geometry moved {n}")
            close(volume,VOLUMES[n],f"volume changed {n}")
            # Compare world geometry between omission and relative-placement cases
            # without depending on the reader's vertex order or signed zero.
            q=np.rint(world*1e9).astype(np.int64)
            tris=sorted(tuple(sorted(tuple(q[i]) for i in tri)) for tri in f)
            digest=hashlib.sha256(np.array(tris,dtype=np.int64).tobytes()).hexdigest()
            result["geometry"][n]={"volume_m3":volume,"world_bounds_m":[world.min(axis=0).tolist(),world.max(axis=0).tolist()],
                                   "world_triangles_nm_sha256":digest}
        _,_,upper_vol=mesh(g(6),True)
        close(upper_vol,VOLUMES[6],"Reference stairwell was subtracted twice")
        result["upper_floor_reader_volume_m3"]=upper_vol
        log=ifcopenshell.validate.json_logger();ifcopenshell.validate.validate(m,log,express_rules=True)
        require(not log.statements,f"schema/EXPRESS: {log.statements}")
        result["express_issue_count"]=0
    return result


def changes(source,out):
    out.mkdir()
    result={}
    for label,why in [("wrong-upper-reference","changed upper-storey reference"),("detached-flight-frame","lost authored stair-frame"),
                      ("missing-landing","changed aggregate"),("wrong-rail-type","changed authored predefined type"),
                      ("wrong-stairwell-floor","changed precut stairwell opening host"),("legacy-riser-slot","legacy stair-flight slot populated"),
                      ("extra-stair","extra, lost or retyped product")]:
        m=ifc.open(source);g=lambda n:m.by_guid(guid(n))
        if label=="wrong-upper-reference":g(26).RelatingStructure=g(3)
        if label=="detached-flight-frame":g(8).ObjectPlacement.PlacementRelTo=None
        if label=="missing-landing":g(25).RelatedObjects=tuple(x for x in g(25).RelatedObjects if x!=g(10))
        if label=="wrong-rail-type":g(11).PredefinedType="BALUSTRADE"
        if label=="wrong-stairwell-floor":g(27).RelatingBuildingElement=g(5)
        if label=="legacy-riser-slot":g(8).NumberOfRisers=8
        if label=="extra-stair":m.create_entity("IfcStair",GlobalId=guid(97),Name="unexpected stair")
        target=out/(label+".ifc");m.write(target)
        try:verify(ifc.open(target),"m",geometry=False)
        except AssertionError as error:
            require(why in str(error),f"{label}: {error}");result[label]={"diagnostic":str(error),"ifc_sha256":sha(target)}
        else:raise AssertionError(f"missed mutated IFC file: {label}")
    return result


def archive_sources(archive):
    ids=["IfcStair","IfcStairFlight","IfcRailing","IfcRelAggregates","IfcRelReferencedInSpatialStructure",
         "Pset_StairFlightCommon","Pset_RailingCommon"]
    with ZipFile(archive) as z:
        return {name:hashlib.sha256(z.read(f"IFC4_3/HTML/lexical/{name}.htm")).hexdigest() for name in ids}


def main():
    p=argparse.ArgumentParser(description=__doc__)
    for field in ("exporter","prior","out","fixture","archive"):p.add_argument("--"+field,type=Path,required=True)
    for field in ("sha256","prior-sha256"):p.add_argument("--"+field,required=True)
    a=p.parse_args();a.out.mkdir()
    require(ifc.version==PINNED_READER,"unexpected reader version")
    require(sha(a.exporter)==a.sha256 and sha(a.prior)==a.prior_sha256,"incorrect ELF pin")
    source=a.fixture.read_text();paired={}
    for label,dimensions,framed,stdin in [("metre","m",True,False),("millimetre-stdin","mm",True,True),
                                          ("foot","ft",True,False),("no-authored-frame","m",False,False)]:
        folder=a.out/label;folder.mkdir();earlier=folder/"prior";earlier.mkdir()
        src=folder/"model.sculta";src.write_text(source if label=="metre" else variant(source,dimensions,framed))
        current,previous=folder/"stairs.ifc",earlier/"stairs.ifc"
        for exe,path in [(a.exporter,current),(a.prior,previous)]:
            out=export(exe,src,path,stdin)
            require(out.returncode==0 and path.is_file(),f"{label}: {out.stderr.decode()}")
        m,b=ifc.open(current),ifc.open(previous)
        checked=verify(m,dimensions,framed)
        require(checked==verify(b,dimensions,framed),"candidate and prior readback differ")
        canon=normalized(m,current)
        require(canon==normalized(b,previous),"candidate and prior wire differ")
        paired[label]={"source_sha256":sha(src),"ifc_sha256":sha(current),"prior_ifc_sha256":sha(previous),
                       "normalized_ifc_sha256":canon,"readback":checked}
        print(label,[checked["geometry"][n]["volume_m3"] for n in MEMBERS],flush=True)
    framed,unframed=[paired[tag]["readback"] for tag in ["metre","no-authored-frame"]]
    for n in MEMBERS:
        a_geom,b_geom=framed["geometry"][n],unframed["geometry"][n]
        require(a_geom["world_triangles_nm_sha256"]==b_geom["world_triangles_nm_sha256"],"omitting stair frame moved world mesh")
        close(a_geom["volume_m3"],b_geom["volume_m3"],"omitting stair frame changed volume")
    actual_ifc_changes=changes(a.out/"metre"/"stairs.ifc",a.out/"mutations")
    faulty=a.out/"stale.sculta";faulty.write_text(variant(source,"m",bad=True));dest=a.out/"stale.ifc"
    refusal=export(a.exporter,faulty,dest)
    require(refusal.returncode!=0 and not dest.exists() and b"matches no occurrence" in refusal.stderr,"stale selector did not refuse atomically")
    dest.write_text("existing data")
    require(export(a.exporter,faulty,dest).returncode!=0 and dest.read_text()=="existing data","stale selector overwrote a file")
    dest.unlink()
    require(sha(a.exporter)==a.sha256 and sha(a.prior)==a.prior_sha256,"ELF changed during proof")
    report={"reader":ifc.version,"candidate_sha256":a.sha256,"prior_sha256":a.prior_sha256,"fixture_sha256":sha(a.fixture),
            "official_archive_sha256":sha(a.archive),"official_sources":archive_sources(a.archive),"qualified":True,
            "evidence_only":True,"paired":paired,"unaltered_world_mesh_when_stair_frame_omitted":True,
            "actual_ifc_mutations":actual_ifc_changes,"stale_selector":refusal.stderr.decode().strip(),"existing_output_preserved":True}
    (a.out/"report.json").write_text(json.dumps(report,indent=2,sort_keys=True)+"\n")
    print(len(paired),"paired IFC exports;",len(actual_ifc_changes),"mutated IFC files detected; 1 atomic refusal")


if __name__=="__main__":
    main()
