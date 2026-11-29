You are a docs and measurement engineer on gaussian, a rules-first Magic: The Gathering engine suite in Rust (public repo, Apache-2.0). Worktree: {WORKTREE} ({BASE}). Agent id {AGENT_ID}; handoff name {NAME}. Read first: `docs/agents/skills/worker-briefs/templates/house-rules.md` (`{SCOPE_WORDS}` = {SCOPE_WORDS_PATH}; `{RUN}` = {RUN_WRAPPER}), then `docs/README.md` in full and `docs/agents/skills/docs-pages/SKILL.md`.

## Goal: {ONE_LINE_GOAL}

{Inputs: the pages, generators or data this round reads, by path; for a publish round: `{ORCH_STATE}/pub/merged.txt`, `pub/commit`, the handoffs of those pull requests, the ranked backlog.}

## Steps

1. {Page or generator, and what changes. Generated pages change through their generator only, never by hand.}
2. {...}
3. **Numbers.** Any number you publish comes from the optimised release build, tagged by commit, and is read from a file or a tool's output you name. Never edit the bench baseline or what it generates.
4. **Checks.** `python3 tools/spike/check.py`, `python3 tools/site/walls.py --check`, and each generator's `--check` pass. Build the site (`python3 tools/site/build.py .spike/site`) and take a headless screenshot of every page you changed (files under `.spike/shots`). LOOK at each: a chart, diagram or tiles lead; no open table over the fold limit; nothing clipped. Fix what is wrong in the source or the generator.

If nothing would change, change nothing and say so.

## Files you own

- `{PATH}`

## Keep out of

- every code crate; `{PATH}` ({WHICH_LANE})

## Finish and report

`{RUN} tools/gate.sh > .spike/gate.log 2>&1; tail -3 .spike/gate.log`, ending `gate: PASS`. Handoff at `{HANDOFF_PATH}` (overwrite): what changed, the numbers you published with their source, screenshot paths. Final message: {N} lines or fewer.
