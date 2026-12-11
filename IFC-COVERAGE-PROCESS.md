# IFC 4.3.2.0 coverage and checkpoints

## Standard

- Published [IFC4X3_ADD2 documentation](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/).
- [Annex A](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/annex-a-express.html)
  defines the EXPRESS schema. The same release supplies the XSD and property
  and quantity definitions. Use one pinned edition per checkpoint.
- Record schema declarations, applicable property and quantity definitions,
  geometric and relationship concepts, and exchange encodings separately.
  The existing exchange format is IFC-SPF. A declaration or entity name is
  not a tested feature by itself.

## Batch acceptance

Follow the [development plan](DEVELOPMENT-PLAN.md), including the required
review and fix stages for each iteration.

1. Select the next set of requirements and cite the exact schema or concept.
2. Encode actual source or optional author-supplied values. Keep model contents
   and identity separate from technical records required to serialize IFC.
3. Build the add-on against unchanged Sculta. Use an independent reader to
   compare values, units, geometry, and relationship roles. Add positive,
   absent-optional-data, and negative controls as applicable.
4. **Review:** check structure, error handling, adversarial inputs, project
   scope, IFC compliance, coherence, duplicates and regressions. Record
   a result for each axis and identify every finding.
5. **Fix:** correct in-scope findings, add regression tests, and record
   dispositions for everything else. Re-review changed paths. If no fixes
   are needed, record that result. Do not accept a checkpoint with unresolved
   defects in this iteration that could lose data or invalidate its output.
6. Re-run the exact candidate's tests, lint, independent IFC readback and
   preceding checkpoint replays. Save the review and fix record, verified
   code, tests, checkpoint ID, source and binary hashes, and coverage ledger.
   Advance only the entries with matching proof.
7. Continue with the next batch. Keep base-code findings in
   [BASE-CODE-BUGS.md](BASE-CODE-BUGS.md); do not change base code to repair
   them in this work.

## Review record

Keep the generated record under the ignored `reports/` directory. Put source ZIPs under `checkpoints/` and generate them from Git-tracked files only.
Starting at batch 13, verify it before packaging:

    python3 tools/check-iteration-review.py --record PATH --batch NUMBER --commit COMMIT --binary-sha256 SHA256

The top-level fields are `version: 1`, `batch`, `source_commit`,
`binary_sha256`, `review` and `fix`.

- `review` has the eight keys listed as `AXES` in the checker. Each entry
  has `status` (`pass`, `findings`, or `not_applicable`), a `summary`,
  and `finding_ids` (an empty list if there are no findings).

- `fix` has `status` (`no_fixes_required` or `fixed_and_rechecked`),
  `summary`, and `findings`. Include each reviewed finding exactly once.
  Each entry has `id`, `location`, `observed`, `expected`, `proof` and
  `resolution`. Pair `scope` and `disposition`: `iteration/fixed`,
  `base/recorded_base_bug`, or `outside/recorded_outside_scope`.
  An iteration finding also names the post-fix `regression` check.

The checker verifies the record and its connection to the frozen candidate.
Native tests, independent IFC readback and prior checkpoint replay still run
separately. Do not copy a previous review record into a new checkpoint.

## Base-code isolation

Run this script from the IFC add-on directory:

    python3 tools/stage-standalone.py --base PATH --out NEW_DIRECTORY

The command checks the pinned Git commit and refuses a checkout with tracked
changes. It copies only add-on sources into a separate directory and creates
a standalone Cargo manifest with dependencies pointing at the unchanged
checkout.

From the staged directory, resolve the add-on graph using the copy of the
base lockfile, then run:

    cargo metadata --offline --format-version 1 > /dev/null
    cargo test --locked --offline --release

Do not regenerate dependency versions from scratch: an already-locked
package can still build when its version is no longer offered to new
dependency resolutions. Offline builds require a Cargo cache with the pinned dependencies. The
staged build does not use or change the base CLI, MCP server, WASM package,
workspace configuration, or base lockfile.
