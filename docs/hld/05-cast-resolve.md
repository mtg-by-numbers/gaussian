# Casting, activating and resolving (HLD to LLD)

Casting (CR 601.2a to 601.2i) is one `Cast` frame of nine resumable stages, and
activating (CR 602) is the same frame with a different first stage. Every
action a stage offers must leave a completion reachable, tested by one
combinatorial check over two views, `mana_potential` and `cast_cand`, never by
simulating a payment: Hall's condition over the 64 subsets of the six mana
types (the scope's 32 colour subsets plus colourless) costs about 900 integer
operations per check. Resolution (CR 608) is a `Resolve{obj, pc, regs}` frame
that rechecks targets, then runs the routine's ops in order. Terms:
[glossary](../glossary.md).

## Rules designed here

| CR | Designed here | Rules doc |
|---|---|---|
| 600, 601.2a to 601.2i, 601.3 to 601.8 | `Cast` frame stages, the no-dead-end rule, rollback | [600-601-casting.md](../rules/600-601-casting.md) |
| 602, 605, 606 | `Activate` frame, mana abilities without the stack, loyalty | [602-activating.md](../rules/602-activating.md), [605-606-mana-loyalty-abilities.md](../rules/605-606-mana-loyalty-abilities.md) |
| 607 | link records | [607-linked-abilities.md](../rules/607-linked-abilities.md) |
| 608, 609, 610 | `Resolve` frame, target recheck, LKI reads, effects | [608-resolving.md](../rules/608-resolving.md), [609-610-effects.md](../rules/609-610-effects.md) |
| 106, 118 | mana pool, mana units, restrictions, cost parts, cost totals | [106-mana.md](../rules/106-mana.md), [118-costs.md](../rules/118-costs.md) |
| 701.2, 701.5, 701.18 | activate, cast and play as keyword actions | [701-moving-cards.md](../rules/701-moving-cards.md) |

## HLD

### Context

```mermaid
flowchart LR
  subgraph view[gx-view]
    MP[mana_potential<br/>per seat: unit histograms]
    CC[cast_cand<br/>per candidate: verdict, min cost, X max]
    CH[chars, ce]
  end
  subgraph core[gx-core]
    LEG[legal] --> PRI[Priority frame]
    PRI -->|cast / activate action| CAST[Cast or Activate frame]
    CAST --> COST[cost: totals 601.2f]
    CAST --> MANA[mana: pool, spend]
    CAST --> TGT[target: legality]
    CAST --> CHO[Choose frame]
    CAST -->|601.2i| PRI
    PRI -->|all pass| RES[Resolve frame]
    RES --> TGT
    RES --> EX[exec: routine ops]
  end
  CH --> MP --> CC --> LEG
  CC --> CAST
  CAST -->|emit| EV[events: ZoneMove, AddMana,<br/>SpendMana, Tap, CastCommitted...]
  RES -->|emit| EV
```

`legal` lists cast and activate actions from `cast_cand` only. The `Cast` frame
asks the same feasibility check after every choice, so the listing and the
procedure cannot disagree: they are one function over one view.

### Flow

```mermaid
stateDiagram-v2
  [*] --> Propose: cast action (601.3 permission checked by cast_cand)
  Propose --> Announce: 601.2a PushSpell, undo mark set
  Announce --> Announce: next mode, alt or additional cost, X, hybrid (601.2b)
  Announce --> Targets
  Targets --> Targets: next target slot (601.2c)
  Targets --> Divide: 601.2d when the spell divides
  Targets --> Check
  Divide --> Check
  Check --> Rollback: 601.2e or 601.6 illegal
  Rollback --> [*]: undo to the mark (CR 733)
  Check --> Total: 601.2f lock the total cost
  Total --> ManaWindow: cost has a mana part
  Total --> Pay
  ManaWindow --> ManaWindow: activate a mana ability inline (605.3b)
  ManaWindow --> Pay: seat chooses pay
  Pay --> Pay: next cost part (601.2h order)
  Pay --> BecomeCast
  BecomeCast --> [*]: 601.2i CastCommitted event, triggers, priority to caster
```

```mermaid
sequenceDiagram
  autonumber
  participant Seat
  participant Cast as control::cast
  participant CC as cast_cand + mana_potential
  participant Cost as cost
  participant Mana as mana
  participant St as store
  Seat->>Cast: action: cast slot 41
  Cast->>St: emit PushSpell(slot 41, proposal)
  loop each 601.2b to 601.2d choice
    Cast->>CC: feasible(proposal with option k)?
    CC-->>Cast: yes or no per option
    Cast-->>Seat: decision listing only feasible options
    Seat->>Cast: option
  end
  Cast->>Cost: total(proposal): base, +additional, +increases, -reductions
  Cost-->>Cast: locked cost vector
  Cast-->>Seat: mana window: mana abilities, auto, pay
  Seat->>Mana: activate mana ability (Activate frame, no stack)
  Mana->>St: emit Tap, AddMana
  Seat->>Cast: pay
  Cast->>Mana: spend units (exact cover, restrictions checked)
  Mana->>St: emit SpendMana, then non-mana parts, then random parts
  Cast->>St: emit CastCommitted
```

### Decisions

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Cast procedure | One frame, stages 0 to 8 in its registers; each stage that needs a seat returns a decision | Recursive calls with callbacks (Forge, XMage); a pending-cast record plus a waiting-for enum (phase.rs) | Resumable stages fit `step()`/`apply()` and fork; phase.rs's `PendingCast` shows the record works at scale, ours lives in the store. CR 601.2 |
| Affordability | Hall's condition over unit histograms in `mana_potential`, then an exact bounded search only for coupled sources | Simulate payment on a clone (phase.rs, gorge for side-cost witnesses); greedy test payment (Forge AI); enumerate every mana combination (XMage) | No fork, no emit, no allocation; exact for independent units. CR 118.3, 601.2g |
| Dead ends | An option is offered only if a completion stays feasible | Let the seat walk into an illegal proposal and roll back | CR 601.3a allows look-ahead; rollback becomes the rare path (601.6). gorge's partial rows on 601.2g and 601.5 come from offer and pay reading different code |
| Rollback | Cast undo log in the store: the inverse of every event emitted since the mark, bounded at 48 entries | Snapshot the whole state (XMage `bookmarkState`); hand-written per-cost refunds (Forge `refundPayment`) | Works under `NoJournal`; the events are already the only mutations. CR 733, 601.2e |
| Restricted mana | The restriction class is part of the mana unit, in the pool, in `mana_potential` and in payment | Price ignoring restrictions, check at spend (gorge's LOUD 106.6 gap) | One unit type for all three makes the gap impossible. CR 106.6 |
| Cost total | One `cost` routine computes base, additional, increases, reductions (118.7), locked at 601.2f and stored in the frame | Recompute during payment | CR 601.2f locks it; CR 601.8 and 602.4 then hold for free |
| Mana abilities | `Activate` frame with the `no_stack` flag; resolves inside the frame | Put on the stack and resolve at once | CR 605.3b; no priority, no `Resolve` frame |
| Linked abilities | Link records keyed by (ObjRef, link instance id) | One chosen value per object (gorge) | gorge's 607 partial and deviates rows all come from per-object storage. CR 607.1, 607.5 |

## LLD

### Data

```mermaid
classDiagram
  class CastFrame {
    stage u8
    kind u8 : spell, activated, mana, loyalty
    obj ObjRef 4
    ability u8
    flags u8 : no_stack, free, as_flash
    plan CostPlan 16
    targets TargetRegs 24
    undo_mark u8
    reg[4] u32
  }
  class CostPlan {
    pips PipVector 8 : W U B R G C generic hybrid-pairs
    x u8
    alt u8 : alternative cost index or none
    addl u16 : additional cost bits
    legs[4] ObjLeg 2 : filter id, count
    life u8, other u8
  }
  class ManaPool {
    count[6][4] u8 : type by restriction class
    riders[4] Rider 4
  }
  class ManaPotentialEntry {
    seat u8
    src_count u8
    hist[4][64] u8 : sources by producible mask, per restriction class
    coupled u8 : sources needing the exact layer
    pool_hist[4][64] u8
    gen u32
  }
  class SourceEntry {
    slot u16
    mask u8 : producible types
    units u8
    rclass u8
    kind u8 : independent, one-colour-k, converter, side-cost, conditional
  }
  class CastCandEntry {
    seat u8, kind u8
    obj ObjRef 4
    ability u8
    verdict u2 : no, yes, maybe
    min_pips PipVector 8
    x_max u8
    gen u32
  }
  class LinkRecord {
    owner ObjRef 4
    link u16 : link instance id
    value u16 : choice, note, or exile-set id
  }
  CastFrame *-- CostPlan
  ManaPotentialEntry *-- SourceEntry
```

Byte budget. Store: `CastFrame` 64 bytes, at most 4 nested (a cast whose mana
ability's cost activates another); `ManaPool` 40 bytes per seat; cast undo log
48 entries of 8 bytes = 384; link records 128 of 8 bytes = 1 KB. The `derived`
buffer (pointer-free, beside the store, copied with it on fork) holds the views:
`mana_potential` 2 x 256 + 64 x 6 = 896 bytes per seat, `cast_cand` 256 entries
of 24 bytes = 6 KB. Totals: store 1.9 KB at four seats, 2.1 KB at eight; view
`derived` 9.6 KB at four seats, 13.2 KB at eight.

### Algorithms

**Payable (Hall over mana types).** A cost's pips each accept a set of the six
types (a `{W}` pip accepts {W}, `{W/U}` accepts {W, U}, `{C}` accepts {C},
generic accepts all six). A unit from source mask `m` can pay a pip with
accept set `a` when `m & a != 0`.

```text
payable(cost, seat, admitted_classes):
  H = sum of hist[r] and pool_hist[r] for r in admitted_classes   # 64 entries
  D[a] = number of pips with accept set a                          # 64 entries
  sub = zeta(H)      # sub[Y] = units whose mask is a subset of Y   (6 x 64 adds)
  dem = zeta(D)      # dem[X] = pips whose accept set is inside X   (6 x 64 adds)
  total = sub[ALL]
  for X in 1..63:
    if dem[X] > total - sub[ALL ^ X]: return NO       # units meeting X fall short
  return YES if coupled == 0 else EXACT
```

Two-colour hybrid with a generic half (`{2/W}`) and Phyrexian pips are split
at 601.2b (CR 118.13a), so by payment every pip has a fixed accept set; for
the listing, `cast_cand` tries each split class, at most 3 per pip kind.
Cost: about 900 additions and comparisons, no branch on the board size.

**X max.** `payable` is monotone in the generic count, so the largest X is a
binary search over 0 to `total`: at most 7 calls for 127 units.

**Exact layer (`EXACT`).** Sources whose units are not independent (k units of
one chosen colour, converters with mana costs, sources with side costs such as
sacrifice, conditional output) are enumerated by a bounded depth-first search
over those sources only, with the independent units still tested by Hall at
each leaf. The bound is 6 coupled sources per seat (729 leaves at most); above
it the verdict is `maybe` and the exact search runs when the seat chooses that
cast. Object cost legs (sacrifice, discard, exile, tap untapped creatures)
use Hall over leg subsets: for every subset of the at most 4 legs, total
demand must not exceed the popcount of the union of their 512-bit candidate
sets, and mana sources that are also leg candidates count as coupled.

**Total cost (601.2f).** Base (mana cost, or the chosen alternative cost; an
unpayable cost stays unpayable unless an alternative replaces it, 118.6a), plus
additional costs, plus increases, minus reductions in the order 118.7a to
118.7g: generic reductions touch only generic, coloured reductions beyond the
coloured part reduce generic (118.7c), and so on. One routine, run once, locked.

**Payment order (601.2h).** Mana parts and every part that moves no library
card and has no random element, in the seat's order (a decision only when two
parts read each other's results, otherwise canonical order), then the random
and library-to-public parts. Each part is one `PAY_COST` op that also serves
resolution-time costs (118.12).

**Resolve (608.2).** `pc` walks the routine. Stage 0 rechecks an intervening
"if" (608.2a). Stage 1 re-resolves every target ObjRef (a stale incarnation is
illegal, CR 400.7) and re-runs its filter against current `chars`; all illegal
means the object is removed without effect; otherwise dead target registers are
skipped by every op that reads them (608.2b). Then ops run in order (608.2c);
an op that needs a value reads `chars`, or LKI when its ObjRef is stale
(608.2h). Last, the final ZoneMove (608.2n) and the `PopStack` event that
`trig_index` matches (608.2p).

### Read-sets and write-sets

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| `mana_potential` source entry | `ZONE`, `CONTROLLER`, `TAPPED`, `CHARS_ABILITIES`, `CHARS_TYPES`, `COUNTERS` (for counted output), `SUMMONING` | none (view) |
| `mana_potential` pool histogram | `POOL` | none (view) |
| `cast_cand` entry | `ZONE`, `CHARS_*` of the candidate, `STEP`, `STACK`, `PRIORITY`, `ACT_LOG`, `CE` cost statics, its seat's `mana_potential` generation | none (view) |
| `Cast` stage 0 (601.2a) | `ZONE` | `ZONE`, `STACK`, `CONTROL` |
| stages 1 to 3 (601.2b to d) | `chars`, `cast_cand` | `CONTROL` (frame registers) |
| stage 5 total (601.2f) | `CE` cost statics, `chars` | `CONTROL` |
| mana ability (605) | as its routine | `TAPPED`, `POOL`, others per cost |
| stage 7 pay (601.2h) | `POOL`, leg candidates | `POOL`, `TAPPED`, `ZONE`, `LIFE`, `COUNTERS` |
| stage 8 cast (601.2i) | `CE` "as cast" effects | `STACK`, `CAST_TALLY` |
| `Resolve` | targets' `ZONE`, `CHARS_*`, LKI | per op |
| link records | `LINK` | `LINK` |

### Incremental behaviour

```mermaid
stateDiagram-v2
  [*] --> Fresh
  Fresh --> Dirty: TAPPED, ZONE, CONTROLLER, CHARS_ABILITIES or COUNTERS of a source dirty
  Fresh --> PoolDirty: POOL dirty (AddMana, SpendMana, EmptyPool)
  Dirty --> Fresh: rebuild that source entry, adjust 1 histogram cell
  PoolDirty --> Fresh: rebuild pool histogram (24 cells)
  Fresh --> CandStale: seat generation bumped
  CandStale --> Fresh: cast_cand re-tests only that seat's entries
```

A tapped land moves one unit from one histogram cell to nowhere: one decrement,
one generation bump for its seat. `cast_cand` entries of other seats keep their
verdicts. A cost static entering (a `CE` write) dirties the entries whose
candidates it may affect, through its filter's signature mask.

### Cost and allocation

Typical priority decision at four seats with a 7-card hand and 8 permanents:
`cast_cand` re-tests the active seat's 10 to 20 entries after a land tap, 900
operations each, about 18,000 operations, well under 2 percent of dirac's
1,014,846 instructions per four-seat transition. A `Cast` stage costs one
feasibility test per offered option. Allocations: none; every record above is
fixed-size in the store or the `derived` buffer.

### Invariants and verify

- `verify` rebuilds `mana_potential` and `cast_cand` from nothing and compares.
- Offered implies completable: in test builds every `Cast` decision runs the
  exact search on each offered option and fails if one cannot complete.
- `yes` in `cast_cand` implies the `Cast` frame reaches stage 8 for some choices;
  `no` implies it cannot. `maybe` must be resolved before listing at most 1 in
  64 entries in the corpus scenarios, or the bench flags it.
- A pool unit's restriction class is never dropped between `AddMana`, the
  histogram and `SpendMana`.

### Failure modes

| Case | CR | Handling |
|---|---|---|
| A mana ability's trigger or a replacement makes the proposal illegal mid-cast | 601.6, 733 | Undo log rolls back to the mark; the mana from the activated mana abilities is reversed with it |
| Undo log full | 733 | Not legal to overflow: the frame refuses new mana abilities beyond the log and offers pay or cancel; logged as a capacity limit |
| Coupled sources above the bound | 601.2g | `maybe` verdict; exact search when chosen; listed but proven before the decision is returned |
| Mana of an undefined type | 106.5 | `AddMana` with an empty type adds nothing |
| Spell whose cost is unpayable | 118.6 | `cast_cand` verdict no unless an alternative cost applies |
| Target became illegal between 601.2c and 601.2e | 601.2e | stage 4 rechecks; rollback |

## How the reference engines do it

```mermaid
xychart-beta
  title "gorge coverage statuses, CR 601, 602, 605, 606, 607, 608"
  x-axis ["601", "602", "605", "606", "607", "608"]
  y-axis "rule ids" 0 --> 28
  bar [15, 14, 10, 3, 4, 19]
  bar [5, 0, 2, 0, 8, 3]
  bar [5, 3, 0, 0, 11, 0]
```

Bars per group, left to right: follows, partial, unknown (from
`refs.py --stats 6`). Linked abilities (607) are gorge's weakest group.

How each engine decides that a spell is affordable:

| Engine | Method | Simulates payment? | Exact? |
|---|---|---|---|
| gaussian | Hall over unit histograms, bounded exact layer for coupled sources | no | yes up to the bound, then proven when chosen |
| gorge | payment planner builds a witness; sacrificing witnesses replayed on a clone; filter fees tried by every split | yes, for side-cost witnesses | yes, at exponential cost on filter fees |
| Forge (AI) | `payManaCost` with `test=true` walks shards and picks one mana ability per shard | yes, greedy | no: greedy can miss a payment |
| XMage | `ManaOptions` enumerates every distinct total the sources can make; `canPayMinimumManaCost` compares | no | yes, but the option list grows with the product of source choices |
| phase.rs | clones the `GameState` and runs the production auto-tap payer | yes, one clone per probe | yes |

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|
| gorge | [`continueCast`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/cast_begin.go#L1073), [`PotentialPaymentPlans`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/potential_plan.go#L92), [`castWindowProbeUnits`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/cast_window.go#L289) | A cast step machine with a mode switch per alternative cost; offer (`legal.go`) and pay stages read shared helpers by convention | partial | 601: 15 follows, 5 partial, 5 unknown. 601.2g: window opens only when the pool is short, no manual mana, the probe tries every split of a filter fee. 601.2h: objects chosen after the mana window, autopay sources. 106.6: restricted mana was priced unrestricted (LOUD). 608.2b: protection read from the live source, not LKI. |
| Forge | [`PlaySpellAbility.playAbility`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/player/PlaySpellAbility.java#L581), [`CostPayment.payCost`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/cost/CostPayment.java#L136), [`ComputerUtilMana.payManaCost`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-ai/src/main/java/forge/ai/ComputerUtilMana.java#L598) | Charm modes and X chosen before the card moves to the stack ([L624](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/player/PlaySpellAbility.java#L624)); then targets, timing, and `payCost` over cost parts in an order the player picks; failure calls `rollbackAbility` | 601.2 partial; 601.2h correct | Modal choices precede the 601.2a move, so a spell's stack characteristics are absent while modes are chosen. Parts are paid one by one, each refundable. `HumanPlaySpellAbility`, named in the assignment, is now this class (its header keeps the old name). |
| XMage | [`PlayerImpl.cast`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/players/PlayerImpl.java#L1344), [`AbilityImpl.activate`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/AbilityImpl.java#L282), [`getManaAvailable`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/players/PlayerImpl.java#L3592), [`canPlay`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/players/PlayerImpl.java#L3787) | Bookmarks the whole state, moves the card to the stack, then X ([L359](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/AbilityImpl.java#L359)), modes ([L379](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/AbilityImpl.java#L379)), targets ([L432](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/AbilityImpl.java#L432)), mana ([L464](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/AbilityImpl.java#L464)), other costs ([L469](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/AbilityImpl.java#L469)); restores the bookmark on failure | 601.2 partial | X is announced before modes, against 601.2b's order, which matters for 601.4. Rollback is a whole-state restore, correct for CR 733 but a copy per cast. Affordability on a copy with cost modification applied, against an enumerated `ManaOptions`. |
| phase.rs | [`PendingCast`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/game_state.rs#L8823), [`can_pay_cost_after_auto_tap_with_probe`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/casting.rs#L23187), [`object_legs_have_joint_assignment`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/cost_payability.rs#L897) | A pending-cast record resumed through `WaitingFor`; affordability clones the state and runs the real payer; object cost legs solved by augmenting-path matching | 601.2 not established; affordability correct | The clone-and-pay probe is exact by construction and costs a full state clone per candidate. Joint object legs use bipartite matching over hash maps, the same problem our leg-subset Hall check solves without allocation. |

## What we take and what we avoid

- Take phase.rs's resumable pending-cast record and its joint matching of
  object cost legs; ours fits in the store and allocates nothing.
- Take XMage's "affordability without paying" and Forge's per-part payment
  order; avoid XMage's whole-state bookmark and its enumeration of totals.
- Avoid gorge's split between the offer walk and the pay stages: here offer,
  each stage and payment call the one feasibility function.
- Avoid Forge's greedy test payment: a greedy "no" hides legal casts.

## Scenarios

| Scenario | Proves |
|---|---|
| Two Plains and a Plains-or-Island dual pay `{W}{U}{1}`, but not `{U}{U}{1}` | 601.2g, 118.3, Hall test |
| Mana restricted to creature spells pays a creature but is not counted for an instant | 106.6, `cast_cand` |
| Delve cannot exile the card being cast | 601.2a, 601.2h |
| Kicker known before modes are offered; an unaffordable kicked mode is not offered | 601.4, 601.3a |
| Cost reduction of `{1}` on a spell with no generic part reduces nothing | 118.7a, 601.2f |
| Mana ability with a cost that sacrifices the only creature a spell also needs to sacrifice: cast not offered | 601.2h, object legs |
| Target becomes illegal before resolution; other target still affected | 608.2b |
| A source that left the battlefield deals damage using its LKI power | 608.2h |
| Copy of a permanent whose chosen colour was set: the copy reads no choice | 607.5a |
| Loyalty ability activated twice in a turn: second not offered | 606.3 |

## Epics and stories

| Item | Kind | Label | Done when |
|---|---|---|---|
| Cast and Activate frames | epic | area/cast | every 601 and 602 id has a passing scenario |
| `Cast` stages 0 to 8 with undo log | story | area/cast | 601.2a to 601.2i scenarios pass under `NoJournal` |
| `mana_potential` view with Hall test and zeta tables | story | area/mana | `verify` clean on 10,000 random boards; 900-op bound measured |
| Exact layer for coupled sources and object legs | story | area/mana | brute-force oracle agrees on 100,000 generated boards |
| `cast_cand` view and `legal` listing | story | area/cast | offered implies completable holds in every corpus game |
| Cost totals (118.7 reductions, alternatives, additional) | story | area/cost | 118 scenarios pass |
| Mana pool with restriction classes and riders | story | area/mana | 106.6 scenarios pass |
| `Resolve` frame, target recheck, LKI reads | story | area/resolve | 608 scenarios pass |
| Link records | story | area/resolve | 607 scenarios pass, including 607.5a |

## Open questions

1. Is a bound of 6 coupled sources per seat enough for Commander boards with
   many filter lands and rituals, or does the exact layer need a smarter
   search (dynamic programming over the 64-cell histogram)?
2. Should the seat choose the order of non-random cost parts (601.2h allows any
   order), or is a canonical order safe for every card in the corpus?
3. The `derived` buffer (spike lead decision: views beside the store, both
   copied on fork) grows by about 10 KB at four seats for these two views: is
   copying it cheaper than rebuilding `cast_cand` lazily after a fork?

## Glossary additions

- **cost plan**: the `Cast` frame's record of the chosen alternative cost, additional costs, X, pip splits and object legs; the input to the total cost.
- **mana unit**: one mana in a pool or one a source can make, with its type, restriction class and rider.
- **restriction class**: a small program-wide id for a CR 106.6 spending restriction; part of every mana unit.
- **coupled source**: a mana source whose units are not independent (one colour for k units, a mana cost, a side cost, a conditional output); needs the exact layer.
- **object leg**: one object cost part (sacrifice, discard, exile, tap untapped) with a filter and a count.
- **undo log**: the `Cast` frame's bounded list of inverse events since the proposal began, for CR 733 rollback.
- **link record**: a stored value (choice, note or exile set) keyed by an object and a link instance id (CR 607).
- **no dead end**: the rule that every option a `Cast` or `Activate` decision offers keeps a completion reachable.
- Event kinds used, by their names in [03](03-events-journal.md): `PushSpell`, `PushAbility`, `PopStack`, `CastCommitted`, `CastReversed` (CR 733 rollback), `AddMana`, `SpendMana`, `EmptyPool`, `Tap`, `ZoneMove`, `LoseLife`, `AddCounters`, `RemoveCounters`, `ChoiceMade`, `Tally` (activation counts), `FrameSet`. Proposed, not in 03: `LinkSet`, `LinkClear` (link records, facet `LINK`).
- Facets: `POOL`, `ACT_LOG` (activations this turn per ability), `CAST_TALLY` (spells cast this turn), `LINK`, `STACK`, `CONTROL`.

## Module map additions

None. Everything above sits in `control::cast`, `control::activate`,
`control::resolve`, `cost`, `mana`, `target`, `legal` and the two views.
