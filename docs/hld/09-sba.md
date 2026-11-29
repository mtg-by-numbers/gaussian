# State-based and turn-based actions (HLD to LLD)

State-based actions are never a scan. `sba_cand` keeps, for each CR 704.5 and
704.6 family, the set of slots or seats whose last refresh met that family's
condition; a slot is re-tested only when its dirty facets meet the family's
read-set. When a player would get priority, the `Sba` frame reads one 32-bit
summary word: zero means no action, which is the common case and costs one
compare. Otherwise it gathers every action from one state, makes the choices
the rules ask for (the legend rule, a battle's protector), applies everything
as one batch, and loops until a pass performs nothing (CR 704.3). Turn-based
actions (CR 703) are ops of the step frames, run once as a step begins or ends.

## Rules designed here

- CR 703 (turn-based actions) and CR 704 (state-based actions) in full.
- Rule docs that point here: [703 to 704](../rules/703-704-turn-and-state-based-actions.md),
  [120](../rules/120-damage.md) (120.5, 120.6), [603](../rules/603-triggered-abilities.md)
  (603.8 state triggers run when the `Sba` frame is idle).

## HLD

### Context

```mermaid
flowchart LR
  subgraph core[gx-core]
    PR[control::priority] -->|"a player would get priority (117.5)"| SB[Sba frame<br/>control::sba]
    SB -->|choices| CH[control::choose]
    SB -->|"one batch of events"| EM[event::emit]
    EM --> RP[replace: regeneration,<br/>can't lose, finality]
    SB -->|idle| CT[control::trigger]
    ST[control::step] -->|"turn-based action ops (703)"| EM
  end
  subgraph view[gx-view]
    SC[(sba_cand<br/>families x slot sets<br/>+ summary word)]
    CHS[(chars)]
  end
  EM -->|dirty facets| SC
  CHS --> SC
  SC --> SB
```

### Flow

```mermaid
sequenceDiagram
  autonumber
  participant Pr as Priority
  participant Sb as Sba frame
  participant Sc as sba_cand
  participant Ch as control::choose
  participant Em as emit
  participant Ct as control::trigger
  Pr->>Sb: push Sba
  loop until a pass performs nothing (704.3)
    Sb->>Sc: summary word
    alt zero
      Sb->>Ct: idle: state triggers, then pending triggers
      Ct-->>Sb: triggers put on the stack? then loop again (117.5)
    else families set
      Sb->>Sc: read each set family's candidates (one state)
      Sb->>Sb: build the action list for every family
      opt legend rule, protector, sectors
        Sb->>Ch: decisions in APNAP order
        Ch-->>Sb: choices
      end
      Sb->>Em: emit the batch (batch id): moves, losses, counters
      Em->>Sc: dirty facets refresh only touched slots
    end
  end
  Sb-->>Pr: pop; the seat gets priority
```

Every family reads the same state before any of its actions is applied, which
is CR 704.3's simultaneity. The batch shares one batch id, so look-back
triggers see every departure together (CR 704.8, 603.10a), and replacements
apply per event inside the batch (regeneration for 704.5g, never for 704.5f).

### Decisions

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Finding candidates | `sba_cand` view: per family slot set, refreshed from dirty facets | rescan every permanent per pass (Forge, XMage, phase.rs) | most checks find nothing; a summary word makes the empty check one compare |
| Pass limit | none: loop until a pass performs nothing; a `verify`-mode guard reports a state that repeats | a fixed cap of 9 (Forge, phase.rs) or 32 (gorge) | CR 704.3 has no cap; a repeat is a loop to report (CR 104.4b), not a silent stop |
| Simultaneity | gather all families from one state, then one batch | apply each action as found (XMage) | CR 704.3 |
| Choices inside SBAs | `Choose` sub-decisions before the batch is emitted, APNAP | auto-pick | CR 704.5j, 704.5y, 704.5u |
| Turn-based actions | ops in the step frame's entry and exit routines | stack objects | CR 703.1, 703.2 |
| State triggers | evaluated when the `Sba` frame is idle | inside the SBA pass | CR 704.1a, 603.8 |
| Lethal damage destruction | a `Destroy` event through `repl_index` | a direct move | CR 704.5g (regeneration), unlike 704.5f |

## LLD

### Data

```mermaid
classDiagram
  class SbaCand {
    summary u32 (bit per non-empty family)
    obj_fam u512[23] (64 B each)
    seat_fam u8[6] (bit per seat)
    legend LegendGroup[32]
  }
  class LegendGroup {
    controller u8
    name u16 (program name id)
    count u8
  }
  class SbaFrame {
    stage u8: gather, choose, emit
    batch u16
    actions SbaAction[64]
    n u8
  }
  class SbaAction {
    family u8
    target ObjRef or seat
    arg u16 (counter count, keep choice)
  }
  SbaCand *-- LegendGroup
  SbaFrame *-- SbaAction
```

Budget at four seats: object families 23 x 64 B = 1,472 B, legend groups
128 B, seat families 6 B, summary 4 B: 1.6 KB. The frame is 64 x 8 B plus
4 B: 516 B. Eight seats change only the seat bits (u8 still fits).

Families: object families 704.5d (token off battlefield), 704.5e (copy off its
zone), 704.5f, 704.5g, 704.5h, 704.5i, 704.5j (via legend groups), 704.5k,
704.5m, 704.5n, 704.5p, 704.5q, 704.5r, 704.5s, 704.5t, 704.5u, 704.5v, 704.5w,
704.5x, 704.5y, 704.5z, 704.6d (commander in graveyard or exile), 704.6e and
704.6f (scheme and phenomenon). Seat families 704.5a, 704.5b, 704.5c, 704.6a,
704.6b, 704.6c.

### Algorithms

**Refresh** (in `derive`, per dirty slot or seat):

```text
for fam in families whose read_set meets dirty(slot):
  if fam.pred(slot): obj_fam[fam] |= bit(slot)    # e.g. 704.5g: creature, toughness > 0,
  else:              obj_fam[fam] &= ~bit(slot)   #   damage >= toughness
  summary bit fam = obj_fam[fam] != 0
legend: on CHARS_SUPERTYPES, CHARS_NAME, CONTROLLER, ZONE change of a slot,
  move its count between groups; summary bit set when any group count >= 2
```

**Pass** (`Sba` frame, cost O(candidates)):

```mermaid
flowchart TB
  A{summary == 0?} -- yes --> I[idle: control::trigger]
  A -- no --> B[for each set family:<br/>actions from its candidate bits]
  B --> C[seat losses 704.5a to 704.5c and 704.6c<br/>collected together: one loss event set]
  C --> D{choices needed?<br/>704.5j, 704.5u, 704.5y}
  D -- yes --> E[Choose: each controller in APNAP order]
  D -- no --> F
  E --> F[emit batch: moves, destroys, counter removals,<br/>unattaches, losses]
  F --> G[derive refreshes touched slots]
  G --> A
```

**Repeat guard** (`verify` and the scenario runner only): hash the store after
each pass of one `Sba` frame; a repeated hash fails with the pass list. A real
game never needs it: a pass that performs an action changes the store.

**Turn-based actions** (CR 703.4): `control::step` runs, on entry: phasing,
day/night, untap (untap step); draw (draw step); lore counters and Attraction
roll (precombat main); attack-target choice in some multiplayer games,
declare attackers, declare blockers, damage assignment and dealing (combat
steps, through `control::combat`); discard to hand size, then damage removal
and "until end of turn" effects ending (cleanup). On exit of every step and
phase: mana pools empty (703.4q). Then pending triggers and priority (703.3).

### Read-sets and write-sets

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| 704.5a, 704.5c, 704.6c refresh | `LIFE`, `SEAT_COUNTERS`, `CMDR_DAMAGE` | `SBA_CAND` |
| 704.5b | `DRAW_EMPTY` seat flag | `SBA_CAND` |
| 704.5f, 704.5g, 704.5h refresh | `CHARS_PT`, `CHARS_TYPES`, `DAMAGE`, `DEATHTOUCHED` | `SBA_CAND` |
| 704.5i, 704.5q, 704.5r, 704.5s, 704.5v, 704.5w | `COUNTERS`, `CHARS_TYPES`, `CHARS_ABILITIES` | `SBA_CAND` |
| 704.5j, 704.5k | `CHARS_SUPERTYPES`, `CHARS_NAME`, `CONTROLLER`, `ZONE`, `TIMESTAMP` | `SBA_CAND` |
| 704.5m, 704.5n, 704.5p, 704.5z | `ATTACH`, `CHARS_TYPES`, `CHARS_ABILITIES` (protection, enchant) | `SBA_CAND` |
| 704.5d, 704.5e, 704.6d | `ZONE`, token and copy status bits | `SBA_CAND` |
| `Sba` frame | `SBA_CAND`, `TURN` | the batch's events: `ZONE`, `COUNTERS`, `ATTACH`, `SEAT_STATUS`, `DEATHTOUCHED`, `DRAW_EMPTY` |

### Incremental behaviour

```mermaid
stateDiagram-v2
  [*] --> Clear
  Clear --> Candidate: refresh finds the family's condition true
  Candidate --> Clear: refresh finds it false (counters, damage removed, P/T up)
  Candidate --> Acted: Sba pass emits the action
  Acted --> Clear: the object left (new incarnation) or the condition is gone
  Acted --> Candidate: the action was replaced (regeneration) and the condition holds
```

Only slots whose dirty bits meet a family's read-set are re-tested. A
continuous effect that changes toughness of many creatures dirties `CHARS_PT` on
each affected slot through `chars`, so the refresh cost is the number of
affected creatures, not the number of permanents.

### Cost and allocation

- Check with nothing to do: 1 compare on the summary word.
- Refresh: per dirty slot, the families whose read-sets meet its dirty facets;
  each predicate is a few loads from `chars` and the store.
- Pass with actions: O(candidates) plus the batch's events and their probes.
- Turn-based actions: the step's fixed ops; no search.
- Allocation: none. The action list is a fixed 64-entry array in the frame;
  more than 64 actions in one pass (a board wipe of more than 64 permanents)
  emits in chunks of one batch id, which keeps the batch simultaneous because
  every action was gathered from the same state first.

### Invariants and verify

- `verify` recomputes every family's candidate set by testing every slot and
  seat, and compares with `sba_cand`; a difference fails with the family and slot.
- Every action of a pass is computed before any is emitted (asserted by the
  frame's stage order).
- The legend group counts equal a fresh count by (controller, name).

### Failure modes

| Case | CR | Handling |
|---|---|---|
| Two players at 0 life at once | 704.5a, 104.4a | both losses in one batch; the game is a draw if none remain |
| Creature with lethal damage and regeneration shield | 704.5g, 614.8 | `Destroy` goes through `repl_index`; the shield applies |
| Toughness 0 and regeneration | 704.5f | a direct move, not a destroy: no replacement for destruction applies |
| Two copies of a legend | 704.5j | controller chooses one to keep; the rest go together |
| +1/+1 and -1/-1 counters on a creature with lethal damage | 704.5q, 704.5g | both families act on the same state; the creature dies with both counters |
| An SBA during resolution | 704.4 | the `Sba` frame is pushed only by `control::priority`, never mid-routine |
| A repeating SBA state | 704.3, 104.4b | `verify` repeat guard fails with the passes; in play it is a draw by loop handled by `control::game` |

## How the reference engines do it

```mermaid
xychart-beta
  title "gorge status of CR 703 and 704 ids (61 ids)"
  x-axis ["follows", "partial", "not-impl", "n/a", "no row"]
  y-axis "rule ids" 0 --> 50
  bar [45, 5, 4, 5, 2]
```

| Engine | Where | Approach | Rescans every permanent each time? | Verdict | Evidence |
|---|---|---|---|---|---|
| gorge | [`checkStateBased`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/sba.go#L233), [`maxSBAPasses`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/sba.go#L32), [`sba_prefilter.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/sba_prefilter.go#L14), [`sbaquiet.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/sbaquiet.go) | skips the whole loop when only layer-inert events happened since a quiet run; otherwise each pass computes fused board facts and scans the battlefield for the families whose flag is up; actions gathered into one batch | yes when not quiet, filtered by board facts | partial | Simultaneity through the batch follows (704.3, 704.8). The loop stops at 32 passes. 704.5n ignores protection from the Equipment; 704.5r and 704.5u are not implemented. |
| Forge | [`checkStateEffects`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameAction.java#L1400), [`handleLegendRule`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameAction.java#L2006) | each pass refreshes statics, walks every card in every zone for 704.5d, then every battlefield card for the creature families; destroy and no-regeneration lists applied together | yes, every pass, every zone | partial | Gathering into lists then destroying together follows 704.3. The loop runs at most 9 passes, which deviates from CR 704.3 when a tenth pass would act. |
| XMage | [`checkStateAndTriggered`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L2322), [`checkStateBasedActions`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L2389) | one walk over all active permanents per call; repeated until nothing happens, then triggers | yes, every call | partial | No pass cap. But 704.5f moves a creature to the graveyard inside the walk ([L2596](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L2596)), so the board changes before the walk ends. Simultaneity then holds only while later checks read values not yet reapplied; not established which. |
| phase.rs | [`MAX_SBA_ITERATIONS`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/sba.rs#L26), [pass loop](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/sba.rs#L166), [`lethal_damage_candidates`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/sba.rs#L967), [`check_legend_rule`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/sba.rs#L1349) | each pass collects player losers from every condition and eliminates them together, then runs per-family checks over a battlefield snapshot | yes, every pass | partial | Player-loss simultaneity follows (704.3, 104.4a). The loop stops at 9 iterations. |

Work per check when nothing needs an action, on a board of N permanents and Z
cards in all zones:

| Engine | Work |
|---|---|
| gaussian | 1 compare |
| gorge | a key compare when quiet; else board facts plus filtered battlefield walks |
| Forge | Z (704.5d walk) plus N per family group, plus a statics refresh |
| XMage | N plus per-player checks |
| phase.rs | N per family over the snapshot |

## What we take and what we avoid

- Take gorge's quiet argument as a principle: no work when the inputs a check
  reads have not changed. We make it exact per family instead of per game.
- Take phase.rs's collection of all player losses into one event set.
- Take Forge's gather-then-apply lists.
- Avoid fixed pass caps, applying actions during the scan, and full rescans.

## Scenarios

| Scenario | Proves |
|---|---|
| Wrath-like damage: twelve creatures with lethal damage die in one batch; "whenever another creature dies" sees all | 704.3, 704.8, 704.5g |
| Two legends with the same name: the controller keeps one; the other goes to the graveyard | 704.5j |
| Toughness 0 with a regeneration shield: dies anyway | 704.5f |
| Deathtouch 1 damage to a 5/5: dies; the deathtouch mark is cleared | 704.5h |
| A creature with two +1/+1 and one -1/-1 counter: one of each removed | 704.5q |
| Both players at 0 life after one effect: draw | 704.5a, 104.4a |
| A 10-pass chain (each death shrinks the next creature): all ten die | 704.3 |
| Untap step: phasing, then day/night, then untap, in that order | 703.4a, 703.4b, 703.4c |
| Cleanup: discard to seven, then damage removed and "this turn" effects end | 703.4n, 703.4p |
| Mana empties as each step ends | 703.4q |

## Epics and stories

| Item | Kind | Label | Done when |
|---|---|---|---|
| State-based and turn-based actions | epic | area/sba | every 703 and 704 id has a passing scenario |
| `sba_cand` families and refresh | story | area/view | verify full recompute matches on corpus games |
| `Sba` frame: gather, choose, emit | story | area/control | simultaneity and legend scenarios pass |
| Turn-based action ops in step frames | story | area/control | 703.4 scenarios pass in order |
| Repeat guard under verify | story | area/verify | a crafted loop is reported with its passes |

## Open questions

1. 704.5j and 704.5u choices inside one pass: when two controllers choose, is
   APNAP the right order, or are these choices simultaneous with no observable
   order? Our seats see each other's choice; it may need a hidden-choice mode.
2. Chunking a batch above 64 actions keeps one batch id; does any replacement
   (616.1 decider per event) observe the chunk boundary?
3. 704.6e and 704.6f (Archenemy, Planechase) are variants outside the first
   release; do they keep families, or become `out-of-scope` homes?

## Glossary additions

- **family** (of state-based actions): one CR 704.5 or 704.6 rule's condition,
  with its read-set and candidate set in `sba_cand`.
- **summary word**: the 32-bit word of `sba_cand` with one bit per non-empty family.
- **legend group**: a (controller, name) count kept for CR 704.5j.

## Module map additions

- Facets `SBA_CAND`, `DRAW_EMPTY`, `DEATHTOUCHED`, `CMDR_DAMAGE`,
  `SEAT_COUNTERS`, `ATTACH`, `TIMESTAMP` if not already listed.
