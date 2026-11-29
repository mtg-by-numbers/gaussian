# Scaling with the board

How the cost of one decision grows as the board gets more complicated: more permanents, continuous effects, triggered abilities, replacement effects, cards in graveyards and exile, and seats. Each axis is swept on its own from a fixed base, on gaussian and on dirac, and each sweep is fitted to a line. gaussian's design claim is that cost follows what changed, not the size of the board; this page measures where that holds and where it does not.

**Verdict.** At the base (4 seats, 10 creatures each), a pass costs 45,635 instructions on gaussian and 4,030 on dirac. gaussian's pass grows by 738.7 per added permanent and dirac's by 27.1, so on today's code the gap widens with the board and the lines never cross. The growth on gaussian's side is bookkeeping that runs although nothing changed (named below), so the planned bookkeeping is what would narrow the gap; dirac's own Commander-pod cost is mostly characteristic recomputation on demand, which is the work gaussian's maintained views are designed to remove.

Every number on this page is Callgrind `Ir` per decision, gaussian [`2a89b8dadb`](https://github.com/mtg-by-numbers/gaussian/tree/2a89b8dadb1fc398ac89e99c57b0d4c8387d7ced) and dirac at gorge [`28d54c578e`](https://github.com/adams-shaun/gorge/tree/28d54c578e2addac839f9cc5b159087290a9160e), unless a row says otherwise.

## How to read these numbers

- **Per decision.** As in the suite ([method](README.md)): each op runs at two counts and the difference is divided by the difference in units, so setup cancels. Ops that restore their position every unit have the restore copy, measured at the same point, subtracted.
- **Slope.** The least-squares line through an axis's points: instructions per added permanent, effect, watcher, source, card or seat. On the permanents axis the slope is per permanent added anywhere on the table (per-seat counts times seats).
- **Shape.** *flat* when the fitted rise over the axis is under 3% of the first point; *superlinear* when the last segment's slope is over twice the first's; *sublinear* under half; else *linear*.
- **Cost that grows though nothing changed.** A pass, a tap or a listing changes nothing about the other permanents, so any growth with their number is upkeep, not rules work.

## The board

The base is a pass-only game of 4 seats walked to the active seat's first priority of a precombat main phase, with the board then put in place. gaussian builds it directly in the store with stub cards (a vanilla 2/2, an anthem, and its trigger and replacement stubs, the non-creature ones given an enchantment face so adding them adds no creature). dirac builds it by a scripted start from its compiled FDN cards: a vanilla one-mana creature, an anthem enchantment, a death-watching enchantment and a replacement enchantment (two replacements each), plus one Plains and one Forest per seat so its casts can be paid.

| Axis | What is added | gaussian points | dirac points |
|---|---|---|---|
| Permanents | vanilla creatures per seat on the battlefield | 5, 10, 20, 40 | 5, 10, 20, 40 |
| Continuous effects | anthems in play (creatures you control get +1/+1: one layer 7c effect each) | 0, 4, 16, 64 | 0, 4, 16, 64 |
| Triggered abilities | death watchers in play (whenever a creature dies), watching the common zone-move event; none fires in the measured decisions | 0, 4, 16, 64 | 0, 4, 16, 64 |
| Replacement effects | replacement sources in play, none of which applies to the measured decisions | 0, 4, 16 | 0, 4, 16 |
| Graveyard and exile | cards in graveyards and exile, dealt round the seats, alternating | 0, 50, 200 | 0, 50, 200 |
| Seats | seats at the table, each with the base board | 2, 4, 6, 8 | 2, 3, 4 |

gaussian's 2 and 4 seats use the four-seat layout and 6 and 8 the eight-seat one; dirac has one build of four seat slots.

## The decisions

| Decision | What one unit is | What changes |
|---|---|---|
| Pass at priority | the seat with priority passes and the engine poses the next decision | the active seat's first priority of a precombat main phase; nothing on the board changes |
| Pass-only walk | one posed decision of a game where every seat passes, walked from the position (untap, upkeep, draw, attack declarations with no attackers, cleanup) | the board stays the same; turns and steps advance |
| One permanent changes | gaussian: one creature taps, then the decision is posed again; dirac: the active seat plays a land (no dirac decision taps a permanent by itself: it pays mana itself) | one permanent changes; no characteristic changes |
| An anthem enters | gaussian: an anthem is put onto the battlefield, then the decision is posed again; dirac: the active seat casts an anthem and every seat passes until it resolves (5 decisions) | every creature its controller controls changes power and toughness |
| A creature enters | gaussian: a vanilla creature is put onto the battlefield, the trigger hook runs (watchers observe the move), the decision is posed again; dirac: the active seat casts a vanilla creature and every seat passes until it resolves (5 decisions) | one new permanent; watchers observe it |
| Legal list | gaussian: the legal list enumerated at the position; dirac: the decision posed again at the position (its option list rebuilt) | nothing changes |

## Slopes

Instructions per added unit of the axis, with the curve's shape; gaussian [`2a89b8dadb`](https://github.com/mtg-by-numbers/gaussian/tree/2a89b8dadb1fc398ac89e99c57b0d4c8387d7ced) and dirac at gorge [`28d54c578e`](https://github.com/adams-shaun/gorge/tree/28d54c578e2addac839f9cc5b159087290a9160e).

| Axis | Decision | gaussian at base | gaussian slope | shape | dirac at base | dirac slope | shape |
|---|---|---:|---:|---|---:|---:|---|
| Permanents | Pass at priority | 45,636 | 738.7 | linear | 4,064 | 27.1 | linear |
| Permanents | Pass-only walk | 40,025 | 809.4 | linear | 7,637 | 125.8 | linear |
| Permanents | One permanent changes | 42,767 | 568.7 | linear | 27,947 | 406.5 | linear |
| Permanents | An anthem enters | 377,115 | 296.6 | linear | 106,449 | 1,468.9 | linear |
| Permanents | A creature enters | 82,412 | 630.1 | linear | 68,815 | 600.4 | linear |
| Permanents | Legal list | 14,251 | 223.8 | linear | 19,695 | 255.3 | linear |
| Continuous effects | Pass at priority | 45,634 | 721.8 | linear | 4,063 | 27.9 | linear |
| Continuous effects | Pass-only walk | 43,792 | 1,631.3 | sublinear | 8,149 | 1,173.6 | linear |
| Continuous effects | One permanent changes | 186,717 | 40,622.3 | sublinear | 35,691 | 16,299.2 | linear |
| Continuous effects | An anthem enters | 371,741 | 38,921.9 | linear | 110,616 | 33,325.7 | linear |
| Continuous effects | A creature enters | 226,114 | 40,994.2 | sublinear | 85,697 | 32,406.6 | linear |
| Continuous effects | Legal list | 14,249 | 223.8 | linear | 18,982 | 991.2 | linear |
| Triggered abilities | Pass at priority | 45,634 | 721.8 | linear | 4,063 | 27.9 | linear |
| Triggered abilities | Pass-only walk | 39,393 | 298.6 | linear | 7,524 | 70.1 | linear |
| Triggered abilities | One permanent changes | 42,764 | 568.7 | linear | 27,088 | 366.2 | linear |
| Triggered abilities | An anthem enters | 377,203 | 453.2 | linear | 106,014 | 567.7 | linear |
| Triggered abilities | A creature enters | 82,501 | 826.5 | linear | 68,562 | 479.9 | linear |
| Triggered abilities | Legal list | 14,249 | 223.8 | linear | 18,910 | 279.6 | linear |
| Replacement effects | Pass at priority | 45,635 | 721.7 | linear | 4,014 | 36.3 | linear |
| Replacement effects | Pass-only walk | 39,497 | 313.3 | linear | 7,601 | 440.0 | linear |
| Replacement effects | One permanent changes | 42,762 | 754.1 | linear | 26,738 | 1,403.2 | linear |
| Replacement effects | An anthem enters | 380,852 | 961.2 | sublinear | 106,407 | 4,475.3 | linear |
| Replacement effects | A creature enters | 86,145 | 1,335.3 | sublinear | 68,814 | 1,942.0 | linear |
| Replacement effects | Legal list | 14,249 | 223.9 | linear | 18,393 | 1,305.3 | linear |
| Graveyard and exile | Pass at priority | 45,637 | 183.2 | linear | 4,102 | 16.9 | linear |
| Graveyard and exile | Pass-only walk | 39,390 | 1.3 | flat | 7,554 | 15.6 | linear |
| Graveyard and exile | One permanent changes | 42,769 | 563.7 | linear | 28,627 | -23.9 | sublinear |
| Graveyard and exile | An anthem enters | 377,110 | 223.9 | linear | 106,512 | 59.1 | linear |
| Graveyard and exile | A creature enters | 82,406 | 614.3 | linear | 69,180 | 57.3 | sublinear |
| Graveyard and exile | Legal list | 14,249 | 0.0 | flat | 20,361 | -22.7 | sublinear |
| Seats | Pass at priority | 45,837 | 6,842.6 | linear | 4,082 | 225.0 | sublinear |
| Seats | Pass-only walk | 46,904 | -795.3 | linear | 7,405 | -46.2 | flat |
| Seats | One permanent changes | 47,294 | 8,927.5 | linear | 26,696 | 3,473.0 | linear |
| Seats | An anthem enters | 472,728 | 76,350.0 | linear | 105,872 | 16,606.0 | linear |
| Seats | A creature enters | 95,648 | 17,210.8 | linear | 68,426 | 8,512.0 | linear |
| Seats | Legal list | 14,243 | 1,824.9 | linear | 18,554 | 1,966.5 | linear |

## Where the lines cross

Which engine is lower at the base, and whether the fitted lines cross further along the axis if the slopes hold. A crossing beyond the sweep is an extrapolation.

| Axis | Decision | Lower at base | If the slopes hold |
|---|---|---|---|
| Permanents | Pass at priority | dirac | dirac stays lower |
| Permanents | Pass-only walk | dirac | dirac stays lower |
| Permanents | One permanent changes | dirac | dirac stays lower |
| Permanents | An anthem enters | dirac | gaussian would be lower from about 271 permanents (beyond the sweep) |
| Permanents | A creature enters | dirac | dirac stays lower |
| Permanents | Legal list | gaussian | gaussian stays lower |
| Continuous effects | Pass at priority | dirac | dirac stays lower |
| Continuous effects | Pass-only walk | dirac | dirac stays lower |
| Continuous effects | One permanent changes | dirac | dirac stays lower |
| Continuous effects | An anthem enters | dirac | dirac stays lower |
| Continuous effects | A creature enters | dirac | dirac stays lower |
| Continuous effects | Legal list | gaussian | gaussian stays lower |
| Triggered abilities | Pass at priority | dirac | dirac stays lower |
| Triggered abilities | Pass-only walk | dirac | dirac stays lower |
| Triggered abilities | One permanent changes | dirac | dirac stays lower |
| Triggered abilities | An anthem enters | dirac | gaussian would be lower from about 2,368 watchers (beyond the sweep) |
| Triggered abilities | A creature enters | dirac | dirac stays lower |
| Triggered abilities | Legal list | gaussian | gaussian stays lower |
| Replacement effects | Pass at priority | dirac | dirac stays lower |
| Replacement effects | Pass-only walk | dirac | gaussian would be lower from about 252 sources (beyond the sweep) |
| Replacement effects | One permanent changes | dirac | gaussian would be lower from about 25 sources (beyond the sweep) |
| Replacement effects | An anthem enters | dirac | gaussian would be lower from about 78 sources (beyond the sweep) |
| Replacement effects | A creature enters | dirac | gaussian would be lower from about 29 sources (beyond the sweep) |
| Replacement effects | Legal list | gaussian | gaussian stays lower |
| Graveyard and exile | Pass at priority | dirac | dirac stays lower |
| Graveyard and exile | Pass-only walk | dirac | gaussian would be lower from about 2,226 cards (beyond the sweep) |
| Graveyard and exile | One permanent changes | dirac | dirac stays lower |
| Graveyard and exile | An anthem enters | dirac | dirac stays lower |
| Graveyard and exile | A creature enters | dirac | dirac stays lower |
| Graveyard and exile | Legal list | gaussian | dirac would be lower from about 269 cards (beyond the sweep) |
| Seats | Pass at priority | dirac | dirac stays lower |
| Seats | Pass-only walk | dirac | gaussian would be lower from about 57 seats (beyond the sweep) |
| Seats | One permanent changes | dirac | dirac stays lower |
| Seats | An anthem enters | dirac | dirac stays lower |
| Seats | A creature enters | dirac | dirac stays lower |
| Seats | Legal list | gaussian | gaussian stays lower |

For a pass, gaussian's line starts higher and climbs faster on every axis, so it would not cross below dirac's at any board size. Removing the growth named below would leave gaussian's pass near flat at its empty-board intercept (16,088 on the permanents fit, est.); that alone narrows the gap but does not close it, because dirac's empty-board pass is 2,980.

## Charts

### Permanents

![Pass at priority as permanents grow: gaussian 30,867, 45,635, 75,177, 134,283; dirac 3,490, 4,030, 5,248, 7,270](img/pass-at-priority-as-permanents-grow.svg)

### Continuous effects

![Pass at priority as continuous effects grow: gaussian 45,635, 48,521, 57,183, 91,831; dirac 4,030, 4,138, 4,600, 5,827](img/pass-at-priority-as-continuous-effects-grow.svg)

### Triggered abilities

![Pass at priority as triggered abilities grow: gaussian 45,635, 48,521, 57,183, 91,831; dirac 4,030, 4,138, 4,600, 5,827](img/pass-at-priority-as-triggered-abilities-grow.svg)

### Replacement effects

![Pass at priority as replacement effects grow: gaussian 45,635, 48,521, 57,183; dirac 4,030, 4,138, 4,600](img/pass-at-priority-as-replacement-effects-grow.svg)

### Graveyard and exile

![Pass at priority as graveyard and exile grow: gaussian 45,635, 54,797, 82,271; dirac 4,030, 5,041, 7,449](img/pass-at-priority-as-graveyard-and-exile-grow.svg)

### Seats

![Pass at priority as seats grow: gaussian 32,223, none, 45,635, 59,712, 73,148; dirac 3,580, 3,960, 4,030, none, none](img/pass-at-priority-as-seats-grow.svg)

### One permanent changes, with anthems in play

![One permanent changes as continuous effects grow: gaussian 42,764, 449,840, 902,819, 2,763,720; dirac 26,639, 106,939, 300,984, 1,077,334](img/one-permanent-changes-as-continuous-effects-grow.svg)

### Pass-only walk, with permanents

![Pass-only walk as permanents grow: gaussian 27,006, 39,390, 67,802, 139,207; dirac 5,900, 7,422, 11,626, 23,209](img/pass-only-walk-as-permanents-grow.svg)

## Where gaussian's cost grows though nothing changed

Each row names the functions whose self cost grows along an axis in a decision that does not change what they compute, from Callgrind profiles at the axis's two ends (gaussian [`2a89b8dadb`](https://github.com/mtg-by-numbers/gaussian/tree/2a89b8dadb1fc398ac89e99c57b0d4c8387d7ced)); ranked by their cost at the far end. Proposals only: no engine code was changed.

| Rank | Growth | Bench | Functions | Their cost, near end to far end | Structural fix |
|---:|---|---|---|---|---|
| 1 | With continuous effects in play, tapping one creature makes `chars` walk far beyond the tapped slot: about 40,600 more per anthem in play, though a tap changes no characteristic | `scale_tap`, continuous effects 0 to 64 | `gx_view::chars::refresh`, `gx_view::ce::entry_from_bytes` | 19,475 to 2,710,532 | Keep the walk to the dirty slots. Check first whether `ce`'s CHANGED flag (set when the entry checksum moves, `ce.rs` refresh) or `chars`'s `seed` widens R to every live slot when entries exist. Then mask dirtiness by facet: a `ce` entry records the facets its filter reads (an anthem reads types and controller, never `TAPPED`), so a tap re-walks no entry; where a slot is re-walked, apply only the entries whose filter can match it, and decode each `CeEntry` once per refresh instead of once per pass over the entries. |
| 2 | An anthem entering costs about 284,000 in `chars` whatever the board's size: a rebuild over the whole layout, not over the creatures it affects | `scale_anthem`, permanents 5 to 40 | `gx_view::chars::refresh` | 284,267 to 309,043 | A new `ce` entry dirties only the slots its filter can match (permanents on the battlefield, read from the battlefield zone's members), instead of starting a full rebuild over all S slots. |
| 3 | A one-slot change refreshes `chars` over every live object, graveyard and exile included | `scale_tap`, graveyard and exile 0 to 200 | `gx_view::chars::refresh` | 19,475 to 112,341 | The dirty-slot list (audit P1 and P9): `emit` appends each slot it touches, `chars` walks only listed slots, and a card in a graveyard or exile is never visited by a battlefield change. |
| 4 | Every posed decision walks every controlled permanent for activated abilities | `scale_pass`, permanents 5 to 40 | `gx_core::control::activate::controlled`, `gx_view::chars::entry_at`, `gx_view::chars::get`, `gx_core::control::activate::list`, `gx_core::control::activate::potential` | 12,314 to 80,496 | A per-seat set of permanents with an activated ability (and one of mana sources), kept in `derived` and changed only when a `chars` entry changes (audit P4's `cast_cand` and `mana_potential`); a pose lists from the set, and `controlled` is computed once per enumeration, not three times. |
| 5 | Declaring attackers costs more per creature as creatures are added | `scale_turn`, permanents 5 to 40 | `gx_core::control::combat::unit`, `gx_core::control::combat::attack::options` | 7,949 to 74,564 | Build the attack-candidate set once per declaration (untapped, not summoning-sick creatures, as one bitset from `chars`) and list options from it, instead of re-deriving each candidate per option. |
| 6 | State-based-action candidates are rebuilt at every pass, over every live object | `scale_pass`, graveyard and exile 0 to 200 | `gx_view::sba_cand::refresh`, `gx_view::sba_cand::obj_bits` | 11,762 to 48,398 | Audit P2: recompute `obj_bits` for dirty slots only and flip their bits in the check sets, and let a pass (control events only) leave the facets `sba_cand` reads untouched, so a pass refreshes nothing. |
| 7 | The trigger and replacement indexes rebuild on every zone move | `scale_enter`, graveyard and exile 0 to 200 | `gx_view::trig_index::refresh`, `gx_view::repl_index::refresh` | 14,514 to 23,383 | Audit P1: unlink and relink the entries of the slots whose `chars` entry changed instead of clearing the index and rescanning all slots. |

## Where dirac's Commander-pod cost goes

dirac's gate loop for Commander pods (gate BenchmarkTransitionEDH4's loop: 16 Commander pods, random policy, rules only) costs 621,301 per transition, at gorge [`28d54c578e`](https://github.com/adams-shaun/gorge/tree/28d54c578e2addac839f9cc5b159087290a9160e), Callgrind differenced at 200 and 1000 transitions. Self cost grouped by function name (each function counted once, so the groups sum to the total):

| Group | Ir per transition | Share |
|---|---:|---:|
| characteristics and filters | 371,048 | 59.7% |
| other | 98,079 | 15.8% |
| state-based checks | 83,541 | 13.4% |
| payability | 42,730 | 6.9% |
| legal listing | 17,894 | 2.9% |
| triggers | 8,008 | 1.3% |

Inclusive cost of its main entry points (they overlap: state-based checks and the option list both call the characteristic functions):

| Function | Ir per transition | Share |
|---|---:|---:|
| `sba` | 278,687 | 44.9% |
| `sbaBoard` | 200,524 | 32.3% |
| `posePriority` | 168,177 | 27.1% |
| `priorityOptions` | 144,658 | 23.3% |
| `activateOffers` | 109,628 | 17.6% |
| `availForMode` | 75,837 | 12.2% |
| `manaPCGen` | 71,195 | 11.5% |
| `typesCalc` | 163,765 | 26.4% |
| `chars` | 112,332 | 18.1% |
| `kwGen` | 99,329 | 16.0% |
| `ptGen` | 59,552 | 9.6% |
| `Apply` | 57,662 | 9.3% |

![dirac Commander pod by group: state-based checks 83,541; triggers 8,008; payability 42,730; legal listing 17,894; characteristics and filters 371,048; other 98,079](img/dirac-commander-pod-by-group.svg)

dirac recomputes characteristics on demand: its state-based board scan and its option list each walk the battlefield and derive types, keywords and power and toughness through every static in play. In the sweep this shows as dirac's land play growing with anthems in play and its re-posed option list growing with every permanent, while its pass stays nearly flat.

## What could not be measured

- **Seats above four on dirac.** dirac has one build with four seat slots (`MaxSeats`); its seats axis is 2, 3 and 4.
- **A tap on dirac.** No dirac decision taps a permanent by itself (it pays mana itself), so its one-permanent change is a land play, the nearest decision.
- **Casts on gaussian.** The suite's stub spell is not a permanent spell, so gaussian's anthem and creature enter directly (the zone move a resolving permanent spell ends in), while dirac's are cast and resolved. Their slopes compare; their levels do not.
- **A counter.** No counter decision was built; the tap stands for a change to one permanent.
- **Real cards on gaussian.** The compiled real cards carry no static, triggered or replacement abilities yet, so gaussian's boards use stub cards.
- **dirac's graveyard axis.** Its decks differ per point (the extra cards are deck cards), so its position differs slightly; its one-permanent change and option list at 200 cards are lower than at 50 for that reason, not because the cards make them cheaper.

## Method and sources

Generated by `tools/bench/page.py` from [`bench-scaling.json`](../hld/spec/bench-scaling.json); do not edit by hand. The sweep runs with `python3 tools/bench/scale.py` (gaussian through `gx-bench --scale`, the `scale_*` benches of `crates/gx-bench/src/scale.rs`; dirac through an untracked driver copy built from gorge at the recorded commit, `-mode scale`). The registered `scale_*` benches are the base points at four and eight seats; they are listed by `gx-bench --list-scale` and are not in the suite run that writes the committed baseline. Commits: gaussian [`2a89b8dadb`](https://github.com/mtg-by-numbers/gaussian/tree/2a89b8dadb1fc398ac89e99c57b0d4c8387d7ced); dirac at gorge [`28d54c578e`](https://github.com/adams-shaun/gorge/tree/28d54c578e2addac839f9cc5b159087290a9160e).
