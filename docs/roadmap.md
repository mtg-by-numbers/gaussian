# Roadmap: where the build is today

One chart of the whole buildout, with a line at "we are here". The target is a
mostly playable four-seat Commander engine by 2026-12-31; what comes after that
date is in [everything in](hld/15-everything-in.md).

![Buildout: what is done, what is in work, what is planned](img/roadmap.svg)

## Waves

<!-- waves -->

## How to read it

<details>
<summary>Full numbers: how to read it, 6 rows</summary>

| Mark | Meaning |
|---|---|
| Solid bar | Finished work, or the time already spent on work still open |
| Pale bar | The time left on work that has started |
| Grey bar | Planned work that has not started |
| Arrow at the end | The work continues past the milestone |
| Vertical line | We are here: the time the data was last updated |
| Broken axis | The first day is drawn by the hour, later days by the day |

</details>

A solid bar shows time, not how complete the work is. The **Measure** column
carries the count that says how complete it is, where one exists. End dates
after the line are estimates by the project lead; they move when the data file
is updated.

## The same data as a table

<details>
<summary>Every workstream as a table: state, dates and measure, one row each</summary>

<!-- roadmap-table:begin -->
As of 2026-12-03 18:27 UTC.

| Area | Workstream | State | Start | End | Measure |
|---|---|---|---|---|---|
| Foundation | Design docs: a home for every rule id | done | Nov 29 03:04 | Nov 29 05:30 | 3,329 rule ids homed |
| Foundation | Workspace, gate and CI | done | Nov 29 05:30 | Nov 29 05:45 | one required check |
| Foundation | Merge queue: gate groups, batches, lab | in work | Nov 29 23:53 | Dec 04 | gate groups, lab, pins; pins skipped, pages gated |
| Foundation | Derived pins: one writer, the pins workflow | done | Dec 01 01:00 | Dec 01 02:03 | pins workflow finds cargo |
| Foundation | Store, events, journal, program | done | Nov 29 05:37 | Nov 29 07:12 | waves 1 and 2 |
| Foundation | Control stack and turn structure | done | Nov 29 07:30 | Nov 29 08:20 | wave 3 |
| Foundation | Replay of whole logs: every folded kind | done | Dec 02 18:00 | Dec 03 05:09 | every folded kind & open undo marks replay |
| Foundation | Subgames: Nest layout (gx-state) | planned | Dec 15 | Dec 31 and on | gx-state::nest stub |
| Foundation | Facts word and engine link registry (D-ARCH1) | in work | Dec 03 | Dec 09 | facts word, monstrous & phasing bits, canon; links pending |
| Foundation | Runtime target LKI: frame tail, one kind (D-LKI1 A) | in work | Dec 03 | Dec 09 | frame tail, TargetLki, readers & guards in; scenarios next |
| Foundation | Card data as a Bazel repository rule (#479) | in work | Dec 03 | Dec 09 | oracle.bzl, front, bench & compile; gate & census next |
| Rules machinery | Replacement, layers, triggers, SBA, casting | done | Nov 29 08:30 | Nov 29 11:25 | fixes in review round |
| Rules machinery | Combat, keywords, players leaving | done | Nov 29 10:56 | Nov 29 11:45 | 48 keyword bits |
| Rules machinery | Leaving the game, deathtouch mark | done | Nov 29 23:31 | Nov 30 08:49 | 800.4a batches, 704.5h mark |
| Rules machinery | Departure chain and deferred concessions | done | Dec 02 22:30 | Dec 03 18:27 | two-batch leave, shields first, bounded, deferred concede |
| Rules machinery | Commander | in work | Nov 29 12:02 | Dec 03 | identity & life cost, mana, filter, LKI, costmods |
| Rules machinery | Attachments, control change, protection | done | Nov 29 13:40 | Nov 29 21:56 | attach, protect, control change in |
| Rules machinery | Combat requirements and costs | done | Dec 01 20:00 | Dec 01 20:29 | block-requirement solver, attack and block costs |
| Rules machinery | Exchange control | done | Dec 01 20:00 | Dec 01 20:29 | two layer-2 control effects |
| Rules machinery | Prevention and regeneration shields | in work | Dec 02 19:00 | Dec 09 | shields, split floor, regen, prog repls; lowering pending |
| Rules machinery | Copies, faces, the remaining keywords | in work | Nov 29 13:50 | Dec 31 and on | morph, ward life, convoke, unearth, monstrous, phasing |
| Rules machinery | Class, Case and Prototype layouts | in work | Nov 30 | Dec 09 | prototype & class compiled, copy tests; case pending |
| Rules machinery | Monarch and initiative designations | in work | Nov 30 | Dec 09 | monarch statics compiled; initiative lowering pending |
| Rules machinery | MDFC lands and DFC transform | in work | Nov 30 | Dec 09 | engine + restamps in; card lowering pending |
| Rules machinery | Battles and Sieges | done | Dec 01 20:00 | Dec 01 22:06 | stored protector, zero-defense SBA, defeat trigger |
| Rules machinery | Layer dependency order (CR 613.8) | done | Dec 02 23:00 | Dec 03 04:52 | layers 2, 4, 6 and 7a to 7d in dependency order |
| Cards | Front end: proof of concept | done | Nov 29 11:30 | Nov 29 12:21 | parser release read |
| Cards | Lowering card text, family by family | in work | Nov 29 12:21 | Dec 31 and on | 6,897 of 31,593 cards compile |
| Cards | Triggered abilities from real cards | done | Nov 29 14:29 | Nov 29 15:01 | through the trigger path |
| Cards | Ability targets and costs | done | Nov 29 15:08 | Nov 29 15:09 | sacrifice, discard, life costs |
| Cards | Subtypes in faces, filters, layer 4 | done | Nov 29 15:41 | Nov 29 15:47 | another-target filters in |
| Cards | Static abilities from card text | done | Nov 29 16:45 | Nov 29 17:31 | pump and keyword grants |
| Cards | Token making from card text | done | Nov 29 19:20 | Nov 29 19:34 | fixed, counted and X recipes |
| Cards | Continuous effects a spell makes | done | Nov 29 19:34 | Nov 29 19:53 | until end of turn, targets |
| Cards | Wave 10 families: enter, any-of, arith, if and may | done | Nov 30 05:30 | Nov 30 21:59 | enter, any-of, arith, if/may, library |
| Cards | Wave 11 phase 0: pay from the pool, fixes | done | Nov 30 05:49 | Nov 30 21:38 | nine items in, refs designed; real lists with stand-ins |
| Cards | Precon decks: card families and substitution | in work | Dec 02 07:18 | Dec 09 | choices, escalate, CDA parts, dies-target, trigger player |
| Cards | Milestone M1: four precon decks, every card real | in work | Dec 02 05:54 | Dec 16 | verdict tests; CDA parts, identity life, event player in |
| Wave 11 and 12 | Seams: nine families in their own files | done | Nov 30 20:00 | Nov 30 21:59 | nine files, no behaviour change |
| Wave 11 and 12 | Cycling: abilities from a hand | done | Nov 30 20:00 | Dec 01 01:17 | cycling and hand abilities in |
| Wave 11 and 12 | Characteristic-defining and type-changing | in work | Nov 30 20:00 | Dec 09 | counted P/T CDAs & static parts compiled; other CDAs next |
| Wave 11 and 12 | Optional payments | in work | Nov 30 20:00 | Dec 09 | kicker, multikicker, kicked reads; targets pending |
| Wave 11 and 12 | Entry grants: other permanents enter with counters | done | Dec 02 17:00 | Dec 02 19:59 | engine, lowering, real-card wiring |
| Wave 11 and 12 | Entry choices: as this enters, choose | in work | Dec 03 03:00 | Dec 09 | entry choices, APNAP, 614.12 projection; lowering pending |
| Wave 11 and 12 | Conditional statics and activation conditions | in work | Dec 02 19:00 | Dec 09 | untapped, controls-N walk, cmdr, life, unless; lowering |
| Wave 11 and 12 | Library looks: look, take, reveal until | done | Dec 02 20:00 | Dec 03 01:46 | look, take, reveal-until ops, lowering & compile |
| Wave 11 and 12 | Casting from other zones, flashback | done | Nov 30 20:00 | Nov 30 23:02 | flashback, own reductions |
| Wave 11 and 12 | For each player | done | Nov 30 20:00 | Nov 30 23:04 | each player, each opponent |
| Wave 11 and 12 | More mana, restricted mana | done | Nov 30 20:00 | Dec 01 01:17 | chosen type, restricted mana |
| Wave 11 and 12 | Damage triggers | done | Nov 30 23:00 | Nov 30 23:52 | combat damage as a trigger |
| Wave 11 and 12 | Damage triggers per recipient | done | Dec 02 20:00 | Dec 02 21:58 | one trigger per damaged recipient |
| Wave 11 and 12 | Discard | in work | Nov 30 23:00 | Dec 09 | routine ops in; discard trigger stub |
| Wave 11 and 12 | Rule-changing statics | done | Nov 30 23:00 | Dec 01 00:25 | can't attack, block, be blocked |
| Wave 11 and 12 | Event references | in work | Dec 01 | Dec 09 | player & object subjects compiled, group sum; amount next |
| Wave 11 and 12 | Object properties | in work | Dec 01 | Dec 09 | attached-to, host, LKI host, group sum, target damage |
| Wave 11 and 12 | Target opponent | done | Nov 30 23:00 | Dec 01 02:21 | opponent and planeswalker targets |
| Wave 11 and 12 | Modal spells | done | Dec 01 | Dec 01 19:31 | choose one with a target per mode |
| Wave 11 and 12 | Several modes, escalate and trigger modes | done | Dec 03 00:00 | Dec 03 01:58 | multi-mode cast, escalate surcharge, trigger modes |
| Proof | Scenario ledger: rules proven by mutants | in work | Nov 29 05:54 | Dec 31 and on | 600 of 3,329 rule ids |
| Proof | CR compliance wave 1: twelve lanes | done | Nov 30 23:00 | Dec 01 01:59 | 273 more rule ids follow |
| Proof | CR compliance wave 2: fourteen lanes | in work | Dec 01 02:05 | Dec 05 | CR bundles, rule-map gx status, expect & mutant sweeps |
| Proof | Proof strength: red-first, scoped & prod mutants | done | Dec 02 02:23 | Dec 02 09:11 | red-first gate, scoped & prod mutants, proving page |
| Proof | Corpus line coverage (tools/coverage) | done | Dec 02 05:00 | Dec 02 11:07 | LCOV, ever-covered ratchet, mutant join, pins & page |
| Proof | Reviews and audits of main | in work | Nov 29 08:00 | Dec 31 and on | review bundles, audit sweeps, freeze & seat-view checks |
| Proof | Cross-engine state comparison | in work | Nov 29 22:16 | Dec 17 | canonical order, facts/ring_bearer canon, facet diff |
| Proof | Cross-engine harness (gx-oracle) | in work | Dec 02 | Dec 17 | adapters, parity runner, mode 9, attack-tax & Go canon |
| Proof | Portable heuristic and BotView (xengine) | done | Dec 02 10:16 | Dec 02 15:19 | BotView v1, Rust & Go xcanon, 3 adapters, parity row |
| Proof | Analytics: ledger, reach, speed over time | done | Nov 29 14:40 | Dec 02 | tiles per measure, keyed rows, proving & coverage |
| Speed | Bench suite and structural passes | in work | Nov 29 10:32 | Dec 31 and on | 10,583 instr. per decision |
| Speed | Scale rows: layers, clear kinds, 10 v 10 combat | done | Dec 02 21:00 | Dec 02 22:20 | layers, clear-kind, 10 v 10 combat |
| Speed | Search sim and random play | done | Nov 29 12:30 | Nov 29 13:45 | measured on both engines |
| Speed | Automatic mana payment | done | Nov 29 12:30 | Nov 29 13:20 | per-game option, off by default |
| Speed | Merge gate on instruction counts | done | Nov 29 15:18 | Nov 30 20:34 | 15 rows, Ir only, in queue |
| Speed | Bench baseline over the wave-11 families | done | Nov 30 23:53 | Dec 01 02:14 | new baseline; real_cmdr_game@4 gated |
| Speed | Cross-engine performance comparison | done | Dec 02 02:30 | Dec 02 04:58 | tools/xengine harness; four-engine wall-clock doc |
| Speed | Profiling and lazy card loading | in work | Dec 02 06:09 | Dec 09 | profilers, lazy index, whole & statics_dirty1 rows |
| Speed | Structural speed passes (PF queue) | in work | Dec 02 23:00 | Dec 09 | free bitmap, flex buckets, replace sizing, bounded leave |
| Speed | Search tree and determinisation (gx-search) | planned | Dec 05 | Dec 31 and on | determinise, fork, tree stubs |
| Speed | Nets and SIMD kernels | planned | Dec 17 | Dec 31 and on | evaluator trait, int8 net, SIMD; after M1 |
| Play | Server and browser client | in work | Nov 29 13:00 | Dec 03 | lobby, art, convoke labels, bots, deferred concede |
| Play | Bot policies (gx-policy) | done | Dec 02 04:59 | Dec 02 12:15 | five baselines, fixed-deck test, obs sinks, hub docs |
| Play | Browser WASM client (gx-client) | planned | Dec 05 | Dec 31 and on | term.rs built; wasm.rs stub |
| Play | Four-seat Commander games, real decks | in work | Nov 29 18:22 | Dec 31 | fixed 4-deck bench, M1 verdict & sub lists, browser |
| Docs | Site pages in step with main | in work | Nov 29 03:04 | Dec 31 and on | synced each wave |

Measures filled from the data: bench counts at `921ff6e8f4`; ledger and census counts at `56138f5e70` ([manifest](hld/spec/bench-manifest.json)).
<!-- roadmap-table:end -->

</details>

## Where each number comes from

| Number | Source |
|---|---|
| Rule ids homed | [`tools/spike/check.py`](../tools/spike/check.py) over the rule-group docs |
| Rule ids that follow | The scenario ledger, [scenarios](hld/16-scenarios.md): a scenario counts only when a wrong engine fails it |
| Cards that compile | The front-end census test over the pinned parser release, [IR and program](hld/02-ir-program-filters.md) |
| Instructions per decision | [Benchmark results](bench/methods.md#bench-results), the four-seat transition |
| Review findings | [Reports](reports/README.md) |

The rule ids that follow and the compiled count are read from the newest row of
[analytics](analytics.md) (`docs/hld/spec/analytics.json`), never typed.

## Keeping it current

The chart and the table are generated from [`roadmap.json`](roadmap.json) by
[`tools/site/roadmap.py`](../tools/site/roadmap.py). Update the data file and
its `as_of` time, run the tool, and commit all three.
