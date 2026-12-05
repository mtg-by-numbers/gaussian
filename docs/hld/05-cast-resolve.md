# Casting, activating and resolving

Casting and activating are one resumable frame of nine stages, and resolving is a second frame that rechecks targets and runs the routine. A legal-completion check over two views replaces any payment simulation.

<div class="stats"><div class="stat"><span class="stat-q">Cast stages</span><span class="stat-v">9</span><span class="stat-u">CR 601.2a to 601.2i</span></div><div class="stat"><span class="stat-q">Payability check</span><span class="stat-v">1</span><span class="stat-u">exact matching over the seat's supply</span></div><div class="stat"><span class="stat-q">Views across decisions</span><span class="stat-v">2</span><span class="stat-u">cached supply, listing memo</span></div><div class="stat"><span class="stat-q">Growth of derived</span><span class="stat-v">0</span><span class="stat-u">bytes: reserved regions only</span></div></div>

Casting (CR 601.2a to 601.2i) is one `Cast` frame of nine resumable stages, and
activating (CR 602) is the same frame with a different first stage. Every action
a stage offers must leave a completion reachable, tested by one exact matching
of the cost's pips against the seat's supply (`mana::pays`: the pool's cells,
flexible buckets and multi-unit buckets), never by simulating a payment. Two
views carry the work across decisions: `mana_potential` caches each seat's
supply, and `cast_cand` keeps each seat's last priority listing, both keyed by
facet generations ("Incremental behaviour"). An illegal proposal rolls back to
the journal's undo mark, the only rollback mechanism ([D6](00-decisions.md)).

Resolution (CR 608) is a `Resolve` frame that rechecks targets, then runs the
routine's ops in order. Terms: [glossary](../glossary.md).

## Rules designed here

<details>
<summary>Full numbers: rules designed here, 6 rows</summary>

| CR | Designed here | Rules doc |
|---|---|---|
| 600, 601.2a to 601.2i, 601.3 to 601.8 | `Cast` frame stages, the no-dead-end rule, rollback to the undo mark | [600-601-casting.md](../rules/600-601-casting.md) |
| 602, 605, 606 | `Activate` frame, mana abilities without the stack, loyalty | [602-activating.md](../rules/602-activating.md), [605-606-mana-loyalty-abilities.md](../rules/605-606-mana-loyalty-abilities.md) |
| 607 | linked-ability records | [607-linked-abilities.md](../rules/607-linked-abilities.md) |
| 608, 609, 610 | `Resolve` frame, target recheck, LKI reads, effects | [608-resolving.md](../rules/608-resolving.md), [609-610-effects.md](../rules/609-610-effects.md) |
| 106, 118 | mana pool, mana units, restrictions, cost parts, cost totals | [106-mana.md](../rules/106-mana.md), [118-costs.md](../rules/118-costs.md) |
| 701.2, 701.5, 701.18 | activate, cast and play as keyword actions | [701-moving-cards.md](../rules/701-moving-cards.md) |

</details>

## HLD

### Context

```mermaid
flowchart LR
  subgraph view[gx-view]
    CH[("chars, ce")]
    MP[("mana_potential:<br/>Supply per seat")]
    CC[("cast_cand:<br/>listing memo")]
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

`legal`'s priority listing reads a seat's casts and activations from its
`cast_cand` memo while the memo's key holds, and lists them from nothing (and
stores them) otherwise. The listing and the `Cast` frame ask one feasibility
function (`afford::pays` over `mana::pays`), so they cannot disagree. On the plain path (no cost modifiers, flexible pips, command-zone commander or {X}) the listing tests the pay before the target search, once the seat's potential is filled; the answer is the same conjunction in the other order. The frame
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
  Total --> Costs: stage 9
  Costs --> Costs: next tap
  Costs --> ManaWindow: mana part
  Total --> ManaWindow: no tap part
  ManaWindow --> ManaWindow: mana ability
  ManaWindow --> Pay: seat pays
  Pay --> Pay: next part
  Pay --> BecomeCast
  BecomeCast --> [*]: CastCommitted
```

The priority listing has already checked the 601.3 permission. The undo mark is opened
before `PushSpell` (601.2a), so rollback removes the spell from the stack too.
Announce walks kickers, gift, modes, alternative and additional costs, X and
hybrid splits (601.2b); targets (601.2c) and division (601.2d) follow; Check
is 601.2e and 601.6; Total locks the cost (601.2f); the cost stage's tap part
(stage 9) pays an alternative cost's non-mana parts; mana abilities run inline
(605.3b); Pay follows 601.2h's order; `CastCommitted` (601.2i) closes the mark,
fires triggers and gives the caster priority.

Gift (CR 702.174a) is an optional additional cost announced after the kickers
and before modes and X: `cast::gift` asks the caster to promise a gift to one
opponent still in the game, and writes the promise as the `gift` and `ref_seat`
facts on the stack object under the cast's undo mark (D-ARCH1), so a rollback
takes both back and the carry keeps them on the permanent. A target marked
`Target::gift_only` is listed and asked only once that `gift` bit is set
(CR 702.174m): a declined promise ends the target list at the first gift-only
slot, and a gift-only slot after any other target is a program error at the
cast.

**Alternative cost** (CR 601.2b, 118.9). A face whose
`gx_prog::casting::Casting` has `flag::ALTERNATIVE` lets its controller pay the
record's `pips` and `alt` leg instead of the printed mana cost. `cast::origin`
asks first, before the kickers, gift, modes and X: one `Choose` of 0 (the
printed cost) or 1 (the alternative), written as the frame's `flag::ALT` under
the cast's undo mark. Stage `TOTAL` then locks the record's `pips` through
`origin::base` (CR 118.9, so every later cost modifier works on the
replacement), and stage `COSTS` pays the record's `alt` leg: a
`leg::TAP_UNTAPPED` leg offers one `Choose` per pick among the untapped
permanents the caster controls that pass its filter, emits each `Tap` at once
in the cast's undo mark (CR 601.2h), and abandons the cast when fewer
candidates remain than picks are owed (CR 118.6). A cast that did not take the
alternative pays one `flags` test, and a face with no such record one more.
Stage `COMMIT` writes `facts::id::ALT_COST` (the record's ordinal + 1) on the
stack object; `facts::CARRY_MASK` keeps it on the resolved permanent. The
listing still offers one way to cast the card: a caster able to pay only the
alternative is not handled.

```mermaid
sequenceDiagram
  autonumber
  participant Seat
  participant Cast as Cast frame
  participant CC as feasibility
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
Each choice lists only options the feasibility function proves completable. Spending checks
exact cover and restriction classes; non-mana and random cost parts follow
the mana part (601.2h).

### Decisions

<details>
<summary>Full numbers: decisions, 14 rows</summary>

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Cast procedure | One frame, stages 0 to 9 in the frame header's pc; each stage that needs a seat pushes `Choose` or returns a decision | Recursive calls with callbacks (Forge, XMage); a pending-cast record plus a waiting-for enum (phase.rs) | Resumable stages fit `step()`/`apply()` and fork; phase.rs's `PendingCast` shows the record works at scale, ours lives in the store as a 64-byte frame ([04](04-control-stack.md)). CR 601.2 |
| Affordability | One exact matching of pips against the seat's `Supply` (cells, flexible buckets, multi-unit buckets), the `Supply` cached per seat in `mana_potential`; Hall's condition over unit histograms was the first design and is dropped (D-IL2), since flexible and multi-unit sources are not independent histogram cells | Simulate payment on a clone (phase.rs, gorge for side-cost witnesses); greedy test payment (Forge AI); enumerate every mana combination (XMage) | No fork, no emit, no allocation; exact for every unit the walk records. CR 118.3, 601.2g |
| Legality across decisions | A per-seat listing memo (`cast_cand`) and a per-seat `Supply` (`mana_potential`), each keyed by the sum of facet generations and one timing bit, rebuilt whole on a miss | Per-candidate verdicts re-tested by dirty source (the first design: 32-byte entries with a verdict and a timing column); no cache | Exact by construction: the key covers every facet the listing may read; no dirty bit held, so the refresh rows pay nothing; fits the reserved bytes (D-IL1). CR 117.3, 601.2, 602.2 |
| Dead ends | An option is offered only if a completion stays feasible | Let the seat walk into an illegal proposal and roll back | CR 601.3a allows look-ahead; rollback becomes the rare path (601.6). gorge's partial rows on 601.2g and 601.5 come from offer and pay reading different code |
| Rollback | The journal's undo mark, opened at 601.2a and closed at `CastCommitted` ([D6](00-decisions.md)); no compensating events | A second undo log in the store; snapshot the whole state (XMage `bookmarkState`); hand-written per-cost refunds (Forge `refundPayment`) | One mechanism in every journal mode, `NoJournal` included; the events are already the only mutations. CR 734, 601.2e |
| Restricted mana | A mana unit is (type, attributes, restriction class) in the pool, in `mana_potential` and in payment; up to 255 restriction classes per program (63 card-type pairs, 64 spell subtypes) and 12 distinct unit keys per seat at once, a capacity stall beyond | Price ignoring restrictions, check at spend (gorge's LOUD 106.6 gap); 4 classes per program | One unit type for all three makes the gap impossible; a Commander board holds a handful of restricted sources at once, the program holds many. CR 106.6 |
| Snow and per-pip restrictions | Two unit attributes: snow (pays `{S}`) and pays-generic (clear for mana that can't be spent on generic costs); the matching takes them as unit attributes | A seventh and eighth mana type (4,096-cell zeta); check at spend | Snow is not a type (107.4h) and the restriction is per pip, not per spell, so both are attributes of the unit; six reserved attribute bits leave room (D23). CR 107.4h, 106.6 |
| Coupled non-mana costs | Life-costed mana abilities, convoke and improvise candidates that are also mana sources or leg candidates join the bounded exact search with a life budget | Price convoke as extra mana; ignore the life total until payment | One object pays one tap, and life paid by every leg together is bounded by the life total (119.4). CR 119.4, 702.51a, 702.126a |
| Target-dependent costs | The listing prices the cheapest outcome over the target-condition counts reachable from legal candidates; each 601.2c target option is offered only if that outcome stays payable after it | Lock the cost before targets; reject the cast when the full cost is unaffordable | 601.2f follows 601.2c, so the reduction is real at lock time; pricing reachable outcomes gives no false "no" and no dead end. CR 601.2c, 601.2f |
| Irreversible mana abilities | Rollback undoes to the mark, then re-emits the kept span: mana abilities that moved a card to or out of a library (not to the stack; since the 2026-11-06 pin only through another object's replacement effect, because 605.1a makes an ability whose own cost or effect does so a stack ability), shuffled or revealed a library, and every earlier mana ability of the cast when a kept one paid a mana cost | Undo everything; forbid such abilities mid-cast | CR 734.1 forbids reversing exactly those; keeping a reversible mana ability is always allowed, which makes the earlier-ability closure legal without tracking which unit paid what |
| Cost total | One `cost` routine computes base, additional, increases, reductions (118.7), locked at 601.2f into the cost plan | Recompute during payment | CR 601.2f locks it; CR 601.8 and 602.4 then hold for free |
| Automatic payment | A game option chosen at setup and kept in the store; one deterministic canonical rule over mechanical sources (fewest creatures, fewest sources, lowest ascending slots, with bounded greedy fallback), activated through the window's own path in slot order; the window is posed whenever the rule does not pay | Always pay automatically; a policy outside the engine answering the window | Search and simulation want explicit payment where it matters and none where it does not; going through `activate::begin` keeps the events of the explicit path, and the fallback keeps every non-mechanical choice the seat's. CR 601.2g, 601.2h, 605.3a |
| Mana abilities | `Activate` frame with the `no_stack` flag; resolves inside the frame; resets the pass counter when activated with priority ([D17](00-decisions.md)); one with a cost part past mana and `{T}` (life, a sacrifice, a discard) also carries `marked` and pays under an undo mark, closed once its effect runs, so a part that fails after `{T}` or another part rolls the whole activation back (REVIEW-main-f7b03ba F6, 734.1) | Put on the stack and resolve at once | CR 605.3b, 117.4; no priority, no `Resolve` frame |
| Linked abilities | Linked-ability records keyed by (ObjRef, link instance id), written by `LinkSet` and `LinkClear` | One chosen value per object (gorge) | gorge's 607 partial and deviates rows all come from per-object storage. CR 607.1, 607.5 |

</details>

## LLD

### Data

The `Cast` frame follows [04](04-control-stack.md)'s frame scheme: an 8-byte
frame header, then its payload inline. `Activate` uses the same layout.

![Cast and Activate frame, 64 bytes](img/05-cast-frame.svg)

![Cost plan, 32 bytes](img/05-cost-plan.svg)

![Pip vector, 14 bytes](img/05-pip-vector.svg)

<a id="linked-ability-record"></a>The store holds one mana pool per seat and
the linked-ability records: S/2 rows, shared with the engine's own marks
(exert, Ring level, unearth, echo, chosen type and colour, and the per-turn
class), whose ids come from `gx-core::marks` and never from a grep (D-ARCH1).

![Mana pool, 64 bytes](img/05-mana-pool.svg)

![Linked-ability record, 8 bytes](img/05-linked-ability-record.svg)

`derived` holds the two views. Only abilities with the compile-time
mana-ability bit (605.1a) are sources in a seat's `Supply` and are offered in
the `Cast` stage 6 mana window and by `PAY_COST`. An ability that adds mana but
whose own cost or effect moves a library card has no bit: it is an ordinary
activated ability, listed by `legal` only with priority, and it uses the stack.

An `Activate` frame also has stage 9, the same window (`control::pay`;
the stage numbers are 0 propose, 2 targets, 5 total, 9 mana window, 7 pay, 6
costs, 8 commit). The window lists the caster's mana abilities, then `DONE` (operand 0,
pay now) once the pool pays the locked total. A caster can spend mana the
total needed (a filter that turns `{R}` into `{G}`): when neither the pool nor
the abilities it could still activate (the listing's potential) can pay, the
window lists `DONE` with operand 1, *abandon*, instead; payment fails and the
cast rolls back to its mark (601.2h, 734.1). The
potential is computed only when the pool alone cannot pay, so a window that
pays costs nothing more.

#### Activation sets

Built first. The listing walks no permanent it does
not have to. The first 3 x N x (S/8 + 8) + 3 x S bytes of the `mana_potential`
region (`act_sets::bytes`; the cached `Supply` entries follow them) hold three
slot sets per seat with their word masks, then three **ability mask** bytes per
slot:

- the **activators**: a battlefield permanent that `chars` says the seat
  controls in layer 2, that has not lost all abilities, and whose face has an
  activated ability (CR 602.1, 613.1b, 613.1f);
- the **mana sources** among them (CR 605.1a);
- the activators with a **non-mana** ability.

A slot's three mask bytes say which of its abilities (by index) are not mana
abilities, which are mana abilities, and which have `{T}` in the cost (CR
107.5); all three are zero for a slot in no set. `sba_cand`'s refresh keeps the
sets and masks, re-testing the slots whose zone, incarnation, controller, base
characteristics or `chars` entry moved, and rebuilding every slot on a full
refresh, so rollback and fork restore them with the view. `activate::list`,
`potential` and the autopay pick visit the members of the set for their class
only. Phasing (CR 702.26b) is a store bit and is tested at the read, as is
tapped state: a tapped permanent loses the abilities whose cost has `{T}`
(CR 602.5a). So the listing drops abilities by mask before `ready` runs, and
decodes only those that remain; `ready` then decides each of them (timing,
targets, costs, mana). No byte is added to the ledger.

**Abilities that work from a hand** (CR 113.6b, 702.29a) are not in these sets:
a card in a hand is no activator, and the sets are of battlefield permanents.
The program names them instead: `Program::has_hand_abilities` is one bool per
listing for a program with none, and `hand_abilities(card, face)` is a bit per
ability index of the card's printed face. `activate::list` then walks the seat's
hand segment once, in slot order, and asks `ready` of each ability a mask names
(the listing's one potential serves them all); `may_activate` admits the card
only in the activating seat's own hand. The `Activate` frame runs unchanged
(602.2): its cost stage pays the discard of the card itself like any chosen
card, and the ability resolves from the stack apart from its source (113.7a).

```mermaid
flowchart LR
  P["Program::has_hand_abilities"] -->|false: one bool| N["no hand walk"]
  P -->|true| W["walk the seat's hand segment"]
  W --> M["hand_abilities(card, face): mask"]
  M --> R{"ready: pool or potential pays, cost parts payable"}
  R -->|yes| L["class ACTIVATE code in the list"]:::key
  L --> F["Activate frame: propose, total, window, pay, costs, commit"]
```

A battlefield permanent that carries the same ability decodes it in its
activator masks but never pays it: `ready_in` offers an ability only from the
zone its row names (a hand ability from a hand, any other from the
battlefield). A card in a hand has no copy value, so a copy effect elsewhere in
the game does not hide its hand abilities (`ability_of` reads its own card and
face). The discard that pays a cycling cost is marked with the cycled flag
(`emit::CYCLED`, `ZoneMove` flags bit 2 under cause `Discard`, CR 702.29c), and
the hand's codes merge into the battlefield's by slot (`legal::Held`).

`mana_potential` keeps, past the activation sets, one 368-byte entry per seat:
the key it was built under and the seat's `Supply`. `cast_cand` keeps one
2,560-byte memo per seat: the key, three segment counts and up to 636 action
codes. "Incremental behaviour" gives the byte layout and the keys.

<details>
<summary>Full numbers: records, 5 rows</summary>

| Record | Lives in | Bytes | Count at 4 seats | Count at 8 seats |
|---|---|---:|---:|---:|
| `Cast` or `Activate` frame | store, control stack | 64 | at most 4 nested | same |
| mana pool | store, seat record | 64 | 4 | 8 |
| linked-ability record | store | 8 | S/2 | S/2 |
| `mana_potential` seat `Supply` entry | `derived` | 368 | 4 | 8 |
| `cast_cand` seat memo | `derived` | 2,560 | 4 | 8 |

</details>

[01](01-store-identity-zones.md) carries these into the byte ledger: both
views sit inside the regions it already lists. A pool cell counts `u16`, so a
pool past 65,535 units of one key is a capacity stall, counted, as is a 13th
distinct unit in one pool.

### Algorithms

**Mana units.** A mana unit is a type (W, U, B, R, G, C), an attribute set
and a restriction class. Attributes are per-pip limits: `snow` (made by a
snow source, so it can pay `{S}`, CR 107.4h, 106.3) and `generic` (it may pay
generic pips; clear for mana that "can't be spent to pay generic mana
costs"). Six attribute bits stay reserved. A restriction class is a
program-wide id for a per-spell limit ("spend only on creature spells", CR
106.6): a cost admits a class when the thing being paid matches the class's
filter. The unit's key, (class, attributes), travels unchanged through
`AddMana`, the pool cell, the seat's `Supply` and `SpendMana`.

**Payable (one exact matching).** A cost's pips fall into three kinds. A
coloured pip accepts a set of the six types (`{W}` accepts {W}, `{W/U}` accepts
{W, U}, `{C}` accepts {C}); a generic pip accepts any unit with `generic`; a
snow pip accepts any unit with `snow`.

- `mana::plan` (`crates/gx-core/src/mana.rs:450`) matches the pips to the
  pool's twelve cells; `mana::pays` (`mana.rs:560`) to a whole `Supply`: the
  cells, then each flexible bucket as a node whose capacity is its unit count,
  by augmenting paths, and the multi-unit buckets by enumerating each bucket's
  split. A restricted unit pays only when the cost admits its class (CR 106.6).
- Two-colour hybrid with a generic half (`{2/W}`) and Phyrexian pips are split
  at 601.2b (CR 118.13a), so by payment every pip has a fixed kind; the listing
  tries each split class, at most 3 per pip kind.
- A payment spends a unit admitted under a restriction class before an
  unrestricted unit of the same type, because the restricted unit can pay fewer
  later costs (CR 106.6).
- The first design tested Hall's condition over histograms of the 64 type
  subsets; it cannot hold a flexible or multi-unit source exactly and is
  dropped (D-IL2). The `Scratch` zeta tables it used are unused.

#### Mana potential

A seat's `Supply` is built by one walk, `gx-core::control::activate::potential`,
and tested by one exact matching, `gx-core::mana::{plan, plan_flex, owed}`; the
`mana_potential` view caches the walk's result per seat ("Incremental
behaviour"):

```mermaid
flowchart LR
  S["each ready source:<br/>cost-free mana abilities"] --> K{"how many?"}
  K -->|one| F["fixed units<br/>into the cells"]
  K -->|"several, one unit each"| X["bucketed flexible unit<br/>(key, type mask) + count"]
  K -->|"multi-unit / unequal / mixed-class"| U["counted multi-unit bucket<br/>mana::Multi (exact)"]
  K -->|"overflow / other"| A["first ability only<br/>mana_approx + 1"]
  F & X & U --> M["exact matching:<br/>cells + flex + multi vs pips"]
```

A tapped source's `{T}` abilities are skipped on one status read before any decode (`activate::mana_mask`), by the potential and by automatic payment alike.

An activation's `lost` set holds two slot sets: the sources whose mana ability sacrificing them leaves a chosen cost leg short, and the sources whose `{T}` leaves a tap leg short (CR 602.2b, 601.2h). A source in the first set is barred only if its ability sacrifices it; one in the second is barred if its ability taps it, so a source a tap leg needs does not also pay the mana.

- **A sacrifice of its own source counts.** A mana ability whose only cost
  past `{T}` is sacrificing its source counts one unit in the potential and
  is activated by the window like any other (CR 605.3a, 601.2g; the
  sacrifice is part of its cost, 602.2b); one that sacrifices another
  object is a choice inside payment and stays out. The flexible-mana
  flag counts cost-free abilities only, so it can be false while a
  sacrificing source has one ability per colour; such a source (its first
  ready ability has a sacrifice leg) is read as alternatives all the same,
  one flexible unit, so it pays a coloured pip and not only a generic one.
- **Payment agrees with the listing.** The window lists a sacrificing
  mana ability, and automatic payment activates one, only when the pool,
  what that ability adds and every other source's potential still pay the
  locked total, so a flexible gem offers the colours that pay and no other
  (`activate::sacrifice`). Automatic payment tries it last, after the
  mechanical sources cannot pay: a seat whose lands pay keeps the artifact.
- **A choice is several abilities.** "Add one mana of any one of these
  types" compiles to one mana ability per type, W U B R G then C order,
  each with the source ability's cost and the 605.1a bit (CR 106.1,
  605.1a); choosing the ability chooses the type, so there is no choice op
  and no decision kind. Only a mana ability splits: a choice in an ability
  that is not one (a target, a library move) is refused `engine:mana choice
  outside an ability` until a run-time choice op exists. A split ability's
  token and effect tables are repeated on each of its rows, and a keyword
  row (equip, fortify) has empty ones, so the tables stay row-aligned. A
  choice of types prints no mana symbol, so it adds nothing to colour
  identity (CR 903.4); named mana and equip and fortify costs do. A face
  holds at most 8 abilities; more is refused `engine:ability count`.
- **A chosen colour is read where the mana is added.** "Add one mana of the
  chosen colour" (CR 607.2, 106.1) is one `ADD_MANA` word whose type nibble
  is the reserved `mana::CHOSEN`, never stored in a pool: the potential
  resolves it to the colour the source chose as it entered when it builds
  that source's units, and `ADD_MANA` resolves it when the op runs, so the
  unit is blue for a permanent that chose blue and pays a `{U}` pip. A
  source with no mark — the choice never made, or a permanent that left the
  game (400.7) — resolves to no word and adds nothing (106.5), as mana of no
  type does.
- **Flexible units (bucketed).** A source whose two or more cost-free ready mana
  abilities each add one unit of the same restriction key (class and
  attributes) is one flexible unit with a type mask of the types it adds; a
  source with a single such ability adds fixed units as before. Identical
  `(key, mask)` units merge into one counted bucket (up to `u8::MAX` units per
  bucket), and `mana::FLEX` (a stack array, no allocation) bounds distinct
  `(key, mask)` buckets per seat. A source overflowing `mana::FLEX` distinct
  buckets or `u8::MAX` units in one bucket counts its first ability only and
  adds one to `env.mana_approx` (reported, never a stall: that mana is truly
  there, so no listed cast is unpayable, but a payable one may go unlisted).
  One-unit sources admitted under several restriction classes (CR 106.6) land
  in `mana::Multi` below when their distinct keys fit `mana::ALTS` (exact for
  one tap), and otherwise fall back to one flexible bucket per restriction key.
- **A branched ability yields the arm its predicate proves.** `if / else`
  inside a mana ability (CR 608.2c) is one routine with a `JUMP_IF` over the
  `else` arm and a `JUMP` past it, so an `ADD_MANA` in one arm is conditional
  (605.3a).
  `control::activate::potential::branch` sums the unconditional prefix and
  suffix plus the per-key minimum of both arms, and, when the jump's own
  predicate is one it can evaluate from the layer walk (`potential::branch::cond`:
  a `COUNT` of a filter over `chars`, and the register arithmetic over it),
  the yield of the one arm that runs. A predicate over a context value
  (`ctx.x`, a target, a kicker count), a filter over one object (`TEST`), or a
  filter whose atoms read the ability rather than the candidate is not proved
  and keeps the minimum, so a `then` arm is never counted without a proof. The
  proved yield reaches the fixed cells and a single-unit alternative; a source
  whose proved arm is several units of one chosen colour stays one flexible
  unit, which is still guaranteed and keeps its colour choice.
- **Multi-unit alternatives (exact counted buckets).** A source whose two or
  more cost-free ready mana abilities add several units, unequal amounts, or
  differently restricted keys (for example `{R}{R}` or `{G}{G}`, `{G}` or
  `{R}{R}`, or `{C}` unrestricted / `{W}` or `{U}` restricted) cannot be one
  flexible unit because every unit of the chosen alternative shares one type
  and restriction class. `control::activate::potential` reads each unbranched
  single-word constant `ADD_MANA` ability into `(key, amount)` pairs, keeping
  the larger amount when two abilities share a key: if one key dominates, that
  larger yield merges directly into `s.cells`; otherwise `2..=mana::ALTS`
  sorted `(key, amount)` pairs push into `s.multi` (`gx-core::mana::multi::Multi`),
  which holds up to `mana::MULTI` distinct counted buckets (each up to
  `mana::ALTS` alternatives and `u8::MAX` identical sources). When
  `s.multi.len != 0`, `mana::pays` calls `mana::multi::pays_multi`, which
  checks the upper bound `s.units()` against the pips' total and then
  enumerates every split of each bucket's count across its alternatives
  in lexicographic order (fixed stack cursors, no allocation), merging the
  chosen yields into a copy of `s.cells` and testing fixed plus flexible
  payability; when `s.multi.len == 0` it costs one byte test. `SlotPot` marks
  itself overflowed whenever a source enters `s.multi`, so removing a
  sacrificing source falls back to `try_potential_into_without` for an exact
  recompute. `plan_flex` ignores `multi` (`debug_assert!(s.multi.len == 0)`):
  automatic payment activates real abilities and never builds a `Multi`.
  **Declared limits** (counted in `env.mana_approx`, falling back to the first
  ability in `s.cells`): (1) more than `mana::MULTI` distinct multi-unit
  buckets (or more than `u8::MAX` sources in one bucket), (2) more than
  `mana::ALTS` distinct keys on a multi-unit source, unless every alternative
  adds one amount of one type and the keys differ only in type ("two mana of
  any one colour"): that source is one `ONE_TYPE` alternative whose units are
  all of one type the source picks among the mask's bits, and `pays_multi`
  tries each multiset of picks per bucket, at most one source per pip
  (CR 106.1), and (3) non-constant,
  branched, or multi-`ADD_MANA`-op alternatives that are not a single
  unbranched constant `ADD_MANA` word.
- **One matching.** Supply is the pool's cells plus the flexible buckets
  (each bucket node has capacity equal to its unit count); a unit pays
  one pip of any group its mask admits, or one generic pip, matched by
  augmenting paths as before (Hall's condition holds iff each pip finds
  one). `plan_flex` also returns each bucket's assigned type (automatic
  payment keeps unmerged count-1 buckets via `Flex::push` so each index
  maps one-to-one to a source).
- **Zero when absent.** `Program::has_flex_mana`, computed when the
  program is built, is false when no card has two or more cost-free mana
  abilities: the scan then stops at each source's first ability as before
  and the matching runs over the 12 cells only.
- **Repeated production.** "Add three mana of any one colour" (a
  constant count, the choice made once, CR 106.1, 106.4) is the same
  choice of ability with the product as each ability's amount; "add two
  mana in any combination" (a choice for each unit) would need one ability per
  combination, past a face's 8, and is refused `shape:mana each unit`.
  A count that is not a constant is refused `shape:mana repeat amount`. A
  unit group cannot be one flexible unit because its units are tied to one
  type; `control::activate::potential` reads such sources into
  `gx-core::mana::multi` counted buckets up to the declared limits above
  (`mana::MULTI` buckets, `mana::ALTS` distinct keys, single constant
  `ADD_MANA` words), counting any source past those limits in `env.mana_approx`.
- **Restricted mana.** A unit added with a restriction on how it is spent
  carries a restriction class in its key (CR 106.6, 106.6a). Classes 1 to 63
  are structural, six bits (`gx_ir::mana::ManaMore::class`): the spells the
  mana may cast in bits 3 to 5 and the abilities it may activate in bits 0 to
  2, each one of eight card-type groups (none, any, creature, artifact,
  planeswalker, instant or sorcery, non-creature, land). Class `64 + k` is the
  spell subtype at index `k` of `Program::mana_subtypes` (at most 64, a lone
  "spend this mana only to cast an Angel spell"), never an ability. A
  payment's `admit` mask (`control/admit.rs`, a `u128`) holds the classes
  whose group admits the spell's printed card types or the ability source's
  current ones, and the subtype classes of the spell's printed face; the
  matching already refuses a unit whose class bit is clear, so the listing
  (`admit::listing`) and the frame (`admit::admit`) agree. With
  `Program::has_restricted_mana` false the mask is 0 after one flag. Mana
  that is restricted empties with the step as any mana (CR 106.4).
- **Activations.** A non-mana ability is listed when the pool pays its
  mana cost or the seat's potential does (CR 602.2b applies 601.2b to
  601.2i; `activate::afford`: one potential per listing, computed only for
  an ability the pool does not pay). With `{T}` in its cost and its source
  itself a mana source, the potential is taken less that source (601.2h,
  602.5a). A mana ability with a mana cost still reads the pool alone.

Cost per priority listing (Callgrind, test bench `mana_flex.rs
flex_listing_cost`, 20 sources, one spell): 40,692 with the flag off,
41,298 with it on and no flexible source, 52,972 with 8, 69,828 with 20
(most of it listing twice the mana abilities). The bench rows, flag off:
`transition@4` +1.06%, `legal@4` +1.30%, `cast_resolve@4` +0.11%,
`real_game@4` -0.63% against the same tree without the change.

#### X max

`payable` is monotone in the generic count, so the largest X is a
binary search over 0 to `total`: at most 7 calls for 127 units. The `total`
it searches is the one stage `TOTAL` locks: the spell's cost and additional
costs with X and the commander tax as generic, under the battlefield's cost increases and reductions (CR 601.2f,
118.7), so the largest X offered is one the caster can pay, and a program with no
cost modifier pays one program read more.

#### Exact layer (`EXACT`)

Sources whose units are not independent (k units of
one chosen colour, converters with mana costs, sources with side costs such as
sacrifice, conditional output) are enumerated by a bounded depth-first search
over those sources only, with the independent units still tested by the matching
at each leaf.

The bound is 6 coupled sources per seat (730 leaves at most); above it the
verdict is `maybe` and the exact search runs when the seat chooses that cast.
Object cost legs (sacrifice, discard, exile, tap untapped creatures) use Hall
over leg subsets: for every subset of the at most 4 legs, total demand must not
exceed the popcount of the union of their S-bit candidate sets, and mana sources
that are also leg candidates count as coupled.

#### Coupled non-mana costs

Three couplings join the same bounded search. Life:
a mana ability with a life cost ("pay 1 life: add one mana of any colour") is a
coupled source, and each leaf sums the life its activations, its Phyrexian
splits and the spell's life costs pay; the leaf fails when that sum exceeds the
seat's life (CR 119.4; paying 0 life always succeeds).

Damage a painland deals is an effect, not a cost, and does not enter the budget.
Convoke and improvise: an untapped creature is a convoke unit of its colours
with `generic` (CR 702.51a), an untapped artifact an improvise unit of no type
with `generic` (CR 702.126a); their units count only for a spell with the
keyword.

A permanent that adds two or more mana for its `{T}` and can also convoke or
improvise offers either its mana or its tap unit, never both: its alternatives
and the tap unit form one `Multi` bucket of exclusive alternatives
(`gx-core::mana::multi`), so a `{T}: Add {R}{R}` green creature still convokes
`{G}`.

One object pays one tap, so an object that is both a mana source and a convoke
or improvise candidate is **dual use**: when its mana unit is unrestricted and
its mask covers its colours (a green creature that taps for `{G}`, or one that
taps for any colour), the mana unit dominates and it is counted once, as mana; otherwise
it is coupled. A tap use and a sacrifice use of one object do not conflict
(601.2h pays in any order); two tap uses do, and a mana ability that sacrifices
the object conflicts with every other use.

#### Activation cost parts

An activated ability's cost parts
past mana and `{T}` (`gx_prog::spell::Ability::costs`) are paid by the
`Activate` frame at stage 6, which runs after stage 7 (mana, then `{T}`),
so `{T}` finds the source still on the battlefield (601.2h allows any
order), under the activation's undo mark (D6): a later failure rolls them
back (734). The frame's `part` byte is the progress (leg in bits 0 to 3,
objects chosen in bits 4 to 7). Pay life checks the total first (119.4);
"sacrifice this" moves the source at once (701.21a); a chosen sacrifice or
discard poses one `Choose` decision of the activator per object, listing
candidates as slot + 16 ascending, and pays each answer through `act`.
Listing an ability with legs checks that they can be paid together
(602.2b, 118.3), not one at a time: the life legs sum against the life
total (119.4); a source sacrificed as "this" is no candidate for any other
leg; and the chosen legs that draw from one pool (sacrifice and "another":
the battlefield; discard: the hand) meet Hall's condition: for every
non-empty subset of them, the objects that fit at least one of its legs
number at least the sum of their counts, one walk per subset, a slot counted
once. That is exact for up to four chosen legs in a pool; with more the
ability is not listed (no compiled card has more). An ability with more
than 15 legs, or a leg of more than 15 objects, is never listed: the frame's
`part` byte holds each in a nibble, and `run` fails on a carry. A leg walks
its zone's segment (a bit set, ascending slot order), never every slot. Once
the ability is proposed it no longer needs its source (113.7a), so a
sacrificed source does not abandon the activation. A mana ability with a
leg is not counted by the `potential` scan. Cost: an ability with no leg
pays one length compare when listed.

#### Target-dependent costs

A cost static whose amount reads the spell's targets
("costs {2} less if it targets a creature you control", "{1} more for each
target beyond the first") sets `tdep` on the candidate. Its term depends only on
the number of chosen targets that pass the static's filter, at most 4 such terms
per spell.

The listing enumerates the target-condition counts reachable from the legal
candidates (each filter's candidate count, read from signature tests, capped by
the target count) and keeps the cheapest locked total in `min_pips`: the verdict
is `yes` exactly when some legal target choice makes the cast payable, so there
is no false rejection. In the `Cast` frame, each 601.2c option is offered only
if the cheapest outcome still reachable after it is payable, so there is no dead
end; 601.2f then locks the total for the targets actually chosen.

Above the enumeration bound (more than 4 terms, or more than 256 count
combinations) the verdict is `maybe` and the exact search runs when the seat
chooses the cast. Ward, Spellskite and Kira, Great Glass-Spinner are abilities
(a ward trigger, an activated redirect, a counter trigger), not costs of the
spell: they act after 601.2i and never enter the total.

#### Total cost (601.2f)

Base (mana cost, or the chosen alternative cost; an unpayable cost stays
unpayable unless an alternative replaces it, 118.6a), plus additional costs,
plus increases, minus reductions in the order 118.7a to 118.7g: generic
reductions touch only generic and never `{S}` (107.4h), coloured reductions
beyond the coloured part reduce generic (118.7c), and so on. One routine, run
once, locked.

Hybrid (`{a/b}`, `{2/c}`, CR 107.4e, 202.3f) and Phyrexian (`{c/P}`, `{a/b/P}`,
CR 107.4f, 202.3g) mana symbols sit in an optional side-list (`Program::flex_pips`)
beside the fixed 8-lane `Pips` vector (`Program::has_flex_pips` guards it, so
ordinary cards pay nothing). When present, stage 1 (`cast::flex`, CR 118.13,
601.2b) poses one `Choose` decision per symbol (omitting the 2-life option when
the caster has fewer than 2 remaining life, CR 118.3), stage 5 expands the
chosen halves into the base `Pips` and `CostPlan.life` before increases and
reductions apply (CR 118.7e, 118.7f), and stage 7 pays any locked life via
`LoseLife`.

A spell cast with flashback (CR 702.34a) has the flashback cost as its base in
place of the mana cost (CR 118.9); additional costs, increases and reductions
apply on top as for any other spell. The base is `cast::origin::base`, read
from the program's casting record of the card (`Program::casting`) when the
stack object's `cast_as` byte is the flashback mode; stage 5 (`cast/total.rs`)
and `announce::x_max` both read it. A spell's own "costs {N} less" is a
casting record too (`origin::self_reduction`): it joins the battlefield's
reductions at the listing (`cast.rs`, `costmods::pays`) and at stage 5
(`costmods::at_total`), and a required additional cost of mana is the program's `Spell.additional`.
A counted reduction (Affinity for a card type, CR 702.41a, or "costs {1} less for each
point of total power among creatures you control", CR 601.2f, 118.7a) is a casting record
with `flag::PER_TYPE` or `flag::PER_POWER`: `cast::affinity` walks the phased-in permanents
the caster controls that meet its type mask, adds one per match (or the layer-7 power, which
may be negative), clamps each record to 0 to 255 and multiplies by its pips. A face with no
counted record pays one flag test.
Optional additional costs (kicker and multikicker, CR 702.33a to 702.33f,
118.8b) are `Program::casting` records with `flag::KICK` (at most two, in card
order) or `flag::MULTI`. Stage 1 (`cast::kick`, ahead of modes and X, 601.2b)
asks one yes/no `Choose` (0 no, 1 yes) per affordable kicker or 0 to the
maximum payable count for multikicker, skipping unaffordable options so there
is no dead end (601.2f). Chosen kick bits (0 and 1 for kickers, bits 2 to 9
for multikicker count) live in `CostPlan.addl` and are written to the stack
object's `cast_flags` by `StackWord` pool 3 (`FLAGS`) under the cast's undo
mark, so rollback clears them (D6), permanent resolution preserves them
(400.7), and `CopyStack` copies them (707.10). Stage 5 (`cast/total.rs`) and
`announce::x_max` pass the chosen kick sum as an additional-cost part to
`cost::total`, so increases and reductions apply to it. The listing merges the
casting family's casts into the printed ones by slot (`legal::Held`), so the
list stays ascending.

#### Cast from another zone

A card whose face has a flashback record (`Program::casting`, set by
`gx_compile::casting`) is offered from its owner's graveyard by
`cast::origin::list`, after the printed casts of `cast::list`. One walk of the
seat's graveyard (ascending by slot, no allocation) tests each card with a
record for what the printed cast tests: timing (117.1a, 307.5), a legal
candidate for every target (601.2c) and a total the pool and the mana the seat
could make pay (601.2g), the total being the permission's cost under the
battlefield's cost modifiers. The cast operand carries the cast-as mode 8 in
its mode nibble; `PushSpell` writes it to the stack object's `cast_as` byte,
and `origin::leave_to` reads it where `resolve::finish` moves a spell to its
owner's graveyard (resolved, fizzled or removed), naming exile (702.34a). A
copy of the spell carries no mode into exile (707.10). The walk is skipped
when the program has no casting record (one program read per listing); a
per-seat bit "the graveyard holds a card with a record", kept by the
`ZoneMove` fold, would also skip it when the graveyard holds none.

A second graveyard permission holds on a board fact (CR 601.3, 604.1): a
card whose casting record carries a subtype (`Casting::yard_subtype`, set by
the scenario card table) is offered from its owner's graveyard at its own
mana cost while its controller controls a phased-in permanent with that
subtype (`cast::origin::yard::holds`, layer 4 read through `chars`), as mode 9
in the operand and in `cast_as`. It names no cost to replace, so
`origin::base` locks the printed cost and a face with none is unpayable
(118.6); `leave_to` names no zone for it, so the spell resolves onto the
battlefield (608.3) and a countered one goes to its owner's graveyard. A
listing whose graveyard holds such a card pulls `chars` once and walks the
battlefield once per card with a yard record.

A third graveyard permission is a fact of the game, not of the program
(CR 601.3): a resolving ability that says "you may cast that card from your
graveyard this turn" compiles to `MAY_CAST`
(`gx-compile::routine::cast_permit`), which writes one links row on the card,
`marks::link::CAST_THIS_TURN`, holding the ability's controller's seat.
`cast::origin::turn_permit` offers that card to that seat, from the graveyard
it lies in, as mode 10 in the operand and in `cast_as`: the same printed
tests, the same printed price, and no exile on the way out, so a creature
card resolves onto the battlefield (608.3). The mark names one object (slot
and incarnation), so a card that left the graveyard and came back is a new
object the permission does not name (400.7); the mark is a per-turn one, so
the turn sweep frees it when any turn begins (514.2). The listing costs one
bitmap word test when the program has no casting record and the pool holds
no live row; with a live row, its marks are collected in one pass over the
used rows and merged with the casting records' slots by slot number, so the
codes stay ascending.

```mermaid
flowchart LR
  L["cast::list"] --> H["hand: printed casts"]
  L --> O["origin::list"]
  O --> G{"casting records,<br/>or a live this-turn mark?"}
  G -->|no| X["nothing: one bitmap test"]
  G -->|yes| W["walk the graveyard"]:::key
  W --> T["timing, targets,<br/>permission cost payable"]
  T --> C["CAST code, mode 8"]
  T --> Y["yard::holds: the<br/>named subtype permanent"]
  Y --> D["CAST code, mode 9"]
  T --> M["turn_permit: the mark<br/>names this seat"]
  M --> P["CAST code, mode 10"]
  C --> F["PushSpell sets cast_as"]
  D --> F
  P --> F
  F --> R["resolve::finish"]
  R --> E["exile: flashback only"]
```


#### Modes and their targets

A modal spell lists its modes' targets as one list, mode by mode, and
`Program::mode_targets(routine)` gives the first index of each mode, then one
past the last (CR 700.2a). Only the chosen modes' targets are chosen (700.2c,
601.2c) and only they decide whether the spell resolves (608.2b), so every site
that walks a spell's targets walks the union of the chosen modes' ranges of that
list (`cast::modes::pick`: a mask over the at most eight targets, built from the
mode word's set bits in mode order). `Program::mode_pick(routine)` says how many
modes are chosen: `ModePick::ONE` ("choose one") by default, else `min` to
`max` and a `surcharge` per mode past the first (CR 700.2, 702.120a). A mode whose
surcharge the seat cannot then pay is not offered (the mode stage prices the chosen
modes as it prices kicker options, CR 601.2b, 601.2f); the modes the pick requires
are always offered.

```mermaid
flowchart LR
  M["stage 1: modes, one bit each"]:::key --> R["range: union of offsets[m] to offsets[m+1]"]
  R --> C["stage 2: cursor walks the chosen targets"]
  C --> K["stage 4: only the range is rechecked"]
  R --> V["resolve: the range is loaded and counted (608.2b)"]
  R --> P["copy: same mode, new targets in the range (707.10c)"]
  O[("offsets: 0, 1, 2, 3, 3")]:::store --> R
```

- **Listing.** A mode is listed at 601.2b only if a legal candidate exists for
  each target of its range (`first_candidate`), so a listed cast reaches stage 8.
  A spell is castable when every target of its list has a candidate (the test a
  spell that is not modal runs) or, failing that, `ModePick::min` of its modes'
  ranges do; a mode with no target of its own is always listed.
- **Several modes.** When `mode_pick` is not `ONE`, the mode stage asks once per
  mode (`cast::modes::several`): every mode not yet chosen whose targets can be
  chosen (700.2d: a mode at most once), and `DONE` once `min` are chosen; it ends
  at `max`. Each choice writes the stack object's mode word with the bits so far.
  A spell is castable when `min` of its modes can be completed. The one extra
  cost for every modal spell is the `mode_pick` compare per mode decision.
- **Cursor.** Choosing the last mode writes the frame's cursor to the first
  target of the chosen modes; the target stage skips the targets of the modes
  not chosen and ends past the last chosen one. Target `i` keeps its index
  `i` in the stack object's targets run and in register `ri`, so a routine
  reads its mode's targets from the registers whichever mode ran.
- **Resolution.** The recheck loads and tests the range only. "Has targets, none
  legal" counts the range, so a mode with none is never countered for another
  mode's targets.
- **Copies.** The copy has the original's choice run, hence its mode; its new
  targets (707.10c) start at the range's first and a copy whose range cannot be
  completed keeps the copied ones.
- **Routine.** `MODE rM` once, then for each mode `m`: past the first,
  `DIV rM, rM, #2`; then `DIV rT, rM, #2`, `MUL rT, rT, #2`, `NE rT, rM, rT`
  (bit `m` of the word: the op set has no bitwise `AND`), `JUMP_IF_NOT rT,
  #next`, the mode's effects. Every chosen mode runs, in printed order (700.2a);
  a "choose one" word has one bit, so it runs one mode as before.
- **Total.** `ModePick::surcharge` times the chosen modes past the first joins
  the additional costs at stage 5 (601.2f, 702.120a), and the X bound counts it.
- **Cost.** A spell that is not modal reads `Spell::modes` once. A modal one
  reads its offsets and its mode word.

#### Payment order (601.2h)

Mana parts and every part that moves no library
card and has no random element, in the seat's order (a decision only when two
parts read each other's results, otherwise canonical order), then the random
and library-to-public parts. A cost an instruction makes while it resolves
(118.12) is paid through these same stages by a cost-only `Activate` frame
(below).

**One window for both frames.** An activation the pool does not pay goes
from its total (stage 5) to the mana window (stage 9, `control::pay`, the
cast's stage 6 code), then pays at stage 7; a pool that pays skips it.
`DONE ABANDON` rolls the activation back to its mark (734.1).

**Convoke and improvise actions (702.51a, 702.51b, 702.126a).** A `Cast`
frame whose spell face carries a `flag::TAP_PAY` casting record
(`gx-core::control::cast::convoke`) also opens the payment window whenever an
untapped, phased-in permanent its controller controls meets the record's
`per_types` and can pay a nonzero pip of the locked plan (matching colour for
W–G, or any matching permanent for generic; summoning sickness does not stop
tapping). The window lists these as `CHOOSE` codes (`pip | (slot << 3)`,
ascending by slot then pip) between `MANA` abilities and `DONE`/`ABANDON`.
Answering one taps the permanent through `act` (so tap replacements and
triggers see it) and lowers that plan pip by one inside the cast's undo mark,
so an abandoned payment rolls the taps back. Cast listing affordability and
`pay::stuck` count tap-pay permanents alongside mana potential without
double-counting ready free mana sources, and generic-only tap-pay permanents
(colourless creatures for convoke, artifacts for improvise) reduce generic
demand without ever paying `{C}`.

```mermaid
flowchart LR
  L["listing:<br/>pool, else potential"] --> P0["Activate frame<br/>propose, targets"]
  P0 --> T["stage 5 total"]
  T --> Q{"pool pays?"}
  Q -->|yes| PAY["stage 7 pay"]
  Q -->|no| M["stage 9 window"]
  M -->|"mana ability pops"| M
  M -->|DONE| PAY
  M -->|"DONE ABANDON"| RB["rollback to mark"]
  PAY --> C["stage 6 costs"] --> K["stage 8 commit"]
```

**A payment during a resolution (118.12, 608.2c).** "You may pay [cost]; if
you do, [effect]" compiles to two `PAY_COST` ops over one result register (the
**ask** and the **pay**) and an `If` on that register. The cost is a
synthetic cost entry (`Program::cost_ability`, never listed on a face) keyed
by the resolving routine and the payment's number. The question is asked only
when the payer can pay now (118.12: a cost that cannot be paid cannot be
chosen); a yes pays inside an undo mark through an `Activate` frame flagged
`COST_ONLY`, with no stack object and no priority.

```mermaid
flowchart LR
  R["Resolve frame<br/>ASK op"] --> A{"payable now?"}
  A -->|no| Z["register 0"]
  A -->|yes| Q["Choose frame (PAY)<br/>yes or no"]
  Q -->|no| Z
  Q -->|yes| P["PAY op: open mark,<br/>register = 1"]
  P --> F["cost-only Activate frame<br/>total, window, pay, costs"]
  F -->|"payment stands"| K["close mark, pop"]
  F -->|"abandon or part fails"| RB["rollback: register 0"]
  K --> N["If on the register"]
  RB --> N
  Z --> N
```

The register is written **inside** the mark, so one rollback undoes the
payment and the "paid" answer together. The `Resolve` frame is suspended at
the op after the pay while the frames above it run; nothing in it changes.

**Automatic payment (game option).**

```mermaid
flowchart LR
  W["stage 6<br/>window"] --> O{"autopay<br/>set?"}
  O -->|no| A["pose window"]
  O -->|yes| P{"pool<br/>pays?"}
  P -->|yes| Y["stage 7<br/>pay"]
  P -->|no| R{"rule<br/>pays?"}
  R -->|no| A
  R -->|yes| M["activate lowest<br/>slot source"]
  M -->|"frame pops"| W
```

The option is chosen at setup (`game::Options`) and written by `GameSetup`
into bit 2 of 13's seat header `flags`, so replays and blobs carry it; it is
off by default. Each time the window would open, the frame runs the rule on
the current state and activates its lowest-slot source through the same
`activate::begin` a window answer calls. The events are those of a seat
answering the window with those abilities in slot order, less the
`SetDecision` and `ChoiceMade` rows.

- **Mechanical source.** A mana ability (605.1a) with a `{T}` cost and no
  other cost, no target, and an effect of constant `ADD_MANA` ops only.
- **The rule.** Among all subsets of ready mechanical sources whose mana,
  together with the pool, pays the locked total, `autopay::plan::best` chooses
  the subset smallest by, in order: fewest creature sources (reading
  Layer-4-aware types from `chars`), fewest sources in total, and the
  ascending list of their slots compared element by element, lowest first. The
  frame activates the lowest-slot source of the chosen set (using its assigned
  ability when flexible): at the next opening that source is tapped and its
  mana is in the pool, so the optimal subset is the same set minus that
  source. Each source is chosen at most once, and the rule reads only the
  store and `chars`, so one state gives one plan. When the search's candidate
  cap (`MAX_CANDS`), node budget (`MAX_NODES`), or a non-uniform multi-ability
  source makes `plan::best` return `None`, the engine falls back to the
  flexible step below (when the program has flexible sources) and then to the
  greedy loop (fewest types, ties by lowest slot, coloured pips in W, U, B, R,
  G, C order before generic and `{S}`). The search covers flexible sources, so
  it runs first whether or not the program has any (D-XPAR1).
- **Every plan.** Beside the rule, `autopay::plan::each_minimal` walks the
  same source targets in the same order and records every paying subset that
  no recorded subset contains: the distinct plans by what they leave untapped,
  as a bitmask over the original candidate indices, up to `MAX_PLANS` masks or
  the same `MAX_NODES` budget. It is read-only and changes nothing `best`
  computes; `gx-search`'s report example `pay_plans` uses it to measure how
  often a cast's payment has more than one plan that matters (SRCH-P0).
- **Flexible fallback.** When `plan::best` returns `None` and the program
  has flexible sources, the pool, every other mechanical source's first
  ability (fixed) and every flexible mechanical source (a unit per
  restriction class it adds units under) go into one `plan_flex`. If the seat
  controls no flexible source, the greedy loop runs unchanged over all
  mechanical sources. When `plan_flex` pays and assigns a unit, the
  lowest-slot such source is activated with the ability adding its assigned
  type; its mana is in the pool at the next opening, so the matching still
  pays and no source is tapped for a type the plan did not assign. When it
  cannot pay, the greedy loop runs over all sources if an untried
  multi-ability source exists, and otherwise the window is posed. Once no
  unit is assigned on a matching that pays, the greedy loop runs over the
  other sources.
- **Still asked.** The window is posed as without the option when the rule
  runs out of sources: a cost only a mana ability with a mana cost, a side
  effect or a register amount can pay; restricted mana the cost does not
  admit; `{S}` from a source that is not snow; a greedy fallback choice that
  strands a pip past the bounded search's limits. Modes, X and divisions are
  still announced at stages 1 and 3. Hybrid and Phyrexian pips are not in the
  cost vector yet.
- **Activations.** A non-mana ability whose total the pool does not pay
  opens the same window at its stage 9 (`control::pay`, shared with the
  cast), and the rule runs there too, never tapping the activation's own
  source when its cost has `{T}`.
- **Cost.** The rule reads the pool, `chars` (controller and Layer-4 types)
  and the battlefield segment's slot status, and writes nothing itself; the
  bounded subset search runs in stack storage with zero allocation (D2).

The listing is unchanged (`castable` reads the same potential), so a cost
no source can pay is refused the same way with the option on or off.

| 23-turn real-card game | window decisions | decisions | result |
|---|---:|---:|---|
| explicit | 65 | 1,053 | seat 3 wins, life -3, -7, -1, 5 |
| automatic | 0 | 988 | the same |

**Resolve (608.2).** `pc` walks the routine. Stage 0 rechecks an intervening
"if" (608.2a). Stage 1 re-resolves every target ObjRef (a stale incarnation is
illegal, CR 400.7) and re-runs its filter against current `chars`; all illegal
means the object is removed without effect; otherwise dead target registers are
skipped by every op that reads them (608.2b). Then ops run in order (608.2c);
an op that needs a value reads `chars`, or LKI when its ObjRef is stale
(608.2h): an op that reads a target the routine moved reads the frame's target
LKI (below). Last, the final ZoneMove (608.2n) and the `PopStack` event that
`trig_index` matches (608.2p).

**Target LKI in the `Resolve` frame (608.2h).** The frame carries `lki_n`
64-byte entries after the set tail ([04](04-control-stack.md#data)), one per
target the routine moves. `TargetLki` writes an entry before the move's
`ZoneMove`, so the entry holds the target as it last existed, pump and
controller included; the entries pop with the frame, hold no `refs` and take no
D17 row. A stale target ref reads its entry, and a compiled routine copies each
read target at pc 0 (`LOAD rK, r{i}`) and reads info through the copy, so the
read is the same before and after a decision (a resolution that suspends and
resumes, or an undo and replay, keeps the entries). A move that never ran (a
declined `May`, a false `If`) writes no entry, and the read takes the live
object.

**A yes or no inside a resolution** (608.2d; w7-flow):

- `CHOOSE_MAY rD, seat` zeroes `rD` and stops the run with `ExecError::Choose`
  of kind `FLOW` at the op after it.
- The `Resolve` frame suspends there, registers saved, and pushes a `FLOW`
  `Choose` frame: one answer, `CHOOSE | 0` no or `CHOOSE | 1` yes (topic
  `YesNo`).
- The answer goes into `rD` (`resolve::put_reg`) and the routine runs on;
  nothing is redone.
- A seat that leaves first is never asked again, so `rD` stays 0: no
  (800.4a).
- Refused: `CHOOSE_MAY` in an open batch (a suspension would split it, D4),
  and a "you may" in a mana ability (`engine:may in a mana ability`).

Cost: one frame push and one decision per question; nothing for a routine
without one.

**Sets during resolution (planned).** A routine that declares k set registers
gets a `Resolve` frame with a set tail of 8 + k x S/8 bytes
([04](04-control-stack.md#data)); the push zeroes it and the pop drops it.
Set-producing ops collect what their own batch moved or created (400.7j), and
every other incarnation bump clears the slot from every set (400.7); the design,
its measurements and the rejected designs are in
[02](02-ir-program-filters.md#set-registers). The frame holds a reference on the
LKI record of each member that left the battlefield, so Before-phase reads work
until it pops (608.2h, D17).

**Divide at cast (601.2d), planned.**

```mermaid
flowchart LR
  T["stage 2:<br/>targets chosen"] --> D{"divided<br/>spec?"}
  D -->|no| C["stage 4<br/>check"]
  D -->|yes| A["Choose number<br/>per target"]
  A --> W[("choice pool:<br/>shares")]
  W --> C
  W -.->|resolution| S["TARGET_SHARE i"]
```

Stage 3 asks the caster for target i's share, one `Choose` of kind number per
target, offering only 1 to (left minus targets still to come), so each target
gets at least one and the total comes out exact (601.2d, no dead end). Shares
are u16, two to a choice-pool word, after the mode word at the stack object's
`choice_at`, written under the undo mark by the planned `StackWord` event.

Resolution reads them with `TARGET_SHARE`; an illegal target's share is simply
not dealt (608.2b), and new targets keep the shares by index (115.7f). Measured:
114 pool cards carry a divided target spec, at most 5 constant targets or X.

**Cast during resolution (608.2g), planned.** The `CAST` op pushes a `Cast`
frame above the `Resolve` frame ([04](04-control-stack.md#algorithms)). That
frame runs stages 0 to 8 as usual with its own undo mark, skips the 601.3 timing
test, and on `CastCommitted` returns to the `Resolve` frame with no priority.

| `CAST` flag | Meaning | CR |
|---|---|---|
| free | the alternative cost "without paying its mana cost": the cost plan's base is zero; additional costs still apply | 118.9, 118.6a, 601.2f |
| may | the caster may decline: `Choose` offers `DONE` | 608.2g |
| copy | cast a copy of the card, not the card | 707.12 |
| any number | after each cast the op offers the remaining candidates again, in the caster's order | 608.2g |
| mana value cap (operand c) | the resulting spell's mana value is checked at stage 4; above it, rollback | 702.85a, 701.57a |

`CHANGE_TARGETS` runs during resolution too: it pushes `Choose` of kind targets
over the stack object's targets pool, checks only the final set (115.7e) with
`gx-core::target`, and writes each change by `StackWord`; a copy that may
choose new targets is the same op after `COPY_STACK_OBJECT` (707.10c).

**Rollback (CR 734, 601.2e).** At 601.2a the frame asks the journal for an
undo mark and stores it in `mark`; every event since then sits in the
journal's fixed mark buffer in every mode ([03](03-events-journal.md)).
An illegal proposal undoes those events newest first, then truncates the
control stack to the `Cast` frame's `below` ([04](04-control-stack.md)).
`CastCommitted` closes the mark. A mark buffer overflow is a capacity stall,
counted and visible to the gate, never a fork ([D6](00-decisions.md)).

```mermaid
flowchart TB
  MA["mana ability<br/>during the cast"] --> IR{"library move,<br/>shuffle or reveal?"}
  IR -->|no| UN["reversible"]
  IR -->|yes| KP["kept"]
  KP --> PM{"paid a<br/>mana cost?"}
  PM -->|yes| ER["earlier mana<br/>abilities kept"]
  PM -->|no| BUF
  ER --> BUF[("mark buffer:<br/>keep records")]
  FAIL["proposal illegal"] --> UD["undo to mark"]
  UD --> RE["re-emit keep records"]
  BUF --> RE
```

Since the 2026-11-06 pin (605.1a), an ability whose own cost or effect moves a
card to or from a library is not a mana ability, so it never runs in the mana
window. A mana ability can still move a library card when another object's
replacement effect redirects one of its events; the test ignores that, so the
ability stays a mana ability and the keep path below still covers it.

CR 734.1 lets a player reverse any mana ability activated during the failed
cast, except one that moved a card to a library, moved a library card to any
zone but the stack (a draw, a mill), shuffled a library or revealed library
cards, and except one whose mana a kept mana ability spent. When a mana ability
of the first kind runs inside a `Cast` or `Activate` frame, its final events are
also written to the mark buffer as keep records (16 bytes each, after an
`UndoRec` with region `keep`).

If that ability paid a mana cost (an invented "{1}, sacrifice: add one mana"
artifact), every mana ability activated earlier in the same cast is kept too: CR
734.1 makes reversal optional, so keeping more is legal and no unit needs to
remember its source.

Rollback undoes to the mark, then re-emits each kept ability's records as one
event batch through phases 2, 3 and 4 of [03's batch
contract](03-events-journal.md#event-batches), skipping only phase 1 (their
replacements already applied): the look-back probe of phase 2 sees a sacrificed
source leave the battlefield (that artifact, CR 603.10a) and takes its LKI copy,
phase 3 emits, and phase 4 probes after-write triggers. Hand-revealed cards,
life paid and sacrificed permanents are reversible. Every other mana ability is
reversed; the seat can activate it again with priority (CR 734.2).

**Activated abilities with targets** (CR 602.2b, 601.2c; w5-attach2). An
ability whose effect names targets goes from stage 0 (`PushAbility`) to
stage 2: the frame keeps the new stack object in its `modes` word (an
ability announces no mode), `n_tgt` holds the count and `cursor` the target
being chosen. Each target is a `Choose` decision of the activator listing
every legal candidate (the cast's candidate walk, never the source), written
to the stack object by `StackWord` as a spell's are, so `Resolve` rechecks
them alike (608.2b). An ability is listed only when every target has a
candidate (no dead end) and, when its effect's `timing` is `Sorcery`
("activate only as a sorcery", 602.5d; equip, 702.6a), only when its
controller could cast a sorcery. A target spec with `Target::YOURS` (a
`zones` bit no zone code uses) needs an object its source's controller
controls: equip's "creature you control".

**Aura spells** (CR 303.4a, 608.3c, 608.3e). An Aura is a permanent spell
with a spell row: its enchant target is its target. At the end of `Resolve`
an enchantment whose face is an Aura goes to the battlefield and, in the
same event batch, right after its `ZoneMove`, `Attach` links the object the
move makes (the slot's next incarnation, 400.7) to its target, so triggers
collected after the batch see it attached (603.6a) and a batch that waits on
a replacement choice keeps the `Attach` with it; with its target illegal it
goes to its owner's graveyard instead. A replacement that sends the entering
Aura elsewhere leaves it unattached: phase 1 drops an `Attach` whose object
is neither live nor the one the `ZoneMove` before it makes on the
battlefield. An Aura put onto the battlefield without
being cast (303.4f) is not built: no choice is posed.

### Read-sets and write-sets

<details>
<summary>Full numbers: read-sets and write-sets, 12 rows</summary>

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| `mana_potential` seat `Supply` | its key: every facet but `TURN`, `TURN_PLAN`, `CONTROL`; `CHARS_OUT`; the seat's timing bit | none (view) |
| `cast_cand` seat memo | the same key | none (view) |
| `Cast` stage 0 (601.2a) | `ZONE` | through `PushSpell`: `ZONE`, `INCARNATION`, `STACK`; `CONTROL` |
| stages 1 to 3 (601.2b to d) | `chars`, the feasibility function | `CONTROL` (frame bytes) |
| stage 5 total (601.2f) | `CE` cost statics, `chars` | `CONTROL` |
| mana ability (605) | as its routine | `TAPPED`, `POOL`, others per cost |
| stage 7 pay (601.2h) | `POOL`, leg candidates | `POOL`, `TAPPED`, `ZONE`, `LIFE`, `COUNTERS` |
| stage 8 cast (601.2i) | `CE` "as cast" effects | through `CastCommitted`: `CAST_TALLY` |
| `Resolve` | targets' `ZONE`, `CHARS_*`, LKI | per op |
| `Resolve` set tail (planned) | `INCARNATION` of swept slots | `CONTROL` (through `FrameSet`) |
| stage 3 divide (planned) | the divided spec's total | the choice pool (through `StackWord`) |
| linked-ability records | `LINK` | `LINK` (through `LinkSet`, `LinkClear`) |

</details>

### Incremental behaviour

Two views carry legality from one decision to the next (owner decisions D-IL1
and D-IL2, 2026-12-04): `mana_potential`, a cached `Supply` per seat, and
`cast_cand`, a per-seat **listing memo** of the priority list's casts and
activations. Both live in `derived` bytes the layout already reserves, so
`derived` does not grow. Both are lazy per seat and keyed by facet generations,
the counters every view already stamps with ([D11](00-decisions.md)): an entry
is read only while its key equals the key now, and is rebuilt from nothing
otherwise. Neither holds a dirty bit, owns an owed set or appears in
`VIEW_READS`, so `emit`, `derive::pull` and the gated refresh rows pay nothing
for them.

```mermaid
flowchart LR
  P["priority listing,<br/>seat s"] --> K{"key now ==<br/>memo key?"}
  K -->|yes| R["push the memo's codes:<br/>mana, cast, activate"]:::key
  K -->|no| L["list from nothing:<br/>activate::try_list, cast::list"]
  L --> F["copy the codes and the key<br/>into seat s's memo"]
  L --> M{"Supply key now ==<br/>entry key?"}
  M -->|yes| C["copy the cached Supply"]:::key
  M -->|no| W["walk the sources,<br/>store the Supply"]
```

**The key.** A seat's key is two parts, both read after the listing's
`sba_cand` pull (`crates/gx-core/src/control/priority.rs:622`), so `ce`, `chars`
and the activation sets are current:

- **The stamp**: `sealed` of the wrapping sum of the generation of every store
  facet except `TURN`, `TURN_PLAN` and `CONTROL`, plus the `chars` output
  generation (`CHARS_OUT`, `crates/gx-view/src/derive.rs:75`). Generations only
  go up and every event bumps the facets of its write-set, so within one
  `derived` the sum moves whenever a facet it covers is written. Rollback sets
  dirty and bumps every facet it restores (`crates/gx-state/src/event/emit/marks.rs:501-507`),
  so a state rolled back to never matches a key filled after the mark. `CHARS_OUT`
  carries what a dynamic static condition (CR 611.3a) does to characteristics,
  which no stamped facet shows. A key of 0 never matches (`sealed` is never 0),
  so a zeroed `derived` (a new epoch, a blob import) has no valid entry.
- **The timing bit**: whether the seat may act at sorcery speed now
  (`targets::sorcery_now`, `crates/gx-core/src/control/activate/targets.rs:44-55`:
  its own turn, a main phase, an empty stack; CR 307.5, 602.5d). This is the
  timing column, reduced to the one bit every timing read of the listing takes:
  `targets::ready` (`targets.rs:61`), the Class level bar (`class.rs:51`),
  loyalty (`costs/loyalty.rs:109`) and the cast listing's sorcery test
  (`crates/gx-core/src/control/cast.rs:366-372`, `cast/origin.rs:316-322`).
  `Timing` has two values, `Instant` and `Sorcery` (`crates/gx-prog/src/spell.rs:222-228`).

The three facets left out are what moves when nobody acts
(`docs/hld/spec/events.toml`):

- `StepBegin` writes `TURN` and `TURN_PLAN`, `StepEnd` writes `TURN`,
  `PriorityTo` writes `CONTROL` and `TURN`, and frames and answers write
  `CONTROL`.
- The listing reads the step and the active seat only through the timing bit.
  The active seat changes only at `TurnBegin`, which also writes
  `CONTROL_SINCE`, the tallies and `PENDING`, all stamped.
- No view reads `CONTROL` (asserted at
  `crates/gx-state/src/event/emit/derived.rs:151-152`).

So a round in which every seat passes leaves every seat's key where it was, and
the next listing of a seat whose timing bit did not flip is a hit. Every other
facet stays in the stamp until a lane proves the listing does not read it
(tuning, below).

**A dynamic condition the stamp cannot see.** A `ce` build that records a
dynamic static condition of the `OTHER` kind may read anything
(`crates/gx-view/src/derive/dynamic.rs:43-45`). While the fresh mask carries
`DYN` with that code, both views are bypassed: no read, no fill. The known kinds
read `TAPPED`, `CONTROLLER`, `DESIGNATION`, `ZONE`, `PHASING`, `CHARS_BASE`,
`CE` and `LIFE` (`dynamic.rs:48-61`), all stamped.

**`mana_potential`: the cached `Supply`.** `try_potential_into`
(`crates/gx-core/src/control/activate/potential.rs:501-508`) is the one full
walk every caller shares: the activation listing's `Afford`
(`crates/gx-core/src/control/activate/afford.rs:135-144`), the cast listing's
full form (`cast.rs:238-247`), special actions, combat checks and payment,
kicker and announce.

- It becomes a read of seat `s`'s entry when the entry's key equals the key
  now, and a walk that stores the `Supply` and the key otherwise.
- The entry also stores whether the walk was exact (no declared limit counted,
  `afford.rs:162-173`), since a cached read does not move `env.mana_approx`.
- The walks that leave a source out (a reserved `{T}` source, a lost set, a
  bar) are not cached: they are IL5's `SlotPot` work. The cells-only fast path
  of the cast listing (`cast.rs:222-234`) stays as it is.

**`cast_cand`: the listing memo.** `priority::enumerate` lists, in canonical
order, pass, special actions and lands, mana abilities, casts, then other
activations (`priority.rs:615-669`). The memo holds the middle three as action
codes, with a count per segment, and is read in their place:

- **Hit**: the codes are pushed into the sink in order. A sink that stops (an
  `nth` search) stops the read as it would stop the listing.
- **Miss**: the three listings run as today. When the sink keeps every code
  (`Sink::all`, the `fill` path, `crates/gx-core/src/legal.rs:571-583`) and the
  three segments fit, the codes are copied from the list just written into the
  seat's memo with the key; an `nth` listing fills nothing.
- **Split second** (CR 702.61a) and an empty stack are functions of `STACK` and
  `chars`, so they are the same under an equal key: what the fill listed under
  split second is what a hit pushes.
- Pass, lands and special actions stay outside: they are cheap and read the
  land count of the turn.
- **A second copy in one listing.** A card's later copy reuses the earlier copy's
  payability answer. It reuses the target answer too when every target of the spell
  is a player chosen by a filter that reads neither X nor another target (CR
  601.2c): no candidate then depends on the slot cast from
  (`candidates::feasible_again`). Any spell with an object target, a mode or a
  division scans again, because an object candidate can be the slot itself.

```mermaid
stateDiagram-v2
  [*] --> Empty
  Empty --> Valid: miss, list whole, store key
  Valid --> Valid: hit, key equal
  Valid --> Stale: a stamped facet written, CHARS_OUT moved, or timing bit flipped
  Stale --> Valid: miss, list whole, store key
  Valid --> Empty: fork into this buffer (keys zeroed)
  Stale --> Empty: fork into this buffer
```

**Fork, rollback, import.** Fork copies `generations` and skips both views'
bytes past the activation sets (`crates/gx-state/src/fork.rs:256-275`). So that a
child never reads an entry its buffer kept from an earlier world (a search forks
from one root into the same child again and again, and two worlds can reach the
same stamp by different writes), fork writes zero into the child's per-seat key
words of both views: `2 x N` words, no other byte. The child's first listing of
each seat is a miss. Rollback needs nothing: it bumps what it restores. An import
zeroes `derived`.

**Byte layout.** Inside the reserved regions, at both layouts (S/N = 160 slots
per seat):

<details>
<summary>Full numbers: where the two views sit, 8 rows</summary>

| Region | Bytes | Four seats | Eight seats |
|---|---|---:|---:|
| `mana_potential` region (01 ledger) | 1,568 x N + 4 x S | 8,832 | 17,664 |
| activation sets, kept (`act_sets::bytes`) | 3 x N x (S/8 + 8) + 3 x S + S/8 + 8 | 3,064 | 8,040 |
| `Supply` entries: 368 B per seat (8-byte header: key, exact bit, timing bit; cells 48 B, flexible buckets 161 B, multi-unit buckets 145 B, padding) | 368 x N | 1,472 | 2,944 |
| still reserved in `mana_potential` | rest | 4,296 | 6,680 |
| `cast_cand` region (01 ledger) | 32 x S/2 | 10,240 | 20,480 |
| memo per seat: 16-byte header (key, timing bit, three segment counts) and 636 codes | 16 x S / N | 2,560 | 2,560 |
| memo codes per seat at most | (2,560 - 16) / 4 | 636 | 636 |
| `derived` growth | | 0 | 0 |

</details>

The `Supply` entry holds `mana::Supply` (`crates/gx-core/src/mana.rs:59-66`,
`mana/flex.rs:30-39`, `mana/multi.rs:31-47`) as little-endian bytes. The memo's
codes are `legal::code` words (`legal.rs:254-256`). A list of more than 636 such
codes, or one the legal buffer (1,024 codes, `crates/gx-state/src/scratch.rs:55`)
did not hold whole, is not stored: a miss next time, counted, never a stall. The
retired 32-byte `cast_cand` entry, 1,568-byte seat header and 4-byte source entry
records stay in `docs/hld/layouts/` only because the layout lock never drops a
record; their titles say so.

**Tuning, after IL3.** The stamp starts with every facet but three, which is
exact and may miss more than it must: a write the listing never reads (the
random source's position, a known mask, history) still moves the key. IL3's
census and the hit counters (IL10, IL11) say which facets move between a seat's
listings; a facet leaves the stamp only in a lane that shows the listing does not
read it and runs the oracle below. A key per seat (the seat's sources, their
tapped bits and `chars` generations, so another seat's tap does not invalidate it)
is the next step if the counters show `Supply` misses whose seat's own sources did
not move.

IL3 then measured that the stamp cannot hit the listing at all; the
[proposed revision](#proposed-revision-per-seat-listing-generations) below,
for owner review, designs a key per seat for the memo.

**The oracle.** Invariant I8 for these two views: an entry the key calls valid
equals a listing from nothing.

- In debug builds every hit is checked: the three listings run again with the
  memo off into a local buffer and the codes must be equal; every cached `Supply`
  read is compared with a fresh walk.
- `crates/gx-bench/tests/listing_memo_oracle.rs` plays the two four-seat
  Commander games of `policy_cost::verify` (a heuristic and a random one) and
  the Commander search sims, which fork and roll back, with the all-seat switch on:
  at every priority pose, every seat whose entries the key calls valid is listed
  again from nothing and compared, so a stale entry fails at the pose after the
  write that made it stale, not only when it is read.
- The game hashes of `crates/gx-bench/tests/activation_listing.rs` stay equal
  before and after each lane: the same list at every decision under both
  policies.

**Expected saving per decision.** A hit saves the cast and activation listings;
pass, lands and special actions are still listed. Measured at `ea0073ad`
(Callgrind, `.spike/STATUS-incremental-legality-1204.md` section 1): cast listing
2,202 and activation listing 15,162 of a 38,965-instruction heuristic Commander
decision, together 44.6%; 1,918 and 10,074 of a 39,180-instruction depth-32
search decision, together 30.6%. With `h` the share of listings that hit, the
saving is about `h x` that share less the key and copy (INFERRED about 250
instructions on a hit and 100 on a miss). IL3 measures `h`; until then:

<details>
<summary>Full numbers: expected saving by hit rate, 3 rows (INFERRED from the shares measured at ea0073ad)</summary>

| Hit rate `h` | Heuristic Commander decision | Depth-32 search decision |
|---|---|---|
| 0.25 | about 4,200 of 38,965 (11%) | about 2,900 of 39,180 (7%) |
| 0.50 | about 8,500 (22%) | about 5,800 (15%) |
| 0.75 | about 12,800 (33%) | about 8,800 (22%) |

</details>

The `Supply` cache alone saves the second and later full walks of one decision
(potential walks are 2,637 of a heuristic decision, 6.8%, and 2,222 of a depth-32
one, 5.7%, measured at `ea0073ad`); INFERRED 1 to 3%. Each lane measures on
`policy_heuristic` and `search_sim_cmdr_d32_fork` and on the gated rows; a lane
whose row would rise more than the 0.25% budget stops and says so. `legal@4` and
`legal@8` list stub cards over a fixed state, so after the change they measure a
hit; `real_cmdr_game@4` and `real_cmdr_whole@4` measure the mix.

**The lanes** (views first, memo last): IL7 the layout records, IL8 the
regions, the key and fork, IL9 the cached `Supply`, IL10 the memo, IL11 the
oracle over the Commander games. IL9 waits for IL1, IL4 and IL5, which edit
`afford.rs` and `potential.rs`; none of them edits a file IL1, IL2 or IL3 edits
before those land.

#### Proposed revision: per-seat listing generations

**Status: proposed for owner review (2026-12-04), not the design of record.**
Until the owner approves it, "The key" above (D-IL1) stands and nothing in this
subsection is built. On approval it replaces "The key", the last two sentences
of "Tuning, after IL3", the `key` note of `05-listing-memo`, the glossary's
**listing memo** row, the 01 ledger row of `mana_potential` and the fork
sentence of "Cost and allocation", and IL8 and IL10 take the lanes below. The cached `Supply` keeps its stamp unless decision 4
says otherwise.

```mermaid
flowchart LR
  E["emit: an event folded"] --> W["bump the listing generations<br/>of what it wrote"]
  C["ce rebuild that changed"] --> W
  P["priority listing, seat s"] --> K{"seat s word + board word<br/>+ CHARS_OUT and the<br/>timing bit unchanged?"}
  W -.-> K
  K -->|yes| R["replay the fill's pulls,<br/>push the memo's codes"]
  K -->|no| L["list from nothing,<br/>fill the memo"]
```

**Why the stamp cannot hit.** Facet generations are game-wide, while a seat's
listing reads mostly its own things. IL3's census
(`crates/gx-bench/tests/activation_listing.rs:264-507`, #1882, measured at
a947fce73) played the two four-seat Commander games of `policy_cost::verify`:

- No priority decision kept every facet generation but `CONTROL` and `TURN`: 0
  of 1,602 (heuristic seats) and 0 of 1,843 (random seats).
- The seat's list equalled its previous one at 1,321 (82.46%) and 1,526 (82.80%)
  of them: the ceiling for any key.
- Among those repeats `COMBAT` moved at 727 and 656, `TAPPED` at 615 and 608,
  `ZONE` at 506 and 580. The stamp keeps all three, so it hits at most 594 of
  1,602 heuristic listings (37%); INFERRED far fewer, since `TALLY` and
  `CONTROL_SINCE` move about as often.

Any draw, tap or zone move by any seat moves the stamp. This revision keys a
seat's memo on counters that only what its listing reads can move.

**The read audit.** Every fact the three memoised segments (mana abilities,
casts, other activations; `crates/gx-core/src/control/priority.rs:646-663`)
read falls in one of five classes, traced at f44d59f4d:

- **program**: the `Program` and the `Env` flags read from it once
  (`crates/gx-core/src/control/env.rs:51-63`), constant for a game;
- **timing**: the active seat, the step cursor and an empty stack, read only
  through the timing bit, and the turn number and turns taken, which only
  `TurnBegin` moves;
- **own** (seat s): s's hand, library and graveyard, the public objects s owns
  or controls (the store's `CONTROLLER` or the layer-2 controller of their
  `chars` entry), and s's seat record;
- **board**: what a listing reads of public objects its seat neither owns nor
  controls, and of the store's pools;
- **views**: `chars` (its output generation `CHARS_OUT`), `ce`, and the views
  built from own and board facts and `chars` (`sba_cand`'s activation sets,
  `trig_index`'s mana-trigger rows, `repl_index`'s tap prohibitions).

<details>
<summary>Full numbers: the read audit, 22 rows</summary>

| # | Read | Where (`crates/gx-core/src/control/`) | Facts | Class | Word that moves |
|---|---|---|---|---|---|
| 1 | the `sba_cand` closure | `priority.rs:622` | `ce`, `chars`, `sba_cand` with the activation sets | views | `CHARS_OUT`; `board` (rule 6); rows 4, 15 |
| 2 | the seat with priority | `priority.rs:80-87`, `624` | header `HOLDER` | | none: one memo per seat |
| 3 | empty stack, split second | `priority.rs:554-608`, `625-628` | the stack segment; each stack object's card, face and `base`; live `ce` records; `chars` keywords (CR 702.61a) | timing, board | timing bit; `board`; `CHARS_OUT` |
| 4 | any mana or other ability | `priority.rs:629-635` | the seat's activation sets; the program | own | `seat[s]`; `CHARS_OUT` |
| 5 | cast permissions | `cast/list_help.rs:28-35`, `cast/origin.rs:110-227`, `cast/origin/turn_permit.rs:47-74` | program flags; `CAST_THIS_TURN` rows naming the seat; its graveyard; exile (CR 601.3) | own, board | `board` (`LINK`; graveyard and exile are public) |
| 6 | the cards walked | `cast/list_help.rs:98-106` | the seat's hand, its commanders in the command zone (CR 903.8), its cards on an adventure in exile (CR 716.3d) | own, board | `seat[s]`; `board` |
| 7 | turn bound | `cast.rs:350`, `cast/turn_bound.rs:40-46` | the seat's `turns_taken` (CR 601.3) | timing | rule 1 (`TurnBegin`) |
| 8 | legendary spell | `cast.rs:363`, `cast/legend.rs:40-50` | the seat's legendary creatures and planeswalkers (CR 205.4e) | own | `seat[s]`; `CHARS_OUT` |
| 9 | sorcery timing, flash grants | `cast.rs:366-372`, `cast/flash.rs:30-49`, `player_rules.rs:65-130` | active seat, step cursor, stack (CR 307.5); the seat's permanents' player rules (CR 702.8a) | timing, own | timing bit; `seat[s]`; `CHARS_OUT` |
| 10 | targets | `cast.rs:381`, `../target.rs:86-125`, `crates/gx-prog/src/filter.rs:393-472` | candidates' zone, incarnation, phasing, store controller; their `chars`; each filter's `self_reads` and `ctx_reads`; the live seats; hexproof player rules (CR 601.2c, 115.1) | board | `board`; `tapped` and `combat` by the program's reads; `CHARS_OUT`; rule 1 (`SeatLeaves`) |
| 11 | cost modifiers | `cast.rs:386`, `cast/costmods.rs:87-170` | battlefield statics: phasing, card and face, Class level, `chars` controller and `LOST_ALL`, counters, chosen values (CR 601.2f) | board | `board`; `CHARS_OUT` |
| 12 | potential and pool | `cast.rs:236-260`, `activate/potential.rs:508-512`, `activate/potential/manatrig.rs:45` | the seat's mana sources and pool; its mana-trigger rows (CR 601.2g, 605.1b) | own, views | `seat[s]`; `board` (sources' zone and card; `DELAYED`) |
| 13 | tap prohibitions | `activate/costs/tap.rs:139-171` | `repl_index` rows that keep the seat's permanent untapped (CR 614.17c) | views | `board` (their sources; `SHIELDS`) |
| 14 | commander tax, convoke | `cast.rs:414-418` | the seat's commander part; its untapped creatures and their colours (CR 903.8, 702.51a) | own | `seat[s]`; `CHARS_OUT` |
| 15 | activators walked | `activate/listing.rs:65-122`, `activate/walk.rs:41-110` | the seat's activation sets; each member's zone and status bits | own | `seat[s]` |
| 16 | abilities decoded | `activate.rs:140`, `activate/listing.rs:107-117` | granted abilities and `LOST_ALL` in `chars` | views | `CHARS_OUT` |
| 17 | Class level, colour identity | `activate.rs:262-267` | the source's `ctl_base`; the seat's commander identity | own | `seat[s]` |
| 18 | ability timing and targets | `activate.rs:274-276`, `activate/targets.rs:44-85` | as rows 9 and 10 (CR 602.5d) | timing, board | as rows 9 and 10 |
| 19 | `{T}` | `activate.rs:287`, `activate/pay.rs:22-38` | the source's tapped and summoning-sick bits; `chars` creature and haste (CR 302.6) | own | `seat[s]`; rule 1 clears sickness |
| 20 | other costs | `activate.rs:291`, `activate/costs/requires.rs:48-60`, `activate/costs/loyalty.rs:80`, `107-111` | the seat's permanents, counters, life and starting life; loyalty's once-a-turn link and the turn number (CR 606.3) | own, timing | `seat[s]`; rule 1 |
| 21 | affordability | `activate.rs:295-298` | as rows 12 and 13 | own, views | as rows 12 and 13 |
| 22 | hand abilities | `activate/listing.rs:46-63`, `activate/hand.rs` | the seat's hand | own | `seat[s]` |

</details>

What no listing reads:

- Another seat's hand or library. The permissions walk only the seat's own
  graveyard and exile (row 5), and targets are public objects and seats (row 10).
- Another seat's record, but for the header's `left` byte
  (`crates/gx-core/src/control/mod.rs:524-534`, moved only by `SeatLeaves`) and
  its permanents' player rules: not its life, pool, counters, tallies or
  commander damage.
- `TAPPED` and `COMBAT` of another seat's object, but through a filter that
  reads them; its `DAMAGE`, `DEATHTOUCHED`, `TIMESTAMP`, `CONTROL_SINCE`,
  `HISTORY` and `PILE`, never (timestamps reach a listing only through `ce` and
  `chars`).
- `TURN`, `TURN_PLAN` and `CONTROL` but as above; `RNG`, `PENDING`, `LKI` and
  `KNOWN` at all: no view reads them (`crates/gx-state/src/event/emit/derived/reads.rs:12-89`),
  and no listing module names their fields (a search of `control/cast*`,
  `control/activate*`, `priority.rs`, `target.rs`, `filter_cx.rs`, `mana*` and
  `legal.rs` at f44d59f4d). The oracle below is what holds this.

**The filter gap.** The `tapped` and `combat` words are summed only by a
program whose filters read those facets, so the key rests on the filters'
read-sets. `Filter::with_reads` (`crates/gx-prog/src/filter.rs:393-472`) adds
no facet for two atoms that read store state:

- `COMMANDER` (`filter.rs:443`) reads the slot's commander marker and its token
  and copy bits (`Candidate::commander`, `filter.rs:501-504`; CR 903.3, 903.3a).
  The marker is a physical field `Shuffle` permutes (`CHARS_BASE`, D20) and the
  bits are set as the object is created (`ZONE`). INFERRED from D20 and the
  write-sets; the lane checks the folds that write `cmdr`.
- `ATTACKING_SEAT` (`filter.rs:446`) reads the combat table's defender
  (`filter.rs:690`; CR 508.1b): `COMBAT`.

The fix the key needs:

```rust
atom::COMMANDER => own |= f::ZONE | f::CHARS_BASE,
atom::ATTACKING_SEAT => own |= f::COMBAT,
```

`ZONE` and `CHARS_BASE` are board facets every key sums, so only
`ATTACKING_SEAT` changes a key: without the fix, a program whose only `COMBAT`
reader is such a filter would leave `combat` out and keep a stale list across a
declaration. The gap reaches a reader on main as well: `ce::delta::status_scoped`
(`crates/gx-view/src/ce/delta.rs:676-695`) sets `STATUS_SCOPE` only for a part
filter whose `self_reads` meet `TAPPED | COMBAT`, so a static whose filter tests
the seat a creature attacks is not re-walked when combat status alone moves
(CR 611.3a; INFERRED from the code, not reproduced). The fix lands first, in
its own lane, with a scenario.

**The key.** For seat s, read once after the `sba_cand` pull (`priority.rs:622`)
and before the listing:

```text
key(s) = sealed(seat[s] + board + T x tapped + C x combat + CHARS_OUT)
         with the seat's timing bit beside it in flags bit 0
T, C   = 1 when the program's listing filters read TAPPED, COMBAT; else 0
```

- `seat[s]`, `board`, `tapped` and `combat` are the **listing generations**
  (proposed term, below): u32s in `derived` that only go up within a game
  epoch (D11).
- T and C come from one new `Program` method: the union of `self_reads` and
  `ctx_reads` over every filter a listing evaluates (spell and ability targets,
  cost legs, cost modifiers, player rules). Its default body returns both, so a
  program that does not implement it sums both words.
- `CHARS_OUT` (`crates/gx-view/src/derive.rs:75`) stays game-wide. It moves only
  when a chars field of some entry changes (`crates/gx-view/src/chars.rs:544-547`,
  `chars/patch.rs:102-147`): never on a tap or a zone move alone.
- `CE_RECORDS` is not summed: every `CeAdd` and `CeEnd` bumps `board` (rule 5).
- The timing bit stays as above. Words that move during the listing (none can:
  the closure is fresh and the listing writes nothing) leave a stored key that
  never matches again: a miss, never a wrong hit.

**Which writes bump which word.** `emit` already marks the slots and seats an
event wrote (`Touched`, `crates/gx-state/src/event/emit/mod.rs:299-315`; the
marks at `mod.rs:641-672`). The listing generations ride those marks, after
`bump_stale` (`mod.rs:634`):

1. `TurnBegin`, `GameSetup`, `Restart`, `SeatLeaves`, `GameOver` and rollback
   (`crates/gx-state/src/event/emit/marks.rs:592`) bump every word: they move the
   turn facts, every seat's summoning sickness (`emit/control.rs:490-527`) or the
   live seats. So do the kinds whose writers are reserved (`OwnerChange`,
   `StickerPut`, `StickerRemove`, `SeatSetup`, `SubgameBegin`, `SubgameEnd`,
   `MarkerPass`, `MarkerDrop`; facets `OWNER` to `NEST`), until the lane that
   builds each writer classifies it.
2. A marked slot whose write meets the **listed facets** (every facet but
   `TURN`, `TURN_PLAN`, `CONTROL`, `RNG`, `PENDING`, `LKI`, `KNOWN`) bumps the
   seat words of its owner, its store controller and the controller its
   committed `chars` entry holds (the `controller` nibble of `06-ch-entry`).
3. When that slot is in a public zone before or after the fold
   (`ZoneKind::is_public`, `crates/gx-state/src/zone.rs:99-107`), the write also
   bumps `board` if it meets the **board facets**, `tapped` if it meets
   `TAPPED`, and `combat` if it meets `COMBAT`. `Touched` gains the zone the
   slot left (the fold's `MovePlan.from`, `mod.rs:319-327`), so a move from a
   public zone into a hand or library bumps `board`.
4. A marked seat bumps its own word, and `board` when the write meets
   `DESIGNATION` (the monarch, the initiative, the city's blessing).
5. An event that marks no slot and no seat goes by its kind: `board` when it
   writes a pool a listing reads (stack words, pending triggers, `ce` records,
   links, shields, delayed records), `combat` when it clears or writes the
   combat header, the named seat's word when it writes a seat-held fact
   (`DamageDealt`'s commander damage and tally), and nothing for the kinds that
   write only facets outside the listed set. By kind, not by write-set, because
   a static write-set is a union: every `Draw` carries `STACK` and `CE` in
   `MOVE` and writes neither.
6. Outside `emit`: a `ce` rebuild that changed its entries or records
   (`crates/gx-view/src/ce.rs:628-636` sets `CHANGED`) bumps `board`.

The board facets are `ZONE`, `INCARNATION`, `ORDER`, `CONTROLLER`, `OWNER`,
`CHARS_BASE`, `FACE_DOWN`, `PHASING`, `COUNTERS`, `ATTACH`, `DESIGNATION`,
`STACK`, `CE`, `LINK`, `SHIELDS` and `DELAYED`. Rule 2 reads the `chars`
controller because the activation sets and cost modifiers go by the layer-2
controller (`crates/gx-core/src/control/activate/walk.rs:16-26`,
`cast/costmods.rs:119`), and a seat may control through layer 2 a permanent
another seat controls in the store. The committed entry is the controller every
key saw: a refresh that changes it moves `CHARS_OUT`, which every key sums.

<details>
<summary>Full numbers: which events bump which listing generation, 11 rows</summary>

| Events | What they write | Words bumped |
|---|---|---|
| `PriorityTo`, `StepEnd`, `FramePush`, `FramePop`, `FrameSet`, `ChoiceMade`, `SetDecision`, `MarkOpen`, `MarkClose`, `SaveLine`, `TargetLki`, `EmptyBatch`, `AddTurn`, `AddStep`, `SkipNext`, `DropTurn`, `Chance`, `Reveal`, `LookAt`, `Conceal`, `PendingLki` | `TURN`, `TURN_PLAN`, `CONTROL`, `RNG`, `KNOWN`, `PENDING`, `LKI` | none |
| `StepBegin` | `TURN`, `TURN_PLAN`; `COMBAT` only when it clears the combat header (`emit/derived.rs:98-102`) | `combat` when it clears |
| `TurnBegin`, `GameSetup`, `Restart`, `SeatLeaves`, `GameOver`; rollback; the reserved kinds of rule 1 | turn facts, sickness, live seats, anything restored | every word |
| `Draw`; `Shuffle`, `LibraryOrder`, `LibraryRandomBottom`; a `ZoneMove` between a hand and a library | hidden-zone slots of seat t | `seat[t]` |
| `Tap`, `Untap` of a permanent | `TAPPED` | `tapped`; its seat words |
| `DeclareAttacker`, `DeclareBlocker`, `RemoveFromCombat`, `ReselectAttack`, `CombatSnap` | `COMBAT`, `HISTORY` | `combat`; the creature's seat words |
| `MarkDamage`, `ClearDamage`, `DeathtouchSeen`, `Act` | `DAMAGE`, `DEATHTOUCHED`, `HISTORY` | the object's seat words |
| `AddMana`, `SpendMana`, `EmptyPool`, `GainLife`, `LoseLife`, `Tally`, `CastCommitted`, counters on a seat, a commander's combat `DamageDealt`, `SbaChecked`, `TailOwed` | seat-held facts | `seat[t]` |
| `ZoneMove`, `PushSpell`, `PushAbility`, `PopStack`, `CopyStack` with a public end; `Attach`, `Unattach`, `ControlChange`, `PhaseOut`, `PhaseIn`, `TurnFaceUp`, `TurnFaceDown`, `SetFace`, `Designate`, `Undesignate`, `StackWord`, `TriggerPut`; counters on a public object | board facets of a public slot | `board` (and its seat words) |
| `CeAdd`, `CeEnd`, `LinkSet`, `LinkClear`, `ShieldAdd`, `ShieldUse`, `ShieldEnd`, `DelayedAdd`, `DelayedEnd`, `TriggerPend`, `GroupLki`, `SourceLki` | the pools a listing reads | `board` |
| a `ce` rebuild that changed (rule 6) | `ce`'s entries | `board` |

</details>

So a round in which every seat passes moves no word, and neither does a step
change; the seat's next listing hits unless its timing bit flipped. A draw moves
only the drawer's word. A tap moves the tapper's seat words, and `tapped` only
for a program whose filters read `TAPPED`. A land play, a cast, a resolution or
a death moves `board`, and every seat misses once.

**Why a hit is exact.**

1. Coverage: every read in the audit is a program constant, the timing bit, a
   turn fact only rule 1 moves, an own fact (rules 2 and 4 bump `seat[s]`), a
   board fact (rules 3 to 5), `chars` (`CHARS_OUT`) or `ce` (rule 6). The
   activation sets, the mana-trigger rows and the tap prohibitions are
   functions of own and board facts and `chars`.
2. Monotone: each word only goes up, so the sum moves whenever a word it covers
   moves, the stamp's own argument above; `sealed` is never 0.
3. One world: fork zeroes the memo keys, so a fill and a hit with no fork
   between them read one buffer's words.
4. Deterministic: the listing writes no store byte
   (`crates/gx-core/src/control/cast/list_help.rs:133-134`). Equal inputs give
   the same codes in the same canonical order (`priority.rs:609-669`), which a
   hit pushes.
5. The same counters. `env.mana_approx` is the only `Env` counter a listing
   moves (`activate/potential/slot.rs:203`, `cast/convoke.rs:648`): the fill
   stores what its listing added (`approx`, below) and a hit adds it again. A
   listing that stalled is not stored. The fill records the views its listing
   pulled past `sba_cand` (`trig_index`, `potential/manatrig.rs:58`;
   `repl_index`, `costs/tap.rs:143`) and a hit pulls them too, so `derived`
   outside the memo and the `Supply` entries equals a listing from nothing.

**The bytes.** The words go in `mana_potential`'s reserved tail, after the
cached `Supply` entries. No view-generation word is free (03 "Incremental
behaviour": word 14 is `SLOT_HIGH`, word 15 the fresh mask).

<details>
<summary>Full numbers: where the listing generations sit, 6 rows</summary>

| Region | Bytes | Four seats | Eight seats |
|---|---|---:|---:|
| `mana_potential` region (01 ledger) | 1,568 x N + 4 x S | 8,832 | 17,664 |
| activation sets, kept (`act_sets::bytes`) | 3 x N x (S/8 + 8) + 3 x S + S/8 + 8 | 3,064 | 8,040 |
| `Supply` entries | 368 x N | 1,472 | 2,944 |
| listing generations, at byte 3,064 + 1,472 and 8,040 + 2,944 (8-aligned) | 48 | 48 | 48 |
| still reserved in `mana_potential` | rest | 4,248 | 6,632 |
| `derived` growth | | 0 | 0 |

</details>

The layout files have no "proposed" marker, and a record there is generated
into `gx-state` and locked for good (`docs/hld/spec/layouts.lock`), so
`docs/hld/layouts/` is unchanged until approval. On approval the lane adds this
record as `05-listing-gens.toml` and runs `tools/spike/freeze_check.py --write`:

```toml
[record]
name = "05-listing-gens"
title = "Listing generations: the words a listing memo key sums, 48 bytes, in mana_potential after the cached Supply entries (D-IL1)"
size = 48
offsets = true
fields = [
  { name = "seat[8]", bytes = 32, type = "u32 x 8", kind = "dirty", note = "one per seat: writes to what that seat's listing reads of its own; seats past N stay 0" },
  { name = "board", bytes = 4, type = "u32", kind = "dirty", note = "board-facet writes to public objects, pool writes a listing reads, and ce rebuilds that changed" },
  { name = "tapped", bytes = 4, type = "u32", kind = "dirty", note = "TAPPED writes to public objects; summed only when the program's listing filters read TAPPED" },
  { name = "combat", bytes = 4, type = "u32", kind = "dirty", note = "COMBAT writes; summed only when the program's listing filters read COMBAT" },
  { name = "reserve", bytes = 4, kind = "reserve" },
]
```

and edits three fields of `05-listing-memo.toml`, carving the 1-byte reserve
at byte 5 (the lock allows a carve; size and offsets stay):

```toml
  { name = "key", bytes = 4, type = "u32", kind = "dirty", note = "sealed sum of the seat's listing generations (seat and board; tapped and combat when the program reads them) and CHARS_OUT; 0 = empty" },
  { name = "flags", bytes = 1, type = "u8 bits", kind = "index", note = "bit 0 the seat's sorcery-timing bit at the fill; bit 1 the fill pulled trig_index; bit 2 it pulled repl_index" },
  { name = "approx", bytes = 1, type = "u8", kind = "index", note = "what the fill's listing added to env.mana_approx, which a hit adds again; a listing that added 255 or more is not stored" },
```

`05-cast-cand.toml` and `05-mana-potential.toml`, the retired records, stay as
they are; `05-seat-supply.toml` changes only under decision 4.

- **Fork** copies the 48 bytes (one more copy beside the activation sets',
  `crates/gx-state/src/fork.rs:366-372`) and still zeroes the child's `2 x N`
  key words. Leaving them is exact too, because the keys are zeroed
  (decision 5). The fork tests (`fork_extent`,
  `fork_cost::a_fork_carries_the_counted_regions`) gain the extent.
- **Rollback** bumps every word (rule 1), so a state rolled back to never
  matches a key filled after the mark.
- **Blob import** starts a new epoch with `derived` zeroed (12, import row):
  every word and every key is 0, and a key of 0 never matches.
- **Reaching the words.** `DerivedRegions` (`crates/gx-state/src/event/emit/regions.rs:159-170`)
  gains the record's slice, so `emit` and rollback bump through it; the `ce`
  hook writes it through `Parts::mana_potential` (`crates/gx-view/src/derive.rs:300`).
  Rule 2 also reads one `chars` byte from `emit`: a read, not a derive (D4).

**The oracle.** I8 for the memo, in four checks, the first two landing with the
words and before any memo read:

- **Consecutive listings.** `listing_reuse_census` and the Commander search sims
  check, at every priority decision, that a seat whose key equals its key at its
  previous priority decision posts the same list. This needs no memo.
- **Attribution table.** A `gx-state` test asserts a class for every event kind
  in `docs/hld/spec/events.toml`, equal to the table above, and that the board
  facets cover every facet a filter atom can read but `TAPPED` and `COMBAT`; a
  new kind or atom fails it until classified.
- **Every hit**, in debug builds: the three listings run again with the memo off
  into a local buffer and must give the same codes (the oracle above), and `derived`
  outside the memo and the `Supply` entries must equal a fork that listed from
  nothing (check 5 of the exactness list).
- **`listing_memo_oracle`** as above: every seat re-listed at every priority
  pose of the two Commander games and the search sims, which fork and roll back.

Registered mutants, each caught by the first check: drop the seat bump of `Tap`,
drop rule 6, and drop `Touched`'s from-zone.

**The census.** `listing_reuse_census` (`activation_listing.rs:504`) gains, once
the words exist, one key column beside the stamp columns: decisions whose key
equals the seat's previous one, those that also repeat the list (the hit rate
`h` the memo would get), those whose list moved under an equal key (must be 0:
the consecutive check), and which word moved when the list repeated and the key
did not, to direct tuning.

**Expected hit rate, INFERRED.** About 40 priority listings a turn in the
heuristic game if it reaches its 40-turn cap (`policy_cost::TURN_CAP`,
`crates/gx-bench/src/policy_cost.rs:51`).

<details>
<summary>Full numbers: misses a turn by cause, heuristic game, 5 rows (INFERRED)</summary>

| Cause | Misses a turn | Who misses |
|---|---:|---|
| `TurnBegin` (rule 1) | 4 | every seat, once |
| the active seat's draw | 1 | the active seat |
| timing-bit flips into and out of the main phases | 2 to 4 | the active seat |
| `board` moves: a land, a cast and its resolution, a death | 8 to 16 | up to every seat, once per move between its listings |
| total | 15 to 25 of about 40 | h about 0.40 to 0.60 |

</details>

The random game, whose lists are pass-only 85.24% of the time (IL3), should hit
more; a search sim misses each seat's first listing after every fork. The
census measures `h` before the memo is built.

**Cost and gain.** The listing is 24.4% of a decision's instructions in the
round-2 perf pass (Callgrind, measured at `977914509` on branch `perf/stack-2`,
not on main, not re-measured here: 16,937 instructions a decision; the cast
listing 15.11%, the activation listing 9.27%). A hit saves that listing and
pays the key and the push.

<details>
<summary>Full numbers: cost per operation, 8 rows (INFERRED unless a byte count)</summary>

| Item | Cost |
|---|---|
| `derived` bytes | 48 carved from reserved `mana_potential` bytes, 1 carved from the memo header; growth 0 |
| store bytes, event kinds, facets | none |
| `emit`, an event writing no listed facet | one mask test, about 2 instructions |
| `emit`, a marked write | a zone, owner, controller and one `chars` byte loaded, up to three seat adds and three word tests: about 10 to 15 instructions |
| fork | 48 more bytes copied; the `2 x N` key zeroing 05 already has |
| key, every listing | five or six word loads, the sum, `sealed`, two compares: about 20 instructions |
| hit | the key, the recorded pulls (a mask test each when fresh), `approx`, a push per code: about 30 plus 5 a code |
| miss | the listing as today, the key, the codes and the 16-byte header copied: about 30 plus 2 a code |

</details>

With overhead of about 0.3% to 0.6% of a decision (`emit` under 0.3% at a few
marked writes a decision, plus the key and the copies), the saving is about
`h x 24.4%` less the overhead: about 9.4% at h = 0.40, 11.8% at 0.50 and 14.2%
at 0.60, at most about 19.7% at the 82% ceiling. All INFERRED. The design pass
estimated 11.5% to 15% at h = 0.50 to 0.65.

**Lanes.**

- **IL8a** the filter read-set fix, its scenario and the atom test.
- **IL8b** the record and lock lines, the `DerivedRegions` slice, rules 1 to 6,
  `Touched`'s from-zone, the fork copy, the `Program` read method, a
  `listing_key(seat)` function, the attribution test, the census key columns
  and the consecutive check. It reads no memo, and it measures `h`.
- The owner's go or no-go on the measured `h` (decision 3).
- **IL10** the memo's fill and read, with `approx` and the pulled-view bits.
- **IL11** the every-hit check and `listing_memo_oracle`.

IL9 (the cached `Supply`) is independent and takes this key under decision 4.

**Owner decisions.**

1. Replace D-IL1's stamp with the listing generations, or keep the stamp. Kept,
   IL10 should not be built: IL3 bounds the stamp's hits as above.
2. Accept that the every-hit check compares `derived` outside the memo and the
   `Supply` entries, not the whole of it: a hit replays the fill's pulls, so
   every other view is as a listing from nothing would leave it.
3. The bar IL8b's census must clear before IL10. Proposed: `h` at least 0.30 in
   the heuristic game; break-even is INFERRED at about 0.01 to 0.03.
4. Whether the cached `Supply` takes the same key. Its reads (rows 12 and 13)
   are a subset of the listing's, so `seat[s] + board + CHARS_OUT` is exact for
   it, where the stamp 05 gives it would miss across every tap.
5. Fork copies the 48 bytes (proposed: they act as generations, which fork
   copies) or leaves them; both are exact.

Not decided now, each after IL8b's census: a `chars` output word per seat in
place of the game-wide `CHARS_OUT`; graveyard writes bumping `board` only for a
program whose filters target a graveyard; dropping the `DYN` `OTHER` bypass,
which rule 6 may make unneeded (`always_refresh`,
`crates/gx-view/src/derive/dynamic.rs:43-46`, rebuilds `ce` at every pull).

**Additive or not.** The bytes are additive: 48 reserved bytes of
`mana_potential` and one reserve byte of the memo header are carved; `derived`,
the store, the event kinds and the facets do not change. That is the class of
change the owner pre-approved on 2026-11-29 for reserve bytes, to be listed at
the wave's end; the layout files stay protected paths, so the pull request
still needs `owner-ok`. The design is not: it replaces the D-IL1 key the owner
recorded, adds attribution work to `emit` and a field to `Touched`,
and the filter fix changes `self_reads` for two atoms, which `ce`'s status scope
reads today. Decision 1 is the owner's.

**Proposed glossary row** (added on approval):

| Term | Definition | Not | Owner |
|---|---|---|---|
| **listing generation** | One of the u32 words a listing memo key sums, in `mana_potential`'s reserved tail: one per seat, moved by writes to what that seat's listing reads of its own; the board's, moved by board-facet writes to public objects, pool writes and `ce` changes; and the tapped and combat words, summed only by a program whose listing filters read those facets. Only goes up within a game epoch (D11). | a facet generation; a view generation | 05 |

### Cost and allocation

A hit costs the key (a sum of 64 words and one more) and a copy of the seat's
codes; a miss costs the listing as before plus the key and the copy into the
memo. A `Cast` stage costs one feasibility test per offered option.
Allocations: none; every record above is fixed-size in the store, `derived` or
`Scratch`. Fork skips both views' bytes and zeroes `2 x N` key words, so a child
lists each seat once from nothing ([D17](00-decisions.md)).

### Invariants and verify

- A view entry the key calls valid equals a listing (or a walk) from nothing:
  checked at every hit in debug builds and at every priority pose, every seat,
  by `listing_memo_oracle` (I8).
- Offered implies completable: in test builds every `Cast` decision runs the
  exact search on each offered option and fails if one cannot complete.
- A pool unit's restriction class is never dropped between `AddMana`, the
  `Supply` and `SpendMana`.
- After a rollback the store bytes equal those at the mark, and no event of
  the attempt remains in any journal.

### Failure modes

<details>
<summary>Full numbers: failure modes, 13 rows</summary>

| Case | CR | Handling |
|---|---|---|
| A mana ability's trigger or a replacement makes the proposal illegal mid-cast | 601.6, 734 | rollback to the undo mark; the mana from the reversed mana abilities goes with it |
| A cast fails after a mana ability drew, milled, shuffled or revealed library cards | 734.1 | that ability and the earlier mana abilities it spent are kept: rollback re-emits their keep records ([04](04-control-stack.md)) |
| A 13th distinct mana unit in a pool | 106.6 | capacity stall, counted |
| A priority list longer than a seat's memo (636 codes) | 117.3 | not stored: a miss next time, counted |
| Life costs of a leaf exceed the seat's life | 119.4 | the leaf fails; the cast is offered only through a leaf that fits |
| Target-dependent cost terms above the bound | 601.2c, 601.2f | `maybe`; exact search when chosen |
| Mark buffer overflows during a long cast | 734 | capacity stall ([D6](00-decisions.md)), counted, never a fork |
| Coupled sources above the bound | 601.2g | `maybe` verdict; exact search when chosen; listed but proven before the decision is returned |
| Mana of an undefined type | 106.5 | `AddMana` with an empty type adds nothing |
| Spell whose cost is unpayable | 118.6 | not listed unless an alternative cost applies |
| Target became illegal between 601.2c and 601.2e | 601.2e | stage 4 rechecks; rollback |
| A spell cast during resolution cannot complete | 608.2g, 734 | rollback to its own mark; the `CAST` op clears the card from its candidates and offers the rest |
| A divided spec with more targets than shares can cover | 601.2d | stage 2 offers at most as many targets as the total (each needs at least 1) |

</details>

## How the reference engines do it

gorge coverage statuses for CR 601, 602, 605 to 608 (`refs.py --stats 6`):

<details>
<summary>Full numbers: how the reference engines do it, 6 rows</summary>

| Group | follows | partial | unknown |
|---|---:|---:|---:|
| 601 | 15 | 5 | 5 |
| 602 | 14 | 0 | 3 |
| 605 | 10 | 2 | 0 |
| 606 | 3 | 0 | 0 |
| 607 | 4 | 8 | 11 |
| 608 | 19 | 3 | 0 |

</details>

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
| gaussian | one exact matching over the seat's cached supply, bounded exact layer for coupled sources | no | yes up to the bound, then proven when chosen |
| gorge | payment planner builds a witness; sacrificing witnesses replayed on a clone; filter fees tried by every split | yes, for side-cost witnesses | yes, at exponential cost on filter fees |
| Forge (AI) | `payManaCost` with `test=true` walks shards and picks one mana ability per shard | yes, greedy | no: greedy can miss a payment |
| XMage | `ManaOptions` enumerates every distinct total the sources can make; `canPayMinimumManaCost` compares | no | yes, but the option list grows with the product of source choices |
| phase.rs | clones the `GameState` and runs the production auto-tap payer | yes, one clone per probe | yes |

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|
| gorge | [`continueCast`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/cast_begin.go#L1073), [`PotentialPaymentPlans`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/potential_plan.go#L92), [`castWindowProbeUnits`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/cast_window.go#L289) | A cast step machine with a mode switch per alternative cost; offer (`legal.go`) and pay stages read shared helpers by convention | partial | 601: 15 follows, 5 partial, 5 unknown. 601.2g: window opens only when the pool is short, no manual mana, the probe tries every split of a filter fee. 601.2h: objects chosen after the mana window, autopay sources. 106.6: restricted mana was priced unrestricted (LOUD). 608.2b: protection read from the live source, not LKI. |
| Forge | [`PlaySpellAbility.playAbility`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/player/PlaySpellAbility.java#L581), [`CostPayment.payCost`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/cost/CostPayment.java#L136), [`ComputerUtilMana.payManaCost`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-ai/src/main/java/forge/ai/ComputerUtilMana.java#L598) | Charm modes and X chosen before the card moves to the stack ([L624](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/player/PlaySpellAbility.java#L624)); then targets, timing, and `payCost` over cost parts in an order the player picks; failure calls `rollbackAbility` | 601.2 partial; 601.2h correct | Modal choices precede the 601.2a move, so a spell's stack characteristics are absent while modes are chosen. Parts are paid one by one, each refundable. `HumanPlaySpellAbility`, named in the assignment, is now this class (its header keeps the old name). |
| XMage | [`PlayerImpl.cast`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/players/PlayerImpl.java#L1344), [`AbilityImpl.activate`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/AbilityImpl.java#L282), [`getManaAvailable`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/players/PlayerImpl.java#L3592), [`canPlay`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/players/PlayerImpl.java#L3787) | Bookmarks the whole state, moves the card to the stack, then X ([L359](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/AbilityImpl.java#L359)), modes ([L379](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/AbilityImpl.java#L379)), targets ([L432](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/AbilityImpl.java#L432)), mana ([L464](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/AbilityImpl.java#L464)), other costs ([L469](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/AbilityImpl.java#L469)); restores the bookmark on failure | 601.2 partial | X is announced before modes, against 601.2b's order, which matters for 601.4. Rollback is a whole-state restore, correct for CR 734 but a copy per cast. Affordability on a copy with cost modification applied, against an enumerated `ManaOptions`. |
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

<details>
<summary>Every scenario and what it proves: 20 rows</summary>

| Scenario | Proves |
|---|---|
| Two Plains and a Plains-or-Island dual pay `{W}{U}{1}`, but not `{U}{U}{1}` | 601.2g, 118.3, exact matching |
| Mana restricted to creature spells pays a creature but is not counted for an instant | 106.6, `admit::listing` |
| Two snow lands pay `{S}{S}`; a non-snow land does not; a `{1}` reduction leaves `{S}` | 107.4h, 118.7 |
| Mana that can't be spent on generic pays `{W}{U}` of `{2}{W}{U}` but not the `{2}` | 106.6, unit attributes |
| A seat at 1 life cannot use a pay-1-life source and a Phyrexian pip paid with life together | 119.4, coupled search |
| A green elf that taps for `{G}` convokes or makes mana, not both | 702.51a, dual use |
| Spell costing `{2}` less if it targets a creature you control is offered with 2 lands when such a creature exists, and its other targets are not offered | 601.2c, 601.2f, no dead end |
| Cast fails after an invented "{1}, sacrifice: add one mana" artifact, paid for by a land, was put on top of its library by an opponent's invented replacement: the artifact stays in the library, the land stays tapped | 734.1, 605.1a |
| An invented "tap: add one mana, then draw a card" artifact is not offered in the mana window and `mana_potential` does not count it; with priority it goes on the stack | 605.1a, 605.5 |
| Delve cannot exile the card being cast | 601.2a, 601.2h |
| Kicker known before modes are offered; an unaffordable kicked mode is not offered | 601.4, 601.3a |
| Cost reduction of `{1}` on a spell with no generic part reduces nothing | 118.7a, 601.2f |
| Mana ability with a cost that sacrifices the only creature a spell also needs to sacrifice: cast not offered | 601.2h, object legs |
| Target becomes illegal before resolution; other target still affected | 608.2b |
| A source that left the battlefield deals damage using its LKI power | 608.2h |
| Copy of a permanent whose chosen colour was set: the copy reads no choice | 607.5a |
| Loyalty ability activated twice in a turn: second not offered | 606.3 |
| Planned: divided damage over three targets; one becomes illegal; the other two take their shares | 601.2d, 608.2b |
| Planned: a cascade card is cast free from the `Resolve` frame; its triggers wait until the resolution ends | 608.2g, 118.9 |
| Planned: change the target of a divided spell; the shares stay with their index | 115.7a, 115.7f |

</details>
