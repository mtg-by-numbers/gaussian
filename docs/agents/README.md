# Agent guide

How gaussian is built by agents and people together: one orchestrator plans, briefs, lands and records; workers write code and docs in their own worktrees. Each skill below is a plain Markdown file any agent or person can follow with a shell and a text editor; no harness, vendor or tool name is assumed.

![How the main skills hand work on: the tick briefs a worker, the worker's handoff goes to the landing train, then wave-end and the publish round; three rule skills (invariants, measurements, docs-pages) bind the worker.](img/agents-map.svg)

Skills: [orchestrate-tick](skills/orchestrate-tick/) · [lanes-worktrees](skills/lanes-worktrees/) · [landing-train](skills/landing-train/) · [wave-end](skills/wave-end/) · [publish-round](skills/publish-round/) · [worker-briefs](skills/worker-briefs/) · [worker-workflows](skills/worker-workflows/) · [invariants](skills/invariants/) · [measurements](skills/measurements/) · [docs-pages](skills/docs-pages/) · [commander-perf-pass](skills/commander-perf-pass/) · [confidence-audit](skills/confidence-audit/) · [lockstep-round](skills/lockstep-round/) · [deck-profile](skills/deck-profile/). · [card-audit](skills/card-audit/)

<details>
<summary>Full numbers: when to use each skill, 15 rows</summary>

| Skill | Use it when |
|---|---|
| [orchestrate-tick](skills/orchestrate-tick/) | you run the loop: one tick reads state, lands, routes reports, dispatches, records; the state file, journal, and owner questions |
| [lanes-worktrees](skills/lanes-worktrees/) | you give work out: lanes, file ownership, the collision check, one worktree per change, stacked branches |
| [landing-train](skills/landing-train/) | a worker handed back: prep, the train, the land loop, and the remedy for every failure seen so far |
| [wave-end](skills/wave-end/) | a wave of work has merged: external review, read-only audit, the protected-change list, state and journal |
| [publish-round](skills/publish-round/) | published state (roadmap, analytics, bench findings) must catch up with main |
| [worker-briefs](skills/worker-briefs/) | you write a brief, or you are a worker reading one: the templates, the worker rules, choosing a tier |
| [worker-workflows](skills/worker-workflows/) | you need the contract of a job: build, fix from review, triage, merge hand-back, brief writing, audit |
| [invariants](skills/invariants/) | you change engine code, layouts, specs or the gate: what must hold, what enforces it, the command |
| [measurements](skills/measurements/) | you need a number: bench rows and the baseline, census, ledger, analytics, the cost clause |
| [docs-pages](skills/docs-pages/) | you write or generate a docs page: visuals first, folds, themed diagrams, the screenshot check |
| [commander-perf-pass](skills/commander-perf-pass/) | you make Commander play faster: profile the whole-game tables, fix one structural cause, prove play is unchanged, record what was dropped |
| [confidence-audit](skills/confidence-audit/) | you need to know how sure we are the engine is right and what raises that most: the evidence map, the bug history by finder and missed check, oracles ranked by bugs caught per cost |
| [card-audit](skills/card-audit/) | you audit compiled cards one by one: the riskiest first, read against the checklist of past faults, each suspicion played, the checklist kept up to date |
| [lockstep-round](skills/lockstep-round/) | the standing run with partner B has a new build with diverged games: replay, cluster by first difference, attribute, fix or file, log the round |
| [deck-profile](skills/deck-profile/) | you want to know which real precon decks cost more than the field and how often derived views go stale or rebuild: four-seat batches with a counting build, mirrors first, robust z, callgrind of the worst, issues |

</details>

## Do not

[`do-not.md`](do-not.md) lists the mistakes that recur, each with the pull request or date that shows it and the rule that prevents it.

## Coverage

[`coverage.md`](coverage.md): what a deck list still needs and which refusal helps most lists, at a stated commit (`tools/cover/cover.py`).

## Reading a skill

Each skill is `skills/<name>/SKILL.md`: a front-matter block (`name`, `description` saying when to use it), then plain Markdown. A harness that discovers skills by that layout can load them; anyone else opens the file. The brief templates sit beside their skill in [`skills/worker-briefs/templates/`](skills/worker-briefs/templates/).

## Scripts the skills run

All live in [`tools/orch/`](../../tools/orch/); each has a usage header and `--help`, and takes its settings from environment variables with discovered defaults (`tools/orch/lib.sh`). Their tests run without network with `python3 -m unittest tools/orch/tests/test_orch.py`, and the gate runs that command as its `orch-tests` step.

<details>
<summary>Full numbers: the scripts, 11 rows</summary>

| Script | Does |
|---|---|
| `preflight.sh [--compile] [--bench] [--base REF]` | fast working-tree check while working: conflict, file length, size, lane, pins, bazel data, fmt, ratchet, docs and protected paths (`--help` lists them) |
| `prep.sh NAME [BASE] [MSG]` | commit, rebase, set up, test, gate one worktree; exit code names the failure |
| `train.sh NAME:MSG ...` | land worktrees one after another; a failed item is skipped and reported |
| `trainp.sh NAME:MSG ...` | the same train, pipelined: the next item is prepared while the last is in CI |
| `reap.sh NAME ... \| --sweep` | remove merged worktrees with their build output and branch; keeps any with a reason |
| `land.sh PR:WORKTREE ...` | wait for open pull requests to be merged by the sweeper, rebasing any that fall behind |
| `conflicts.py both\|main [FILE]` | resolve conflict hunks by keeping both sides, or main's side |
| `collide.py BRIEF ...` | check that briefs running together own disjoint files |
| `handoff_issues.py [--apply] HANDOFF.md...` | file the issues a handoff lists, without a junk issue or a duplicate |
| `pub-prep.sh` | start (or `--done`: close) a publish round |
| `run-low.sh CMD` | optional wrapper: run builds at low CPU and IO priority |

</details>
