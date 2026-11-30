# CR 900 to 902 Casual Variants: General, Planechase, Vanguard

Commander ([903](903-commander.md)) is the first casual variant. The general
rules of this section are definitions. Planechase and Vanguard are `deferred`
(D23) and land additively through [15](../hld/15-everything-in.md): Planechase uses the reserved planar
deck zone, the planar die as a `Chance` event (purpose planar), and a planar
controller that passes on at 800.4p; Vanguard uses the seat record's reserved
hand and life modifiers. Mechanism: [multiplayer and Commander](../hld/13-multiplayer.md).
Terms: [glossary](../glossary.md).

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 900 | Group title | none | `definition` | none |
| 900.1 | Casual variant rules are optional and not comprehensive | `gx-prog::format` one row per supported variant | `definition` | n/a: descriptive |
| 900.2 | Casual variants use supplemental zones, cards and implements | `gx-prog::format` one row per supported variant | `definition` | n/a: descriptive |
| 901-901.15c | Planechase: planar decks, planar die, planeswalking, planar controller | `gx-prog::format` Planechase row; planar deck zone, planar die `Chance`, planeswalk routine in `gx-core::control::game` ([15](../hld/15-everything-in.md)) | `deferred` | partial: engine-only scaffold, unreachable from its host |
| 902-902.7 | Vanguard: vanguard card, life and hand modifiers | `gx-prog::format` Vanguard row; seat hand and life modifiers in `gx-state::store` ([15](../hld/15-everything-in.md)) | `deferred` | not-impl: host offers no such variant |

## How the reference engines do it

```mermaid
xychart-beta
  title "CR 900 to 902: rule ids each engine's source names"
  x-axis ["gorge follows or partial", "phase.rs cites", "XMage cites", "Forge cites"]
  y-axis "rule ids" 0 --> 25
  bar [6, 18, 4, 3]
```

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | coverage rows for 901 | 901 partial; 902 absent | Planechase is an engine-only scaffold: planes live in a private planar deck zone, not the command zone (901.4 deviates); no planar die special action (901.9). |
| Forge | [`Game.onPlayerLost` planar controller](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/Game.java#L861) | 901.6 and 901.10 partial | On a loss, a departed planar controller's planes pass to the next player; planes the loser owned leave. The rest not read. |
| XMage | [`GameState` plane fields](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameState.java#L56) | not established | The state carries a Planechase flag and seen planes; behaviour not read. |
| phase.rs | [`elimination.rs`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/elimination.rs#L199) | not established | Cites Planechase 18 times; not read for this doc. |

## Scenarios

| Scenario | Proves |
|---|---|
| Until the landing, a game requested with a Planechase or Vanguard format is refused at build time with the variant named | 901, 902 deferred |
| Planechase: rolling the chaos symbol triggers the plane's chaos ability | 901.9 |
| Vanguard: starting life and hand size follow the vanguard card's modifiers | 902.2 |
