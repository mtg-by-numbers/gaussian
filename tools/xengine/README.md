# xengine: cross-engine performance comparison

Saved setup (owner order 12-01) for comparing four rules engines on the same two decks at two seats
under one fixed policy: gaussian, gorge, dirac (gorge's machine-learning engine) and a third-party
Rust engine (the third-party engine). One runner reports wall ns per game and per decision, CPU ns,
`instructions:u` per game and per decision, median and spread over 6 rounds, in one `results.json`.

| Path | What |
|---|---|
| `runbook.md` | The 13-minute run on a quiet 32-vCPU box (about 30 minutes login to results), step by step. |
| `plan.md` | Design background: workload, metrics, what is and is not comparable. |
| `gaussian/` | How to build the gaussian two-seat driver. The source is `crates/gx-bench/examples/xengine.rs`. |
| `third-party/` | Scripts, the driver source and notes for the third-party engine. Nothing of its source is copied. |
| `gorge-side/` | The gorge half: runner scripts, the gorge and dirac drivers, the docs page, as plain files under `files/`, plus `gorge-perf-compare.patch` (`git diff origin/main...HEAD` of the local gorge branch `perf-compare`) to re-apply with `git apply`. |
| `results/` | The 12-01 results: `results.json`, `report.md`, `manifest.json`, `deck-check-report.json`. Box home paths were rewritten to `~`. |
| `parity/` | The trace comparison: `parity.py` names each game's first difference and its class; `classes.py` is the uncapped class census and the roadmap M2 measure over a run directory, with the sub-classes a named finding already explains in `known-classes.tsv`. No run data is committed, so its tests build traces in a temp dir. |

Quarantine-box flow: the third-party clone and build are untrusted code. Run the whole runbook on a
throwaway quarantine spot box (the `gx-spot` skill, quarantine mode: no IAM role, no agent forwarding,
non-sudo user), never on a development machine. Step 0 packs the sources, steps 1-4 run on the box,
step 5 copies back under 1 MB of results, then the box is deleted.

Re-applying the gorge side: in a gorge checkout at the matching `origin/main`,
`git apply tools/xengine/gorge-side/gorge-perf-compare.patch`. The patch is generated from
`gorge-side/files/` (including `internal/xcanon/`, the gorge and dirac canonical adapters,
and the build/run scripts); the build script stages `internal/xcanon/` into the gorge checkout
and copies gaussian's `crates/gx-oracle/src/{canon,trace}.rs` alongside the third-party driver.

Caveats:

- Each engine plays gaussian's deal: in parity runs (`--parity`), gaussian writes `start.jsonl`
  and every other engine plays that deal from `--start`; a perf row is valid only when its
  `trace_hash` matches the parity run's for that engine and policy.
- Canonical decisions are comparable; native ones are per engine (each engine's native decision
  grain differs, so compare canonical decisions across engines and native decisions within one
  engine).
- Instruction counters need `kernel.perf_event_paranoid <= 2` (the runbook sets 1) and a box that
  exposes the PMU; otherwise `results.json` says so and the instruction columns are empty.
- Numbers are only meaningful on a quiet box (the run refuses above 0.1 load per physical core).
- Third-party row uses that engine's own release profile (no LTO); `--third-party-lto` adds an LTO row.
- Four-seat parity plays the substituted lists exactly; a refusal stops the run.
- The `canon-heuristic` parity row compares gaussian, gorge and dirac using gaussian's `facts.tsv` (`botview` names differing bot-input fields); the third-party engine is skipped for `canon-heuristic` (two-seat driver, no bot view yet; owner question D-XB2).
