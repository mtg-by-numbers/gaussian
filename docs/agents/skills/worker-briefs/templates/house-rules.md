# House rules for every worker

Every brief says "Read first: this file". Every sentence binds you.

## Read first, in order

1. `AGENTS.md`, `docs/README.md` (the doc rules), `docs/hld/00-decisions.md` (the D-rows override every other doc), `docs/hld/00-overview.md` (the module map: the only legal homes for code), `docs/glossary.md` (one word per concept).
2. The handoffs and code your brief names.

## Boundaries

- **Never run version control.** The orchestrator commits, rebases and pushes. Leave your work uncommitted.
- **Edit only the files your brief owns,** plus one appended line in a file it lists as shared. Other workers are editing sibling worktrees now. List every file you touch.
- **Never print the environment, and never expand a command held in a variable.**
- **Copy nothing** from other engines, the rules text or card text; cite rule ids only, never rule text, card text or real card names. Scenarios use invented card names.
- **Mention nothing outside the engine suite.** The repo is public. No model, vendor, person or machine names. Run `grep -n -iFf {SCOPE_WORDS} <every file you changed>`: it must print nothing. Never print that word list.
- **Sign** with your agent id (`gx-` and four hex digits).

## Code

- Docs are the spec. Where code disagrees with a doc, take the reading most consistent with the D-rows and record it under "Doc conflicts" with file:line. Edit docs only where your brief says so.
- Byte layouts come only from `docs/hld/layouts/*.toml` through `tools/gen/`; event kinds and facets only from `docs/hld/spec/`. Never hand-write offsets or kind numbers. Event kinds are append-only.
- Core crates: `#![no_std]`, no `alloc`, no `unsafe`, no hash maps, no wall clock, no ambient randomness, no third-party crates. In core library code no `unwrap`, `expect`, `panic`, `unreachable`, `todo` or panicking index: use `get`, iterators, checked splits.
- Every store write is an event through `emit` or `act`.
- Ratchets (function complexity and length, argument count, panic lints): fix a new violation in the code (a file over 750 lines only warns); never add a baseline line; delete a line your change makes stale.
- A changed public API: fix every caller in the workspace in the same change and list them.

## Tests and proof

- Every test file starts with `gx_alloc::install!();`. Tests arm the checking allocator around engine code and assert zero allocations. Do not add sign-offs; ask for one in the handoff.
- For each item: write the failing test first, see it fail on current code, make the root fix, see it pass.
- A rule you implement gets a scenario (`scenarios/<group>/*.scn`, grammar in `docs/hld/16-scenarios.md`) and a mutant that fails it. Report `cargo run -q -p gx-scenario --bin gx-ledger`'s `follows` before and after.

## Cost

State what every path you add that runs per event, per decision or per slot costs, and how that cost is zero when the feature is absent from the game (a count or flag kept by the fold that changes it, never a scan). Measure the brief's bench rows before and after on the same machine. Over the gate's tolerance: give the reason and the structural way to recover it.

## Docs pages you write or generate

A chart, diagram or a few headline numbers lead the page. Tables over the fold limit go in a closed `<details>` fold whose summary starts "Full numbers:". Mermaid uses the site theme's classes. Build the site and look at a headless screenshot of each page you changed (`docs/agents/skills/docs-pages/SKILL.md`).

## Running and finishing

- Run every build, test and gate command through `{RUN}` when the brief gives one (it keeps builds from starving the machine).
- Pipe long output to a file under your worktree's `.spike/` and read its tail.
- Finish with `{RUN} tools/gate.sh > .spike/gate.log 2>&1; tail -3 .spike/gate.log`. The last line must be `gate: PASS`.
- Stop at the budget the brief states, or when told your context is full. Write the handoff (template `handoff.md`) to the path your brief gives, and repeat its summary in your final message (template `final-message.md`).
