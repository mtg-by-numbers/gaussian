# Proving the rules

gaussian claims a rule only when a scenario shows the engine doing it. Each CR
rule id has one home in the design docs, a status in the **CR ledger**, and that
status is computed from scenario results, never written by hand. Around it sits
a static gate that fails hard violations and ratchets the rest.

Sources: [16-scenarios.md](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/16-scenarios.md)
(**16**), [AGENTS.md](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/AGENTS.md)
(the gate), and the PRs named below.

## Scenarios are data

<figure class="strip"><ol>
<li><b>A rule source</b><span>CR example, ruling, corpus import or fuzz repro</span></li>
<li><b>A .scn file</b><span>must parse and check before it runs</span></li>
<li><b>Run on the engine</b><span>pass, fail or dry</span></li>
<li class="hi"><b>A ledger row</b><span>follows: the gate keeps it; otherwise a ticket</span></li>
</ol><figcaption>A scenario is a data file: written from a rule source, run on the engine, recorded as one ledger row.</figcaption></figure>

<details>
<summary>Full numbers: scenarios are data, 6 rows</summary>

| Decision | Chosen | Why |
|---|---|---|
| case form | one plain-text file per scenario, `scenarios/<group>/<name>.scn` | diffable, countable; the ledger reads citations without compiling |
| sections | `[setup]` once, then `[actions]` and `[expect]` in any order | facts checked between actions prove order |
| object names | handles `@name` bound in setup | `stale @h` proves CR 400.7 |
| random results | `tape` statements | a tape survives a generator change and an import; a seed does not |
| rule-level actions | `op NAME args` runs one op | proves a rule before any card that uses it compiles |
| time limit | a deterministic transition `budget` (default 10,000) | the runner reads no clock |

</details>

Source: 16 [Decisions](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/16-scenarios.md#decisions).
This is gorge's lesson about scripted starts ([Lessons from gorge and dirac](01-gorge-lessons.md)): a fixed setup and tape
reach the rule every time; a random game may never get there.

## The ledger and its status rule

| Status | Meaning |
|---|---|
| `follows` | at least one passing scenario cites it, none fails, and a four-seat pass exists if multiplayer-sensitive |
| `not-impl` | no proof yet |
| `deferred` | in a group with a landing plan (D23); nothing is out of scope |
| `n/a` | a definition, not a behaviour |
| `dry` (an outcome) | the engine did not execute it; never counts as a pass |

The first ledger run (#206, dry engine) covered 3,311 ids: 2,762 `not-impl`,
331 `deferred`, 218 `n/a`, 0 `follows`. Source: the gx-scenario agent's handoff.

## `follows` over time

| PR | Merged (UTC) | `follows` | Added |
|---|---|---:|---|
| [#206](https://github.com/mtg-by-numbers/gaussian/pull/206) | 11-29 05:54 | 0 | the dry runner and ledger |
| [#219](https://github.com/mtg-by-numbers/gaussian/pull/219) | 11-29 07:50 | 3 | 400.7, 119.5, 119.3: scenarios run on `exec` |
| [#229](https://github.com/mtg-by-numbers/gaussian/pull/229) | 11-29 08:30 | 13 | `act`, the four-phase batch, the `Replace` frame |
| [#228](https://github.com/mtg-by-numbers/gaussian/pull/228) (open) | | +2 on its own tree | 121.1, 400.3 |

Counts are the `gx-ledger` lines in each PR's handoff and body. The count is
small on purpose: a rule follows only when a real transition proves it. Early
`follows` came from op-driven runs over `gx-state`, before frames existed; the
same scenarios re-run unchanged now that frames do.

## Mutation checks

A passing scenario must prove its rule, so a broken engine must fail it.

The three mutants are the ones #228 adds; a corpus test asserts that every passing
scenario citing the broken rule fails on it. It also fixes reviewer findings that
let scenarios pass without proving their rule (an earlier failure masked by a
later not-impl, a number standing for an object).

## The static gate

`tools/gate.sh` is the one gate: CI runs the same script, and a PR merges only on
`gate: PASS`.

| Tier | Steps | On a violation |
|---|---|---|
| hard | `shell` (pinned shellcheck), `python`, `no-alloc` (no `alloc` or `std` in core `src/`), `deny` (licences, crates.io only, allowlist), `no-std` (core builds for `x86_64-unknown-none`), `doctests`, `static-fixtures` | fails |
| ratchet | clippy complexity, core panic lints, files over 800 lines, unused dependencies, unused Python imports | fails on a **new** violation |
| report | coverage, cargo-mutants over changed code, advisories | never fails; main only |

The report tier's mutation run copies the source tree to build it, and that copy goes under `target/`
on disk, never into `/tmp` (RAM on the CI hosts). The script sweeps copies a cancelled run left behind
at the start of each run and removes its own on exit or SIGTERM.

<figure class="bars">
<div class="bar hi"><span>indexing_slicing</span><span class="t"><i style="--v:1.000"></i><b>129</b></span></div>
<div class="bar"><span>machete</span><span class="t"><i style="--v:0.163"></i><b>21</b></span></div>
<div class="bar"><span>too_many_lines</span><span class="t"><i style="--v:0.047"></i><b>6</b></span></div>
<div class="bar"><span>cognitive</span><span class="t"><i style="--v:0.031"></i><b>4</b></span></div>
<div class="bar"><span>file-length</span><span class="t"><i style="--v:0.031"></i><b>4</b></span></div>
<div class="bar"><span>too_many_args</span><span class="t"><i style="--v:0.008"></i><b>1</b></span></div>
<figcaption>129 of the baseline's 165 items are one lint, indexing_slicing; no PR may add a line.</figcaption></figure>

Counts are lines of [`tools/static/baseline/ratchet.txt`](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/tools/static/baseline/ratchet.txt)
at the pin, 165 items. The baseline admitted the debt of code written before the
gate (#221); no PR may add a line, and a line the code no longer has must go.

| Check | Holds | Where |
|---|---|---|
| one home per rule id | every CR id appears in exactly one rule map | `tools/spike/check.py` |
| docs and code agree | layouts and event kinds are generated from `docs/hld/layouts/` and `docs/hld/spec/` | `tools/gen/` |
| no unsigned allocation | every test binary installs the checking allocator | `gx_alloc::install!()` |
| views are exact | under `verify`, every view is recomputed and compared | `gx-core::verify` |
