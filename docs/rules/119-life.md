# CR 119 Life

A life total is the seat's `LIFE` facet, written only by the `GainLife` and
`LoseLife` events. Setting a life total and exchanging totals are routines that
compute the difference and emit one of those two events, so every "gain" and
"lose" trigger and replacement sees them (CR 119.5). Mechanisms:
[events](../hld/03-events-journal.md), [replacement](../hld/07-replacement.md),
[state-based actions](../hld/09-sba.md). Terms: [glossary](../glossary.md).

## Mechanism

```mermaid
flowchart TB
  src[op: GAIN_LIFE, LOSE_LIFE, SET_LIFE, EXCHANGE_LIFE, PAY_LIFE] --> k{kind}
  k -- set to n --> d[delta = n - life]
  k -- exchange --> x[two deltas, one per seat]
  k -- pay n --> pc{life >= n or n == 0?<br/>119.4, 119.4b}
  pc -- no --> ill[cost cannot be paid]
  d --> g{delta sign}
  x --> g
  g -- "+" --> cg{can't gain? 119.7}
  g -- "-" --> cl{can't lose? 119.8}
  cg -- allowed --> ge[repl_index: GainLife] --> e1[emit GainLife]
  cl -- allowed --> le[repl_index: LoseLife] --> e2[emit LoseLife]
  e1 --> t[trig_index: one event per gain, 119.9]
  e2 --> s[sba_cand: life <= 0, 704.5a]
```

| Facet | Read | Written |
|---|---|---|
| `LIFE` | yes | `GainLife`, `LoseLife` |
| `LIFE_TALLY` (life gained and lost this turn) | yes, "this turn" conditions | same events |
| `CE` can't-gain and can't-lose effects | through `chars` player rows | no |

Cost: one `repl_index` probe and one event per change; an exchange is two.

## Rule map

| CR | Subject | Home | Mechanism | gorge |
|---|---|---|---|---|
| 119 | Group title | none | `definition` | none |
| 119.1 | Starting life 20; variants differ | `gx-core::control::game` Start stage, from the format table | `table` | follows |
| 119.1a | Two-Headed Giant team life 30 | none: Two-Headed Giant is not supported | `out-of-scope` | follows |
| 119.1b | Vanguard life modifier | none: Vanguard is not supported | `out-of-scope` | follows |
| 119.1c | Commander starting life 40 | `gx-prog::table` format table | `table` | follows |
| 119.1d | Brawl starting life | `gx-prog::table` format table | `table` | follows |
| 119.1e | Archenemy starting life | none: Archenemy is not supported | `out-of-scope` | follows |
| 119.2 | Damage to a player normally causes life loss | `gx-core::exec` `DEAL_DAMAGE` results stage (120.3a) | `op` | follows |
| 119.3 | Gaining or losing life adjusts the total | `gx-state::event` `GainLife`, `LoseLife` | `event` | follows |
| 119.4 | Paying life needs a total at least that large | `gx-core::cost` life-payment check | `check` | follows |
| 119.4a | Two-Headed Giant team life payment | none: Two-Headed Giant is not supported | `out-of-scope` | follows |
| 119.4b | Paying 0 life is always possible | `gx-core::cost` life-payment check, zero branch | `check` | follows |
| 119.5 | Setting a life total is a gain or loss of the difference | `gx-core::exec` `SET_LIFE` op emits the difference | `op` | follows |
| 119.6 | 0 or less life loses as a state-based action | `gx-core::control::sba` (704.5a) | `check` | follows |
| 119.7 | Can't gain life: no exchange raising the total | `gx-core::exec` `EXCHANGE_LIFE` checks both directions first | `op` | partial: exchange path not verified |
| 119.8 | Can't lose life: no exchange lowering the total | `gx-core::exec` `EXCHANGE_LIFE` checks both directions first | `op` | not-impl: effect-granted can't-lose noted only |
| 119.9 | "Whenever a player gains life" triggers once per gain event | `gx-core::trigger` one match per `GainLife` | `index` | follows |
| 119.10 | "If a player would gain life" applies once per gain event | `gx-core::replace` one application per `GainLife` | `index` | follows |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`effSetLife`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/life.go), [`emitLifeReplacement`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/replacement_life.go), [`flushLifelinkBatch`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/lifelink_batch.go) | follows 15 of 17 rows, partial 1, not-impl 1 | Coverage rows: setting life emits the difference; lifelink gains are one event per source per damage event; the exchange under can't-gain is unverified and can't-lose from effects is not enforced. |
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

## Glossary additions

None.
