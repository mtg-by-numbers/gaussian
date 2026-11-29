# CR 801 to 805 Multiplayer Options

Of the five multiplayer options, gaussian supports one: attack multiple
players (CR 802), the option Commander and Free-for-All use (CR 903.2, 806.2b).
It lives in `control::combat` as a per-attacker target and APNAP order for
blocks and damage. Range of influence, attack left and right, deploy
creatures and shared team turns are out of scope. Mechanism:
[multiplayer and Commander](../hld/13-multiplayer.md),
[combat](../hld/10-combat.md). Terms: [glossary](../glossary.md).

## Mechanism

```mermaid
flowchart TB
  A[declare attackers step] --> B[each attacker: choose target<br/>player, planeswalker or battle<br/>of a defending player]
  B --> C{restrictions and requirements<br/>that name no player?}
  C -- yes --> D[check over the whole attacking group 802.3a]
  C -- no --> E[check per target]
  D & E --> F[declare blockers: each defending player<br/>in APNAP order, 802.4]
  F --> G[block legality per defender:<br/>ignore other defenders' attackers and blockers 802.4b]
  G --> H[combat damage assigned in APNAP order 802.5]
```

| Facet | Read | Written |
|---|---|---|
| `SEAT_LEFT`, `TURN` (APNAP) | yes | no |
| `CONTROLLER` of attack targets | yes | no |
| `COMBAT` (attack declarations, 4 bytes per attacker in the frame) | yes | yes |

Cost per transition: one target check per attacker and target kind, one
APNAP rotate per declaration round. No allocation: declarations live in the
`CombatDamage` frame's registers.

## Rule map

| CR | Subject | Home | Mechanism | gorge |
|---|---|---|---|---|
| 801-801.18 | Limited range of influence option (every id) | none: no supported format uses it (806.2a), and 801.10 and 801.14 would change every effect and make wins partial | `out-of-scope` | not-impl: host offers no such option |
| 802 | Group title | none | `definition` | none |
| 802.1 | The active player may attack several players, or one | `gx-core::control::combat` declare attackers | `frame` | follows: the only mode |
| 802.2 | Every opponent is a defending player | `gx-core::control::combat` defending set = opponents minus left mask | `frame` | follows |
| 802.2a | "Defending player" means the one an attacker attacks | `gx-compile::filter` ctx operand resolves per attacker | `compile` | follows |
| 802.3 | Each attacker chooses a player, planeswalker or battle | `gx-core::control::combat` per-attacker target | `decision` | follows |
| 802.3a | Restrictions not naming a player apply to the whole group | `gx-core::control::combat` group check | `check` | partial: known approximation |
| 802.3b | A band attacks one player, planeswalker or battle | `gx-core::control::combat` band check | `check` | follows |
| 802.4 | Defending players declare blockers in APNAP order | `gx-core::control::combat` APNAP declaration rounds | `frame` | follows |
| 802.4a | Block only with your creatures, only attackers of you or yours | `gx-core::control::combat` block legality | `check` | follows |
| 802.4b | Block legality ignores other defenders' combats | `gx-core::control::combat` per-defender check | `check` | follows |
| 802.5 | Combat damage assigned in APNAP order | `gx-core::control::combat` damage assignment | `frame` | follows |
| 803-803.1b | Attack left and attack right options | none: Free-for-All uses attack multiple players in every supported format | `out-of-scope` | not-impl: host offers no such option |
| 804-804.2 | Deploy creatures option | none: team variants only (804.1), no team variant is supported | `out-of-scope` | not-impl: no teams |
| 805-805.10f | Shared team turns option | none: team variants only (Two-Headed Giant, Archenemy), not supported | `out-of-scope` | not-impl: no teams |

## How the reference engines do it

```mermaid
xychart-beta
  title "CR 801 to 805: rule ids each engine's source names"
  x-axis ["gorge follows", "phase.rs cites", "XMage cites", "Forge cites"]
  y-axis "rule ids" 0 --> 25
  bar [9, 21, 6, 1]
```

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`combat.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/combat.go) | 802 correct but 802.3a partial; 801, 803 to 805 absent | Attack multiple players is its only mode; group-wide restrictions are a known approximation. |
| Forge | [`Combat.getDefenders`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/Combat.java#L194) | not established | Defenders are a collection of game entities per combat; APNAP of blocks not read. |
| XMage | [`GameImpl` options](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L175), [`getPlayersInRange`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameState.java#L772) | 801 partial; 803 options present | A game takes an attack option and a range of influence; each player keeps an in-range set refreshed each turn (801.2c). Effects outside range (801.10) were not read. |
| phase.rs | [`apnap_order_from`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/topology.rs#L448) | 802.4 and 805.6 APNAP correct; rest not established | APNAP follows seat order and, under shared team turns, team order; a range-of-influence config exists in its format types. |

## Scenarios

| Scenario | Proves |
|---|---|
| Three attackers at two players and one planeswalker: each defender blocks only its own attackers, in APNAP order | 802.3, 802.4, 802.4a |
| "Must attack if able" with one opponent's planeswalker attacked: requirement met | 802.3a |
| A defender's blocker cannot block an attacker of another player | 802.4b |
| Two defenders' damage assignment orders: the active player's then the next seat's | 802.5 |

## Glossary additions

None.
