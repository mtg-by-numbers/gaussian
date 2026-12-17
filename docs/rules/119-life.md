# CR 119 Life

A life total is the seat's `LIFE` facet, written only by the `GainLife` and
`LoseLife` events. Setting a life total and exchanging totals are routines that
compute the difference and emit one of those two events, so every "gain" and
"lose" trigger and replacement sees them (CR 119.5). Mechanisms:
[events](../hld/03-events-journal.md), [replacement](../hld/07-replacement.md),
[state-based actions](../hld/09-sba.md). Terms: [glossary](../glossary.md).

## Mechanism

![Flow for CR 119 from life op to sba_cand: 13 boxes, coloured steps, decisions and stores.](img/119-life-1.svg)

The ops are `GAIN_LIFE`, `LOSE_LIFE`, `SET_LIFE`, `EXCHANGE_LIFE` and `PAY_LIFE`;
paying needs life at least n, and paying 0 always succeeds (119.4, 119.4b).
Can't-gain and can't-lose effects stop the change (119.7, 119.8); otherwise `act`
probes `repl_index` and emits one event per change, so each gain triggers once
(119.9) and a total at 0 or less meets `sba_cand` (704.5a).

| Facet | Read | Written |
|---|---|---|
| `LIFE` | yes | `GainLife`, `LoseLife` |
| `LIFE_TALLY` (life gained and lost this turn) | yes, "this turn" conditions | same events |
| `CE` can't-gain and can't-lose effects | through the layer walk's `player` pass | no |

Cost: one `repl_index` probe and one event per change; an exchange is two.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 119 | Group title | none | `definition` | none |
| 119.1 | Starting life 20; variants differ | `gx-core::control::game` `start_inner` reading `gx_prog::format::Format::life`; the seat fact `START_LIFE` (`gx_state::facts`, written by the `GameSetup` batch, and by a scenario's written position); the "as long as you have at least `n` more life than your starting life total" static condition (`gx_ir::statics::StaticCond::LifeOverStart`, decided by `gx_view::chars::scope` `cond_holds` against that seat fact) | `table` | follows; gx follows |
| 119.1a | Two-Headed Giant team life 30 | `gx-core::control::game` start: team life in the seat record team field; plan: [15](../hld/15-everything-in.md) | `deferred` | follows; gx deferred |
| 119.1b | Vanguard life modifier | `gx-core::control::game` start: the seat record life modifier; plan: [15](../hld/15-everything-in.md) | `deferred` | follows; gx deferred |
| 119.1c | Commander starting life 40 | `gx-prog::format` format table (Commander row); `gx-core::control::game` `start_inner`; the seat fact `START_LIFE` (`gx_state::facts`, written by the `GameSetup` batch, and by a scenario's written position); the "as long as you have at least `n` more life than your starting life total" static condition (`gx_ir::statics::StaticCond::LifeOverStart`, decided by `gx_view::chars::scope` `cond_holds` against that seat fact) | `table` | follows; gx follows |
| 119.1d | Brawl starting life | `gx-prog::format` format table (Brawl row); `gx-core::control::game` `start_inner` | `table` | follows; gx follows |
| 119.1e | Archenemy starting life | `gx-core::control::game` start: archenemy life; plan: [15](../hld/15-everything-in.md) | `deferred` | follows; gx deferred |
| 119.2 | Damage to a player normally causes life loss | `gx-core::exec` `DEAL_DAMAGE` results stage (120.3a); the simultaneous damage of one batch to a seat is one loss of life, so a "whenever an opponent loses life" row triggers once with the sum (CR 603.2c, 510.2; `gx-core::trigger::dmgtrig::fold_loss`; scenario `simultaneous-combat-damage-is-one-opponent-life-loss-event`, mutant `LifeLossTriggersPerSource`) | `op` | follows; gx follows |
| 119.3 | Gaining or losing life adjusts the total | `gx-state::event` `GainLife`, `LoseLife`; the life-lost tally answers "an opponent lost life this turn" (scenario `an-opponent-who-lost-life-this-turn-satisfies-the-end-step-if`, mutant `OpponentHistoryReadsController`); the controller's own life-gained and life-lost tallies answer "the amount of life you gained (lost) this turn" and "if you gained (lost) life this turn" on real cards (`gx-front::lower::lanes::m1p_history`, `Expr::TurnHistory` of the controller; scenarios `a-real-end-step-if-reads-only-its-controllers-life-gain`, `a-real-spell-counts-the-life-its-controller-gained-this-turn`, `a-real-ability-counts-the-life-its-controller-lost-this-turn`, mutant `OwnLifeHistoryEverySeat`) | `event` | follows; gx follows |
| 119.4 | Paying life needs a total at least that large | `gx-core::cost` life-payment check | `check` | follows; gx follows |
| 119.4a | Two-Headed Giant team life payment | `gx-core::cost` team life payment; plan: [15](../hld/15-everything-in.md) | `deferred` | follows; gx deferred |
| 119.4b | Paying 0 life is always possible | `gx-core::cost` life-payment check, zero branch | `check` | follows: an activation's 0-life cost leg pays at any life and emits no `LoseLife` (`scenarios/119/paying-zero-life-at-negative-life.scn`, `scenarios/119/paying-zero-life-emits-no-lose-life.scn`); gx follows |
| 119.5 | Setting a life total is a gain or loss of the difference | `gx-core::exec` `SET_LIFE` op emits the difference | `op` | follows; gx follows |
| 119.6 | 0 or less life loses as a state-based action | `gx-core::control::sba` (`sba/rows.rs:113`, 704.5a) | `check` | follows; gx follows |
| 119.7 | Can't gain life: no exchange raising the total | `gx-core::exec` `EXCHANGE_LIFE` probes both events for a can't effect first | `op` | follows: the exchange is refused whole when a can't-gain effect stops its gain; gx follows |
| 119.8 | Can't lose life: no exchange lowering the total | `gx-core::exec` `EXCHANGE_LIFE` checks both directions first; `gx-core::control::pay` `can_pay_life` (life total, then `life_loss_prohibited`, which probes one `LoseLife` row; CR 118.12, 614.17c) gates every life payment and listing: life legs, Phyrexian options in an activation and a cast (`spare_life` for the searches) | `op` | follows: the exchange is refused whole when a can't-lose effect stops its loss; a life cost is not payable under a `class::CANT` loss replacement, and a payment whose row is dropped pays nothing (`crates/gx-core/tests/ward_life.rs`, `scenarios/702/ward-pay-life-that-cannot-be-lost.scn`, `scenarios/107/a-phyrexian-ability-symbol-is-not-offered-as-life-that-cannot-be-lost.scn`, `crates/gx-core/tests/hybrid_phyrexian.rs`); gx follows |
| 119.9 | "Whenever a player gains life" triggers once per gain event; one lifelink source's damage to several recipients is one event (`scenarios/702/a-lifelink-source-dealing-damage-to-two-creatures-gains-once.scn`) | `gx-core::trigger` one match per `GainLife`; `gx-core::replace::lifelink` | `index` | follows; gx follows |
| 119.10 | "If a player would gain life" applies once per gain event | `gx-core::replace` one application per `GainLife` (`scenarios/119/a-gain-of-zero-is-not-a-gain.scn`, `ZeroGainCounts`) | `index` | follows; gx follows |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`effSetLife`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/life.go), [`emitLifeReplacement`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/replacement_life.go), [`flushLifelinkBatch`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/lifelink_batch.go) | follows 17 of 17 rows | Coverage rows: setting life emits the difference; lifelink gains are one event per source per damage event; the exchange under can't-gain is unverified and can't-lose from effects is not enforced. |
| Forge | 2 cites | not established | No behaviour read for this doc. |
| XMage | 2 cites | not established | No behaviour read for this doc. |
| phase.rs | 12 cites | not established | No behaviour read for this doc. |

## Scenarios

| Scenario | Proves |
|---|---|
| Set life to 10 from 14 with a "whenever you lose life" trigger: one trigger, loss of 4 | 119.5, 119.3 |
| Exchange life totals while one seat can't gain life: no exchange happens | 119.7 |
| Pay 0 life at 0 life with a can't-pay-life effect: legal | 119.4b |
| Lifelink creature and spell gain in one turn: two gain events, two triggers | 119.9 |
| Commander game: each seat starts at 40 | 119.1c |
