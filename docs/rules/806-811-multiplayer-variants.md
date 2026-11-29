# CR 806 to 811 Multiplayer Variants

Free-for-All (CR 806) is the multiplayer variant gaussian supports, as the
default row of `gx-prog::format` with attack multiple players and no range of
influence. Grand Melee and the team variants (Team vs. Team, Emperor,
Two-Headed Giant, Alternating Teams) are out of scope: the store has no team
record and the turn frame has no shared or simultaneous turns. Mechanism:
[multiplayer and Commander](../hld/13-multiplayer.md). Terms: [glossary](../glossary.md).

## Rule map

| CR | Subject | Home | Mechanism | gorge |
|---|---|---|---|---|
| 806 | Group title | none | `definition` | none |
| 806.1 | Players compete as individuals | `gx-prog::format` Free-for-All row | `table` | follows |
| 806.2 | Options are fixed before play | `gx-prog::format` row, read once at game start | `table` | follows |
| 806.2a | Range of influence usually unused; equal if used | `gx-prog::format`: range of influence never set | `table` | follows |
| 806.2b | Exactly one of attack left, right or multiple | `gx-prog::format`: attack multiple players | `table` | follows |
| 806.2c | No deploy creatures | `gx-prog::format`: deploy never set | `table` | follows |
| 806.3 | Random seating | `gx-core::control::game` start: seat order from the table; a random seating travels as a random result | `frame` | deviates: seats not randomised |
| 807-807.5b | Grand Melee: several simultaneous turns, turn markers | none: needs several active players at once, which the turn frame does not model; not a supported format | `out-of-scope` | not-impl: no such variant |
| 808-808.5 | Team vs. Team | none: no team record in the store | `out-of-scope` | not-impl: no teams |
| 809-809.7 | Emperor | none: teams plus range of influence and deploy, all out of scope | `out-of-scope` | not-impl: no teams |
| 810-810.11 | Two-Headed Giant | none: shared life and shared turns need a team record; open question in the core topic | `out-of-scope` | not-impl: no teams |
| 811-811.5 | Alternating Teams | none: no team record in the store | `out-of-scope` | not-impl: no teams |

## How the reference engines do it

```mermaid
xychart-beta
  title "CR 806 to 811: rule ids each engine's source names"
  x-axis ["gorge follows", "phase.rs cites", "XMage cites", "Forge cites"]
  y-axis "rule ids" 0 --> 25
  bar [5, 21, 0, 0]
```

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`table.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/server/host/table.go) | 806 correct but 806.3 wrong; 807 to 811 absent | Free-for-All is its only multiplayer mode; seating is not randomised. |
| Forge | none read | not established | No citation of these groups. |
| XMage | none read | not established | No citation of these groups. |
| phase.rs | [`topology.rs`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/topology.rs#L370), [`seat_team_info`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/seat-reducer/src/types.rs#L32) | 810 partial at least; others not established | Shared life is keyed by team, and seats carry team info from the format; Two-Headed Giant is cited 18 times. Full behaviour not read. |

## Scenarios

| Scenario | Proves |
|---|---|
| Free-for-All game built from a table with seating given as a random result: replay gives the same seats | 806.3 |
| Format row for Free-for-All: attack multiple players, no range of influence, no deploy | 806.2a, 806.2b, 806.2c |

## Glossary additions

None.
