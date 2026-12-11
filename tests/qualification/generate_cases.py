#!/usr/bin/env python3
"""Generate fixed and seeded whole-model cases using independent analytic geometry."""

import argparse
import itertools
import json
import math
from pathlib import Path
import random

import numpy as np


ROOT=Path(__file__).resolve().parent
UNIT_M={"m":1.0,"mm":0.001,"cm":0.01,"um":1e-6,"ft":0.3048,"in":0.0254}
PROJECT_UNIT_M={"m":1.0,"mm":0.001,"cm":0.01,"um":1e-6,"ft":1.0,"in":1.0}
DEFAULT_SEEDS=(81,527,904,1021,3371,4909,6203,7607,9949)


def json_output(path,data):
    path.write_text(json.dumps(data,indent=2,ensure_ascii=False,allow_nan=False)+"\n",encoding="utf-8")


def literal(x):
    if isinstance(x,str):
        return json.dumps(x,ensure_ascii=False)
    if isinstance(x,tuple):
        return "("+", ".join(literal(y) for y in x)+")"
    if isinstance(x,list):
        return "["+", ".join(literal(y) for y in x)+"]"
    return f"{x:.12g}" if isinstance(x,float) else str(x)


def rotation(euler_deg):
    ax,ay,az=[math.radians(x) for x in euler_deg]
    cx,sx=math.cos(ax),math.sin(ax)
    cy,sy=math.cos(ay),math.sin(ay)
    cz,sz=math.cos(az),math.sin(az)
    rx=np.array([[1,0,0],[0,cx,-sx],[0,sx,cx]])
    ry=np.array([[cy,0,sy],[0,1,0],[-sy,0,cy]])
    rz=np.array([[cz,-sz,0],[sz,cz,0],[0,0,1]])
    return rz@ry@rx


def cuboid_vertices(dims,z0):
    a,b,c=dims
    return np.array(list(itertools.product((-a/2,a/2),(-b/2,b/2),(z0,z0+c))),dtype=float)


def metrics(points,area,volume,boundary_edges=0,euler=2,verify_vertices=True):
    answer={"world_min_m":points.min(axis=0).tolist(),"world_max_m":points.max(axis=0).tolist(),
            "area_m2":area,"signed_volume_m3":volume,"boundary_edges":boundary_edges,
            "closed":boundary_edges==0,"euler_characteristic":euler}
    if verify_vertices:
        answer["world_corners_m"]=points.tolist()
    return answer


def clean_group(path):
    return "/".join(segment.strip() for segment in path.split("/") if segment.strip())


class Fixture:
    def __init__(self,unit="m",author_seed=None):
        self.unit=unit
        self.factor=UNIT_M[unit]
        self.lines=[f"units({literal(unit)})"]
        self.expected={"source_unit":unit,"unit_scale_m_per_length_unit":PROJECT_UNIT_M[unit],
                       "occurrences":[],"source_seed":author_seed}
        self.assets={}

    def add_box(self,name,dims,*,move=(0,0,0),euler=(0,0,0),scale=(1,1,1),local_shift=(0,0,0),
                z0=0,group="",style=None,ifc_class="IfcBuildingElementProxy",ifc_id=None):
        p=cuboid_vertices(dims,z0)+local_shift
        actual_d=np.abs(np.array(scale))*dims*self.factor
        xyz=((p*scale) @ rotation(euler).T + move)*self.factor
        w,d,h=actual_d.tolist()
        line=f"{name} = box({', '.join(literal(v) for v in dims)}, z0={literal(z0)})"
        for op,values,identity in (("move",local_shift,(0,0,0)),("scale",scale,(1,1,1)),
                                   ("rot",euler,(0,0,0)),("move",move,(0,0,0))):
            if tuple(values)!=identity:
                line+=f" | {op}{literal(tuple(values))}"
        if style:
            line+=f" | mat({literal(style[0])},color={literal(tuple(style[1]))})"
        if group:
            line+=f" | group({literal(group)})"
        self.lines.append(line)
        if not name.startswith("_"):
            self.expected["occurrences"].append(
                {"key":f"part:{name}","name":name,"group":clean_group(group),"ifc_class":ifc_class,
                 **({"ifc_id":ifc_id} if ifc_id else {}),
                 **({"appearance":{"name":style[0],"rgba":list(style[1])}} if style else {}),
                 **metrics(xyz,2*(w*d+w*h+d*h),w*d*h)})

    def instances(self,name,dims,places,eulers,scales,*,group="",style=None,z0=0,proto=None):
        proto=proto or "_proto_"+name
        self.add_box(proto,dims,style=style,z0=z0)
        self.lines.append(f"inst({proto}, at={literal(places)}, rot={literal(eulers)}, "
                          f"scale={literal(scales)}, name={literal(name)}, group={literal(group)})")
        for index,(pos,rot,size) in enumerate(zip(places,eulers,scales)):
            node=name if len(places)==1 else f"{name}_{index}"
            p=((cuboid_vertices(dims,z0)*size)@rotation(rot).T)*self.factor
            xyz=p+np.asarray(pos)*self.factor
            w,d,h=(np.abs(np.array(size))*dims*self.factor).tolist()
            self.expected["occurrences"].append(
                {"key":f"instance:{name}:{index}","name":node,"group":clean_group(group),
                 "ifc_class":"IfcBuildingElementProxy","placement_translation_m":(np.array(pos)*self.factor).tolist(),
                 "instance_local_corners_m":p.tolist(),"source_prototype":proto,
                 **({"appearance":{"name":style[0],"rgba":list(style[1])}} if style else {}),
                 **metrics(xyz,2*(w*d+w*h+d*h),w*d*h)})

    def emit(self,folder):
        folder.mkdir(parents=True,exist_ok=True)
        (folder/"model.sculta").write_text("\n".join(self.lines)+"\n",encoding="utf-8")
        json_output(folder/"oracle.json",self.expected)
        for path,body in self.assets.items():
            path=folder/path
            path.parent.mkdir(parents=True,exist_ok=True)
            path.write_text(body,encoding="utf-8")


def fixed():
    cases={}
    v=Fixture()
    v.lines=["# An intentionally empty source: no persisted geometry."]
    cases["empty"]=v
    v=Fixture()
    v.add_box("_no_scene_part",[2,3,1])
    cases["local-helper-only"]=v
    v=Fixture()
    v.add_box("slab",[4,3,0.2],move=(2,-1,0.7))
    cases["slab-name-does-not-imply-type"]=v
    v=Fixture()
    v.add_box("plate",[1.4,0.8,0.08],move=(0.3,-1.7,-0.5),euler=(20,15,0))
    cases["plate-name-does-not-imply-type"]=v
    v=Fixture()
    v.add_box("baseplate",[1.6,0.6,0.1],group="module",move=(0,0,-0.1))
    v.add_box("cap_a",[0.5,0.27,0.15],group="module / left / cap",move=(1.1,0.8,2))
    v.add_box("cap_b",[0.8,0.32,0.13],group="module/right/cap",move=(-1.1,-0.8,2))
    v.add_box("pin",[0.2,0.23,1.3],group="module/right",move=(-1.2,-0.4,0.1),euler=(7,15,-26))
    v.add_box("anchor",[0.1,0.2,0.6],move=(4,4,0))
    cases["nested-untyped-groups"]=v
    v=Fixture()
    color=("blue finish",(.2,.45,.72,.83))
    v.add_box("gear_0",[1.2,0.8,0.5],move=(-4,2,0.2),group="rig/static",style=color)
    v.instances("gear",[.82,.47,.59],[(3,2,0.2),(7,-2,-.4)],[(23,10,31),(-12,33,48)],
                [(1,1,1),(1.2,.8,1.15)],group="rig/driven",style=color)
    v.add_box("unselected_identical_style",[.82,.47,.59],move=(10,1,1),style=color)
    v.expected["style_semantics"]={"no_authored_layers_or_materials":True,"text":"Sculta mat is visual only"}
    cases["occurrence-name-collision"]=v
    v=Fixture()
    v.add_box("mirrored",[1.15,0.73,.63],local_shift=(.76,-.38,.26),scale=(-1,1.25,1.1),
              euler=(17,-22,35),move=(1,3,1.4),group="assembly/reflected")
    v.add_box("ordinary",[.8,1.3,.4],move=(3,-2,-.2),euler=(15,35,-22),group="assembly")
    cases["reflected-handedness"]=v
    v=Fixture("mm")
    v.add_box("base",[185,260,32],move=(340,-200,20))
    v.instances("bearing",[76,39,122],[(310,100,-15),(120,-340,180)],[(45,0,16),(15,30,-40)],
                [(1,1.2,.85),(.6,.9,1.8)],group="machine/spindle")
    cases["millimetres"]=v
    v=Fixture("ft")
    v.add_box("unit_panel",[4,3,0.25],move=(10,-5,2))
    v.instances("joint",[1.25,.42,.3],[(2,-1,4),(1.5,4,5)],[(0,25,11),(28,13,19)],
                [(1.2,.7,1),(.62,1.15,1.24)],group="assembly/frame")
    cases["feet"]=v
    v=Fixture()
    v.lines+=["open_mesh = load(\"open.obj\", yup=false) | move(1,2,3) | group(\"rig/panels\")"]
    v.assets["open.obj"]="v 0 0 0\nv 2 0 0\nv 2 1 0\nv 0 1 0\nf 1 2 3\nf 1 3 4\n"
    v.expected["occurrences"].append(
        {"key":"part:open_mesh","name":"open_mesh","group":"rig/panels","ifc_class":"IfcBuildingElementProxy",
         **metrics(np.array([[1,2,3],[3,2,3],[3,3,3],[1,3,3]],dtype=float),2.0,None,4,1)})
    cases["open-obj"]=v
    v=Fixture()
    v.add_box("retained_tool",[1,1,4],move=(-1.5,0,0),z0=-1,group="job/cutters")
    v.lines+=["base_block = box(6,4,2,z0=0)",
              "removed_tool = box(1,1,4,z0=-1) | move(1.5,0,0)",
              "machined = base_block | cut(retained_tool) | cut(removed_tool) | group(\"job/workpiece\")",
              'del("base_block")', 'del("removed_tool")', "_local_only = box(9,8,7,z0=0)"]
    v.expected["occurrences"].append(
        {"key":"part:machined","name":"machined","group":"job/workpiece","ifc_class":"IfcBuildingElementProxy",
         **metrics(cuboid_vertices([6,4,2],0),100.0,44.0,0,-2,False)})
    v.expected["absent_names"]=["base_block","removed_tool","_local_only"]
    cases["retained-and-deleted-boolean-operands"]=v
    return cases


def randomized(seed,index):
    rng=random.Random(seed)
    unit=("m","mm","ft")[index%3]
    v=Fixture(unit,seed)
    # Geometry is much larger in model coordinates for mm input; all oracle quantities are SI.
    factor=200 if unit=="mm" else 1.0
    roundp=lambda k: round(k*factor,5)
    groups=("", "g/a", "g/a/frame", "g/b/frame", "h/frame")
    total=rng.randint(3,6)
    order=list(range(total)); rng.shuffle(order)
    for j in order:
        dims=[roundp(rng.uniform(.36,2.4)) for _ in range(3)]
        pos=tuple(roundp(rng.uniform(-7,7)) for _ in range(3))
        angles=tuple(rng.randint(-159,159) for _ in range(3))
        sx=(1.0,-1.0)[j%2]
        size=(sx,round(rng.uniform(.7,1.6),5),round(rng.uniform(.7,1.6),5))
        shift=(roundp(.14),roundp(-.36),roundp(.22))
        v.add_box(f"item_{j}",dims,move=pos,euler=angles,scale=size,local_shift=shift,
                  z0=roundp(rng.uniform(-.45,.78)),group=rng.choice(groups))
    for k in range(2):
        dims=[roundp(rng.uniform(.28,1.9)) for _ in range(3)]
        count=rng.randint(1,4)
        placements=[tuple(roundp(x) for x in (2.7*j+rng.uniform(.1,.5),rng.uniform(-7,7),rng.uniform(-3,6))) for j in range(count)]
        rotations=[tuple(rng.randint(-159,159) for _ in range(3)) for _ in range(count)]
        sizes=[tuple(round(rng.uniform(.62,1.64),5) for _ in range(3)) for _ in range(count)]
        v.instances(f"fastener_{k}",dims,placements,rotations,sizes,z0=roundp(.08),group=rng.choice(groups))
    return v


def analytic_cylinder():
    v=Fixture("ft")
    r,h,n=1.25,2.75,32
    places=[(6.0,-2.0,1.8),(9.0,2.0,-.4)]
    rotations=[(17,-25,38),(-14,28,16)]
    scales=[(1.10,.83,1.30),(.90,1.4,.75)]
    v.lines+=[f"_turned = cyl({r}, {h}, segs={n})",
              f"inst(_turned, at={literal(places)}, rot={literal(rotations)}, scale={literal(scales)}, name=\"analytic_probe\", group=\"fixtures/latent\")"]
    unit=v.factor
    angles=np.arange(n)*2.0*math.pi/n
    rings=np.column_stack([r*np.cos(angles),r*np.sin(angles)])
    exact=np.vstack([np.column_stack([rings,np.full(n,-h/2)]),np.column_stack([rings,np.full(n,h/2)])])
    for i,(position,angles_,size) in enumerate(zip(places,rotations,scales)):
        base=rings*np.array(size[:2])
        area=n*0.5*r*r*math.sin(2.0*math.pi/n)*size[0]*size[1]
        perimeter=np.linalg.norm(np.roll(base,-1,axis=0)-base,axis=1).sum()
        height=h*size[2]
        rotated=(exact*size)@rotation(angles_).T
        xyz=(rotated+position)*unit
        v.expected["occurrences"].append(
            {"key":f"instance:analytic_probe:{i}","name":f"analytic_probe_{i}","group":"fixtures/latent",
             "ifc_class":"IfcBuildingElementProxy","placement_translation_m":(np.array(position)*unit).tolist(),
             "instance_local_corners_m":(rotated*unit).tolist(),
             "analytic":{"kind":"Cylinder","radius_source":r,"axis":[0,0,1],"origin":[0,0,0],
                         "segments":n,"source_unit":"ft","metres_per_source_unit":unit,"source_points":exact.tolist(),
                         "source_translation":position,"source_scale":size,"source_rotation_matrix":rotation(angles_).tolist()},
             **metrics(xyz,float(2.0*area+height*perimeter)*unit**2,float(area*height)*unit**3)})
    return v


def native_shared():
    v=Fixture()
    style=("Per-prototype finish",(.31,.28,.66,.82))
    v.instances("clip",[.8,.325,.44],[(6,2,.7),(9,2,.7),(12,4,1.3)],
                [(0,0,0)]*3,[(1,1,1)]*3,group="assembly/shared",style=style)
    v.expected["shared_backing"]=[["instance:clip:0","instance:clip:1","instance:clip:2"]]
    return v


def optional_ifc_fields():
    v=Fixture()
    room_id,slab_id="0000000000000000000001","0000000000000000000002"
    v.add_box("room",[2.0,2.0,2.0],ifc_class="IfcSpace",ifc_id=room_id)
    v.add_box("slab",[2.0,2.0,.2],ifc_class="IfcSlab",ifc_id=slab_id)
    v.add_box("other",[.1,.2,.3])
    source={"objects":[{"select":{"kind":"part","name":"room"},"id":room_id,"ifc_class":"IfcSpace"},
                       {"select":{"kind":"part","name":"slab"},"id":slab_id,"ifc_class":"IfcSlab"}],
            "zones":[{}],"space_boundaries":[{"space_id":room_id,"element_id":slab_id,"level_type":"2a"}]}
    v.lines.extend(["# sculta-ifc:begin v1","# "+json.dumps(source),"# sculta-ifc:end"])
    v.expected["optional_ifc_fields"]={"empty_zones":1,"room_id":room_id,"slab_id":slab_id}
    return v


def main(argv=None):
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--out",type=Path,default=ROOT/"fixtures")
    p.add_argument("--seeds",type=int,nargs="*",default=DEFAULT_SEEDS)
    p.add_argument("--analytic",action="store_true",help="Include the native-mesh/analytic-descriptor witness")
    p.add_argument("--native-sharing",action="store_true",help="Include the native IfcRepresentationMap witness")
    p.add_argument("--optional-ifc",action="store_true",help="Include unasserted optional IFC room-boundary and spatial zone fields")
    args=p.parse_args(argv)
    cases=fixed()
    if args.analytic:
        cases["original-cylindrical-descriptors"]=analytic_cylinder()
    if args.native_sharing:
        cases["native-shared-translated-instances"]=native_shared()
    if args.optional_ifc:
        cases["explicit-ifc-with-optional-fields-absent"]=optional_ifc_fields()
    cases.update({f"random-{seed}":randomized(seed,index) for index,seed in enumerate(args.seeds)})
    for name,obj in cases.items():
        obj.emit(args.out/name)
    print(f"{len(cases)} fixtures ({len(cases)-len(args.seeds)} fixed, {len(args.seeds)} randomized)")


if __name__=="__main__":
    main()
