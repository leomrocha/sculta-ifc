#!/usr/bin/env python3
"""Verify rejected authoring inputs and deliberately corrupted metadata IFC fixtures."""

import argparse
from concurrent.futures import ProcessPoolExecutor,as_completed
import json
import multiprocessing
from pathlib import Path
import re
import sys

sys.dont_write_bytecode=True

import ifcopenshell as ifc
import ifcopenshell.guid
import check_whole
import run_whole


ROOT=Path(__file__).resolve().parent
REJECTED={
    "ambiguous-instance-selector":"is ambiguous",
    "dangling-presentation-member":r"references unknown object",
    "duplicate-layer-member":r"product_ids repeats",
    "incomplete-positioned-stack":r"requires axis, sense and offset together",
    "material-in-air-cavity":r"air-gap layer must omit material_key",
    "negative-layer-thickness":r"finite nonnegative value",
    "two-physical-assignments":r"only one physical material assignment",
    "asset-outside-model-root":r"filesystem import path .* escapes allowed directory",
    "truncated-model-data":r"missing '# sculta-ifc:end'",
}
CONTROL={
    "layer-leak-to-excluded-instance":("annotation_graph","Layer authored occurrence set"),
    "layer-points-to-geometry-item":("annotation_graph","not the selected occurrence's whole Body"),
    "dropped-zero-thickness-membrane":("annotation_graph","layer name/order count differs"),
    "invented-air-material":("annotation_graph","layer material/name/order differs"),
    "unventilated-air-gap":("annotation_graph","Air gap lacks explicit UNKNOWN ventilation flag"),
    "invented-physical-association":("annotation_graph","Authored occurrence material associations"),
    "different-native-opacity":("source_appearance","Native indexed per-face RGBA"),
    "wrong-original-occurrence-name":("source_identity","Original source occurrence name differs"),
}
SHARED_CONTROL={"prototype-layer-leak":("annotation_graph","not the selected occurrence's whole Body")}


def mutate(src,dst,oracle,case):
    model=ifc.open(src)
    sample={layer.Name:layer for layer in model.by_type("IfcPresentationLayerAssignment")}
    authored_layer=sample[oracle["presentation_layers"][0]["name"]]
    if case=="prototype-layer-leak":
        occurrence_body=authored_layer.AssignedItems[0]
        mapped=check_whole.formal.exactly_one(list(occurrence_body.Items),"Expected one mapped shape item")
        check_whole.formal.require(mapped.is_a()=="IfcMappedItem","Native map control has no source representation")
        authored_layer.AssignedItems=(mapped.MappingSource.MappedRepresentation,)
        model.write(dst)
        return
    excluded=next(row for row in oracle["occurrences"] if row["key"]=="instance:marker:1")
    excluded_obj=model.by_guid(excluded["ifc_id"])
    wallmat=model.by_guid(oracle["material_associations"][0]["id"]).RelatingMaterial.ForLayerSet
    names={item.Name:item for item in wallmat.MaterialLayers}
    wall_stock=names["Outside solid"].Material
    if case=="layer-leak-to-excluded-instance":
        authored_layer.AssignedItems=tuple(authored_layer.AssignedItems)+(check_whole.product_body(excluded_obj),)
    elif case=="layer-points-to-geometry-item":
        original=tuple(authored_layer.AssignedItems)
        authored_layer.AssignedItems=(original[0].Items[0],*original[1:])
    elif case=="dropped-zero-thickness-membrane":
        model.remove(names["Zero-thickness membrane"])
    elif case=="invented-air-material":
        names["Explicit air cavity"].Material=wall_stock
    elif case=="unventilated-air-gap":
        names["Explicit air cavity"].IsVentilated=False
    elif case=="invented-physical-association":
        model.create_entity("IfcRelAssociatesMaterial",GlobalId=ifcopenshell.guid.new(),
                            RelatedObjects=(excluded_obj,),RelatingMaterial=wall_stock)
    elif case=="different-native-opacity":
        body=check_whole.product_body(excluded_obj)
        item=body.Items[0]
        if item.is_a()=="IfcMappedItem":
            item=item.MappingSource.MappedRepresentation.Items[0]
        item.HasColours[0].Opacity=0.25
    elif case=="wrong-original-occurrence-name":
        record=next(p for p in model.by_type("IfcPropertySet") if p.Name=="ScultaSourceIdentity")
        record.HasProperties[0].NominalValue=model.create_entity("IfcText","invented source name")
    else:
        raise ValueError(case)
    model.write(dst)


def ifc_control(key,src,out,oracle):
    path=out/f"{key}.ifc"
    expected,needle={**CONTROL,**SHARED_CONTROL}[key]
    try:
        mutate(src,path,oracle,key)
        result=check_whole.check(path,oracle,require_appearance=True)
        failed=[k for k,v in result["phases"].items() if not v["pass"]]
        diagnostic=json.dumps(result["phases"].get(expected,{}),ensure_ascii=False)
        return key,{"pass":result["pass"] is False and failed==[expected] and needle in diagnostic,
                    "required_failure_phase":expected,"inspection":result}
    except Exception as exc:
        return key,{"pass":False,"error":str(exc)}


def main(argv=None):
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--qualification-dir",type=Path,required=True)
    ap.add_argument("--fixtures",type=Path,default=ROOT/"annotations")
    ap.add_argument("--out-dir",type=Path,required=True)
    ap.add_argument("--parallel",type=int,default=4)
    args=ap.parse_args(argv)
    out=args.out_dir.resolve()
    fixtures=args.fixtures.resolve(strict=True)
    qualification=args.qualification_dir.resolve(strict=True)
    for path in (out,fixtures,qualification):
        if not path.is_relative_to(ROOT):
            raise RuntimeError("Independent public controls must stay in this workspace")
    out.mkdir(parents=True,exist_ok=False)
    (out/"negative-inputs").mkdir()
    (out/"mutated-ifc").mkdir()
    bin=qualification/"_runtime"/"sculta-ifc"
    source_claim=check_whole.load(qualification/"report.json")
    assert source_claim["pass"] is True and run_whole.h(bin)==source_claim["binary_sha256"]
    cases={}
    for key,pattern in REJECTED.items():
        target=out/"negative-inputs"/f"{key}.ifc"
        result=run_whole.export(bin,fixtures/"invalid"/key/"model.sculta",target)
        cases[key]={"pass":result["returncode"]!=0 and not result["has_file"] and
                    re.search(pattern,result["stderr"]) is not None,"export":result}
    sentinel=out/"negative-inputs"/"caller-owned.ifc"
    sentinel.write_bytes(b"synthetic caller-owned marker\n")
    initial=run_whole.h(sentinel)
    attempted=run_whole.export(bin,fixtures/"fixed-selector-collision"/"model.sculta",sentinel)
    cases["existing-output-preserved"]={"pass":attempted["returncode"]!=0 and sentinel.is_file() and run_whole.h(sentinel)==initial,
                                        "export":attempted,"input_sha256":initial}
    oracle=check_whole.load(fixtures/"metadata-77"/"oracle.json")
    source=qualification/"metadata-77"/"whole.ifc"
    results={}
    context=multiprocessing.get_context("spawn")
    with ProcessPoolExecutor(max_workers=args.parallel,mp_context=context) as pool:
        tasks=[pool.submit(ifc_control,key,source,out/"mutated-ifc",oracle) for key in CONTROL]
        shared=qualification/"native-shared-layer-isolation"/"whole.ifc"
        if shared.is_file():
            description=check_whole.load(fixtures/"native-shared-layer-isolation"/"oracle.json")
            tasks.extend(pool.submit(ifc_control,key,shared,out/"mutated-ifc",description) for key in SHARED_CONTROL)
        for t in as_completed(tasks):
            key,response=t.result()
            results[key]=response
    report={"pass":all(v["pass"] for v in [*cases.values(),*results.values()]),
            "binary_sha256":run_whole.h(bin),"input_cases":cases,
            "ifc_controls":{key:results[key] for key in sorted(results)}}
    run_whole.result_path(out/"report.json",report)
    print(json.dumps({"pass":report["pass"],"input_cases":len(cases),"mutations":len(results),
                      "failed":[k for k,v in {**cases,**results}.items() if not v["pass"]]}))
    return 0 if report["pass"] else 1


if __name__=="__main__":
    raise SystemExit(main())
