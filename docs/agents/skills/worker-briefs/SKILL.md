---
name: worker-briefs
description: Write a self-contained brief for a worker from the fill-in templates beside this file, choose the worker's capability tier, and know the rules every worker follows (no version control, owned files only, work left uncommitted, an internal signing id, departures reported). Use whenever you start a worker, and read it if you are one.
---

# Worker briefs

A brief is the only context a worker gets. It carries the design already decided, so the worker builds rather than chooses. Fill a template, check it, start the worker, wait for its final message and handoff.

```mermaid
flowchart LR
  T[("templates/")] --> F["fill placeholders"]
  F --> C{{"collide.py"}}
  C --> S["start worker"]:::key
  S --> H[("handoff")]
  S --> FM["final message"]
  H --> O["orchestrator routes"]
```

## Templates

Placeholders are `{UPPER_CASE}`; delete a section only where the template says it is optional. Every brief points at [house-rules](templates/house-rules.md) instead of repeating it.

<!-- main-table -->
<details>
<summary>Full numbers: worker-briefs table, 11 rows</summary>

| Template | For |
|---|---|
| [brief-builder](templates/brief-builder.md) | a new mechanism or family, design decided, scenarios and proof owed |
| [brief-fixer](templates/brief-fixer.md) | review or audit findings with suspects and repros |
| [brief-perf](templates/brief-perf.md) | recover instructions on named bench rows |
| [brief-docs](templates/brief-docs.md) | docs pages, generated pages, a publish round |
| [brief-review-triage](templates/brief-review-triage.md) | classify a review's findings against current main and write the fix briefs |
| [brief-audit](templates/brief-audit.md) | a read-only audit of main at a commit, with the cost clause |
| [brief-brief-writer](templates/brief-brief-writer.md) | turn ranked backlog items into briefs for later workers |
| [brief-merge-handback](templates/brief-merge-handback.md) | ask a branch's author to resolve a conflict in logic |
| [handoff](templates/handoff.md) | what the worker writes when done |
| [pr-body](templates/pr-body.md) | the pull-request body the orchestrator files |
| [final-message](templates/final-message.md) | the worker's last message: short, the same facts as the handoff |

</details>

## Sections that have earned their place

<details>
<summary>Full numbers: the brief's sections, 10 rows</summary>

| Section | Why it is there |
|---|---|
| who you are, worktree, agent id, handoff name | the worker signs and writes where the orchestrator will look |
| read first | house rules, then the handoffs and code the goal builds on, by path |
| goal, with census or review evidence | a number or a finding id says why this item and how big |
| order, with the design decided | numbered steps; types, file names and names of new things given; the worker never makes a design call silently |
| files you own; shared (one appended line each); keep out of | the lanes check reads these; a worker edits nothing else |
| failing test first | each item: a test that fails on current code, then the root fix, then green |
| scenarios and mutants | a rule counts as followed only with a scenario and a mutant that fails it |
| cost | what each per-event, per-decision or per-slot path costs, zero when the feature is absent; the rows to measure; the cost clause |
| finish | the exact commands, ending with the gate's last line |
| handoff and final message | the path, the contents, the length limit |

</details>

## Rules for every worker

<details>
<summary>Full numbers: the worker rules, 7 rows</summary>

| Rule | Detail |
|---|---|
| never run version control | no commit, rebase, checkout, stash or push; the orchestrator does all of it |
| edit only owned files | plus one appended line in a listed shared file; list every file touched in the handoff |
| leave work uncommitted | the orchestrator commits it, so a failed landing never loses it |
| sign with an internal id | `gx-` and four hex digits, unused in the handoff directory; never a model, vendor, person or machine name |
| report departures | where code had moved, a step was wrong, or the docs disagreed: what you did instead and why, under "Departures" |
| fix every caller | a changed public API is fixed across the workspace in the same change |
| stop on budget | at the budget the brief states, or when told your context is full: write the handoff as things stand |

</details>

## Choosing a worker's tier

Name capabilities, not products. The orchestrator maps tiers to whatever it can run.

| Work | Tier |
|---|---|
| design calls, view or control internals, a mechanism across crates, a hand merge in logic | strongest available |
| bounded fixes with suspect and repro given, owed tests, a perf fix with a named cause | middle |
| docs, generated pages, publish rounds, mechanical splits with exact steps | cheapest that follows a checklist; a local model fits here when the check is mechanical |
| review, audit | a different lineage from the workers whose code it reads |

Size a brief to one lane item that fits the worker's budget. Two independent goals are two briefs. If a worker comes back with "not done" twice on the same item, the brief is wrong: rewrite it, or move it up a tier.

## Starting a worker, as a contract

| Part | Contract |
|---|---|
| input | the filled brief (a file path or its text), the worktree path, the agent id |
| the worker may | read anything in the repo and the paths the brief names; build and test in its worktree; write its owned files, its handoff and files under its worktree's `.spike/` |
| the worker may not | run version control, edit other worktrees, print the environment, expand a command held in a variable, publish anything |
| output | the handoff file at the named path and a final message within the stated length |
| the orchestrator | waits for the final message, then reads the handoff; never treats a progress note as done |
