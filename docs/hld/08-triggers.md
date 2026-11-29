# Triggered abilities (HLD to LLD)

A trigger is found by a probe of `trig_index` at the moment an event is
emitted: one bucket per event kind, a 256-bit set of entries, then a signature
test of the event's subject. Look-back triggers (CR 603.10a) probe before the
event writes and read LKI; every other trigger probes after the write. A match
becomes a pending trigger in a fixed 64-entry pending area, and
`control::trigger` puts the pending triggers on the stack in APNAP order, with
a `TriggerOrder` frame for each player who has two or more.

## Rules designed here

- CR 603 in full: trigger conditions, the pending area, placement (603.3),
  intervening "if" (603.4), zone-change triggers and look-back (603.6, 603.10),
  delayed (603.7), state (603.8), reflexive (603.12) triggers.
- CR 700.1 (events, and simultaneous events as one batch), 704.1a, 703.1a
  (abilities that watch for steps or states are triggers, not actions).
- Rule docs that point here: [603](../rules/603-triggered-abilities.md),
  [700](../rules/700-general.md), [703 to 704](../rules/703-704-turn-and-state-based-actions.md),
  [120](../rules/120-damage.md) (120.9 and 120.10 batch reads).

## HLD

### Context

```mermaid
flowchart LR
  subgraph core[gx-core]
    EM[event::emit] -->|"look-back kinds:<br/>probe before write"| TP[trigger::probe]
    EM -->|"other kinds:<br/>probe after write + derive"| TP
    TP --> PA[(pending area<br/>in the store)]
    PR[control::priority] -->|"a player would get priority"| SB[control::sba]
    SB -->|nothing happened| CT[control::trigger]
    PA --> CT
    CT -->|"two or more for one controller"| TO[TriggerOrder frame]
    CT -->|"modes, targets (603.3c, 603.3d)"| CA[control::cast stages]
    CA --> STK[(stack zone)]
  end
  subgraph view[gx-view]
    TI[(trig_index<br/>buckets by event kind)]
    CH[(chars + signatures)]
  end
  TI --> TP
  CH --> TP
  LKI[(LKI records)] --> TP
```

### Flow

```mermaid
sequenceDiagram
  autonumber
  participant Ex as exec
  participant Em as event::emit
  participant Ti as trig_index
  participant Pa as pending area
  participant Sb as Sba frame
  participant Ct as control::trigger
  participant Seat
  Ex->>Em: emit(ZoneMove creature, Battlefield to Graveyard)
  Em->>Ti: probe look-back bucket (pre-event index, pre-event chars)
  Ti-->>Em: entries whose subject filter matches
  Em->>Em: write the move; LKI record kept
  Em->>Ti: probe after-write bucket (refreshed index)
  Em->>Pa: append pending triggers (source, controller, event regs, batch id)
  Note over Ex,Pa: more events, more pending triggers
  Ex->>Sb: a player would get priority (117.5)
  Sb->>Sb: run state-based actions until none (704.3)
  Sb->>Ct: nothing more to do
  loop each seat in APNAP order with pending triggers
    alt two or more
      Ct->>Seat: TriggerOrder decision
      Seat-->>Ct: order
    end
    Ct->>Ct: put each on the stack (modes, targets; drop if no legal target)
  end
  Ct->>Sb: check state-based actions again, then triggers again (117.5)
  Sb-->>Ex: nothing: Priority frame
```

The scope's example: "Whenever another creature you control dies, each opponent
loses 1 life" is entry `{kind ZoneMove Battlefield to Graveyard, subject filter
F12, look-back}`. The probe tests F12's signature mask (creature type bit) and
residual ops (controller equals the source's controller, subject is not the
source) against the dying creature's LKI.

### Decisions

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Finding candidates | `trig_index` bucket per event kind, refreshed from dirty facets | scan every trigger per event (Forge, XMage); rebuild after layers (phase.rs) | an empty bucket is one compare; CR 603.2 needs only abilities that exist at the event |
| Look back in time | probe before the write against the pre-event index and chars; filters read LKI | clone the whole state before the event (gorge); keep a battlefield snapshot (Forge) | CR 603.10a; no copy of the store, the index is not yet refreshed at that point |
| Batches | a batch id in the event regs; look-back probes run for every member before any member writes | one probe per member as it moves | CR 603.10a, 704.8: one look-back state for a simultaneous event |
| Pending area | fixed 64-entry array in the store, in emit order | a heap list | fork is a `memcpy`; deterministic order |
| Placement | `control::trigger` after the Sba frame, APNAP, `TriggerOrder` decision per seat with two or more | auto-order | CR 603.3b, 117.5 |
| Intervening "if" | the condition routine runs at probe time and again when the Resolve frame starts | once | CR 603.4 |
| Delayed triggers | entries created at resolution, flag `once`, removed when they trigger | a separate list scanned every event (Forge) | CR 603.7, 603.7b; same probe path |
| State triggers | a `state` bucket evaluated when the Sba frame is idle; refresh by read-set | a scan at every check (XMage) | CR 603.8 |
| Reflexive triggers | the resolving routine appends straight to the pending area | an index entry | CR 603.12: the trigger event is in the same resolution |

## LLD

### Data

```mermaid
classDiagram
  class TrigEntry {
    source ObjRef 4B
    ability u16
    subject_filter u16
    condition routine u16 (0 = none)
    kind u8
    zones u8 (where the ability functions)
    flags u8: look_back, batch, optional, once, delayed, state, on_stack
    turn_limit u8 (once each turn, 603.2h)
    last_turn u16
    controller u8 (delayed only)
  }
  class TrigIndex {
    entries TrigEntry[256] (20 B each)
    live u256
    bucket u256[KINDS=64]
    by_object u8[512]
  }
  class Pending {
    entry u8 or reflexive routine u16
    source ObjRef
    source_lki u8 (LKI record, 255 = live)
    controller u8
    regs EventRegs 16B: subject ObjRef, amount, batch id
  }
  class PendingArea {
    items Pending[64] (28 B each)
    count u8
  }
  TrigIndex "1" *-- "256" TrigEntry
  PendingArea "1" *-- "64" Pending
```

Budget at four seats: entries 5,120 B, buckets 2,048 B, `by_object` 512 B,
pending 1,792 B: 9.5 KB. At eight seats the entry cap goes to 512 and the sets
to 512 bits: 19 KB. The `TriggerOrder` frame holds up to 64 pending indexes
(64 B) plus a cursor.

Bucket kinds: the replaceable kinds of [07](07-replacement.md) plus attack,
block, cast, activate, counter, step begins (one kind per step: untap, upkeep,
draw, main, beginning of combat, declare attackers, declare blockers, combat
damage, end of combat, end, cleanup), phase out, unattach, control change,
player loses, planeswalk, and `state`.

### Algorithms

**Probe** (cost one AND and one compare when empty):

```text
probe(E, phase):                              # phase = BEFORE for look-back kinds, AFTER otherwise
  c = trig_index.bucket[kind(E)] & trig_index.live
  c &= (phase == BEFORE) ? look_back_mask : ~look_back_mask
  for e in bits(c):                           # ascending entry id: deterministic
    s = subject(E); v = e.look_back ? lki(s) : chars(s)
    if !sig_test(v, e.subject_filter): continue        # (sig & mask) == want
    if residual ops of the filter fail on v: continue
    if e.batch and pending holds (e, batch(E)): continue  # "one or more" fires once (603.2c)
    if e.turn_limit and e.last_turn == turn: continue     # 603.2h
    if e.condition and !run(e.condition): continue        # intervening if (603.4)
    pending.push(e, source, controller(e at event time), regs(E))   # 603.3a
    if e.delayed and e.once: trig_index.live -= e        # 603.7b
```

**Placement** (`control::trigger`, runs when the Sba frame is idle):

```mermaid
flowchart TB
  A[pending area not empty] --> B[take seats in APNAP order<br/>from the active seat]
  B --> C{this seat has 2 or more?}
  C -- yes --> D[TriggerOrder decision]
  C -- no --> E
  D --> E[for each in chosen order:<br/>modes 603.3c, targets 603.3d]
  E --> F{legal targets?}
  F -- no --> G[removed, never on stack]
  F -- yes --> H[push as stack object; state entry gets on_stack]
  G --> I{more seats?}
  H --> I
  I -- yes --> B
  I -- no --> J[back to Sba frame: 117.5 loop]
```

**State triggers** (CR 603.8): each `state` entry has a condition routine and
its read-set. When the Sba frame is idle, `control::trigger` runs the condition
of each live `state` entry whose read-set meets facets dirtied since it last ran
and that is not `on_stack`. It triggers once and not again until its stack
object leaves the stack.

**Delayed triggers** (CR 603.7): a resolving routine op `DELAY ability, kind,
filter, once` creates an entry with the creating ability's controller and
source (603.7d, 603.7e). An ObjRef in its filter or regs keeps naming the
object across characteristic changes and fails once the object changes zones
(603.7c by incarnation, CR 400.7).

### Read-sets and write-sets

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| probe, after write | `TRIG_INDEX`; the subject's signature (`CHARS_TYPES`, `CHARS_ABILITIES`, `CONTROLLER`, `ZONE`) and the filter's `ctx_reads` | `PENDING` |
| probe, look-back | `TRIG_INDEX` before refresh; `LKI` record of the subject and source | `PENDING`, `LKI` |
| condition (603.4) | the routine's read-set | none |
| `control::trigger` | `PENDING`, `TURN` (APNAP), the cast stages' read-sets | `STACK`, `PENDING`, `TRIG_INDEX` (`on_stack`, `last_turn`) |
| index refresh for an object | `ZONE`, `CHARS_ABILITIES`, `PHASING`, `FACE_DOWN` | `TRIG_INDEX` |

### Incremental behaviour

```mermaid
stateDiagram-v2
  [*] --> Absent
  Absent --> Live: source enters a zone in entry.zones,<br/>gains the ability, or DELAY op
  Live --> Live: subject-side changes (no refresh)
  Live --> Pending: probe matches
  Pending --> OnStack: control::trigger puts it on the stack
  Pending --> [*]: no legal target (603.3d)
  OnStack --> Live: state entry, after its object leaves the stack
  Live --> Absent: source leaves, loses ability, phases out;<br/>delayed once-only fired; duration ends
```

Presence depends on the source's zone, abilities, face-down status and phasing.
`derive` refreshes the entries of a slot whose dirty bits meet those facets.
The subject filter runs at probe time, so a subject's change of controller or
type never touches the index.

### Cost and allocation

- One probe per event: 1 AND and 1 compare when nothing listens; a look-back
  kind costs two probes (before and after).
- k candidates: k signature tests (2 to 4 instructions), residual ops for those
  that pass, a condition routine for those with an intervening "if".
- Placement: O(pending) plus one decision per seat with two or more triggers.
- Refresh: O(entries of the dirty slot).
- Allocation: none; the pending area overflowing 64 is a hard error with the
  event that caused it, never a dropped trigger.

### Invariants and verify

- `verify` rebuilds `trig_index` from every object in every zone and every
  delayed record, and compares `live`, every bucket and `on_stack` flags.
- `verify` also recomputes, for each emitted event, the full set of matching
  abilities by scanning every object (pre-event for look-back kinds) and fails
  if the probe found a different set. This is the check phase.rs's comments
  say it lacks.
- Pending order equals emit order; placement order is a function of the
  pending order, APNAP and the seats' actions only.

### Failure modes

| Case | CR | Handling |
|---|---|---|
| A creature and the creature with "whenever another creature dies" die together | 603.10a | look-back probes for the whole batch run before any member moves |
| A trigger's source leaves before it goes on the stack | 603.3a, 603.10 | pending keeps the source LKI and controller from the event |
| An event replaced so that it never happens | 603.2g | probes run only for events that write |
| Intervening "if" false at resolution | 603.4 | Resolve frame removes the ability, does nothing |
| A state trigger's state still true after it resolves | 603.8 | triggers again at the next idle Sba frame |
| A trigger with no legal targets | 603.3d | removed from pending, never on the stack |
| "Do this only once each turn" | 603.2h | `last_turn` stamp on the entry |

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
| gaussian | 1 compare (2 for look-back kinds) | probe before write, LKI records |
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
| Probe before and after write, LKI reads | story | area/core | look-back scenarios pass; full-scan verify agrees |
| Pending area and `control::trigger` placement | story | area/control | APNAP scenarios pass at 2, 4 and 8 seats |
| Delayed, state and reflexive triggers | story | area/trigger | 603.7, 603.8, 603.12 scenarios pass |
| Intervening "if" at both points | story | area/trigger | 603.4 scenarios pass |

## Open questions

1. Look-back probes read the index before its refresh. If an event both removes
   a trigger source and grants a look-back ability elsewhere (rare), is the
   pre-event index always the right one? CR 603.10 says yes; we need a scenario.
2. 256 entries at four seats: measure the largest Commander board in the corpus
   before fixing the const.
3. Does a state trigger's condition always have a static read-set, or can a
   condition read a count over all objects (then its refresh is a scan)?

## Glossary additions

- **pending area**: the store's fixed array of triggered abilities that have
  triggered but are not yet on the stack (CR 603.3).
- **look-back probe**: a `trig_index` probe run before an event writes, against
  the pre-event index and LKI (CR 603.10a).
- **delayed entry**, **state entry**: `trig_index` entries for CR 603.7 and 603.8.

## Module map additions

- Facets `TRIG_INDEX`, `PENDING`, `LKI`, `FACE_DOWN`, `PHASING` if not already
  listed. No new module: `gx-core::trigger` (probe), `gx-core::control::trigger`
  (placement), `gx-view::trig_index` hold everything here.
