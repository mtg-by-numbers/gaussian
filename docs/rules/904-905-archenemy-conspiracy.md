# CR 904 to 905 Archenemy and Conspiracy Draft

Both variants are `deferred` (D23): they land later, additively, through the
plan in [15](../hld/15-everything-in.md). Archenemy needs a team of one against a team (CR 904.2), which uses
the seat record's reserved team field; a scheme deck, which uses the reserved
scheme deck zone; and, in its Commander option, a shared team life total read
through the team field. Conspiracy Draft needs draft-time actions (CR 905.2),
recorded at game setup by `gx-prog::format`, and conspiracies in the command
zone, which `control::game` reads before the first turn.
Mechanism context: [multiplayer and Commander](../hld/13-multiplayer.md).
Terms: [glossary](../glossary.md).

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 904-904.11 | Archenemy: teams, scheme deck, setting schemes in motion | `gx-prog::format` Archenemy row; scheme deck zone, team field and the scheme routine in `gx-core::control::step` ([15](../hld/15-everything-in.md)) | `deferred` | not-impl: host offers no such variant |
| 904.12-904.12c | Supervillain Rumble option | `gx-prog::format` option row over the scheme deck zone ([15](../hld/15-everything-in.md)) | `deferred` | not-impl |
| 904.13-904.13d | Archenemy Commander option: shared team life | `gx-state::store` team field and shared life read; `gx-view::sba_cand` team SBA check ([15](../hld/15-everything-in.md)) | `deferred` | not-impl |
| 905-905.6 | Conspiracy Draft: draft-time abilities, conspiracy cards in the command zone | `gx-prog::format` draft-time record at setup; command-zone conspiracies in `gx-core::control::game` ([15](../hld/15-everything-in.md)) | `deferred` | not-impl: no draft |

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
| Until the landing, a game requested with an Archenemy or Conspiracy format is refused at build time with the variant named | 904, 905 deferred |
| Archenemy: the archenemy sets a scheme in motion in the precombat main phase and its effect resolves | 904.9 |
| Archenemy Commander option: the team loses together at 0 shared life | 904.13 |
