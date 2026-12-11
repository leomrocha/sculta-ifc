#!/usr/bin/env python3
"""Local, pinned IfcOpenShell formal validation and geometric test helpers."""

from hashlib import file_digest
from importlib.metadata import version
import json
import re
import sys

sys.dont_write_bytecode=True

import ifcopenshell.simple_spf as spf
import ifcopenshell.validate as val


PIN="0.9.0.post1"
GUID=re.compile(r"[0-3][0-9A-Za-z_$]{21}\Z")


class CheckError(Exception):
    pass


def require(condition,message):
    if not condition:
        raise CheckError(message)


def exactly_one(items,message):
    require(len(items)==1,f"{message}; got {len(items)}")
    return items[0]


def phase_error(results,key,exc):
    results[key]={"pass":False,"error":str(exc),"exception_type":type(exc).__name__}


def connected(ids,neighbors):
    unexplored=set(ids)
    if not unexplored:
        return False
    walk=[unexplored.pop()]
    while walk:
        current=walk.pop()
        reached=neighbors[current]&unexplored
        walk.extend(reached)
        unexplored-=reached
    return not unexplored


def run(path):
    pkg_version=version("ifcopenshell")
    require(pkg_version==PIN,f"Independent validator must use IfcOpenShell {PIN}; observed {pkg_version}")
    with path.open("rb") as f:
        digest=file_digest(f,"sha256").hexdigest()
    phases={}
    report={"file":str(path),"sha256":digest,"validator":{"ifcopenshell":pkg_version,"numpy":version("numpy")},
            "phases":phases,"pass":False}
    try:
        result=spf.parse(filename=str(path),with_tree=True)
        require("FILE_SCHEMA" in result.header,"SPF is missing FILE_SCHEMA")
        phases["spf_syntax"]={"pass":True,"header_file_schema":str(result.header["FILE_SCHEMA"])}
    except spf.CollectedValidationErrors as exc:
        phase_error(phases,"spf_syntax",CheckError(json.dumps([e.asdict() for e in exc.errors],default=str)))
        return report
    except Exception as exc:
        phase_error(phases,"spf_syntax",exc)
        return report
    for level,check_rules in (("ifc_schema",False),("express_rules",True)):
        try:
            log=val.json_logger()
            val.validate(path,log,express_rules=check_rules)
            diagnostics=[{**entry,**({"instance":str(entry["instance"])} if "instance" in entry else {})}
                         for entry in log.statements]
            phases[level]={"pass":not diagnostics,"diagnostics":diagnostics}
            if diagnostics:
                return report
        except Exception as exc:
            phase_error(phases,level,exc)
            return report
    report["pass"]=True
    return report
