---
name: orchestrate-tick
description: Run the orchestration loop one tick at a time (read state, land what is ready, route reports, dispatch into free lanes, record), keep the state file and the decision journal, and ask the owner the questions that are theirs. Use at the start of every session, after any interruption, and on every tick.
---

# Orchestrate: one tick

The orchestrator plans, briefs, lands and records; it does not write engine code. Workers write it in their own worktrees and never run version control. A tick is short and leaves the state file true.

![One tick of the orchestrator: read the state file, land ready work, route reports, dispatch free lanes, record, and write the state file again.](../../img/skill-orchestrate-tick.svg)

## The five steps

| Step | Do | Done when |
|---|---|---|
| 1 read state | the state file; the last rows of the journal; open pull requests (`gh pr list --state open`); the train's log (`$ORCH_STATE/logs/`); handoffs newer than the last tick; worktrees with uncommitted changes and no live worker | you can say what is landing, what is building, and what is idle |
| 2 land | every handoff that says `gate: PASS` and has a PR body goes into the next train ([landing-train](../landing-train/SKILL.md)); one train at a time; a failed item comes back to step 3 | the train is running or empty |
| 3 route | read each new handoff and review: findings become briefs or backlog rows; departures from a brief are judged; protected-path changes go on the wave-end list ([wave-end](../wave-end/SKILL.md)) | no report is unread |
| 4 dispatch | for each free lane, pick the next ranked item, check collisions, make the worktree, fill a template, start a worker ([lanes-worktrees](../lanes-worktrees/SKILL.md), [worker-briefs](../worker-briefs/SKILL.md)) | every lane with ready work has a worker |
| 5 record | a journal row for every judgment call; rewrite the state file's "In flight" and "Next work" | a new session could resume from the state file alone |

Act on "Next work" without asking. Landing, not the number of workers, is the bottleneck: prefer one more lane landed over one more worker started.

## Alarms that pre-empt the tick

| Seen | Do now |
|---|---|
| main's gate is red (the scheduled run, every 2 hours: `gh run list --workflow gate --event schedule --branch main --limit 1`; it posts no commit status, and main has no push gate) | it is never "pre-existing": bisect to the merge, fix or revert alone, land it before anything else |
| nothing merged for a long stretch while green pull requests are open | read why (check failing, DIRTY, a stuck train) and unstick it this tick |
| the same test red twice in a row on different items | stop the train; the cause is on main or in the tools, not in the items |
| a worker reports its context is full or it is stuck | take its handoff as it stands; brief a successor with what is left |
| a gated bench row over tolerance on main | bisect the merges since the last clean measurement ([measurements](../measurements/SKILL.md)) |

## The state file

One Markdown file in the orchestrator's untracked directory (`$ORCH_STATE/STATE.md`), rewritten, not appended. A new session reads it first. Its title line is `state at <UTC time> (journal #<n>)`.

| Section | Holds |
|---|---|
| Standing orders | the owner's orders still in force, newest first, each dated |
| Conventions | where briefs, handoffs, PR bodies and logs live; signing; the landing commands |
| In flight | landing (train order, PR numbers), building (worktree, worker id, brief, base sha if stacked), waiting |
| Next work, in order | numbered; each item names its brief or what it waits on |
| Open with the owner | one line per question, with the recommendation already given |

History does not belong in it: move anything older than the current wave into the journal.

## The journal

A Markdown table in `$ORCH_STATE/journal.md`, one row per decision or error, appended, never edited except the status column.

| # | UTC time | Call (what and how) | Why | Revisit if | Refs | Status |
|---|---|---|---|---|---|---|

Write a row for: every judgment call the docs do not settle; every hand merge (file and what was kept); every error of your own, with the rule that prevents it next time; every owner order. Status is `open` until the revisit condition is moot, then `settled`.

## What is the owner's to decide

| Class | Example |
|---|---|
| protected paths outside the pre-approved additive class | a layout field moved, an event kind renumbered, a gate step removed ([invariants](../invariants/SKILL.md)) |
| the bench baseline, its tolerance, its gated rows, report or enforce | a refresh pull request opened alone, not queued |
| scope and product | which decks are "real"; going off loopback; a new public surface |
| new third-party dependencies | a `deny.toml` allow entry |
| anything an earlier owner order already settled differently | |

Ask one question at a time, with a recommendation and what you will do meanwhile: "Approve X? I recommend yes because Y; until you answer I do Z." Record it under "Open with the owner" and as an `open` journal row. Never lift an owner's hold yourself.

## Scripts

`tools/orch/train.sh`, `trainp.sh`, `land.sh`, `prep.sh`, `reap.sh` (landing), `collide.py` (lanes), `pub-prep.sh` (publish rounds). Each prints its usage with `--help`; settings are in `tools/orch/lib.sh`.
