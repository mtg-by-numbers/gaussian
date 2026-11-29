# Triggered abilities (HLD to LLD)

A trigger is found by the observe step of `act(event)`, after `emit` has
written the event ([D4](00-decisions.md)). `trig_index`, a view in `derived`,
has one bucket per 03 event kind and a u64 kind mask; an event no ability
listens to costs one AND. A match is tested by signature against the event's
subject, or against its LKI for look-back triggers (CR 603.10a), and becomes a
row in the store's pending area. `control::trigger` puts pending triggers on
the stack in APNAP order, with a `TriggerOrder` frame for each player who has
two or more. Delayed triggers and per-trigger bookkeeping are canonical, so
they live in the store ([D1](00-decisions.md)); the index is rebuilt from them.

## Rules designed here

- CR 603 in full: trigger conditions, the pending area, placement (603.3),
  intervening "if" (603.4), zone-change triggers and look-back (603.6, 603.10),
  delayed (603.7), state (603.8), reflexive (603.12) triggers.
- CR 700.1 (events, and simultaneous events as one event batch), 704.1a, 703.1a
  (abilities that watch for steps or states are triggers, not actions).
- Rule docs that point here: [603](../rules/603-triggered-abilities.md),
  [700](../rules/700-general.md), [703 to 704](../rules/703-704-turn-and-state-based-actions.md),
  [120](../rules/120-damage.md) (120.9 and 120.10 batch reads).

## HLD

### Context

```mermaid
flowchart LR
  subgraph state["gx-state: store"]
    PA[("pending area")]
    DL[("delayed rows")]
    MK[("trigger marks")]
    LK[("LKI")]
  end
  subgraph view["gx-view: derived"]
    TI[("trig_index")]
  end
  subgraph core["gx-core"]
    ACT["act: observe"] --> PA
    CT["control::trigger"] --> TO["TriggerOrder frame"]
    CT --> CS["cast stages"]
    CS --> STK[("stack")]
  end
  DL --> TI
  MK --> ACT
  TI --> ACT
  LK --> ACT
  PA --> CT
```

`gx-core::trigger` owns the observe step; `gx-core::control::trigger` owns
placement; `gx-view` derives `trig_index` from the program, the objects and
the delayed rows. Only `act` and the resolving routine (reflexive triggers)
write the pending area.

### Flow

```mermaid
flowchart TB
  A["act(event)"] --> R["replacement step"]
  R --> LB{"look-back kind?"}
  LB -->|yes| PL["pull trig_index"]
  LB -->|no| EM
  PL --> EM["emit"]
  EM --> BC{"batch closed?"}
  BC -->|no| RET["back to op"]
  BC -->|yes| O1["observe look-back"]
  LK[("LKI")] --> O1
  O1 --> PU["pull trig_index"]
  PU --> O2["observe others"]
  O1 & O2 --> PA[("pending area")]
  PA --> RET
```

Look-back entries are matched against the index as it stood before the batch:
`act` pulls the index current before the first member is emitted, and nothing
refreshes it until the look-back observe has run for every member (CR 603.10a,
704.8). Then the index is pulled again and the other entries are matched
against the new state. A single event is a batch of one; the `Sba` frame,
combat and simultaneous ops open a larger batch and close it themselves.

**Per-event cost.** The observe step is one generation compare, one AND of the
kind bit against `trig_index.kinds` and one branch: about 4 instructions for an
event nothing listens to, the same as the replacement probe of
[07](07-replacement.md). A look-back kind adds one pull before `emit`, which
is one compare when the index is already current. With k candidates the step
adds k signature tests and the residual ops of those that pass.

The scope's example: "Whenever another creature you control dies, each opponent
loses 1 life" is entry `{kind ZoneMove, qualifier Battlefield to Graveyard,
subject filter F12, look-back}`. The observe tests F12's signature mask
(creature type bit) and residual ops (controller equals the source's
controller, subject is not the source) against the dying creature's LKI.

### Decisions

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Who observes | `act`, after `emit`, never `emit` itself | probe inside `emit` | [D4](00-decisions.md): `emit` only journals and writes |
| Finding candidates | `trig_index` bucket per 03 event kind, u64 kind mask | scan every trigger per event (Forge, XMage); rebuild after layers (phase.rs) | an empty bucket is one AND; CR 603.2 needs only abilities that exist at the event |
| Look back in time | observe look-back entries before the index is pulled again; filters read LKI | clone the whole state before the event (gorge); keep a battlefield snapshot (Forge) | CR 603.10a; no copy of the store |
| Batches | observe runs once the event batch closes, look-back first for every member | one observe per member as it moves | CR 603.10a, 704.8: one look-back state for a simultaneous event |
| Pending area | fixed rows in the store, in emit order | a heap list | fork is a `memcpy`; deterministic order |
| Delayed triggers and marks | store rows (`DelayedAdd`, `DelayedEnd`; marks written by `TriggerPend`) | entries only in the index | [D1](00-decisions.md): `verify` rebuild and undo must not lose them |
| Placement | `control::trigger` after the `Sba` frame, APNAP, `TriggerOrder` decision per seat with two or more | auto-order | CR 603.3b, 117.5 |
| Intervening "if" | the condition routine runs at observe and again when the Resolve frame starts | once | CR 603.4 |
| State triggers | entries keyed by a `state` flag, evaluated when the `Sba` frame is idle | a scan at every check (XMage) | CR 603.8 |
| Reflexive triggers | the resolving routine emits `TriggerPend` directly | an index entry | CR 603.12: the trigger event is in the same resolution |

## LLD

### Data

Store records (canonical):

![Pending trigger, 24 bytes](img/08-pending.svg)

![Delayed trigger, 24 bytes](img/08-delayed.svg)

![Trigger mark, 8 bytes](img/08-trig-mark.svg)

Derived record:

![TrigEntry, 16 bytes](img/08-trig-entry.svg)

Every width scales with the seat count S (512 slots at four seats, 1,024 at
eight).

| Part | Lives in | Element | Count at four seats | at eight |
|---|---|---|---|---|
| pending area | store | pending row, 24 B | 64 | 128 |
| delayed rows | store | delayed row, 24 B | 32 | 64 |
| trigger marks | store | mark, 8 B | 64 | 128 |
| `trig_index.entries` | derived | `TrigEntry`, 16 B | E = 256 | E = 512 |
| `trig_index.live` | derived | E bits | 1 | 1 |
| `trig_index.bucket` | derived | E bits | 64, one per 03 kind | 64 |
| `trig_index.kinds` | derived | u64 | 1 | 1 |
| `trig_index.by_object` | derived | u16, `0xFFFF` = none | 512 | 1,024 |
| `trig_index.next` | derived | u16, `0xFFFF` = end | E | E |

`by_object` is u16 with `0xFFFF` as the sentinel, so no entry id collides with
it at any seat count. Generations and dirty bits for the index sit in
`derived`. The `TriggerOrder` frame holds up to 64 pending row indexes (128 at
eight seats) plus a cursor.

Bucket keys are 03's event kinds, refined by the entry's `qualifier`:
`ZoneMove` with a cause or zones ("dies" is `ZoneMove` from Battlefield to
Graveyard), `Draw`, `DamageDealt`, `GainLife`, `LoseLife`, `AddCounters`,
`Tap`, `PushSpell` (cast), `PushAbility` (activate), `TurnBegin`, `StepBegin`
with a step id, `DeclareAttacker`, `DeclareBlocker`, `RemoveFromCombat`,
`ControlChange`, `PhaseOut`, `Unattach`, `SeatLeaves`. State triggers carry
the `state` flag and no kind.

### Algorithms

**Observe** (in `act`, after the batch's events are emitted):

```text
observe(batch, phase):                        # phase = LOOK_BACK first, then OTHERS
  for E in batch:
    if trig_index.kinds & bit(kind(E)) == 0: continue
    c = trig_index.bucket[kind(E)] & trig_index.live
    c &= (phase == LOOK_BACK) ? look_back_mask : ~look_back_mask
    for e in bits(c):                           # ascending entry id: deterministic
      if e.qualifier and e.qualifier != qualifier(E): continue
      s = subject(E); v = e.look_back ? lki(s) : chars(s)
      if !sig_test(v, e.subject_filter): continue         # (sig & mask) == want
      if residual ops of the filter fail on v: continue
      if e.batch and pending holds (e.source, e.ability, batch): continue   # 603.2c
      if e.once_each_turn and mark(e).last_turn == turn: continue         # 603.2h
      if e.condition and !run(e.condition): continue      # intervening if (603.4)
      emit TriggerPend(e.source, e.ability, controller at event, regs(E)) # 603.3a
      if e.delayed and e.once: emit DelayedEnd(e.row)     # 603.7b
```

**Placement** (`control::trigger`, runs when the `Sba` frame is idle):

```mermaid
flowchart TB
  A[("pending area")] --> B["next seat, APNAP"]
  B --> C{"two or more?"}
  C -->|yes| D["TriggerOrder decision"]
  C -->|no| E["modes and targets"]
  D --> E
  E --> F{"legal targets?"}
  F -->|no| G["drop the row"]
  F -->|yes| H["push stack object"]
  G & H --> I{"more seats?"}
  I -->|yes| B
  I -->|no| J["back to Sba frame"]
```

Seats are taken from the active seat in turn order (CR 603.3b). Modes and
targets are chosen as the ability goes on the stack (CR 603.3c, 603.3d); a
trigger with no legal target is removed. Returning to the `Sba` frame closes
the CR 117.5 loop.

**State triggers** (CR 603.8): each `state` entry has a condition routine and
its read-set. When the `Sba` frame is idle, `control::trigger` runs the
condition of each live `state` entry whose read-set facets have new
generations since it last ran and whose mark has `on_stack` clear. `on_stack`
is set by `TriggerPend` and cleared by `PopStack` of its stack object or by
`TriggerPut` dropping the row, so it triggers once and not again until its
ability leaves the stack.

**Delayed triggers** (CR 603.7): a resolving routine op `DELAY routine, kind,
filter, once` emits `DelayedAdd`, which writes a delayed row with the creating
ability's controller and source (CR 603.7d, 603.7e). Its `named` ObjRef keeps
naming the object across characteristic changes and fails once the object
changes zones (CR 603.7c by incarnation, CR 400.7).

**Lifetimes.** Each store record has one owner that frees it:

| Record | Freed when | Freed by |
|---|---|---|
| pending row | put on the stack or dropped (CR 603.3) | `control::trigger` (`TriggerPut`) |
| pending row | the turn ends with it unplaced (CR 724.1a) | `control::turn` |
| delayed row | a once-only trigger fires (CR 603.7b) | `gx-core::trigger`, in the observe step (`DelayedEnd`) |
| delayed row | its `expires` turn has passed | `control::turn` at cleanup (`DelayedEnd`) |
| delayed row | its controller leaves the game (CR 800.4a) | `control::game` (`DelayedEnd`) |
| trigger mark | its source no longer resolves, or `last_turn` is past and `on_stack` clear | `gx-core::trigger`: the next `TriggerPend` that needs a row overwrites the lowest such row |
| LKI held by a row | the row is freed | the LKI reference count ([D17](00-decisions.md)) |

### Read-sets and write-sets

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| observe, others | `trig_index` (view); the subject's signature (`CHARS_TYPES`, `CHARS_ABILITIES`, `CONTROLLER`, `ZONE`) and the filter's `ctx_reads`; `PENDING` (marks) | `PENDING` (through `TriggerPend`) |
| observe, look-back | `trig_index` as of the batch start; `LKI` of the subject and source | `PENDING`, `DELAYED` (through `DelayedEnd`) |
| condition (CR 603.4) | the routine's read-set | none |
| `control::trigger` | `PENDING`, `TURN` (APNAP), the cast stages' read-sets | `STACK`, `PENDING` (through `TriggerPut`) |
| `DelayedAdd`, `DelayedEnd` | none | `DELAYED` |
| index pull for a slot | `ZONE`, `CHARS_ABILITIES`, `PHASING`, `FACE_DOWN`, `DELAYED` | `trig_index` (view) |

### Incremental behaviour

```mermaid
stateDiagram-v2
  [*] --> Absent
  Absent --> Live: source enters zone
  Absent --> Live: DelayedAdd
  Live --> Live: subject changes
  Live --> Pending: observe matches
  Pending --> OnStack: TriggerPut
  Pending --> [*]: no legal target
  OnStack --> Live: state entry leaves stack
  Live --> Absent: source leaves
  Live --> Absent: DelayedEnd
```

Presence depends on the source's zone, abilities, face-down status and
phasing, or on a delayed row. A pull refreshes the entries of a slot whose
dirty bits meet those facets, and the delayed entries when `DELAYED` has a new
generation. The subject filter runs at observe time, so a subject's change of
controller or type never touches the index.

### Cost and allocation

- One observe per event: one AND and one branch when nothing listens; a
  look-back kind adds one pull before `emit`, one compare when current.
- k candidates: k signature tests (2 to 4 instructions), residual ops for those
  that pass, a condition routine for those with an intervening "if".
- Placement: O(pending) plus one decision per seat with two or more triggers.
- Pull: O(entries of each dirty slot), through `by_object` and `next`.
- Allocation: none. A full pending area, delayed table or mark table is a
  counted capacity stall with the event that caused it, never a dropped
  trigger.

### Invariants and verify

- `verify` rebuilds `trig_index` from every object in every zone and every
  delayed row, and compares `live`, `kinds` and every bucket.
- `verify` also recomputes, for each event batch, the full set of matching
  abilities by scanning every object (pre-batch for look-back kinds) and fails
  if the observe step found a different set. phase.rs checks only for stale
  off-battlefield entries, in debug builds
  ([trigger_index.rs:35](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/trigger_index.rs#L35)).
- `emit` never reads `trig_index`; no pull happens between a look-back kind's
  `emit` and its look-back observe.
- Pending order equals emit order; placement order is a function of the
  pending order, APNAP and the seats' actions only.

### Failure modes

| Case | CR | Handling |
|---|---|---|
| A creature and the creature with "whenever another creature dies" die together | 603.10a | look-back observe for the whole batch runs before the index is pulled again |
| A trigger's source leaves before it goes on the stack | 603.3a, 603.10 | the pending row keeps the source LKI and the controller from the event |
| An event replaced so that it never happens | 603.2g | observe runs only for events `act` emitted |
| Intervening "if" false at resolution | 603.4 | Resolve frame removes the ability, does nothing |
| A state trigger's state still true after it resolves | 603.8 | triggers again at the next idle `Sba` frame |
| A trigger with no legal targets | 603.3d | removed from pending, never on the stack |
| "Do this only once each turn" | 603.2h | `last_turn` in the store's trigger mark |
| `verify` or undo after a delayed trigger was created | 603.7 | the delayed row is in the store, so the rebuild and the rollback both keep it |

## How the reference engines do it

```mermaid
xychart-beta
  title "gorge status of CR 603 ids (48 ids)"
  x-axis ["follows", "partial", "deviates", "not-impl", "unknown", "no row"]
  y-axis "rule ids" 0 --> 30
  bar [27, 8, 1, 1, 10, 1]
```

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|
| gorge | [`checkTriggers`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/trigger_match.go#L1027), [`checkTriggersNow`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/trigger_match.go#L1037), [`checkFaceTriggers`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/trigger_match.go#L1431), [`putTriggersOnStack`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/trigger_queue.go#L101), [`trigZoneSkipVerify`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/trigger_zoneskip.go#L68) | walks objects with a per-event-kind compiled interest mask and zone skip masks; for a battlefield departure it builds an observer engine over a pre-departure copy of the game and walks that | partial | Look-back over a whole simultaneous batch follows (603.10a). 603.3b is partial: no state-based check between seats' rounds. 603.10d deviates (Kharn-style controller unread); 603.10e not implemented. The zone-skip masks are verified against the full walk in a test mode. |
| Forge | [`resetActiveTriggers`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/trigger/TriggerHandler.java#L188), [`runWaitingTrigger`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/trigger/TriggerHandler.java#L287), [`canRunTrigger`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/trigger/TriggerHandler.java#L384), [`addAllTriggeredAbilitiesToStack`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/zone/MagicStack.java#L825) | rebuilds a flat list of active triggers with `forEachCardInGame`; each waiting event tests every active trigger's mode, then requirements; look-back triggers are skipped for cards not in the last battlefield state | partial | 603.3b correct: players in turn order from the active player each order their own. 603.8 correct: an `Always` trigger already on the stack does not trigger again. Cost: every event tests every active trigger. |
| XMage | [`checkTriggers`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/TriggeredAbilities.java#L102), [`checkTrigger`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/TriggeredAbilities.java#L220), [`checkStateTriggers`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/TriggeredAbilities.java#L80), [`checkTriggered`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L2343) | every triggered ability is tested per event (`checkEventType` first); leaves-the-battlefield triggers take the source from the battlefield LKI map | partial | 603.4 correct: the intervening "if" is checked at trigger time and at resolution ([L74](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/TriggeredAbilityImpl.java#L74), [L260](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/TriggeredAbilityImpl.java#L260)). 603.3b correct: players from the active player, each picking one at a time. State triggers are scanned in full at every check. |
| phase.rs | [`trigger_index.rs`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/trigger_index.rs#L1), [`keys_from_event`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/trigger_index.rs#L491), [`candidates_for_event`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/trigger_index.rs#L1215), [APNAP rank](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/triggers.rs#L4606) | an event-keyed index of battlefield permanents, rebuilt at the end of layer evaluation with best-effort incremental hooks; candidates outside the battlefield are found by other paths | partial | The index over-approximates by an exhaustive match with no wildcard, which is sound. Its own module comment records an unfound maintenance defect: stale entries are filtered by live zone, and the fix covers only the trigger path. |

Probe work per event, on a board with T triggered abilities among N objects:

| Engine | Work when no trigger matches | Look-back mechanism |
|---|---|---|
| gaussian | 1 AND and 1 branch (plus a pull compare for look-back kinds) | look-back observe before the next pull, LKI records |
| gorge | walk of objects whose interest mask has the kind | an observer over a copy of the game |
| Forge | every active trigger (T) | last battlefield state collection |
| XMage | every triggered ability (T) | LKI map by zone |
| phase.rs | bucket of battlefield permanents, plus other paths | zone-change records |

## What we take and what we avoid

- Take phase.rs's over-approximation rule: an entry may register in more buckets
  than it needs, never fewer; the deriver is an exhaustive match.
- Take gorge's batch look-back and its verify-checked skip masks.
- Take Forge's and XMage's APNAP placement loop as written.
- Avoid copying the game to look back; avoid best-effort maintenance with a
  silent fallback; avoid scanning every trigger per event.

## Scenarios

| Scenario | Proves |
|---|---|
| Board wipe kills four creatures and a "whenever another creature you control dies" creature: it triggers three times | 603.10a, 603.2c |
| Two seats each have two upkeep triggers: AP orders and stacks first, NAP second, NAP's resolve first | 603.3b, 101.4 |
| Intervening "if you have 10 or more life" with life dropping before resolution: does nothing | 603.4 |
| "At the beginning of the next end step, return it": the object blinked meanwhile is not returned | 603.7c, 400.7 |
| State trigger "when you control no creatures" with a creature that keeps dying: triggers once per stack exit | 603.8 |
| "When you do" reflexive trigger after a paid optional cost | 603.12 |
| A trigger with only illegal targets is removed and never resolves | 603.3d |
| Damage prevented to 0: "whenever dealt damage" does not trigger | 603.2g, 120.8 |

## Epics and stories

| Item | Kind | Label | Done when |
|---|---|---|---|
| Triggered abilities | epic | area/trigger | every 603 id has a passing scenario |
| `trig_index` buckets and refresh | story | area/view | verify rebuild matches on corpus games |
| Observe in `act` after `emit`, look-back first, LKI reads | story | area/core | look-back scenarios pass; full-scan verify agrees |
| Pending area and `control::trigger` placement | story | area/control | APNAP scenarios pass at 2, 4 and 8 seats |
| Delayed rows and trigger marks in the store, state and reflexive triggers | story | area/trigger | 603.7, 603.8, 603.12 scenarios pass; undo and `verify` keep delayed rows |
| Intervening "if" at both points | story | area/trigger | 603.4 scenarios pass |

## Open questions

1. If one batch both removes a trigger source and grants a look-back ability
   elsewhere (rare), is the pre-batch index always the right one? CR 603.10
   says yes; we need a scenario.
2. 256 entries at four seats: measure the largest Commander board in the corpus
   before fixing the const.
3. Does a state trigger's condition always have a static read-set, or can a
   condition read a count over all objects (then its refresh is a scan)?
4. `PopStack` and `TriggerPut` clear a mark's `on_stack`, so their write-sets in
   03 include `PENDING`; 03 owns that table.

## Glossary additions

- **pending area**: the store's fixed rows of triggered abilities that have
  triggered but are not yet on the stack (CR 603.3).
- **observe**: the last step of `act`: match the event batch against
  `trig_index` and LKI and emit `TriggerPend` for each match.
- **look-back observe**: the observe pass for leaves-the-battlefield and other
  look-back entries, run against the index as it stood before the batch
  (CR 603.10a).
- **delayed row**: a store record for a CR 603.7 delayed trigger.
- **trigger mark**: a store record holding a trigger's `last_turn` (CR 603.2h)
  and `on_stack` (CR 603.8) bookkeeping.
- **state entry**: a `trig_index` entry for a CR 603.8 state trigger.

## Module map additions

- Facets `PENDING` (pending area and trigger marks), `DELAYED` (delayed rows),
  `LKI`, `FACE_DOWN`, `PHASING` if not already listed. No new module:
  `gx-core::trigger` (observe), `gx-core::control::trigger` (placement) and
  `gx-view` (`trig_index`) hold everything here.
