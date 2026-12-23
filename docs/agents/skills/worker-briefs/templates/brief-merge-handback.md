You wrote the change in {WORKTREE} (handoff `{HANDOFF_PATH}`). Agent id {AGENT_ID}. The house rules still bind you: `docs/agents/skills/worker-briefs/templates/house-rules.md`.

## What happened

The orchestrator rebased your branch onto main at {MAIN_SHA}. Main now has {PULL_REQUESTS: number and one line each} that change the same code. The rebase stopped with conflict markers in:

- `{FILE}`: {what main changed there, in one line}
- `{FILE}`: ...

The rebase is in progress. Do not run version control: no `add`, `continue`, `abort` or `checkout`.

## Your job

1. In each listed file, resolve every conflict so that **both** main's change and yours hold. Read main's version of the surrounding code and its pull request's handoff ({MAIN_HANDOFFS}) first. Where the two cannot both hold, keep main's behaviour and adapt yours, and say so.
2. Fix whatever else main's change breaks in your work (a renamed function, a new field, a moved file). Stay in your owned files plus the conflicted ones.
3. Run `{RUN} cargo test -p CRATE` for each crate you changed (never `--workspace`) and `{RUN} tools/gate.sh > .spike/gate.log 2>&1; tail -3 .spike/gate.log`, ending `gate: PASS`. Re-measure the bench rows your handoff reported.

## Report

Append a section "Merge onto {MAIN_SHA}" to your handoff: per file, what you kept from each side and why; anything you changed outside the conflicted files; tests and bench before and after. Final message: {N} lines or fewer, ending with the gate's last line. The orchestrator then stages your files and continues the rebase.
