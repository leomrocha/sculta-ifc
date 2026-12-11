#!/usr/bin/env python3
"""Read back an authored two-room envelope and the B67 crossing-loop defects."""
import argparse
import hashlib
import json
from pathlib import Path
import re
from zipfile import ZipFile

import ifcopenshell as ifc
import ifcopenshell.validate
from ifcopenshell.util import placement, unit
from ifcopenshell.util.shape import get_area
import numpy as np

from check_combined_house_ifcopenshell import PINNED_READER, SCENE_METRES, IFC_METRES, close, export, mesh, require, sha

CATEGORIES={1:"IfcProject",2:"IfcBuilding",3:"IfcBuildingStorey",4:"IfcSpace",5:"IfcSpace",6:"IfcWall",7:"IfcOpeningElement",8:"IfcWindow",
            21:"IfcRelAggregates",22:"IfcRelAggregates",23:"IfcRelAggregates",24:"IfcRelContainedInSpatialStructure",
            25:"IfcRelVoidsElement",26:"IfcRelFillsElement"}
BOUNDARIES={31:(4,6,32,None),32:(5,6,31,None),33:(4,8,34,31),34:(5,8,33,32)}
ROOM_VOLUME=6*3*2.75
GROSS_WALL=6*.25*2.75
WINDOW_AREA=1.25*1.125
NET_WALL=GROSS_WALL-WINDOW_AREA*.25


def guid(n):
    return f"0e{n:020d}"


def expected_polygon(n,concave=False):
    y=0 if n in [31,33] else .25
    xz=([[0,0],[0,2.25],[1,2.25],[1,2.75],[3,2.75],[6,2.75],[6,0]] if concave and n in [31,32] else
        [[0,0],[0,2.75],[6,2.75],[6,0]] if n in [31,32] else [[2.375,.875],[2.375,2],[3.625,2],[3.625,.875]])
    if n in [32,34]:xz=xz[::-1]
    return [[x,y,z] for x,z in xz]


def variant(source,dimensions="m",form="full",invalid=None):
    marker="# sculta-ifc:begin v1\n"
    code,tail=source.split(marker)
    payload=tail.split("# sculta-ifc:end",1)[0]
    data=json.loads("\n".join(line[2:] for line in payload.splitlines()))
    if form=="concave":
        for n,b in zip([31,32],data["space_boundaries"]):
            points=expected_polygon(n,True)
            b["surface_on_related_element"]["polygon"]=points
            b["polygon"]=[[x,y+3,z] for x,y,z in points] if n==31 else [[6-x,3.25-y,z] for x,y,z in points]
    elif form=="partial":
        for b in data["space_boundaries"]:b.pop("surface_on_related_element")
        for key in ["normal","polygon"]:data["space_boundaries"][0].pop(key)
    elif form=="none":data.pop("space_boundaries")
    if invalid:
        side,kind=invalid.split('-'); b=data["space_boundaries"][0]
        block=b if side=="space" else b["surface_on_related_element"]
        ring=block["polygon"]
        if kind=="cross":ring[1],ring[2]=ring[2],ring[1]
        else:
            y=ring[0][1]
            block["polygon"]=[[0,y,0],[0,y,.5],[0,y,1],[0,y,2]]
    scene_length=SCENE_METRES[dimensions]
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
        for assignment in data["layer_assignments"]:
            assignment["offset"]/=scene_length
            assignment["wall_axis"]=[x/scene_length for x in assignment["wall_axis"]]
            for layer in assignment["layers"]:layer["thickness"]/=scene_length
        for boundary in data.get("space_boundaries",[]):
            for block in [boundary,boundary.get("surface_on_related_element",{})]:
                if "polygon" in block:block["polygon"]=[[x/scene_length for x in point] for point in block["polygon"]]
    return code+marker+"# "+json.dumps(data)+"\n# sculta-ifc:end\n"


def validator(model):
    log=ifcopenshell.validate.json_logger()
    ifcopenshell.validate.validate(model,log,express_rules=True)
    return log.statements


def normalized(model,path,form):
    text=path.read_text()
    text=re.sub(r"(FILE_NAME\('[^']*',)'[^']*'",r"\1'<UTC>'",text,count=1)
    keep={guid(n) for n in CATEGORIES}
    if form!="none":keep.update(guid(n) for n in BOUNDARIES)
    for row in model.by_type("IfcRoot"):
        if row.GlobalId not in keep:text=text.replace("'"+row.GlobalId+"'","'<GENERATED>'")
    return hashlib.sha256(text.encode()).hexdigest()


def plane_area(plane):
    q=ifcopenshell.geom.create_shape(ifcopenshell.geom.settings(),plane)
    return float(get_area(q.geometry if hasattr(q,"geometry") else q))


def read_plane(surface,owner,length):
    require(surface.is_a()=="IfcCurveBoundedPlane","wrong connection surface entity")
    require(len(surface.InnerBoundaries)==0,"invented clipping loop")
    poly=surface.OuterBoundary
    require(poly.is_a()=="IfcPolyline","wrong space boundary curve entity")
    out=np.array([p.Coordinates for p in poly.Points]); require(out.ndim==2 and out.shape[1]==2,"incorrect STEP curve dimensions")
    require(len(out)>=4 and np.array_equal(out[0],out[-1]),"curve not explicitly closed")
    local=np.column_stack([out,np.zeros(len(out))])
    plane=placement.get_axis2placement(surface.BasisSurface.Position)
    object_frame=placement.get_local_placement(owner.ObjectPlacement)
    transform=object_frame@plane
    world=(local@transform[:3,:3].T+transform[:3,3])*length
    return world,transform[:3,2]


def metrics(model,dimensions,form="full",geometry=True):
    require(model.schema_identifier=="IFC4X3_ADD2","wrong IFC schema")
    g=lambda n:model.by_guid(guid(n))
    products={p.GlobalId:p.is_a() for p in model.by_type("IfcProduct")}
    require(products=={guid(n):CATEGORIES[n] for n in range(2,9)},"extra, lost or retyped product")
    require(all(g(n).is_a()==c for n,c in CATEGORIES.items()),"wrong authored IFC root class")
    roots=[x.GlobalId for x in model.by_type("IfcRoot")];require(len(roots)==len(set(roots)),"duplicate GlobalId")
    found={r.GlobalId for r in model.by_type("IfcRelSpaceBoundary")}
    expect={guid(n) for n in BOUNDARIES} if form!="none" else set()
    require(found==expect,"added, removed, or guessed space boundary")
    scale=unit.calculate_unit_scale(model);close(scale,IFC_METRES[dimensions],"wrong IFC length units")
    for num,parent,children in [(21,1,[2]),(22,2,[3]),(23,3,[4,5])]:
        r=g(num)
        require(r.RelatingObject==g(parent) and set(r.RelatedObjects)=={g(x) for x in children},"changed aggregate members or parent")
    require(g(24).RelatingStructure==g(3) and set(g(24).RelatedElements)=={g(6),g(8)},"changed wall/window containment")
    require(g(25).RelatingBuildingElement==g(6) and g(25).RelatedOpeningElement==g(7),"changed wall opening link")
    require(g(26).RelatingOpeningElement==g(7) and g(26).RelatedBuildingElement==g(8),"changed window filling link")
    require(g(8).PredefinedType=="WINDOW","changed window type")
    for n,pos in [(2,[10,5,0]),(4,[0,-3,0]),(5,[6,3.25,0]),(6,[0,0,0]),(8,[2.375,0,.875])]:
        x=placement.get_local_placement(g(n).ObjectPlacement);close(x[:3,3]*scale,pos,f"changed occurrence placement {n}")
    mat=[a.RelatingMaterial for a in g(6).HasAssociations if a.is_a()=="IfcRelAssociatesMaterial"]
    require(len(mat)==1 and mat[0].is_a()=="IfcMaterialLayerSetUsage","changed material layer usage")
    use=mat[0];require(use.LayerSetDirection=="AXIS2" and use.DirectionSense=="POSITIVE","changed material layer direction")
    close(use.OffsetFromReferenceLine,0,"changed material offset")
    layers=[(x.Material.Name,x.LayerThickness*scale) for x in use.ForLayerSet.MaterialLayers]
    require([name for name,value in layers]==["Synthetic Layer South","Synthetic Layer North"],"changed material layer order")
    close([val for name,val in layers],[.0625,.1875],"changed layer thickness")
    require(not model.by_type("IfcMaterialProperties"),"invented authored material properties")
    regions={}
    if form!="none":
        for n,(space,element,other,parent) in BOUNDARIES.items():
            b=g(n)
            require(b.is_a()=="IfcRelSpaceBoundary2ndLevel" and b.Description=="2a","wrong authored boundary level or type")
            require(b.RelatingSpace==g(space) and b.RelatedBuildingElement==g(element),"moved either boundary endpoint")
            require(b.CorrespondingBoundary==g(other),"changed corresponding boundary")
            require(b.ParentBoundary==(g(parent) if parent else None),"changed parent or child boundary")
            require(b.PhysicalOrVirtualBoundary=="PHYSICAL" and b.InternalOrExternalBoundary=="INTERNAL","changed authored boundary classification")
            if form=="partial" and n==31:
                require(b.ConnectionGeometry is None,"guessed geometry for logical boundary")
                regions[n]={"logical":True};continue
            conn=b.ConnectionGeometry
            require(conn is not None and conn.is_a()=="IfcConnectionSurfaceGeometry","missing authored boundary geometry")
            expected=expected_polygon(n,form=="concave")
            a,norm=read_plane(conn.SurfaceOnRelatingElement,g(space),scale)
            close(a,[*expected,expected[0]],"changed space-side boundary points/order")
            close(norm,[0,1 if space==4 else -1,0],"changed space-side boundary normal")
            state={"world_polygon_m":a.tolist(),"normal":norm.tolist(),"related_side":None}
            if geometry:
                intended=16.0 if n in [31,32] and form=="concave" else 16.5 if n in [31,32] else WINDOW_AREA
                area=plane_area(conn.SurfaceOnRelatingElement);close(area,intended,"wrong independently read space-side region area")
                state["space_area_m2"]=area
            if form=="partial":
                require(conn.SurfaceOnRelatedElement is None,"guessed related-element boundary surface")
            else:
                require(conn.SurfaceOnRelatedElement is not None,"lost related-element boundary surface")
                bpoints,bnorm=read_plane(conn.SurfaceOnRelatedElement,g(element),scale)
                close(bpoints,a,"space/element scopes no longer describe the same interface")
                close(bnorm,norm,"changed related-element boundary normal")
                state["related_side"]={"world_polygon_m":bpoints.tolist(),"normal":bnorm.tolist()}
                if geometry:
                    area=plane_area(conn.SurfaceOnRelatedElement);close(area,intended,"wrong independently read element-side region area")
                    state["related_side"]["area_m2"]=area
            regions[n]=state
    roles={n:{r.RepresentationIdentifier:r for r in g(n).Representation.Representations} for n in range(4,9)}
    require({k:v.RepresentationType for k,v in roles[6].items()}=={"Body":"SweptSolid","Axis":"Curve2D"},"changed layered wall Body/Axis")
    result={"products":products,"boundary_ids":sorted(found),"ifc_length_m_per_unit":scale,"boundary_regions":regions,"material_layers":layers,"geometry":{}}
    if geometry:
        for n,expect in [(4,ROOM_VOLUME),(5,ROOM_VOLUME),(6,GROSS_WALL),(7,.5*WINDOW_AREA),(8,.25*WINDOW_AREA)]:
            vertices,triangles,volume=mesh(roles[n]["Body"].Items[0]);close(volume,expect,f"changed body volume {n}")
            result["geometry"][n]={"body_volume_m3":volume,"body_mesh_sha256":hashlib.sha256(vertices.tobytes()+triangles.tobytes()).hexdigest()}
        vol=mesh(g(6),True)[2];close(vol,NET_WALL,"window opening incorrectly subtracted or changed wall geometry")
        result["geometry"][6]["wall_with_opening_volume_m3"]=vol
        issues=validator(model);require(not issues,f"schema/EXPRESS: {issues}")
        result["express_issue_count"]=0
    return result


def mutations(source,out):
    out.mkdir()
    result={}
    for label,why in [("wrong-window-parent","changed parent or child boundary"), ("wrong-opposite-face","changed corresponding boundary"),
                      ("shifted-child-plane","changed space-side boundary points"),("lost-related-surface","lost related-element boundary surface"),
                      ("layer-order","changed material layer order"),("extra-boundary","added, removed, or guessed space boundary"),
                      ("crossed-outer-wire","changed space-side boundary points")]:
        m=ifc.open(source);g=lambda n:m.by_guid(guid(n))
        if label=="wrong-window-parent":g(33).ParentBoundary=g(32)
        if label=="wrong-opposite-face":g(31).CorrespondingBoundary=g(34)
        if label=="shifted-child-plane":
            point=g(33).ConnectionGeometry.SurfaceOnRelatingElement.BasisSurface.Position.Location
            x,y,z=point.Coordinates;point.Coordinates=[x+.0625,y,z]
        if label=="lost-related-surface":g(31).ConnectionGeometry.SurfaceOnRelatedElement=None
        if label=="layer-order":
            layer=next(a.RelatingMaterial for a in g(6).HasAssociations if a.is_a()=="IfcRelAssociatesMaterial").ForLayerSet
            layer.MaterialLayers=layer.MaterialLayers[::-1]
        if label=="extra-boundary":m.create_entity("IfcRelSpaceBoundary",GlobalId=guid(97),RelatingSpace=g(4),RelatedBuildingElement=g(6),
                                                 PhysicalOrVirtualBoundary="PHYSICAL",InternalOrExternalBoundary="INTERNAL")
        if label=="crossed-outer-wire":
            ring=g(31).ConnectionGeometry.SurfaceOnRelatingElement.OuterBoundary
            a,b,c,d,closing=ring.Points
            ring.Points=[a,c,b,d,closing]
        target=out/(label+".ifc");m.write(target)
        try:metrics(ifc.open(target),"m",geometry=False)
        except AssertionError as error:
            require(why in str(error),f"{label}: {error}");result[label]={"diagnostic":str(error),"ifc_sha256":sha(target)}
        else:raise AssertionError(f"missed mutated IFC file: {label}")
    return result


def signed_area(ring):
    return .5*(ring[:-1,0]@ring[1:,1]-ring[:-1,1]@ring[1:,0])


def crossings(ring):
    def side(a,b,c):return (b[0]-a[0])*(c[1]-a[1])-(b[1]-a[1])*(c[0]-a[0])
    count=0
    for i,(a,b) in enumerate(zip(ring[:-1],ring[1:])):
        for c,d in zip(ring[i+2:-1],ring[i+3:]):
            if side(a,b,c)*side(a,b,d)<0 and side(c,d,a)*side(c,d,b)<0:count+=1
    return count


def reject_cases(exporter,prior,source,out):
    out.mkdir();results={}
    for side in ["space","related"]:
        key="SurfaceOnRelatingElement" if side=="space" else "SurfaceOnRelatedElement"
        field=".polygon" if side=="space" else ".surface_on_related_element.polygon"
        for kind in ["cross","zero"]:
            name=side+'-'+kind;folder=out/name;folder.mkdir()
            program=folder/"model.sculta";program.write_text(variant(source,invalid=name))
            oldfile=folder/"predecessor-invalid-region.ifc"
            old=export(prior,program,oldfile)
            require(old.returncode==0 and oldfile.is_file(),f"baseline changed for {name}: {old.stderr.decode()}")
            prior_ifc=ifc.open(oldfile);link=prior_ifc.by_guid(guid(31));surface=getattr(link.ConnectionGeometry,key)
            outer=np.array([p.Coordinates for p in surface.OuterBoundary.Points]);cross_count=crossings(outer)
            require(cross_count==1 if kind=="cross" else abs(signed_area(outer))<1e-10 and cross_count==0,
                    f"did not reproduce requested geometric defect {name}")
            statements=validator(prior_ifc)
            require(not statements,f"baseline IFC schema unexpectedly reported something: {statements}")
            try:observed_area={"reader_triangulated_area_m2":plane_area(surface)}
            except Exception as error:observed_area={"reader_shape_error":str(error)}
            if kind=="cross":close(observed_area.get("reader_triangulated_area_m2",-1),4.125,"unexpected B67 triangulation observation")
            target=folder/"candidate.ifc";attempted=export(exporter,program,target)
            message=attempted.stderr.decode().strip()
            exact="self-intersecting planar outline" if kind=="cross" else "planar outline"
            require(attempted.returncode!=0 and not target.exists() and f"boundary '{guid(31)}'{field}" in message and exact in message,
                    f"candidate failed to diagnose {name} precisely: {message}")
            target.write_text("existing output");retry=export(exporter,program,target)
            require(retry.returncode!=0 and retry.stderr.decode().strip()==message and target.read_text()=="existing output",
                    f"candidate modified existing destination or skipped validation: {name}")
            target.unlink()
            results[name]={"source_sha256":sha(program),"predecessor_invalid_ifc_sha256":sha(oldfile),"predecessor_scope":key,
                           "proper_crossing_count":cross_count,"predecessor_signed_area_m2":float(signed_area(outer)),
                           "predecessor_schema_express_issue_count":len(statements),"predecessor_geometry_observation":observed_area,
                           "diagnostic":message,"fresh_output_absent":True,"existing_output_preserved":True}
    return results


def archive_sources(archive):
    names=["IfcRelSpaceBoundary","IfcRelSpaceBoundary2ndLevel","IfcConnectionSurfaceGeometry","IfcCurveBoundedPlane","IfcPolyline","IfcMaterialLayerSetUsage"]
    with ZipFile(archive) as z:
        return {name:hashlib.sha256(z.read(f"IFC4_3/HTML/lexical/{name}.htm")).hexdigest() for name in names}


def main():
    p=argparse.ArgumentParser(description=__doc__)
    for field in ("exporter","prior","out","fixture","archive"):p.add_argument("--"+field,type=Path,required=True)
    for field in ("sha256","prior-sha256"):p.add_argument("--"+field,required=True)
    a=p.parse_args();a.out.mkdir()
    require(ifc.version==PINNED_READER,"unexpected reader version")
    require(sha(a.exporter)==a.sha256 and sha(a.prior)==a.prior_sha256,"incorrect ELF pin")
    source=a.fixture.read_text();paired={}
    for label,dimensions,form,stdin in [("metre","m","full",False),("millimetre-stdin","mm","full",True),("foot","ft","full",False),
                                       ("concave-with-collinear","m","concave",True),("logical-and-space-side-only","m","partial",True),
                                       ("no-boundaries-authored","m","none",True)]:
        folder=a.out/label;folder.mkdir();earlier=folder/"prior";earlier.mkdir()
        program=folder/"model.sculta";program.write_text(source if label=="metre" else variant(source,dimensions,form))
        current,previous=folder/"envelope.ifc",earlier/"envelope.ifc"
        for exe,path in [(a.exporter,current),(a.prior,previous)]:
            result=export(exe,program,path,stdin)
            require(result.returncode==0 and path.is_file(),f"{label}: {result.stderr.decode()}")
        m,b=ifc.open(current),ifc.open(previous)
        checked=metrics(m,dimensions,form)
        require(checked==metrics(b,dimensions,form),"candidate and prior valid readback differ")
        canon=normalized(m,current,form)
        require(canon==normalized(b,previous,form),"candidate and prior valid wire differ")
        paired[label]={"source_sha256":sha(program),"ifc_sha256":sha(current),"prior_ifc_sha256":sha(previous),
                       "normalized_ifc_sha256":canon,"readback":checked}
        print(label,checked["geometry"][6]["wall_with_opening_volume_m3"],flush=True)
    actual_ifc_changes=mutations(a.out/"metre"/"envelope.ifc",a.out/"mutations")
    rejected=reject_cases(a.exporter,a.prior,source,a.out/"rejected")
    require(sha(a.exporter)==a.sha256 and sha(a.prior)==a.prior_sha256,"ELF changed during proof")
    report={"reader":ifc.version,"candidate_sha256":a.sha256,"prior_sha256":a.prior_sha256,"fixture_sha256":sha(a.fixture),
            "official_archive_sha256":sha(a.archive),"official_sources":archive_sources(a.archive),"qualified":True,
            "paired":paired,"actual_ifc_mutations":actual_ifc_changes,"rejected":rejected,"valid_output_unchanged":True}
    (a.out/"report.json").write_text(json.dumps(report,indent=2,sort_keys=True)+"\n")
    print(len(paired),"paired IFC exports;",len(actual_ifc_changes),"mutated IFC files detected;",len(rejected),"atomic refusals with B67 invalid regions")


if __name__=="__main__":
    main()
