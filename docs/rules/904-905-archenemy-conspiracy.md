# CR 904 to 905 Archenemy and Conspiracy Draft

Both variants are out of scope. Archenemy needs a team of one against a team
(CR 904.2), a scheme deck in the command zone and, in its Commander option, a
shared team life total; the store has no team record. Conspiracy Draft needs a
draft with its own actions (CR 905.2) and no draft is part of the suite.
Mechanism context: [multiplayer and Commander](../hld/13-multiplayer.md).
Terms: [glossary](../glossary.md).

## Rule map

| CR | Subject | Home | Mechanism | gorge |
|---|---|---|---|---|
| 904-904.11 | Archenemy: teams, scheme deck, setting schemes in motion | none: needs teams and a scheme deck; no supported format | `out-of-scope` | not-impl: host offers no such variant |
| 904.12-904.12c | Supervillain Rumble option | none: needs scheme decks; no supported format | `out-of-scope` | not-impl |
| 904.13-904.13d | Archenemy Commander option: shared team life | none: needs a team record with shared life | `out-of-scope` | not-impl |
| 905-905.6 | Conspiracy Draft: draft-time abilities, conspiracy cards in the command zone | none: no draft in the suite | `out-of-scope` | not-impl: no draft |

## How the reference engines do it

```mermaid
xychart-beta
  title "CR 904 to 905: rule ids each engine's source names"
  x-axis ["gorge rows", "phase.rs cites", "Forge cites", "XMage cites"]
  y-axis "rule ids" 0 --> 40
  bar [36, 23, 2, 1]
```

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | coverage rows for 904, 905 | absent | Every row not implemented and unreachable from its host. |
| Forge | none read | not established | Two citations of 904; not read. |
| XMage | none read | not established | One citation of 904; not read. |
| phase.rs | none read | not established | Cites 904 eighteen times and 905 five times; not read. |

## Scenarios

| Scenario | Proves |
|---|---|
| A game requested with an Archenemy or Conspiracy format is refused at build time with the variant named | 904, 905 out of scope |

## Glossary additions

None.
