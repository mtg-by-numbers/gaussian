# Continuous effects and layers (HLD to LLD)

`chars` is never rebuilt from nothing during play. `derive` runs the CR 613
layer walk only over a **re-derive set**: the objects whose layer inputs were
written, closed under the `ce` entries that reach them, and re-walked until the
set stops growing. A transition that writes no facet any `ce` entry or layer
reads costs one 64-bit AND. The dependency graph of CR 613.8 is built per
layer stage from a compile-time candidate test (write-set of one effect meets
read-set of another), confirmed by trial application, and re-checked after each
application only for candidate pairs. Terms: [glossary](../glossary.md).

## Rules designed here

| CR | Designed here | Rules doc |
|---|---|---|
| 604 (all) | static abilities as `ce` entries, CDAs, the zones a static functions in, no LKI for statics | [604-static-abilities](../rules/604-static-abilities.md) |
| 611 (all) | effects from resolution (store `CeRecord`) and from statics (`ce` view), durations, locked affected sets | [611-612-continuous-and-text](../rules/611-612-continuous-and-text.md) |
| 612 (all) | text maps in layer 3, text slots in routines and filters | [611-612-continuous-and-text](../rules/611-612-continuous-and-text.md) |
| 613 (all) | the layer walk, sublayers, timestamps, dependencies, player and rules effects | [613-layers](../rules/613-layers.md) |
| 707 to 731 (layer 1 inputs) | face state and copy effects feed stage 1a and 1b | [11-copy-faces](11-copy-faces.md) |

## HLD

### Context

```mermaid
flowchart LR
  subgraph prog[program]
    CD[card definitions:<br/>faces, statics, CDAs]
    FI[filters:<br/>mask + residual + read-sets]
    RT[routines:<br/>effect parts per layer stage]
  end
  subgraph store[store]
    OB[objects: face, zone,<br/>base controller, counters,<br/>timestamp, attachments]
    CR[(CeRecord:<br/>effects from resolution)]
    GN[generations + dirty bits]
  end
  subgraph view["derived buffer (gx-view)"]
    CE[ce: effect entries,<br/>stage order, dependency edges]
    CH[chars: ChEntry per<br/>non-trivial object + signature]
    DS[derive: re-derive set,<br/>layer walk]
  end
  EV[gx-core::event emit] -->|write-set| OB & CR & GN
  CD --> CE
  CR --> CE
  OB --> DS
  GN --> DS
  CE --> DS --> CH
  CH -->|CHARS_* generations| TI[trig_index, repl_index,<br/>sba_cand, mana_potential,<br/>cast_cand, seat_view]
  CH --> CE
```

`ce`, `chars` and the walk scratch live in **derived**, the second fixed,
pointer-free `Copy` buffer that `gx-view` owns; the store holds only canonical
rules state (`CeRecord`, face state, timestamps, LKI). A game is {program,
store, derived}: fork copies both buffers, undo restores the store and dirties
the facets of the undone events, and `verify` rebuilds derived from the store.

The arrow from `chars` back to `ce` is the hard part: a static exists only if
its ability survives layer 6, and an effect's affected set reads
characteristics that earlier layers produced. Both are resolved inside one walk,
not by a refresh order between two views.

### Flow

```mermaid
sequenceDiagram
  autonumber
  participant Ex as gx-core exec
  participant Ev as gx-core::event
  participant Ce as gx-view::ce
  participant Dv as gx-view::derive
  participant Ch as gx-view::chars
  Ex->>Ev: emit(ZoneMove creature to battlefield)
  Ev->>Ev: write ZONE, TIMESTAMP; dirty bit on slot; bump generations
  Ev->>Ev: duration watch: CeRecords whose condition reads ZONE
  Ex->>Ch: read chars of any object (filter, legality)
  Ch->>Dv: generation behind? refresh
  Dv->>Ce: new statics of the entered object become entries; affected sets for them
  Dv->>Dv: seed re-derive set R: entered object + members of new entries
  loop until R stops growing
    Dv->>Dv: walk stages 1a..7d over R (order per stage, deps)
    Dv->>Dv: diff work vs cached chars; facets changed per object
    Dv->>Ce: entries whose read-sets meet the diff: new members join R
  end
  Dv->>Ch: commit R; rebuild signatures; bump CHARS_* generations
  Ch-->>Ex: characteristics
```

`derive` is pull-based: a read of `chars` whose view generation lags the store
refreshes first. Several events in one frame step therefore share one walk.

### Decisions

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Unit of recomputation | re-derive set R, closed under `ce` reach, walked layer by layer | full rebuild on every check (Forge, XMage); per-object on-demand walk with epoch caches (gorge) | CR 613.1 is a function of the whole board, but most transitions touch one or two objects; a set walk keeps the board-level order (613.8) and touches only R |
| Where effects live | resolution effects as `CeRecord` in the store; static effects only in the `ce` view | both in the store | 611.3a: a static's effect is a function of the board, so storing it would duplicate state and invite drift; 611.2c makes resolution effects state |
| Walk direction | stage-major (all of R at stage 1a, then 1b, ...) | object-major (each object through all layers) | 613.8 dependency and 613.6 "started" are properties of an effect across all objects at one stage; object-major walks (gorge) can order one effect pair differently per object |
| Dependency detection | compile-time candidate mask, confirmed by trial application on the stage's input values | declared dependency tags per effect class (XMage); trial application of every pair (Forge); static kind-vs-filter predicate only (phase.rs) | 613.8a needs an actual change, which only a trial shows; the mask keeps the trial off the common path where no pair can interact |
| 613.8c re-evaluation | after each application, re-test only candidate pairs among the remaining effects | rebuild the graph after each pick (Forge); fix the graph once (phase.rs, most buckets) | exact, and candidate pairs are rare |
| Dependency loops | strongly connected components; edges inside a component are dropped, its members keep timestamp order and still wait on outside providers | remove every simple cycle's edges (Forge) | 613.8b; Tarjan is linear in edges and needs no allocation with fixed arrays |
| Layer 1 inputs | face state in the store (face index, face-down profile, merge pile) plus copy effects; see [11-copy-faces](11-copy-faces.md) | card-state objects swapped in place (Forge, gorge) | one walk owns every characteristic, so copy and face changes are ordinary inputs with timestamps |
| Text changes | compile marks every replaceable word in routines and filters as a **text slot**; layer 3 yields a small text map per object | rewrite the text and recompile | 612.2 changes words used in a rules role; a text slot is exactly such a word, and swapping operands needs no compiler at run time |
| Durations | `CeRecord.duration` kinds; turn and step frames emit `CeEnd`; a duration watch in `emit` ends "for as long as" effects | prune inside the layer pass (phase.rs) | the view stays a pure function of the store; ending an effect is a mutation and goes through `emit` (611.2b) |

## LLD

### Data

```mermaid
classDiagram
  class CeRecord {
    <<store, 36 B>>
    src: ObjRef 4
    def: routine u16 + part u8
    controller: u8
    ts: u32
    duration: kind u8 + operand u32
    flags: u8 locked, rules-only, player-only
    locked: ObjRef x3 or mask id
    regs: i16 x2 (X, chosen values, 611.2d)
  }
  class CeEntry {
    <<derived: ce, 48 B>>
    src: ObjRef 4
    record: u8 (CeRecord index or none)
    def: u16 + part u8
    stage: u8 (1a..7d, player, rules)
    ts: u32 + order u16
    filter: u16
    flags: u8 cda, locked, granted, started, full_walk
    text_map: u8
    value: i16
    affected: 192-bit mask over ChEntry 24
  }
  class ChEntry {
    <<derived: chars, 112 B>>
    obj: ObjRef 4
    copy: card u16, face u8, exc u8
    control: u8
    text_map: u8
    name: u16
    types: card u16, super u8, sub u16 x6, sub_flags u8
    colours: u8
    keywords: u64 x2
    printed_off: u16
    granted: u16 x6
    cant_have: u64
    pt: p, t, base p, base t i16 x4
    mv: u8
    signature: u64 x2
    gen: u32
  }
  class StageOrder {
    <<derived: ce>>
    start: u16 x12
    order: u8 x256
    edges: (from u8, to u8, stage u8) x64
    candidates: u8 x32 pairs
  }
  class ReadIndex {
    <<derived: ce, 2 KB>>
    by_facet: 64 x 256-bit
  }
  CeRecord "0..64" --> CeEntry : one entry per layer part
  CeEntry "0..256" --> ChEntry : affected
  StageOrder --> CeEntry
  ReadIndex --> CeEntry
```

An object is **trivial** when it has its printed face up, no counters that
change characteristics and no `ce` entry reaching it. A trivial object has no
`ChEntry`: its characteristics and signature are the program's per-face table.
Only non-trivial objects take one of the 192 `ChEntry` slots at four seats.

| Part | Where | 4 seats | 8 seats |
|---|---|---|---|
| `CeRecord` x64 (x96 at 8) | store | 2.3 KB | 3.5 KB |
| object timestamp u32, keyword-counter stamps (kind u8, ts u32) x4 | store, per object | 12 KB in the object table (counted in 01) | same |
| `CeEntry` x256 (x384) | derived (`ce`) | 12 KB | 18 KB |
| `StageOrder`, `ReadIndex` | derived (`ce`) | 2.5 KB | 3.5 KB |
| text maps x32, 4 pairs of (kind u8, from u16, to u16) | derived (`ce`) | 0.6 KB | 0.6 KB |
| `ChEntry` x192 (x320) | derived (`chars`) | 21 KB | 35 KB |
| walk scratch: work copy of R, per-stage started bits | derived (`derive`) | 21 KB | 35 KB |

Running out of `ChEntry` or `CeEntry` slots is a declared capacity stall: the
game stops with a named error and the bench counts it.

### Algorithms

**Layer stages.** Each effect part names one stage: `1a` copy, `1b` face-down,
`2` control, `3` text, `4` type, `5` colour, `6` ability, `7a` CDA P/T, `7b`
set P/T, `7c` modify P/T and counters, `7d` switch, then `player` (613.10)
and `rules` (613.11). Stages 2 to 6 apply CDA entries first (613.3).

```mermaid
flowchart TB
  S1a[1a copy: copy effects,<br/>copy exceptions 707.9] --> S1b[1b face-down profile 708.2]
  S1b --> CV([copiable values 613.2c])
  CV --> S2[2 control] --> S3[3 text map] --> S4[4 types] --> S5[5 colours]
  S5 --> S6[6 abilities: grants, removals,<br/>keyword counters by stamp]
  S6 --> S7a[7a CDA P/T] --> S7b[7b set P/T] --> S7c[7c modify P/T, counters] --> S7d[7d switch]
  S7d --> SG[signature rebuild]
  S6 -.->|statics that now exist<br/>become live at later stages| LV{{live set}}
  LV -.-> S7a
```

**The walk over R.** At most 25 lines; `work` is the scratch copy.

```text
derive_chars(dirty):
  R  = objects whose dirty facets meet CHAR_INPUTS (ZONE FACE CHARS_BASE COUNTERS TIMESTAMP ATTACH CONTROLLER DESIGNATION)
  R |= members (old and new) of ce entries added, removed, or whose source's facets meet ctx reads
  R |= dependency clusters that R meets                       # see below
  loop:
    work[o] = layer-0 values of o (face table, or copy source)  for o in R
    for stage in 1a..7d, player, rules:
      live = entries at stage whose ability exists in work[src] (or src not in R), or started (613.6)
      order = stage_order(stage, live)                          # 613.3, 613.7, 613.8
      while order not empty:
        e = pick(order)                                         # earliest ready; re-test candidate pairs (613.8c)
        if not e.started: e.affected[R] = filter(e, work) unless e.locked   # 611.3a, 611.2c
        e.started = true
        for o in e.affected & R: apply(e, work[o])
    diff[o] = CHARS_* facets where work[o] != chars[o]
    grow = members gained or lost by entries whose read-sets meet diff
         | members of entries whose source is in diff and ctx reads meet it
         | all members of entries whose board reads meet any diff
    if grow subset of R: break
    R |= grow
  commit work[R]; rebuild signatures; bump CHARS_* generations for diff
```

Cost: one pass is `sum over stages of (live entries + |R| x entries reaching R)`.
`R` grows monotonically and is bounded by the non-trivial objects, so the loop
runs at most once per growth; typical transitions converge in one pass.

**Dependency candidates and the order of one stage.**

```mermaid
flowchart TB
  P[pair A, B at the same stage] --> C1{both CDA or<br/>neither? 613.8a c}
  C1 -- no --> I[independent]
  C1 -- yes --> C2{B's write facets meet A's<br/>self, ctx or board reads,<br/>or B removes or rewrites<br/>A's ability 613.8a b?}
  C2 -- no --> I
  C2 -- yes --> T[candidate: trial-apply B<br/>to stage input of A's scope]
  T --> C3{A's members, text, existence<br/>or output changed?}
  C3 -- no --> I
  C3 -- yes --> E[edge B to A: A waits]
  E --> G[stage graph] --> SCC[Tarjan SCC:<br/>drop edges inside a loop 613.8b]
  SCC --> K[pick earliest-timestamp entry<br/>with no unapplied provider]
  K --> R2[after each apply: re-trial<br/>candidate pairs among remaining 613.8c]
  R2 --> K
```

The candidate test reads only the program (write-set of B's routine part, the
read-sets of A's filter and value, A's ability id) plus the stage. `ce` keeps
the list of candidate pairs per stage, rebuilt when a stage's live entries
change. A **dependency cluster** is the union of the potential scopes of a
stage's candidate entries; when R meets a cluster, the whole cluster joins R,
so trial application always sees true stage-input values. Clusters are empty
on most boards.

**Timestamps (613.7).** The store header holds a u32 stamp counter. `emit`
assigns stamps for zone entry, attachment, turning face up or down,
transforming or converting, and counters of a keyword kind (613.7c); the
object's statics take the later of its stamp and the granting effect's
(613.7a). Simultaneous stamps (613.7m) are assigned in APNAP order, and within
one player in the order that player chooses (a `Choose` frame); 613.7n puts an
object's own statics before the resolving effect that set it.

```mermaid
stateDiagram-v2
  [*] --> Pending: CeRecord written (611.2) or static found live (611.3)
  Pending --> Active: first stage of the walk reaches it (affected set fixed if locked)
  Active --> Active: walk re-runs; static members re-evaluated (611.3a)
  Active --> Ended: CeEnd emitted (duration, source left, 611.2b, 611.3b)
  Active --> Dormant: static's ability absent before its first stage
  Dormant --> Active: ability returns
  Ended --> [*]
```

### Read-sets and write-sets

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| `ZoneMove` event | none | `ZONE`, `TIMESTAMP`, `CE` (locked members of the moved object cleared) |
| `Attach` event | none | `ATTACH`, `TIMESTAMP` of the attached Aura or Equipment |
| `TurnFaceUp`, `TurnFaceDown`, `Transform`, `Convert` | none | `FACE`, `TIMESTAMP` |
| `AddCounters`, `RemoveCounters` | none | `COUNTERS`, keyword-counter stamps |
| `CeAdd` (resolution of a continuous effect) | `chars` of the targets (to lock the set) | `CE` |
| `CeEnd` | none | `CE` |
| `ce` refresh | `ZONE`, `CE`, `CHARS_ABILITIES` of sources, `CHARS_TEXT` of sources | `ce` entries, stage orders |
| `derive` walk | `CHAR_INPUTS` of R, `ce` | `CHARS_COPY`, `CHARS_NAME`, `CHARS_TEXT`, `CHARS_TYPES`, `CHARS_SUBTYPES`, `CHARS_COLORS`, `CHARS_ABILITIES`, `CHARS_PT`, the layer-2 controller (a new `CONTROLLER` generation when it differs from the store's), signatures |
| an effect part | its filter's `self_reads`, `ctx_reads`, `board_reads`; its value's reads | its stage's chars facet only |
| duration watch | each "for as long as" condition's reads | emits `CeEnd` |

### Incremental behaviour

```mermaid
flowchart LR
  E[event write-set] --> X{meets ReadIndex<br/>or CHAR_INPUTS?}
  X -- no --> K[chars untouched:<br/>one AND]
  X -- yes --> S[seed R]
  S --> W[walk R]
  W --> D[diff CHARS_* per object]
  D --> Y{entries reached<br/>by the diff add members?}
  Y -- yes --> S
  Y -- no --> C[commit; generations bump;<br/>signature-reading views refresh]
```

Status bits in the signature (tapped, attacking, token, phased out) are copied
from store facets by the event that writes them and never start a walk unless a
`ce` filter reads them (the `ReadIndex` says so).

An effect whose filter or value reads a facet that its own stage or a later
stage writes, outside a candidate pair, carries `full_walk`: when it is live,
R is every non-trivial object in its scope. Compile reports each such effect;
the expected count in real decks is small and is measured.

### Cost and allocation

| Transition shape | Work |
|---|---|
| no write meets `ReadIndex` or `CHAR_INPUTS` (priority pass, mana tap with no tapped-filter effect) | one 64-bit AND |
| a vanilla creature enters, no effects reach it | R = 1; one walk of 11 stages with no live entries; one signature build |
| a lord enters | R = 1 + members of its entries; one signature test per object in scope to find members |
| an ability-removing effect starts on a board with lords | R grows through `CHARS_ABILITIES`; at most two passes |
| two type-changing effects in one stage that interact | cluster joins R; one trial per candidate pair per pick |

No allocation: every array above is fixed-size inside `gx-view`. Instruction
counts per transition are measured from day one by `gx-bench` against these
shapes.

### Invariants and verify

Under `verify`, after every transition: rebuild `ce` from a scan of the store
(records, every object's statics in its zone), set R to every object, compute
every stage's dependency graph by trial application of **every** pair (not only
candidates), walk, and compare with the incremental `chars` and `ce` entry by
entry (members, order, values). A missed edge is reported as an unsound
candidate mask for the named pair of routine parts.

Undo restores the store only; it marks the facets of every undone event dirty,
so the next read re-derives R exactly as after a forward event. Asserts: every `ChEntry` belongs to a live ObjRef; a locked entry's members are
a subset of its record's locked set; stage orders are a permutation of the live
entries; stamps are unique within one store.

### Failure modes

| Case | CR | Handling |
|---|---|---|
| Ability removed in layer 6 after its effect applied in layer 4 | 613.6 | `started` bit keeps the entry live in later stages for the same members |
| Ability removed before its first stage | 613.6, 611.3a | entry stays dormant this walk |
| Dependency loop | 613.8b | SCC; timestamp order inside, outside providers still respected |
| Text change rewrites the word that defines another effect's scope | 612.2, 613.8a | stage-3 candidate pair (text write meets filter text slot) |
| Static on an object in hand or on the stack | 604.5, 604.6 | `ce` refresh includes statics whose zone mask names that zone |
| Static's source left the zone | 604.7, 611.3b | no LKI: entry disappears with the source |
| Resolution effect's target leaves and a new object takes the slot | 611.2c, 400.7 | `ZoneMove` clears the bit; ObjRef incarnation fails |
| X in a resolution effect | 611.2d | value stored in `CeRecord.regs` at resolution |
| Pool exhausted | none | capacity stall, named and counted |

## How the reference engines do it

```mermaid
xychart-beta
  title "Layer stages ordered by dependency (of 10 that can hold two effects)"
  x-axis ["gaussian", "phase.rs", "Forge", "XMage", "gorge"]
  y-axis "stages" 0 --> 10
  bar [10, 8, 7, 4, 2]
```

Stages counted: 1a, 2, 3, 4, 5, 6, 7a, 7b, 7c, 7d. phase.rs omits colour and
switch ([`has_dependency_ordering`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/phase-ast/src/types/layers.rs#L64));
Forge omits colour, modify and switch ([`CONTINUOUS_LAYERS_WITH_DEPENDENCY`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/staticability/StaticAbilityLayer.java#L47));
XMage orders layers 3 to 6; gorge orders layers 4 and 6.

```mermaid
xychart-beta
  title "gorge coverage rows: follows of all rows"
  x-axis ["604", "611", "612", "613"]
  y-axis "rows" 0 --> 42
  bar [8, 13, 11, 41]
  bar [6, 9, 5, 22]
```

Taller bar: rows; shorter: follows. Of 613's 41 rows, 13 are partial
(`refs.py --stats 6`), including 613.8 to 613.8c.

| Criterion | gorge | Forge | XMage | phase.rs | gaussian |
|---|---|---|---|---|---|
| Recompute scope | one object at a time, on demand; active list cached by event epoch | everything, every check | every permanent reset, every action | everything, with an entered-objects fast path | re-derive set R |
| How a dependency is found | trial match per object (layers 4, 6) | trial application of each pair | declared tags per effect class | effect-kind vs filter-reads predicate | candidate mask, then trial |
| 613.8c re-evaluation | no (coverage note) | yes: graph rebuilt before each pick | no | only for referenced-grant buckets | yes, candidate pairs only |
| Loops | timestamp when no progress | remove simple-cycle edges | partial, in layer 6 | SCC, timestamp inside | SCC, timestamp inside |

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|
| gorge | [`abilityDependencyOrder`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/chars/derive.go#L899), [layer-4 order](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/chars/types.go#L231), [`Engine.active`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/layers.go#L873) | Derives one object through all layers when asked; the sorted active list is reused while the event log and the continuous version stand still; walk-scoped memos cut repeats | partial | Dependency is simulated against the derived object's own match only, so one effect pair can order differently for different objects; layers 1, 2, 3, 5 and 7 use timestamp only; coverage marks 613.8 to 613.8c, 613.7a and 613.7c partial. |
| Forge | [`checkStaticAbilities`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameAction.java#L1076), [`findStaticAbilityToApply`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameAction.java#L1273), [cycle removal](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameAction.java#L1363) | Clears every static effect, then per layer repeatedly picks the next static by building a graph: for each pair it applies the other, checks whether the first's existence, affected cards or (control layer only) results changed, then undoes | partial | Dependency by trial is the most faithful test of the four, and the graph is rebuilt before every pick (613.8c). But effects from resolved abilities skip the graph; "what it does" is compared only in the control layer; colour and P/T modify stages have no dependency; every pick costs a trial per pair, and every check redoes all layers. |
| XMage | [`ContinuousEffects.apply`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/effects/ContinuousEffects.java#L973), [`applyLayer`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/effects/ContinuousEffects.java#L1167), [`isDependentTo`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/effects/ContinuousEffectImpl.java#L404), [`GameState.applyEffects`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameState.java#L674) | Resets every permanent and reapplies all effects after each action; dependency is a match between tags an effect class declares it has and tags it declares it waits for | partial | Tags are written per card class, so an undeclared interaction is silently timestamp-ordered; layer 2 is reapplied until control stops changing rather than ordered; no dependency in layers 1, 2 or 7; 613.8c not re-evaluated in layers 3 to 5. |
| phase.rs | [`evaluate_all_layers`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/layers.rs#L3685), [`flush_layers`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/layers.rs#L5641), [`order_with_dependencies`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/layers.rs#L10058), [`depends_on`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/layers.rs#L10695) | Resets every battlefield object to base and reapplies all layers, looping while durations lapse; a dirty lattice (clean, entered objects, full) allows an incremental pass only for entering objects after an escalation scan; dependency is a fixed graph from a kind-vs-filter predicate, ordered by Tarjan SCC | partial | The predicate marks a dependency whenever a type or ability writer meets a filter that mentions types or abilities, without checking that the application changes anything, so it can order independent effects out of timestamp order; colour and switch stages are timestamp-only. Its SCC handling of loops (members wait for outside providers) is what we take. |

## What we take and what we avoid

Take: Forge's trial application as the definition of "depends on", with its
graph rebuilt after each pick; phase.rs's SCC loop rule and its dirty lattice
idea, generalised from entered objects to any re-derive set; XMage's
mark-then-settle shape for durations. Avoid: full rebuilds per check (Forge,
XMage, phase.rs full path), declared dependency tags (XMage), state-blind
predicates without a trial (phase.rs), and per-object dependency order
(gorge).

## Scenarios

| Scenario | Proves |
|---|---|
| Two type-changing effects, the later one turning lands into creatures and the earlier one affecting creatures: later applies first | 613.8a, 613.8b |
| Three effects in a dependency loop in layer 4 apply in timestamp order; a fourth depending on one of them waits | 613.8b |
| Ability-removing effect with an earlier timestamp than a lord granting P/T: lord still applies (layer 7 after layer 6 started) and the reverse case | 613.6, 613.1f, 613.1g |
| Giant Growth-style pump on a creature, then a second creature enters: only the first is pumped | 611.2c |
| Lord affects a creature that enters after it | 611.3a, 611.3c |
| Counters of a keyword kind added before and after an ability-removing effect | 613.7c, 613.1f |
| Aura moved to a new creature gets a new stamp and now applies after a newer effect | 613.7e |
| Text change of a colour word in a protection filter on a permanent | 612.2, 613.1c |
| Two creatures enter together under two players: APNAP stamps, active player's chosen order | 613.7m |
| A CDA defining P/T in hand, graveyard and battlefield | 604.3, 613.4a |
| `verify` on 10,000 random four-seat transitions: no difference | 613.5 |

## Epics and stories

| Item | Kind | Label | Done when |
|---|---|---|---|
| Layers and continuous effects | epic | area/layers | all scenarios above pass under `verify` and the ledger shows 604, 611, 612, 613 |
| `CeRecord`, `CeAdd`, `CeEnd`, durations and the duration watch | story | area/layers | 611.2a to 611.2f scenarios pass |
| `ce` view: entries, read index, static zone masks | story | area/layers | 604 and 611.3 scenarios pass |
| Stage walk over R with the full-R fallback | story | area/layers | walk equals full recompute on the corpus of scenarios |
| Dependency candidates, trial, SCC, 613.8c re-test | story | area/layers | 613.8 scenarios pass; `verify` brute-force graph matches |
| Timestamps and APNAP stamp choice | story | area/layers | 613.7 scenarios pass |
| Text slots in compile and text maps in layer 3 | story | area/compile | 612 scenarios pass |
| Bench shapes for layer cost | story | area/speed | instruction counts per shape recorded per commit |

## Open questions

1. Derived size: `ce`, `chars` and the walk scratch are about 57 KB at four
   seats and 92 KB at eight, all copied by every fork beside the store. Should
   the walk scratch (21 KB) move out of derived into a per-thread buffer, since
   it is dead between refreshes? Saves a third of the fork copy; to be measured.
2. 613.8b reading: does a loop member still wait for a provider outside the
   loop? We follow phase.rs (it waits). Forge's edge removal can let it apply
   first. Needs a scenario that separates the two and a ruling.
3. 613.7m asks each player to order their own simultaneous stamps. Offering the
   choice only when the order can matter (a candidate pair or a layer-6
   counter interaction) keeps decisions rare, but the reference engines never
   ask; cross-engine replays need a canonical default.

## Glossary additions

- **re-derive set** (R): the objects `derive` walks through the layers in one refresh.
- **stage**: one layer or sublayer of CR 613 (`1a` to `7d`, `player`, `rules`); an effect part names exactly one.
- **CeRecord**: a store record of a continuous effect created by a resolving spell or ability (611.2).
- **CeEntry**: one `ce` view entry: one part of one continuous effect at one stage.
- **trivial object**: an object whose characteristics are its program face table; it has no `ChEntry`.
- **text slot**: a word in a routine or filter that a text-changing effect may replace.
- **text map**: the per-object list of text-slot replacements after layer 3.
- **dependency candidate**: a pair of entries whose program read-sets and write-sets allow a dependency; confirmed by trial.
- **dependency cluster**: the objects a stage's candidate pairs could reach; they are walked together.
- **`board_reads`**: facets a filter or value reads on objects other than the tested one and the source (counts, "for each").
- Facets: `CHARS_COPY`, `CHARS_TEXT`, `CHARS_COLORS`, `CHARS_ABILITIES`, `CHARS_PT` (chars outputs, beside `CHARS_NAME`, `CHARS_SUBTYPES`, `CHARS_BASE` from [02](02-ir-program-filters.md) and [03](03-events-journal.md)); `TIMESTAMP`, `CE` (store inputs, beside `FACE`, `ATTACH`, `DESIGNATION`, `CONTROLLER` from 03). The store's `CONTROLLER` holds the controller events set; filters read the layer-2 result, which derive publishes under the same facet.

## Module map additions

None. The duration watch is part of `gx-core::event`; the walk, dependency
order and text maps are `gx-view::derive`, `gx-view::ce` and `gx-view::chars`.
