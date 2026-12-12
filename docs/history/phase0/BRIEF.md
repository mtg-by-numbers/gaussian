# Spike agent brief (common to every doc agent)

You write design docs for **gaussian**, a fresh rules-first Magic: The Gathering
engine suite in Rust. Nothing is built yet: you design where each rule of the
Comprehensive Rules (CR, edition 2026-11-06) lives in the engine, and judge how
four reference engines handle it. Your docs become the checked-in HLD; stories are
filed as GitHub issues from them, so be concrete. A design doc holds no "Open
questions", "Epics and stories", "Glossary additions" or "Module map additions"
section: an open question is a GitHub issue with the `question` label, a story is an
issue, a new term is a row of `docs/glossary.md`, and a new module is a row of the
module map in `docs/hld/00-overview.md`.

Worktree (write only here): the spike worktree your lead names.

## Read first (in this order)

1. `docs/README.md`: the nine rules every doc follows. Rule 1 (common terminology),
   rule 2 (pictures before prose), rule 3 (comparisons are charts), rule 4 (always
   references) and rule 5 (judge the competition) are the operator's own.
2. `docs/glossary.md`: the only words you may use for gaussian concepts.
3. `docs/hld/00-overview.md`: the suite, the **module map** (the only legal homes),
   the transition loop, the store, the core-topic list with file names.
4. `docs/rules/120-damage.md`: the model rules doc. Match its density and voice.
5. `docs/templates/core-topic.md` and `docs/templates/rules-doc.md`.

## The design you build on (from the operator-approved scope)

- A game = immutable **program** + flat pointer-free `Copy` **store** (target 64 KB at
  4 seats; up to 8 seats via a const seat count; 512 object slots) + **control stack**
  of frames inside the store. `step()` runs to the next decision; `apply(action)`
  resumes. Frames: Turn, Step, Priority, Cast (CR 601.2a-i as resumable stages),
  Activate, Resolve{obj, pc, regs}, Choose, TriggerOrder, Sba, CombatDamage, Game.
- **ObjRef** = (slot u16, incarnation u16); incarnation bumps on every zone change
  (CR 400.7), so stale references fail to resolve.
- Program: 8-byte **ops** in **routines**; **filters** compile to a 128-bit
  **signature** test `(sig & mask) == want` plus residual ops; each filter carries
  `self_reads` and `ctx_reads`, 64-bit **facet** sets. Example the scope used:
  "Whenever another creature you control dies, each opponent loses 1 life" =
  Trigger{event ZoneMove Battlefield->Graveyard, subject filter F12, lki yes};
  F12 = types has Creature, controller == ctx.controller, obj != ctx.self;
  chars_reads {CHARS_TYPES, CHARS_CONTROLLER}, ctx_reads {SRC_CONTROLLER}
  (store facets and chars fields are separate read-sets: docs/hld/00-decisions.md D12);
  code: ForEachPlayer r0 in Opponents(ctx.controller); LoseLife r0, 1; End.
- **emit(event)** is the single mutation door; each event kind has a static
  **write-set**; facet **generations** and per-object **dirty** bits record writes.
- **Views** (`gx-view`): `ce`, `chars` (CR 613 result + signatures), `trig_index`,
  `repl_index`, `sba_cand`, `mana_potential` (Hall's condition over the 32 colour
  subsets), `cast_cand`, `seat_view`. A view entry refreshes only when its read-set
  meets dirty facets. The `verify` feature recomputes all views from scratch after
  every transition and fails on a difference; it replaces hand-proved caches.
- **journal** is a type parameter (NoJournal, Undo, Full). **fork** is a memcpy.
  Hidden zones are separable for determinisation. No hash maps in core crates.
- **Allocation needs sign-off**: `gx-core` and `gx-view` are `no_std` without
  `alloc`; elsewhere every allocation sits in a named `alloc_scope!` listed in a
  protected sign-off file; binaries use jemalloc arenas and buffer pools.
- **Cross-engine replication**: every reference engine gets an exporter to one
  canonical **state blob**; a replay is a blob plus the actions after it.
- Front end: oracle-grammar (Apache-2.0) or a fork produces the IR from Oracle text;
  the IR is published. There is no Forge front end; Forge is a reference engine only.
- Correctness: scenarios cite CR ids; the ledger computes each id's status. A result
  is certified A when two non-family engines (Forge, XMage, phase.rs) agree with
  gaussian; gorge is family and counts only when another engine also agrees.
- Build: Bazel. Speed budgets: none fixed yet; instruction counts per transition
  are measured from day one. Reference point: dirac (gorge's fast engine) spends
  1,014,846 instructions per four-seat transition and 67,848 per two-seat.

## Tools (run from the worktree)

```sh
python3 tools/spike/refs.py 613            # every id in group 613: CR text (READ ONLY), gorge row, cited source links
python3 tools/spike/refs.py 702.19 --brief # one rule, no CR text
python3 tools/spike/refs.py --stats 6      # per-group status and citation counts, for charts
python3 tools/spike/refs.py --enums forge  # Forge ApiType / TriggerType / ReplacementType / StaticAbilityMode / Keyword
python3 tools/spike/check.py 613 614       # your groups: ids without a home, duplicate homes, link pins, diagrams
```

Pipe long output to a file under `.spike/` and read it in parts; never dump
hundreds of lines into your context.

Reference source checkouts (read freely, link at these shas, copy nothing; `tools/spike/pins.toml` has each repository's URL, and your lead names the local paths):
- gorge (Go) at `28d54c578e2addac839f9cc5b159087290a9160e`, also its per-rule coverage tables in `engine/rules/crcoverage/`
- Forge (Java) at `06a3c05731cbe807e4a00b957d49c69178fc2076`, game code in `forge-game/src/main/java/forge/game/`
- XMage (Java) at `7bbfb31587b33f070d5d5efd153ef0d0217afffa`, core in `Mage/src/main/java/mage/`
- phase.rs (Rust) at `b14f974787d86b6b6ade67aaaed67d32d68d7fd8`, engine in `crates/engine/src/`
- oracle-grammar at `335494e553230b1389e005fe888bbb6fc7cf946b`

Link format: `https://github.com/<org>/<repo>/blob/<full sha>/<path>#L<line>` with
orgs `adams-shaun/gorge`, `Card-Forge/forge`, `magefree/mage`, `phase-rs/phase`,
`vishvananda/oracle-grammar`. `refs.py` prints these for you.

## How to judge an engine (rule 5)

A verdict is one of correct, partial, wrong, absent, not established. gorge's
coverage status and note count as evidence for gorge. For Forge, XMage and
phase.rs, a verdict other than "not established" needs you to have read the code
at the pinned sha and to say in a sentence what it does; for core topics, read
the main code path of every engine. A citation count is not a verdict.

## Diagrams

Mermaid only, conservative syntax so GitHub renders it: quote any node label that
holds punctuation (`A["Cast (601.2)"]`); no HTML except `<br/>`; `xychart-beta`
for bar and line charts (category labels in quotes). One idea per diagram.

## Hard rules

- Write only your own files, listed in your assignment, inside the worktree. Never
  edit the README, glossary, overview, templates, tools or another agent's docs:
  name each glossary row and module-map row you need in your final message, for the
  lead to add to `docs/glossary.md` and `docs/hld/00-overview.md`.
- Do not run git. The spike lead commits.
- Copy nothing: no code from any engine, no CR text beyond rule titles, no card text.
- Mention nothing outside the engine suite in the overview (no private, companion
  or training work of any kind).
- Never print the environment; never put a command in a variable and expand it.
- Budget: about 100 tool calls. At about 100, or when your assignment is done,
  stop. If work remains, write `.spike/handoff/<your agent name>.md` with what is
  done and what is left, file by file.
- If a file write is refused, put that doc's full text in your final message.

## Final message (at most 300 words)

Files written; `check.py <your groups>` result line; the glossary rows and module-map
rows you need (named, for the lead to add); the three most important open questions you
found, each as a GitHub issue with the `question` label (or its title, when you cannot
file it); any engine verdict you think is surprising.
