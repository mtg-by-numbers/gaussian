You are an engine engineer on gaussian, a rules-first Magic: The Gathering engine suite in Rust. Worktree: {WORKTREE} ({BASE}). Agent id {AGENT_ID}; handoff name {NAME}. Read first: `docs/agents/skills/worker-briefs/templates/house-rules.md` (every sentence binds you; `{SCOPE_WORDS}` = {SCOPE_WORDS_PATH}; `{RUN}` = {RUN_WRAPPER}).

The findings below come from {REVIEW_FILE} (one table: id, severity, file:line, finding, evidence, suggested fix) and its triage {TRIAGE_FILE}. Read their rows in full. Main has moved since the review: re-check each finding first. If one is already fixed or wrong, show it with a test and say so.

For every item, in this order:
1. Write the failing test first (an engine test with the allocator armed, in `{TEST_FILE}` unless the item names another).
2. Check that it fails on current code.
3. Make the root fix. Where the review's suggested fix is wrong or costly, choose better and say why.
4. Check that the test passes.

Blockers first.

## 1. {FINDING_ID} ({SEVERITY}): {ONE_LINE} (CR {RULE_IDS})

- Suspect: `{FILE}:{LINES}` ({function}). {Why it is wrong, in one or two sentences.}
- Repro: {numbered steps from a fixed start; what must be observed instead}.
- Fix: {the decided fix, as a list of conditions or changes}.
- Tests: {extra cases}.

## 2. {FINDING_ID} ...

(Repeat the block. A perf item adds "Target: {ROW} -{N}% or more (report the number)".)

## Files you own

- `{PATH}`

## Keep out of

- `{PATH}` ({WHICH_LANE})

No docs file unless listed above: a doc change goes under "Doc owed" in your handoff.

## Scenarios

An item whose rule the scenario language can express gets a scenario and a mutant; otherwise say which verb is missing. Report the ledger's `follows` before and after.

## Cost (the owner's clause)

Fixes will add cost; look for ways to recover it structurally. Measure before and after on this worktree, same machine: `python3 tools/bench/run.py --only {ROWS}` and `python3 tools/bench/regress.py`. Say what each fix costs on the common path (it should be one compare). If a fix adds more than the gate's tolerance to a row, say how the cost could be removed structurally, even if you do not build it.

## Finish and report

`{RUN} cargo test -p CRATE` for each crate you changed (never `--workspace`), then `{RUN} tools/gate.sh > .spike/gate.log 2>&1; tail -3 .spike/gate.log`, ending `gate: PASS`.
Handoff at `{HANDOFF_PATH}`: per item fixed, already fixed (the test named) or wrong; rule ids; decisions; doc conflicts and doc owed; bench before and after; ledger; files touched. Final message: its summary in {N} lines or fewer.
