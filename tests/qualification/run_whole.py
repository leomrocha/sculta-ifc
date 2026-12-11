#!/usr/bin/env python3
"""Export whole scenes with no manifest and independently check each authored occurrence."""

import argparse
from concurrent.futures import ProcessPoolExecutor,as_completed
from hashlib import file_digest
import json
import multiprocessing
import os
from pathlib import Path
import shutil
import subprocess
import sys

sys.dont_write_bytecode=True

import ifcopenshell as ifc
import ifcopenshell.guid
import ifcopenshell.util.element

import check_whole


ROOT=Path(__file__).resolve().parent


def h(path):
    with path.open("rb") as f:
        return file_digest(f,"sha256").hexdigest()


def result_path(path,data):
    path.write_text(json.dumps(data,indent=2,ensure_ascii=False,allow_nan=False)+"\n",encoding="utf-8")


def export(bin,script,target,other=()):
    cmd=[str(bin),"export","--script",str(script),"--out",str(target),*other]
    r=subprocess.run(cmd,cwd=ROOT,text=True,capture_output=True,timeout=60,check=False,
                     env={**os.environ,"PYTHONDONTWRITEBYTECODE":"1"})
    return {"returncode":r.returncode,"has_file":target.is_file(),"stdout":r.stdout,"stderr":r.stderr,
            "arguments":cmd[1:],"file":str(target)}


def positive(bin,fixture,out,require_appearance):
    folder=out/fixture.name
    folder.mkdir()
    target=folder/"whole.ifc"
    x=export(bin,fixture/"model.sculta",target)
    if x["returncode"]!=0 or not x["has_file"]:
        return fixture.name,{"pass":False,"cli":x,"error":"CLI did not emit an IFC"}
    expected=check_whole.load(fixture/"oracle.json")
    readback=check_whole.check(target,expected,require_appearance)
    statement={"pass":readback["pass"],"cli":x,"ifc_sha256":h(target),"inspection":readback,
               "expected_occurrences":len(expected["occurrences"]),"source_seed":expected.get("source_seed")}
    result_path(folder/"report.json",statement)
    return fixture.name,statement


def new_id():
    return ifcopenshell.guid.new()


def mutate(src,dst,key):
    if key in ("invalid-spf-header","invalid-schema-label"):
        old,new={"invalid-spf-header":("\nHEADER;","\nBROKEN;"),
                 "invalid-schema-label":("'slab'","123")}[key]
        raw=src.read_text(encoding="utf-8")
        check_whole.formal.require(raw.count(old)==1,"Formal control fixture changed")
        dst.write_text(raw.replace(old,new,1),encoding="utf-8")
        return
    m=ifc.open(src)
    p=m.by_type("IfcBuildingElementProxy")[0]
    if key=="omit-one":
        shape=p.Representation
        representations=tuple(shape.Representations)
        p_id=p.id()
        rels=[r for r in m.by_type("IfcRelDeclares") if p in r.RelatedDefinitions]
        for r in rels:
            untouched=tuple(x for x in r.RelatedDefinitions if x.id()!=p_id)
            if untouched:
                r.RelatedDefinitions=untouched
            else:
                m.remove(r)
        for r in tuple(p.IsDefinedBy):
            if not r.is_a("IfcRelDefinesByProperties"):
                continue
            others=tuple(o for o in r.RelatedObjects if o!=p)
            if others:
                r.RelatedObjects=others
            else:
                prop=r.RelatingPropertyDefinition
                m.remove(r)
                if prop.is_a("IfcPropertySet") and not m.get_inverse(prop):
                    m.remove(prop)
        m.remove(p)
        m.remove(shape)
        for item in representations:
            m.remove(item)
    elif key=="duplicate-one":
        dup=ifcopenshell.util.element.copy_deep(m,p)
        dup.GlobalId=new_id()
    elif key=="fabricated-building":
        re=m.create_entity
        proxy_building=re("IfcBuilding",GlobalId=new_id(),Name="Unauthored building",CompositionType="ELEMENT")
        ctx=m.by_type("IfcProject")[0]
        re("IfcRelAggregates",GlobalId=new_id(),RelatingObject=ctx,RelatedObjects=(proxy_building,))
    elif key=="changed-unit":
        for u in m.by_type("IfcProject")[0].UnitsInContext.Units:
            if getattr(u,"UnitType",None)=="LENGTHUNIT":
                u.Prefix="MILLI"
    elif key=="changed-world-transform":
        product=next(x for x in m.by_type("IfcBuildingElementProxy")
                     if x.Name=="gear_0" and any(rel.RelatingGroup.Name=="rig/driven" for rel in x.HasAssignments
                                                if rel.is_a("IfcRelAssignsToGroup")))
        place=product.ObjectPlacement
        p0=place.RelativePlacement
        x,y,z=p0.Location.Coordinates
        wrong=m.create_entity("IfcCartesianPoint",(float(x+0.12),float(y),float(z)))
        # Do not mutate a possibly shared axis placement entity.
        place.RelativePlacement=m.create_entity("IfcAxis2Placement3D",wrong,p0.Axis,p0.RefDirection)
    elif key=="leaked-group-membership":
        group=next(g for g in m.by_type("IfcGroup") if g.Name=="rig/driven")
        rel=group.IsGroupedBy[0]
        unrelated=next(x for x in m.by_type("IfcBuildingElementProxy") if x.Name=="unselected_identical_style")
        rel.RelatedObjects=tuple(rel.RelatedObjects)+(unrelated,)
    elif key=="false-closed":
        child=check_whole.product_body(p).Items[0]
        child.Closed=True
    elif key=="invalid-express-object-type":
        check_whole.formal.require(p.ObjectType is None,"EXPRESS control fixture already has ObjectType")
        p.PredefinedType="USERDEFINED"
    else:
        raise ValueError(key)
    m.write(dst)


CONTROL={
    "invalid-spf-header":("slab-name-does-not-imply-type","spf_syntax","BROKEN"),
    "invalid-schema-label":("slab-name-does-not-imply-type","ifc_schema","attribute Name"),
    "invalid-express-object-type":("slab-name-does-not-imply-type","express_rules","IfcBuildingElementProxy.CorrectPredefinedType"),
    "omit-one":("slab-name-does-not-imply-type","source_graph","Occurrence count differs"),
    "duplicate-one":("slab-name-does-not-imply-type","source_graph","Occurrence count differs"),
    "fabricated-building":("slab-name-does-not-imply-type","source_graph","Fabricated or missing IfcBuilding"),
    "changed-unit":("slab-name-does-not-imply-type","source_graph","IFC model length-unit scale"),
    "changed-world-transform":("occurrence-name-collision","world_geometry","could not match"),
    "leaked-group-membership":("occurrence-name-collision","source_graph","Group-to-occurrence name multiset differs"),
    "false-closed":("open-obj","world_geometry","Closed vs measured topology"),
}


def control(params,folder,fixtures,positives,key):
    source,phase,part=params
    if not positives.get(source,{}).get("pass"):
        return key,{"pass":False,"blocked":"Requires valid baseline IFC "+source}
    out=folder/"controls"/f"{key}.ifc"
    try:
        mutate(folder/source/"whole.ifc",out,key)
        report=check_whole.check(out,check_whole.load(fixtures/source/"oracle.json"))
        failed=[k for k,p in report["phases"].items() if not p["pass"]]
        diagnostics=json.dumps(report["phases"].get(phase,{}),ensure_ascii=False)
        passed=(report["pass"] is False and failed==[phase] and part in diagnostics)
        return key,{"pass":passed,"required_failure_phase":phase,"inspection":report}
    except Exception as exc:
        return key,{"pass":False,"error":str(exc)}


def main(argv=None):
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--exporter",type=Path,required=True)
    ap.add_argument("--expected-binary-sha256")
    ap.add_argument("--out-dir",type=Path,required=True)
    ap.add_argument("--fixtures",type=Path,default=ROOT/"fixtures")
    ap.add_argument("--parallel",type=int,default=6)
    ap.add_argument("--only",nargs="*")
    ap.add_argument("--no-controls",action="store_true")
    ap.add_argument("--require-appearance",action="store_true")
    a=ap.parse_args(argv)
    source=a.exporter.resolve(strict=True)
    fixtures=a.fixtures.resolve(strict=True)
    out=a.out_dir.resolve()
    if not out.is_relative_to(ROOT) or not fixtures.is_relative_to(ROOT):
        raise RuntimeError("Qualification outputs and fixtures must remain in this public workspace")
    out.mkdir(parents=True,exist_ok=False)
    (out/"_runtime").mkdir()
    binary=out/"_runtime"/"sculta-ifc"
    before=h(source)
    shutil.copyfile(source,binary)
    binary.chmod(0o555)
    observed=h(binary)
    if before!=observed or (a.expected_binary_sha256 and a.expected_binary_sha256.lower()!=observed):
        raise RuntimeError("Unexpected binary hash; snapshot is not the selected build")
    cases=sorted(folder for folder in fixtures.iterdir() if (folder/"oracle.json").is_file()
                 and (not a.only or folder.name in a.only))
    if not cases:
        raise RuntimeError("No matching public positive fixtures")
    results={}
    # IfcOpenShell's EXPRESS evaluator toggles module-global evaluation settings.
    # Threads in one Python interpreter produce nondeterministic false diagnostics.
    context=multiprocessing.get_context("spawn")
    with ProcessPoolExecutor(max_workers=a.parallel,mp_context=context) as pool:
        tasks=[pool.submit(positive,binary,case,out,a.require_appearance) for case in cases]
        for t in as_completed(tasks):
            name,value=t.result()
            results[name]=value
            print(f"{name}: {'PASS' if value['pass'] else 'FAIL'}",flush=True)
    by_name={name:results[name] for name in sorted(results)}
    checks={}
    if not a.no_controls:
        (out/"controls").mkdir()
        with ProcessPoolExecutor(max_workers=a.parallel,mp_context=context) as pool:
            jobs=[pool.submit(control,value,out,fixtures,by_name,key) for key,value in CONTROL.items()
                  if (not a.only or value[0] in a.only)]
            for t in as_completed(jobs):
                name,value=t.result()
                checks[name]=value
                print(f"control {name}: {'PASS' if value['pass'] else 'FAIL'}",flush=True)
    receipt={"pass":h(binary)==observed and all(c["pass"] for c in [*by_name.values(),*checks.values()]),
              "binary_sha256":observed,"fixed_cases":sum(x.get("source_seed") is None for x in by_name.values()),
              "random_cases":sum(x.get("source_seed") is not None for x in by_name.values()),
              "checked_occurrences":sum(x.get("expected_occurrences",0) for x in by_name.values() if x["pass"]),
              "cases":by_name,"controls":{name:checks[name] for name in sorted(checks)}}
    result_path(out/"report.json",receipt)
    print(f"Overall: {'PASS' if receipt['pass'] else 'FAIL'}",flush=True)
    return 0 if receipt["pass"] else 1


if __name__=="__main__":
    raise SystemExit(main())
