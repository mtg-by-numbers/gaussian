---
name: wave-end
description: Close a wave of merged work - run an external review of main and a read-only audit with the cost clause, route their findings, list the additive protected changes for the owner, publish the reports, and update the state file and journal. Use when a wave's planned items have merged, or when many pull requests have landed since the last review.
---

# Wave end

A wave is a batch of lanes started together. When it has merged, main gets two independent reads before the next wave builds on it: an external review and a read-only audit. Findings never block merges already made; they become fix-forward work.

```mermaid
flowchart LR
  M["wave merged"] --> X["external review"]
  M --> A["read-only audit"]
  X & A --> T["triage"]:::key
  T --> F["fix briefs"]
  T --> BL[("backlog")]
  M --> PL["protected list"]
  PL --> O{"owner"}
  T --> J[("state, journal")]
```

## The steps

<!-- main-table -->
<details>
<summary>Full numbers: wave-end table, 6 rows</summary>

| Step | Contract |
|---|---|
| 1 external review | a reviewer from a different lineage than the workers reads main at a fixed commit, read-only. Input: a detached worktree at that commit with public files only (no orchestrator directory). Output: one Markdown table (id, severity, file:line, finding, evidence, suggested fix) and a verdict. It may not edit, run version control, or see private notes. Carries the cost clause. |
| 2 read-only audit | a worker on the [audit brief](../worker-briefs/templates/brief-audit.md) reads the same commit: the orchestrator's hand merges first, then new rules code, then cost, then docs. Same output shape; same cost clause. |
| 3 triage | one worker classifies every finding against main as it is now ([worker-workflows](../worker-workflows/SKILL.md), "Review triage") and writes the fix briefs, blockers first |
| 4 protected list | every protected-path change merged this wave, split into the pre-approved additive class and the rest ([invariants](../invariants/SKILL.md)); send the list to the owner, one question for anything outside the class |
| 5 publish | the review and the audit are written to `docs/history/reports/` (neutral names, no reviewer identity), each with a row in the index in `docs/history/README.md`; `docs/reports/` keeps current measurements only; the next [publish round](../publish-round/SKILL.md) updates the roadmap |
| 6 record | a journal row per routing decision; the state file's "Next work" lists the fix briefs in order |

</details>

Review often: also at each wave's start for the pull requests that opened it, and whenever the owner asks. A blocker stops new work that builds on the interface it names until its fix lands.

## The cost clause (in every review and audit brief)

> Fixes will add cost; look for ways to recover it structurally. Run the bench against the committed baseline. For every path changed since the last audit that runs per event, per batch, per decision or per slot: say what it costs now (bench row and top symbol) and where a fix's cost can be recovered; above all name the structural change that removes the work (incremental instead of rescanning; a view that refreshes only on facts it reads; a fact kept by the fold that changes it; shared instead of copied state; a check done once when its input changes). Rank by instructions saved and say which need a layout or spec change. Report them as their own table: id, path that pays, bench, cost now, structural alternative, what it touches.

And in every fix brief: "measure before and after; if your fix adds more than the gate's tolerance to a bench row, say how the cost could be removed structurally, even if you do not build it." The tolerance is read, not remembered ([measurements](../measurements/SKILL.md)).

## An external review, as a contract

Any reviewer that can read files and write one report will do; this skill names none.

| Part | Contract |
|---|---|
| input | a commit (or a pull request's head), a read-only checkout of it, the review questions, the cost clause |
| output | `REVIEW-<target>.md` in the orchestrator's directory: verdict (`READY`, `FIX FIRST`), findings table, cost table |
| may not | edit files, run version control, run network services, read the orchestrator's notes, name itself in the report |
| runs | in its own lane, one review at a time per reviewer; it never blocks a merge |

## The protected-change list

One line per change: path, what changed, the pull request, and its class. The additive class (spending reserve bytes, appending an event kind or an IR variant at the end) is pre-approved and listed for the record; anything else waits for the owner's answer and is named in "Open with the owner".
