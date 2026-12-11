#!/usr/bin/env python3
"""Regression cases for the additive checkpoint review gate."""

import copy
from pathlib import Path
import runpy
import unittest


MODULE = runpy.run_path(str(Path(__file__).with_name("check-iteration-review.py")))
AXES, verify = MODULE["AXES"], MODULE["verify"]
parse_record = MODULE["parse_record"]
COMMIT = "a" * 40
BINARY = "b" * 64


def record():
    return {
        "version": 1,
        "batch": 13,
        "source_commit": COMMIT,
        "binary_sha256": BINARY,
        "review": {
            axis: {"status": "pass", "summary": "Checked synthetic candidate.", "finding_ids": []}
            for axis in AXES
        },
        "fix": {"status": "no_fixes_required", "summary": "No in-scope findings.", "findings": []},
    }


class ReviewGate(unittest.TestCase):
    def test_decoded_duplicate_names_fail_before_map_conversion(self):
        with self.assertRaisesRegex(ValueError, "duplicate review record field: status"):
            parse_record(r'{"review":{"structure":{"status":"x","st\u0061tus":"pass"}}}')
        self.assertEqual(parse_record(r'{"review":{"status":"pass"},"fix":{"status":"pass"}}'),
                         {"review": {"status": "pass"}, "fix": {"status": "pass"}})

    def test_distinct_stages_can_pass_without_a_finding(self):
        self.assertEqual(verify(record(), 13, COMMIT, BINARY), 0)

    def test_missing_axis_or_fix_stage_fails(self):
        for area in ("structure", "fix"):
            candidate = record()
            if area == "fix":
                del candidate["fix"]
            else:
                del candidate["review"][area]
            with self.assertRaises(ValueError):
                verify(candidate, 13, COMMIT, BINARY)

    def test_wrong_version_batch_commit_and_binary_fail(self):
        for key, value in (("version", True), ("batch", 12), ("source_commit", "c" * 40),
                           ("binary_sha256", "d" * 64)):
            candidate = record()
            candidate[key] = value
            with self.assertRaises(ValueError):
                verify(candidate, 13, COMMIT, BINARY)

    def test_verified_finding_needs_a_disposition_and_regression(self):
        candidate = record()
        axis = candidate["review"]["error_handling"]
        axis.update(status="findings", finding_ids=["TEST-FINDING"])
        with self.assertRaisesRegex(ValueError, "IDs do not match"):
            verify(candidate, 13, COMMIT, BINARY)
        candidate["fix"].update(
            status="fixed_and_rechecked",
            findings=[{
                "id": "TEST-FINDING", "scope": "iteration", "disposition": "fixed",
                "location": "synthetic input reader", "observed": "bad value passed",
                "expected": "bad value rejected", "proof": "first failing fixture",
                "resolution": "fixed the checked branch",
            }],
        )
        with self.assertRaisesRegex(ValueError, "post-fix regression"):
            verify(candidate, 13, COMMIT, BINARY)
        candidate["fix"]["findings"][0]["regression"] = "passed malformed-record rejection"
        self.assertEqual(verify(candidate, 13, COMMIT, BINARY), 1)

    def test_skipped_axis_requires_a_reason(self):
        candidate = copy.deepcopy(record())
        candidate["review"]["ifc_compliance"].update(status="not_applicable", summary="")
        with self.assertRaisesRegex(ValueError, "no review summary or reason"):
            verify(candidate, 13, COMMIT, BINARY)


if __name__ == "__main__":
    unittest.main()
