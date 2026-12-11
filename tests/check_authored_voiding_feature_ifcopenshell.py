#!/usr/bin/env python3
"""Verify one authored IFC4X3_ADD2 porch notch using actual IFC readback."""
import argparse
import hashlib
import json
from pathlib import Path
import re

import ifcopenshell as ifc
import ifcopenshell.geom
import ifcopenshell.validate as validator
from ifcopenshell.util import placement, unit
from ifcopenshell.util.shape import get_faces, get_vertices, get_volume
import numpy as np
from check_combined_house_ifcopenshell import (
    IFC_METRES, PINNED_READER, SCENE_METRES, close, export, mesh, require, sha,
)

HEADER="# sculta-ifc:begin v1\n"; FOOTER="# sculta-ifc:end\n"
DECIMAL=re.compile(r"(?<![A-Za-z0-9_])[-+]?(?:\d+(?:\.\d*)?|\.\d+)(?![A-Za-z0-9_])")
CLASSES={1:"IfcProject",2:"IfcBuilding",3:"IfcBuildingStorey",4:"IfcBeam",5:"IfcVoidingFeature",
         6:"IfcColumn",15:"IfcRelAggregates",16:"IfcRelAggregates",
         17:"IfcRelContainedInSpatialStructure",20:"IfcRelVoidsElement"}
FRAMES={2:[12,10,0],3:[0,0,0],4:[2,1,2.5],5:[2,1,2.75],6:[.5,1,0]}


def g(n):
    return f"0N{n:020d}"


def source(fixture,raw_fixture,length,mode,bad=None):
    raw=mode.startswith("raw")
    geometry,annotation=(raw_fixture if raw else fixture).split(HEADER)
    payload=annotation.split(FOOTER)[0]
    value=json.loads("\n".join(line[2:] for line in payload.splitlines()))
    objects=value["objects"]; relations=value["relationships"]
    if "reference" in mode:
        geometry=geometry.replace("beam=box(4,.5,.5,z0=0) | move(2,1,2.5)",
            "beam=box(4,.5,.5,z0=0) | move(2,1,2.5) | cut(box(1,.75,.5,z0=0) | move(2,1,2.75))")
        if raw:
            next(x for x in value["ifc_records"] if x.get("key")=="notch-body")["fields"]["RepresentationIdentifier"]="Reference"
        else:
            value["openings"][0]["mode"]="REFERENCE"
    if mode=="legacy-opening":
        objects[-1]["ifc_class"]="IfcOpeningElement"
        objects[-1]["predefined_type"]="RECESS"
    if mode=="plain":
        geometry="\n".join(line for line in geometry.splitlines() if not line.startswith("notch="))+"\n"
        objects.pop()
        value.pop("openings")
    if bad=="unlinked":
        value["openings"]=[]
    elif bad=="two-hosts":
        value["openings"].append({"id":g(5),"host_id":g(6),"mode":"BODY","voids_id":g(21)})
    elif bad=="filled-notch":
        value["openings"][0]["fillings"]=[{"id":g(6),"fills_id":g(21)}]
    elif bad=="direct-containment":
        relations[2]["related_ids"].append(g(5))
    elif bad=="raw-double-void":
        value["ifc_records"]=[{"entity":"IfcRelVoidsElement","fields":{
            "RelatingBuildingElement":{"ref":g(4)},"RelatedOpeningElement":{"ref":g(5)}
        }}]
    elif bad=="unexpected-enum":
        objects[-1]["predefined_type"]="SLOT"
    elif bad=="another-cut-on-notch":
        objects.append({"id":g(8),"ifc_class":"IfcOpeningElement"})
        value["openings"].append({"id":g(8),"host_id":g(5),"mode":"BODY","voids_id":g(21)})
    elif bad=="use-notch-as-filling":
        objects.append({"id":g(8),"ifc_class":"IfcOpeningElement"})
        value["openings"].append({"id":g(8),"host_id":g(4),"mode":"BODY","voids_id":g(21),
                                  "filling":{"id":g(5),"fills_id":g(22)}})
    scene_scale=SCENE_METRES[length]; ifc_scale=IFC_METRES[length]
    if length!="m":
        geometry=DECIMAL.sub(lambda m: format(float(m[0])/scene_scale,".17g"),geometry)
        geometry=geometry.replace('units("m")',f'units("{length}")')
        for row in objects:
            if "placement" in row:
                row["placement"]["origin"]=[i/scene_scale for i in row["placement"]["origin"]]
        for row in value.get("ifc_records",[]):
            for field in ("XDim","YDim","Depth","Precision"):
                if field in row["fields"]:
                    row["fields"][field]/=ifc_scale
            if row["entity"]=="IfcCartesianPoint":
                row["fields"]["Coordinates"]=[i/ifc_scale for i in row["fields"]["Coordinates"]]
    return geometry+HEADER+"# "+json.dumps(value)+"\n"+FOOTER


def gross_geometry(entity):
    s=ifcopenshell.geom.settings()
    s.set("use-world-coords",True)
    s.set("disable-opening-subtractions",True)
    shape=ifcopenshell.geom.create_shape(s,entity)
    return get_vertices(shape.geometry),get_faces(shape.geometry),float(get_volume(shape.geometry))


def readback(path,length,mode,detailed=True):
    model=ifc.open(path); scale=IFC_METRES[length]
    require(model.schema_identifier=="IFC4X3_ADD2","wrong IFC schema")
    close(unit.calculate_unit_scale(model),scale,"wrong model unit")
    roots=model.by_type("IfcRoot")
    found={row.GlobalId:row.is_a() for row in roots if re.fullmatch(r"0N[0-9]{20}",row.GlobalId)}
    wanted={g(n):cls for n,cls in CLASSES.items() if not (mode=="plain" and n in (5,20))}
    if mode=="legacy-opening": wanted[g(5)]="IfcOpeningElement"
    require(found==wanted,"changed authored identities")
    generated=[row for row in roots if row.GlobalId not in found]
    require({row.is_a() for row in generated}=={"IfcPropertySet","IfcRelDefinesByProperties","IfcRelDeclares"},
            "unexpected generated IFC root")
    at=lambda n:model.by_guid(g(n))
    require(at(15).RelatingObject==at(1) and tuple(at(15).RelatedObjects)==(at(2),)
            and at(16).RelatingObject==at(2) and tuple(at(16).RelatedObjects)==(at(3),),
            "changed existing spatial aggregation")
    require(at(17).RelatingStructure==at(3) and tuple(at(17).RelatedElements)==(at(4),at(6)),
            "changed existing storey containment")
    for n,origin in FRAMES.items():
        if mode=="plain" and n==5:
            continue
        frame=placement.get_local_placement(at(n).ObjectPlacement)
        close(frame[:3,3]*scale,origin,"changed authored host/cutter world placement")
        close(frame[:3,:3],np.eye(3),"changed authored orientation")
    require(not model.by_type("IfcRelFillsElement"),"invented a filling")
    mode_is_reference="reference" in mode
    feature_result=None
    frame=placement.get_local_placement(at(4).ObjectPlacement)
    if mode!="plain":
        feature=at(5); beam=at(4); link=at(20)
        require(link.RelatingBuildingElement==beam and link.RelatedOpeningElement==feature
                and tuple(beam.HasOpenings)==(link,) and tuple(feature.VoidsElements)==(link,)
                and tuple(model.by_type("IfcRelVoidsElement"))==(link,),"changed one authored host/void link")
        require(not feature.ContainedInStructure and not feature.FillsVoids and not feature.HasOpenings,
                "changed forbidden feature relationship role")
        enum="RECESS" if mode=="legacy-opening" else "NOTCH"
        require(feature.PredefinedType==enum and feature.Name=="Authored beam notch",
                "changed authored notch type/name")
        rep=feature.Representation.Representations
        expected_role="Reference" if mode_is_reference else "Body"
        expected_type="SweptSolid" if mode.startswith("raw") else "Tessellation"
        require(len(rep)==1 and (rep[0].RepresentationIdentifier,rep[0].RepresentationType)
                ==(expected_role,expected_type),"changed independent cutter representation")
        feature_result={"role":expected_role,"type":enum,"authored_host":g(4),"void_id":g(20)}
        if detailed:
            if mode_is_reference:
                pts,_,volume=mesh(rep[0].Items[0],True)
                transform=placement.get_local_placement(feature.ObjectPlacement)
                pts=pts @ transform[:3,:3].T + transform[:3,3]*scale
            else:
                pts,_,volume=mesh(feature,True)
            bounds=[pts.min(axis=0).tolist(),pts.max(axis=0).tolist()]
            close(bounds,[[1.5,.625,2.75],[2.5,1.375,3.25]],"changed authored cut geometry")
            close(volume,.375,"changed authored cutter volume")
            feature_result.update(world_bounds_m=bounds,volume_m3=volume)
    else:
        require(not model.by_type("IfcRelVoidsElement") and not model.by_type("IfcVoidingFeature"),
                "invented a subtraction when omitted")
    body={}; meshes={}
    for k,target in [(4, .875 if mode_is_reference else 1.),(6,.15625)]:
        row=at(k)
        require([(v.RepresentationIdentifier,v.RepresentationType) for v in row.Representation.Representations]
                ==[("Body","Tessellation")],"changed original host or sibling Body representation")
        if detailed:
            pts,faces,volume=gross_geometry(row)
            close(volume,target,"changed authored Body independently of any receiver subtraction")
            meshes[k]=(pts,faces)
            _,_,with_rel=mesh(row,True)
            close(with_rel,.875 if k==4 and mode!="plain" else target,
                  "changed actual IFC geometry after relationship evaluation")
            body[str(k)]={"bounds_m":[pts.min(axis=0).tolist(),pts.max(axis=0).tolist()],
                          "authored_body_volume_m3":volume,"receiver_volume_m3":with_rel}
    result={"authored_identity":found,"authored_feature":feature_result,"body":body}
    if detailed:
        log=validator.json_logger()
        validator.validate(path,log,express_rules=True)
        require(not log.statements,f"schema/EXPRESS findings: {log.statements}")
        result["express_findings"]=0
    return model,result,meshes


def normalized(model,path):
    text=re.sub(r"FILE_NAME\([^\n]*\);","FILE_NAME(<fixture>);",path.read_text(),count=1)
    for row in model.by_type("IfcRoot"):
        if not re.fullmatch(r"0N[0-9]{20}",row.GlobalId):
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
        ("remove-void","changed authored identities",None),
        ("rehost-notch","changed one authored host/void link",None),
        ("contain-notch","changed existing storey containment","IfcFeatureElement.NotContained"),
        ("changed-notch-type","changed authored notch type/name",None),
        ("shift-cutter","changed authored host/cutter world placement",None),
        ("body-written-as-reference","changed independent cutter representation",None),
    ]
    reply={}
    for label,why,rule in controls:
        model=ifc.open(path); at=lambda n:model.by_guid(g(n))
        if label=="remove-void":
            model.remove(at(20))
        elif label=="rehost-notch":
            at(20).RelatingBuildingElement=at(6)
        elif label=="contain-notch":
            at(17).RelatedElements=(at(4),at(6),at(5))
        elif label=="changed-notch-type":
            at(5).PredefinedType="HOLE"
        elif label=="shift-cutter":
            point=at(5).ObjectPlacement.RelativePlacement.Location
            x,y,z=point.Coordinates
            point.Coordinates=(x+.125,y,z)
        elif label=="body-written-as-reference":
            at(5).Representation.Representations[0].RepresentationIdentifier="Reference"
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


def compare(candidate,baseline,label):
    require(candidate["authored_identity"]==baseline["authored_identity"],"changed authored IDs")
    for k,p in candidate["body"].items():
        old=baseline["body"][k]
        for field in p:
            close(p[field],old[field],f"{label} changed {k} {field}")
    if candidate["authored_feature"] is not None:
        p=candidate["authored_feature"]; old=baseline["authored_feature"]
        for field in ("role","type","authored_host","void_id"):
            require(p[field]==old[field],f"{label}: changed authored {field}")
        for field in ("world_bounds_m","volume_m3"):
            close(p[field],old[field],f"{label} changed cutter {field}")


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
    fixture=arg.fixture.read_text()
    rawfile=arg.fixture.with_name("raw-comparator.sculta")
    raw=rawfile.read_text()
    paired={}
    for label,length,now,old,stdin in [
        ("metre-body","m","native","raw",False),
        ("millimetre-body","mm","native","raw",False),
        ("feet-body-stdin","ft","native","raw",True),
        ("precut-reference","m","native-reference","raw-reference",False),
        ("legacy-opening-unchanged","m","legacy-opening","legacy-opening",False),
        ("raw-unchanged","m","raw","raw",False),
        ("plain-unchanged","m","plain","plain",False),
    ]:
        stage=arg.out/label
        stage.mkdir()
        (stage/"prior").mkdir()
        current, previous=stage/"model.sculta",stage/"prior/model.sculta"
        current.write_text(source(fixture,raw,length,now))
        previous.write_text(source(fixture,raw,length,old))
        output, earlier=stage/"model.ifc",stage/"prior/model.ifc"
        success(arg.exporter,current,output,stdin)
        success(arg.prior,previous,earlier,stdin)
        m,r,mesh_now=readback(output,length,now)
        prev,r_old,mesh_old=readback(earlier,length,old)
        for k,(points,faces) in mesh_now.items():
            old_points,old_faces=mesh_old[k]
            close(points,old_points,f"{label}: Body vertices changed {k}")
            require(np.array_equal(faces,old_faces),f"{label}: Body topology changed {k}")
        compare(r,r_old,label)
        digest,old_digest=normalized(m,output),normalized(prev,earlier)
        unchanged=now in ("legacy-opening","plain","raw")
        if unchanged:
            require(digest==old_digest,f"{label}: changed pre-existing wire")
        paired[label]={"source_sha256":sha(current),"prior_source_sha256":sha(previous),
                       "ifc_sha256":sha(output),"prior_ifc_sha256":sha(earlier),
                       "normalized_ifc_sha256":digest,"prior_normalized_ifc_sha256":old_digest,
                       "unchanged_wire_required":unchanged,"readback":r,"prior_readback":r_old}
        print(label,"passed",flush=True)
    folder=arg.out/"rejected"
    folder.mkdir()
    first=refusal(arg.prior,arg.out/"metre-body/model.sculta",folder,"requires ifc_class IfcOpeningElement")
    invalid={}
    for label,why in [
        ("unlinked","requires its authored host relationship"),
        ("two-hosts","requires one distinct host"),
        ("filled-notch","IfcRelFillsElement.RelatingOpeningElement requires IfcOpeningElement"),
        ("direct-containment","IfcFeatureElement.NotContained"),
        ("raw-double-void","native feature must have one authored voids relationship"),
        ("unexpected-enum","PredefinedType"),
        ("another-cut-on-notch","IfcFeatureElementSubtraction.HasNoSubtraction"),
        ("use-notch-as-filling","IfcFeatureElementSubtraction.IsNotFilling"),
    ]:
        src=folder/(label+".sculta")
        src.write_text(source(fixture,raw,"m","native",label))
        invalid[label]=refusal(arg.exporter,src,folder,why)
    mutations=mutate(arg.out/"metre-body/model.ifc",arg.out/"mutations")
    require(sha(arg.exporter)==arg.sha256 and sha(arg.prior)==arg.prior_sha256,"ELF changed during proof")
    report={"reader":ifc.version,"candidate_sha256":arg.sha256,"prior_sha256":arg.prior_sha256,
            "fixture_sha256":sha(arg.fixture),"raw_fixture_sha256":sha(rawfile),
            "qualified":True,"paired":paired,"actual_ifc_mutations":mutations,
            "atomic_refusals":invalid,"prior_native_refusal":first}
    (arg.out/"report.json").write_text(json.dumps(report,indent=2,sort_keys=True)+"\n")
    print(len(paired),"paired outputs;",len(invalid),"atomic refusals;",len(mutations),"IFC mutations")


if __name__=="__main__":
    main()
