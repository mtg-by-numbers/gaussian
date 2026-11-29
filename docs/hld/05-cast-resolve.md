# Casting, activating and resolving (HLD to LLD)

Casting (CR 601.2a to 601.2i) is one `Cast` frame of nine resumable stages, and
activating (CR 602) is the same frame with a different first stage. Every
action a stage offers must leave a completion reachable, tested by one
combinatorial check over two views, `mana_potential` and `cast_cand`, never by
simulating a payment: Hall's condition over the 64 subsets of the six mana
types (the scope's 32 colour subsets plus colourless) costs about 900 integer
operations per check. An illegal proposal rolls back to the journal's undo
mark, the only rollback mechanism ([D6](00-decisions.md)). Resolution (CR 608)
is a `Resolve` frame that rechecks targets, then runs the routine's ops in
order. Terms: [glossary](../glossary.md).

## Rules designed here

| CR | Designed here | Rules doc |
|---|---|---|
| 600, 601.2a to 601.2i, 601.3 to 601.8 | `Cast` frame stages, the no-dead-end rule, rollback to the undo mark | [600-601-casting.md](../rules/600-601-casting.md) |
| 602, 605, 606 | `Activate` frame, mana abilities without the stack, loyalty | [602-activating.md](../rules/602-activating.md), [605-606-mana-loyalty-abilities.md](../rules/605-606-mana-loyalty-abilities.md) |
| 607 | linked-ability records | [607-linked-abilities.md](../rules/607-linked-abilities.md) |
| 608, 609, 610 | `Resolve` frame, target recheck, LKI reads, effects | [608-resolving.md](../rules/608-resolving.md), [609-610-effects.md](../rules/609-610-effects.md) |
| 106, 118 | mana pool, mana units, restrictions, cost parts, cost totals | [106-mana.md](../rules/106-mana.md), [118-costs.md](../rules/118-costs.md) |
| 701.2, 701.5, 701.18 | activate, cast and play as keyword actions | [701-moving-cards.md](../rules/701-moving-cards.md) |

## HLD

### Context

```mermaid
flowchart LR
  subgraph view[gx-view]
    CH[("chars, ce")]
    MP[("mana_potential:<br/>unit histograms")]
    CC[("cast_cand:<br/>verdicts")]
  end
  subgraph core[gx-core]
    LEG["legal"] --> PRI["Priority frame"]
    PRI -->|"cast, activate"| CAST["Cast or<br/>Activate frame"]
    CAST --> COST["cost: totals"]
    CAST --> MANA["mana: pay"]
    CAST --> TGT["target: legality"]
    CAST --> CHO["Choose frame"]
    CAST -->|committed| PRI
    PRI -->|all passed| RES["Resolve frame"]
    RES --> TGT
    RES --> EX["exec: ops"]
  end
  subgraph state[gx-state]
    EV[("events")]
    JR[("journal:<br/>undo mark")]
  end
  CH --> MP --> CC --> LEG
  CC --> CAST
  CAST -->|act| EV
  RES -->|act| EV
  CAST -->|"open, close"| JR
```

`legal` lists cast and activate actions from `cast_cand` only. The `Cast` frame
asks the same feasibility check after every choice, so the listing and the
procedure cannot disagree: they are one function over one view. The frame
opens the undo mark at 601.2a and closes it at `CastCommitted`.

### Flow

```mermaid
stateDiagram-v2
  [*] --> Propose: cast action
  Propose --> Announce: mark, PushSpell
  Announce --> Announce: next choice
  Announce --> Targets
  Targets --> Targets: next target
  Targets --> Divide: divides
  Targets --> Check
  Divide --> Check
  Check --> Rollback: illegal
  Rollback --> [*]: undo to mark
  Check --> Total: legal
  Total --> ManaWindow: mana part
  Total --> Pay
  ManaWindow --> ManaWindow: mana ability
  ManaWindow --> Pay: seat pays
  Pay --> Pay: next part
  Pay --> BecomeCast
  BecomeCast --> [*]: CastCommitted
```

`cast_cand` has already checked the 601.3 permission. The undo mark is opened
before `PushSpell` (601.2a), so rollback removes the spell from the stack too.
Announce walks modes, alternative and additional costs, X and hybrid splits
(601.2b); targets (601.2c) and division (601.2d) follow; Check is 601.2e and
601.6; Total locks the cost (601.2f); mana abilities run inline (605.3b); Pay
follows 601.2h's order; `CastCommitted` (601.2i) closes the mark, fires
triggers and gives the caster priority.

```mermaid
sequenceDiagram
  autonumber
  participant Seat
  participant Cast as Cast frame
  participant CC as cast_cand
  participant Mana as mana
  participant Jr as journal
  participant St as store
  Seat->>Cast: cast slot 41
  Cast->>Jr: open undo mark
  Cast->>St: PushSpell
  loop each 601.2b to 601.2d choice
    Cast->>CC: feasible options?
    CC-->>Cast: feasible set
    Cast-->>Seat: decision
    Seat->>Cast: option
  end
  Cast->>St: FrameSet locked total
  Seat->>Mana: activate mana ability
  Mana->>St: Tap, AddMana
  Seat->>Cast: pay
  Cast->>Mana: spend units
  Mana->>St: SpendMana, other parts
  Cast->>St: CastCommitted
  Cast->>Jr: close undo mark
```

Six participants exchange messages here, so a sequence is the right picture.
Each choice lists only options `cast_cand` proves completable. Spending checks
exact cover and restriction classes; non-mana and random cost parts follow
the mana part (601.2h).

### Decisions

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Cast procedure | One frame, stages 0 to 8 in the frame header's pc; each stage that needs a seat pushes `Choose` or returns a decision | Recursive calls with callbacks (Forge, XMage); a pending-cast record plus a waiting-for enum (phase.rs) | Resumable stages fit `step()`/`apply()` and fork; phase.rs's `PendingCast` shows the record works at scale, ours lives in the store as a 64-byte frame ([04](04-control-stack.md)). CR 601.2 |
| Affordability | Hall's condition over unit histograms in `mana_potential`, then an exact bounded search only for coupled sources | Simulate payment on a clone (phase.rs, gorge for side-cost witnesses); greedy test payment (Forge AI); enumerate every mana combination (XMage) | No fork, no emit, no allocation; exact for independent units. CR 118.3, 601.2g |
| Dead ends | An option is offered only if a completion stays feasible | Let the seat walk into an illegal proposal and roll back | CR 601.3a allows look-ahead; rollback becomes the rare path (601.6). gorge's partial rows on 601.2g and 601.5 come from offer and pay reading different code |
| Rollback | The journal's undo mark, opened at 601.2a and closed at `CastCommitted` ([D6](00-decisions.md)); no compensating events | A second undo log in the store; snapshot the whole state (XMage `bookmarkState`); hand-written per-cost refunds (Forge `refundPayment`) | One mechanism in every journal mode, `NoJournal` included; the events are already the only mutations. CR 733, 601.2e |
| Restricted mana | The restriction class is part of the mana unit, in the pool, in `mana_potential` and in payment | Price ignoring restrictions, check at spend (gorge's LOUD 106.6 gap) | One unit type for all three makes the gap impossible. CR 106.6 |
| Cost total | One `cost` routine computes base, additional, increases, reductions (118.7), locked at 601.2f into the cost plan | Recompute during payment | CR 601.2f locks it; CR 601.8 and 602.4 then hold for free |
| Mana abilities | `Activate` frame with the `no_stack` flag; resolves inside the frame; resets the pass counter when activated with priority ([D17](00-decisions.md)) | Put on the stack and resolve at once | CR 605.3b, 117.4; no priority, no `Resolve` frame |
| Linked abilities | Linked-ability records keyed by (ObjRef, link instance id), written by `LinkSet` and `LinkClear` | One chosen value per object (gorge) | gorge's 607 partial and deviates rows all come from per-object storage. CR 607.1, 607.5 |

## LLD

### Data

The `Cast` frame follows [04](04-control-stack.md)'s frame scheme: an 8-byte
frame header, then its payload inline. `Activate` uses the same layout.

![Cast and Activate frame, 64 bytes](img/05-cast-frame.svg)

![Cost plan, 32 bytes](img/05-cost-plan.svg)

![Pip vector, 12 bytes](img/05-pip-vector.svg)

The store holds one mana pool per seat and the linked-ability records.

![Mana pool, 64 bytes](img/05-mana-pool.svg)

![Linked-ability record, 8 bytes](img/05-linked-ability-record.svg)

`derived` holds the two views. `mana_potential` keeps an 8-byte header and
four histograms of 64 `u16` cells per seat (520 bytes), indexed by the six-bit
producible-type mask, one histogram per restriction class, plus a 4-byte
source entry per slot so a tapped land removes exactly what it added.

![mana_potential seat header, 8 bytes](img/05-mana-potential.svg)

![mana_potential source entry, 4 bytes](img/05-mana-source.svg)

![cast_cand entry, 32 bytes](img/05-cast-cand.svg)

| Record | Lives in | Bytes | Count at 4 seats | Count at 8 seats |
|---|---|---:|---:|---:|
| `Cast` or `Activate` frame | store, control stack | 64 | at most 4 nested | same |
| mana pool | store, seat record | 64 | 4 | 8 |
| linked-ability record | store | 8 | 128 | 256 |
| `mana_potential` seat entry | `derived` | 520 | 4 | 8 |
| `mana_potential` source entry | `derived` | 4 | S = 512 | S = 1,024 |
| `cast_cand` entry | `derived` | 32 | 256 | 512 |

[01](01-store-identity-zones.md) carries these into the byte ledger. A pool
cell is `u16` and a histogram cell `u16`, so a pool or a seat's sources past
65,535 units of one type and class is a capacity stall, counted.

### Algorithms

**Payable (Hall over mana types).** A cost's pips each accept a set of the six
types (a `{W}` pip accepts {W}, `{W/U}` accepts {W, U}, `{C}` accepts {C},
generic accepts all six). A unit from source mask `m` can pay a pip with
accept set `a` when `m & a != 0`.

```text
payable(cost, seat, admitted_classes):
  H = sum of hist[r] for r in admitted_classes                     # 64 entries
  H[{t}] += pool[t][r] for each type t and admitted class r         # pool units, from the store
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
Cost: about 900 additions and comparisons, no branch on the board size; the
zeta tables are 2 x 64 cells in `Scratch` ([D2](00-decisions.md)).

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
demand must not exceed the popcount of the union of their S-bit candidate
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

**Rollback (CR 733, 601.2e).** At 601.2a the frame asks the journal for an
undo mark and stores it in `mark`; every event since then sits in the
journal's fixed mark buffer in every mode ([03](03-events-journal.md)).
An illegal proposal undoes those events newest first, then truncates the
control stack to the `Cast` frame's `below` ([04](04-control-stack.md)).
`CastCommitted` closes the mark. A mark buffer overflow is a capacity stall,
counted and visible to the gate, never a fork ([D6](00-decisions.md)).

### Read-sets and write-sets

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| `mana_potential` source entry | `ZONE`, `CONTROLLER`, `TAPPED`, `CHARS_ABILITIES`, `CHARS_TYPES`, `COUNTERS` (for counted output), `CONTROL_SINCE` (summoning sickness) | none (view) |
| `cast_cand` entry | `ZONE`, `CHARS_*` of the candidate, `TURN`, `STACK`, `TALLY`, `CE` cost statics, `POOL`, its seat's `mana_potential` generation | none (view) |
| `Cast` stage 0 (601.2a) | `ZONE` | through `PushSpell`: `ZONE`, `INCARNATION`, `STACK`; `CONTROL` |
| stages 1 to 3 (601.2b to d) | `chars`, `cast_cand` | `CONTROL` (frame bytes) |
| stage 5 total (601.2f) | `CE` cost statics, `chars` | `CONTROL` |
| mana ability (605) | as its routine | `TAPPED`, `POOL`, others per cost |
| stage 7 pay (601.2h) | `POOL`, leg candidates | `POOL`, `TAPPED`, `ZONE`, `LIFE`, `COUNTERS` |
| stage 8 cast (601.2i) | `CE` "as cast" effects | through `CastCommitted`: `CAST_TALLY` |
| `Resolve` | targets' `ZONE`, `CHARS_*`, LKI | per op |
| linked-ability records | `LINK` | `LINK` (through `LinkSet`, `LinkClear`) |

### Incremental behaviour

```mermaid
stateDiagram-v2
  [*] --> Fresh
  Fresh --> SourceDirty: source facet dirty
  Fresh --> PoolDirty: POOL dirty
  SourceDirty --> Fresh: rebuild one source
  PoolDirty --> CandStale: seat generation bumped
  Fresh --> CandStale: seat generation bumped
  CandStale --> Fresh: retest seat entries
```

A source is dirty when its `TAPPED`, `ZONE`, `CONTROLLER`, `CHARS_ABILITIES`
or `COUNTERS` facet is: its 4-byte entry is rebuilt and one histogram cell
moves, one decrement for a tapped land. The pool is read from the store at
test time, so `AddMana`, `SpendMana` and `EmptyPool` only bump the seat's
generation. `cast_cand` entries of other seats keep their verdicts; a cost
static entering (a `CE` write) dirties the entries its filter's signature mask
may affect.

### Cost and allocation

A typical priority decision at four seats with a 7-card hand and 8 permanents
re-tests the active seat's 10 to 20 `cast_cand` entries after a land tap, 900
operations each, about 18,000 operations. The yardstick to compare it with is
a rules-only dirac transition, still to be re-measured ([D18](00-decisions.md)).
A `Cast` stage costs one feasibility test per offered option. Allocations:
none; every record above is fixed-size in the store, `derived` or `Scratch`.
Fork copies `derived` with the views ([D17](00-decisions.md)); a lazy rebuild
of `cast_cand` after a fork is measured at G0.

### Invariants and verify

- `verify` rebuilds `mana_potential` and `cast_cand` from nothing and compares.
- Offered implies completable: in test builds every `Cast` decision runs the
  exact search on each offered option and fails if one cannot complete.
- `yes` in `cast_cand` implies the `Cast` frame reaches stage 8 for some choices;
  `no` implies it cannot. `maybe` must be resolved before listing at most 1 in
  64 entries in the corpus scenarios, or the bench flags it.
- A pool unit's restriction class is never dropped between `AddMana`, the
  histogram and `SpendMana`.
- After a rollback the store bytes equal those at the mark, and no event of
  the attempt remains in any journal.

### Failure modes

| Case | CR | Handling |
|---|---|---|
| A mana ability's trigger or a replacement makes the proposal illegal mid-cast | 601.6, 733 | rollback to the undo mark; the mana from the activated mana abilities goes with it |
| Mark buffer overflows during a long cast | 733 | capacity stall ([D6](00-decisions.md)), counted, never a fork |
| Coupled sources above the bound | 601.2g | `maybe` verdict; exact search when chosen; listed but proven before the decision is returned |
| Mana of an undefined type | 106.5 | `AddMana` with an empty type adds nothing |
| Spell whose cost is unpayable | 118.6 | `cast_cand` verdict no unless an alternative cost applies |
| Target became illegal between 601.2c and 601.2e | 601.2e | stage 4 rechecks; rollback |

## How the reference engines do it

gorge coverage statuses for CR 601, 602, 605 to 608 (`refs.py --stats 6`):

| Group | follows | partial | unknown |
|---|---:|---:|---:|
| 601 | 15 | 5 | 5 |
| 602 | 14 | 0 | 3 |
| 605 | 10 | 2 | 0 |
| 606 | 3 | 0 | 0 |
| 607 | 4 | 8 | 11 |
| 608 | 19 | 3 | 0 |

```mermaid
xychart-beta
  title "gorge ids followed, share of group (percent)"
  x-axis ["601", "602", "605", "606", "607", "608"]
  y-axis "percent" 0 --> 100
  bar [60, 82, 83, 100, 17, 86]
```

Linked abilities (607) are gorge's weakest group: 4 of 23 ids follow.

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
| `Cast` stages 0 to 8 with the undo mark | story | area/cast | 601.2a to 601.2i scenarios pass under `NoJournal` |
| `mana_potential` view with Hall test and zeta tables | story | area/mana | `verify` clean on 10,000 random boards; 900-op bound measured |
| Exact layer for coupled sources and object legs | story | area/mana | brute-force oracle agrees on 100,000 generated boards |
| `cast_cand` view and `legal` listing | story | area/cast | offered implies completable holds in every corpus game |
| Cost totals (118.7 reductions, alternatives, additional) | story | area/cost | 118 scenarios pass |
| Mana pool with restriction classes and riders | story | area/mana | 106.6 scenarios pass |
| `Resolve` frame, target recheck, LKI reads | story | area/resolve | 608 scenarios pass |
| Linked-ability records | story | area/resolve | 607 scenarios pass, including 607.5a |

## Open questions

1. Is a bound of 6 coupled sources per seat enough for Commander boards with
   many filter lands and rituals, or does the exact layer need a smarter
   search (dynamic programming over the 64-cell histogram)?
2. Should the seat choose the order of non-random cost parts (601.2h allows any
   order), or is a canonical order safe for every card in the corpus?

## Glossary additions

- **cost plan**: the `Cast` frame's record of the chosen alternative cost, additional costs, X, pip splits and object legs; after 601.2f its pips are the locked total.
- **pip vector**: a cost's mana symbols as counts: one per type, generic, and two-colour hybrid pairs.
- **mana unit**: one mana in a pool or one a source can make, with its type, restriction class and rider.
- **restriction class**: a small program-wide id for a CR 106.6 spending restriction; part of every mana unit.
- **coupled source**: a mana source whose units are not independent (one colour for k units, a mana cost, a side cost, a conditional output); needs the exact layer.
- **object leg**: one object cost part (sacrifice, discard, exile, tap untapped) with a filter and a count.
- **linked-ability record**: a stored value (choice, note or exile set) keyed by an object and a link instance id (CR 607), written by `LinkSet` and cleared by `LinkClear`.
- **no dead end**: the rule that every option a `Cast` or `Activate` decision offers keeps a completion reachable.
- Removed: **undo log** (the journal's undo mark replaces it, [D6](00-decisions.md)); **link record** (now linked-ability record, [D13](00-decisions.md)).
- Event kinds used, by their names in [03](03-events-journal.md) and [D5](00-decisions.md): `PushSpell`, `PushAbility`, `PopStack`, `CastCommitted`, `AddMana`, `SpendMana`, `EmptyPool`, `Tap`, `ZoneMove`, `LoseLife`, `AddCounters`, `RemoveCounters`, `ChoiceMade`, `Tally` (activation counts), `FrameSet`, `LinkSet`, `LinkClear`.
- Facets: `POOL`, `TALLY` (activations this turn per ability), `CAST_TALLY` (spells cast this turn), `LINK`, `STACK`, `TURN`, `CONTROL`.

## Module map additions

None. Everything above sits in `control::cast`, `control::activate`,
`control::resolve`, `cost`, `mana`, `target`, `legal` and the two views.
