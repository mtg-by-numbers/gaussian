---
name: lanes-worktrees
description: Give work out so parallel workers never edit the same file - lanes and file ownership, shared registration points with one-line hunks, the brief collision check, one git worktree per change, and branches stacked on unmerged work. Use before dispatching any worker and when two briefs might touch the same code.
---

# Lanes and worktrees

Parallel work lands only if it does not collide. A lane owns a set of files; one worker at a time works in a lane; a worktree holds exactly one change.

```mermaid
flowchart LR
  B["ranked backlog"] --> LN["lanes: owned files"]
  LN --> C{{"collide.py"}}
  C -->|clear| WT["worktree per change"]:::key
  C -->|overlap| Q["wait or redraw lanes"]
  WT --> WK["worker"]
```

## Lanes

A lane is a row in the backlog's lane table: a name, its items in order, and the files it owns.

<!-- main-table -->
<details>
<summary>Full numbers: lanes-worktrees table, 6 rows</summary>

| Rule | Why |
|---|---|
| no two lanes own the same file | conflicts are what cost landing time; disjoint files land in any order |
| a shared registration point (a dispatch list, a module list, a struct of per-family fields) takes one appended line per lane | `tools/orch/conflicts.py both` resolves appended lines mechanically |
| a new feature goes in a new family file, registered by one line | the central file stops growing toward the file-length ratchet |
| a central list every branch edits is a defect: split it per family | one fixed structural change saves a hand merge on every later landing |
| a pinned number every branch must re-pin is a defect: turn it into a floor or a check that needs no shared number | concurrent branches stop conflicting on it |
| view and control internals belong to one lane at a time | a hand merge there is a correctness risk no tool can judge |

</details>

## Check two briefs do not collide

Every brief lists its files under `## Files you own` (one backquoted path per bullet; a path ending in `/` is a directory) and its one-line edits under `## Shared`. Before starting a worker, run the check over its brief and every brief still running:

```sh
python3 tools/orch/collide.py "$ORCH_STATE"/briefs/running/*.md new-brief.md
```

`OWNED a b path` means two briefs own overlapping files: wait, or move the file into one lane. `SHARED a b path` is allowed only if the shared edit is one appended line. Also read each brief's `## Keep out of`: it names what another lane is changing now.

## One worktree per change

```sh
git -C "$ORCH_ROOT" fetch -q origin
git -C "$ORCH_ROOT" worktree add -b NAME "$ORCH_WORKTREES/NAME" origin/main
```

| Rule | Detail |
|---|---|
| the main checkout is never edited | other sessions share it; every change has its own worktree and branch, named as the brief's handoff name |
| a worktree carries only tracked files | link gitignored data before tests (here: `tools/cards/fetch.sh` links the card data); a test that skips for missing data is not a pass |
| remove the worktree after its pull request merges | copy its handoff into the orchestrator's directory first |
| a fresh read-only worktree at a commit serves a review or audit | `git worktree add --detach "$ORCH_WORKTREES/rv-SHA" SHA` |

## Branches based on unmerged work

When a worker must build on a branch that has not merged, base its worktree on that branch's tip and record the tip:

```sh
git -C "$ORCH_ROOT" worktree add -b NAME "$ORCH_WORKTREES/NAME" OTHER_BRANCH
mkdir -p "$ORCH_STATE/bases" && git -C "$ORCH_WORKTREES/NAME" rev-parse HEAD > "$ORCH_STATE/bases/NAME"
```

After the other branch merges (squashed, so its commits do not exist on main), the train runs `prep.sh --onto <recorded sha>`, which moves only this branch's own commits onto main. Never base a worktree on a remote name for a branch that exists only locally.

## Sizing a lane's next item

| Item | Lane load |
|---|---|
| one frame family, view or front-end family | one worker |
| a structural split of a shared file | one worker, alone in that crate until it lands |
| a review's findings | grouped by the files they touch, one worker per group |
| docs or publishing | its own lane; never shares a page with a code lane |
