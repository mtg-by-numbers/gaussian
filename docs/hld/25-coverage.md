# Coverage: what the corpus executes

This page designs corpus line coverage for gaussian: which engine lines the scenario corpus and
sample games actually execute, by crate and over time. Coverage complements the
[CR ledger](16-scenarios.md) by showing code that never runs at all rather than rules that lack a
scenario. The tool is [`tools/coverage/coverage.py`](../../tools/coverage/coverage.py), the history
file is [`coverage.json`](spec/coverage.json), and the generated page is
[line coverage](../coverage.md).

## Rules designed here

None. This page homes no rule id; scenarios and the ledger are designed in
[16](16-scenarios.md), and terms are in the [glossary](../glossary.md).

## HLD

### Context

```mermaid
flowchart LR
  SC[("scenarios<br/>gx-ledger")] --> T["coverage tool"]
  GM[("sample games<br/>gx-bench")] --> T
  IN[("inputs.toml")] -.-> T
  T --> J[("coverage.json<br/>history rows")]
  J --> PG["coverage page<br/>and charts"]:::key
  T -.->|gitignored| L[("profdata, lcov,<br/>uncovered, HTML")]
  SV[("mutant survivors")] -.-> JN["coverage join"]
  L -.-> JN
```

Every corpus input is already a workspace binary, so measurement adds no parallel engine harness.
Heavy profile artefacts stay in gitignored build directories; only compact per-commit rows and the
generated page enter the repository.

### Flow: one instrumented build

```mermaid
flowchart TD
  B["instrumented build<br/>one binary set"] --> R1["run scenarios<br/>profraw"]
  B --> R2["run sample games<br/>profraw"]
  R1 --> M1[("scenarios.profdata")]
  R2 --> M2[("games.profdata")]
  M1 --> MA[("all.profdata")]
  M2 --> MA
  MA --> DEL["delete raw<br/>profraw files"]
  DEL --> EX[("lcov and<br/>summary.json")]
  EX --> RW["append row to<br/>coverage.json"]
  RW --> PG["write page<br/>and charts"]:::key
```

The design accumulates inputs, not profiles across commits, and re-measures lines on each build.
LLVM `profdata` files key their counters by per-function structural hashes from a single binary, so
`llvm-profdata merge` is valid only across runs of the exact same instrumented build; across commits
it either rejects mismatched hashes or silently drops functions.

Running every configured input against one instrumented build produces one `.profdata` per input and
one combined `all.profdata`. Exporting LCOV per input and for the union converts build-bound counters
into repo-relative source line sets that compare cleanly across commits.

### Decisions

<details>
<summary>Full numbers: decisions, 9 rows</summary>

| Decision | Chosen | Alternatives | Why |
|---|---|---|---|
| Accumulation unit | accumulate inputs in `inputs.toml`, re-measure lines per commit | merge `.profdata` across commits | LLVM profile hashes belong to one compiled binary; re-measuring on one build merges inputs cleanly and compares line sets over time. |
| Profile merge scope | `llvm-profdata merge` only within one build | cross-build merge | Guarantees every function hash matches the object binaries passed to `llvm-cov export`. |
| Tracked artefacts | `docs/hld/spec/coverage.json`, `docs/coverage.md`, `docs/img/coverage-*.svg` | commit `.profdata`, `.lcov` or HTML | Raw profiles, `.profdata`, `.lcov` and HTML are large and binary-bound; they are never committed. |
| Who writes history | the pins workflow alone | every feature pull request | One writer prevents merge conflicts on `coverage.json` and keeps feature diffs free of derived pins ([19](19-analytics.md)). |
| Row size budget | under 2 KB per row in `coverage.json` | store every file on every commit | One compact JSON line per commit keeps 1,000 rows under 2 MB while preserving per-input crate totals and the ten largest uncovered files. |
| Missing optional input | record `status: "skipped"` and continue | fail the whole run | Sample games need the pinned face release; recording a skip keeps local and partial runs honest without hiding missing coverage. |
| Ever covered and lost coverage | track per-line reach across commits (`ever`, `lost`) | current percent only | A crate total can stay flat while one branch stops running and another starts; `lost` catches regressions directly. |
| Coverage ratchet | report-only first, then ratchet on core crates | hard gate from day one | Collecting history first exposes normal noise from refactors and skipped inputs before enforcing a floor. |
| Mutant survivor join | join `cargo-mutants` survivors to uncovered lines | inspect survivors alone | Separates unexecuted code (needs a scenario or removal) from executed code whose assertions missed a mutation ([proving](../proving.md)). |

</details>

## LLD

### Where each file lives

Raw profiles, merged `.profdata`, LCOV exports, `uncovered.txt`, and HTML reports are local build
outputs under `target/coverage/` and are never committed. Only the input list, the compact history
rows, and the generated page and charts live in git.

<details>
<summary>Full numbers: file layout, 8 rows</summary>

| Path | Tracked | Written by | Contents |
|---|---|---|---|
| `tools/coverage/inputs.toml` | yes | humans | Ordered list of corpus inputs (`scenarios`, `games`, future inputs) |
| <code>target/<wbr>coverage/<wbr>&lt;commit&gt;/<wbr>raw/<wbr>*.profraw</code> | never | instrumented runs | Per-process raw LLVM counters; deleted immediately after merge |
| <code>target/<wbr>coverage/<wbr>&lt;commit&gt;/<wbr>*.profdata</code> | never | `coverage.py measure` | Sparse merged profiles per input plus `all.profdata` for one build |
| <code>target/<wbr>coverage/<wbr>&lt;commit&gt;/<wbr>*.lcov</code> | never | `coverage.py measure` | Line-hit exports filtered to `crates/*/src/**` |
| <code>target/<wbr>coverage/<wbr>&lt;commit&gt;/<wbr>uncovered.txt</code> and `html/` | never | `coverage.py report` | Local line ranges and `llvm-cov show` HTML for digging into misses |
| <code>target/<wbr>coverage/<wbr>&lt;commit&gt;/<wbr>lost.txt</code> and `ever.json.gz` | never | `coverage.py ever` | Lost line ranges and deterministic gzip line-key state (also a CI artifact) |
| `docs/hld/spec/coverage.json` | yes | pins workflow (`row`) | One compact row per measured commit (under 2 KB each) |
| `docs/coverage.md` and `docs/img/coverage-*.svg` | yes | pins workflow (`page`) | Public summary page, stat tiles, crate bars and trend chart |

</details>

### Ever covered, lost coverage and the ratchet

```mermaid
flowchart LR
  SM[("summary.json<br/>this commit")] --> CMP["compare line sets"]
  EV[("ever-covered<br/>line state")] --> CMP
  CMP --> OUT[("ever and lost<br/>counts")]
  OUT --> R{"ratchet mode?"}
  R -->|report first| REP["print lost lines<br/>and report"]:::key
  R -->|enforce later| FL["fail on new<br/>lost core lines"]
  SV[("mutants-survivors.tsv")] -.-> JN["join by file<br/>and line"]
  SM -.-> JN
```

**Ever covered** is the recent-history union of engine source lines under `crates/*/src/**`
executed on at least one measured commit. Because LLVM profiles cannot merge across builds,
`tools/coverage/ever.py` keys each covered line by
`sha1(path, trimmed line text, 0-based occurrence of that text in the file)[:12]` and stores the
state in a deterministic gzip JSON file (`{"schema": 1, "commit": ..., "keys": {path: {key: last_covered_commit}}}`)
under `target/coverage/` or a CI artifact, never in git. On each run, `coverage.py ever` drops
keys whose text vanished from the working tree (deleted, edited, or moved to another file; lines
moved within the same file keep their key), unions with currently covered lines, writes `lost.txt`
beside `uncovered.txt`, and puts `ever` and `lost` into `summary.json` so `row` carries them; when
no prior ever file is supplied, it restarts from the current set and sets `ever_restarted: true`,
which the page states.

**Lost coverage** counts ever-covered lines still present in the tree that have no hits now.
`coverage.py ratchet --base-ever FILE` compares the current measurement against lines covered at
base (`last_covered_commit == base["commit"]`), printing per-file lost line ranges while excusing
base-covered lines whose key vanished. Its mode comes from the repository variable
`GX_COVERAGE_RATCHET` (unset or `report` always exits 0; `fail` exits 1 when any file lost
coverage), staying report-only until the owner sets `GX_COVERAGE_RATCHET=fail`.

Joining production mutant survivors (`target/static-report/mutants-survivors.tsv`, from
[How a rule is proven](../proving.md)) against uncovered lines splits every survivor into two
buckets: an uncovered survivor means no scenario or sample game reached the branch at all, whereas a
covered survivor means the branch executed but no `[expect]` fact checked its effect.

### The 10-minute budget

Every workflow job carries a 10-minute cap ([23](23-merge-queue.md)), and coverage stays well inside it
without raising timeouts. Instrumented drivers build once in release mode with LTO disabled and 16
codegen units into a dedicated `target/coverage/build/` directory so build artefacts do not thrash
regular cargo builds; `gx-ledger --run-only` and fixed-seed `gx-bench --random-game` runs complete
in seconds.

Raw `.profraw` files are merged per input and deleted in the same step to keep disk use bounded.
Measurement runs in the pins workflow rather than on every pull request, while `coverage.py --check`
is a fast text comparison with no build.

### Workflows

| Workflow / job | Writes or checks | Cache / artifact |
|---|---|---|
| `.github/workflows/pins.yml` (`coverage`) | Runs `measure`, `report`, `ever`, `ratchet`, `row`, `page` on `main` (self-hosted, no secrets, `timeout-minutes: 10`, 540 s inner deadline). Uploads `coverage.patch` (`docs/hld/spec/coverage.json`, `docs/coverage.md`, `docs/img/coverage-*.svg`, checked by `tools/ci/pins.py --only-ours`) and hands it to `open` for the bot's single pull request. | Restores and saves `ever.json.gz` via `actions/cache` (key `coverage-ever-<sha>`, restore prefix `coverage-ever-`). Uploads `coverage-<sha>` (`*.lcov`, `summary.json`, `uncovered.txt`, `lost.txt`, `*.profdata`; `retention-days: 14`, never raw `.profraw` files) and `pins-patch-coverage` (`retention-days: 1`). |
| `.github/workflows/pages.yml` (`coverage`) | Runs `measure`, `row`, `page` in parallel with `measure` on `main`'s tree (same runner pool, `timeout-minutes: 10`, 540 s inner deadline). `pages` unpacks it when `coverage` succeeded so the site never lags; a failed `coverage` job never blocks publishing. | Uploads `live-coverage` (`live-coverage.tgz`; `retention-days: 1`). |
| `tools/gate.sh` (`static`) | Runs `coverage-page` (`coverage.py --check`), `coverage-tests` (`tools/coverage/test_*.py`), and `pins` (`tools/ci/pins.py`, which refuses feature pull requests that touch `docs/hld/spec/coverage.json`). | None. |

Repository variable `GX_COVERAGE_RATCHET` sets the ratchet mode in `pins.yml`: unset (or `report`)
stays report-only and always exits 0; after the report-only week, the owner sets
`GX_COVERAGE_RATCHET=fail` so lost coverage fails `pins.yml`'s `coverage` job without blocking
`open` from shipping other pin patches or blocking merges and site publishes.

### A row

Each entry in `docs/hld/spec/coverage.json` sits on one compact JSON line with sorted keys, ordered
by date then commit; writing a commit already present replaces its row in place.

```json
{"commit":"0123456789abcdef0123456789abcdef01234567","crates":{"gx-core":[3,4],"gx-state":[2,2]},"date":"2026-12-01T00:00:00Z","ever":null,"inputs":{"games":{"crates":{},"status":"skipped"},"scenarios":{"crates":{"gx-core":[3,4],"gx-state":[2,2]},"status":"ok"}},"lost":null,"top_uncovered":[["crates/gx-core/src/example.rs",3,4]]}
```

Crate counts are `[covered, total]` pairs, and `top_uncovered` keeps at most ten `[path, covered, total]`
entries ordered by uncovered lines descending then path ascending. When the ever-covered state
restarts without a prior ever file, the row also carries `"ever_restarted": true`. That compact
shape holds each row under 2 KB even when all workspace crates and inputs report.

### Commands

<details>
<summary>Full numbers: commands, 7 rows</summary>

| Command | Does |
|---|---|
| `python3 -I tools/coverage/coverage.py measure` | builds instrumented drivers once, runs inputs, merges profdata, deletes raw files, writes LCOV and `summary.json` |
| `python3 -I tools/coverage/coverage.py report` | writes `uncovered.txt` (and optional `--html`) from `all.lcov` |
| `python3 -I tools/coverage/coverage.py ever [--ever IN] [--ever-out OUT]` | updates the ever-covered gzip JSON, writes `lost.txt`, and populates `ever`/`lost` in `summary.json` |
| `python3 -I tools/coverage/coverage.py ratchet --base-ever FILE` | reports per-file lost lines against base (`GX_COVERAGE_RATCHET=report\|fail`, default `report`) |
| `python3 -I tools/coverage/coverage.py row --summary FILE` | appends or replaces one compact row in `docs/hld/spec/coverage.json` |
| `python3 -I tools/coverage/coverage.py page` | generates `docs/coverage.md` and `docs/img/coverage-*.svg` from `coverage.json` |
| `python3 -I tools/coverage/coverage.py --check` | exits 1 when `coverage.json`, `docs/coverage.md` or a chart differs from generated output |

</details>

## How the reference engines do it

Not applicable: this page designs line-coverage measurement of gaussian itself.

## Scenarios

None. The tool is tested by `tools/coverage/test_coverage.py` (inputs, LCOV parsing, ranges, skip
handling), `tools/coverage/test_ever.py` (line keys, moves, edits, deletes, lost ranges, restart
path, report/fail ratchet modes), and `tools/coverage/test_page.py` (history rows, size budget,
empty and multi-row pages, `--check`).

## References

- [16 scenarios and the CR ledger](16-scenarios.md): scenario corpus and ledger derivation.
- [19 analytics](19-analytics.md): one-writer history files and derived-pin rules.
- [23 merge queue](23-merge-queue.md): the 10-minute job budget and gate structure.
- [Line coverage](../coverage.md): the generated public page.
- [How a rule is proven](../proving.md): red-first checks and production mutant sweeps.
