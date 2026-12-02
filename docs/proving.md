# How a rule is proven

A rule counts as `follows` in the [CR ledger](compliance.md) only when a passing scenario cites it and
a deliberately wrong engine breaks that scenario on an `[expect]` fact. That harness mutant proves the
scenario is wired to the rule, not that it tested the production change. This page sets out the proof
model and tracks how strong new proofs are, from red-first checks, claim-scoped mutants and production sweeps.

```mermaid
flowchart LR
  CH["engine change"] --> SC[("new scenarios")]
  SC --> RF{"red on base?"}
  RF -->|expect fail| RED["red"]
  RF -->|cannot run| ABS["absent"]
  RF -->|passes| VAC["vacuous"]
  SC --> HM{"harness mutant<br/>kills it?"}
  HM -->|rule-wide or scoped| LED["ledger: follows"]:::key
  HM -->|no| NP["not proven"]
  CH -.-> PM["production mutant sweep"]:::engine
  PM -.-> SV[("survivors report")]
```

Red-first history (`docs/hld/spec/strength.json`): no data yet. The pins bot appends rows as merges
land, and the Pages publish job regenerates this page and its chart.

<div class="stats cols3"><a class="stat" href="#the-red-first-proof"><span class="stat-q">Red-first rate</span><span class="stat-v">no data yet</span><span class="stat-u">last 7 days</span><span class="stat-c">waiting on strength.json</span></a><a class="stat" href="#the-red-first-proof"><span class="stat-q">Vacuous rate</span><span class="stat-v">no data yet</span><span class="stat-u">new scenarios</span><span class="stat-c">pass without the change</span></a><a class="stat" href="#the-red-first-proof"><span class="stat-q">Happy-path-only rate</span><span class="stat-v">no data yet</span><span class="stat-u">new scenarios</span><span class="stat-c">fail only because base cannot run them</span></a><a class="stat" href="#the-production-sweep"><span class="stat-q">Production mutants</span><span class="stat-v">no data yet</span><span class="stat-u">latest sweep</span><span class="stat-c">waiting on mutants-survivors.tsv</span></a><a class="stat" href="#claim-scoped-mutants"><span class="stat-q">Scoped mutant rows</span><span class="stat-v">1</span><span class="stat-u">claim-scoped rows</span><span class="stat-c">of 721 harness mutants (720 rule-wide)</span></a><a class="stat" href="#what-proven-means-today"><span class="stat-q">Scenarios in corpus</span><span class="stat-v">802</span><span class="stat-u">scenarios in corpus</span><span class="stat-c">720 rule-wide, 1 scoped mutants</span></a></div>

## Strength over time

Weekly rates computed from `docs/hld/spec/strength.json` over behaviour-changing merges (merges that
touch both production crates and scenario files). No wall clock is read: the seven-day tiles above are
anchored to the latest recorded merge date.

![Weekly proof strength rates](img/proving-trend.svg)

Per-merge red-first history: no data yet.

## What proven means today

The ledger's status rule ([16-scenarios](hld/16-scenarios.md#decisions)) marks a CR id `follows` only
when at least one passing scenario cites it, none fails, multiplayer ids have a four-seat pass, and
`prove_by` in `gx-scenario` sees a harness mutant make the scenario fail on an `[expect]` fact.

A refusal, a setup error, a spent budget, an open decision or a panic credits nothing; a passing
scenario with no expectation-failing mutant counts as `dry`. For the scenario format, ledger statuses
and static gate, see [Proving the rules](blog/07-proving-the-rules.md).

## Why that is not enough

A harness mutant (`CoreEngine::mutant`) edits operands, setup or store state around `exec` and
`control` inside the test runner; it never alters the production line that implements the rule. A
scenario can therefore kill its harness mutant while passing unchanged on the base engine, or while
failing on base only because the old engine cannot parse or set up the case.

Closing that gap needs two checks that act on the real engine: the red-first proof against the base
engine, and a production mutant sweep over the Rust crates.

## The red-first proof

For a merge that edits both production crates and `scenarios/`, `tools/ci/redfirst.py` reverts the
changed production files to base in a scratch worktree, builds `gx-ledger`, and runs the new or
changed scenarios on the base engine.

| Class | Outcome on base | Meaning |
|---|---|---|
| `red` | fails on an `[expect]` fact | the scenario exercises and guards the production change |
| `absent` | setup, refusal, `not-impl`, `invalid`, `panic` or `dry` | happy-path-only: the old engine could not run the scenario |
| `vacuous` | passes on base | the scenario did not need the production change |
| `unrevertable` | `gx-ledger` failed to build | production and harness changed a shared interface |

A merge counts as red-first when at least one of its new scenarios is `red`. Vacuous rate is the share
of new scenarios that pass on base; happy-path-only rate is the share that land in `absent`.

## Claim-scoped mutants

A rule-wide mutant row (`ALL`) must kill every passing scenario citing any of its CR ids. When one
rule id covers several independent guards, a one-guard mutant leaves sibling scenarios passing and
cannot be registered rule-wide.

A claim-scoped row (`SCOPED`) names the scenario stems it targets: it must kill each named scenario on
an `[expect]` fact and credits only those scenarios for the ids they cite. That lets every guard earn
a mutant without breaking unrelated cases under the same rule id.

## The production sweep

Production mutants mutate the engine's own Rust source (via `cargo-mutants` in `tools/static/report.sh`)
and run the test suite to find lines whose deletion or inversion no test catches. Each survivor marks a
real engine branch that neither unit tests nor scenarios guard.

Latest production mutant sweep: no data yet.

## Keeping it current

Derived numbers are never edited by hand ([analytics](hld/19-analytics.md)). The pins bot appends
red-first rows to `docs/hld/spec/strength.json`, and the Pages publish job regenerates this page and
its chart.

```sh
python3 -I tools/analytics/proving.py page                 # write this page and its chart
python3 -I tools/analytics/proving.py --check              # exit 1 when page or chart is stale
python3 -I tools/analytics/proving.py append --row ROW.json  # add one redfirst.py row to strength.json
```
