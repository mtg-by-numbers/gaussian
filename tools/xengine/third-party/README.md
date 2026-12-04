# Third-party engine, local sandboxed benchmark

Scripts to build and measure a third-party Rust rules engine's own benchmark on this machine.
Nothing from that repository is copied here; its source is cloned into a scratch directory
that is never committed.

- `run.sh CLONE OUT [CORE] [RUNS] [GAMES]`: clone, self-check, fetch, build the bench crate
  only, one warm run, then RUNS (default 5) pinned runs under `/usr/bin/time -v`, plus an unpinned scaling run. Refuses to time anything when load per core is above 0.1. `SMOKE=1` builds and plays 8 games only.
- `summarize.py OUT`: median, min and max over the runs from the logs.
- `xengine.rs`: the cross-engine comparison's two-seat driver for this engine (the shared fixed
  policy and flag contract; `--check`, `--list-cards`). Written against its public API; gorge's
  `scripts/perf-compare-build.sh` copies it into the engine's checkout as an example of its bench
  crate and builds it there. The four-engine runbook is `tools/xengine/runbook.md`.

Run timed runs only on a quiet box; numbers from a loaded machine are provisional. The engine's bench plays two seats with its own random seat; see
`tools/xengine/third-party/third-party-local.md` and `tools/xengine/runbook.md`.

## Canonical policies (BP10)

The driver also plays gaussian's canonical policy over canonical decisions, from the shared start file, and
writes the same trace the other engines write. **The driver is built and run only on the quarantine box**
(`tools/xengine/README.md`, "Quarantine-box flow"), never on a development machine.

| File | Holds | Where it compiles |
|---|---|---|
| `canon_map.rs` | engine-neutral: start line to per-seat card order, refs, plain option records to sorted canonical options and back, the canonical payment rule, elision, per-creature declarations, the decision session and trace lines | anywhere (`test_canon_map.rs`) |
| `canon_glue.rs` | engine requests to those records, the chosen record to an answer | the engine's checkout only |
| `xengine.rs` | flags, the request loop, the fixed policy | the engine's checkout only |
| `canon.rs`, `canon/`, `trace.rs` | gaussian's `crates/gx-oracle/src/` files, one copy of the policy code | copied by `run.sh` from `GAUSSIAN_DIR` |

Flags: `--policy fixed|canon-fixed|canon-random` (default `fixed`, the policy above), `--start FILE` (one game per
line; the engine deals nothing: each seat's hand then library, in start order, through the engine's no-shuffle
deal; the first player from the line; `--games` caps the lines played), `--trace FILE`, `--trace-verbose`
(adds the `O` line of sorted options per decision). A canonical policy needs `--start`; `trace_hash` joins
the stdout JSON (an FNV-1a digest over every game's rolling digest of its `D` and `E` lines).
`XENGINE_ENGINE_COMMIT` and `XENGINE_START_SHA256` fill the trace header's `commit` and `start`.

Staging: with `THIRD_PARTY_EXAMPLES` (a directory of the clone's bench crate) and `GAUSSIAN_DIR` set, `run.sh`
copies `xengine.rs`, `canon_glue.rs`, `canon_map.rs` from here and `canon.rs`, `canon/`, `trace.rs` from
`$GAUSSIAN_DIR/crates/gx-oracle/src/` into it (`canon.rs` includes `canon/policy.rs` and `canon/start.rs`).

Test the engine-neutral part on any machine:
`rustc --edition 2024 --test tools/xengine/third-party/test_canon_map.rs -o target/tcm && target/tcm`.

Payment rule (`canon.rs`, grain rule 2; `canon_map::next_payment`): colored symbols first in `W, U, B, R, G`
order, then `{C}`, then generic; each paid from the unused source with the lowest ref that produces it (a
colored symbol: that color; `{C}`: one whose `produces` has `COLORLESS`; generic: that produces anything). A
mana-pool entry is paid ahead of any source, through the `AssignMana` option that names it; a bare pool entry
exists only for the affordability test and is never a payment step. A permanent pays once, and a source that
makes two mana is modeled one tap at a time: a `PaySource` is one mana per tap, and `produces` lists every
color one tap can make (colorless included), so nothing is truncated to a single color silently. A hybrid
cost is not in the rule: `X unencodable`, the cast is not offered. A cast or ability the rule cannot pay is
not listed as an option (the engine lists unaffordable ones; gaussian does not).

Purpose (`canon.rs`, grain rule 10; `canon_map::purpose_of`): a target choice made while a cast or activation
is in progress carries `pack(CAST or ACTIVATE, the object's ref, 0, 0, owner_flag)` — the asking act, its
source ref and its owner seat — and every other decision carries `0`, an attack declaration included.

Not yet canonical (answered by the fixed policy's native answer, counted native): mulligans (parity runs
keep every hand), blocks, modes, colors, numbers, yes/no, triggers' order, searches, discards, replacement
choices, and the `S` sync-point lines (no projection yet). `canon-random` therefore randomises only priority,
payment steps, attackers and targets.

### Assumptions the quarantine run must confirm

Everything below is about the engine's API and could not be checked here; `canon_glue.rs` and the `Scripted`
path of `xengine.rs` have never been compiled.

- **A1** `deal(&seated, seed, true, None)`, as used today, keeps each seat's list order (no shuffle) and the
  opening hand is the first cards of the list; the library follows, top first. The driver checks each hand
  size equals the start line's `hand` count and fails the game otherwise.
- **A2** The first player arrives as `RequestKind::ChooseStartingPlayer`; the driver answers the line's
  `first` seat. If the deal picks the first player itself, the quarantine run must find that hook.
- **A3** Commanders are not dealt (the engine seats two seats and drops `COMMANDER:` lines): a start line with
  commanders, or with other than two seats, is refused.
- **A4** `Mana`'s discriminants run `W, U, B, R, G` (then colorless), as do `Color`'s, so `m as usize` is the
  canonical color index; `ManaCost::symbols` is indexed the same way.
- **A5** `Obj::owner` is the owner's `PlayerId`; it fills the owner nibble of an option's flags
  (`canon_glue::owner_of` is the one place to change).
- **A6** Created objects get their ref the first time a request shows them (source ref `0`); exact creation
  order (simultaneous creations by source ref) needs an engine event hook.
- **A7** `Target` is `Player(PlayerId)` or `Object(ObjectId)`; `ActionOption::index` is the cast face or
  way ordinal and the activated ability's index in printed order (truncated to `u16`). The canonical
  `ACTIVATE` ordinal is not that index: `canon_map::ability_ordinal` maps it to the number of activated,
  non-mana abilities printed before it, so a static, triggered or mana ability never shifts it.
- **A8** Both seats stay live for the whole game (`live = 0b11`); the two-seat game ends on a win.
- **A9** `ObjectId` is `Copy + Eq + Hash`; `Obj::became` is an `Option<ObjectId>`; `request.player` is the seat
  the decision is asked of for every canonical request.
