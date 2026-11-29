# Turn, priority and the control stack (HLD to LLD)

The engine's position in the rules procedure is a stack of 32-byte **frames**
kept inside the store, at most 48 deep (1.5 KB). `step()` runs the top frame
until it needs a **decision** and returns; `apply(action)` hands the answer to
that frame and calls `step()` again. Because every suspended procedure is a
record in the store, a state blob taken at any decision, including one halfway
through casting a spell, resumes with no Rust call stack to rebuild.
Terms: [glossary](../glossary.md).

## Rules designed here

| CR | What this topic fixes | Rules doc |
|---|---|---|
| 116 | special actions are legal actions of the `Priority` frame that run a routine without the stack | [116, 117](../rules/116-117-special-actions-priority.md) |
| 117 | the `Priority` frame, pass counting, CR 117.5's loop before priority | [116, 117](../rules/116-117-special-actions-priority.md) |
| 500 to 505, 512 to 514 | `Turn` and `Step` frames, the turn plan, turn-based actions per step | [500 to 505](../rules/500-505-turn-beginning-main.md), [512 to 514](../rules/512-514-ending-phase.md) |
| 506 to 511 | the `CombatDamage` frame and combat steps sit on this stack | [10](10-combat.md) |
| 601.2, 602.2, 608 | the `Cast`, `Activate` and `Resolve` frames' stages | [05](05-cast-resolve.md) |
| 723 | a decision's answering seat can differ from the seat it is for | [723 to 729](../rules/723-729-control-designations-subgames.md) |
| 724 | ending the turn or the combat phase unwinds frames | [723 to 729](../rules/723-729-control-designations-subgames.md) |
| 732, 733 | shortcuts as action runs; rollback of an illegal action to a journal mark | [732, 733](../rules/732-733-shortcuts-illegal-actions.md) |

## HLD

### Context

```mermaid
flowchart LR
  seat[seat] -->|"apply(action)"| ctl
  subgraph core[gx-core]
    ctl[control<br/>frame dispatch] --> ex[exec<br/>routines]
    ctl --> lg[legal<br/>enumerate actions]
    ex -->|emit| ev[event]
    ctl -->|FramePush / FramePop / FrameSet| ev
    ev --> st[(store: control area,<br/>turn plan, decision)]
  end
  lg --> cc[gx-view cast_cand]
  lg --> mp[gx-view mana_potential]
  ctl --> sc[gx-view sba_cand]
  ctl -->|decision| seat
  ctl --> jr[journal Undo<br/>mark at Cast / Activate]
```

### The frame state machine

```mermaid
stateDiagram-v2
  [*] --> Game
  Game --> Turn: start, mulligans done (103)
  Turn --> Step: next entry of the turn plan (500.1)
  Step --> Step: no-priority step done (500.3)<br/>untap 502.4, cleanup 514.3
  Step --> PreP: begin actions done (500.4, 500.6)
  state PreP {
    [*] --> Sba
    Sba --> TriggerOrder: nothing more to do (704.3)
    TriggerOrder --> Sba: a trigger was put on the stack
    TriggerOrder --> [*]: no pending triggers (117.5)
  }
  PreP --> Priority
  Priority --> Cast: cast a spell (601.2)
  Priority --> Activate: activate an ability (602.2)
  Priority --> Priority: special action (116.3)
  Cast --> PreP: cast done, holder keeps priority (117.3c)
  Activate --> PreP: done (117.3c)
  Cast --> Priority: illegal, rolled back (733.2)
  Priority --> Resolve: all pass, stack not empty (117.4)
  Resolve --> PreP: resolved, active player next (117.3b)
  Priority --> Step: all pass, stack empty (500.2)
  Step --> Turn: last step ends (500.5)
  Turn --> Turn: next turn or an extra turn (500.7)
  Turn --> Game: game over (104)
```

`Choose` and `CombatDamage` are pushed above any frame that needs them and
popped when done; they are left out of the picture. `Choose` is the only frame
besides `Priority` and `TriggerOrder` that poses decisions.

### Flow

```mermaid
sequenceDiagram
  autonumber
  participant S as seat
  participant A as apply
  participant L as legal
  participant F as top frame
  participant E as emit
  S->>A: apply(i)
  A->>L: nth(decision, i): re-enumerate, bounds check
  L-->>A: action
  A->>F: resume(action)
  F->>E: events (ChoiceMade, PushSpell, FrameSet...)
  loop step(): until a frame returns NeedDecision or the game ends
    F->>F: run the next stage of the top frame
    F->>E: FramePush or FramePop
  end
  F-->>S: decision {seat, answering seat, kind, count}
```

### Decisions

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Where suspended procedures live | frames in the store | the host language's call stack (Forge, XMage), engine fields outside the saved state (gorge) | A blob at any decision resumes; fork is a `memcpy`; phase.rs shows a stored `WaitingFor` works in Rust ([`WaitingFor`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/game_state.rs#L17201)). |
| Frame shape | one 32-byte record: kind, stage, seat, flags, ObjRef, pc, five 32-bit registers | a Rust enum per frame kind with its own payload | Fixed size keeps the store `Copy` and the depth a plain index. |
| Writes to frames | through `emit` (`FramePush`, `FramePop`, `FrameSet`) | direct writes | One mutation door ([03](03-events-journal.md)); `Undo` rollback restores frames with everything else. |
| Action encoding | an index into a canonical enumeration | a structured action the seat builds | The seat stays rules-ignorant; illegal actions cannot be expressed; search branches are dense integers. |
| All pass in succession | a pass counter on the `Priority` frame, reset by any action | a per-player "passed" flag set (XMage [`allPassed`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L1973)) | One register; leaving seats are removed from the live count. |
| CR 117.5 loop | `Sba` and `TriggerOrder` frames pushed before every priority | one function call that loops | A trigger-ordering decision inside the loop is then just a frame waiting. |
| Turn sequencing | a turn plan record: the base step list plus up to 8 inserted entries and an extra-turn queue | a hard-coded step switch | CR 500.7 to 500.10 add steps, phases and turns; the plan is data. |
| Illegal actions | `Undo` mark taken when `Cast` or `Activate` is pushed; rollback on failure | copy the whole state (XMage, phase.rs); compensating events (gorge) | Cost is the bytes the attempt wrote ([03](03-events-journal.md)). |
| Shortcuts | a seat-proposed run of action indexes, applied with `apply_run` | auto-pass flags inside the engine | CR 732.2 is a negotiation between players; the engine only checks that every action in the run is legal when its turn comes. |

## LLD

### Data

```mermaid
classDiagram
  class Frame {
    kind u8
    stage u8
    seat u8
    flags u8
    obj ObjRef 4
    pc u16
    aux u16
    regs u32 x5
  }
  class Control {
    depth u8
    frames Frame x48
    decision Decision
  }
  class Decision {
    seat u8 (whose decision)
    answerer u8 (723.5)
    kind u8
    frame u8 (depth)
    count u16
    gen_stamp u32
  }
  class TurnPlan {
    base_step u8 (cursor into the step list)
    inserted Entry x8
    extra_turns Entry x8
    skips u16 bitmask
    turn_no u32
    active u8
  }
  Control *-- Frame
  Control *-- Decision
```

| Frame | stage values | registers used |
|---|---|---|
| `Game` | Start, Mulligan, Play, Over | starting seat, mulligan round |
| `Turn` | Begin, Steps, End | turn number, step cursor |
| `Step` | Begin, TurnBased, PreP, Priority, End | step id, phase id, repeat count (cleanup, 514.3a) |
| `Priority` | Offer | holder seat, passes, live seats |
| `Cast` | 601.2a to 601.2i, Done | undo mark, cost total offset, chosen mode bits, target count |
| `Activate` | 602.2a, then 601.2b to 601.2i | as `Cast` |
| `Resolve` | ops | `obj`, `pc`, five registers |
| `Choose` | Pose, Done | choice kind, filter id, bounds, destination frame and register |
| `TriggerOrder` | Collect, Order, Put | seat in APNAP order (101.4), count |
| `Sba` | Scan, Apply | pass count (704.3) |
| `CombatDamage` | Assign, Deal | step (first strike or regular), batch id |

Bytes: 48 frames x 32 = 1,536, plus decision 12 and turn plan 40, so about
1.6 KB at any seat count. A game that needs depth over 48 (a long chain of
nested resolutions with choices) fails `FramePush` with `CapacityExceeded`; the
limit is measured at G0.

### Algorithms

```text
fn step<J, C>(g): Outcome
  loop:
    if g.game_over(): return Over
    let f = g.control.top()
    match dispatch(g, f):              // one handler per frame kind
      Continue       => {}             // handler emitted events, maybe pushed or popped
      NeedDecision(d) => { g.emit(SetDecision(d)); return Decision }

fn apply<J, C>(g, i: u16): Result
  let d = g.control.decision
  let a = legal::nth(g, d, i)?        // re-enumerate; Err if i >= count
  resume(g, d.frame, a)                // frame-specific: record the answer, advance stage
  step(g)
```

```text
Priority handler, stage Offer (CR 117)
  if regs.passes == 0 and not regs.loop_done: push Sba; return Continue   // 117.5
  if regs.passes == live_seats(g):                                        // 117.4
      if stack nonempty: set passes 0; push Resolve(top); return Continue
      else: pop Priority; Step.stage = End; return Continue               // 500.2
  return NeedDecision{seat: holder, answerer: controller_of(holder), kind: Priority}
resume(Priority, a):
  Pass           -> passes += 1; holder = next live seat in turn order (117.3d)
  SpecialAction  -> run routine; passes = 0; holder unchanged (116.3)
  Cast/Activate  -> passes = 0; push Cast or Activate with an Undo mark (117.3c)
```

A pass with an empty stack and no triggers costs one dispatch and one decision:
about 100 instructions plus the `legal` enumeration, which reads `cast_cand`.

```mermaid
flowchart TB
  et[EndTurn op, CR 724.1] --> a[drop pending triggers: TriggerPend records cleared 724.1a]
  a --> b[exile every stack object, ZoneMove cause Exile, 724.1b]
  b --> c[Sba frame with no priority after it, 724.1c]
  c --> d[pop frames above Turn; the Resolve that ran EndTurn<br/>finishes first, flagged unwinding]
  d --> e[turn plan cursor to Cleanup; remove from combat 724.1d]
  e --> f[Cleanup step: if triggers or SBAs, priority then a new cleanup 514.3a, 724.1f]
```

`EndCombat` (CR 724.2) is the same procedure with the combat phase's end as
the target and "until end of combat" effects ended; outside combat it does
nothing (724.2g).

### Read-sets and write-sets

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| `Priority` frame | `CONTROL`, `SEATS`, `STACK` | `CONTROL` |
| `Step` frame Begin and End | `TURN`, `TURN_PLAN`, `CE` (durations) | `CE` (expiry 500.4, 500.5), `POOL` (empty, 500.5), `TURN` |
| untap step | `CONTROLLER`, `TAPPED`, `PHASED`, untap restrictions in `chars` | `TAPPED`, `PHASED`, `DESIGNATION` (day and night 502.2) |
| draw step | `ZONE` of the library | through `Draw` |
| cleanup | hand size in `chars`, `DAMAGE` | `ZONE` (discard), `DAMAGE`, `CE` |
| `legal` | `cast_cand`, `mana_potential`, `CONTROL`, `TURN` | none |
| `Sba` frame | `sba_cand` | through the state-based action events |

### Incremental behaviour

Frame writes dirty only `CONTROL`, which no view but `seat_view` reads, so a
pass touches no `chars`, `ce` or index entry. `cast_cand` reads `TURN`, `STACK`
and `CONTROL` (timing, CR 117.1a and 505.6a) and refreshes only its timing
column when the step or stack changes.

### Cost and allocation

| Path | Work | Allocation |
|---|---|---|
| a pass, empty stack | 1 dispatch, `legal` count, 1 `FrameSet` | none |
| step change | `StepEnd`, expiry scan of `ce` durations (indexed by duration kind), `StepBegin`, trigger probe for "at the beginning of" | none |
| cast rollback | rollback of the events since the mark | none (`Undo` buffer lent by caller) |
| `apply_run` (shortcut) | the actions in the run, each checked | none in core; the run is borrowed |

### Invariants and verify

- The bottom frame is always `Game`; exactly one `Turn` frame exists while a turn is in progress.
- A decision exists exactly when `step()` returned `Decision`; its `gen_stamp` equals the store's control generation.
- No event is emitted between `StepEnd` and the next `StepBegin` (CR 500.12).
- `verify` re-enumerates `legal` from scratch and compares the count with the cached `cast_cand` result.
- Importing a blob at a decision and calling `apply(i)` gives the same events as the original game did.

### Failure modes

| Case | CR | Handling |
|---|---|---|
| A seat leaves while holding priority | 800.4 | `SeatLeaves` lowers the live count; the holder moves to the next live seat; passes are kept |
| A mandatory loop of resolutions | 104.4b, 732.4 | `Game` frame compares journal marks at each `Priority` push; a repeat of the same store bytes with only mandatory actions in between ends the game as a draw |
| A cast fails after a mana ability revealed a library card | 733.1 | that mana ability is not reversible: the Cast frame's mark is moved past it |
| Frame depth over 48 | none | `CapacityExceeded`, counted as a declared limit |
| An effect ends the turn during cleanup | 724.1d | a new cleanup step begins: the step cursor stays at Cleanup and the repeat count rises |

## How the reference engines do it

```mermaid
xychart-beta
  title "gorge statuses for this topic's turn and priority groups (ids)"
  x-axis ["116", "117", "500", "502", "503", "505", "514", "724", "732", "733"]
  y-axis "ids" 0 --> 21
  bar [8, 19, 12, 4, 2, 7, 4, 12, 0, 1]
  line [16, 21, 16, 6, 4, 11, 5, 16, 13, 3]
```

Bars: ids gorge follows; line: ids in the group (`refs.py --stats`).

```mermaid
flowchart LR
  subgraph g[gaussian, phase.rs]
    g1[saved state] --> g2[stored frame or WaitingFor] --> g3[apply answer]
  end
  subgraph j[Forge, XMage]
    j1[game thread] --> j2[calls the player's controller] --> j3[blocks until it returns]
  end
  subgraph o[gorge]
    o1[state.Game] -.-> o3[Submit]
    o2[Engine fields: pending decision,<br/>pending triggers, resume hooks] --> o3
  end
```

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|
| gorge | [`Engine.Advance`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/engine.go#L191), [`Submit`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/engine.go#L202), [`step`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/turn.go#L740), [`priorityRound`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/turn.go#L840) | `Advance` loops `step()` until `e.pending` is set; `Submit` validates the intent against the pending decision, then runs a chain of resume hooks (mana after cost, turn-up after cost, opening) | turn and priority: correct (19 of 21 ids of 117 follow); resume mid-cast from saved state: partial | The pending decision, pending triggers (cleared for CR 724.1a in [`emit`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/emit.go#L44)) and resume hooks live on `Engine`, not `state.Game`. A saved `state.Game` alone cannot resume a half-cast spell; a log can, by replaying every intent. |
| Forge | [`PhaseHandler.mainLoopStep`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/phase/PhaseHandler.java#L1039), [pass check](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/phase/PhaseHandler.java#L1129), [`endTurnByEffect`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/phase/PhaseHandler.java#L1238) | `mainGameLoop` calls `mainLoopStep`, which asks the priority player's controller `chooseSpellAbilityToPlay` and waits; `pFirstPriority` marks who started the pass round and is reset when anyone acts | all pass in succession: correct; resume mid-cast: absent; ending the turn: partial | The pass round ends when the next player would be `pFirstPriority`, which is CR 117.4. Decisions are blocking calls, so a cast in progress exists only on the Java stack. `endTurnByEffect` clears extra phases and jumps to cleanup; exiling the stack and dropping waiting triggers are done elsewhere, not read here. |
| XMage | [`GameImpl.playPriority`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L1719), [`Turn.play`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/turn/Turn.java#L84), [`Turn.endTurn`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/turn/Turn.java#L321) | `playPriority` loops players, calls `player.priority(game)`, and resolves when `allPassed()`; a `resuming` flag re-enters at a priority boundary; a bookmark taken at priority start rolls back on error | all pass in succession: correct; resume mid-cast: absent; ending the turn: partial | `resetPassed` runs after each resolution, so passes are counted from the last action. Re-entry exists only at the priority loop; a choice inside a cast waits inside the player call. `endTurn` exiles the stack and removes creatures from combat in order with CR 724.1b and 724.1d. |
| phase.rs | [`WaitingFor`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/game_state.rs#L17201), [`pending_cast`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/game_state.rs#L26582), [`handle_priority_pass`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/priority.rs#L43), [`advance_phase`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/turns.rs#L234) | `GameState` holds a `WaitingFor` enum (about 70 variants) and a boxed `pending_cast`; `apply` matches the action against it | resume mid-cast: correct; all pass in succession: not established | The state serialises with the cast in progress and its waiting decision, so a saved game resumes mid-cast. The phase transition can pause for a choice and store its progress (`pending_phase_transition_progress`). Each new decision kind is a new enum variant with its own payload, which is the growth gaussian's fixed frame avoids. |

## What we take and what we avoid

- Take phase.rs's decision stored in the state, but as a fixed-size frame stack rather than a growing enum and boxed side records.
- Take Forge's "first passer" round and XMage's reset-on-action as one counter.
- Take gorge's strict validation: an action not offered is refused before it does anything.
- Avoid decisions as blocking calls (Forge, XMage) and continuation state outside the saved state (gorge).

## Scenarios

| Scenario | Proves |
|---|---|
| Four seats pass with a spell on the stack: it resolves; active player gets priority | 117.4, 117.3b |
| A seat casts in response after two passes: the counter resets; all four must pass again | 117.4, 117.3c |
| Play a land, then the same seat still holds priority | 116.2a, 116.3 |
| Export a blob while choosing targets for a spell, import it, apply the same choice: same events | resume mid-cast |
| Cast, cannot pay: rollback; the seat holds priority and may cast something else | 733.1, 733.2 |
| Time Stop with a trigger waiting: the trigger is gone, stack exiled, cleanup with priority if a trigger fires | 724.1a to 724.1f, 514.3a |
| An extra turn and an extra combat added in one turn: the plan runs them in order | 500.7, 500.8 |
| Two mandatory triggers loop forever: the game is a draw | 732.4, 104.4b |

## Epics and stories

| Item | Kind | Label | Done when |
|---|---|---|---|
| Control stack | epic | area/core | all stories below closed |
| Frame record, push, pop, set through `emit` | story | area/core | depth and size tests; rollback restores frames |
| `step()` and `apply()`; decision record | story | area/core | blob at every decision of a recorded game resumes to the same chain hash |
| `legal` enumeration, canonical order | story | area/core | verify recount matches; index out of range refused |
| `Priority` frame with CR 117.5 loop | story | area/core | 117 scenarios pass at 2, 4 and 8 seats |
| Turn plan and `Step` frames, turn-based actions | story | area/core | 500 to 505 and 512 to 514 scenarios pass |
| `EndTurn` and `EndCombat` unwinding | story | area/core | 724 scenarios pass |
| `apply_run` shortcuts and loop detection | story | area/core | 732.4 draw scenario; a proposed run with an illegal step stops there |

## Open questions

1. Should a mana ability activated with priority and nothing to pay count as an action that resets the pass counter? CR 117.4 says any action; it lets a seat stall a round. Proposed: yes, and offer it only when a trigger or a later cost could use the mana.
2. Is 48 frames enough? Measure the deepest stack in the cross-engine corpus at G0.
3. Loop detection compares store bytes at `Priority` pushes: does the incarnation counter, which changes every loop, need masking so a real loop is seen as a repeat?

## Glossary additions

- **turn plan**: the store record of the steps and phases still to come this turn and the extra turns queued (CR 500.7 to 500.11).
- **pass counter**: the `Priority` frame register counting consecutive passes since the last action (CR 117.4).
- **stage**: a frame's position inside its procedure (for `Cast`, one of 601.2a to 601.2i).
- **answering seat**: the seat that answers a decision; differs from the decision's seat while one player controls another (CR 723).
- **run**: a sequence of action indexes a seat proposes as a shortcut (CR 732.2).

## Module map additions

None. `gx-core::control::*` and `legal` cover this topic; `apply_run` lives in `control::priority`.
