# Events, journal and determinism (HLD to LLD)

Every write to the store is one 16-byte **event** passed to `emit`, and each of
the 56 event kinds declares a static **write-set**. `emit` folds the event,
bumps the **generation** of each facet it wrote, sets **dirty** bits, and hands
the event to the **journal**, a type parameter that costs nothing when it is
`NoJournal`. Random outcomes are `Chance` events whose values the journal
records, so a **replay** is a state blob plus the actions and chance values
after it, and never needs the seed. Terms: [glossary](../glossary.md).

## Rules designed here

| CR | What this topic fixes | Rules doc |
|---|---|---|
| 701 (all keyword actions) | each keyword action is one event kind, or a `ZoneMove` with a named `cause` (table below) | the 701 docs |
| 121.1, 121.2, 121.5 | `Draw` is its own kind; a library-to-hand `ZoneMove` is not a draw | [121](../rules/121-drawing.md) |
| 119.3, 119.5 | life changes only through `GainLife` and `LoseLife`; there is no "set life" kind | [119](../rules/119-life.md) |
| 400.7 | `ZoneMove` is the only kind that bumps an incarnation | 400 docs, [01](01-store-identity-zones.md) |
| 500.12 | no event is emitted between steps; `StepEnd` and `StepBegin` are adjacent | [500 to 505](../rules/500-505-turn-beginning-main.md) |
| 603.2 | trigger events are emitted events, matched after the fold | [08](08-triggers.md) |
| 701.24, 705, 706 | shuffles, coin flips and die rolls draw through `Chance` | 701 and 705/706 docs |
| 733.1 | the `Undo` journal rolls an illegal action back | [732, 733](../rules/732-733-shortcuts-illegal-actions.md), [04](04-control-stack.md) |
| 104.4b, 732.4 | a loop of mandatory actions is detected from journal marks | [732, 733](../rules/732-733-shortcuts-illegal-actions.md) |

## HLD

### Context

```mermaid
flowchart LR
  subgraph core[gx-core]
    exec[exec<br/>ops and frames] -->|"emit(event)"| em[event::emit]
    rng[rng<br/>ChanceSource] -->|Chance| em
    em -->|fold| st[(store facets)]
    em -->|"gen[f] += 1, dirty bits"| gd[(generations<br/>dirty)]
    em -->|"J::record"| jr[journal: NoJournal / Undo / Full]
  end
  gd --> dv[gx-view derive]
  em -->|"event after fold"| ti[trig_index probe]
  jr -->|Full| log[gx-log<br/>ring + chain hash]
  log --> rp[gx-log replay]
  log --> bl[gx-blob export]
```

`emit` is the only function in the suite that takes `&mut` to a store facet.
Replacement (`gx-core::replace`) runs before `emit` and rewrites or drops the
event; triggers read the event after the fold. Views never write.

### Flow

```mermaid
sequenceDiagram
  autonumber
  participant X as exec (op or frame)
  participant R as replace
  participant E as event::emit
  participant S as store
  participant J as journal J
  participant T as trigger
  X->>R: proposed event (e.g. ZoneMove cause Destroy)
  R-->>X: event after replacements (maybe none, maybe several)
  X->>E: emit(ev)
  E->>J: J::before(ev, store): Undo saves prior values
  E->>S: fold(ev): write only facets in WRITES[ev.kind]
  E->>S: gen[f] += 1 for f in WRITES[kind]; dirty[slot] |= WRITES[kind]
  E->>J: J::record(ev): Full appends
  E->>T: match ev against trig_index (pending triggers)
  E-->>X: done
```

### Decisions

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Mutation door | one `emit`, folds are private to `gx-core::event` | direct field writes with notification events (Forge, XMage, phase.rs) | A missing write-set is a compile error, not a stale view; gorge's [`events.Apply`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/events/apply.go#L155) proves one door holds in a full engine. |
| Event size | 16 bytes fixed, variable payload in a side area | an enum of arbitrary size (phase.rs [`GameEvent`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/events.rs#L985)) | Fixed rows journal and hash with no allocation; a shuffle's order goes to the payload area. |
| Kind numbering | `#[repr(u8)]`, append-only, ordinals frozen by a test | renumbering per release | Logs and chain hashes stay valid across versions; gorge does the same ([`Kind`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/events/event.go#L48)). |
| Keyword actions | `ZoneMove` with a `cause` byte for the moving ones (destroy, sacrifice, exile, discard, mill, counter, return); own kinds for the rest | one kind per keyword action | Triggers that say "dies" or "leaves" match one kind with a mask on `cause`. |
| Journal | type parameter `J: Journal`; `NoJournal` is a ZST | a runtime flag; always journal | Search and bench pay nothing; the same code serves undo and replay. |
| Randomness | `Chance` events; `ChanceSource` is `Rng` live or `Tape` in replay | replay from the seed (gorge, phase.rs) | A replay survives a generator change, an engine fix that draws one more number, and an import from another engine that never had our seed. |
| Generator | xoshiro256** written in `gx-core::rng`, 32 bytes in the store header | ChaCha20 (phase.rs), PCG (gorge [`rng.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/rng.go#L14)) | Fast, `no_std`, no dependency, `Copy`; cryptographic strength buys nothing once outcomes are recorded. |
| Undo | inverse records into a caller-lent buffer, rolled back to a mark | whole-state copy at each bookmark (XMage, phase.rs) | A cast rolls back in about the bytes it wrote; fork (`memcpy` of 64 KB) is the fallback when the buffer is full. |
| Chain hash | 64-bit rolling hash in `gx-log`, over the 16-byte rows | SHA-256 per event (gorge [`Log`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/events/log.go#L16)) | Divergence detection, not security; the blob differ names the facet. |

## LLD

### Data

```mermaid
classDiagram
  class Event {
    kind u8
    cause u8
    seat u8
    flags u8
    a ObjRef 4
    b ObjRef_or_i32 4
    c u32 (amount, zone pair, payload offset)
  }
  class FacetGen {
    gen u32 [64]
  }
  class Dirty {
    slots u64 [8] (one bit per slot)
    obj u32 [512] (object facet bits)
    seat u32 [N]
    global u64
  }
  class UndoRec {
    ev_index u32
    prior [u8; 8] or payload offset
  }
  class Journal {
    <<trait>>
    before(ev, store)
    record(ev)
    mark() Mark
    rollback(store, Mark)
  }
  Journal <|.. NoJournal
  Journal <|.. Undo
  Journal <|.. Full
  Undo o-- UndoRec
```

| Record | Bytes at 4 seats | at 8 seats | Lives in |
|---|---|---|---|
| facet generations, 64 x u32 | 256 | 256 | store |
| dirty: slot bitmap 64, object bits 2,048, seat bits, global | 2,136 | 2,152 | store |
| rng state | 32 | 32 | store header |
| payload area (shuffle orders, multi-object lists), reset each transition | 1,024 | 1,024 | store |
| Undo buffer (default) | 16 KB lent by caller | 16 KB | caller |
| Full ring | per game, `alloc_scope!(log.ring)` | same | `gx-log` |

The dirty and generation records are about 3.4 KB of the 64 KB store budget.
Object facets fit 32 bits; seat and global facets use the upper half of the
64-bit facet space.

### The event catalogue

Each kind has one write-set, declared beside it in `const WRITES: [FacetSet; 56]`.
CR 701 agents map keyword actions to the row named here.

| Family | Kind | Payload | Write-set | CR 701 actions mapped here |
|---|---|---|---|---|
| zone | `ZoneMove` | obj, to zone, position, `cause` | `ZONE`, `INCARNATION`, `LKI`, `ORDER` | destroy (701.8), sacrifice (701.21), exile (701.13), discard (701.9), mill (701.17), counter (701.6), return, put onto the battlefield |
| zone | `Draw` | seat, obj | `ZONE`, `INCARNATION`, `ORDER`, `DRAW_TALLY` | draw (121) |
| zone | `Shuffle` | seat, payload: new order | `ORDER` | shuffle (701.24) |
| zone | `LibraryOrder` | seat, payload: chosen order | `ORDER` | scry (701.22), surveil (701.25) order part |
| zone | `Reveal`, `LookAt`, `Conceal` | obj or zone, seats | `KNOWN` | reveal (701.20), look |
| status | `Tap`, `Untap` | obj | `TAPPED` | tap, untap (701.26) |
| status | `PhaseOut`, `PhaseIn` | obj | `PHASED` | phasing (702.26) |
| status | `TurnFaceUp`, `TurnFaceDown`, `SetFace` | obj, face | `FACE`, `CHARS_BASE` | manifest (701.40), cloak (701.58), transform (701.27), convert (701.28) |
| status | `Attach`, `Unattach` | obj, host | `ATTACH` | attach (701.3), unattach |
| status | `ControlChange` | obj, seat, ce id | `CONTROLLER` | exchange control (701.12) |
| status | `Designate`, `Undesignate` | obj or seat, designation id | `DESIGNATION` | goad (701.15), suspect, monarch (725), initiative (726), day and night |
| counter | `AddCounters`, `RemoveCounters` | obj or seat, counter id, n | `COUNTERS` (or seat `POISON`, `RAD`) | proliferate (701.34), the counter part of many |
| life | `GainLife`, `LoseLife` | seat, n, source | `LIFE`, `LIFE_TALLY` | pay life (119.4) |
| damage | `MarkDamage`, `ClearDamage`, `DamageDealt` | obj, n, source, batch | `DAMAGE`, `DEATHTOUCHED`, `PENDING` | fight (701.14) is two damage ops |
| mana | `AddMana`, `SpendMana`, `EmptyPool` | seat, mana word | `POOL` | add mana (106) |
| stack | `PushSpell`, `PushAbility`, `PopStack` | obj, routine | `STACK`, `ZONE` | cast (601), activate (602), copy (707.10) |
| stack | `CastCommitted`, `CastReversed` | obj | `CAST_TALLY` | 733.1 reversal |
| choice | `ChoiceMade` | frame, value | `CONTROL` | vote (701.38), choose |
| control | `FramePush`, `FramePop`, `FrameSet` | frame record or register | `CONTROL` | none |
| turn | `TurnBegin`, `StepBegin`, `StepEnd`, `PriorityTo` | seat, step | `TURN`, `CONTROL` | none |
| turn | `AddTurn`, `AddStep`, `SkipNext` | seat, step id | `TURN_PLAN` | 500.7 to 500.11 |
| effect | `CeAdd`, `CeEnd` | ce record | `CE` | none (continuous effects, 611) |
| effect | `DelayedAdd`, `DelayedEnd`, `TriggerPend`, `TriggerPut` | record | `PENDING`, `STACK` | none |
| random | `Chance` | bound u32, value u32, purpose | `RNG` | flip a coin (705), roll a die (706), random choice |
| game | `SeatLeaves`, `GameOver`, `Restart` | seat, reason | `SEATS`, `GAME` | concede (104.3a), restart (727) |
| history | `Tally` | counter id, seat, n | `TALLY` | "this turn" counts (spells cast, life gained) |

`fight`, `investigate`, `amass` and other composite actions are routines of
several events, never one kind. A composite has no write-set of its own.

### Algorithms

```text
fn emit<J: Journal, C: ChanceSource>(g: &mut Game<J, C>, ev: Event):
  let w = WRITES[ev.kind]                    // const table, one load
  g.journal.before(&ev, &g.store)            // Undo: copy prior bytes of w for ev's targets
  fold(&mut g.store, &ev)                     // match on kind; writes only facets in w
  for f in w.iter(): g.store.gen[f] += 1      // popcount(w) increments, usually 1 to 4
  if ev.has_obj(): g.store.dirty.mark(ev.a.slot, w)
  g.journal.record(&ev)                      // Full: append 16 bytes, fold into chain hash
  if g.prog.trig_index.interested(ev.kind):  // one bit test
      trigger::collect(g, &ev)                // pending triggers, CR 603.2
```

Cost: one table load, one fold, one to four generation bumps, one dirty write,
and one bit test for triggers. About 30 to 60 instructions before the fold.
Under `verify`, `emit` also snapshots every facet outside `w` and fails if the
fold touched one.

```mermaid
flowchart TB
  need[exec needs a random value<br/>bound n, purpose] --> src{ChanceSource}
  src -- Rng, live --> gen[xoshiro256** next, reduce to n<br/>without modulo bias]
  src -- Tape, replay or import --> tape[next recorded value<br/>check bound and purpose match]
  src -- Search, determinised --> pick[value chosen by gx-search]
  gen --> ev[emit Chance bound, value, purpose]
  tape --> ev
  pick --> ev
  ev --> use[exec uses value: shuffle step,<br/>coin result, die face]
```

A shuffle of k cards emits one `Shuffle` with the resulting order in the
payload area; its k-1 draws are `Chance` events that `Full` stores compactly as
one run. Replay with a `Tape` checks that the recorded order matches.

### Read-sets and write-sets

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| `emit` | none beyond the event's targets | `WRITES[kind]`, `gen`, `dirty` |
| `Undo::before` | the facets in `WRITES[kind]` of the event's targets | the undo buffer (outside the store) |
| `Undo::rollback` | the undo buffer | every facet recorded since the mark, `gen` bumped again |
| `Full::record` | the event | the log ring (outside the store) |
| `rng` live | `RNG` | `RNG` (through `Chance`) |
| `trigger::collect` | `trig_index`, `chars` of the subject, LKI | `PENDING` (through `TriggerPend`) |

### Incremental behaviour

```mermaid
stateDiagram-v2
  [*] --> Clean
  Clean --> Dirty: emit writes facet f of slot s<br/>gen[f]++, dirty[s] has f
  Dirty --> Dirty: more emits
  Dirty --> Refreshed: derive reads a view whose<br/>read-set meets dirty
  Refreshed --> Clean: derive clears the bits it consumed<br/>and stores gen[f] seen
  Dirty --> RolledBack: Undo rollback to a mark
  RolledBack --> Dirty: rollback re-marks every facet it restored<br/>(gen only increases)
```

Generations never go down, even on rollback: a view entry that cached
generation 41 must see 42 after a rollback, not 41 again. Each view entry keeps
the generations it was built from; a refresh compares them against `gen`.

### Cost and allocation

| Path | Work per event | Allocation |
|---|---|---|
| `NoJournal` | emit core only | none |
| `Undo` | plus 8 to 24 bytes copied to the undo buffer | none: buffer lent by caller; full buffer returns `UndoFull`, caller forks instead |
| `Full` | plus 16 bytes appended and a 64-bit hash step | `alloc_scope!(log.ring)` in `gx-log`, a pooled ring of 64 KB pages |
| rollback of a cast | the inverse records since the mark, typically 5 to 40 events | none |

### Invariants and verify

- Every fold writes only `WRITES[kind]` (verify: shadow compare of untouched facets).
- `INCARNATION` is in exactly one write-set besides `Draw`: `ZoneMove` (CR 400.7).
- Rollback to a mark gives a store byte-identical to the one at the mark, except `gen` and `dirty` (verify compares with a fork taken at the mark).
- Replaying a `Full` journal from its starting blob gives the same event rows and chain hash.
- No `HashMap`, no float, no wall clock, no address-dependent order anywhere in `gx-core` or `gx-view`; padding bytes of the store are zero, so two equal games have equal bytes.
- Iteration that can reach an event is in slot order, seat order from the active player (CR 101.4), or timestamp order.

### Failure modes

| Case | CR | Handling |
|---|---|---|
| Replacement turns one event into several | 614.1 | `replace` emits each; the journal sees them in order |
| An event targets a stale ObjRef | 400.7 | `emit` drops it, records nothing; the op reports "did nothing" for 609.3 |
| Undo buffer full in a long cast | 733.1 | `UndoFull` before the cast continues; Cast frame took a fork at its start as fallback |
| Tape runs out or bound differs on replay | none | replay stops with `Divergence{event index, expected, got}` |
| New kind inserted mid-enum | none | ordinal test fails the build |
| Mandatory loop | 104.4b, 732.4 | `control::game` compares journal marks at each `Priority` push; see [04](04-control-stack.md) |

## How the reference engines do it

```mermaid
xychart-beta
  title "Event kinds declared (gaussian: planned)"
  x-axis ["gaussian", "gorge Kind", "Forge GameEvent classes", "XMage EventType", "phase.rs GameEvent"]
  y-axis "kinds" 0 --> 220
  bar [56, 156, 59, 210, 145]
```

Counts are from the pinned sources: gorge's `Kind` constants, Forge's
`GameEvent*` classes in `forge/game/event`, XMage's `EventType` values and
phase.rs's `GameEvent` variants. Only gorge's and gaussian's are the mutation
itself; the other three describe mutations already made.

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|
| gorge | [`events.Apply`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/events/apply.go#L155), [`Engine.emit`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/emit.go#L44), [`Log`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/events/log.go#L16), [`replay.Replay`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/replay/replay.go#L62) | one fold function per kind; append-only `Kind`; SHA-256 chain over events; replay re-runs the intents from the logged seed and compares event by event | one door: correct; exact replay: correct but seed-bound; undo: partial | `Apply` is the only writer of `state.Game`, and `TestHeads` ([heads_test.go](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/heads_test.go#L44)) pins golden chain heads. Replay sets `cfg.Seed = l.Seed` and re-executes, so it depends on the generator and on every draw site staying put. CR 733.1 is a compensating `SpellCastReversed` event ([cast_reversal.go](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/events/cast_reversal.go)) that readers must skip, not a rollback; search clones the whole `state.Game` ([`CloneIntoDirty`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/game.go#L1239)). |
| Forge | [`GameSnapshot`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameSnapshot.java#L27), [`GameActionUtil.rollbackAbility`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameActionUtil.java#L949), [`PlanarDice`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/PlanarDice.java#L45) | objects mutate themselves; `GameEvent*` classes notify the UI and log; randomness comes from the process-wide `MyRandom` | one door: absent; exact replay: absent; undo: partial | A cancelled cast first tries `restoreGameState`, which only works with the off-by-default flag at [Game.java:104](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/Game.java#L104); otherwise it moves the card back by hand. Die rolls and ante picks call `MyRandom.getRandom()` directly ([Game.java:1121](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/Game.java#L1121)), so no per-game seed or record exists. |
| XMage | [`GameImpl.bookmarkState`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L978), [`restoreState`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L998), [`GameState.copy`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameState.java#L294), [`RandomUtil`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/util/RandomUtil.java#L14) | direct mutation; a `GameEvent` goes through `replaceEvent` before and `fireEvent` after ([3537](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L3537)); undo restores a deep copy of `GameState` | one door: absent; exact replay: wrong; undo: correct, costly | Every bookmark calls `saveState`, which deep-copies the whole `GameState`, and rollback swaps it back: correct for CR 733 at the price of a full copy per priority. `RandomUtil` holds one static `Random` for the process, so two games on one server share a stream and no game can replay its own draws. |
| phase.rs | [`GameRng`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/game_state.rs#L127), [`apply`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/engine.rs#L862), [`CastUndoForm`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/engine_casting.rs#L199), [`reconstruct_initial_state`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/replay.rs#L73) | `apply(&mut GameState, actor, action)` mutates directly and returns `GameEvent`s; a per-game ChaCha20 split into placement and outcome draws; cast undo serialises the state to JSON | one door: absent; exact replay: partial; undo: correct, costly | Replay rebuilds from a header seed and re-applies actions. The generator is skipped by serde and rehydrated from a saved word position, and the code's own note at [game_state.rs:16822](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/game_state.rs#L16822) records a bug where a decoded state replayed used entropy. Cast undo captures the whole state as a `serde_json::Value`, which is exact but allocates the game's full size per cast. |

```mermaid
flowchart LR
  subgraph ours[gaussian]
    a1[op] --> a2[emit] --> a3[(store)]
    a2 --> a4[journal]
  end
  subgraph theirs[Forge, XMage, phase.rs]
    b1[effect code] --> b3[(objects)]
    b1 --> b2[event or notification]
    b2 --> b4[triggers, UI]
  end
```

## What we take and what we avoid

- Take gorge's single fold door, append-only kinds and golden chain heads.
- Take phase.rs's split of random draws by purpose; record the outcome instead of the seed position.
- Take XMage's "replace before, fire after" placement of replacement and trigger matching around the mutation.
- Avoid whole-state copies for undo (XMage, phase.rs) and compensating events that every reader must know to skip (gorge).
- Avoid process-wide random streams (Forge, XMage).

## Scenarios

| Scenario | Proves |
|---|---|
| Destroy a creature: one `ZoneMove{cause Destroy}`, incarnation bumped, LKI written, "dies" trigger pending | 701.8, 400.7, 603.2 |
| "Put the top card into your hand" emits `ZoneMove`, not `Draw`; a "whenever you draw" trigger does not fire | 121.5 |
| Set life to 10 from 14: one `LoseLife 4`; a "whenever you lose life" trigger fires once | 119.5 |
| Cast, pay half the cost, find the target illegal: rollback to the Cast mark gives byte-equal store | 733.1 |
| Record a game with `Full`, change the generator, replay from the blob with the tape: same chain hash | determinism |
| Import a blob exported by another engine, apply its actions and chance values: same events | replication |
| `verify` build: a fold that writes a facet outside its write-set fails | write-set invariant |

## Epics and stories

| Item | Kind | Label | Done when |
|---|---|---|---|
| Events and journal | epic | area/core | all stories below closed |
| Event row, kinds, `WRITES` table, ordinal test | story | area/core | 56 kinds with write-sets; renumbering fails a test |
| `emit` with generations and dirty bits | story | area/core | verify passes on the damage and zone scenarios |
| `NoJournal`, `Undo` with marks and rollback | story | area/core | rollback scenario byte-equal; zero cost under `NoJournal` measured |
| `Full` journal and chain hash in `gx-log` | story | area/log | ring pooled under `log.ring`; hash stable across runs |
| `rng` and `ChanceSource` (`Rng`, `Tape`, `Search`) | story | area/core | shuffle, coin and die scenarios replay with a tape and no seed |
| Replay from blob plus actions plus chance tape | story | area/log | cross-engine import scenario passes |
| Keyword action to event mapping table published for 701 docs | story | area/docs | every 701 id names a kind or a routine |

## Open questions

1. Are `FramePush`, `FramePop` and `FrameSet` worth journaling in `Full`? They follow from actions, but leaving them out makes the export smaller and mid-cast blobs harder to check.
2. How big must the default undo buffer be? A cast with many replacement-modified costs could pass 16 KB; measure at G0.
3. Which 64-bit chain hash: a fixed-key SipHash, or a simple multiply-rotate? It must be identical in every exporter.

## Glossary additions

- **cause**: the byte on a `ZoneMove` that names the keyword action or rule that moved the object (destroy, sacrifice, discard, draw-free move and so on). Triggers match on it.
- **chance value**: a recorded random outcome (`Chance` event). A replay feeds chance values back instead of a seed.
- **ChanceSource**: the type parameter that supplies chance values: `Rng` live, `Tape` in replay, `Search` when determinising.
- **mark**: a position in the `Undo` journal that a rollback returns the store to.
- **payload area**: the store region that holds an event's variable-length data (a shuffle's order) for the current transition.

## Module map additions

None. `gx-core::event`, `journal` and `rng` and `gx-log::log`, `replay` cover this topic.
