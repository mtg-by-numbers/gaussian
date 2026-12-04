# CR 733 Taking Shortcuts and CR 734 Handling Illegal Actions

A shortcut is a **run**: a sequence of action indexes the seat with priority
proposes, which each other seat in turn order may accept or cut short; the
engine applies the agreed prefix with `apply_run` and checks each action as its
turn comes. Loops are found by comparing store hashes at `Priority` pushes; a
loop of only mandatory actions ends the game in a draw. An illegal action never
reaches the store as a committed change: the `Cast` and `Activate` frames open
the **undo mark** at 601.2a and close it at `CastCommitted` (D6).

Every journal mode, `NoJournal` included, keeps the events since the newest open
mark in a fixed buffer in the store, so a fork carries an open mark; overflow is
a capacity stall. Rolling back restores those events and truncates the control
stack to the pointer the mark recorded. Mechanisms: [the control
stack](../hld/04-control-stack.md), [events and
journal](../hld/03-events-journal.md). Terms: [glossary](../glossary.md).

## Mechanism

```mermaid
sequenceDiagram
  participant P as proposing seat
  participant Sv as gx-server
  participant O as other seats
  participant C as gx-core
  P->>Sv: shortcut, n loops
  loop each other seat
    Sv->>O: accept or cut
    O-->>Sv: answer
  end
  Sv->>C: apply_run to shortest cut
  C-->>Sv: stopped at cut
  Sv-->>O: cutting seat acts
```

The seat with priority proposes a sequence of actions and a loop count
(733.2a). Each other seat, in turn order after the proposer, accepts or cuts the
shortcut short (733.2b). `gx-core` checks each action against the legal list
when it is reached, and the seat that cut it acts at its cut (733.2c).

```mermaid
flowchart TB
  push[Cast or Activate pushed] --> m[(undo mark M)]
  m --> st["stages 601.2a to 601.2i"]
  st --> ok{each stage legal?}
  ok -- yes --> done[CastCommitted closes M]
  ok -- "no, or cancel" --> rb[roll back to M]
  rb --> pr["Priority, same holder 734.2"]
  st --> ma{library touched?}
  ma -- yes --> mv["M moves past it 734.1"]
```

A rollback returns the spell to its zone, undoes the payments and clears the
pending triggers of undone events. A mana ability that moved, shuffled or
revealed a library cannot be reversed, so the mark moves past it.
| Facet | Read | Written |
|---|---|---|
| store hash at `Priority` pushes | loop detection | no |
| every facet written since mark M | rollback | restored, generations bumped |
| `PENDING` triggers from undone events | rollback | cleared (734.1: no abilities trigger) |

Cost: rollback replays the mark buffer's events since M backwards, typically 5 to 40 events. Loop
detection is one 64-bit hash compare per `Priority` push. No allocation in
core; proposals live in `gx-server` under `alloc_scope!(server.shortcut)`.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 733 | Group title | none | `definition` | none |
| 733.1 | Players use shortcuts instead of naming each choice | `gx-core::control::priority` `apply_run` | `frame` | n/a: engine poses each choice |
| 733.1a | Shortcut rules are informal | none: informal play conventions with no game effect | `definition` | n/a |
| 733.1b | Loops: repeated sets of actions | `gx-core::control::game` loop detection by store hashes | `check` | not-impl: only no-progress repeats cut |
| 733.1c | Tournament shortcut rules | none: tournament rules with no game effect | `definition` | n/a |
| 733.2 | The shortcut procedure | `gx-server` proposal relay, then `gx-core::control::priority` `apply_run` | `decision` | not-impl |
| 733.2a | The player with priority proposes a run and its stopping point | `gx-core::control::priority` `apply_run` input from the holder only | `decision` | not-impl |
| 733.2b | Each other player accepts or shortens it | `gx-core::control::priority` `apply_run` takes the shortest prefix | `decision` | not-impl |
| 733.2c | The shortcut is taken to the last agreed point | `gx-core::control::priority` `apply_run` stops at the cut | `frame` | not-impl |
| 733.3 | Fragmented loops: each player chooses how many times | `gx-core::control::priority` `apply_run` with a count per seat; the lowest count stops the loop | `decision` | not-impl |
| 733.4 | A loop of only mandatory actions is a draw | `gx-core::control::game` loop detection: `GameOver` draw | `check` | deviates: panics on a mandatory loop |
| 733.5 | No one is forced to break a loop except by its own objects | `gx-core::control::game` loop detection never forces an action | `check` | n/a |
| 733.6 | "[A] unless [B]" loops: no one is forced to do B | `gx-core::control::choose` optional B stays optional across repeats | `decision` | deviates: panics on a mandatory loop |
| 734 | Group title | none | `definition` | none |
| 734.1 | An illegal action is reversed entirely; payments cancelled; no triggers; library actions not reversible | `gx-state::journal` rollback to the Cast or Activate undo mark (`scenarios/734/an-illegal-cast-is-reversed-and-its-payments-undone.scn`, `IllegalActionKeepsCard`) | `event` | follows |
| 734.2 | The player keeps priority and may redo legally or act otherwise | `gx-core::control::priority` holder unchanged after rollback (`scenarios/734/an-illegal-cast-is-reversed-and-its-payments-undone.scn`) | `frame` | partial: hold-out ends with the window; gx follows (1 scn) |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`CastReversals`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/events/cast_reversal.go) | 734.1 follows; 733: not-impl 6, deviates 2 | A reversed cast stays in the log and a later `SpellCastReversed` event tells backward readers to skip it. Coverage rows: no shortcut protocol; a mandatory loop aborts with a livelock error instead of a draw. |
| Forge | [`rollbackAbility`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameActionUtil.java#L949) | 734.1 partial; 733 not established | Restores a whole-game snapshot only when the off-by-default flag is set; otherwise puts the card back in its old zone position and refunds the payment by hand. |
| XMage | [`restoreState`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L998) | 734.1 correct; 733 not established | A bookmark at priority start holds a deep copy of the state; a failed or cancelled action restores it. |
| phase.rs | [`CastUndoForm`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/engine_casting.rs#L199) | 734.1 correct; 733 not established | Cast start captures the state as a JSON value and a cancelled cast restores every value. Cites 733 in 11 ids. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 6 rows</summary>

| Scenario | Proves |
|---|---|
| Cast a spell, tap two lands, find the third mana missing: lands untapped, spell in hand, priority kept | 734.1, 734.2 |
| A mana ability that mills a card during an illegal cast: the mill stays | 734.1 |
| A "whenever you cast" trigger does not fire for a reversed cast | 734.1 |
| Seat proposes "repeat this combo 50 times"; another seat cuts at 3 and responds | 733.2a to 733.2c |
| Two mandatory triggers that recreate each other forever: draw | 733.4 |
| A loop where one seat may pay to stop it: never forced to pay | 733.5, 733.6 |

</details>
