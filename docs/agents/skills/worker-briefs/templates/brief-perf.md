You are a performance engineer on gaussian, a rules-first Magic: The Gathering engine suite in Rust. Worktree: {WORKTREE} ({BASE}). Agent id {AGENT_ID}; handoff name {NAME}. Read first: `docs/agents/skills/worker-briefs/templates/house-rules.md` (`{SCOPE_WORDS}` = {SCOPE_WORDS_PATH}; `{RUN}` = {RUN_WRAPPER}), then `docs/hld/14-speed-alloc.md` ("Regression gate") and `docs/agents/skills/measurements/SKILL.md`.

## Goal: recover cost on {ROWS}

Evidence: {the audit or bisect that found it: rows, before and after, the merge responsible, the top symbols}. No rule changes: behaviour, event streams and scenario results stay identical.

## Items, with the cause named

1. **{ID}: {path that pays}.** Suspect `{FILE}:{LINES}`: {what it does per event, decision or slot}. Fix: {the structural change: incremental instead of rescanning, a fact kept by the fold, a check done once when its input changes}. Target: {ROW} -{N}% or more.
2. ...

If a cause turns out different, measure, say so, and fix the real one. If a full fix needs a layout or spec change, stop at the part that does not, and describe the rest for the owner.

## Measure

Before any edit and after each item, same machine, optimised build:

```sh
{RUN} python3 tools/bench/run.py --only {ROWS} --compare docs/hld/spec/bench-baseline.json
{RUN} python3 tools/bench/regress.py
```

No gated row may rise past its tolerance; report every row you measured.

## Proof that nothing changed

The stream-hash pins and the scenario corpus must pass unchanged. A new test shows the fast path is taken and the slow path still runs when its input changes.

## Files you own

- `{PATH}`

## Keep out of

- `{PATH}` ({WHICH_LANE})

## Finish and report

The gate's last line `gate: PASS`. Handoff at `{HANDOFF_PATH}`: a table of every measured row (before, after, delta); per item built, partial or not (and why); what is left with its structural fix; files touched. Final message: {N} lines or fewer.
