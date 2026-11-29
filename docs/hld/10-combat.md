# Combat (HLD to LLD)

Combat is five step frames under one `Turn` frame, plus a `CombatDamage` frame
that runs once or twice. Declarations are **legal by construction**: a seat
declares one creature at a time, and exec offers an option only when some
completion of the declaration still obeys every restriction and the maximum
number of requirements (CR 508.1d, 509.1c). The maximum is computed once per
declaration by a min-cost flow over at most 255 combatants, never by listing
declarations. Damage leaves the frame as one `DEAL_DAMAGE` batch per damage
step ([CR 120](../rules/120-damage.md)). Terms: [glossary](../glossary.md).

## Rules designed here

| CR | What this doc designs | Rules doc |
|---|---|---|
| 506.1 to 506.8g | combat phase steps, who attacks whom, removal from combat, "alone", "had to attack", combat timing permissions | [506-combat-phase.md](../rules/506-combat-phase.md) |
| 507.1, 507.2 | choosing the defending player | [507-508-declare-attackers.md](../rules/507-508-declare-attackers.md) |
| 508.1 to 508.8 | declaring attackers, attack costs, entering attacking, reselecting | [507-508-declare-attackers.md](../rules/507-508-declare-attackers.md) |
| 509.1 to 509.4b | declaring blockers, block costs, block triggers, entering blocking | [509-declare-blockers.md](../rules/509-declare-blockers.md) |
| 510.1 to 511.3 | damage assignment, first and double strike, end of combat | [510-511-combat-damage.md](../rules/510-511-combat-damage.md) |
| 702.2, 702.4, 702.7, 702.19, 702.22 | deathtouch lethal, the two damage steps, trample, banding | [702-a-combat-damage.md](../rules/702-a-combat-damage.md) |
| 702.3, 702.9, 702.13, 702.14, 702.17, 702.28, 702.31, 702.36 | evasion and declaration restrictions as checks | [702-a-evasion.md](../rules/702-a-evasion.md) |

## HLD

### Context

```mermaid
flowchart LR
  subgraph prog[gx-prog program]
    CK["combat checks<br/>(restriction, requirement,<br/>cost, count bound)"]
  end
  subgraph core[gx-core]
    T[control::turn] --> S[control::step<br/>BeginCombat .. EndCombat]
    S --> DA["DeclareAttackers frame"]
    S --> DB["DeclareBlockers frame"]
    S --> CD["CombatDamage frame"]
    DA & DB --> SOL["combat::solver<br/>max requirements"]
    DA & DB --> CH[control::choose]
    CD --> CH
    CD --> DD["exec DEAL_DAMAGE<br/>(CR 120)"]
    DA & DB --> CO[cost: attack and block costs]
  end
  subgraph view[gx-view]
    CHARS[chars + signatures]
    CE[ce]
    TI[trig_index]
  end
  CK --> SOL
  CHARS --> SOL
  CE --> CK
  DA & DB -->|emit DeclareAttackers,<br/>DeclareBlockers| EV[(event)]
  EV --> TI
  DD --> EV
```

Combat owns no view. Its inputs are read at fixed points (the start of a
declaration and the start of each damage step), so caching them would cost
more than recomputing them once.

### Flow

```mermaid
sequenceDiagram
  autonumber
  participant Step as control::step
  participant DA as DeclareAttackers
  participant Sol as combat::solver
  participant Ch as control::choose
  participant Seat
  participant Ev as event / emit
  Step->>DA: push (507.1 defending player already chosen)
  DA->>Sol: build pair graph, checks; compute M = max requirements
  loop each candidate attacker, slot order
    DA->>Sol: for each target t: can a completion reach M with (c, t)?
    Sol-->>DA: extendable options
    DA->>Ch: Choose{no attack, targets..., finish}
    Ch->>Seat: decision
    Seat-->>Ch: action
  end
  DA->>Ev: AttackCost totals locked in (508.1h), Cast-style payment
  DA->>Ev: emit Tap (508.1f), DeclareAttackers{batch}
  Ev-->>Step: trig_index: attack triggers (508.1m)
  Step->>Step: Priority frame (508.2)
  Note over Step: DeclareBlockers mirrors this per defending player in APNAP order
  Step->>Step: push CombatDamage(first) if any first or double strike, then CombatDamage(regular)
```

### Decisions

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Declaration shape | One `Choose` per candidate creature, slot order, with a *finish* option | One decision listing every declaration; one pair list validated at submit (gorge, Forge, XMage) | Declarations are exponential in creatures. Validate-at-submit lets a seat build an illegal declaration (CR 508.1, 509.1 then reverse it per CR 733); offering only extendable options makes every action legal, which search and scenarios need. |
| Finding the requirement maximum | Min-cost flow over the pair graph; branch only on attackers with a minimum blocker count; checks the solver cannot model are refused at compile | Bounded branch-and-bound (gorge), exhaustive search with memo (phase.rs), local per-creature tests (Forge, XMage blocks) | Flow is exact and polynomial for capacities and covering rewards, which is nearly every printed requirement. A node budget that gives up early answers the wrong maximum silently. |
| Requirements that need a cost | Not counted as "able" for M; still legal to declare | Count them (would force payment) | CR 508.1d and 509.1c: a player is never required to pay a cost to satisfy a requirement. |
| Removal from combat | `RemoveFromCombat` event emitted by zone move, control change, phase-out, regenerate, type loss, effects | Lazy checks at damage time (gorge partly) | CR 506.4 removes immediately; anything that reads "attacking" between must see it. One event kind keeps the write-set honest. |
| First strike participants | A 512-bit snapshot taken as the first damage step begins | Re-read keywords at each step (wrong for 702.7c), "dealt first-strike damage" list (Forge) | CR 510.4 names the state as the first step began, plus current double strike. |
| Damage assignment shape | Sequential `Choose` of an amount per recipient, bounded by legal remainders | One decision per division (C(P+k-1, k-1) actions) | Each decision has at most P+1 actions; trample's lethal-first rule (702.19b) is a bound on the remainder, so 510.1e cannot fail. |
| Batch | Every assignment of one damage step goes to one `DEAL_DAMAGE` with one batch id | One event per creature | CR 510.2 simultaneity; 120.9 and 120.10 read the batch. |

## LLD

### Data

```mermaid
classDiagram
  class CombatHeader {
    phase_ix u8 : combats this turn (506.8c-d)
    attacking_seat u8
    defending_mask u8 : seats defending (506.2)
    flags u8 : attackers declared, blockers declared, fs step done
    n_combatants u8
    n_pairs u8
    first_strike_snap [u64; 8] : 512 slot bits (510.4)
    attacked_seats_turn [u8; 8] : per attacking seat, seats attacked this turn (508.6)
  }
  class Combatant {
    obj ObjRef 4 B
    role u2 : attacker, blocker, attacked permanent
    blocked u1, forced_unblocked u1, had_to_attack u1, entered u1
    band u4 : 0 none (702.22)
    target u16 : seat or slot attacked now (508.7)
    declared_target u16 : chosen at declaration (508.7a)
  }
  class BlockPair {
    blocker_ix u8
    attacker_ix u8
    entered u1 : put onto battlefield blocking (509.4)
  }
  class ObjectCombat {
    combat_ix u8 : 0 = not in combat
  }
  CombatHeader "1" *-- "0..255" Combatant
  CombatHeader "1" *-- "0..256" BlockPair
```

| Record | Size | Count | Bytes |
|---|---|---|---|
| `CombatHeader` | 86 B (8 seats) | 1 | 86 |
| `Combatant` | 10 B | 255 | 2,550 |
| `BlockPair` | 2 B + flag bits | 256 | 576 |
| `combat_ix` in each object | 1 B | 512 | 512 |
| total | | | 3,724 at 4 or 8 seats |

The table is cleared when the combat phase ends (511.3). Capacity limits
(255 combatants, 256 pairs) are declared limits: a combat that would exceed
one stops with a counted capacity stall, never a silent drop.

### Algorithms

**Checks.** `gx-compile::keyword` and `gx-compile::routine` turn every combat
restriction, requirement and cost into a check record of one of these kinds.

| Kind | Scope | Example rules | Solver model |
|---|---|---|---|
| `AttackForbid(subject, target filter)` | pair | defender (702.3), "can't attack you" | edge removed |
| `BlockForbid(attacker, blocker filter)` | pair | flying, fear, shadow, landwalk (702.9 etc.) | edge removed |
| `AttackRequire(subject, target filter)` | creature | "attacks each combat if able", goad | reward on the creature's edges to matching targets |
| `BlockRequire(blocker, attacker filter)` | creature | "blocks each combat if able", lure (all able creatures block it) | reward on the blocker's edges |
| `BeBlockedRequire(attacker, min)` | attacker | "must be blocked if able" | reward on the first unit (or the first `min` units) into the attacker |
| `BlockerBound(attacker, min, max)` | attacker | menace (702.111), "can't be blocked by more than one" | arc capacity `max`; `min` handled by the branch |
| `BlockCapacity(blocker, n)` | blocker | "can block an additional creature" | source arc capacity `n` |
| `CountBound(side, max)` | declaration | "no more than two creatures can attack" | sink capacity |
| `Alone(subject, mode)` | declaration | "can't attack alone", "can attack only alone" (506.5) | case split, at most three cases |
| `AttackCost`, `BlockCost` | pair | propaganda-style taxes (508.1g-j, 509.1d-f) | legal edge, never "able" for rewards |

A check kind outside this table makes `gx-compile` refuse the card by name.
These are the kinds behind the named checks of the keyword expansion
contract in [IR, program and filters](02-ir-program-filters.md): flying's
`BLOCK_EVASION_FLYING` is a `BlockForbid` whose blocker clause is a signature
test on the flying and reach bits. The solver reads signatures from the
`derived` buffer beside the store; it caches nothing there.

**Requirement maximum (CR 508.1d, 509.1c).**

```mermaid
flowchart TB
  A[pair graph: source to blockers cap n,<br/>blocker to attacker legal pairs,<br/>attacker to sink cap max] --> B{any requirement<br/>check active?}
  B -- no --> Z[M = 0: every locally legal option is extendable<br/>except menace and count bounds]
  B -- yes --> C[rewards: cost -1 on the edges that obey a requirement unit]
  C --> D{"k attackers with min > 1<br/>that a reward touches?"}
  D -- "k = 0" --> F[successive shortest paths:<br/>min-cost flow, stop at first non-negative path]
  D -- "k > 0" --> E["2^k cases: each such attacker<br/>gets 0, or at least min (lower bound)"]
  E --> F
  F --> G[M = minus the best cost over cases]
```

```text
extendable(prefix, option):
  fix every decided creature's edges to its chosen value, and option for this one
  if alone or count checks are violated by the fixed part alone: false
  run the maximum with those edges fixed (same graph, fixed arcs as lower bounds)
  true iff it reaches M and the alone checks have a legal completion
```

Cost: the graph has at most 255 + 255 nodes and one arc per legal pair. With
no requirement (most combats) the solver never runs; with requirements, a
flow is O(F * E) with F at most the number of requirement units, usually
under 10. The branch is 2^k with k almost always 0 or 1. Each option of each
`Choose` costs one flow; the frame caches the unconstrained optimum and
skips options whose edge is already in it.

**Attacks** use the same model with targets in place of attackers (seats,
planeswalkers, battles). Without count or alone checks the creatures are
independent, and an option is extendable iff it obeys as many of that
creature's requirements as its best option does: O(1) per option.

**Damage assignment (CR 510.1).**

```mermaid
flowchart TB
  S[CombatDamage frame begins] --> P{first step?}
  P -- yes --> Q[participants = snapshot bits]
  P -- no --> R["participants = not in snapshot,<br/>or currently double strike (510.4)"]
  Q & R --> L[active player: attackers in slot order]
  L --> M{"power > 0 and<br/>recipients > 1 or trample<br/>or an assign-as-unblocked option?"}
  M -- no --> N[assign all to the one recipient, or nothing (510.1a-d)]
  M -- yes --> O["Choose amount per recipient, in order;<br/>trample: player share allowed only after<br/>each blocker has lethal (702.19b)"]
  N & O --> U[then each defending player, APNAP: blockers]
  U --> V["DEAL_DAMAGE: all assignments, one batch id (510.2)"]
  V --> W[pop; Step frame runs Sba, triggers, Priority (510.3)]
```

Lethal for an assignment reads `chars` toughness, the `DAMAGE` facet and the
running total of this step's earlier assignments to that creature; a
deathtouch source needs 1 (702.2c). Banding (702.22j, k) changes only which
seat answers the `Choose`.

### Read-sets and write-sets

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| `DeclareAttackers` candidate scan | `ZONE`, `CONTROLLER`, `TAPPED`, `CHARS_TYPES`, `CHARS_ABILITIES` (haste), `CONTROL_SINCE` | none |
| solver pair graph | signatures (`CHARS_*`), `CONTROLLER`, `COUNTERS` (only via residual ops), `ce` checks | none (stack scratch) |
| `DeclareAttackers` event | | `COMBAT`, `TAPPED`, `HISTORY` (attacked this turn) |
| `DeclareBlockers` event | | `COMBAT` |
| `RemoveFromCombat` event | | `COMBAT` |
| `CombatDamage` frame | `COMBAT`, `CHARS_PT`, `CHARS_ABILITIES`, `DAMAGE` | `CONTROL` (its registers), then `DEAL_DAMAGE`'s write-set |
| `EndCombat` (511.3) | | `COMBAT` |

`COMBAT` is a new facet (see *Glossary additions*). `ZoneMove`, `ChangeControl`,
`PhaseOut` and `Regenerate` add `COMBAT` to their write-sets because they emit
`RemoveFromCombat` as part of the same event.

### Incremental behaviour

```mermaid
stateDiagram-v2
  [*] --> Candidate
  Candidate --> Attacking: DeclareAttackers or entered attacking (508.4)
  Attacking --> Blocked: DeclareBlockers names it, or an effect (509.1h)
  Attacking --> Unblocked: no blocker declared, or entered late (508.4d)
  Blocked --> Blocked: its blockers leave (stays blocked, 509.1h)
  Attacking --> Removed: RemoveFromCombat (506.4)
  Blocked --> Removed: RemoveFromCombat
  Unblocked --> Removed: RemoveFromCombat
  Blocked --> [*]: end of combat (511.3)
  Unblocked --> [*]: end of combat
  Removed --> [*]
```

Combat entries are rewritten only by combat events. Type loss of an attacked
planeswalker or battle (506.4, 506.4d, 506.4e) is caught when `derive`
refreshes `chars` for that object: the `COMBAT` row marks attacked permanents,
and exec emits `RemoveFromCombat` at the next event boundary.

### Cost and allocation

| Work | Typical | Worst |
|---|---|---|
| attack candidates scan | 1 mask test per battlefield object | 512 |
| solver runs per declaration | 0 (no requirements) | one per offered option |
| damage step | 1 `DEAL_DAMAGE`, one `repl_index` probe per pair (CR 120) | 256 assignments |
| decisions per combat | attackers + blockers + split assignments | the same, never a product |

No allocation. The solver's graph lives in fixed arrays on the stack (at most
512 nodes and 4,096 arcs; a larger pair set uses the same arrays in passes
over attacker blocks). `gx-core` stays `no_std` without `alloc`.

### Invariants and verify

- Every `Combatant.obj` resolves (its incarnation matches) or its row is gone.
- A blocker's pairs name only attackers attacking its controller, a
  planeswalker that player controls or a battle that player protects (509.1a).
- `verify` recomputes, from the store alone: the attack and block legality of
  the committed declaration, M, and the blocked and unblocked flags; any
  difference fails the transition.
- A scenario mode cross-checks M against exhaustive enumeration on boards
  with at most 8 creatures a side.

### Failure modes

| Case | CR | Handling |
|---|---|---|
| Attacked planeswalker leaves | 506.4c, 510.1b | target set to none; creature stays attacking, can be blocked, deals no damage if unblocked |
| All blockers removed | 509.1h, 510.1c | attacker stays blocked, assigns nothing (trample: to its target, 702.19d) |
| Creature enters attacking a gone player | 506.3c, 508.4a-b | enters, no combatant row |
| Creature enters attacking under a non-attacking player | 506.3b | enters, no combatant row |
| Battle would become a combatant | 506.3f, 506.3g | that part does nothing |
| Requirement only obeyable by paying | 508.1d, 509.1c | not counted in M |
| No attackers at all | 508.8 | Step frame skips declare blockers and combat damage |
| Combatant table full | none | capacity stall, counted |

## How the reference engines do it

```mermaid
xychart-beta
  title "gorge coverage, CR 506 to 511: follows (bars) of ids (line)"
  x-axis ["506", "507", "508", "509", "510", "511"]
  y-axis "rule ids" 0 --> 40
  bar [21, 1, 25, 17, 7, 2]
  line [30, 3, 39, 24, 11, 4]
```

How each engine finds a legal block declaration:

```mermaid
flowchart LR
  subgraph gorge
    g1[pair options with Required marks] --> g2["blockRequiredSearch:<br/>branch and bound,<br/>node budget"] --> g3[reject submit below quota]
  end
  subgraph Forge
    f1[player picks blocks] --> f2["validateBlocks:<br/>per-blocker local tests"] --> f3[error string, ask again]
  end
  subgraph XMage
    x1[player picks blocks] --> x2["checkBlockRequirementsAfter:<br/>per-creature tests"] --> x3[human: warn and redo;<br/>AI: auto-fix]
  end
  subgraph phase.rs
    p1[proposal] --> p2["BlockDeclarationConstraints:<br/>exact search, memoized<br/>upper bounds"] --> p3[invalid: replaced by witness]
  end
```

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|
| gorge | [`validateBlockers`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/combat.go#L996), [`blockRequiredCore`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/decision/block_required.go#L36), [`blockSearchBudget`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/decision/block_required.go#L10) | Offers (blocker, attacker) pairs, then a whole-team search for the most requirement units; a submit below that quota is rejected. | blocks partial; attacks partial; damage correct | The block search stops at a node budget and then accepts the best team found, so on a large board the maximum can be too low. Attacks use an ascending-price greedy that counts creatures, not requirements ([`RequiredQuota`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/decision/required.go#L311); coverage 508.1d partial). The regular damage step excludes the recorded first strikers and admits current double strikers ([`actsThisDamageStep`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/combat.go#L2222)), as 510.4 requires. Coverage: 73 of 111 ids follow, 26 partial. |
| Forge | [`CombatUtil.validateBlocks`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/CombatUtil.java#L638), [`AttackConstraints.getLegalAttackers`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/AttackConstraints.java#L77), [`Combat.dealDamageThisPhase`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/Combat.java#L906) | Blocks: each creature with a must-block duty is tested on its own, with a greedy count of spare blockers for menace-like minimums. Attacks: enumerates attack maps from the requirement list and keeps the one with the fewest violations. | blocks partial; attacks correct; damage correct | The block test never compares against a global maximum, so a declaration that trades one requirement for another can be rejected or accepted wrongly. The attack side compares the declaration's violation count with the best found ([`validateAttackers`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/CombatUtil.java#L83)), which is 508.1d's test. The regular step admits double strikers and anyone not recorded as a first striker. |
| XMage | [`Combat.checkBlockRequirementsAfter`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/combat/Combat.java#L915), [`Combat.checkAttackRequirements`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/combat/Combat.java#L474), [`CombatGroup.dealsDamageThisStep`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/combat/CombatGroup.java#L234) | Per-creature requirement tests after the player declares; a human is warned and asked again, the AI's declaration is patched by taking the first potential blocker. | blocks partial; attacks partial; damage correct | No global maximum is computed; the source itself marks the multi-requirement cases as TODO. The first-strike watcher records creatures as they deal first-step damage and the regular step admits the rest plus double strikers ([`CombatDamageStep`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/turn/CombatDamageStep.java#L47)). |
| phase.rs | [`BlockDeclarationConstraints`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/combat.rs#L2822), [`best_free_declaration`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/combat.rs#L3085), [`combat_first_strike_participants`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/combat_damage.rs#L458) | Exact search over each blocker's capacity-bounded choices, pruned by memoized upper bounds; the score is the most requirements obeyable without paying a tax. | blocks correct; damage correct | The maximum is exact and tax-free, matching 509.1c, but the search is exponential in blockers with no bound and keeps its memo in a `HashMap`. First-strike participants are snapshotted once and stored in the combat state ([combat_damage.rs#L158](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/combat_damage.rs#L158)), as 510.4 says. |

Removal from combat, for comparison: Forge
[`Combat.removeFromCombat`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/Combat.java#L602) and
[`removeAbsentCombatants`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/Combat.java#L641)
sweep for absent cards; XMage
[`Combat.removeFromCombat`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/combat/Combat.java#L1619)
and phase.rs
[`prune_object_from_combat`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/combat.rs#L801)
are called from the zone-change and control paths. gorge keeps an attacked
planeswalker attacked after a control change or type loss (coverage 506.4
partial).

## What we take and what we avoid

- Take phase.rs's statement of the problem: one exact, tax-free maximum shared
  by the validator and every generated declaration. Avoid its exponential
  search and hash map: the flow model is exact for every check kind we accept.
- Take gorge's single oracle of declarability (the offer list and the
  validator read the same predicate). Avoid its node budget, which turns a
  hard board into a wrong answer.
- Take Forge's violation-count comparison for attacks. Avoid local
  per-blocker tests (Forge, XMage), which cannot see trade-offs between
  requirements.
- Take XMage's and phase.rs's first-strike bookkeeping as state, not as a
  keyword re-read. Avoid Forge's optional legacy damage-assignment order,
  which the current CR no longer has.

## Scenarios

| Scenario | Proves |
|---|---|
| Two lure attackers, one blocker able to block both: declaring it on either is legal, declaring nothing is not | 509.1c |
| "Must be blocked if able" menace attacker, two possible blockers, one also bound to block another attacker: M counts the better trade | 509.1c, 702.111b |
| Requirement obeyable only by paying a block tax: not blocking is legal | 509.1c, 509.1d |
| "Attacks each combat if able" creature with a Propaganda tax: not attacking is legal | 508.1d |
| Goaded creature, two opponents, one is the goader: only the other is offered while able | 508.1d, 701.15 |
| First striker gains double strike after the first step; a regular creature gains first strike after it | 510.4, 702.4d, 702.7c |
| Attacked planeswalker becomes an artifact: removed from combat; its attacker stays attacking, unblocked, deals no damage | 506.4, 506.4c, 510.1b |
| Trample 5 into a 2-toughness blocker with 1 damage marked: at most 4 to the player | 702.19b |
| Blocked trampler whose blocker died: all damage to the player | 702.19d |
| Creature put onto the battlefield attacking in the combat damage step: unblocked, deals no damage that step | 506.3d, 508.4d |
| Ten attackers, ten blockers, no requirements: zero solver runs | cost |

## Epics and stories

| Item | Kind | Label | Done when |
|---|---|---|---|
| Combat frames | epic | area/combat | all 111 ids of 506 to 511 have a passing scenario |
| `COMBAT` facet, combatant table, `RemoveFromCombat` | story | area/combat | the removal scenarios pass under `verify` |
| Check kinds in `gx-compile` with refusal of unknown kinds | story | area/compile | every evasion keyword of 702.1 to 702.97 compiles to a listed kind |
| Requirement solver (min-cost flow, min-blocker branch) | story | area/combat | matches exhaustive enumeration on 10,000 random boards of up to 8 a side |
| Declare-attackers frame with extendable options | story | area/combat | no offered option leads to an illegal declaration (property test) |
| Declare-blockers frame, APNAP over defending players | story | area/combat | multiplayer scenarios pass |
| CombatDamage frame, first-strike snapshot, assignment choices | story | area/combat | 510 and 702.19 scenarios pass |
| Instruction counts for a 10 against 10 combat | story | area/speed | measured and recorded in `gx-bench` |

## Open questions

1. Is a per-creature declaration acceptable for human seats in large token
   combats, or should `gx-server` offer a client-side "declare all" that it
   replays as the same sequence of actions?
2. Type loss of an attacked planeswalker is acted on at the next event
   boundary, not inside a resolving routine. Is there a card whose
   resolution reads "attacking" after changing a type in the same routine?
3. 255 combatants and 256 block pairs: is that enough for token-heavy
   eight-seat games, or should the table scale with the seat count?

## Glossary additions

- **COMBAT** (facet): the combatant table and every object's `combat_ix`.
- **combatant**: an object with a row in the combat table: an attacking or blocking creature, or an attacked planeswalker or battle.
- **requirement maximum** (`M`): the most requirement units any legal declaration obeys without paying a cost (CR 508.1d, 509.1c).
- **extendable**: an option that still admits a legal declaration reaching the requirement maximum.
- **first-strike snapshot**: the 512-bit set of combatants with first or double strike as the first combat damage step began (CR 510.4).

## Module map additions

- `gx-core::control::combat::solver`: the requirement maximum and extendability tests; mechanism `check`.
