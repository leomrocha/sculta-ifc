#!/usr/bin/env python3
"""Verify general IFC inventory, placement, geometry and groups against authored public oracles."""

import argparse
from collections import Counter, defaultdict
from hashlib import file_digest
import json
from pathlib import Path
import sys

sys.dont_write_bytecode=True
ROOT=Path(__file__).resolve().parent

import ifcopenshell as ifc
import ifcopenshell.geom
import ifcopenshell.util.placement
import ifcopenshell.util.unit
import numpy as np

import ifc_support as formal


SCHEMA="IFC4X3_ADD2"
LT=1e-6
GT=1e-6
DEFAULT_FORBIDDEN=("IfcSite","IfcBuilding","IfcBuildingStorey","IfcSpace","IfcWall","IfcSlab",
                   "IfcRoof","IfcDoor","IfcWindow","IfcElementAssembly")
PROVENANCE_PROPERTY_SETS=("ScultaSourceAppearance","ScultaSourceGeometry","ScultaSourceIdentity")


def load(path):
    return json.loads(path.read_text(encoding="utf-8"))


def eq(observed,expect,label,tol=LT):
    a,b=np.asarray(observed,dtype=float),np.asarray(expect,dtype=float)
    formal.require(a.shape==b.shape and np.allclose(a,b,rtol=0.0,atol=tol),
                   f"{label}: expected {b.tolist()}, found {a.tolist()}")


def shell_geometry(vertices,faces):
    edges=Counter()
    oriented=Counter()
    neighbors=defaultdict(set)
    for tri in faces:
        for u,v in zip(tri,np.roll(tri,-1)):
            u,v=int(u),int(v)
            formal.require(u!=v,"Geometry contains a collapsed edge")
            edges[tuple(sorted((u,v)))]+=1
            oriented[u,v]+=1
            neighbors[u].add(v)
            neighbors[v].add(u)
    formal.require(all(n<=2 for n in edges.values()),"Geometry reads back with a non-manifold edge")
    formal.require(all(edges[u,v]!=2 or oriented[u,v]==oriented[v,u]==1 for u,v in edges),
                   "Geometry reads back with inconsistent winding")
    unique=set(np.unique(faces).tolist())
    formal.require(len(unique)==len(vertices) and formal.connected(unique,neighbors),
                   "Geometry is not one connected shell or contains unused vertices")
    boundary_edges=sum(n==1 for n in edges.values())
    xyz=vertices[faces]
    cross=np.cross(xyz[:,1]-xyz[:,0],xyz[:,2]-xyz[:,0])
    pieces=np.linalg.norm(cross,axis=1)
    formal.require(np.all(pieces>1e-14),"Geometry contains zero-area facets")
    volume=None
    if not boundary_edges:
        q=xyz-vertices.mean(axis=0)
        volume=float(np.einsum("ni,ni->n",q[:,0],np.cross(q[:,1],q[:,2])).sum()/6.0)
        formal.require(volume>0.0,"Closed geometry does not retain outward orientation")
    return {"world_min_m":vertices.min(axis=0).tolist(),"world_max_m":vertices.max(axis=0).tolist(),
            "area_m2":float(pieces.sum()*0.5),"signed_volume_m3":volume,
            "boundary_edges":boundary_edges,"closed":boundary_edges==0,
            "euler_characteristic":len(vertices)-len(edges)+len(faces),
            "vertices":vertices,"triangles":len(faces)}


def import_shape(product,body,world=True):
    s=ifcopenshell.geom.settings()
    s.set("use-world-coords",world)
    s.set("convert-back-units",False)
    s.set("weld-vertices",True)
    shape=ifcopenshell.geom.create_shape(s,product,repr=body,geometry_library="opencascade")
    xyz=np.asarray(shape.geometry.verts,dtype=float).reshape((-1,3))
    triangles=np.asarray(shape.geometry.faces,dtype=int).reshape((-1,3))
    formal.require(len(xyz)>=3 and len(triangles)>=1 and np.isfinite(xyz).all(),"No finite geometry readback")
    formal.require(int(triangles.min())>=0 and int(triangles.max())<len(xyz),"Triangle references a missing vertex")
    return shell_geometry(xyz,triangles)


def compare_vertices(p,q,what):
    a,b=np.asarray(p,dtype=float),np.asarray(q,dtype=float)
    formal.require(a.shape==b.shape,f"{what}: vertex counts {len(a)} vs {len(b)}")
    near=np.linalg.norm(a[:,None,:]-b[None,:,:],axis=2)<=LT
    formal.require(np.all(near.sum(axis=0)==1) and np.all(near.sum(axis=1)==1),f"{what}: physical vertex set differs")


def product_body(product):
    formal.require(product.Representation is not None,f"{product.Name} lacks an occurrence representation")
    return formal.exactly_one([r for r in product.Representation.Representations if r.RepresentationIdentifier=="Body"],
                              f"{product.Name} expected one Body")


def optional_ifc_fields(model,expected):
    zones=list(model.by_type("IfcSpatialZone"))
    inferred=list(model.by_type("IfcRelReferencedInSpatialStructure"))
    edges=list(model.by_type("IfcRelSpaceBoundary"))
    if not expected:
        formal.require(not zones and not inferred and not edges,"Un-authored zones or space boundaries were inferred")
        return zones,{}
    formal.require(len(zones)==expected["empty_zones"] and not inferred,"Un-authored zone membership was inferred")
    formal.require(all(z.Name is None and z.PredefinedType is None and z.ObjectType is None and
                       z.Representation is None and z.ObjectPlacement is None for z in zones),
                   "Optional zone metadata, class or geometry was inferred")
    b=formal.exactly_one(edges,"Expected one authored level-two space boundary")
    formal.require(b.is_a()=="IfcRelSpaceBoundary2ndLevel" and b.Description=="2a" and
                   b.RelatingSpace.GlobalId==expected["room_id"] and
                   b.RelatedBuildingElement.GlobalId==expected["slab_id"] and b in b.RelatingSpace.BoundedBy and
                   b in b.RelatedBuildingElement.ProvidesBoundaries,
                   "Space boundary lost its exact type, room or element roles")
    formal.require(b.ConnectionGeometry is None and b.CorrespondingBoundary is None and b.ParentBoundary is None and
                   not b.Corresponds,"Optional boundary geometry or partner was inferred")
    formal.require(b.PhysicalOrVirtualBoundary=="NOTDEFINED" and b.InternalOrExternalBoundary=="NOTDEFINED",
                   "Mandatory NOTDEFINED classifications turned into unauthored assertions")
    return zones,{"untyped_zones":[z.GlobalId for z in zones],"boundary_id":b.GlobalId,
                  "relating_space_id":b.RelatingSpace.GlobalId,"related_element_id":b.RelatedBuildingElement.GlobalId,
                  "paired":False,"geometry":False,"kind":b.PhysicalOrVirtualBoundary,"exposure":b.InternalOrExternalBoundary}


def graph(model,expected):
    project=formal.exactly_one(list(model.by_type("IfcProject")),"Exactly one minimal IFC project")
    description=tuple(model.header.file_description.description)
    formal.require(not any("viewdefinition" in line.replace(" ", "").lower() for line in description),
                   "Whole-model export must not declare unverified MVD compliance")
    if "project" in expected:
        want_project=expected["project"]
        formal.require(project.GlobalId==want_project["id"] and project.Name==want_project["name"],
                       "Authored project GlobalId/name differs")
    formal.require(project.UnitsInContext is not None,"Project has no explicit units")
    u=formal.exactly_one([u for u in project.UnitsInContext.Units if getattr(u,"UnitType",None)=="LENGTHUNIT"],
                         "Project lacks exactly one effective length unit")
    scale=ifcopenshell.util.unit.calculate_unit_scale(model)
    eq(scale,expected["unit_scale_m_per_length_unit"],"IFC model length-unit scale",1e-12)
    formal.require(u.is_a()=="IfcSIUnit" and u.Name=="METRE","Expected SI IFC length basis")
    scene_scale=expected["unit_scale_m_per_length_unit"]
    prefix={1.0:None,.001:"MILLI",.01:"CENTI",.000001:"MICRO"}[scene_scale]
    formal.require(u.Prefix==prefix,"Wrong explicit IFC metric prefix")
    for cls in DEFAULT_FORBIDDEN:
        extras=[p for p in model.by_type(cls) if p.is_a()==cls]
        authorized=[entry for entry in expected["occurrences"] if entry["ifc_class"]==cls]
        formal.require(len(extras)==len(authorized),f"Fabricated or missing {cls} occurrence")
    formal.require(not model.by_type("IfcRelContainedInSpatialStructure"),"General scope fabricated a spatial containment relation")
    roots=model.by_type("IfcRoot")
    guids=[r.GlobalId for r in roots]
    formal.require(len(guids)==len(set(guids)) and all(formal.GUID.fullmatch(g) for g in guids),
                   "Root GlobalIds are not unique/canonical")
    bodyless_zones,optional=optional_ifc_fields(model,expected.get("optional_ifc_fields"))
    products=[p for p in model.by_type("IfcProduct") if p not in bodyless_zones]
    formal.require(len(products)==len(expected["occurrences"]),
                   f"Occurrence count differs: {len(products)} IFC vs {len(expected['occurrences'])} authored")
    expected_names=Counter(row["name"] for row in expected["occurrences"])
    actual_names=Counter(p.Name for p in products)
    formal.require(actual_names==expected_names,f"Occurrence name multiset differs, got {dict(actual_names)} expected {dict(expected_names)}")
    formal.require(not (set(actual_names) & set(expected.get("absent_names",[]))),"Deleted/local-only parts appeared")
    for p in products:
        if p.is_a()=="IfcBuildingElementProxy":
            formal.require(p.PredefinedType in (None,"NOTDEFINED"),"A neutral occurrence asserts a semantic type without metadata")

    def paths(path):
        names=path.split("/")
        return {"/".join(names[:i]) for i in range(1,len(names)+1)}

    want_groups=set().union(*(paths(row["group"]) for row in expected["occurrences"] if row["group"]))
    group_nodes=list(model.by_type("IfcGroup"))
    group_by_name={node.Name:node for node in group_nodes}
    formal.require(len(group_nodes)==len(group_by_name) and set(group_by_name)==want_groups,
                   f"Authored group paths differ: actual {sorted(group_by_name)}, expected {sorted(want_groups)}")
    memberships={}
    forward={}
    group_parents={}
    for rel in model.by_type("IfcRelAssignsToGroup"):
        owner=rel.RelatingGroup
        formal.require(owner.Name in group_by_name and owner==group_by_name[owner.Name] and rel in owner.IsGroupedBy,
                       "Wrong group role or inverse")
        for target in rel.RelatedObjects:
            formal.require(rel in target.HasAssignments,"Wrong reverse group assignment")
            if target.is_a()=="IfcGroup":
                formal.require(target.Name not in group_parents,"Group appears under multiple parents")
                group_parents[target.Name]=owner.Name
            else:
                formal.require(target in products,"Group assigned a non-occurrence object")
                formal.require(target.id() not in memberships,"Occurrence has leaked into multiple groups")
                memberships[target.id()]=owner.Name
        forward.setdefault(owner.Name,[]).extend(item.Name for item in rel.RelatedObjects)
    expected_parent={path:path.rsplit("/",1)[0] for path in want_groups if "/" in path}
    formal.require(group_parents==expected_parent,f"IFC does not preserve explicit group nesting: {group_parents}")
    expected_members=Counter((k["group"],k["name"]) for k in expected["occurrences"])
    actual_members=Counter((memberships.get(p.id(),""),p.Name) for p in products)
    formal.require(expected_members==actual_members,"Group-to-occurrence name multiset differs")
    if not expected.get("materials") and not expected.get("thermal_psets"):
        formal.require(not model.by_type("IfcMaterial") and not model.by_type("IfcRelAssociatesMaterial"),
                       "Un-authored material semantics fabricated")
    if not expected.get("thermal_psets"):
        formal.require(all(p.Name in PROVENANCE_PROPERTY_SETS for p in model.by_type("IfcPropertySet")),
                       "Un-authored occurrence Pset fabricated")
    if not expected.get("presentation_layers"):
        formal.require(not model.by_type("IfcPresentationLayerAssignment"),"Un-authored presentation layers fabricated")
    return products,memberships,float(scale),{"project_id":project.GlobalId,"ifc_schema":model.schema_identifier,
                         "model_unit_scale_m":scale,"occurrences":len(products),"group_paths":sorted(want_groups),
                         "nested_group_parents":group_parents,"direct_group_members":forward,
                         **({"optional_ifc_fields":optional} if optional else {})}


def measure(product,scale):
    body=product_body(product)
    actual=import_shape(product,body)
    declared_closed=[]
    sources=[]
    mapped_items=[]
    rawpoints=[]
    for item in body.Items:
        r=item.MappingSource.MappedRepresentation if item.is_a()=="IfcMappedItem" else None
        entries=r.Items if r else (item,)
        if r:
            sources.append(item.MappingSource.id())
            mapped_items.append(item.id())
            mapping=ifcopenshell.util.placement.get_mappeditem_transformation(item)
            eq(mapping,np.eye(4),"Native mapping preserves its baked local frame")
        for node in entries:
            if node.is_a("IfcTessellatedFaceSet"):
                declared_closed.append(node.Closed)
                rawpoints.extend(node.Coordinates.CoordList)
    loc=ifcopenshell.util.placement.get_local_placement(product.ObjectPlacement)
    return {"id":product.GlobalId,"class":product.is_a(),"name":product.Name,"type":body.RepresentationType,
            "body":body,"model":product,"mesh":actual,"declared_closed":declared_closed,
            "body_id":body.id(),"mapping_sources":sources,"mapped_items":mapped_items,"face_set_count":len(declared_closed),
            "placement_translation_m":(loc[:3,3]*scale).tolist(),
            "placement_local_linear":loc[:3,:3].tolist(),"raw_point_count":len(rawpoints)}


def compare(candidate,want,group,shape_scope):
    name=want["key"]
    formal.require(candidate["class"]==want["ifc_class"] and candidate["name"]==want["name"] and group==want["group"],
                   f"{name}: wrong occurrence class, name or owning group")
    if "ifc_id" in want:
        formal.require(want["ifc_id"]==candidate["id"],f"{name}: authored occurrence GUID not preserved")
    if "predefined_type" in want:
        formal.require(candidate["model"].PredefinedType==want["predefined_type"],
                       f"{name}: authored predefined type not preserved")
    p=candidate["mesh"]
    for key in ("world_min_m","world_max_m","area_m2"):
        eq(p[key],want[key],f"{name} {key}",LT if key.endswith("_m") else GT)
    if want["signed_volume_m3"] is None:
        formal.require(p["signed_volume_m3"] is None,f"{name}: open surface was made into a solid object")
    else:
        eq(p["signed_volume_m3"],want["signed_volume_m3"],f"{name} signed volume",GT)
    for key in ("boundary_edges","closed","euler_characteristic"):
        formal.require(p[key]==want[key],f"{name}: {key} expected {want[key]}, found {p[key]}")
    if "world_corners_m" in want:
        compare_vertices(p["vertices"],want["world_corners_m"],f"{name} world vertices")
    if shape_scope=="polygonal":
        formal.require(candidate["declared_closed"] and
                       all(c is want["closed"] for c in candidate["declared_closed"]),f"{name}: IFC Closed vs measured topology")
        formal.require(all(item.is_a()=="IfcPolygonalFaceSet" or
                           (item.is_a()=="IfcMappedItem" and all(leaf.is_a()=="IfcPolygonalFaceSet"
                                                                for leaf in item.MappingSource.MappedRepresentation.Items))
                           for item in candidate["body"].Items),f"{name}: neutral Body is not polygonal face-set geometry")
    if "placement_translation_m" in want:
        eq(candidate["placement_translation_m"],want["placement_translation_m"],f"{name} actual IFC placement translation")
        local=import_shape(candidate["model"],candidate["body"],False)
        compare_vertices(local["vertices"],want["instance_local_corners_m"],f"{name} transformed local instance vertices")


def match(model,products,memberships,scale,expected):
    # Never key actual occurrences by visible name alone. Match authored geometry with multiplicity.
    by_name=defaultdict(list)
    for p in products:
        by_name[p.Name].append((p,measure(p,scale)))
    matched={}
    for w in expected["occurrences"]:
        name=w["name"]
        scope=w.get("body_scope","polygonal")
        winner=None
        rejected=[]
        for idx,(p,c) in enumerate(by_name[name]):
            try:
                compare(c,w,memberships.get(p.id(),""),scope)
                winner=idx
                break
            except formal.CheckError as exc:
                rejected.append(str(exc))
        formal.require(winner is not None,f"{w['key']} could not match any remaining {name} occurrence: {rejected}")
        _,c=by_name[name].pop(winner)
        n={k:v for k,v in c.items() if k not in ("model","body","mesh")}
        n["group"]=w["group"]
        n["geometry"]={k:v for k,v in c["mesh"].items() if k!="vertices"}
        matched[w["key"]]=n
    formal.require(all(not values for values in by_name.values()),"Unmatched extra IFC occurrence")
    formal.require(len({c["id"] for c in matched.values()})==len(expected["occurrences"]),"IFC occurrence GlobalId collision")
    return matched


def source_identity(model, expected, matches):
    want={matches[row["key"]]["id"]:row["original_occurrence_name"] for row in expected["occurrences"]
          if "original_occurrence_name" in row}
    actual={}
    all_sets={p.id() for p in model.by_type("IfcPropertySet") if p.Name=="ScultaSourceIdentity"}
    covered=set()
    for r in model.by_type("IfcRelDefinesByProperties"):
        pset=r.RelatingPropertyDefinition
        if not hasattr(pset,"id") or pset.id() not in all_sets:
            continue
        product=formal.exactly_one(list(r.RelatedObjects),"Source identity assigned to multiple occurrences")
        formal.require(product.is_a("IfcProduct") and product.GlobalId not in actual and pset.id() not in covered,
                       "Source identity does not belong to one unique product")
        field=formal.exactly_one(list(pset.HasProperties),"Source identity must contain exactly one authored name")
        formal.require(field.is_a()=="IfcPropertySingleValue" and field.Name=="SourceOccurrenceName" and
                       field.NominalValue.is_a()=="IfcText", "Invalid typed source occurrence name")
        covered.add(pset.id())
        actual[product.GlobalId]=field.NominalValue.wrappedValue
    formal.require(all_sets==covered and actual==want,"Original source occurrence name differs")
    return actual


def check(path,expected,require_appearance=False):
    result=formal.run(path)
    if not result["pass"]:
        return result
    try:
        model=ifc.open(path)
        formal.require(model.schema_identifier==SCHEMA and tuple(model.header.file_schema.schema_identifiers)==(SCHEMA,),
                       "Wrong final IFC4X3_ADD2 header")
        products,memberships,scale,survey=graph(model,expected)
        result["phases"]["source_graph"]={"pass":True,**survey}
    except Exception as exc:
        formal.phase_error(result["phases"],"source_graph",exc)
        result["pass"]=False
        return result
    try:
        result["phases"]["world_geometry"]={"pass":True,"occurrences":match(model,products,memberships,scale,expected)}
    except Exception as exc:
        formal.phase_error(result["phases"],"world_geometry",exc)
        result["pass"]=False
        return result
    try:
        original_names=source_identity(model,expected,result["phases"]["world_geometry"]["occurrences"])
        if original_names:
            result["phases"]["source_identity"]={"pass":True,"occurrence_names":original_names}
    except Exception as exc:
        formal.phase_error(result["phases"],"source_identity",exc)
        result["pass"]=False
        return result
    try:
        if expected.get("shared_backing"):
            matches=result["phases"]["world_geometry"]["occurrences"]
            verified=[]
            for group in expected["shared_backing"]:
                nodes=[matches[key] for key in group]
                maps=[tuple(node["mapping_sources"]) for node in nodes]
                formal.require(all(len(m)==1 and m==maps[0] for m in maps),
                               "Translated instances do not use one shared native IfcRepresentationMap")
                formal.require(len({node["body_id"] for node in nodes})==len(nodes) and
                               all(len(node["mapped_items"])==1 for node in nodes) and
                               len({node["mapped_items"][0] for node in nodes})==len(nodes),
                               "Native shared prototype collapsed independent Body or mapped-item containers")
                verified.append({"mapping_step_label":maps[0][0],"occurrence_ids":[n["id"] for n in nodes],
                                 "mapped_item_step_labels":[n["mapped_items"][0] for n in nodes],
                                 "independent_body_step_labels":[n["body_id"] for n in nodes]})
            result["phases"]["native_shared_geometry"]={"pass":True,"prototype_sets":verified}
    except Exception as exc:
        formal.phase_error(result["phases"],"native_shared_geometry",exc)
        result["pass"]=False
        return result
    try:
        if expected.get("annotations"):
            import check_annotations as a
            for row in expected["occurrences"]:
                if "annotated_placement" in row:
                    a.placement(model.by_guid(row["ifc_id"]),row["annotated_placement"],scale)
            if expected.get("presentation_layers"):
                result["phases"]["presentation_annotations"]={"pass":True,
                    **a.presentation(model,expected["occurrences"],expected["presentation_layers"])}
            if expected.get("materials"):
                result["phases"]["material_annotations"]={"pass":True,**a.materials(model,expected,scale)}
    except Exception as exc:
        formal.phase_error(result["phases"],"annotation_graph",exc)
        result["pass"]=False
        return result
    try:
        authored={row["key"]:row["appearance"] for row in expected["occurrences"] if "appearance" in row}
        if authored and (require_appearance or expected.get("require_appearance")):
            import check_annotations as a
            matches=result["phases"]["world_geometry"]["occurrences"]
            values={key:a.visual(model.by_guid(matches[key]["id"]),style) for key,style in authored.items()}
            result["phases"]["source_appearance"]={"pass":True,"occurrences":values}
    except Exception as exc:
        formal.phase_error(result["phases"],"source_appearance",exc)
        result["pass"]=False
        return result
    try:
        described={row["key"]:row for row in expected["occurrences"] if "analytic" in row}
        if described:
            import analytic_readback as analytic
            matches=result["phases"]["world_geometry"]["occurrences"]
            values={key:analytic.cylinder(model.by_guid(matches[key]["id"]),style) for key,style in described.items()}
            formal.require(not model.by_type("IfcCylindricalSurface"),
                           "Native IFC declares an analytic cylinder rather than the intended tessellated body")
            result["phases"]["analytic_source_descriptors"]={"pass":True,"occurrences":values}
    except Exception as exc:
        formal.phase_error(result["phases"],"analytic_source_descriptors",exc)
        result["pass"]=False
    return result


def main(argv=None):
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument("ifc",type=Path)
    ap.add_argument("--expected",type=Path,required=True)
    ap.add_argument("--require-appearance",action="store_true")
    args=ap.parse_args(argv)
    rep=check(args.ifc,load(args.expected),args.require_appearance)
    print(json.dumps(rep,indent=2,ensure_ascii=False,allow_nan=False))
    return 0 if rep["pass"] else 1


if __name__=="__main__":
    sys.exit(main())
