---
name: worker-workflows
description: The contracts of each kind of worker job - build, fix from review, review triage, merge hand-back to the author, brief writing, publish round, read-only audit - with inputs, outputs, what the worker may not do, and the steps. Use when starting a worker of that kind, or when you are one and need to know what "done" means.
---

# Worker workflows

Every job is a contract: what the worker is given, what it hands back, and what it may not do. The orchestrator checks the output against the contract before it lands or routes anything.

```mermaid
flowchart LR
  RV[("review")] --> TR["triage"]
  TR --> FX["fix"]
  BL[("backlog")] --> BW["brief writing"]
  BW --> BD["build"]
  BD & FX --> LD{"lands cleanly?"}
  LD -->|no, logic| MH["merge hand-back"]:::key
  MH --> LD
  LD -->|yes| AU["audit at wave end"]
  AU --> RV
```

<!-- main-table -->
<details>
<summary>Full numbers: worker-workflows table, 7 rows</summary>

| Workflow | Given | Hands back | May not | Template |
|---|---|---|---|---|
| build | a brief with the design decided, a worktree on main (or a recorded base) | uncommitted code, tests, scenarios and mutants; handoff; final message | run version control; edit unowned files; make a design call silently | [brief-builder](../worker-briefs/templates/brief-builder.md) |
| fix from review | finding rows with suspect, repro and decided fix | per finding: fixed (with the failing-then-passing test), already fixed, or wrong (with proof) | fix a symptom where the root is named; skip the failing test first | [brief-fixer](../worker-briefs/templates/brief-fixer.md), [brief-perf](../worker-briefs/templates/brief-perf.md) |
| review triage | a review file, what merged since, what is in flight, the lanes | a triage table and fix briefs grouped by lane | edit the repo; keep a severity it did not re-judge | [brief-review-triage](../worker-briefs/templates/brief-review-triage.md) |
| merge hand-back | its own branch mid-rebase with conflict markers, main's handoffs | conflicts resolved keeping both intents, gate PASS, a handoff section | run version control (the orchestrator continues the rebase) | [brief-merge-handback](../worker-briefs/templates/brief-merge-handback.md) |
| brief writing | ranked backlog items, the lanes, running briefs | one ready brief per item, collision-checked, tier named | leave a design call to the builder | [brief-brief-writer](../worker-briefs/templates/brief-brief-writer.md) |
| publish round | a fresh worktree on main, the merged list, the commit | roadmap, analytics row, bench findings, screenshots looked at | edit the baseline or a generated page by hand | [brief-docs](../worker-briefs/templates/brief-docs.md) |
| read-only audit | a read-only worktree at a commit, the scope, the cost clause | a verdict, findings table, cost table | edit files, run version control, name itself | [brief-audit](../worker-briefs/templates/brief-audit.md) |

</details>

## Build

1. Measure first (census, bench, ledger) and record it.
2. Follow the numbered steps in order; a step the code makes impossible is a departure: do the closest thing that keeps the intent and report it.
3. Failing test first for each behaviour; a scenario and a mutant for each rule id.
4. Measure again; finish with the gate; write the handoff and final message.

## Fix from review

Re-check each finding against the worktree before fixing: main has moved since the review. Then test, see it fail, fix at the root, see it pass. A suggested fix that is wrong or costly is replaced by a better one, with the reason. Blockers first.

## Review triage

| Class | Meaning | What follows |
|---|---|---|
| FIXED | a merged change fixed it | name the pull request and the test that shows it |
| HELD | an in-flight branch fixes it | name the branch; re-check when it lands |
| WRONG | the finding is mistaken | show it: the code path, a test, the rule id |
| OPEN | real and unowned | goes into a fix brief, grouped by files |
| BACKLOG | real, not worth fixing now | why, and what would make it urgent |

Severity is re-judged by reachability: a blocker is reachable now by a real game or a public surface; a defect reachable only through an unbuilt feature drops a level. Every row names the path that reaches it.

## Merge hand-back

The orchestrator resolves lists and generated files itself ([landing-train](../landing-train/SKILL.md)); conflicts in view or control internals, or any logic, go back to the branch's author, who knows what its code meant. The author resolves the markers in place, keeps both intents, runs tests and gate, and appends "Merge onto <sha>" to its handoff. The orchestrator then stages the files, continues the rebase, and runs prep.

## Brief writing

A brief writer reads the code each item touches and decides the design; the builder only builds. Each brief passes the collision check against the running ones, names its tier and what it waits on.

## Publish round

See [publish-round](../publish-round/SKILL.md). The worker changes only published pages and data through their generators; numbers come from the optimised build, tagged by commit; every changed page is screenshot and looked at.

## Read-only audit

The orchestrator's own hand merges are read first: nobody else reviewed them. Then new rules code, the invariants with the command run for each, public surfaces, and whether the gate can be passed while regressing. The cost clause is part of every audit ([wave-end](../wave-end/SKILL.md)).
