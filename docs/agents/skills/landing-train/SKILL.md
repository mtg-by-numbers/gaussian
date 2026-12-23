---
name: landing-train
description: Land finished worktrees onto a protected main - prep (commit, rebase, tests, gate), the train that lands them one after another and skips a failed item, the land loop that rebases pull requests that fall behind, and the remedy for every landing failure seen so far. Use whenever a worker hands back with a passing gate, and whenever a landing fails.
---

# The landing train

A pull request merges, by squash, when its own `pr` check is green (the pull request set of `tools/gate.sh`). There is no merge queue and no up-to-date rule: the sweeper merges any green pull request within about a minute and updates a branch only when it is `CONFLICTING`. The full gate on main, every 2 hours, is the backstop ([AGENTS.md](../../../../AGENTS.md), "CI and the gate"). The train below is for several worktrees that touch the same files: one train at a time, each item rebased onto the newest main and gated again.

![The landing train: prep a worktree, push it, land it and keep it up to date; an exit code of 3 to 6 or a red check goes to the failure table.](../../img/skill-landing-train.svg)

## Commands

```sh
# One worktree, by hand: commit, rebase onto main, set up, test, gate.
tools/orch/prep.sh NAME origin/main "Commit subject: what changed"
# A train: each item preps, pushes, opens its PR from $ORCH_STATE/pr/NAME.md, waits for the merge.
nohup tools/orch/train.sh 'w-one:Subject one' 'w-two:Subject two' > "$ORCH_STATE/logs/train-N.log" 2>&1 &
# The same, pipelined: item two is prepared while item one waits on CI.
nohup tools/orch/trainp.sh 'w-one:Subject one' 'w-two:Subject two' > "$ORCH_STATE/logs/train-N.log" 2>&1 &
# Wait for open pull requests to be merged by the sweeper, rebasing any that fall behind.
tools/orch/land.sh 412:w-one 413:w-two
# Remove merged worktrees (and their build output and local branch): by name, or all of them.
tools/orch/reap.sh --dry --sweep
```

| Rule | Why |
|---|---|
| run prep after EVERY rebase that brings in new main, before any push | a branch pushed after a hand rebase without tests and gate failed in CI more than once |
| never push a branch whose rebase printed "Could not apply" | it carries an old copy of someone else's commit; prep stops with exit 3 first |
| one train at a time; append new items to the next train, never chain trains by process id | two trains rebase the same branches against each other |
| the PR body is written before the train starts (`$ORCH_STATE/pr/NAME.md`, template [pr-body](../worker-briefs/templates/pr-body.md)) | the train refuses an item without one |
| an item whose commit is already made takes an empty message (`NAME:`) | prep then commits nothing |

`prep.sh` exit codes: 0 ready; 2 usage; 3 rebase conflict (left in progress); 4 tests; 5 gate; 6 the gate rewrote tracked files. `train.sh` ends with `train: done; landed: ...; failed: NAME(stage) ...` and exits 1 if anything failed; the stage names the log to read (`$ORCH_STATE/logs/prep-NAME.log` or `land-NAME.log`).

## The pipelined train

`trainp.sh` takes the same items as `train.sh`. While item one waits on CI, item two is prepared on top of item one's branch, so the gate and the card-data tests have already run when one merges. After the merge it fetches main: if main's tree is exactly the tree item one had, item two is moved onto main and pushed at once, and its gate result stands. In every other case (item one did not merge, main moved by something else, or the speculative prep failed) item two is taken off item one's commits and prepared in full on main, as in `train.sh`. A failed item is reported and skipped. A branch built on an unmerged one still goes through `train.sh` (it reads `$ORCH_STATE/bases/NAME`). Prep runs only the tests that read the card data through Cargo (the gate runs the rest) and fails at once when `.cards/oracle-grammar/manifest.json` is missing or a test says "release absent"; point `ORCH_CARD_DATA` at a directory holding the data and prep links it there.

## The reaper

Both trains call `reap.sh` after each merge; run it yourself with `--sweep` to clear the backlog. It removes a worktree, its Bazel output base and its local branch only when its branch and HEAD are the head of a merged pull request, nothing outside `.spike/` has changed, no process works inside it (an idle Bazel server is shut down first, not counted), and `.cards` holds only links. Otherwise it keeps the worktree and prints why. It never removes the orchestrator's own worktree (the one holding `$ORCH_STATE`) or a name in `$ORCH_KEEP`. `--dry` shows what would go.

## Failure classes and remedies

<!-- main-table -->
<details>
<summary>Full numbers: landing-train table, 13 rows</summary>

| Failure | How it shows | Remedy |
|---|---|---|
| rebase conflict in a registration list (module list, dispatch arms, test or mutant list, appended table rows) | prep exit 3; both sides added lines | `python3 tools/orch/conflicts.py both FILE`, read the result, fix ordering or a length, `git add`, `git rebase --continue`, prep again with no message |
| rebase conflict in a generated file (analytics, roadmap, bench pages, lock file, census pin) | prep exit 3 on a file a tool writes | `conflicts.py main FILE`, continue, run the file's generator (its header names it), amend |
| the branch duplicates a fix main already has | conflict where both sides do the same thing | `conflicts.py main FILE`; check nothing of the branch's own work was in the hunk |
| conflict in view or control internals, or any logic | prep exit 3 in engine code that is not a list | do not resolve it yourself: leave the rebase in progress and send the author the [merge hand-back](../worker-briefs/templates/brief-merge-handback.md) brief; `git add` and continue when it reports |
| a file over 750 lines after a merge | `ratchet` prints a warning; it does not fail | move a coherent block (a constant table, a helper family) to a child or family module when the change allows it |
| a shared struct gained a field, or an enum a variant | compile errors in initialisers or a non-exhaustive match | add the field or arm on the branch's side; if the right value is not obvious, hand back |
| two branches appended the same event-kind ordinal | spec or generator check fails after rebase | the later branch takes the next free ordinal and regenerates; kinds stay append-only |
| a pinned hash moved (stream pins) | the pin test fails naming the env var to re-pin | re-pin with that variable, say why in the commit message, and check the cause is the branch's |
| the census or the bench baseline conflicts | a rebase conflict in `census.*` or `bench-baseline.json`, or the gate's `pins` step fails | take main's side (`git checkout origin/main -- <file>`) and never re-pin: only the `pins` workflow writes these (`tools/ci/pins.py`) |
| a branch based on an unmerged branch | the rebase replays the other branch's commits and conflicts | record the base when the worktree is made; `prep.sh --onto SHA` (the train reads `$ORCH_STATE/bases/NAME`) |
| a test that fails only after the rebase | prep exit 4 on a test the branch did not touch | suspect main first: run that test at main's tip in a clean worktree; red there is a main defect (fix alone, land first); green there means the interaction is the branch author's |
| the gate rewrote tracked files | prep exit 6 (a lock file, formatted code) | review the diff, `git commit --amend --no-edit` the files, prep again |
| format failure after a hand merge | gate fails `fmt` | `cargo fmt --all`, amend |
| pull request DIRTY or its check red in CI only | `land.sh` exits 1 and says which | read the CI log; rebase and prep by hand, push, re-run `land.sh` |

</details>

After any hand resolution: build, run the branch's tests and the gate (prep does), and write a journal row naming the file and what was kept.

## A failed item

`train.sh` skips it and lands the rest. For each failed item: read its log, apply the row above, and either put it on the next train or hand it back. A failure that repeats on different items is not the items' fault: stop and fix main or the tools.

## Never

- force-push main, or push any branch whose prep did not exit 0;
- edit a bench baseline, a ratchet baseline or a protected path to make a landing pass;
- land a branch whose handoff says the gate failed, without reading why.
