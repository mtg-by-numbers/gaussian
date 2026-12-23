You are a {ROLE} engineer on gaussian, a rules-first Magic: The Gathering engine suite in Rust (public repo, Apache-2.0). Worktree: {WORKTREE} ({BASE}). Agent id {AGENT_ID}; handoff name {NAME}. Read first: `docs/agents/skills/worker-briefs/templates/house-rules.md` (every sentence binds you; `{SCOPE_WORDS}` and `{RUN}` are below). Other workers are editing sibling worktrees now; list every file you touch. The backlog item this brief comes from: {BACKLOG_ITEM}.

- `{SCOPE_WORDS}` = {SCOPE_WORDS_PATH}
- `{RUN}` = {RUN_WRAPPER or "nothing: run commands directly"}

## Goal: {ONE_LINE_GOAL}

{EVIDENCE: the census rows or review finding ids that make this the next item, with their counts as measured today, and the command that printed them.}
Read: {HANDOFFS_AND_DOCS_BY_PATH}. Then {CODE_BY_PATH}.
Measure first: {MEASURE_COMMAND}; report it before and after.

## Order, with the design decided

1. **{STEP_NAME}.** {What to build, in which new file, with the types and names given. Paste a shared type verbatim when two workers create the same file.}
2. **{STEP_NAME}.** {Everything not covered keeps refusing by a named kind, so the census counts what the next step would unlock.}
3. **Proof.** {A test file, the cases by shape, allocator armed.}
4. **Scenarios with mutants** ({RULE_IDS}). {The scenario words and the mutants by name; new words and mutants go in a new family file.}

Where the code has moved since this brief was written (main {MAIN_SHA}), keep the intent and say what you adapted under "Departures".

## Files you own

- `{PATH}`
- `{PATH}`

## Shared

- `{PATH}` (one appended line: {WHAT})

## Keep out of

- `{PATH}` ({WHICH_LANE} is changing it now)

## Cost

{What must not move (`python3 tools/bench/regress.py`), what to measure as information, and the feature-absent rule: a path added per event, decision or slot is zero when no object has the feature.}

## Preflight

- At the start, run `tools/orch/preflight.sh --capped` and list the files that may not grow: {CAPPED_FILES}. Move a block out before adding to any of them.
- Run `tools/orch/preflight.sh` before committing and `tools/orch/preflight.sh --compile --bench` before finishing.
- Do not branch from an unmerged pull request unless this brief names it as `{BASE}`.

## Finish and report

`{RUN} cargo test -p CRATE` for each crate you changed (never `--workspace`), then `{RUN} tools/gate.sh > .spike/gate.log 2>&1; tail -3 .spike/gate.log`: the last line must be `gate: PASS`.
Handoff at `{HANDOFF_PATH}` (template `handoff.md`): census or measure before and after, rule ids that follow, ledger before and after, bench rows, decisions, departures, doc conflicts, files touched, what is left. Final message: its summary in {N} lines or fewer.
