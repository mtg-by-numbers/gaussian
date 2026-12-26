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
| `canon_choose.rs` | the choice posers: a choice of cards, a scry or surveil, trigger order, a "you may" | the engine's checkout only |
| `xengine.rs` | flags, the request loop, the fixed policy | the engine's checkout only |
| `xe_ops.rs` | `xe_engine_step` and the `--ops` copy, fork and undo wrappers (B3) | the engine's checkout only |
| `xe_files.rs` | deck, seed and `--only` list readers | anywhere (`test_canon_map.rs` includes it) |
| `canon.rs`, `canon/`, `trace.rs` | gaussian's `crates/gx-oracle/src/` files, one copy of the policy code | copied by `run.sh` from `GAUSSIAN_DIR` |

Flags: `--policy fixed|canon-fixed|canon-random` (default `fixed`, the policy above), `--start FILE` (one game per
line; the engine deals nothing: each seat's hand then library, in start order, top first, through the engine's
unshuffled deal with the line's first seat as the opening chooser, which then answers itself; every hand is
kept and its size checked against the line; `--games` caps the lines played), `--trace FILE`, `--trace-verbose`
(adds the `O` line of sorted options per decision), `--only FILE` (the start lines of those game numbers, in
that order, repeats included), `--ops 25,50,75 [--ops-reps N]` (copy, fork and undo at those shares of each
game, `xe_ops.rs`). A canonical policy needs `--start`; `trace_hash` joins
the stdout JSON (an FNV-1a digest over every game's rolling digest of its `D` and `E` lines).
`XENGINE_ENGINE_COMMIT` and `XENGINE_START_SHA256` fill the trace header's `commit` and `start`. `XENGINE_TRACE_CHARS=1`
adds gaussian's `C` record (and, with `--trace-verbose`, its `F` bytes) at each sync point, the game's start and each
priority decision posed (#5174): every battlefield permanent by ref, its power and toughness after the engine's
own layer 7, its card types and colours (CR 613.1d, 613.1e, 613.4; `gx-oracle` `trace/chars.rs`), side data that
`parity.py` pairs with gaussian's by k (class `chars`). Every deal and
answer runs inside `xe_engine_step`, the frame Callgrind's toggle and the DHAT split count as the engine.

Staging: with `THIRD_PARTY_EXAMPLES` (a directory of the clone's bench crate) and `GAUSSIAN_DIR` set, `run.sh`
copies `xengine.rs`, `canon_glue.rs`, `canon_choose.rs`, `canon_map.rs`, `xe_ops.rs`, `xe_files.rs` from here and `canon.rs`, `canon/`, `trace.rs` from
`$GAUSSIAN_DIR/crates/gx-oracle/src/` into it (`canon.rs` includes `canon/policy.rs` and `canon/start.rs`).

Test the engine-neutral part on any machine:
`rustc --edition 2024 --test tools/xengine/third-party/test_canon_map.rs -o target/tcm && target/tcm`.

Payment rule (`canon.rs`, grain rule 2; `canon_map::plan_payment`, `canon_map::next_payment`): among all sets
of untapped sources whose mana, with the pool, pays the locked cost, chooses the set smallest by (a) fewest
creature sources (`PaySource.creature`, set from the source's current types), (b) fewest sources in total, and
(c) ascending refs, then pays pool entries first (through the `AssignMana` option that names each unit; a bare
pool entry exists only for the affordability test and is never a payment step) and taps the chosen sources in
ascending ref order, each for the symbol the set was proved with (a colored symbol: that color; `{C}`: one whose
`produces` has `COLORLESS`; generic: that produces anything). A permanent pays once, and a source that
makes two mana is modeled one tap at a time: a `PaySource` is one mana per tap, and `produces` lists every
color one tap can make (colorless included), so nothing is truncated to a single color silently. Hybrid,
`{2/c}` and Phyrexian symbols are split as gaussian splits them (`canon_map::flex_split`, gaussian's
`cast/flex.rs`): each symbol in printed order takes its first way some completion pays. Partner B asks which
Phyrexian symbols to pay with 2 life (a `ChooseModes` of `PayLife` modes, CR 107.4f); the glue answers with the
symbols gaussian's split pays with life (`canon_map::flex_split_ways`), as no decision. A hybrid Phyrexian or snow symbol, or an unannounced `{X}`, is not in the rule: `X unencodable`, the cast is not
offered (F1). A cast or ability the rule cannot pay is
not listed as an option (the engine lists unaffordable ones; gaussian does not), nor is an ability whose `{T}`
its tapped permanent cannot pay; an ability that taps its own permanent does not count that permanent's mana,
and a mana ability that spends as much mana as it adds is a filter: up to three count, each as one unit of what it makes with the mana it spends added to what is owed (the payment steps do not use them). A mana ability that sacrifices a permanent only the activated object could be is no source for that activation. A card with one kicker in a hand (mana, or a
sacrifice of permanents the seat can make) is listed twice where the kicked total is payable: the kicked twin carries `FLAG_KICKED` and is announced
with one kick. A mana ability that surely adds two or more (a land
that sacrifices itself for two, or that adds two with a rider; not one with a condition or a sacrifice of
another permanent) counts one unit per mana, and the plan counts it like any source (fewest sources, then lowest ref; the surplus
stays in the pool); one that sacrifices itself for them is a candidate only when no set without one pays (`canon.rs`, grain rule 2). A source whose colour was chosen as it entered
offers that colour only. Restricted mana counts, in the affordability test and in each payment step, only for what its restriction allows:
card types, subtypes and source types are read through the engine's own `may_pay`, and a static ability that
lets the seat spend mana as though it were of any type or colour (CR 609.4b) widens every mana source (never convoke, improvise or delve). A convoke or improvise cast counts the seat's
untapped creatures (their colours, or `GENERIC_ONLY` if colourless) or artifacts (`GENERIC_ONLY`), paid through the engine's `TapToPay` options; a
delve cast counts each other card in the seat's graveyard as `GENERIC_ONLY` (`{1}` only, never `{C}`), paid through its `ExileToPay` options.
A source whose definition states no fixed amount ("add {G}{G} instead", "for each", a colour of a commander's identity) counts for what a
copy of the game shows its ability adds, read once at each priority decision, or else for the one amount its text prints.
When multi-mana taps (`EXTRA_REF`) remain after the single-mana plan cannot pay, `plan_set` groups each
permanent's units under its ref first (up to 14 permanents) so a multi-mana permanent still counts as one
source; all single-mana payments go straight through `canon_map::plan_payment` with no 14-permanent limit. A
cast's or activation's cost counts the cost changes
(the card's own and the battlefield's) of each of its ways; one that reads the targets takes the cheapest
candidate target, and the cast offers only the targets its cost can be paid with (CR 601.2c, 601.2h). A cast whose text ties `{X}` to a target's mana value is offered when some candidate's value is payable. A cast with `{X}` and targets announces `X` (`NUMBER`, 0 to
the most payable) before its targets, as gaussian does (CR 601.2b). A counted yield ("Add {G} for each
creature you control", or "Elf on the battlefield") counts the permanents it names, and is no source when they are none. An unless payment
spends through the same plan, and mana the engine has already taken off its remaining cost is no source there: the engine's
remaining cost is net of the floating mana it spends, so the pool is never counted again, and a mana ability that costs mana pays
only through the costed plan below, never as a free tap. Whether the payment is asked at all counts the same sources
(`canon_map::unless_payers`, CR 118.12, 601.2h).
A mana ability that itself costs mana ("{1}, {T}: Add one mana of any color", "{1}, {T}: Add {R}{W}") pays only
when the other sources do not. `canon_map::costed_plan` searches the orders such a payment can be made in (at most
four such activations) for the one grain rule 2 ranks first, as gaussian's `try_plan_costed`, and gives the taps in
order with the colour each is for. The offer (`has_payable_plan`) asks the same search. A cast listed from
exile by a permission is priced at what the engine asks for it on a copy of the game: a foretold card at its foretell
cost, a plotted one at nothing.
Where a chosen permanent has several mana abilities, the payment uses those that take the least life in all, then the
first printed (`next_pay_decision`; what each takes is read off a copy of the game that activates it).
A mana ability that sacrifices or taps other permanents ("Sacrifice an artifact: Add {C}{C}") counts as often as there
are such permanents, and one that sacrifices is used only when nothing else pays. Partner B lets the action name those
permanents and asks nothing: `canon_map::given_up` picks them by the contract's rule, and each is a `G` record.
A land with "{T}: add" and "Sacrifice this: add" is tapped and then sacrificed in one payment only when no set that uses
each permanent one way pays (`canon_map::tapped_then_sacrificed`). Floating mana the payment has no use for pays only the
cost of a source that costs mana (`idle_floats`). Restricted mana made for a convoke, improvise or delve cast is in neither
the pool row nor the engine's remaining cost before the tap phase, so the glue counts it itself (`Canon::held`).
Of an additional cost with two ways, one that is a behold is taken only when there is something to behold: partner B offers
it always and takes the cast back afterwards.
With `--trace-verbose` a cast or activation that is taken back is a `T` record at the next priority decision
(`canon_map::Play`; `parity.py` lists its fields): who gave it up, and each question in between with the glue's answer.
Each payment the glue makes is then an `M` record as gaussian's `--pay-trace` writes one (`canon_map::PaymentNote`): every source
with the mana it added, permanents tapped and cards exiled for the cost, and what partner B asked at first, which is net of
floating mana. A cost with hybrid, `{2/c}` or Phyrexian symbols has no place in the field and adds `~unknown`; restricted mana
is not in partner B's pool row and reads as `000000`. A strict comparison (`parity.py`) of two such traces names the first
payment from other sources as `payment_at`.
A fault of partner B's own card data is worked round only for the card `canon_map::KNOWN_FAULTS` names (by a hash of its name; the
Oracle id is the issue's row of `parity/game-labels.tsv`), and each use is a `J` record. #6129: the legend rule asked over
copies of a land that is not legendary is answered with no decision; partner B still puts the other copy into the graveyard,
so the boards differ from there on. #6130: a creature whose cost is one generic mana under the printed one is offered at the
printed cost; partner B still asks its own cost when it is cast, so one source fewer is tapped there. `--check` writes each
card's cost as a `cost` line on stderr, and `parity/card_costs.py` lists every card whose cost is not gaussian's.
A fault of partner B's rules that nothing works round: an attacker with trample in a band, blocked by one creature to which
another member of the band already assigns lethal damage, may assign its own to the player (CR 702.19b counts damage assigned
at the same time; the block of the whole band is CR 702.22h). Partner B poses no division there; gaussian asks it. Seen in game
g001849820 (seed 6629255272234792284, decision 155, pin 9163f83f): a game that first differs so is partner B's fault.
`{X}` is offered over the values that
can be paid (a cost reduction is taken off the total that holds X's value, CR 601.2f) and, where a target's mana value is `X`, have a target. Partner B's own bounds of the announcement hold too (no
more than the legal targets of an "X target"; the X of a cost no mana symbol shows). A multikicker or squad cost is announced
the same way: `NUMBER` of times, or `YES` / `NO` when it can be paid once at most. A mana ability whose cost is one hybrid symbol is
a costed source for each half, and the colours or the type of mana it picks as it resolves are the plan's, no decision
(`canon_map::combined_yield`, `canon_map::spread_units`). The X of "tap X untapped artifacts" leaves out those the mana
of the same cost has to come from (CR 601.2g, 601.2h). Modes that cost pawprints and may repeat are picked one at a time within the budget, a chosen one offered again (CR 700.2d, `canon_map::pawprint_modes`). A number, and any amount of {E} (partner B asks for one counter at a
time), is one `MODE` list; so are the targets a copy may have, the one it has among them (CR 707.10c). Blocks that are
required are the pick list of blocks that still let the declaration obey them (`canon_map::blocks_reach`, CR 509.1c). An unless payment that cannot be made is not asked.
While mana abilities are on offer, the engine's remaining cost is net of the mana made, so the pool is never
counted again. A convoke, improvise or delve cast is paid in two phases (`canon_map::PayPhase`): first mana
abilities only, with the creatures, artifacts and graveyard cards planned though not listed yet and `ConfirmCasting`
ending the phase; then the whole cost again, paid from the pool and from the `TapToPay` or `ExileToPay` options.

Purpose (`canon.rs`, grain rule 10; `canon_map::purpose_of`): a target choice made while a cast or activation
is in progress carries `pack(CAST or ACTIVATE, the object's ref, 0, 0, owner_flag)` — the asking act, its
source ref and its owner seat — and every other decision carries `0`, an attack declaration included.

Not yet canonical (answered by the fixed policy's native answer, counted native): mulligans (parity runs
keep every hand), colors with a count over one, the payment-free announce of an ability's
`{X}`, and the `S` sync-point lines (no projection yet). Which replacement or prevention effect applies first (CR 616.1) is `REPLACE`, one option per effect, plus `DONE` when every applicable effect is optional (a lone dredge or optional draw replacement is `REPLACE` / `DONE`, CR 614.1, 702.52a, 121.6), none asked where gaussian's equal-effects rule asks none (`canon_choose::replacement`, `canon_choose::optional_draw_replace`, `canon_glue::alike`); whose damage a shield prevents (CR 615.7) is one `NUMBER` per source, of the splits an order of whole sources reaches (`canon_choose::shield_split`). A creature type is `MODE` over
the contract's list (`canon_map::CREATURE_TYPES`, the golden file's copy); cards looked at
and split among places are one `PICK` per card of each place but the one that takes the rest, with `DONE` once the
fewest are chosen, then one `PICK` per card for the order of the rest where the card says "in any order" (CR 401.4;
partner B takes it from the answer); a "may enter as a copy" is one optional pick over both of partner B's questions;
modes with costs of their own are offered while those chosen can be paid together; fabricate, unleash and a land
that may reveal a card as it enters are two `MODE`s (0 yes, 1 no), the land's asked only when the hand holds a
card it could reveal, and which card it reveals is not a decision. A gift is `TARGET` of the opponent or
`DECLINE`. A pick that must take every candidate is no decision. A non-modal card's either-or additional
cost takes its first way without a decision, as gaussian does. A "you may" or "unless" single-object choice
by the source's controller (sacrifice, discard, tap or move; CR 608.2d, 118.12) is collapsed into one `CHOOSE`
pick list (`PICK` per candidate, plus `DONE`, purpose `0`, skipped with no decision when there is no candidate),
remembering the pick to answer partner B's follow-up `ChooseCards` request unposed (`canon_map::decide_optional_pick`,
`PendingPick`). A payment without a single object pick (mana, life, multi-object or another player's) asked
through the engine's unless request is `YES` / `NO` when it reads "pay {cost} to <effect>?" and `PAY` /
`DECLINE` otherwise (a bare "pay {cost}?", or "..., or ..."); it is not asked when it cannot be paid now
(gaussian's `exec/pay.rs`), a ward's excepted. A
madness may-cast (`Purpose::CastForMadness`, CR 702.35a-b) is posed as `YES` / `NO` only when its madness cost
has a payable plan (`canon_map::has_payable_plan`, `decide_madness_may`), otherwise declined inside the glue
without surfacing a decision (matching gaussian's `check_may` gate, CR 608.2g). A
creature that must attack is not offered `NO_ATTACK` when its attack has no cost. Blocks are the
pick list, a choice of cards (a discard, a search, a sacrifice) is one `PICK` per card, and a scry or surveil
is an `ARRANGE`, triggers' order is one `ORDER` per trigger, each trigger's modes and targets before the next (asked early, on a copy of the game, since partner B asks them after the whole order), and a "you may" is `YES` / `NO`; `canon-random` randomises those, priority, payment steps, attackers and targets.

### Assumptions the quarantine run must confirm

Everything below is about the engine's API and could not be checked here; `canon_glue.rs` and the `Scripted`
path of `xengine.rs` have never been compiled.

- **A1** An unshuffled deal (`shuffle = false`) keeps each seat's list order, top first, and the opening draw
  takes the first cards of it (read in its source, 12-08). The driver checks, at the first request, that each
  library holds the whole list and no hand is drawn, and after the draw that each hand size equals the start
  line's `hand` count; it fails the game otherwise.
- **A2** With an opening chooser, the first request is `RequestKind::ChooseStartingPlayer`, asked of it; the
  driver makes the line's `first` seat the chooser and answers itself (without one, seat 0 starts unasked).
- **A3** Commanders are not dealt (the engine seats two seats and drops `COMMANDER:` lines): a start line with
  commanders, or with other than two seats, is refused.
- **A4** `Mana`'s discriminants run `W, U, B, R, G` (then colorless), as do `Color`'s, so `m as usize` is the
  canonical color index; `ManaCost::symbols` is indexed the same way.
- **A5** `Obj::owner` is the owner's `PlayerId`; it fills the owner nibble of an option's flags
  (`canon_glue::owner_of` is the one place to change).
- **A6** Permanents created during play get their refs at the next request, in object-id order; other created
  objects get theirs the first time a request shows them (source ref `0`); exact creation order (simultaneous
  creations by source ref) needs an engine event hook.
- **A7** `Target` is `Player(PlayerId)` or `Object(ObjectId)` (its `None` and `Ability` are `X unencodable`, F4;
  an option's minimum is 0 when `targets_optional`, F5; an option that another object pays for, or grants to a
  card in a hand, is `X unencodable`, F6; a permission to play a card from another zone, such as exile, is the
  plain `LAND` or `CAST`, as `canon.rs` encodes it, and an ability granted to a permanent is the permanent's
  own `ACTIVATE` by its ordinal); `ActionOption::index` is the cast face or
  way ordinal and the activated ability's index in printed order (truncated to `u16`). The canonical
  `ACTIVATE` ordinal is not that index: `canon_map::ability_ordinal` maps it to the number of activated,
  non-mana abilities printed before it, so a static, triggered or mana ability never shifts it.
- **A8** Both seats stay live for the whole game (`live = 0b11`); the two-seat game ends on a win.
- **A9** `ObjectId` is `Copy + Eq + Hash`; `Obj::became` is an `Option<ObjectId>`; `request.player` is the seat
  the decision is asked of for every canonical request.
- **P1** (#6039, the verbose `P` record) Partner B's `Obj` holds `damage`, `counters` (`count(CounterKind)` with
  `PlusOnePlusOne`, `MinusOneMinusOne`, `Loyalty`) and `attached_to: Option<ObjectId>` (a permanent on a player is
  not read); its `Player` holds `poison`; `Zone::EXILE` is the exile zone; the stack zone lists the bottom first. No
  commanders (A3): tax and commander damage are 0, the command list empty. Written by `Canon::sync_projection` only
  with `--trace-verbose`, never an `S`. Not compiled by the seat: root's replay of a game checks the reads and that
  the `P` rows decode with `botview_diff._decode_projection`.
