#!/usr/bin/env python3
"""Generate fixed and seeded whole-model annotation cases without any material catalog."""

import argparse
import copy
import json
from pathlib import Path
import random
import uuid

import ifcopenshell.guid
import numpy as np

from generate_cases import Fixture,ROOT,native_shared


SEEDS=(77,1181,7207,9401,11873,20651)


def gid(seed,key):
    return ifcopenshell.guid.compress(uuid.uuid5(uuid.NAMESPACE_URL,f"https://example.invalid/sculta/whole/{seed}/{key}").hex)


def embed(fixture,data):
    fixture.lines.extend(["# sculta-ifc:begin v1",
                          *("# "+line for line in json.dumps(data,indent=2,ensure_ascii=False).splitlines()),
                          "# sculta-ifc:end"])


def attach(fix,data,key,selector,seed,**fields):
    row=next(row for row in fix.expected["occurrences"] if row["key"]==key)
    ifcid=gid(seed,key)
    data.setdefault("objects",[]).append({"select":selector,"id":ifcid,**fields})
    row["ifc_id"]=ifcid
    for k in ("name","ifc_class","predefined_type"):
        if k in fields:
            if k == "name" and fields[k] != row["name"]:
                row["original_occurrence_name"]=row["name"]
            row[k]=fields[k]
    return row


def bindings(seed):
    fix=Fixture()
    fix.expected["annotations"]=True
    fix.expected["require_appearance"]=True
    mat=("Binding visual blue",(.22,.38,.76,.87))
    fix.add_box("gear_0",[1.3,1,.4],move=(0,-5,0),group="rig/static",style=mat)
    fix.instances("gear",[.82,.47,.59],[(3,2,.2),(7,-2,-.4)],[(23,10,31),(-12,33,48)],
                  [(1,1,1),(1.2,.8,1.15)],group="rig/driven",style=mat)
    fix.instances("gear_0",[.59,.48,.35],[(9,3,7)],[(12,33,48)],[(.9,1.12,1)],group="rig/alternate",style=mat)
    data={"project":{"id":gid(seed,"project"),"name":"Authored IFC binding project"}}
    fix.expected["project"]=data["project"]
    a=attach(fix,data,"part:gear_0",{"kind":"part","name":"gear_0","group":"rig/static"},seed)["ifc_id"]
    b=attach(fix,data,"instance:gear:0",{"kind":"instance","name":"gear_0","group":"rig/driven"},seed)["ifc_id"]
    c=attach(fix,data,"instance:gear_0:0",{"kind":"instance","name":"gear_0","group":"rig/alternate"},seed)["ifc_id"]
    data["presentation_layers"]=[
        {"name":"Assembly Review","identifier":"review.seed","description":"An author's two selected solids","product_ids":[a,b]},
        {"name":"Interference Witness","product_ids":[c,b]},
    ]
    fix.expected["presentation_layers"]=data["presentation_layers"]
    embed(fix,data)
    return fix


def shared_layer_bindings(seed):
    fix=native_shared()
    fix.expected["annotations"]=True
    fix.expected["require_appearance"]=True
    data={"project":{"id":gid(seed,"project"),"name":"Native shared shape and independent selections"}}
    fix.expected["project"]=data["project"]
    a=attach(fix,data,"instance:clip:0",{"kind":"instance","name":"clip_0"},seed)["ifc_id"]
    b=attach(fix,data,"instance:clip:1",{"kind":"instance","name":"clip_1"},seed)["ifc_id"]
    data["presentation_layers"]=[
        {"name":"Inspect only copy zero","product_ids":[a]},
        {"name":"Inspect only copy one","product_ids":[b]},
    ]
    fix.expected["presentation_layers"]=data["presentation_layers"]
    embed(fix,data)
    return fix


def layer_seed(seed,index):
    rand=random.Random(seed)
    unit="mm" if index%2 else "m"
    c=1000.0 if unit=="mm" else 1.0
    fix=Fixture(unit,seed)
    fix.expected["annotations"]=True
    fix.expected["require_appearance"]=True
    def metres(*values):
        return tuple(round(x*c,7) for x in values)
    def phys(x):
        return round(x*c,8)
    color=("Shared render paint",(.51,.21,.69,.79))
    for i in [3,0,2,1]:
        sizes=[round(rand.uniform(.11,.45),4) for _ in range(3)]
        center=[5+2*i,rand.uniform(-4,4),rand.uniform(.1,2)]
        fix.add_box(f"color_part_{i}",list(metres(*sizes)),move=metres(*center),
                    euler=(rand.randint(-30,30),rand.randint(-1,32),rand.randint(-30,34)),
                    group=("","rig/a","rig/b","rig/c")[i],style=color)
    fix.instances("marker",metres(.4,.25,.19),[metres(15,1,2),metres(12,2,-1)],[(0,27,17),(5,30,87)],
                  [(1,1.1,.9),(.81,.74,1.25)],group="rig/b",style=color)
    thickness=[round(rand.uniform(.015,.083),4) for _ in range(4)]
    total=sum(thickness)
    run=round(rand.uniform(1.7,4.2),4)
    high=round(rand.uniform(1.3,2.4),4)
    yaw=(0,30,90,-45,60,180)[index%6]
    shift=(1.1,-3.3,2.4)
    fix.add_box("typed_wall",metres(run,total,high),move=metres(*shift),euler=(0,0,yaw),group="rig/b")
    fix.add_box("typed_roof",metres(2.1,1.25,.25),move=metres(1.2,6.7,4.2),group="rig/c")

    data={"project":{"id":gid(seed,"project"),"name":f"Layered qualification {seed}"}}
    fix.expected["project"]=data["project"]
    wall=attach(fix,data,"part:typed_wall",{"kind":"part","name":"typed_wall"},seed,
                ifc_class="IfcWall",name="Authored layered wall",predefined_type="STANDARD",
                placement={"origin":list(metres(*shift)),"rotation_deg":yaw})
    wall["body_scope"]="layered"
    wall["annotated_placement"]={"translation_m":list(shift),"rotation_deg":yaw}
    roof=attach(fix,data,"part:typed_roof",{"kind":"part","name":"typed_roof"},seed,ifc_class="IfcRoof",name="Authored roof")

    identities={}
    keys=[f"part:color_part_{i}" for i in range(4)]+["instance:marker:0","instance:marker:1"]
    for label in keys:
        e=next(row for row in fix.expected["occurrences"] if row["key"]==label)
        parts=label.split(":")
        selector={"kind":parts[0],"name":e["name"]}
        identities[label]=attach(fix,data,label,selector,seed)["ifc_id"]
    # One shared prototype occurrence is never selected; the other is in both display layers.
    # The other selected source-shared style parts are chosen by a deterministic RNG.
    choices=keys[:4]
    rand.shuffle(choices)
    a,b,k=[identities[x] for x in choices[:3]]
    shared=identities["instance:marker:0"]
    data["presentation_layers"]=[
        {"name":f"Inspection {seed}","product_ids":[a,b,shared],"identifier":f"ins-{seed}"},
        {"name":f"Delivery {seed}","product_ids":[shared,k],"description":"User's explicit selection"},
    ]
    data["materials"]=[
        {"key":"outer","name":"Authored outer stock","mass_density_kg_m3":800.0},
        {"key":"film","name":"Authored membrane"},
        {"key":"inner","name":"Authored inner stock"},
    ]
    f=f"Wall layer set {seed}"
    layer_rows=[
        {"material_key":"outer","thickness":phys(thickness[0]),"kind":"SOLID","name":"Outside solid"},
        {"thickness":phys(thickness[1]),"kind":"AIR_GAP","name":"Explicit air cavity"},
        {"material_key":"film","thickness":0,"kind":"SOLID","name":"Zero-thickness membrane"},
        {"material_key":None,"thickness":phys(thickness[2]),"kind":"VENTILATED","name":"Outside-vented channel"},
        {"material_key":"inner","thickness":phys(thickness[3]),"kind":"SOLID","name":"Inside solid"},
    ]
    sign=1 if index%2==0 else -1
    offset=-total*sign/2.0
    wall_assoc=gid(seed,"wall-association")
    roof_assoc=gid(seed,"roof-association")
    single_assoc=gid(seed,"single-association")
    data["layer_assignments"]=[
        {"element_id":wall["ifc_id"],"association_id":wall_assoc,"name":f,
         "axis":"AXIS2","sense":"POSITIVE" if sign>0 else "NEGATIVE","offset":phys(offset),
         "wall_axis":[phys(-run/2.0),phys(run/2.0)],"layers":layer_rows},
        {"element_id":roof["ifc_id"],"association_id":roof_assoc,"name":"Unpositioned ordered stack",
         "layers":[layer_rows[4],layer_rows[2]]},
    ]
    # A single authored physical association on one visually identical source occurrence only.
    data["material_assignments"]=[{"element_id":identities[choices[0]],"material_key":"outer",
                                  "association_id":single_assoc}]
    mat_names={row["key"]:row["name"] for row in data["materials"]}
    def constraints(rows):
        return [{"name":r["name"],"material":mat_names.get(r.get("material_key")),
                 "thickness_m":r["thickness"]/c,
                 "is_ventilated":{"SOLID":False,"AIR_GAP":"UNKNOWN","VENTILATED":True}[r["kind"]]} for r in rows]
    fix.expected["presentation_layers"]=data["presentation_layers"]
    fix.expected["materials"]=[
        {"name":"Authored outer stock","properties":{"Pset_MaterialCommon":{"MassDensity":800.0}}},
        {"name":"Authored membrane","properties":{}},
        {"name":"Authored inner stock","properties":{}},
    ]
    fix.expected["material_associations"]=[
        {"id":wall_assoc,"element_id":wall["ifc_id"],"name":f,"layers":constraints(layer_rows),
         "usage":{"axis":"AXIS2","sense":"POSITIVE" if sign>0 else "NEGATIVE",
                  "offset_m":offset,"axis_extent_m":[-run/2.0,run/2.0],
                  "body_limits_m":[-total/2.0,total/2.0],"ordered_endpoints_m":[offset,-offset]}},
        {"id":roof_assoc,"element_id":roof["ifc_id"],"name":"Unpositioned ordered stack",
         "layers":constraints([layer_rows[4],layer_rows[2]])},
        {"id":single_assoc,"element_id":identities[choices[0]],"type":"IfcMaterial","material":"Authored outer stock"},
    ]
    embed(fix,data)
    return fix


def mutate_annotation(fix,change):
    copy_=copy.deepcopy(fix)
    start=copy_.lines.index("# sculta-ifc:begin v1")
    obj=json.loads("\n".join(line[2:] for line in copy_.lines[start+1:-1]))
    change(obj)
    copy_.lines=copy_.lines[:start]
    embed(copy_,obj)
    return "\n".join(copy_.lines)+"\n"


def main(argv=None):
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--out",type=Path,default=ROOT/"annotations")
    ap.add_argument("--native-sharing",action="store_true")
    args=ap.parse_args(argv)
    chosen=bindings(11)
    chosen.emit(args.out/"fixed-selector-collision")
    if args.native_sharing:
        shared_layer_bindings(192).emit(args.out/"native-shared-layer-isolation")
    for index,seed in enumerate(SEEDS):
        layer_seed(seed,index).emit(args.out/f"metadata-{seed}")
    sample=layer_seed(SEEDS[0],0)
    unspecified=copy.deepcopy(sample)
    source_with_unknown_material=mutate_annotation(unspecified,lambda data: data["layer_assignments"][0]["layers"][2].update({"material_key":None}))
    unspecified.lines=source_with_unknown_material.rstrip("\n").split("\n")
    unspecified.expected["material_associations"][0]["layers"][2]["material"]=None
    unspecified.emit(args.out/"unspecified-solid-membrane")
    invalid={
        "ambiguous-instance-selector":(chosen,lambda data: data["objects"][1]["select"].pop("group")),
        "dangling-presentation-member":(chosen,lambda data: data["presentation_layers"][0]["product_ids"].append(gid(11,"not-authored"))),
        "duplicate-layer-member":(chosen,lambda data: data["presentation_layers"][0]["product_ids"].append(data["presentation_layers"][0]["product_ids"][0])),
        "material-in-air-cavity":(sample,lambda data: data["layer_assignments"][0]["layers"][1].update({"material_key":"outer"})),
        "negative-layer-thickness":(sample,lambda data: data["layer_assignments"][0]["layers"][2].update({"thickness":-0.01})),
        "incomplete-positioned-stack":(sample,lambda data: data["layer_assignments"][0].pop("sense")),
        "two-physical-assignments":(sample,lambda data: data["material_assignments"][0].update({"element_id":data["layer_assignments"][0]["element_id"]})),
    }
    for key,(scene,mutate) in invalid.items():
        folder=args.out/"invalid"/key
        folder.mkdir(parents=True,exist_ok=True)
        (folder/"model.sculta").write_text(mutate_annotation(scene,mutate),encoding="utf-8")
    asset_fixture=args.out/"invalid"/"asset-outside-model-root"
    asset_fixture.mkdir(parents=True,exist_ok=True)
    (asset_fixture/"model.sculta").write_text('b = load("../synthetic-outside.obj",yup=false)\n',encoding="utf-8")
    (asset_fixture.parent/"synthetic-outside.obj").write_text(
        "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n",encoding="ascii")
    bad_marker=args.out/"invalid"/"truncated-model-data"
    bad_marker.mkdir(parents=True,exist_ok=True)
    (bad_marker/"model.sculta").write_text('q = box(1,2,3)\n# sculta-ifc:begin v1\n# {"objects": []}\n',encoding="utf-8")
    print(f"{2+len(SEEDS)+int(args.native_sharing)} annotated positive fixtures and {len(invalid)+2} rejected-input fixtures")


if __name__=="__main__":
    main()
