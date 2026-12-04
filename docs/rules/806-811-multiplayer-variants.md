# CR 806 to 811 Multiplayer Variants

Free-for-All (CR 806) is the first multiplayer variant, the multiplayer column
of every `gx-prog::format` row, with attack multiple players and no range of influence.
Grand Melee and the team variants (Team vs. Team, Emperor, Two-Headed Giant,
Alternating Teams) are `deferred` (D23) and land additively through [15](../hld/15-everything-in.md): they
use the seat record's reserved team field, and the `Turn` frame's shared team
turns (805) and turn markers (807) come from reserved capacity, changing no
existing record format. Two-Headed Giant is open for this year. Mechanism:
[multiplayer and Commander](../hld/13-multiplayer.md). Terms: [glossary](../glossary.md).

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 806 | Group title | none | `definition` | none |
| 806.1 | Players compete as individuals | `gx-prog::format` multiplayer column (Free-for-All) of every row | `table` | follows |
| 806.2 | Options are fixed before play | `gx-prog::format` row, read once at game start | `table` | follows; gx follows (free-for-all-attacks-two-seats-across-the-table, AttackSingleDefender) |
| 806.2a | Range of influence usually unused; equal if used | `gx-prog::format`: range of influence never set | `table` | follows |
| 806.2b | Exactly one of attack left, right or multiple | `gx-prog::format`: attack multiple players | `table` | follows |
| 806.2c | No deploy creatures | `gx-prog::format`: deploy never set | `table` | follows; gx n/a: `scenarios/unobservable.txt` (D-PB3) |
| 806.3 | Random seating | `gx-core::control::game` start: seat order from the table; a random seating travels as a random result | `frame` | deviates: seats not randomised |
| 807-807.5b | Grand Melee: several simultaneous turns, turn markers | `gx-core::control::turn` turn markers, several active seats ([15](../hld/15-everything-in.md)) | `deferred` | not-impl: no such variant |
| 808-808.5 | Team vs. Team | `gx-prog::format` row; `gx-state::store` team field ([15](../hld/15-everything-in.md)) | `deferred` | not-impl: no teams |
| 809-809.7 | Emperor | `gx-prog::format` row; team field, range of influence (801) and deploy (804) ([15](../hld/15-everything-in.md)) | `deferred` | not-impl: no teams |
| 810-810.11 | Two-Headed Giant | `gx-prog::format` row; team field, shared life, shared team turns in `gx-core::control::turn` ([15](../hld/15-everything-in.md)) | `deferred` | not-impl: no teams |
| 811-811.5 | Alternating Teams | `gx-prog::format` row; `gx-state::store` team field ([15](../hld/15-everything-in.md)) | `deferred` | not-impl: no teams |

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
| Any format row's Free-for-All column: attack multiple players, no range of influence, no deploy | 806.2a, 806.2b, 806.2c |
| Two-Headed Giant: a team at 0 shared life loses together | 810.8, 704.6a |
