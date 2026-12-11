#!/usr/bin/env python3
"""Read back authored building layer-edge offsets and unchanged Body/Axis."""
import argparse
import copy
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

HEADER="# sculta-ifc:begin v1\n"
FOOTER="# sculta-ifc:end\n"
DECIMAL=re.compile(r"(?<![A-Za-z0-9_])[-+]?(?:\d+(?:\.\d*)?|\.\d+)(?![A-Za-z0-9_])")
CLASSES={1:"IfcProject",2:"IfcBuilding",3:"IfcBuildingStorey",4:"IfcWall",5:"IfcSlab",
         15:"IfcRelAggregates",16:"IfcRelAggregates",17:"IfcRelContainedInSpatialStructure",
         20:"IfcRelAssociatesMaterial"}
FRAMES={2:[12,10,0],3:[0,0,0],4:[2,1,.125],5:[2,1,2.625]}
NAMES=["External cladding","Core","Air gap"]
MATERIALS=["Authored cladding","Authored core",None]
THICKNESSES=[.0625,.125,.0625]
VENTED=[False,False,"UNKNOWN"]

def guid(number):
    return f"0X{number:020d}"


def raw_records(assignment, materials):
    def rr(key):
        return {"ref":key}
    def record(key, entity, **fields):
        return {"key":key,"entity":entity,"fields":fields}
    result=[record(entry["key"],"IfcMaterial",Name=entry["name"]) for entry in materials]
    members=[]
    for i,layer in enumerate(assignment["layers"]):
        key="layer-"+str(i)
        members.append(rr(key))
        fields=dict(Name=layer["name"],LayerThickness=layer["thickness"],IsVentilated=VENTED[i])
        if "material_key" in layer:
            fields["Material"]=rr(layer["material_key"])
        if layer.get("offsets") is not None:
            fields.update(OffsetDirection=layer["offsets"]["direction"],OffsetValues=layer["offsets"]["values"])
            cls="IfcMaterialLayerWithOffsets"
        else:
            cls="IfcMaterialLayer"
        result.append(record(key,cls,**fields))
    result.append(record("set","IfcMaterialLayerSet",MaterialLayers=members,LayerSetName=assignment["name"]))
    result.append(record("usage","IfcMaterialLayerSetUsage",ForLayerSet=rr("set"),LayerSetDirection=assignment["axis"],
                         DirectionSense=assignment["sense"],OffsetFromReferenceLine=assignment["offset"],
                         ReferenceExtent=assignment["reference_extent"]))
    result.append({"entity":"IfcRelAssociatesMaterial","fields":{"GlobalId":assignment["association_id"],
                   "RelatedObjects":[rr(assignment["element_id"])],"RelatingMaterial":rr("usage")}})
    return result


def source(template, length, mode, invalid=None):
    geometry, annotation=template.split(HEADER)
    payload=annotation.split(FOOTER)[0]
    value=json.loads("\n".join(line[2:] for line in payload.splitlines()))
    assignment=value["layer_assignments"][0]
    first,second,third=assignment["layers"]
    if mode in ("legacy","null","extent-only"):
        first.pop("offsets")
    if mode in ("legacy","null"):
        assignment.pop("reference_extent")
    if mode=="null":
        first["offsets"]=None
        assignment["reference_extent"]=None
    if mode=="multiple":
        first["offsets"]={"direction":"AXIS1","values":[0,.25]}
        second["offsets"]={"direction":"AXIS3","values":[0,-.0625]}
    if invalid=="missing-extent":
        del assignment["reference_extent"]
    elif invalid=="zero-extent":
        assignment["reference_extent"]=0
    elif invalid=="negative-extent":
        assignment["reference_extent"]=-1
    elif invalid=="same-direction":
        first["offsets"]["direction"]="AXIS2"
    elif invalid=="unpositioned":
        for key in ("axis","sense","offset","wall_axis","reference_extent"):
            del assignment[key]
    elif invalid=="short-offset-list":
        first["offsets"]["values"]=[.125]
    elif invalid=="long-offset-list":
        first["offsets"]["values"]=[.125,.25,.5]
    elif invalid=="invalid-axis":
        first["offsets"]["direction"]="AXIS4"
    elif invalid=="extent-without-usage":
        del first["offsets"]
        for key in ("axis","sense","offset","wall_axis"):
            del assignment[key]
    scene_factor=SCENE_METRES[length]
    if length!="m":
        geometry=DECIMAL.sub(lambda m: format(float(m[0])/scene_factor,".17g"),geometry)
        geometry=geometry.replace('units("m")',f'units("{length}")')
        for obj in value["objects"]:
            obj["placement"]["origin"]=[i/scene_factor for i in obj["placement"]["origin"]]
        for scalar in ("offset","reference_extent"):
            if assignment.get(scalar) is not None:
                assignment[scalar]/=scene_factor
        if assignment.get("wall_axis") is not None:
            assignment["wall_axis"]=[i/scene_factor for i in assignment["wall_axis"]]
        for layer in assignment["layers"]:
            layer["thickness"]/=scene_factor
            if layer.get("offsets") is not None:
                layer["offsets"]["values"]=[i/scene_factor for i in layer["offsets"]["values"]]
    if mode=="raw":
        value["ifc_records"]=raw_records(value.pop("layer_assignments")[0],value.pop("materials"))
    return geometry+HEADER+"# "+json.dumps(value)+"\n"+FOOTER


def material_graph(model, scale, mode):
    at=lambda n:model.by_guid(guid(n))
    link=at(20)
    require(tuple(link.RelatedObjects)==(at(4),)
            and tuple(model.by_type("IfcRelAssociatesMaterial"))==(link,),"changed exact wall material association")
    usage=link.RelatingMaterial
    require(usage.is_a()=="IfcMaterialLayerSetUsage" and usage.LayerSetDirection=="AXIS2"
            and usage.DirectionSense=="POSITIVE","changed authored stacking")
    close(usage.OffsetFromReferenceLine*scale,-.125,"changed stacking reference offset")
    stack=usage.ForLayerSet
    require(stack.LayerSetName=="Wall assembly sequence","changed authored layer set label")
    layers=stack.MaterialLayers
    require([row.Name for row in layers]==NAMES,"changed layer order or name")
    close([row.LayerThickness*scale for row in layers],THICKNESSES,"changed layer thickness")
    require([row.Material.Name if row.Material else None for row in layers]==MATERIALS,"changed layer material links")
    require([row.IsVentilated for row in layers]==VENTED,"changed authored gap/ventilation")
    extent=2.5 if mode in ("native","multiple","raw","extent-only") else None
    if extent is None:
        require(usage.ReferenceExtent is None,"invented a layer reference extent")
    else:
        require(usage.ReferenceExtent is not None,"lost authored reference extent")
        close(usage.ReferenceExtent*scale,extent,"changed authored reference extent")
    expected={}
    if mode in ("native","raw"):
        expected={0:["AXIS3",[-.125,.25]]}
    if mode=="multiple":
        expected={0:["AXIS1",[0,.25]],1:["AXIS3",[0,-.0625]]}
    for i,layer in enumerate(layers):
        if i not in expected:
            require(layer.is_a()=="IfcMaterialLayer","invented offset subtype")
            continue
        axis,values=expected[i]
        require(layer.is_a()=="IfcMaterialLayerWithOffsets","lost authored offset subtype")
        require(layer.OffsetDirection==axis,"changed authored layer edge direction")
        close(np.array(layer.OffsetValues)*scale,values,"changed signed lower/upper offsets")
    require(len(model.by_type("IfcMaterialLayerWithOffsets"))==len(expected),"invented or lost offset layer")
    return {"reference_extent_m":extent,"edge_offsets":expected,"layer_names":NAMES,
            "material_names":MATERIALS,"thickness_m":THICKNESSES,"ventilation":VENTED,
            "stack_axis":"AXIS2","stack_sense":"POSITIVE","stack_ref_offset_m":-.125}


def readback(path, length, mode, detailed=True):
    model=ifc.open(path)
    require(model.schema_identifier=="IFC4X3_ADD2","wrong IFC schema")
    scale=IFC_METRES[length]
    close(unit.calculate_unit_scale(model),scale,"wrong model unit")
    roots=model.by_type("IfcRoot")
    found={row.GlobalId:row.is_a() for row in roots if re.fullmatch(r"0X[0-9]{20}",row.GlobalId)}
    require(found=={guid(n):cls for n,cls in CLASSES.items()},"changed authored identities")
    generated=[row for row in roots if row.GlobalId not in found]
    require({row.is_a() for row in generated}=={"IfcPropertySet","IfcRelDefinesByProperties","IfcRelDeclares"},
            "unexpected generated IFC root")
    at=lambda n:model.by_guid(guid(n))
    for rel,parent,child in [(15,1,2),(16,2,3)]:
        rel=at(rel)
        require(rel.RelatingObject==at(parent) and tuple(rel.RelatedObjects)==(at(child),),
                "changed project/building/storey hierarchy")
    require(at(17).RelatingStructure==at(3) and tuple(at(17).RelatedElements)==(at(4),at(5)),
            "changed original storey containment")
    for n,origin in FRAMES.items():
        frame=placement.get_local_placement(at(n).ObjectPlacement)
        close(frame[:3,3]*scale,origin,"changed authored world placement")
        close(frame[:3,:3],np.eye(3),"changed authored world orientation")
    material=material_graph(model,scale,mode)
    body={}
    meshes={}
    for n,(lo,hi,volume) in [(4,([1,.875,.125],[3,1.125,2.625],1.25)),
                              (5,([1,.8125,2.625],[3,1.1875,2.75],.09375))]:
        entity=at(n)
        reps={row.RepresentationIdentifier:row for row in entity.Representation.Representations}
        want={"Body":"Tessellation"}
        if n==4 and mode!="raw":
            want={"Body":"SweptSolid","Axis":"Curve2D"}
        require({name:row.RepresentationType for name,row in reps.items()}==want,
                "changed Body or Axis representation")
        if "Axis" in reps:
            axis=reps["Axis"].Items[0]
            require(axis.is_a()=="IfcPolyline","changed authored Axis shape")
            close(np.array([point.Coordinates for point in axis.Points])*scale,[[-1,0],[1,0]],
                  "changed authored Axis exact local span")
        if detailed:
            pts,faces,actual=mesh(entity,True)
            close([pts.min(axis=0),pts.max(axis=0)],[lo,hi],"changed world Body bounds")
            close(actual,volume,"changed world Body volume")
            meshes[n]=(pts,faces)
            body[str(n)]={"representations":want,"volume_m3":actual}
    result={"material":material,"body":body,"identity":found,"world_origins_m":FRAMES,"metres_per_ifc_unit":scale}
    if detailed:
        log=validator.json_logger()
        validator.validate(path,log,express_rules=True)
        require(not log.statements,f"schema/EXPRESS findings: {log.statements}")
        result["express_findings"]=0
    return model,result,meshes


def normalized(model,path,without_changes=False):
    text=re.sub(r"FILE_NAME\([^\n]*\);","FILE_NAME(<fixture>);",path.read_text(),count=1)
    if without_changes:
        text="\n".join(line for line in text.splitlines() if not any(k in line for k in (
            "=IFCMATERIALLAYER(", "=IFCMATERIALLAYERWITHOFFSETS(", "=IFCMATERIALLAYERSETUSAGE(")))
    for row in model.by_type("IfcRoot"):
        if not re.fullmatch(r"0X[0-9]{20}",row.GlobalId):
            text=text.replace("'"+row.GlobalId+"'","'<GENERATED>'")
    return hashlib.sha256(text.encode()).hexdigest()


def export_succeeds(exe,src,dst,stdin=False):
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
        ("collapsed-edge-and-stack-directions","changed authored layer edge direction"),
        ("missing-extent","lost authored reference extent"),
        ("wrong-signed-value-order","changed signed lower/upper offsets"),
        ("moved-layer-in-stack","changed layer order"),
        ("wrong-material-target","changed exact wall material association"),
        ("moved-native-wall","changed authored world placement"),
        ("wrong-axis","changed authored Axis exact local span"),
    ]
    reply={}
    for label,why in controls:
        model=ifc.open(path)
        link=model.by_guid(guid(20))
        usage=link.RelatingMaterial
        layers=usage.ForLayerSet.MaterialLayers
        wall=model.by_guid(guid(4))
        if label=="collapsed-edge-and-stack-directions":
            layers[0].OffsetDirection=usage.LayerSetDirection
        elif label=="missing-extent":
            usage.ReferenceExtent=None
        elif label=="wrong-signed-value-order":
            layers[0].OffsetValues=layers[0].OffsetValues[::-1]
        elif label=="moved-layer-in-stack":
            usage.ForLayerSet.MaterialLayers=(layers[1],layers[0],layers[2])
        elif label=="wrong-material-target":
            link.RelatedObjects=(model.by_guid(guid(5)),)
        elif label=="moved-native-wall":
            point=wall.ObjectPlacement.RelativePlacement.Location
            x,y,z=point.Coordinates
            point.Coordinates=(x+.125,y,z)
        elif label=="wrong-axis":
            shape=next(row for row in wall.Representation.Representations if row.RepresentationIdentifier=="Axis")
            shape.Items[0].Points[1].Coordinates=(.875,0.)
        dst=out/(label+".ifc")
        model.write(dst)
        try:
            readback(dst,"m","native",detailed=False)
        except AssertionError as error:
            require(why in str(error),f"{label}: {error}")
            control={"diagnostic":str(error),"ifc_sha256":sha(dst)}
        else:
            raise AssertionError(f"mutation survived: {label}")
        if label in ("collapsed-edge-and-stack-directions","missing-extent"):
            log=validator.json_logger()
            validator.validate(dst,log,express_rules=True)
            require(not log.statements,"informal-only condition incorrectly reported as a formal rule")
            control["express_findings"]=0
            control["classification"]="published IFC application rule, checked on authored layer usage"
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
        ("metre-native","m","native","legacy",False),
        ("millimetre-native","mm","native","legacy",False),
        ("feet-native-stdin","ft","native","legacy",True),
        ("several-offsets","m","multiple","legacy",False),
        ("extent-without-offsets","m","extent-only","legacy",False),
        ("legacy-unchanged","m","legacy","legacy",False),
        ("null-unchanged","m","null","legacy",False),
        ("schema-records-raw-unchanged","m","raw","raw",False),
    ]:
        stage=arg.out/label
        stage.mkdir()
        (stage/"prior").mkdir()
        current, previous=stage/"model.sculta",stage/"prior/model.sculta"
        current.write_text(source(template,length,now))
        previous.write_text(source(template,length,old))
        output, earlier=stage/"model.ifc",stage/"prior/model.ifc"
        export_succeeds(arg.exporter,current,output,stdin)
        export_succeeds(arg.prior,previous,earlier,stdin)
        m,r,mesh_now=readback(output,length,now)
        prev,r_old,mesh_old=readback(earlier,length,old)
        for k,(points,faces) in mesh_now.items():
            old_points,old_faces=mesh_old[k]
            close(points,old_points,f"{label}: Body vertices changed {k}")
            require(np.array_equal(faces,old_faces),f"{label}: Body topology changed {k}")
        prior_invariant=copy.deepcopy(r_old)
        prior_invariant["material"].update({field:r["material"][field] for field in ("reference_extent_m","edge_offsets")})
        require(r==prior_invariant,f"{label}: other material, identity or geometry changed")
        digest,old_digest=normalized(m,output),normalized(prev,earlier)
        invariant_digest,prior_invariant_digest=normalized(m,output,True),normalized(prev,earlier,True)
        require(invariant_digest==prior_invariant_digest,f"{label}: wire changed outside material layer/usage rows")
        unchanged=now in ("null","legacy","raw")
        if unchanged:
            require(digest==old_digest,f"{label}: changed pre-existing wire")
        paired[label]={"source_sha256":sha(current),"prior_source_sha256":sha(previous),
                       "ifc_sha256":sha(output),"prior_ifc_sha256":sha(earlier),
                       "normalized_ifc_sha256":digest,"prior_normalized_ifc_sha256":old_digest,
                       "unchanged_wire_required":unchanged,"unchanged_outside_changed_rows_sha256":invariant_digest,
                       "readback":r,"prior_readback":r_old}
        print(label,"passed",flush=True)
    folder=arg.out/"rejected"
    folder.mkdir()
    first=refusal(arg.prior,arg.out/"metre-native/model.sculta",folder,"unknown field `offsets`")
    invalid={}
    for label,why in [
        ("missing-extent","requires layer_assignments[0].reference_extent"),
        ("zero-extent","layer_assignments[0].reference_extent: IfcPositiveLengthMeasure"),
        ("negative-extent","layer_assignments[0].reference_extent: IfcPositiveLengthMeasure"),
        ("same-direction","must differ from LayerSetDirection"),
        ("unpositioned","requires explicitly authored layer set usage"),
        ("short-offset-list","invalid annotation JSON"),
        ("long-offset-list","invalid annotation JSON"),
        ("invalid-axis","invalid annotation JSON"),
        ("extent-without-usage","reference_extent: requires explicitly authored layer set usage"),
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
