#!/usr/bin/env python3
"""Independent pitched-roof readback plus the B65 opening endpoint reproducers."""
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

CATEGORIES={1:"IfcProject",2:"IfcBuilding",3:"IfcBuildingStorey",4:"IfcRoof",5:"IfcSlab",6:"IfcSlab",7:"IfcCovering",
            8:"IfcOpeningElement",9:"IfcWindow",10:"IfcSpace",21:"IfcRelAggregates",22:"IfcRelAggregates",23:"IfcRelAggregates",
            24:"IfcRelContainedInSpatialStructure",25:"IfcRelAggregates",26:"IfcRelVoidsElement",27:"IfcRelFillsElement"}
PANEL=4.375*5.75*.1875
NET=PANEL-.875*.75*.1875
VOLUMES={5:PANEL,6:PANEL,7:.125*5.75*.125,8:.875*.75*.5,9:.875*.75*.0625,10:6*5*.25}
FRAMES={2:[18,12,0],3:[0,0,2.75],4:[0,0,3],5:[-.5,2.5,3],6:[3,2.5,5.625],7:[-.625,-.375,2.875],10:[0,0,2.75]}
AXES={5:([-.6,0,.8],[.8,0,.6]),6:([.6,0,.8],[.8,0,-.6])}
FILL_CLASS={"window":"IfcWindow","discrete":"IfcDiscreteAccessory","proxy":"IfcBuildingElementProxy"}


def guid(n):
    return f"0r{n:020d}"


def variant(source, dimensions="m", filling="window", invalid=None):
    marker="# sculta-ifc:begin v1\n"
    code,tail=source.split(marker)
    payload=tail.split("# sculta-ifc:end",1)[0]
    data=json.loads("\n".join(line[2:] for line in payload.splitlines()))
    scene_length,wire_length=SCENE_METRES[dimensions],IFC_METRES[dimensions]
    if scene_length!=1:
        def lengths(match):
            args=[]
            for field in match[2].split(','):
                key,sep,n=field.rpartition('=')
                args.append(f"{key}{sep}{float(n)/scene_length:.17g}")
            return match[1]+"("+",".join(args)+")"
        code=re.sub(r"\b(box|move)\(([^()]+)\)",lengths,code).replace('units("m")',f'units("{dimensions}")')
        for entry in data["objects"]:
            if "placement" in entry:entry["placement"]["origin"]=[x/scene_length for x in entry["placement"]["origin"]]
            for dim in ["overall_width","overall_height"]:
                if dim in entry:entry[dim]/=scene_length
        for row in data["ifc_records"]:
            if row["entity"]=="IfcCartesianPoint":row["fields"]["Coordinates"]=[x/wire_length for x in row["fields"]["Coordinates"]]
            if row["entity"]=="IfcExtrudedAreaSolid":row["fields"]["Depth"]/=wire_length
        for assignment in data["layer_assignments"]:
            for layer in assignment["layers"]:layer["thickness"]/=scene_length
    if filling!="window":
        entry=next(o for o in data["objects"] if o["id"]==guid(9))
        for field in ["ifc_class","predefined_type","overall_width","overall_height"]:entry.pop(field)
        if filling=="discrete":entry.update(ifc_class="IfcDiscreteAccessory",predefined_type="FILLER")
    if invalid=="host":data["openings"][0]["host_id"]=guid(3)
    elif invalid=="filling":data["openings"][0]["filling"]["id"]=guid(10)
    return code+marker+"# "+json.dumps(data)+"\n# sculta-ifc:end\n"


def validator(model):
    log=ifcopenshell.validate.json_logger()
    ifcopenshell.validate.validate(model,log,express_rules=True)
    return log.statements


def normalized(model,path):
    text=path.read_text()
    text=re.sub(r"(FILE_NAME\('[^']*',)'[^']*'",r"\1'<UTC>'",text,count=1)
    keep={guid(n) for n in CATEGORIES}
    for row in model.by_type("IfcRoot"):
        if row.GlobalId not in keep:text=text.replace("'"+row.GlobalId+"'","'<GENERATED>'")
    return hashlib.sha256(text.encode()).hexdigest()


def roof_corners(n):
    z,x=map(np.array,AXES[n]);y=np.array([0,1,0]);p=np.array(FRAMES[n]);
    return np.array([p+u*x+v*y+w*z for u in [0,4.375] for v in [-2.875,2.875] for w in [0,.1875]])


def metrics(model,dimensions,filling,geometry=True):
    require(model.schema_identifier=="IFC4X3_ADD2","wrong IFC schema")
    g=lambda n:model.by_guid(guid(n))
    cats={**CATEGORIES,9:FILL_CLASS[filling]}
    products={p.GlobalId:p.is_a() for p in model.by_type("IfcProduct")}
    require(products=={guid(n):cats[n] for n in range(2,11)},"extra, lost or retyped product")
    require(all(g(n).is_a()==c for n,c in cats.items()),"wrong authored IFC root class")
    roots=[x.GlobalId for x in model.by_type("IfcRoot")];require(len(roots)==len(set(roots)),"duplicate GlobalId")
    scale=unit.calculate_unit_scale(model);close(scale,IFC_METRES[dimensions],"wrong IFC length units")
    for num,parent,children in [(21,1,[2]),(22,2,[3]),(23,3,[10]),(25,4,[5,6,7])]:
        r=g(num)
        require(r.RelatingObject==g(parent) and set(r.RelatedObjects)=={g(x) for x in children},"changed aggregate members or parent")
    require(g(24).RelatingStructure==g(3) and set(g(24).RelatedElements)=={g(4),g(9)},"changed roof/skylight containment")
    require(g(26).RelatingBuildingElement==g(5) and g(26).RelatedOpeningElement==g(8),"changed roof-opening host or opening")
    require(g(27).RelatingOpeningElement==g(8) and g(27).RelatedBuildingElement==g(9),"changed skylight opening or filling")
    require(g(26).RelatingBuildingElement.is_a("IfcElement") and g(27).RelatedBuildingElement.is_a("IfcElement"),
            "opening endpoint violates released IFC IfcElement type")
    require(g(4).PredefinedType=="GABLE_ROOF" and g(4).Representation is None,"changed roof assembly role or added Body")
    require(g(5).PredefinedType==g(6).PredefinedType=="ROOF" and g(7).PredefinedType=="ROOFING","changed authored roof and fascia classes")
    if filling=="window":
        require(g(9).PredefinedType=="SKYLIGHT","changed window type")
        close([g(9).OverallWidth*scale,g(9).OverallHeight*scale],[.75,.875],"changed authored skylight dimensions")
    for n,xyz in FRAMES.items():
        frame=placement.get_local_placement(g(n).ObjectPlacement)
        close(frame[:3,3]*scale,xyz,f"changed occurrence placement {n}")
    for n in [5,6,7]:
        require(g(n).ObjectPlacement.PlacementRelTo==g(4).ObjectPlacement,"roof part placed outside assembly frame")
    require(g(8).ObjectPlacement.PlacementRelTo==g(5).ObjectPlacement,"opening frame no longer in inclined roof slab frame")
    require(g(9).ObjectPlacement.PlacementRelTo==g(8).ObjectPlacement,"filling frame no longer relative to opening")
    layer_data={}
    roles={n:{r.RepresentationIdentifier:r for r in g(n).Representation.Representations} for n in VOLUMES}
    for n,listed in roles.items():
        expect={"Body":"Tessellation","Reference":"SweptSolid"} if n in [5,6] else {"Body":"Tessellation"}
        require({name:r.RepresentationType for name,r in listed.items()}==expect,"changed representation role")
    require(roles[5]["Reference"].Items[0].SweptArea==roles[6]["Reference"].Items[0].SweptArea,"duplicated shared authored section")
    for n in [5,6]:
        stacked=[a.RelatingMaterial for a in g(n).HasAssociations if a.is_a()=="IfcRelAssociatesMaterial"]
        require(len(stacked)==1 and stacked[0].is_a()=="IfcMaterialLayerSet","changed authored unpositioned material layer set")
        ordered=[(l.Material.Name,l.LayerThickness*scale) for l in stacked[0].MaterialLayers]
        require([name for name,value in ordered]==["Synthetic Layer A","Synthetic Layer B"],"changed authored material layer order")
        close([value for name,value in ordered],[.125,.0625],"changed authored material layer thickness")
        layer_data[n]=ordered
        solid=roles[n]["Reference"].Items[0];z,x=AXES[n]
        close(solid.Position.Axis.DirectionRatios,z,"changed authored roof pitch normal")
        close(solid.Position.RefDirection.DirectionRatios,x,"changed authored roof pitch direction")
        close(solid.Depth*scale,.1875,"changed authored profile thickness")
    proof={"authored_roots":sorted(guid(n) for n in cats),"products":products,"ifc_length_m_per_unit":scale,"layers":layer_data,
           "filling_is_ifc_element":g(9).is_a("IfcElement"),"filling_is_ifc_built_element":g(9).is_a("IfcBuiltElement"),"geometry":{}}
    if geometry:
        for n,expect in VOLUMES.items():
            vertex,face,volume=mesh(roles[n]["Body"].Items[0]);close(volume,expect,f"changed gross Body volume {n}")
            xf=placement.get_local_placement(g(n).ObjectPlacement)
            world=vertex@xf[:3,:3].T+xf[:3,3]*scale
            shape=dict(gross_body_volume_m3=volume,world_bounds_m=[world.min(axis=0).tolist(),world.max(axis=0).tolist()],
                       body_mesh_sha256=hashlib.sha256(vertex.tobytes()+face.tobytes()).hexdigest())
            if n in [5,6]:
                ref,_,ref_volume=mesh(roles[n]["Reference"].Items[0]);close(ref_volume,expect,"changed gross Reference volume")
                ref_world=ref@xf[:3,:3].T+xf[:3,3]*scale
                for point in roof_corners(n):
                    require(np.min(np.linalg.norm(world-point,axis=1))<2e-8,"gross Body lost a pitched panel/eave corner")
                    require(np.min(np.linalg.norm(ref_world-point,axis=1))<2e-8,"Reference lost a pitched panel/eave corner")
                _,_,net=mesh(g(n),True);close(net,NET if n==5 else PANEL,"changed external reader Body opening subtraction")
                shape.update(reference_volume_m3=ref_volume,reader_body_volume_m3=net)
            proof["geometry"][n]=shape
        issues=validator(model);require(not issues,f"schema/EXPRESS: {issues}")
        proof["express_issue_count"]=0
    return proof


def mutations(source,out):
    out.mkdir()
    result={}
    for label,why in [("rehost-to-east","changed roof-opening host"),("rehost-to-storey","changed roof-opening host"),
                      ("fill-with-space","changed skylight opening or filling"),("moved-eave","changed occurrence placement"),
                      ("reverse-layers","changed authored material layer order"),("wrong-slope-normal","changed authored roof pitch normal"),
                      ("invented-roof","extra, lost or retyped product")]:
        m=ifc.open(source);g=lambda n:m.by_guid(guid(n))
        if label in ["rehost-to-east","rehost-to-storey"]:g(26).RelatingBuildingElement=g(6 if label=="rehost-to-east" else 3)
        if label=="fill-with-space":g(27).RelatedBuildingElement=g(10)
        if label=="moved-eave":
            point=g(7).ObjectPlacement.RelativePlacement.Location;x,y,z=point.Coordinates;point.Coordinates=[x+.125,y,z]
        if label=="reverse-layers":
            layers=next(a.RelatingMaterial for a in g(5).HasAssociations if a.is_a()=="IfcRelAssociatesMaterial")
            layers.MaterialLayers=layers.MaterialLayers[::-1]
        if label=="wrong-slope-normal":
            r=next(r for r in g(5).Representation.Representations if r.RepresentationIdentifier=="Reference")
            r.Items[0].Position.Axis.DirectionRatios=[.6,0.,.8]
        if label=="invented-roof":m.create_entity("IfcRoof",GlobalId=guid(97),Name="unexpected roof")
        target=out/(label+".ifc");m.write(target)
        try:metrics(ifc.open(target),"m","window",False)
        except AssertionError as error:
            require(why in str(error),f"{label}: {error}");result[label]={"diagnostic":str(error),"ifc_sha256":sha(target)}
        else:raise AssertionError(f"missed mutated IFC file: {label}")
    return result


def reject_cases(exporter,prior,source,out):
    out.mkdir()
    rejects={}
    for case,num,relation,attr,wrong,error_path in [
        ("host",26,"IfcRelVoidsElement","RelatingBuildingElement","IfcBuildingStorey","openings[].host_id"),
        ("filling",27,"IfcRelFillsElement","RelatedBuildingElement","IfcSpace","openings[].filling.id"),
    ]:
        folder=out/case;folder.mkdir()
        program=folder/"model.sculta";program.write_text(variant(source,invalid=case))
        oldfile=folder/"predecessor-invalid.ifc"
        old=export(prior,program,oldfile)
        require(old.returncode==0 and oldfile.is_file(),f"baseline changed for {case}: {old.stderr.decode()}")
        previous=ifc.open(oldfile);link=previous.by_guid(guid(num))
        require(link.is_a()==relation and getattr(link,attr).is_a()==wrong,f"baseline did not reproduce {case}")
        messages=validator(previous)
        require(len(messages)==1 and messages[0]["attribute"]==attr and "<entity IfcElement>" in messages[0]["message"],
                f"independent schema did not confirm exact structural endpoint issue {case}: {messages}")
        badfile=folder/"candidate.ifc"
        attempted=export(exporter,program,badfile)
        msg=attempted.stderr.decode().strip()
        require(attempted.returncode!=0 and not badfile.exists() and error_path in msg and wrong in msg and "an IfcElement is required" in msg,
                f"candidate did not reject {case} precisely: {msg}")
        badfile.write_text("existing destination")
        retry=export(exporter,program,badfile)
        require(retry.returncode!=0 and retry.stderr.decode().strip()==msg and badfile.read_text()=="existing destination",
                f"candidate overwrote existing IFC or bypassed validation: {case}")
        badfile.unlink()
        rejects[case]={"source_sha256":sha(program),"predecessor_ifc_sha256":sha(oldfile),"predecessor_relation":relation,
                       "predecessor_attribute":attr,"predecessor_actual_type":wrong,"predecessor_validator_issue_count":len(messages),
                       "predecessor_validator_message":messages[0]["message"],"diagnostic":msg,
                       "fresh_output_absent":True,"existing_output_preserved":True}
    return rejects


def archive_sources(archive):
    ids=["IfcRoof","IfcSlab","IfcWindow","IfcElement","IfcDiscreteAccessory","IfcRelVoidsElement","IfcRelFillsElement"]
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
    for label,dimensions,filling,stdin in [("metre","m","window",False),("millimetre-stdin","mm","window",True),("foot","ft","window",False),
                                          ("discrete-accessory","m","discrete",True),("untyped-proxy","m","proxy",True)]:
        folder=a.out/label;folder.mkdir();earlier=folder/"prior";earlier.mkdir()
        program=folder/"model.sculta";program.write_text(source if label=="metre" else variant(source,dimensions,filling))
        current,previous=folder/"roof.ifc",earlier/"roof.ifc"
        for exe,path in [(a.exporter,current),(a.prior,previous)]:
            result=export(exe,program,path,stdin)
            require(result.returncode==0 and path.is_file(),f"{label}: {result.stderr.decode()}")
        m,b=ifc.open(current),ifc.open(previous)
        checked=metrics(m,dimensions,filling)
        require(checked==metrics(b,dimensions,filling),"candidate and prior readback differ")
        canon=normalized(m,current)
        require(canon==normalized(b,previous),"candidate and prior wire differ")
        paired[label]={"source_sha256":sha(program),"ifc_sha256":sha(current),"prior_ifc_sha256":sha(previous),
                       "normalized_ifc_sha256":canon,"readback":checked}
        print(label,checked["geometry"][5]["reader_body_volume_m3"],flush=True)
    require(paired["discrete-accessory"]["readback"]["filling_is_ifc_element"]
            and not paired["discrete-accessory"]["readback"]["filling_is_ifc_built_element"],"IfcElement subclass contrast absent")
    actual_ifc_changes=mutations(a.out/"metre"/"roof.ifc",a.out/"mutations")
    rejected=reject_cases(a.exporter,a.prior,source,a.out/"rejected")
    require(sha(a.exporter)==a.sha256 and sha(a.prior)==a.prior_sha256,"ELF changed during proof")
    report={"reader":ifc.version,"candidate_sha256":a.sha256,"prior_sha256":a.prior_sha256,"fixture_sha256":sha(a.fixture),
            "official_archive_sha256":sha(a.archive),"official_sources":archive_sources(a.archive),"qualified":True,
            "paired":paired,"actual_ifc_mutations":actual_ifc_changes,"rejected":rejected,"valid_output_unchanged":True}
    (a.out/"report.json").write_text(json.dumps(report,indent=2,sort_keys=True)+"\n")
    print(len(paired),"paired IFC exports;",len(actual_ifc_changes),"mutated IFC files detected;",len(rejected),"atomic refusals with B65 invalid files")


if __name__=="__main__":
    main()
