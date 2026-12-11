#!/usr/bin/env python3
"""Verify authored IFC room groups and unchanged room model from actual IFC."""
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

HEADER="# sculta-ifc:begin v1\n"; FOOTER="# sculta-ifc:end\n"
DECIMAL=re.compile(r"(?<![A-Za-z0-9_])[-+]?(?:\d+(?:\.\d*)?|\.\d+)(?![A-Za-z0-9_])")
CLASSES={1:"IfcProject",2:"IfcBuilding",3:"IfcBuildingStorey",4:"IfcSpace",5:"IfcSpace",6:"IfcSpace",
         7:"IfcWall",8:"IfcZone",9:"IfcZone",10:"IfcGroup",11:"IfcSpatialZone",12:"IfcZone",
         15:"IfcRelAggregates",16:"IfcRelAggregates",17:"IfcRelAggregates",
         18:"IfcRelContainedInSpatialStructure",19:"IfcRelAssignsToGroup",20:"IfcRelAssignsToGroup",
         21:"IfcRelAssignsToGroup",22:"IfcRelReferencedInSpatialStructure",23:"IfcRelAssignsToGroup"}
FRAMES={2:[12,10,0],3:[0,0,0],4:[1,1,0],5:[3,1,0],6:[5,1,0],7:[3,0,0]}

def g(n):
    return f"0Z{n:020d}"


def source(template,length,mode,bad=None):
    geometry,annotation=template.split(HEADER)
    payload=annotation.split(FOOTER)[0]
    value=json.loads("\n".join(line[2:] for line in payload.splitlines()))
    objects=value["objects"]; relations=value["relationships"]
    if "nested" in mode:
        objects.append({"id":g(12),"ifc_class":"IfcZone","long_name":" Étage "})
        relations[5]["related_ids"]=[g(n) for n in (4,5,9,11,12)]
        relations[6]["related_ids"]=[g(n) for n in (5,6,12)]
        relations.append({"id":g(23),"kind":"groups","relating_id":g(8),"related_ids":[g(6)]})
    if "empty" in mode:
        objects[8]["long_name"]=""
        relations.pop()
    if bad=="wall-member":
        relations[5]["related_ids"][0]=g(7)
    if bad=="self-member":
        relations[5]["related_ids"][0]=g(8)
    if bad=="cycle":
        relations[5]["related_ids"][0]=g(9)
        relations[6]["related_ids"][0]=g(8)
    if bad=="placement":
        objects[8]["placement"]={"origin":[2,0,0]}
    if bad=="selected-body":
        geometry+="stray=box(1,1,1,z0=0)\n"
        objects[8]["select"]={"kind":"part","name":"stray"}
    if bad=="long-name-limit":
        objects[8]["long_name"]="é"*256
    zone_ids={entry["id"] for entry in objects if entry["ifc_class"]=="IfcZone"}
    if mode.startswith("raw") or mode=="plain":
        value["objects"]=[entry for entry in objects if entry["id"] not in zone_ids]
        value["relationships"]=[entry for entry in relations if entry["relating_id"] not in zone_ids]
    if mode.startswith("raw"):
        value["ifc_records"]=[]
        for entry in objects:
            if entry["id"] not in zone_ids:
                continue
            fields={"GlobalId":entry["id"]}
            for key,wire in [("name","Name"),("long_name","LongName"),("object_type","ObjectType")]:
                if entry.get(key) is not None:
                    fields[wire]=entry[key]
            value["ifc_records"].append({"entity":"IfcZone","fields":fields})
        for row in relations:
            if row["relating_id"] in zone_ids:
                value["ifc_records"].append({"entity":"IfcRelAssignsToGroup","fields":{
                    "GlobalId":row["id"],"RelatingGroup":{"ref":row["relating_id"]},
                    "RelatedObjects":[{"ref":child} for child in row["related_ids"]]}})
    factor=SCENE_METRES[length]
    if length!="m":
        geometry=DECIMAL.sub(lambda m: format(float(m[0])/factor,".17g"),geometry)
        geometry=geometry.replace('units("m")',f'units("{length}")')
        for row in value["objects"]:
            if "placement" in row:
                row["placement"]["origin"]=[i/factor for i in row["placement"]["origin"]]
    return geometry+HEADER+"# "+json.dumps(value)+"\n"+FOOTER


def zone_graph(model,mode):
    at=lambda n:model.by_guid(g(n))
    if mode=="plain":
        require(not model.by_type("IfcZone"),"invented room grouping")
        return {}
    wanted={8:("Dwelling","Dwelling room allocation","Apartment",[(20,[4,5])]),
            9:("Activity",None,"Use group",[(21,[5,6])])}
    if "nested" in mode:
        wanted[8]=(*wanted[8][:3],[(20,[4,5,9,11,12]),(23,[6])])
        wanted[9]=(*wanted[9][:3],[(21,[5,6,12])])
        wanted[12]=(None," Étage ",None,[])
    if "empty" in mode:
        wanted[9]=("Activity","","Use group",[])
    require(len(model.by_type("IfcZone"))==len(wanted),"invented or lost room group")
    result={}
    for n,(name,long,kind,edges) in wanted.items():
        row=at(n)
        require((row.Name,row.LongName,row.ObjectType)==(name,long,kind),"changed authored zone labels")
        require("Representation" not in row.get_info() and "ObjectPlacement" not in row.get_info(),
                "invented room-group geometry or placement")
        require(set(row.IsGroupedBy)=={at(rel) for rel,_ in edges},"changed authored grouping relationship set")
        for relation,members in edges:
            link=at(relation)
            require(link.RelatingGroup==row and tuple(link.RelatedObjects)==tuple(at(k) for k in members),
                    "changed authored room-group members")
        result[g(n)]={"name":name,"long_name":long,"object_type":kind,
                       "members_by_relationship":{g(k):[g(x) for x in t] for k,t in edges}}
    expect={g(8),g(9)} if "empty" not in mode else {g(8)}
    require({edge.RelatingGroup.GlobalId for edge in at(5).HasAssignments}==expect,"changed overlapping room group role")
    return result


def readback(path,length,mode,detailed=True):
    model=ifc.open(path); scale=IFC_METRES[length]
    require(model.schema_identifier=="IFC4X3_ADD2","wrong IFC schema")
    close(unit.calculate_unit_scale(model),scale,"wrong model unit")
    roots=model.by_type("IfcRoot")
    found={row.GlobalId:row.is_a() for row in roots if re.fullmatch(r"0Z[0-9]{20}",row.GlobalId)}
    excluded={12,23} if "nested" not in mode else set()
    if mode=="plain": excluded.update((8,9,20,21))
    if "empty" in mode: excluded.add(21)
    require(found=={g(n):cls for n,cls in CLASSES.items() if n not in excluded},"changed authored IFC identities")
    generated=[row for row in roots if row.GlobalId not in found]
    require({row.is_a() for row in generated}=={"IfcPropertySet","IfcRelDefinesByProperties","IfcRelDeclares"},
            "unexpected generated IFC root")
    at=lambda n:model.by_guid(g(n))
    for rel,parent,children in [(15,1,[2]),(16,2,[3]),(17,3,[4,5,6])]:
        r=at(rel)
        require(r.RelatingObject==at(parent) and tuple(r.RelatedObjects)==tuple(at(n) for n in children),
                "changed existing spatial aggregation")
    require(at(18).RelatingStructure==at(3) and tuple(at(18).RelatedElements)==(at(7),),
            "changed existing storey containment")
    require(at(19).RelatingGroup==at(10) and tuple(at(19).RelatedObjects)==(at(7),),
            "changed generic IfcGroup")
    require(at(11).PredefinedType=="LIGHTING" and at(11).ObjectPlacement is None and at(11).Representation is None
            and at(22).RelatingStructure==at(11) and tuple(at(22).RelatedElements)==(at(4),),
            "changed independent spatial-zone role")
    zones=zone_graph(model,mode)
    for n,origin in FRAMES.items():
        frame=placement.get_local_placement(at(n).ObjectPlacement)
        close(frame[:3,3]*scale,origin,"changed authored room or wall placement")
        close(frame[:3,:3],np.eye(3),"changed authored orientation")
    body={}; meshes={}
    for k in (4,5,6,7):
        row=at(k)
        require([(v.RepresentationIdentifier,v.RepresentationType) for v in row.Representation.Representations]
                ==[("Body","Tessellation")],"changed Body geometry representation")
        if detailed:
            pts,faces,volume=mesh(row,True)
            close(volume,10. if k in (4,5,6) else 1.875,"changed world Body volume")
            meshes[k]=(pts,faces)
            body[str(k)]={"bounds_m":[pts.min(axis=0).tolist(),pts.max(axis=0).tolist()],"volume_m3":volume}
    result={"authored_identity":found,"authored_groups":zones,"body":body,"world_origins_m":FRAMES}
    if detailed:
        log=validator.json_logger()
        validator.validate(path,log,express_rules=True)
        require(not log.statements,f"schema/EXPRESS findings: {log.statements}")
        result["express_findings"]=0
    return model,result,meshes


def normalized(model,path):
    text=re.sub(r"FILE_NAME\([^\n]*\);","FILE_NAME(<fixture>);",path.read_text(),count=1)
    for row in model.by_type("IfcRoot"):
        if not re.fullmatch(r"0Z[0-9]{20}",row.GlobalId):
            text=text.replace("'"+row.GlobalId+"'","'<GENERATED>'")
    return hashlib.sha256(text.encode()).hexdigest()


def success(exe,src,dst,stdin):
    ret=export(exe,src,dst,stdin)
    require(ret.returncode==0 and dst.is_file(),f"{src}: {ret.stderr.decode()}")


def refusal(exe,source,folder,why):
    dst=folder/"must-not-write.ifc"
    first=export(exe,source,dst)
    message=first.stderr.decode().strip()
    require(first.returncode!=0 and not dst.exists() and why in message,
            f"missing refusal or wrong diagnostic {source}: {message}")
    previous=b"existing output must not change\n"
    dst.write_bytes(previous)
    second=export(exe,source,dst)
    require(second.returncode!=0 and why in second.stderr.decode()
            and dst.read_bytes()==previous,f"failure overwrote destination: {source}")
    dst.unlink()
    return {"diagnostic":message,"source_sha256":sha(source),"existing_output_preserved":True}


def mutate(path,out):
    out.mkdir()
    controls = [
        ("non-zone-member","changed authored room-group members","IfcZone.WR1"),
        ("self-member","changed authored room-group members","IfcRelAssignsToGroup.NoSelfReference"),
        ("lost-overlap","changed authored room-group members",None),
        ("moved-zone-label","changed authored zone labels",None),
        ("moved-storey-room","changed existing spatial aggregation",None),
        ("moved-room-placement","changed authored room or wall placement",None),
    ]
    reply={}
    for label,why,rule in controls:
        model=ifc.open(path); at=lambda n:model.by_guid(g(n))
        if label=="non-zone-member":
            at(20).RelatedObjects=(at(4),at(7))
        elif label=="self-member":
            at(20).RelatedObjects=(at(4),at(8))
        elif label=="lost-overlap":
            at(20).RelatedObjects=(at(4),at(6))
        elif label=="moved-zone-label":
            at(8).LongName="Replacement text"
        elif label=="moved-storey-room":
            at(17).RelatedObjects=(at(4),at(5))
        elif label=="moved-room-placement":
            point=at(5).ObjectPlacement.RelativePlacement.Location
            x,y,z=point.Coordinates
            point.Coordinates=(x+.125,y,z)
        dst=out/(label+".ifc")
        model.write(dst)
        try:
            readback(dst,"m","native",detailed=False)
        except AssertionError as error:
            require(why in str(error),f"{label}: {error}")
            control={"diagnostic":str(error),"ifc_sha256":sha(dst)}
        else:
            raise AssertionError(f"mutation survived: {label}")
        if rule is not None:
            log=validator.json_logger()
            validator.validate(dst,log,express_rules=True)
            require(any(str(finding.get("attribute"))==rule for finding in log.statements),
                    f"missing independent EXPRESS finding {rule}: {log.statements}")
            control["express_rule"]=rule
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
    require(sha(arg.exporter)==arg.sha256 and sha(arg.prior)==arg.prior_sha256,"wrong ELF pin")
    arg.out.mkdir()
    template=arg.fixture.read_text()
    paired={}
    for label,length,now,old,stdin in [
        ("metre-native","m","native","raw",False),
        ("millimetre-native","mm","native","raw",False),
        ("feet-native-stdin","ft","native","raw",True),
        ("acyclic-zone-members","m","native-nested","raw-nested",False),
        ("empty-long-name-and-zone","m","native-empty","raw-empty",False),
        ("raw-unchanged","m","raw","raw",False),
        ("plain-unchanged","m","plain","plain",False),
    ]:
        stage=arg.out/label
        stage.mkdir()
        (stage/"prior").mkdir()
        current, previous=stage/"model.sculta",stage/"prior/model.sculta"
        current.write_text(source(template,length,now))
        previous.write_text(source(template,length,old))
        output, earlier=stage/"model.ifc",stage/"prior/model.ifc"
        success(arg.exporter,current,output,stdin)
        success(arg.prior,previous,earlier,stdin)
        m,r,mesh_now=readback(output,length,now)
        prev,r_old,mesh_old=readback(earlier,length,old)
        for k,(points,faces) in mesh_now.items():
            old_points,old_faces=mesh_old[k]
            close(points,old_points,f"{label}: Body vertices changed {k}")
            require(np.array_equal(faces,old_faces),f"{label}: Body topology changed {k}")
        require(r==r_old,f"{label}: room identity, grouping, or Body changed")
        digest,old_digest=normalized(m,output),normalized(prev,earlier)
        unchanged=now in ("plain","raw")
        if unchanged:
            require(digest==old_digest,f"{label}: changed pre-existing wire")
        paired[label]={"source_sha256":sha(current),"prior_source_sha256":sha(previous),
                       "ifc_sha256":sha(output),"prior_ifc_sha256":sha(earlier),
                       "normalized_ifc_sha256":digest,"prior_normalized_ifc_sha256":old_digest,
                       "unchanged_wire_required":unchanged,"readback":r,"prior_readback":r_old}
        print(label,"passed",flush=True)
    folder=arg.out/"rejected"
    folder.mkdir()
    first=refusal(arg.prior,arg.out/"metre-native/model.sculta",folder,
                  "unsupported IFC4X3_ADD2 occurrence class 'IfcZone'")
    invalid={}
    for label,why in [
        ("wall-member","IfcZone.WR1"),("self-member","same object at both endpoints"),
        ("cycle","IfcZone grouping contains a cycle"),
        ("placement","an IFC group/system has no placement or shape"),
        ("selected-body","an IFC group/system has no placement or shape"),
        ("long-name-limit","IfcLabel allows at most 255 characters"),
    ]:
        src=folder/(label+".sculta")
        src.write_text(source(template,"m","native",label))
        invalid[label]=refusal(arg.exporter,src,folder,why)
    mutations=mutate(arg.out/"metre-native/model.ifc",arg.out/"mutations")
    require(sha(arg.exporter)==arg.sha256 and sha(arg.prior)==arg.prior_sha256,"ELF changed during proof")
    report={"reader":ifc.version,"candidate_sha256":arg.sha256,"prior_sha256":arg.prior_sha256,
            "fixture_sha256":sha(arg.fixture),"qualified":True,"paired":paired,
            "actual_ifc_mutations":mutations,"atomic_refusals":invalid,"prior_native_refusal":first}
    (arg.out/"report.json").write_text(json.dumps(report,indent=2,sort_keys=True)+"\n")
    print(len(paired),"paired outputs;",len(invalid),"atomic refusals;",len(mutations),"IFC mutations")


if __name__=="__main__":
    main()
