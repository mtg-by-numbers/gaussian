# Frames, not call stacks

A rules engine spends most of its life waiting for a player. When it asks
"which target?" halfway through a cast, something must remember where the cast
was. Forge and XMage keep that on the host language's call stack; gorge keeps it
in engine fields outside the saved state. gaussian keeps it in the store, as a
byte stack of **frames**. This article shows why, and what it buys.

Sources: [04-control-stack.md](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/04-control-stack.md)
(**04**) and D7 in [00-decisions](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/00-decisions.md).
Built so far: the control stack, `step`, `apply` and `legal` (#218); `Turn`,
`Step`, `Priority` and `Choose` (#224); `act` and the `Replace` frame are the PR
after this pin.

## Where a suspended procedure lives

| Engine | Where "half a cast" lives | Resume from a saved state? |
|---|---|---|
| Forge, XMage | the host call stack: a decision is a blocking call | no |
| gorge | `Engine` fields and resume hooks, outside `state.Game` | no; a log can, by replaying every intent |
| phase.rs | a `WaitingFor` enum stored in the state | yes, with boxed side records |
| gaussian | frames in the store's control region | yes: an L1 blob at any decision resumes |

Sources: 04 [How the reference engines do it](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/04-control-stack.md#how-the-reference-engines-do-it).

```mermaid
flowchart LR
  subgraph host["call-stack engine"]
    H1["cast()"] --> H2["pay()"] --> H3["ask player:<br/>blocks"]
  end
  subgraph gx["gaussian"]
    G1[("store:<br/>Cast frame")] --> G2[("Choose frame")]
    G2 --> G3(["step returns<br/>a decision"])
  end
```

A blocked call cannot be forked, saved or shipped to another process. A frame
is bytes: fork is a `memcpy`, a blob carries it, and undo truncates it.

## The byte stack

| Byte | 0 | 1 | 2-3 | 4-5 | 6-7 | 8.. |
|---|---|---|---|---|---|---|
| Frame | kind | flags | size | pc | below | payload, padded to 8 |

Each frame has an 8-byte header (kind, size, pc) and its payload inline (D7).
Sizes are multiples of 8, so inline `ObjRef`, u32 and u64 fields stay aligned.
Header fields from [`04-frame-header.toml`](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/layouts/04-frame-header.toml);
`below` links to the frame underneath.

```mermaid
xychart-beta
  title "Frame bytes at four seats"
  x-axis ["Priority", "Turn", "Step", "Choose", "CombatDmg", "Attackers", "Resolve", "Cast", "Game", "TrigOrder"]
  y-axis "bytes" 0 --> 90
  bar [16, 16, 16, 24, 24, 32, 48, 64, 80, 80]
```

| Frame | Payload | 4 seats | Poses decisions |
|---|---|---:|---|
| `Sba` | one slot bitset per object SBA check (23), 6 seat masks (D21) | 1,496 | no (pushes `Choose`) |
| `Replace` | applied and candidate sets, decider, cursors, staged batch | 56 + 16 per event | no (pushes `Choose`) |
| `Resolve` | object, routine, 8 registers; pc is the op index | 48 | no (pushes `Choose`) |
| `Priority` | pass counter, live seats, reserved `team_passed` mask | 16 | yes |
| `Choose` | choice kind, seat, min, max, filter, destination frame and register | 24 | yes |

Source: 04's frame table ([Data](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/04-control-stack.md#data)).
`Sba` and `Replace` are left off the chart; they would flatten it. A 16-byte
`Priority` frame and a 1,496-byte `Sba` frame share one buffer with no slack.

## The frame state machine

```mermaid
stateDiagram-v2
  [*] --> Game
  Game --> Turn: mulligans done
  Turn --> Step: next plan entry
  Step --> PreP: begin actions
  state PreP {
    [*] --> Sba
    Sba --> TriggerOrder: nothing left
    TriggerOrder --> Sba: trigger put
    TriggerOrder --> [*]: none pending
  }
  PreP --> Priority
  Priority --> Cast: cast
  Cast --> PreP: committed
  Cast --> Priority: rolled back
  Priority --> Resolve: all passed, stack
  Resolve --> PreP: resolved
  Priority --> Step: all passed, empty
  Step --> Turn: last step
  Turn --> Game: game over
```

CR 117.5's loop is `Sba` then `TriggerOrder` until neither acts (704.3), pushed
before every priority. All passes in succession are one pass counter (117.4),
reset by any action, a mana ability included (D17). The turn plan is data: base
steps plus up to 8 inserted entries and 8 queued extra turns (500.7 to 500.10).

## `step` and `apply`

```mermaid
flowchart TB
  A(["apply(tag, i)"]) --> T{"tag matches<br/>Scratch list?"}
  T -->|yes| L[("legal list<br/>entry i")]
  T -->|no| N["legal::nth<br/>re-enumerate"]
  L & N --> R["resume posing frame"]
  R --> D["dispatch top frame"]
  D --> Q{"needs a<br/>decision?"}
  Q -->|no| D
  Q -->|yes| E["enumerate legal<br/>into Scratch"]
  E --> SD["emit SetDecision"]
  SD --> O(["return to seat"])
```

`step()` runs frames until one needs a decision. `legal` enumerates once into
`Scratch`, tagged with the `CONTROL` generation; `apply(tag, i)` reads entry `i`.
Every frame event and every rollback bumps that generation, so a stale list is a
miss, never a wrong action. A fork or another game on the same `Scratch` misses
the tag and falls back to `nth`.

## Decisions and the legal list

An action is an index into the decision's legal list, in strictly ascending
action-code order. The seat stays rules-ignorant, and an illegal action cannot be
expressed.

<details>
<summary>Full numbers: decisions and the legal list, 10 rows</summary>

| Class | Code | Posed by | CR |
|---|---:|---|---|
| `PASS` | 0x00 | `Priority` | 117.3d |
| `KEEP`, `MULLIGAN` | 0x01, 0x02 | `Game` | 103.5 |
| `SPECIAL` | 0x10 | `Priority` | 116 |
| `MANA` | 0x20 | `Priority` | 605.3a |
| `CAST` | 0x30 | `Priority` | 601 |
| `ACTIVATE` | 0x40 | `Priority` | 602 |
| `CHOOSE` | 0x50 | `Choose` | 601.2, 608.2 |
| `ORDER` | 0x60 | `TriggerOrder` | 603.3b |
| `ATTACK`, `BLOCK` | 0x70, 0x80 | the declaration frames | 508.1, 509.1 |
| `DONE` | 0xF0 | the declaration frames | 508.1, 509.1 |

</details>

Combat declares one creature per action (D16); a client's whole-board form is one
`apply_run`. Shortcuts (CR 732) are a seat-proposed run of indexes the engine
checks one by one.

## Why a resumable decision needs no heap

```mermaid
sequenceDiagram
  participant Seat
  participant Ctl as control
  participant St as store
  participant Sc as Scratch
  Seat->>Ctl: apply(tag, i)
  Ctl->>St: FramePush Cast
  Ctl->>St: FramePush Choose
  Ctl->>Sc: legal list
  Ctl-->>Seat: decision
  Seat->>Ctl: apply(tag, j)
  Ctl->>St: FramePop Choose
  Ctl->>St: resume Cast at pc
```

<details>
<summary>Full numbers: why a resumable decision needs no heap, 6 rows</summary>

| What must survive a decision | Where it lives |
|---|---|
| which procedure, and where in it | frame kind and pc |
| a routine's registers | the `Resolve` frame, 8 registers |
| a staged event batch waiting on a replacement choice | the `Replace` frame, 16 B per event |
| an SBA action list waiting on the legend rule | the `Sba` frame's bitsets |
| the open undo mark | the store's mark buffer |
| the legal list | nowhere: `Scratch` is rebuilt, the tag detects a miss |

</details>

Nothing in `Scratch` survives a decision (D2). Everything that must is store
bytes, so the control stack's capacity is fixed at build: 6 bytes per slot, about
3 KB at four seats, and a frame past it is a capacity stall. Frame writes are
events (`FramePush`, `FramePop`, `FrameSet`, `SetDecision`) journalled by `Full`
only; an undo mark restores the control header instead (D6, D17).

## The `Replace` frame

```mermaid
flowchart LR
  EV["proposed batch"] --> P{"repl_index<br/>hit?"}
  P -->|no| EM["emit"]
  P -->|yes| RF[("Replace frame:<br/>staged events")]
  RF --> C{"616.1 choice?"}
  C -->|yes| CH["push Choose"]
  CH --> RF
  C -->|no| EM
```

When competing replacement effects need a player's order (CR 616.1), the whole
staged batch moves into a variable-size `Replace` frame and the op restarts at its
pc once the choice is made. At four seats, an SBA pass with a choice leaves room
for 86 staged events (01, amendments).
