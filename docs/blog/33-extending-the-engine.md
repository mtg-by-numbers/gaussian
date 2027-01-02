# Extending the engine

This is part 3 of three. [Part 1](31-talking-to-the-engine.md) was what crosses the
boundary; [part 2](32-using-the-engine.md) was how to run the engine. This part is how to
change it: a card, a rule, the IR, a bot, and the path a change takes to main. Each job
has one way in, and the profile it builds is the one part 2 gives.

Read from gaussian `origin/main` at `a4b6c7f91` (2026-12-06). The full checklist for a
first change is [CONTRIBUTING.md](../../CONTRIBUTING.md);
this page is the map that goes with it.

<figure class="strip"><ol>
<li><b>Design doc</b><span>the spec; change it first if it is wrong</span></li>
<li><b>Scenario</b><span>fails before the change</span></li>
<li class="hi"><b>Change</b><span>in the crate the module map names</span></li>
<li><b>Mutant</b><span>a wrong engine the scenario catches</span></li>
<li><b>Pull request</b><span>preflight, gate, one change</span></li>
</ol><figcaption>Every change to rules or cards runs the same five steps; a bot or a tool skips the scenario and the mutant.</figcaption></figure>

## 1. Before you change anything

The design docs are the spec. The module map in
[the overview](../hld/00-overview.md) gives one crate per module, and the decisions in
[Decisions](../hld/00-decisions.md) beat any topic doc. Code that disagrees with a doc is
wrong, or the doc changes first.

<details>
<summary>Full table: which crate a change goes in, 8 rows</summary>

| Kind of change | Crate |
|---|---|
| a card's text to IR | `gx-front` |
| IR to records and ops | `gx-compile` |
| the op interpreter, frames, casting, triggers, replacement, mana | `gx-core` |
| characteristics, indexes, what a seat sees | `gx-view` |
| the store, events, zones, the journal | `gx-state` |
| ops, card definitions, filters, formats | `gx-prog` |
| scenarios and the ledger | `gx-scenario` |
| bots | `gx-policy` |

</details>

The full table is "Where a change goes" in
[AGENTS.md](../../AGENTS.md). The four
core crates (`gx-state`, `gx-view`, `gx-core`, `gx-prog`) are `no_std` and never allocate.
Nothing anywhere uses a hash map, the clock or ambient randomness.

**Protected paths** need the owner's `owner-ok` label: store layouts, event kinds, the IR
enums, the allocation sign-offs, the gate and the bench. Open the pull request without the
label and say in its body that it needs it.

## 2. A card

A card reaches the engine by one path: the pinned card release's parse of its text,
lowered by `gx-front` into `gx-ir`, compiled by `gx-compile` into records and ops, and
linked with the other cards of the game into one program.
[From Oracle text to bytes](../hld/02-ir-program-filters.md#worked-example-one-card-to-bytes) follows one card through every
stage, and [How a filter is lowered](../hld/02-ir-program-filters.md#worked-example-lowering-a-filter) does the same for a filter.

A card that cannot take this path is not half-supported. It is a refusal row with a kind:
the text has no parse, the IR holds a form `gx-front` does not reduce, two readings differ
with no reviewed selection, an IR construct has no op pattern, or a keyword has no
contract row. Making a card work means removing its refusal.

```sh
cargo test -p gx-compile --test tests census:: -- --nocapture   # cards that lower and compile, and the top refusing kinds
```

The census prints the counts and the kinds that refuse the most cards: that list ranks
the next front-end work. The steps for one card or one kind:

1. Find the refusing kind and the code that raises it: a lowering under
   `crates/gx-front/src/lower/`, or an op pattern under `crates/gx-compile/src/`.
2. Write a scenario that uses a real card by its Oracle id (section 3). It fails before
   the change.
3. Add the lowering or the pattern in the one reader that owns the form, and refuse by name
   every kind and member it does not read. No list of kinds and no lowering version is kept:
   `unknown_kind` in `gx-compile`'s tests checks that an unread kind refuses.
4. Add a compile toggle: a one-line wrong branch behind `toggle::on("name")` in
   `gx-front` or `gx-compile`, registered as a scoped mutant of a `cr_compile*` group. The
   scenario must fail with it on.
5. Quote the census before and after in the pull request body. Do not edit
   `census.counts`: the floors only rise, and the pins bot raises them on main.

A test that reads the shared lowered table is listed in its crate's
`gx_tests(census_data = [...])`. Cargo cannot see the miss; Bazel can.

## 3. A rule

A rule is proven by a **scenario**: a small text file under `scenarios/<CR section>/` that
sets up a board, answers decisions and states what must hold.

```text
# Two seats, duel: each player starts at 20 life (CR 119.1).
scenario a-duel-starts-at-twenty
cites 119.1
source cr-rule 119.1
seats 2
format duel
start game
tag game start

[setup]
card p1 library "Filler Card" x 9
card p2 library "Filler Card" x 9
tape seating p1
tape shuffle p1 1 2 3 4 5 6 7 8 9
tape shuffle p2 1 2 3 4 5 6 7 8 9

[actions]
p1 keep
p2 keep

[expect]
life p1 20
life p2 20
```

A passing scenario is not enough. A rule id counts as `follows` in the
[CR ledger](../compliance.md) only when a **mutant**, a deliberately wrong engine, makes a
scenario that cites it fail on an `[expect]` line. A scenario that also passes on a wrong
engine tests nothing.

| Wrong engine | Where it lives | How it is switched on |
|---|---|---|
| harness mutant | a group under `crates/gx-scenario/src/run/engine/mutant/` | the scenario runner swaps it in |
| engine point | a one-line wrong branch behind `gx_state::mutant::on("name")` in `gx-state`, `gx-view` or `gx-core`, with its row in the group's `POINTS` table | the runner, around each engine call, in debug builds only |
| compile toggle | `toggle::on("name")` in `gx-front` or `gx-compile` | the runner, around the card build, in debug builds or with the `toggles` feature |

A mutant row is rule-wide (it must fail every passing scenario that cites its ids) or
scoped to the scenarios it names. The scoped form is the usual one for a new guard.

```sh
cargo run -p gx-scenario --bin gx-ledger -- --files scenarios/119/a-duel-starts-at-twenty.scn
cargo run -p gx-scenario --bin gx-ledger -- --mutant NAME --files PATH   # the same scenario on a wrong engine
cargo run -p gx-scenario --bin gx-ledger                                 # every scenario; writes .spike/ledger.tsv
```

Run the ledger in `dev` (part 2, section 2). For a merge that changes engine code and
scenarios, `tools/ci/redfirst.py` runs the new scenarios on the engine as it was before the
change; a scenario that passes there did not need the change. [How a rule is proven](../proving.md) has the whole proof model and
[Scenarios](../hld/16-scenarios.md) has the file format.

**Production mutants** are the other direction: `cargo-mutants` edits the engine's own
source and asks whether any test notices. `tools/static/report.sh mutants` runs it over
your diff, judged by `cargo test -p gx-scenario --test tests real::`. It reports and never fails
the gate.

## 4. The IR

`gx-ir` is the typed form every card lowers into. Its enums are protected paths: a new
variant needs `owner-ok`. One schema hash, `IR_VERSION`, is computed from its sources, so
any change to the IR changes it. A new variant lands with the lowering that emits it, the
compile pattern that reads it and a scenario that uses it.

Store records and event tables are generated from `docs/hld/layouts/*.toml` and
`docs/hld/spec/*.toml` by `tools/gen/`. Generated code is never committed; change the TOML
and the design doc, both protected.

## 5. A bot

A bot is a `Policy` in `gx-policy`, added to its registry and to the tests that pin the
names (part 1, section 5). It needs no scenario and no mutant. It needs a paired run
against `hbot` (part 2, section 3) and the bot kit's checks.
[Registering a bot](../bot-howto.md) has every line.

## 6. The pull request

**Test.** One crate, the usual loop:

```sh
GX_ORACLE_REQUIRE=1 cargo test -p <crate>      # a card-data test fails instead of skipping
.bin/bazelisk test //crates/<crate>/...         # the same crate as CI runs it
```

Cargo and Bazel can still build `gx-front` with different features, so the two can test
different code. [#2691](https://github.com/mtg-by-numbers/gaussian/issues/2691) makes
`cargo test -p` build what CI builds and documents the one command. Also test every crate
that depends on what you changed: the pull request check tests only the crates the diff
touches.

**Lint.** `cargo clippy -p <crate> --all-targets -- -D warnings` and `cargo fmt --all
--check`, which is what the gate runs; Cargo is the one lint path.

**Check, then open.**

```sh
tools/orch/preflight.sh     # conflict, size cap, lane, pins, fmt, ratchet, docs
tools/gate.sh               # the pull request set: static, lint, tests of the changed crates
```

The last line is `gate: PASS` or names the step that failed. Keep a pull request to one
change and under the size cap: 750 changed lines a push, enforced today by a pre-push hook
that lives outside the repository
([#2687](https://github.com/mtg-by-numbers/gaussian/issues/2687)). A bigger change lands as
pull requests in sequence. Paths claimed by a parallel lane in `tools/ci/lanes.toml` need a
matching branch or a `lane:<name>` label.

**What runs.** The pull request's `pr` status runs `static`, `lint` and the tests of the
crates the diff touches. Every two hours, a scheduled run of the full gate on main's head
runs every crate and every gated bench row. A red one does not yet open an issue
([#2683](https://github.com/mtg-by-numbers/gaussian/issues/2683)). AGENTS.md's CI section
still describes a merge-queue flow; [#2680](https://github.com/mtg-by-numbers/gaussian/issues/2680)
rewrites it to the flow that runs. Do not merge your own pull request.

**Derived files.** Census floors, the bench baseline, analytics and coverage rows and their
pages are written only by the pins bot, on main. A feature pull request never edits them;
if a floor should move, say so in the body.

**The body** says what changed and why, the checks run, and `Fixes #N` or `Part of #N` with
a `Left:` line. A pull request that approximates a rule names its follow-up issue.

## Where it lives

<details>
<summary>Where it lives: files</summary>

- Front end and lowering: `crates/gx-front/src/lower/`, `ogram.rs`, `readings.rs`.
- Compile and link: `crates/gx-compile/src/` (`link.rs`, `filter/`, `routine/`).
- IR: `crates/gx-ir/src/`.
- Scenarios: `scenarios/`; runner and ledger: `crates/gx-scenario/` (`bin/ledger.rs`).
- Engine points: `crates/gx-state/src/mutant.rs`; their check, `tools/static/mutant_points.py`.
- The gate: `tools/gate.sh`; preflight: `tools/orch/preflight.sh`; lanes: `tools/ci/lanes.toml`.

</details>
