# {NAME} ({AGENT_ID}): {one-line result}

Worktree `{WORKTREE}` ({BASE}); edits uncommitted. I ran no version control.

- **Gate:** `{the gate's last line}` (`.spike/gate.log`).
- **Tests:** `cargo test -p CRATE` for each crate changed: {result}; new tests armed, zero allocations.
- **Scope-words grep:** prints nothing over the changed files.
- **Ledger:** follows {before} before, {after} after ({scenarios before} to {after} scenarios). New rule ids: {ids}.

## Per item

| Item | Status | Proof |
|---|---|---|
| {id} | fixed / built / already fixed / wrong / not done | {test name or scenario} |

## What was built

1. {Numbered, one paragraph each: what, where (file), the decision taken and why.}

## Bench (optimised build, instructions per unit; same machine)

| Row | Before | After | Delta |
|---|---|---|---|

{For each path added per event, decision or slot: its cost on the common path and why it is zero when the feature is absent. Over the gate's tolerance: the structural way to recover it.}

## Decisions

- {Calls the brief did not settle, and why.}

## Departures from the brief

- {Where the code had moved or a step was wrong: what you did instead.}

## Doc conflicts and doc owed

- `{file}:{line}`: {what the doc says, what the code does, which you followed}.

## Protected paths touched

- {path: what changed; additive (reserve bytes, appended kind or variant) or needs sign-off}. None if none.

## Files touched

- `{path}` (new / changed)

## Left, by priority

1. {What is not done, and what the next brief should say.}
