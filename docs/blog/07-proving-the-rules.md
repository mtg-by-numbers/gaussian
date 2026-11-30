# Proving the rules

gaussian claims a rule only when a scenario shows the engine doing it. Each CR
rule id has one home in the design docs, a status in the **CR ledger**, and that
status is computed from scenario results, never written by hand. Around it sits
a static gate that fails hard violations and ratchets the rest.

Sources: [16-scenarios.md](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/16-scenarios.md)
(**16**), [AGENTS.md](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/AGENTS.md)
(the gate), and the PRs named below.

## Scenarios are data

```mermaid
flowchart TD
  subgraph sources[sources]
    EX["CR example"]
    RU["ruling"]
    IM["corpus import"]
    FZ["fuzz repro"]
  end
  EX & RU & IM & FZ --> W["write .scn file"]
  W --> P{"parses and<br/>checks?"}
  P -->|no| W
  P -->|yes| R["run on engine"]
  R --> O{outcome}
  O -->|"pass, fail, dry"| L[("ledger row")]
  L --> ST{"follows?"}
  ST -->|no| T["ticket"]
  ST -->|yes| G["gate keeps it"]
  T --> W
```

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

```mermaid
flowchart LR
  ID[("CR id")] --> S{"a passing<br/>scenario cites it?"}
  S -->|no| NI["not-impl"]
  S -->|yes| F{"any citing<br/>scenario fails?"}
  F -->|yes| NI
  F -->|no| M{"multiplayer-<br/>sensitive?"}
  M -->|no| FO["follows"]
  M -->|yes| Q{"four-seat pass?"}
  Q -->|yes| FO
  Q -->|no| NI
```

| Status | Meaning |
|---|---|
| `follows` | at least one passing scenario cites it, none fails, and a four-seat pass exists if multiplayer-sensitive |
| `not-impl` | no proof yet |
| `deferred` | in a group with a landing plan (D23); nothing is out of scope |
| `n/a` | a definition, not a behaviour |
| `dry` (an outcome) | the engine did not execute it; never counts as a pass |

```mermaid
xychart-beta
  title "CR ids by ledger status at the first run"
  x-axis ["not-impl", "deferred", "n/a", "follows"]
  y-axis "CR ids" 0 --> 3000
  bar [2762, 331, 218, 0]
```

The first ledger run (#206, dry engine) covered 3,311 ids: 2,762 `not-impl`,
331 `deferred`, 218 `n/a`, 0 `follows`. Source: the gx-scenario agent's handoff.

## `follows` over time

```mermaid
xychart-beta
  title "Ledger follows on main, by PR"
  x-axis ["#206", "#219", "#229"]
  y-axis "CR ids" 0 --> 16
  line [0, 3, 13]
```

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

```mermaid
flowchart LR
  E["engine"] --> M1["mutant: life on<br/>wrong seat"]
  E --> M2["mutant: move keeps<br/>old object"]
  E --> M3["mutant: draw<br/>from bottom"]
  M1 & M2 & M3 --> R["run citing<br/>scenarios"]
  R --> C{"every one fails?"}
  C -->|no| BAD[["scenario proves nothing"]]
  C -->|yes| OK["claim stands"]
```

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

```mermaid
flowchart LR
  V["violation"] --> B{"in baseline?"}
  B -->|no| F[["gate fails"]]
  B -->|yes| OK["passes"]
  BL[("baseline line")] --> G{"code still has it?"}
  G -->|no| SR["stale, remove me"]
```

```mermaid
xychart-beta
  title "Ratchet baseline at the pin, by check"
  x-axis ["indexing_slicing", "machete", "too_many_lines", "cognitive", "file-length", "too_many_args"]
  y-axis "items" 0 --> 140
  bar [129, 21, 6, 4, 4, 1]
```

Counts are lines of [`tools/static/baseline/ratchet.txt`](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/tools/static/baseline/ratchet.txt)
at the pin, 165 items. The baseline admitted the debt of code written before the
gate (#221); no PR may add a line, and a line the code no longer has must go.

| Check | Holds | Where |
|---|---|---|
| one home per rule id | every CR id appears in exactly one rule map | `tools/spike/check.py` |
| docs and code agree | layouts and event kinds are generated from `docs/hld/layouts/` and `docs/hld/spec/` | `tools/gen/` |
| no unsigned allocation | every test binary installs the checking allocator | `gx_alloc::install!()` |
| views are exact | under `verify`, every view is recomputed and compared | `gx-core::verify` |
