#!/usr/bin/env python3
"""Verify original analytic cylinder descriptors alongside actual IFC tessellated geometry."""

import numpy as np

import check_whole as whole


formal=whole.formal


def scalar(props,key,type_):
    p=props[key]
    formal.require(p.is_a()=="IfcPropertySingleValue" and p.NominalValue.is_a()==type_,
                   f"{key} lost typed scalar {type_}")
    return p.NominalValue.wrappedValue


def values(props,key,type_):
    p=props[key]
    formal.require(p.is_a()=="IfcPropertyListValue" and all(c.is_a()==type_ for c in p.ListValues),
                   f"{key} lost typed list of {type_}")
    return [c.wrappedValue for c in p.ListValues]


def rotation(q):
    x,y,z,w=q
    return np.array([[1-2*(y*y+z*z),2*(x*y-z*w),2*(x*z+y*w)],
                     [2*(x*y+z*w),1-2*(x*x+z*z),2*(y*z-x*w)],
                     [2*(x*z-y*w),2*(y*z+x*w),1-2*(x*x+y*y)]])


def cylinder(entity,row):
    want=row["analytic"]
    definition=formal.exactly_one([r.RelatingPropertyDefinition for r in entity.IsDefinedBy
                                   if r.is_a("IfcRelDefinesByProperties") and
                                   r.RelatingPropertyDefinition.is_a("IfcPropertySet") and
                                   r.RelatingPropertyDefinition.Name=="ScultaSourceGeometry"],
                                  "Expected exactly one original source geometry record")
    props={p.Name:p for p in definition.HasProperties}
    symbol=scalar(props,"SourceLengthUnitSymbol","IfcText")
    formal.require(symbol==want["source_unit"],"Original source length symbol lost")
    unit=scalar(props,"SourceMetresPerUnit","IfcReal")
    whole.eq(unit,want["metres_per_source_unit"],"Original authored unit factor",1e-12)
    tr=values(props,"SourceTranslationXYZ","IfcReal")
    sz=values(props,"SourceScaleXYZ","IfcReal")
    q=values(props,"SourceRotationQuaternionXYZW","IfcReal")
    whole.eq(np.linalg.norm(q),1.0,"Source quaternion normalization")
    m=rotation(q)
    whole.eq(tr,want["source_translation"],"Original source TRS translation")
    whole.eq(sz,want["source_scale"],"Original source TRS scale")
    whole.eq(m,want["source_rotation_matrix"],"Original source TRS rotation")
    pts=np.asarray(values(props,"SourceVertexCoordinatesXYZ","IfcReal"),dtype=float).reshape((-1,3))
    whole.compare_vertices(pts,want["source_points"],"Original cylinder prototype vertices in feet")
    world=((pts*np.array(sz))@m.T+tr)*unit
    whole.compare_vertices(world,row["world_corners_m"],"Reconstructed original descriptor-space vertices in world metres")

    surfaces={}
    for desc in definition.HasProperties:
        if desc.is_a("IfcComplexProperty") and desc.UsageName=="ScultaAnalyticSurface":
            fields={v.Name:v for v in desc.HasProperties}
            number=scalar(fields,"SourceSlot","IfcInteger")
            type_=scalar(fields,"Kind","IfcText")
            formal.require(number not in surfaces,"Duplicate descriptor surface slot")
            surfaces[number]=(type_,fields)
    cylinders=[f for t,f in surfaces.values() if t=="Cylinder"]
    fields=formal.exactly_one(cylinders,"One exact original Cylinder")
    whole.eq(scalar(fields,"Radius","IfcReal"),want["radius_source"],"Original analytic cylinder radius")
    whole.eq(values(fields,"Axis","IfcReal"),want["axis"],"Original cylinder source axis")
    whole.eq(values(fields,"Origin","IfcReal"),want["origin"],"Original cylinder source origin")

    counts=values(props,"SourcePolygonCornerCounts","IfcInteger")
    indices=values(props,"SourcePolygonVertexIndices","IfcInteger")
    slots=values(props,"SourcePolygonSurfaceSlots","IfcInteger")
    sense=values(props,"SourcePolygonSurfaceSense","IfcLogical")
    n=want["segments"]
    formal.require(len(counts)==len(slots)==len(sense)==n+2 and counts.count(4)==n and counts.count(n)==2
                   and sum(counts)==len(indices) and all(1<=i<=len(world) for i in indices),
                   "Original faceted cylinder topology/descriptor slot count differs")
    formal.require(all(flag is True for flag in sense),"Source cylinder polygon surface sense differs")
    groups=[]
    cursor=0
    for f,slot in zip(counts,slots):
        formal.require(slot in surfaces,"Original polygon references unknown analytic descriptor")
        kind=surfaces[slot][0]
        formal.require((f==4 and kind=="Cylinder") or (f==n and kind=="Plane"),
                       "Original cylinder side/cap analytic descriptor association differs")
        groups.append(world[np.asarray(indices[cursor:cursor+f])-1])
        cursor+=f

    body=whole.product_body(entity)
    direct=formal.exactly_one(list(body.Items),"Expected one native Cylinder body item")
    mapping=np.eye(4)
    if direct.is_a()=="IfcMappedItem":
        formal.require(body.RepresentationType=="MappedRepresentation", "Incorrect mapped native Body type")
        backing=direct.MappingSource.MappedRepresentation
        native=formal.exactly_one(list(backing.Items),"Expected one mapped native Cylinder item")
        native_type=backing.RepresentationType
        mapping=whole.ifcopenshell.util.placement.get_mappeditem_transformation(direct)
    else:
        native=direct
        native_type=body.RepresentationType
    formal.require(native_type=="Tessellation","Native retained geometry is not Tessellation")
    formal.require(native.is_a()=="IfcPolygonalFaceSet" and native.Closed is True,
                   "Native cylindrical geometry not a closed polygonal face set")
    remap=values(props,"IfcFaceSourceIndices","IfcInteger")
    formal.require(len(native.Faces)==len(remap) and set(remap)==set(range(1,n+3)),
                   "Native IFC face→source polygon map omitted source faces")
    trans=whole.ifcopenshell.util.placement.get_local_placement(entity.ObjectPlacement) @ mapping
    native_local=np.asarray(native.Coordinates.CoordList,dtype=float)
    native_world=native_local@trans[:3,:3].T+trans[:3,3]  # The fixture's IFC length unit is metres.
    pn=native.PnIndex
    for face,one_based_source in zip(native.Faces,remap):
        indexes=[pn[i-1]-1 if pn else i-1 for i in face.CoordIndex]
        vertices=native_world[indexes]
        reference=groups[one_based_source-1]
        close=np.linalg.norm(vertices[:,None,:]-reference[None,:,:],axis=2)<=whole.LT
        formal.require(np.all(close.sum(axis=1)==1),"Native polygon's vertices do not belong to its named source polygon")
    return {"body_representation":body.RepresentationType,"native_representation":native_type,"native_faces":len(native.Faces),
            "source_faces":len(counts),"source_vertices":len(pts),"original_analytic_kind":"Cylinder",
            "original_radius_source":want["radius_source"],"original_unit":symbol,
            "validated_source_to_native_polygon_links":len(remap)}
