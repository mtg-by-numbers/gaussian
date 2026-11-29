# Building it with agents

gaussian's first 29 pull requests merged in one day, written by an agent
pipeline: one orchestrating session plans, briefs, reviews and merges; worker
agents write the code and docs. This article shows how the rollout runs and what
broke along the way, with the fix for each.

Sources: the merged PRs ([#200 to #229](https://github.com/mtg-by-numbers/gaussian/pulls?q=is%3Apr+is%3Amerged)),
their bodies and handoffs, the [review reports](../reports/README.md), and the
decision journal kept beside the build. The journal is a working file, not
published; its numbers are restated here with the PR each one led to.

## The loop

```mermaid
flowchart LR
  PL["plan:<br/>waves, owners"] --> BR["briefs"]
  BR --> AG["agents in<br/>worktrees"]
  AG --> HO[("handoffs")]
  AG --> PR["PR"]
  PR --> GT{"gate PASS?"}
  GT -->|no| AG
  GT -->|yes| AM["auto-merge"]
  AM --> RV["independent review"]
  RV --> FF["fix-forward PRs"]
  FF --> PL
  PL --> JR[("decision journal")]
```

<details>
<summary>Full numbers: the loop, 9 rows</summary>

| Piece | Rule |
|---|---|
| wave | parallel agents on **disjoint files**: one crate, frame family or view each |
| brief | self-contained: goal, files to read, files owned, done-when, the doc rules |
| handoff | a file per agent: what landed, gate result, ledger count before and after, what is left |
| gate | `tools/gate.sh` on the PR's final tree; branch protection requires it, strict |
| merge | squash auto-merge once the gate is green |
| review | an independent reviewer from a different model family, after each wave and per PR |
| fix-forward | findings become new PRs; reviews do not block merges |
| journal | every judgment call: when, call, why, "revisit if", status |
| signing | agents sign with a self-generated id such as `gx-a7f3`, never a model name |

</details>

Rules from [AGENTS.md](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/AGENTS.md); each
PR body ends with its agent's id.

## The waves

```mermaid
gantt
  title Merges on 2026-11-29, UTC
  dateFormat HH:mm
  axisFormat %H:%M
  section G0
  workspace and gate :g0, 05:30, 8m
  section Wave 1
  state, alloc, scenario :w1, 05:50, 6m
  section Wave 2
  emit, log, op table, fixes :w2, 06:53, 38m
  section Wave 3
  view, control, exec, gate :w3, 07:44, 10m
  section Wave 3b and 4
  frames, blob, act, fixes :w4, 08:03, 28m
```

| Wave | PRs | What landed |
|---|---|---|
| G0 | #200 to #203 | workspace, crates, generators, the gate; toolchain pin; one test target per file |
| 1 | #204 to #207 | `gx-state` events, rng, journal records, store, `ObjRef`, zones; `gx-alloc`; `gx-scenario` and the ledger |
| 2 | #208 to #215 | `gx-log` ring and chain hash; `emit`, batches, rollback; the op catalogue; docs write-back; the control-stack door |
| 3 | #216 to #221 | `derive` and `sba_cand`; name and format tables; the control stack, `step`, `apply`, `legal`; `exec`; ledger v2; the static gate |
| 3b, 4 | #222 to #229 | `Turn`, `Step`, `Priority`, `Choose`; the blob codec; `act` and the `Replace` frame; review fixes; CI fix |

Merge times from `gh pr list -R mtg-by-numbers/gaussian --state merged`.

```mermaid
xychart-beta
  title "Merged PRs per wave"
  x-axis ["G0", "Wave 1", "Wave 2", "Wave 3", "Wave 3b and 4"]
  y-axis "PRs" 0 --> 10
  bar [4, 4, 8, 6, 7]
```

#228 (the scenario engine with a mutation check) was open at the time of writing.

## The ledger as the progress bar

```mermaid
xychart-beta
  title "CR ledger follows on main"
  x-axis ["after #206", "after #219", "after #229"]
  y-axis "CR ids" 0 --> 16
  line [0, 3, 13]
```

Each brief tells its agent to write scenarios for the CR sections its code covers
and to report the ledger count before and after (article 07). Most wave-2 and
wave-3 handoffs report "3 before, 3 after": they built machinery no scenario could
reach yet.

## Reviews and what they found

<details>
<summary>Full numbers: reviews and what they found, 8 rows</summary>

| Review | Scope | Blocker | Fix-soon | Later | Nit | Fixed in |
|---|---|---:|---:|---:|---:|---|
| wave-2 audit | main after #212 | 1 | 11 | 8 | 2 | [#215](https://github.com/mtg-by-numbers/gaussian/pull/215) |
| review of main | main during wave 3 | 6 | 10 | 4 | 1 | [#225](https://github.com/mtg-by-numbers/gaussian/pull/225) |
| PR review | #216 | 2 | 5 | 2 | 1 | queued (layer agent) |
| PR review | #217 | 3 | 7 | 2 | 1 | [#223](https://github.com/mtg-by-numbers/gaussian/pull/223) |
| PR review | #218 | 5 | 5 | 3 | 1 | queued |
| PR review | #219 | 9 | 11 | 3 | 3 | [#228](https://github.com/mtg-by-numbers/gaussian/pull/228) (scenario half) |
| PR review | #220 | 2 | 6 | 2 | 1 | queued |
| wave-3 audit | main after #220 | 2 | 7 | 5 | 1 | split across fix agents |

</details>

Counts are finding rows by severity in each report. "Queued" means a fix agent
was briefed but had not landed at the pin.

```mermaid
xychart-beta
  title "Blockers per review"
  x-axis ["audit w2", "main", "#216", "#217", "#218", "#219", "#220", "audit w3"]
  y-axis "blockers" 0 --> 10
  bar [1, 6, 2, 3, 5, 9, 2, 2]
```

```mermaid
xychart-beta
  title "All findings per review"
  x-axis ["audit w2", "main", "#216", "#217", "#218", "#219", "#220", "audit w3"]
  y-axis "findings" 0 --> 30
  bar [22, 21, 10, 13, 14, 26, 11, 15]
```

| Kind of blocker | Example | Why it mattered |
|---|---|---|
| a missing door | `emit` had no way to write frames, and rollback left frame bytes | the control stack could not be built on it |
| replay drift | replay skipped `emit`, so it could not replay what `emit` records | logs would not round-trip |
| a lying test | a scenario passed without proving its rule | the ledger would count it |
| interface gaps | `step` and `apply` took no random source, views or working memory | every later frame would change their signatures |
| arithmetic | amounts had no sign rule; one op wrapped | negative damage or draws |

## Fix-forward, not hold

```mermaid
flowchart TB
  R["review finds<br/>a blocker"] --> Q{"in an interface<br/>the next wave calls?"}
  Q -->|yes| S["stop agents on<br/>that interface"]
  Q -->|no| G["next wave starts"]
  S --> F["fix agent"]
  G --> F
  F --> L["fix lands"]
  L --> RS["resume held agents"]
```

The first audit said "not ready" and the whole next wave waited for one fix. After
that, reviews stopped blocking merges: a blocker holds only the agents that build
on the broken interface. The random-source and views gap held the cast, trigger
and SBA-frame agents; the layer and turn agents kept going.

## What broke, and what fixed it

<details>
<summary>Full numbers: what broke, and what fixed it, 10 rows</summary>

| Incident | Effect | Fix |
|---|---|---|
| strict branch protection: every merge stales the other PRs' gate results | PRs waited on gates for trees that no longer existed | the landing loop rebases every open PR before polling, and waits 45 s after each push |
| out-of-order merges | a PR merged ahead of its dependency's rebase | the same loop; merge order written into the plan |
| three agents in `derive` and `emit` at once | about 640 lines of conflicts between two designs | a fixed landing order, then a briefed integrator agent that edits files while the orchestrator drives git |
| the report job (coverage, mutants) ran on every PR | it held both self-hosted runners; gates queued behind report-only work | [#226](https://github.com/mtg-by-numbers/gaussian/pull/226): report runs on main only, one run at a time |
| a test race in the allocator pool tests | random red gates on every PR | [#208](https://github.com/mtg-by-numbers/gaussian/pull/208): serialize the pool tests |
| a spec claim stronger than the math | "one changed row always changes the hash" is false for 128 bits into 64 | corrected to one changed 8-byte word in #209 (article 05) |
| two agents picked the same self-generated id | a confusing PR trail | ids kept; uniqueness to be enforced when claims and leases arrive |
| agents near their context limit | a resumed agent restarts at full context | wrap up with a handoff; unfinished items go to a new, re-briefed agent |
| code written before the static gate | 165 baseline items at the pin | the ratchet admits it once; no PR may add a line (article 07) |
| the store's first layout was `packed(4)` because doc totals were not multiples of 8 | unaligned hot fields | docs gained named padding rows; the store became `align(64)` ([#210](https://github.com/mtg-by-numbers/gaussian/pull/210)) |

</details>

## What the journal is for

| Column | Why it exists |
|---|---|
| call | the decision, in one line |
| why | the reason, so a reviewer can disagree with the reason, not the outcome |
| revisit if | the condition that would make the call wrong |
| status | `open` for calls worth a maintainer's look, `settled` otherwise |

The journal held 58 rows by the end of the day. Examples: accept the store's
temporary packed layout, admit the ratchet baseline once, size slots from a
worst-case four-seat Commander board, and land a fix in the orchestrator itself
when it is one file and blocks every PR.
