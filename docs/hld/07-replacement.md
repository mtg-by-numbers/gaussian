# Replacement and prevention (HLD to LLD)

Every replaceable event kind owns one bucket in `repl_index`: a 128-bit set of
replacement entries. `emit` tests the bucket before it writes; an empty bucket
costs one compare, so the common event pays nothing for CR 614 to 616. When the
bucket is not empty, a `Replace` frame holds the proposed event, filters the
candidates by signature mask, asks the deciding seat for an order in the CR
616.1 classes, and marks each applied entry so it never applies twice (CR 614.5).

## Rules designed here

- CR 614 (replacement effects), 615 (prevention effects), 616 (their interaction).
- CR 120.4b and 120.4c: the replacement stages of `DEAL_DAMAGE` (the op is drawn in
  [CR 120 Damage](../rules/120-damage.md)).
- Rule docs that point here: [614 to 616](../rules/614-616-replacement-prevention.md),
  [120](../rules/120-damage.md), [703 to 704](../rules/703-704-turn-and-state-based-actions.md) (704.5f and 704.5g regeneration and the 704.7 can't-lose replacements),
  [705 to 706](../rules/705-706-coins-and-dice.md) (706.2b roll modifiers).

## HLD

### Context

```mermaid
flowchart LR
  subgraph prog[program]
    RD["replacement definitions<br/>(event kind, class, filters, routine)"]
  end
  subgraph core[gx-core]
    EX[exec routine] -->|"emit(event)"| EM[event::emit]
    EM -->|bucket test| RI
    EM -->|bucket not empty| RF["Replace frame<br/>(control::choose for order)"]
    RF -->|apply routine| EX
    RF -->|event survives| WR[write-set to store]
  end
  subgraph view[gx-view]
    RI[(repl_index<br/>buckets by event kind)]
    CH[(chars + signatures)]
    CE[(ce: effect records, shields)]
  end
  RD --> RI
  CH --> RI
  CE --> RI
  WR -->|dirty facets| RI
```

`gx-core::replace` owns the procedure; `gx-view::repl_index` owns the buckets.
Self-replacement effects (CR 614.15) never enter the index: `gx-compile::routine`
compiles them as a branch of the routine that proposes the event, so they apply
before any other effect, as CR 616.1a requires.

### Flow

```mermaid
sequenceDiagram
  autonumber
  participant Ex as exec (routine)
  participant Em as event::emit
  participant Ri as repl_index
  participant Rf as Replace frame
  participant Ch as control::choose
  participant St as store
  Ex->>Ex: self-replacement branch (614.15, 616.1a)
  Ex->>Em: propose event E (applied set empty)
  Em->>Ri: bucket[kind(E)] & ~applied
  alt bucket empty
    Em->>St: write E
  else candidates
    Em->>Rf: push Replace{E, applied}
    Rf->>Rf: filter candidates (signature test, residual ops)
    Rf->>Rf: keep the earliest 616.1 class present (can't, b, c, d, e)
    opt two or more left, or one optional
      Rf->>Ch: decision for the deciding seat (616.1)
      Ch-->>Rf: chosen entry
    end
    Rf->>Ex: run entry routine on E (modify, instead, skip, prevent)
    Ex-->>Rf: E' or nothing; applied += entry
    Rf->>Ri: re-probe E' (616.1f, 616.2)
    Rf->>St: write E' when no candidate is left
  end
```

A modified event keeps the applied set of the event it replaced; events the
routine emits "instead" inherit it too, so an entry gets one chance at the event
and everything that replaces it (CR 614.5). The re-probe after each application
is what makes newly applicable effects appear (CR 616.2) and spent ones vanish
(CR 616.1f).

### Decisions

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Where applicability is found | `repl_index` bucket per event kind, refreshed from dirty facets | scan every object per event (Forge, XMage); rebuild an index per event (phase.rs) | an empty bucket is one compare; CR 614.4 needs only entries that exist before the event |
| Self-replacement | compiled inline in the proposing routine | an index class sorted first | CR 614.15 says it is part of the effect itself; CR 616.1a then holds by construction; gorge does the same |
| Ordering classes | one 3-bit `class` per entry: can't, control, copy, back face, other | one flat choice | CR 614.17c, 616.1b to 616.1e; Forge's `ReplacementLayer` and XMage's ETB event split show the need |
| Who chooses | affected object's controller, else its owner; else the affected player; APNAP when several choose at once | the event's player (XMage) | CR 616.1 |
| Applied tracking | 128-bit `applied` set carried in the `Replace` frame and inherited by child events | a global "has run" flag per effect (Forge) | CR 614.5, 616.1f; a per-event set survives nested replacements and forks |
| Suspension for a choice | the `Replace` frame on the control stack | a callback into the seat | `step()` must return at every decision; a frame resumes after `apply(action)` |
| Prevention | same index; shields are effect records with a remaining amount | a separate prevention pass | CR 615.1 and 616.1 treat both alike |
| ETB replacements | probe the entering object's own definition against its projected `chars` | look only at objects already on the battlefield | CR 614.12 |

## LLD

### Data

```mermaid
classDiagram
  class ReplEntry {
    source ObjRef 4B
    routine u16
    affected_filter u16
    source_filter u16
    kind u8
    class u3
    flags u5: optional, prevention, shield, once, from_rules
    shield ShieldId u8
    timestamp u32 (from ce or the source)
  }
  class ReplIndex {
    entries ReplEntry[128] (16 B each)
    live u128
    bucket u128[KINDS=48]
    by_object u8[512] (first entry of a slot, 255 = none)
  }
  class Shield {
    remaining u16
    recipient ObjRef or seat
    source_filter u16
    expires u8 (end of turn, next use)
  }
  class ReplaceFrame {
    event EventRegs 24B
    applied u128
    cand u128
    decider u8
    stage u8
  }
  ReplIndex "1" *-- "128" ReplEntry
  ReplEntry --> Shield
```

Budget: entries 2,048 B, buckets 768 B, `by_object` 512 B, shields 32 x 12 =
384 B; total 3.7 KB at four seats. At eight seats the entry cap doubles to 256
(a const tied to the seat count) and the sets widen to 256 bits: 7.4 KB. A
`Replace` frame is 64 B; nesting depth is capped at 8 frames (512 B).

Event kinds that have a bucket (48): zone moves split by destination
(to battlefield, to graveyard, to exile, to hand, to library), draw, discard,
mill, damage would be dealt, life gain, life loss, add counters, remove
counters, create token, tap, untap, destroy, sacrifice, produce mana, begin
turn, begin phase, begin step, untap step, coin flip, die roll, search, scry,
surveil, lose the game, win the game, attach, turn face up, transform, and the
rest of the CR 701 keyword actions an Oracle replacement names. Kinds that no
card replaces have no bucket and skip the test entirely at compile time.

### Algorithms

**Probe** (inside `emit`, cost one AND and one compare when empty):

```text
probe(E, applied):
  c = repl_index.bucket[kind(E)] & repl_index.live & ~applied
  if c == 0: return WRITE
  for e in bits(c):                       # ascending entry id, deterministic
    if !sig_test(affected(E), entry.affected_filter): clear e   # (sig & mask) == want
    elif !sig_test(source(E), entry.source_filter): clear e
    elif residual ops of either filter fail: clear e
    elif shield and shield.remaining == 0: clear e
  if c == 0: return WRITE
  push Replace{E, applied, cand=c}; return SUSPENDED
```

**Replace frame step** (CR 616.1, cost one probe per application):

```mermaid
flowchart TB
  A[cand set] --> B{any class can't?}
  B -- yes --> X["event does not happen (614.17)<br/>pop, return nothing"]
  B -- no --> C[keep lowest class present:<br/>control, copy, back face, other]
  C --> D{one entry and mandatory?}
  D -- yes --> F[apply it]
  D -- no --> E["Choose decision for decider<br/>(616.1, 616.1e)"]
  E --> F
  F --> G[run entry routine on event regs]
  G --> H{routine result}
  H -- modified --> I[applied += e; re-probe E']
  H -- instead --> J[emit new events with applied inherited]
  H -- skip or prevent --> K[event dropped; rider ops run after (615.5)]
  I --> A
  I -- no candidates --> W[write E']
```

**Decider** (CR 616.1): the controller of the affected object, its owner when it
has none (a card in a hidden zone), the player under whose control it would
enter for a move to the battlefield, or the affected player. When one event
affects several objects controlled by different players (a batch), the frame
asks each decider in APNAP order, one sub-event per decider.

**ETB projection** (CR 614.12): a zone move to the battlefield computes the
entering object's `chars` into a scratch slot as if it were on the battlefield
(its own statics plus `ce` entries that would apply), then adds its own
definition's ETB entries to the candidate set for this event only. Cost: one
`chars` computation per entering object whose definition or whose affecting
`ce` carries an ETB replacement; otherwise zero.

**Shields** (CR 615.7 to 615.11): a shield's routine prevents
`min(amount, remaining)`, emits `ShieldUse{shield, n}` and the reduced damage
continues. For a batch with two or more sources aimed at one shielded recipient,
the frame asks the recipient's controller how to split the prevention (615.7).
Damage that can't be prevented (615.12) runs the shield's rider ops with
`n = 0` and leaves `remaining` untouched.

**Skip** (CR 614.10, 614.1b): `control::turn` and `control::step` propose
`BeginTurn`, `BeginPhase` or `BeginStep` before they push the frame. A skip
routine drops the proposal, so nothing scheduled for that occurrence happens
(614.10a). "Skip, then do X" (614.10b) is an instead routine.

**Draw** (CR 614.11): `Draw` is proposed whether or not the library is empty;
only an unreplaced draw from an empty library sets the 704.5b flag.

### Read-sets and write-sets

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| probe | `REPL_INDEX` buckets; signature of the affected object and of the source (`CHARS_TYPES`, `CHARS_ABILITIES`, `CONTROLLER`, `ZONE` bits in the signature) plus each filter's `ctx_reads` | none |
| `Replace` frame | `CONTROLLER`, `OWNER` (decider), `TURN` (APNAP order) | `CONTROL` (frame push and pop) |
| entry routine | the routine's compiled read-set | the write-set of the events it emits |
| `ShieldUse` | `SHIELDS` | `SHIELDS` |
| index refresh for an object | `ZONE`, `CHARS_ABILITIES`, `PHASING`, `COUNTERS` (shield and finality counters only), `CE` | `REPL_INDEX` |

### Incremental behaviour

```mermaid
stateDiagram-v2
  [*] --> Absent
  Absent --> Live: source enters its active zone (614.4)<br/>or ce record created at resolution
  Live --> Live: chars change keeps the ability (no refresh of buckets)
  Live --> Spent: once-only shield or next-time effect used (615.8)
  Live --> Absent: source leaves zone, loses the ability,<br/>phases out, or the duration ends
  Spent --> Absent: removed at the next derive
```

An entry's presence depends only on the source's zone, abilities and phasing,
or on a `ce` record. `derive` refreshes the entries of a slot whose dirty bits
meet `{ZONE, CHARS_ABILITIES, PHASING}`, or whose `COUNTERS` changed when the
slot has a counter-sourced entry. Filters are not part of presence: they run at
probe time, so a change of controller or type never touches the index.

### Cost and allocation

- Event with an empty bucket: 1 AND, 1 compare. Most events in a game: damage,
  life change and zone moves on a board with no replacement sources.
- Event with k candidates: k signature tests (2 to 4 instructions each), the
  residual ops of the few that pass, then one more probe per application.
- Refresh: O(entries of the dirty slot), at most a few per slot.
- Allocation: none. All records are fixed arrays in the store; `gx-core` and
  `gx-view` are `no_std` without `alloc`.

### Invariants and verify

- `verify` rebuilds `repl_index` from scratch (every object in every zone, every
  `ce` record, every rules-sourced entry) and compares `live` and every bucket.
- Every candidate application adds its entry to `applied`; an assert fails if a
  probe returns an entry already in `applied` (614.5).
- `Replace` depth never exceeds 8; reaching it is a compile-time card error, not
  a silent stop.
- The probe never reads a facet outside the entry filters' declared read-sets
  (checked under `verify` by recording reads).

### Failure modes

| Case | CR | Handling |
|---|---|---|
| Two replacements each want to apply first | 616.1 | decider chooses; one application per probe |
| Replacement source leaves during the event | 614.4 | entries are fixed at the probe; a later probe sees the refreshed index |
| A replacement would apply to its own output | 614.5 | `applied` inherited by modified and instead events |
| "Can't" and a replacement on the same event | 614.17c | class can't wins; only the inline self-replacement already ran |
| Unpreventable damage meets a shield | 615.12 | rider runs, shield not reduced |
| A token-creation or counter replacement on an event a replacement produced | 614.16 | child events probe the same buckets |
| An index entry cap overflow | none | compile-time: a game whose decks can exceed the cap gets the 8-seat layout; at run time it is a hard error, never a dropped entry |

## How the reference engines do it

```mermaid
xychart-beta
  title "gorge status of CR 614, 615, 616 ids (64 ids)"
  x-axis ["follows", "partial", "not-impl", "unknown", "no row"]
  y-axis "rule ids" 0 --> 40
  bar [38, 6, 2, 15, 3]
```

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|
| gorge | [`applyReplacements`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/replacement.go#L56), [`forEachReplacementSourceFor`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/repl_zoneskip.go#L281), [`replacementAskPlayer`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/replacement.go#L842), [`dropAppliedReplacements`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/replacement_updated.go#L178) | walks every replacement-carrying object in zone order, skipping zones whose event-bit summary mask lacks the event kind; per-event-kind entry points (life, damage, draw, moves) | partial | Applied set per event (614.5, 616.1f) and the affected-player decider (616.1) follow. 616.1b and 616.1c are not implemented (control and copy ETB classes are never read). The summary mask is checked against the full walk in a verify mode, which is the model for our `verify`. |
| Forge | [`getReplacementList`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/replacement/ReplacementHandler.java#L69), [`run`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/replacement/ReplacementHandler.java#L187), [`ReplacementLayer`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/replacement/ReplacementLayer.java#L8) | for each event, `forEachCardInGame` over every card, then filters by mode and layer; runs the layers CantHappen, Control, Copy, Transform, Other in order; the affected card's controller or the affected player chooses | partial | 616.1b to 616.1d classes are correct by the layer enum. The applied set is a handler-wide `hasRun` set cleared after the run, so a nested replacement of an unrelated event in the same chain sees the outer effect as spent. Every event scans every card in the game. |
| XMage | [`getApplicableReplacementEffects`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/effects/ContinuousEffects.java#L354), [`replaceEvent`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/effects/ContinuousEffects.java#L850) | iterates every registered replacement and prevention effect per event, tests `checksEventType` then `applies`; the event's player chooses | partial | 614.5 follows through the event's applied-effect id list. The chooser is `event.getPlayerId()`, which is the affected player only when the event's constructor set it so (616.1). The 616.1a to 616.1d classes are separate event types for entering the battlefield ([`GameEvent`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/events/GameEvent.java#L437)), not a general ordering. |
| phase.rs | [`rebuild_replacement_index`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/replacement.rs#L8655), [`prepare_replacement_index_for_pipeline`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/replacement.rs#L8678), [`pipeline_loop`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/replacement.rs#L13055) | an index keyed by replacement event, but marked dirty and rebuilt from every active replacement at the start of every `replace_event`; candidates are then narrowed to the earliest 616.1 step present; applied keys travel with the proposed event | partial | The 616.1a to 616.1e ordering and the per-event applied set follow. The index buys nothing per event because it is rebuilt each time. A depth cap stops the pipeline silently, and CR 615.7 multi-source shields are declared unmodelled in its own comment. |

Probe work per event, by engine, on a board with R replacement sources among
N objects:

| Engine | Work when no replacement applies | Work when k apply |
|---|---|---|
| gaussian | 1 compare | k signature tests, then one probe per application |
| gorge | walk of hot objects in zones whose mask has the kind | same walk, then match each line |
| Forge | every card in the game (N) | N, repeated per layer and per application |
| XMage | every registered effect (R) | R per application |
| phase.rs | rebuild over all active replacements (R), then the bucket | the same, repeated per application |

## What we take and what we avoid

- Take Forge's ordering classes as an explicit field, and phase.rs's rule that
  only the earliest class present is offered.
- Take gorge's inline self-replacement and its verify-checked summary masks.
- Take XMage's applied list carried on the event, widened to a fixed bit set.
- Avoid any per-event scan or rebuild; avoid a global "has run" flag; avoid a
  silent depth cap.

## Scenarios

| Scenario | Proves |
|---|---|
| Two "if you would draw" replacements: the player orders them; each applies once | 616.1, 616.1e, 614.5 |
| Doubling Season-style counter doubler with two copies: x4, not x2 or a loop | 614.5, 616.1f |
| A clone entering under an opponent's control effect: control class chosen before copy | 616.1b, 616.1c |
| Self-replacement in a spell ("instead, if...") applies before a global replacement | 614.15, 616.1a |
| Prevent the next 3 damage; two sources deal 2 each at once; controller picks the split | 615.7 |
| Damage can't be prevented; the shield's rider still runs; shield still at 3 | 615.12, 615.12a |
| "Skip your next draw step": the delayed trigger "at the beginning of your next draw step" waits | 614.10, 614.10a |
| Empty library and a draw replacement: no 704.5b loss | 614.11 |
| A "can't gain life" effect and a life-gain replacement: nothing happens | 614.17c |
| A replacement source destroyed by the same event it would replace still applies | 614.4 |

## Epics and stories

| Item | Kind | Label | Done when |
|---|---|---|---|
| Replacement and prevention | epic | area/replace | every 614 to 616 id has a passing scenario |
| `repl_index` buckets and refresh | story | area/view | verify rebuild matches on the corpus games |
| Probe in `emit` | story | area/core | empty-bucket cost measured at 1 compare per event kind |
| `Replace` frame and 616.1 classes | story | area/core | ordering scenarios pass at 2 and 4 seats |
| Shields and riders | story | area/replace | 615.7 to 615.12 scenarios pass |
| ETB projection | story | area/replace | 614.12 and 616.1b to 616.1d scenarios pass |
| Skip proposals in turn and step frames | story | area/control | 614.10 scenarios pass |

## Open questions

1. Do view caches live inside the store (fork stays one `memcpy`, the store
   grows by about 4 KB here) or beside it (fork copies two buffers)? This doc
   assumes inside.
2. 616.1 with one event affecting objects of several controllers: is splitting
   into one sub-event per decider equivalent in every case, or does a batch-level
   choice exist (CR 614.12b points to one)?
3. Is 128 entries enough at four seats for every Commander deck in the corpus?
   Measure the maximum live entry count before fixing the const.

## Glossary additions

- **Replace frame**: the frame that holds a proposed event, its applied set and
  its candidates while CR 616.1 is followed.
- **applied set**: the bit set of replacement entries that have already applied
  to an event and the events that replaced it (CR 614.5).
- **probe**: one test of an event against a `repl_index` or `trig_index` bucket.
- **class** (of a replacement entry): its CR 616.1 step: can't, control, copy,
  back face, other.
- **shield**: a prevention record with a remaining amount (CR 615.7).
- **ETB projection**: the entering object's `chars` computed as if it were on the
  battlefield, for CR 614.12.

## Module map additions

- `gx-core` | `control::replace` | the `Replace` frame (CR 616.1 order, choices) |
  `frame`, `decision`. `gx-core::replace` keeps the probe and the routines.
- Facets `REPL_INDEX`, `SHIELDS`, `PHASING` if not already listed.
