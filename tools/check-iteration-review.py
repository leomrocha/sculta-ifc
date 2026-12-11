#!/usr/bin/env python3
"""Verify that the review and fix stages cover the frozen IFC candidate."""

import argparse
import json
import re
from pathlib import Path


AXES = (
    "structure",
    "error_handling",
    "adversarial_inputs",
    "project_scope",
    "ifc_compliance",
    "coherence",
    "duplicates",
    "regression_and_packaging",
)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def has_text(value):
    return isinstance(value, str) and bool(value.strip())


def parse_record(source):
    def unique_keys(pairs):
        result = {}
        for key, value in pairs:
            require(key not in result, f"duplicate review record field: {key}")
            result[key] = value
        return result

    return json.loads(source, object_pairs_hook=unique_keys)


def verify(record, batch, commit, binary_sha256):
    require(type(record.get("version")) is int and record["version"] == 1, "review record version must be 1")
    require(record.get("batch") == batch, "review names a different batch")
    require(re.fullmatch(r"[a-f\d]{40}", commit) is not None, "invalid source hash")
    require(record.get("source_commit") == commit, "review names a different source commit")
    require(re.fullmatch(r"[a-f\d]{64}", binary_sha256) is not None, "invalid binary hash")
    require(record.get("binary_sha256") == binary_sha256, "review names a different binary")
    axes = record.get("review")
    require(isinstance(axes, dict) and set(axes) == set(AXES), "review axes are missing or unknown")
    listed = set()
    for axis, item in axes.items():
        require(isinstance(item, dict), f"{axis}: missing review entry")
        status = item.get("status")
        require(status in ("pass", "findings", "not_applicable"), f"{axis}: invalid result")
        require(has_text(item.get("summary")), f"{axis}: no review summary or reason")
        ids = item.get("finding_ids")
        require(isinstance(ids, list) and all(has_text(v) for v in ids), f"{axis}: invalid finding IDs")
        require(len(ids) == len(set(ids)), f"{axis}: duplicate finding ID")
        require(bool(ids) == (status == "findings"), f"{axis}: result does not match finding IDs")
        listed.update(ids)

    fixes = record.get("fix")
    require(isinstance(fixes, dict), "fix stage is missing")
    require(has_text(fixes.get("summary")), "fix stage has no summary")
    entries = fixes.get("findings")
    require(isinstance(entries, list), "fix stage findings must be a list")
    handled = set()
    fixed = 0
    expected = {"iteration": "fixed", "base": "recorded_base_bug", "outside": "recorded_outside_scope"}
    for item in entries:
        require(isinstance(item, dict), "invalid finding disposition")
        label = item.get("id")
        require(has_text(label) and label not in handled, "missing or repeated finding ID")
        handled.add(label)
        scope = item.get("scope")
        require(scope in expected, f"{label}: unknown scope")
        require(item.get("disposition") == expected[scope], f"{label}: unclosed finding")
        for field in ("location", "observed", "expected", "proof", "resolution"):
            require(has_text(item.get(field)), f"{label}: no {field}")
        if scope == "iteration":
            require(has_text(item.get("regression")), f"{label}: no post-fix regression check")
            fixed += 1
    require(handled == listed, "review and fix finding IDs do not match")
    status = "fixed_and_rechecked" if fixed else "no_fixes_required"
    require(fixes.get("status") == status, "fix stage status does not match its dispositions")
    return fixed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--record", type=Path, required=True)
    parser.add_argument("--batch", type=int, required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--binary-sha256", required=True)
    args = parser.parse_args()
    try:
        fixed = verify(parse_record(args.record.read_text()), args.batch, args.commit, args.binary_sha256)
    except (AttributeError, OSError, TypeError, ValueError) as error:
        parser.exit(1, f"Iteration review rejected: {error}\n")
    print(f"Iteration review accepted: {len(AXES)} axes; {fixed} fixed findings")


if __name__ == "__main__":
    main()
