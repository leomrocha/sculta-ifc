#!/usr/bin/env python3
"""Read back explicitly bound beam/post type maps without changing occurrence geometry."""
import argparse
import json
from pathlib import Path
import re
import hashlib
from zipfile import ZipFile

import ifcopenshell as ifc
import ifcopenshell.validate
from ifcopenshell.util import placement, unit
import numpy as np

from check_combined_house_ifcopenshell import PINNED_READER, SCENE_METRES, IFC_METRES, close, export, mesh, require, sha

CATEGORIES={1:"IfcProject",2:"IfcBuilding",3:"IfcBuildingStorey",4:"IfcElementAssembly",5:"IfcColumn",6:"IfcColumn",
            7:"IfcColumn",8:"IfcColumn",9:"IfcBeam",10:"IfcBeam",12:"IfcBeam",13:"IfcColumn",21:"IfcRelAggregates",
            22:"IfcRelAggregates",23:"IfcRelContainedInSpatialStructure",24:"IfcRelAggregates",31:"IfcBeamType",
            32:"IfcRelDefinesByType",33:"IfcColumnType",34:"IfcRelDefinesByType",35:"IfcRelAssociatesMaterial",36:"IfcRelAssociatesMaterial"}
FAMILIES={31:([9,10],35),33:([5,6,7,8],36)}
CENTRES={5:(4,1,0),6:(8,1,0),7:(4,4,0),8:(8,4,0),9:(6,1,3),10:(6,4,3),12:(0,0,0),13:(0,0,0)}
ALTERNATE='alternate_stock=box(4,0.25,0.375,z0=0)\ninst(alternate_stock,at=[(6,7,3)],name="alternate_beam",group="frame/contrast")\n'


def guid(n):
    return f"0f{n:020d}"


def variant(source,dimensions="m",form="both",invalid=None):
    marker="# sculta-ifc:begin v1\n"
    code,tail=source.split(marker)
    payload=tail.split("# sculta-ifc:end",1)[0]
    data=json.loads("\n".join(line[2:] for line in payload.splitlines()))
    if form in ["omitted","only-column"]:data["types"][0].pop("body_map_from_occurrence")
    if form=="omitted":data["types"][1].pop("body_map_from_occurrence")
    if form=="null":
        for entry in data["types"]:entry["body_map_from_occurrence"]=None
    if invalid=="unassigned":data["types"][0]["body_map_from_occurrence"]=guid(12)
    if invalid=="plain":
        data["types"][0]["occurrence_ids"]=[guid(12)]
        data["types"][0]["body_map_from_occurrence"]=guid(12)
    if invalid=="different":
        code+=ALTERNATE
        data["objects"].append(dict(id=guid(14),ifc_class="IfcBeam",name="Equivalent contrast shape",
                                    select=dict(kind="instance",name="alternate_beam",group="frame/contrast"),
                                    placement=dict(origin=[6,7,3],rotation_deg=0)))
        data["types"][0]["occurrence_ids"].append(guid(14))
    scene_length,wire_length=SCENE_METRES[dimensions],IFC_METRES[dimensions]
    if scene_length!=1:
        numeric=r"(?<![A-Za-z0-9_])(?:\d+(?:\.\d+)?|\.\d+)(?![A-Za-z0-9_])"
        code="\n".join(line if line.startswith('#') else re.sub(numeric,lambda m:f"{float(m[0])/scene_length:.17g}",line)
                       for line in code.splitlines())+"\n"
        code=code.replace('units("m")',f'units("{dimensions}")')
        for item in data["objects"]:
            if "placement" in item:item["placement"]["origin"]=[x/scene_length for x in item["placement"]["origin"]]
        for row in data["ifc_records"]:
            f=row["fields"]
            if row["entity"]=="IfcCartesianPoint":f["Coordinates"]=[x/wire_length for x in f["Coordinates"]]
            for k in ["Depth","XDim","YDim"]:
                if k in f:f[k]/=wire_length
    return code+marker+"# "+json.dumps(data)+"\n# sculta-ifc:end\n"


def validator(model):
    log=ifcopenshell.validate.json_logger()
    ifcopenshell.validate.validate(model,log,express_rules=True)
    return log.statements


def normalized(model,path,keep,strip_types=()):
    text=path.read_text()
    text=re.sub(r"(FILE_NAME\('[^']*',)'[^']*'",r"\1'<UTC>'",text,count=1)
    for row in model.by_type("IfcRoot"):
        if row.GlobalId not in keep:text=text.replace("'"+row.GlobalId+"'","'<GENERATED>'")
    for n in strip_types:
        obj=model.by_guid(guid(n));needle=re.compile(r"(?m)^#\d+="+obj.is_a().upper()+r"\('"+guid(n)+r"',.*$")
        def unbind(match):
            # Fixture labels have no comma; slot 6 is IfcTypeProduct.RepresentationMaps.
            args=match[0].split(',');args[6]='$';return ','.join(args)
        text,matched=needle.subn(unbind,text);require(matched==1,"could not identify exactly one type record")
    return hashlib.sha256(text.encode()).hexdigest()


def metrics(model,dimensions,bound,geometry=True):
    require(model.schema_identifier=="IFC4X3_ADD2","wrong IFC schema")
    g=lambda n:model.by_guid(guid(n))
    expected={guid(n):CATEGORIES[n] for n in [2,3,4,*CENTRES]}
    require({p.GlobalId:p.is_a() for p in model.by_type("IfcProduct")}==expected,"extra, lost or retyped product")
    require(all(g(n).is_a()==c for n,c in CATEGORIES.items()),"wrong authored IFC root class")
    roots=[x.GlobalId for x in model.by_type("IfcRoot")];require(len(roots)==len(set(roots)),"duplicate GlobalId")
    scale=unit.calculate_unit_scale(model);close(scale,IFC_METRES[dimensions],"wrong IFC length units")
    for n,parent,children in [(21,1,[2]),(22,2,[3]),(24,4,[5,6,7,8,9,10])]:
        rel=g(n);require(rel.RelatingObject==g(parent) and set(rel.RelatedObjects)=={g(x) for x in children},"changed frame aggregation")
    require(g(23).RelatingStructure==g(3) and tuple(g(23).RelatedElements)==(g(4),),"changed assembly containment")
    require(g(4).Representation is None,"invented assembly Body")
    require(len(model.by_type("IfcRepresentationMap"))==2,"added or removed a native representation map")
    require(len(model.by_type("IfcRectangleProfileDef"))==2,"added or removed an authored profile")
    require(len(model.by_type("IfcMaterialProfileSet"))==2,"added or removed an authored material profile set")
    roles={n:{r.RepresentationIdentifier:r for r in g(n).Representation.Representations} for n in CENTRES}
    geometry_result={}; maps={}; bindings={}
    for n,xyz in CENTRES.items():
        obj=g(n);body=roles[n]["Body"]
        if n<12:
            require(set(roles[n])=={"Body","Reference"} and body.RepresentationType=="MappedRepresentation", "changed member Body or Reference")
            require(obj.ObjectPlacement.PlacementRelTo==g(4).ObjectPlacement,"changed member parent frame")
            require(len(body.Items)==1 and body.Items[0].is_a()=="IfcMappedItem","wrong native mapped Body item")
        else:
            require(set(roles[n])=={"Body"} and body.RepresentationType=="Tessellation","changed retained stock Body")
        p=placement.get_local_placement(obj.ObjectPlacement)
        close(p[:3,3]*scale,xyz,f"changed occurrence placement {n}")
        close(p[:3,:3],np.eye(3),f"changed occurrence orientation {n}")
        if geometry:
            v,f,vol=mesh(obj,True)
            is_post=n in [5,6,7,8,13]
            close(vol,.1875 if is_post else .375,f"changed native member volume {n}")
            lo=np.array(xyz)+([-0.125,-0.125,0] if is_post else [-2,-.125,0])
            hi=np.array(xyz)+([.125,.125,3] if is_post else [2,.125,.375])
            proches=[v.min(axis=0),v.max(axis=0)];close(proches,[lo,hi],f"changed world member bounds {n}")
            result={"world_bounds_m":[x.tolist() for x in proches],"body_volume_m3":vol,
                    "world_mesh_sha256":hashlib.sha256(v.tobytes()+f.tobytes()).hexdigest()}
            if n<12:
                _,_,ref=mesh(roles[n]["Reference"].Items[0]);close(ref,.1875 if is_post else .375,f"changed Reference profile sweep volume {n}")
                result["reference_volume_m3"]=ref
            geometry_result[n]=result
    for family,(nums, material_rel) in FAMILIES.items():
        subgroup=[roles[n]["Body"].Items[0].MappingSource for n in nums]
        require(all(x==subgroup[0] for x in subgroup),"assigned members no longer share the exact existing Body map")
        type_=g(family);listed=type_.RepresentationMaps
        require((tuple(listed)==(subgroup[0],) if listed else not (family in bound)) and bool(listed)==(family in bound),
                "type does not bind exactly the authored existing Body map")
        expected_type_relationship=g(32 if family==31 else 34)
        require(expected_type_relationship.RelatingType==type_ and set(expected_type_relationship.RelatedObjects)=={g(n) for n in nums},
                "changed authored type assignments")
        require(all(g(n).PredefinedType is None for n in nums),"invented occurrence predefined type")
        material=g(material_rel);require(tuple(material.RelatedObjects)==(type_,),"changed material profile type assignment")
        material_set=material.RelatingMaterial
        require(material_set.is_a()=="IfcMaterialProfileSet" and len(material_set.MaterialProfiles)==1,"changed authored material profile set")
        material_profile=material_set.MaterialProfiles[0]
        require(material_profile.Material.Name=="Synthetic timber material","changed authored material name")
        section=material_profile.Profile
        require(section.is_a()=="IfcRectangleProfileDef" and section.ProfileType=="AREA","changed authored profile class")
        close([section.XDim*scale,section.YDim*scale],[.25,.375 if family==31 else .25],"changed authored profile dimensions")
        for n in nums:
            raw=roles[n]["Reference"].Items[0]
            require(raw.SweptArea==section,"Reference and material no longer share the authored profile")
            close(raw.Depth*scale,4 if family==31 else 3,"changed Reference extrusion depth")
        maps[family]=subgroup[0].id()
        bindings[family]=subgroup[0].id() if listed else None
    require(maps[31]!=maps[33],"merged different beam/post maps")
    require(not model.by_type("IfcMaterialProperties"),"invented material properties")
    result={"products":expected,"authored_roots":sorted(guid(n) for n in CATEGORIES),"ifc_length_m_per_unit":scale,
            "native_body_maps":maps,"type_bindings":bindings,"geometry":geometry_result}
    if geometry:
        issues=validator(model);require(not issues,f"schema/EXPRESS: {issues}");result["express_issue_count"]=0
    return result


def legacy_fenestration(exporter,prior,out):
    out.mkdir();p=out/"prior";p.mkdir()
    script='''units("m")
window_stock=box(1,.125,1,z0=0)
door_stock=box(1,.125,2,z0=0)
inst(window_stock,at=[(2,0,1),(5,0,1)],name="window",group="legacy/windows")
inst(door_stock,at=[(2,4,0),(5,4,0)],name="door",group="legacy/doors")
'''
    data=dict(objects=[],types=[])
    for cls,key,num,t,op in [("Window","window",81,85,"SINGLE_PANEL"),("Door","door",83,86,"SINGLE_SWING_LEFT")]:
        group=f"legacy/{key}s"
        for j in [0,1]:data["objects"].append(dict(id=guid(num+j),ifc_class=f"Ifc{cls}",select=dict(kind="instance",name=f"{key}_{j}",group=group)))
        data["types"].append(dict(id=guid(t),ifc_class=f"Ifc{cls}Type",name=f"Existing {key} type",operation_type=op,
                                  occurrence_ids=[guid(num),guid(num+1)],body_map_from_occurrence=guid(num)))
    src=out/"model.sculta";src.write_text(script+"# sculta-ifc:begin v1\n# "+json.dumps(data)+"\n# sculta-ifc:end\n")
    before,after=p/"legacy.ifc",out/"legacy.ifc"
    for exe,file in [(prior,before),(exporter,after)]:
        status=export(exe,src,file);require(status.returncode==0,status.stderr.decode())
    b,a=map(ifc.open,[before,after]);keep={guid(n) for n in range(81,87)}
    for m in [b,a]:
        require(not validator(m),"legacy door/window schema and EXPRESS failure")
        for num,t in [(81,85),(83,86)]:
            body=next(x for x in m.by_guid(guid(num)).Representation.Representations if x.RepresentationIdentifier=="Body")
            require(m.by_guid(guid(t)).RepresentationMaps==(body.Items[0].MappingSource,),"legacy fenestration map changed")
    require(normalized(a,after,keep)==normalized(b,before,keep),"legacy door/window output differs")
    return {"source_sha256":sha(src),"prior_ifc_sha256":sha(before),"candidate_ifc_sha256":sha(after),"unchanged":True}


def changes(source,out):
    out.mkdir();result={}
    for label,why in [("wrong-type-map","type does not bind"),("wrong-occurrence-map","no longer share"),
                      ("missing-reference","changed member Body or Reference"),("moved-column","changed occurrence placement"),
                      ("wrong-material-assignment","changed material profile type assignment"),("wrong-section","Reference and material no longer share"),
                      ("extra-beam","extra, lost or retyped product")]:
        m=ifc.open(source);g=lambda n:m.by_guid(guid(n))
        if label=="wrong-type-map":g(31).RepresentationMaps=g(33).RepresentationMaps
        if label=="wrong-occurrence-map":
            r=next(r for r in g(9).Representation.Representations if r.RepresentationIdentifier=="Body")
            r.Items[0].MappingSource=g(33).RepresentationMaps[0]
        if label=="missing-reference":g(5).Representation.Representations=tuple(r for r in g(5).Representation.Representations if r.RepresentationIdentifier!="Reference")
        if label=="moved-column":
            point=g(5).ObjectPlacement.RelativePlacement.Location;x,y,z=point.Coordinates;point.Coordinates=[x+.125,y,z]
        if label=="wrong-material-assignment":g(35).RelatedObjects=[g(33)]
        if label=="wrong-section":
            r=next(r for r in g(9).Representation.Representations if r.RepresentationIdentifier=="Reference")
            r.Items[0].SweptArea=g(36).RelatingMaterial.MaterialProfiles[0].Profile
        if label=="extra-beam":m.create_entity("IfcBeam",GlobalId=guid(97),Name="unexpected member")
        dest=out/(label+".ifc");m.write(dest)
        try:metrics(ifc.open(dest),"m",{31,33},False)
        except AssertionError as error:
            require(why in str(error),f"{label}: {error}");result[label]={"diagnostic":str(error),"ifc_sha256":sha(dest)}
        else:raise AssertionError(f"missed mutated IFC file: {label}")
    return result


def rejects(candidate,prior,source,out):
    out.mkdir();baseline={};candidate_failures={}
    for label,form,path in [("beam","both","types[0]"),("column","only-column","types[1]")]:
        d=out/("prior-"+label);d.mkdir()
        src=d/"model.sculta";src.write_text(variant(source,form=form));dest=d/"forbidden.ifc"
        r=export(prior,src,dest);msg=r.stderr.decode().strip()
        require(r.returncode!=0 and not dest.exists() and f"{path}.body_map_from_occurrence:" in msg
                and "only IfcDoorType and IfcWindowType" in msg,"baseline missing class gate was not reproduced")
        baseline[label]={"source_sha256":sha(src),"prior_diagnostic":msg,"prior_output_absent":True}
    for label,why in [("unassigned","must be an authored member of occurrence_ids"),("plain","has no existing native mapped Body"),
                      ("different","must already use the same native Body map")]:
        d=out/label;d.mkdir();src=d/"model.sculta";src.write_text(variant(source,invalid=label));dest=d/"forbidden.ifc"
        r=export(candidate,src,dest);msg=r.stderr.decode().strip()
        require(r.returncode!=0 and not dest.exists() and "body_map_from_occurrence" in msg and why in msg,f"bad {label}: {msg}")
        dest.write_text("existing destination");retry=export(candidate,src,dest)
        require(retry.returncode!=0 and retry.stderr==r.stderr and dest.read_text()=="existing destination",f"candidate published bad {label}")
        dest.unlink()
        candidate_failures[label]={"source_sha256":sha(src),"diagnostic":msg,"fresh_output_absent":True,"existing_output_preserved":True}
    return baseline,candidate_failures


def archive_sources(archive):
    names=["IfcBeamType","IfcColumnType","IfcTypeProduct","IfcRepresentationMap","IfcMappedItem"]
    with ZipFile(archive) as z:
        return {name:hashlib.sha256(z.read(f"IFC4_3/HTML/lexical/{name}.htm")).hexdigest() for name in names}


def main():
    p=argparse.ArgumentParser(description=__doc__)
    for field in ("exporter","prior","out","fixture","archive"):p.add_argument("--"+field,type=Path,required=True)
    for field in ("sha256","prior-sha256"):p.add_argument("--"+field,required=True)
    a=p.parse_args();a.out.mkdir()
    require(ifc.version==PINNED_READER,"unexpected reader version")
    require(sha(a.exporter)==a.sha256 and sha(a.prior)==a.prior_sha256,"incorrect ELF pin")
    source=a.fixture.read_text();paired={}; keep={guid(n) for n in CATEGORIES}
    for label,dimensions,form,stdin in [("metre-bound","m","both",False),("millimetre-stdin","mm","both",True),
                                       ("foot-bound","ft","both",False),("omitted","m","omitted",True),("null","m","null",True),
                                       ("only-column-bound","m","only-column",True)]:
        d=a.out/label;d.mkdir();prior_dir=d/"prior";prior_dir.mkdir()
        current_src,old_src=d/"model.sculta",prior_dir/"model.sculta"
        current_src.write_text(source if label=="metre-bound" else variant(source,dimensions,form))
        old_src.write_text(variant(source,dimensions,"omitted" if form in ["both","only-column"] else form))
        after,before=d/"frame.ifc",prior_dir/"frame.ifc"
        for exe,program,file in [(a.exporter,current_src,after),(a.prior,old_src,before)]:
            r=export(exe,program,file,stdin);require(r.returncode==0 and file.is_file(),f"{label}: {r.stderr.decode()}")
        new,old=ifc.open(after),ifc.open(before)
        bind={31,33} if form=="both" else {33} if form=="only-column" else set()
        out=metrics(new,dimensions,bind);prior_metrics=metrics(old,dimensions,set())
        require({k:v for k,v in out.items() if k!="type_bindings"}=={k:v for k,v in prior_metrics.items() if k!="type_bindings"},
                "geometry, map identity, or other authored output changed")
        norm=normalized(new,after,keep,bind)
        require(norm==normalized(old,before,keep),"output differed outside explicitly bound type slots")
        paired[label]={"source_sha256":sha(current_src),"prior_source_sha256":sha(old_src),"ifc_sha256":sha(after),
                       "prior_ifc_sha256":sha(before),"normalized_nonbinding_ifc_sha256":norm,"readback":out}
        print(label,out["type_bindings"],flush=True)
    legacy=legacy_fenestration(a.exporter,a.prior,a.out/"legacy-fenestration")
    actual_ifc_changes=changes(a.out/"metre-bound"/"frame.ifc",a.out/"mutations")
    prior_refusals,refusals=rejects(a.exporter,a.prior,source,a.out/"rejected")
    require(sha(a.exporter)==a.sha256 and sha(a.prior)==a.prior_sha256,"ELF changed during proof")
    report={"reader":ifc.version,"candidate_sha256":a.sha256,"prior_sha256":a.prior_sha256,"fixture_sha256":sha(a.fixture),
            "official_archive_sha256":sha(a.archive),"official_sources":archive_sources(a.archive),"qualified":True,
            "paired":paired,"legacy_fenestration":legacy,"actual_ifc_mutations":actual_ifc_changes,
            "prior_rejected_binding":prior_refusals,"rejected":refusals,"valid_nonbinding_output_unchanged":True}
    (a.out/"report.json").write_text(json.dumps(report,indent=2,sort_keys=True)+"\n")
    print(len(paired),"paired IFC exports;",len(actual_ifc_changes),"mutated IFC files;",len(refusals),"atomic candidate refusals; legacy fenestration unchanged")


if __name__=="__main__":
    main()
