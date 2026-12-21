# Repo map

Where each directory of the repository lives, what calls it and whether it is still used. One row per top-level directory and per `tools/` subdirectory that holds a tracked file; `tools/spike/repo_map.py` (a step of `tools/spike/check.py`, so of the gate's spike check) fails a directory with no row and a row for a directory with none. State is `live` (the gate, a workflow or another tool calls it, or it is the thing itself), `history` (kept as a record; nothing calls it) or `no caller` (code that runs but that no gate step, workflow or script reaches). Area is the issue label that owns changes there.

<!-- main-table -->
| Directory | Purpose | Entry point | State | Area |
|---|---|---|---|---|
| `.cargo` | Cargo settings for this repository: the test thread cap | `.cargo/config.toml` | live | area/pipeline |
| `.github` | Workflows of the pull request check, merge group, report, pages and pins; code owners | `.github/workflows/gate.yml` | live | area/pipeline |
| `alloc` | Allocation sign-off ids that tests may allocate under | `alloc/signoffs.toml` | live | area/alloc |
| `crates` | The Rust workspace, one crate per row of the module map | `Cargo.toml` (root); module map in `docs/hld/00-overview.md` | live | area/core |
| `deploy` | Demo container image, reference-client overlay | `deploy/docker/Dockerfile` | live | area/pipeline |
| `docs` | Design docs, rules maps, glossary, bench pages, blog, reports; the docs site's source | `docs/README.md` | live | area/docs |
| `ops` | The merge queue's ruleset bodies (`ops/queue`, read only by `tools/ci/queue.sh`) and the CI worker box script (`ops/runner`) | `ops/runner/worker.sh` | live | area/pipeline |
| `runs` | Run files for the batched `play` example and the PGO training runs | `runs/README.md` | live | area/bench |
| `scenarios` | The scenario corpus, one `.scn` per rule edge, grouped by CR section | `cargo test -p gx-scenario --test tests corpus::` | live | area/rules |
| `tools` | Scripts of the gate and its helpers; each subdirectory has its own row below | `tools/gate.sh` | live | area/pipeline |
| `tools/analytics` | Per-commit analytics rows and the proving page | `tools/analytics/analytics.py` | live | area/docs |
| `tools/bench` | Bench runner, regression gate, bench pages and charts | `tools/bench/regress.py` | live | area/bench |
| `tools/build` | Bazel macros, the card-data repository rule and the data-listing test | `tools/build/oracle.bzl` | live | area/pipeline |
| `tools/cards` | Links the pinned card-data release into a worktree; the card schema check | `tools/cards/fetch.sh` | live | area/front |
| `tools/ci` | Pull request and merge group helpers: verdict, lanes, owner-ok, benched, sharding, retry, queue verbs | `tools/ci/verdict.py` | live | area/pipeline |
| `tools/cover` | Coverage table of every refusal per card, and queries by list or reason, at a stated commit | `tools/cover/cover.py` | live | area/front |
| `tools/coverage` | Coverage measurement and page, mutant reports | `tools/coverage/coverage.py` | live | area/pipeline |
| `tools/decks` | Deck substitution for decks that name uncompiled cards | `tools/decks/subs.py` | live | area/bench |
| `tools/debug` | Debugging readers over recorded runs: `trace.py` gives the first difference of two parity traces (issue #4290); reads files only, run by hand, no gate step | `tools/debug/trace.py` | live | area/oracle |
| `tools/docker` | Test that the demo image's files agree with their sources | `tools/docker/test_image.py` | live | area/pipeline |
| `tools/eval` | Evaluation panel: stage ladder, runner, collector | `tools/eval/run.py` | live | area/search |
| `tools/gen` | Turns layout and event TOML into the records and event tables of the core crates | `tools/gen/gen.bzl` | live | area/state |
| `tools/lib` | Shared shell helpers sourced by build scripts; `gx_jobs` gives the job budget | `tools/lib/jobs.sh` | live | area/pipeline |
| `tools/orch` | Orchestrator and worker helpers: preflight, land, prep, conflict and collision checks, handoff issue filer | `tools/orch/preflight.sh` | live | area/pipeline |
| `tools/repro` | Repro verbs for a red or flaky run: prebuilt binaries, flake loop, one seeded game, Callgrind cost; run by hand, no gate step | `tools/repro/README.md` | live | area/bench |
| `tools/site` | Builds the docs site from `docs/` | `tools/site/build.py` | live | area/docs |
| `tools/spike` | Doc checks (CR id homes, pins, sizes, prose, repo map) | `tools/spike/check.py` | live | area/docs |
| `tools/static` | The gate's static and lint steps, the ratchet, the report job's script and their baselines | `tools/static/check.sh` | live | area/pipeline |
| `tools/tla` | Readers over the event traces a test harness writes when `GX_TRACE_DIR` is set (`gx_log::trace`): `rows.py` rebuilds the frame stack from the rows, names what each control row holds and checks it against the store's stack at every decision; `census.py` counts frame pushes, decisions, rollbacks and seat departures through it (issue #6650); reads files only, run by hand, no gate step | `tools/tla/rows.py` | live | area/rules |
| `tools/web` | Builds and tests the reference browser client at its pin with the overlay | `tools/web/client.sh` | live | area/pipeline |
| `tools/xengine` | Cross-engine comparison of 2026-12-01 (runbook, per-engine drivers); only `parity/` is tested by the gate (the rest is experiment #2689) | `tools/xengine/README.md` | history | area/oracle |
