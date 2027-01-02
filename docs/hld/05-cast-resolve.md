# Casting, activating and resolving

Casting and activating are one resumable frame of nine stages, and resolving is a second frame that rechecks targets and runs the routine. A legal-completion check over two views replaces any payment simulation.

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
<summary>Full numbers: rules designed here, 7 rows</summary>

| CR | Designed here | Rules doc |
|---|---|---|
| 600, 601.2a to 601.2i, 601.3 to 601.8 | `Cast` frame stages, the no-dead-end rule, rollback to the undo mark | [600-601-casting.md](../rules/600-601-casting.md) |
| 602, 605, 606 | `Activate` frame, mana abilities without the stack, loyalty | [602-activating.md](../rules/602-activating.md), [605-606-mana-loyalty-abilities.md](../rules/605-606-mana-loyalty-abilities.md) |
| 607 | linked-ability records | [607-linked-abilities.md](../rules/607-linked-abilities.md) |
| 608, 609, 610 | `Resolve` frame, target recheck, LKI reads, effects | [608-resolving.md](../rules/608-resolving.md), [609-610-effects.md](../rules/609-610-effects.md) |
| 106, 118 | mana pool, mana units, restrictions, cost parts, cost totals | [106-mana.md](../rules/106-mana.md), [118-costs.md](../rules/118-costs.md) |
| 701.2, 701.5, 701.18 | activate, cast and play as keyword actions | [701-moving-cards.md](../rules/701-moving-cards.md) |
| 702.47, 612.10 | splice casting records, stage-1 reveal and order, mark-ordered part walk, the marks of a copy | [702-a-costs.md](../rules/702-a-costs.md), [611-612-continuous-and-text.md](../rules/611-612-continuous-and-text.md) |

</details>

## HLD

### Context

![Cast and activate flow across gx-view, gx-core and gx-state.](img/05-cast-crates.svg)

`legal`'s priority listing reads a seat's casts and activations from its
`cast_cand` memo while the memo's key holds, and lists them from nothing (and
stores them) otherwise. The listing and the `Cast` frame ask one feasibility
function (`afford::pays` over `mana::pays`), so they cannot disagree. On the plain path (no cost modifiers, flexible pips, command-zone commander or {X}) the listing tests the pay before the target search, once the seat's potential is filled; the answer is the same conjunction in the other order. The frame
opens the undo mark at 601.2a and closes it at `CastCommitted`.

### Flow

![States of a cast from Propose through announcement, targets, check, total, costs, mana window and pay to commit or rollback.](img/05-cast-stages.svg)

The priority listing has already checked the 601.3 permission. The undo mark is opened
before `PushSpell` (601.2a), so rollback removes the spell from the stack too.
Announce walks kickers, gift, modes, alternative and additional costs, X and
hybrid splits (601.2b); targets (601.2c) and division (601.2d) follow; Check
is 601.2e and 601.6, and there, before a cost can take a target or what hears it
away, "becomes the target" and ward are heard (603.2, 702.21a), their triggers
pending inside the undo mark (an `Activate` frame does it as its targets end,
602.2b); Total locks the cost (601.2f); the cost stage's tap part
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
the cast's undo mark. It asks only when both ways can be paid; whether the
printed cost can is tested as the listing tests it, a walk for this payment alone
included (`kick::Pay::pays_total`), so a listed cast is never sent to an
alternative nothing can pay; the mana way of a required cost choice
(`cast::required_cost`), a kicker, each further multikicker and each further mode
with a cost are tested the same way. Stage `TOTAL` then locks the record's `pips` through
`origin::base` (CR 118.9, so every later cost modifier works on the
replacement), and stage `COSTS`, after `PAY` (601.2g), pays the record's `alt` leg: a
`leg::TAP_UNTAPPED` leg offers one `Choose` per pick among the untapped
permanents the caster controls that pass its filter, emits each `Tap` at once
in the cast's undo mark (CR 601.2h), and abandons the cast when fewer
candidates remain than picks are owed (CR 118.6). A cast that did not take the
alternative pays one `flags` test, and a face with no such record one more.
Stage `COMMIT` writes `facts::id::ALT_COST` (which cost it is: `gx_prog::casting::alt`) on the
stack object; `facts::CARRY_MASK` keeps it on the resolved permanent. The
listing still offers one way to cast the card: a caster able to pay only the
alternative is not handled.

![Sequence of one cast between seat, Cast frame, feasibility, mana, journal and store.](img/05-cast-sequence.svg)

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
| Dead ends | An option is offered only if a completion stays feasible. The store's fixed size counts too: while no object slot is free, a priority list leaves out every activated ability, which would become an object on the stack (602.2a); mana abilities (605.3b), casts (the card keeps its slot) and passing need none and stay, so the game goes on. Each such listing is counted (`mutant::limit`, `R-CAP-1a`), never silent (#6931). The undo buffer's size counts as well: a payment window short of room for the rest of the payment leaves out a mana ability that nothing but mana limits, counts it, and still lists every other source and the way to pay or to take the cast back (`activate::room`, 01 "Failure modes", #6666) | Let the seat walk into an illegal proposal and roll back | CR 601.3a allows look-ahead; rollback becomes the rare path (601.6). gorge's partial rows on 601.2g and 601.5 come from offer and pay reading different code |
| Rollback | The journal's undo mark, opened at 601.2a and closed at `CastCommitted` ([D6](00-decisions.md)); no compensating events | A second undo log in the store; snapshot the whole state (XMage `bookmarkState`); hand-written per-cost refunds (Forge `refundPayment`) | One mechanism in every journal mode, `NoJournal` included; the events are already the only mutations. CR 734, 601.2e |
| Restricted mana | A mana unit is (type, attributes, restriction class) in the pool, in `mana_potential` and in payment; up to 255 restriction classes per program (63 card-type pairs, 64 rows of `Program::mana_only`) and 12 distinct unit keys per seat at once, a capacity stall beyond | Price ignoring restrictions, check at spend (gorge's LOUD 106.6 gap); 4 classes per program | One unit type for all three makes the gap impossible; a Commander board holds a handful of restricted sources at once, the program holds many. CR 106.6 |
| Snow and per-pip restrictions | Two unit attributes: snow (pays `{S}`) and pays-generic (clear for mana that can't be spent on generic costs); the matching takes them as unit attributes | A seventh and eighth mana type (4,096-cell zeta); check at spend | Snow is not a type (107.4h) and the restriction is per pip, not per spell, so both are attributes of the unit; six reserved attribute bits leave room (D23). CR 107.4h, 106.6 |
| Coupled non-mana costs | Convoke and improvise candidates that are also mana sources become one `Multi` bucket of exclusive alternatives; fixed `leg::LIFE` mana abilities count in the potential within the seat's life total (CR 119.4, 119.8), battlefield-sacrifice (`leg::SACRIFICE`, `leg::SACRIFICE_OTHER`), tap-untapped (`leg::TAP_UNTAPPED`), graveyard-exile (`spell_legs::EXILE_FROM_GRAVEYARD`), and hand discard or exile (`leg::DISCARD`, `spell_legs::EXILE_FROM_HAND`, one card kept back for the spell, CR 601.2a) mana abilities count per qualifying object via `potential::legs` (at most once per object, excluding counted `{T}` mana sources from tap helpers, one counted for its own "`{T}`, sacrifice this" mana among them, and claimed graveyard cards from delve, CR 118.10, 302.6, 406.2, 702.66a); the cast listing keeps the permanents a required additional sacrifice takes out of every mana ability that would sacrifice them, while their `{T}` mana abilities still count, the sacrifice being paid after the mana, and a total that supply does not pay is asked again with the same permanents kept and each permanent a tap leg looked at choosing otherwise; a choice of a sacrifice or mana is judged so for the sacrifice and, failing that, for the mana with nothing kept (`cast::required_cost`, CR 601.2b, 601.2g, 601.2h, 118.3, 118.10), while variable life or remaining chosen-object costs stay out (no exact layer, retired 12-02) | Price convoke as extra mana; ignore the life total until payment | One object pays one tap, one permanent is sacrificed at most once, one graveyard card is exiled at most once, and life paid by every leg together is bounded by the life total (118.10, 119.4). CR 118.10, 119.4, 302.6, 406.2, 702.51a, 702.66a, 702.126a |
| Target-dependent costs | The listing prices the cheapest outcome over the target-condition counts reachable from legal candidates; each 601.2c target option is offered only if that outcome stays payable after it | Lock the cost before targets; reject the cast when the full cost is unaffordable | 601.2f follows 601.2c, so the reduction is real at lock time; pricing reachable outcomes gives no false "no" and no dead end. CR 601.2c, 601.2f |
| Irreversible mana abilities | Rollback undoes to the mark, then re-emits the kept span: mana abilities that moved a card to or out of a library (not to the stack; since the 2026-11-06 pin only through another object's replacement effect, because 605.1a makes an ability whose own cost or effect does so a stack ability), shuffled or revealed a library, and every earlier mana ability of the cast when a kept one paid a mana cost | Undo everything; forbid such abilities mid-cast | CR 734.1 forbids reversing exactly those; keeping a reversible mana ability is always allowed, which makes the earlier-ability closure legal without tracking which unit paid what |
| Cost total | One `cost` routine computes base, additional, increases, reductions (118.7), locked at 601.2f into the cost plan | Recompute during payment | CR 601.2f locks it; CR 601.8 and 602.4 then hold for free |
| Automatic payment | A game option chosen at setup and kept in the store; one deterministic canonical rule over mechanical sources (fewest creatures, fewest sources, lowest ascending slots, with bounded greedy fallback), activated through the window's own path in slot order; the window is posed whenever the rule does not pay | Always pay automatically; a policy outside the engine answering the window | Search and simulation want explicit payment where it matters and none where it does not; going through `activate::begin` keeps the events of the explicit path, and the fallback keeps every non-mechanical choice the seat's. CR 601.2g, 601.2h, 605.3a |
| Mana abilities | `Activate` frame with the `no_stack` flag; resolves inside the frame; resets the pass counter when activated with priority ([D17](00-decisions.md)); one with a cost part past mana and `{T}` (life, a sacrifice, a discard) also carries `marked` and pays under an undo mark ("How deep"), closed once its effect runs, so a part that fails after `{T}` or another part rolls the whole activation back (734.1) | Put on the stack and resolve at once | CR 605.3b, 117.4; no priority, no `Resolve` frame |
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
One of them keeps, for a word whose two targets must share a creature type, the
types the first last had when it left: `gx-core::act::left_types` (608.2h).

![Mana pool, 64 bytes](img/05-mana-pool.svg)

How often an ability was activated this turn, for one whose uses are counted (602.5b), is kept in binary:
one row for each set bit, whose id is the bit and whose value is the ability, or the grant that gave it
(602.5c). So any number of abilities of one object count apart, to 65,535 uses each. The table all marks share is the
limit that stays: without room for one more use the ability is not offered.

A row that links an exiled card to what exiled it ends once nothing can read it (CR 607.2a, 400.7):
the card has left exile, or the exiler has left and no ability on the stack, waiting trigger, delayed
trigger or play permission has it as its source. `control::links` frees it where the state-based actions
are checked, before the exiler's four-bit tag can fit a later object.

![Linked-ability record, 8 bytes](img/05-linked-ability-record.svg)

`derived` holds the two views. Only abilities with the compile-time
mana-ability bit (605.1a) are sources in a seat's `Supply` and are offered in
the `Cast` stage 6 mana window and by `PAY_COST`. An ability that adds mana but
whose own cost or effect moves a library card has no bit: it is an ordinary
activated ability, listed by `legal` only with priority, and it uses the stack.

An `Activate` frame also has stage 9, the same window (`control::pay`;
the stage numbers are 0 propose, 2 targets, 5 total, 9 mana window, 7 pay, 6
costs, 8 commit). The window lists the caster's mana abilities that keep the
locked total payable ("Mana potential", *Payment agrees with the listing*),
then `DONE` (operand 0, pay now) once the pool pays the locked total and no other part waits for life
or a graveyard card that a mana ability has still to bring (`pay::awaits`, CR 118.3), and it
accepts an answer only if it lists it. A caster can spend mana the
total needed (a filter that turns `{R}` into `{G}`): when neither the pool nor
the abilities it could still activate (the listing's potential) can pay, the
window lists `DONE` with operand 1, *abandon*, instead; payment fails and the
cast rolls back to its mark (601.2h, 734.1). A window the pool cannot pay that
lists no source offers abandon too, so a payment decision always has an
option. The
potential is computed only when the pool alone cannot pay, so a window that
pays costs nothing more. The test of a source that gives itself up reads
what it adds as the potential does: units each of a colour picked as the
ability resolves are that many flexible units, also behind a mana cost of the
ability's own (#6240).

Some lands remove a counter from themselves for mana and are sacrificed as the
ability resolves if none is left (605.3b, 701.21a). Such a land leaves only when
the cost takes its last counter (`activate::question::ends`). Then the mana is
there and the land is not, before the other parts of the cost are paid (601.2g,
601.2h): the potential notes it, the payment search is asked, and its row says
that the source is gone, as after `Sacrifice this`. With a counter to spare the
land stays and can still be the land that the spell costs. If something else in
the same payment can add or remove counters, the row is open and that step is
played in the game.
Every count of what mana abilities sacrifice asks the same (`question::after::sacrifices`,
`uses_up`): such a land is not sacrificed for more mana, and it is a card that comes into
the graveyard before a cost exiles cards from there.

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

**Granted activated abilities** (CR 113.10a, 602.2) join the same sets: a
permanent's ability index `i` is its face's printed ability `i` below the
face's count, and granted ability `i - own` past it (`act_sets::ability_at`,
`activate::ability_of`); the activation routine is the granting card's
(`ability_by_routine`), and the permanent's controller activates it. A
permanent that lost all abilities keeps the grants applied after the loss
(06 "Granted abilities").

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

![Hand activation listing: a one-bool gate, a hand walk and a readiness test.](img/05-hand-abilities.svg)

A battlefield permanent that carries the same ability decodes it in its
activator masks but never pays it: `ready_in` offers an ability only from the
zone its row names (a hand ability from a hand, any other from the
battlefield). A card in a hand has no copy value, so a copy effect elsewhere in
the game does not hide its hand abilities (`ability_of` reads its own card and
face). The discard that pays a cycling cost is marked with the cycled flag
(`emit::CYCLED`, `ZoneMove` flags bit 2 under cause `Discard`, CR 702.29c), and
the hand's codes merge into the battlefield's by slot (`legal::Held`).

A permanent may give cards in a hand cycling or typecycling with a cost (CR 113.10, 702.29a). The row is the giving
card's, marked `GRANTED` in its zone word, so the giver's own mask leaves it out. The card has it as any granted
ability, at the index past its printed ones; a program with such a giver (`Program::gives_hand_abilities`) also walks the
granted abilities of the hand's cards. The atom for "has cycling" reads them too. What is on the stack no longer
asks for the giver (CR 113.7a).

**Abilities that work from a graveyard** (CR 113.6b; unearth, 702.84a) ride the
same mask: their row's `zone` is 2 (`gx_compile::cycling::GRAVEYARD`) where a
hand ability's is 1. When `Program::has_graveyard_abilities` is true the walk
adds the seat's own graveyard segment to its hand's slots (a graveyard is its
owner's, CR 404.1), so the codes stay in slot order; `ready_in` asks that the
row's zone match where the card is (`hand::zone_ok`), and the ability keeps its
own timing (unearth's sorcery speed, 602.5d). A program with none pays the one
bool.

A card in a graveyard also has the activated abilities a static grants it
(CR 113.6, 613.1f; the static's scope names the graveyard, CR 611.3a). Past its
printed ones, in the one index space of `act_sets::ability_at` (index `own + j`),
the walk lists each granted ability whose row `zone` is a graveyard's, for the
card's owner only (`hand::walk_granted`, CR 602.2, 404.1). The compile marks such
a row `gx_compile::cycling::GRANTED` (bit 4 of the row's `zone`): the row sits in
the granting card's own ability list, so `cycling::hand_mask` skips it and the
granting card gets no graveyard ability from it, while `cycling::graveyard_any`
counts it; `hand::zone_ok` strips the bit. The listing's gates read
`has_hand_abilities` alone, one program read on every priority listing: it is
true when some face has a hand or graveyard ability, granted ones included, so
a program whose only graveyard abilities are granted ones reports it too and
still walks the graveyard.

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

- `mana::plan` (`crates/gx-core/src/mana.rs`) matches the pips to the
  pool's twelve cells; `mana::pays` (`mana.rs`) to a whole `Supply`: the
  cells, then each flexible bucket as a node whose capacity is its unit count,
  by augmenting paths; a `Supply` with multi-unit buckets by one table over the
  cost's pips (below). A restricted unit pays only when the cost admits its class (CR 106.6).
- A rider unit (class byte `0x80 | row`, `gx_prog::mana_rider`) pays anything; its row of
  `Program::mana_riders` (at most 128) says which spells it counts for (`spells`: one filter, read by
  the judge of what mana is for, `control::admit::spell_passes`) and what a unit spent on one does: it
  gives the spell something (`gives`), or makes a delayed trigger (`routine`; CR 603.7a). Pay marks the
  spell with the units spent on each row (`link::MANA_WHEN_SPENT`, inside the cast's undo mark); as it
  becomes cast one trigger of the row's routine is pended for each unit (CR 603.3, 601.2i, 734.1).
  Haste (until end of turn, or with no end) marks the spell once however many units paid it; the
  permanent it becomes has the haste once (CR 400.7, 611.2c, 702.10). A +1/+1 counter to enter with is
  added for each unit (`link::ENTERS_WITH_PLUS`; CR 614.1c); one for each cast from the command zone is
  counted as the spell becomes cast, so that cast counts too (CR 903.8). A spell that can't be countered
  is marked `link::SPELL_UNCOUNTERABLE` (CR 101.2).
  A row with no filter counts for a creature spell that shares a creature type with a commander the
  caster owns, in any zone (`SpentOn::SharesCommanderType`; CR 903.3, 205.3m). The compiler reads the
  mark as a wrapper round any production (`Effect::AddManaMarked`), as it does a restriction: a choice
  of colours is one ability for each colour (CR 106.1, 903.4f).
- Row 127 (`mana_rider::PERSIST_ROW`, class `0xFF`) is mana that does not empty
  as steps end (CR 106.4, 500.5, 611.2a): it counts for no spell, the payer spends it after a plain
  unit of the same type (CR 601.2h), and the cleanup step's 514.2 turns it plain
  (`control::step::pool::wear`); `Effect::AddManaPersists` compiles to it.
- Where a unit came from ("mana from a Treasure", CR 106.3) is asked by at most eight filters,
  `Program::mana_sources`. `ADD_MANA` asks them of the source as it is, or as it was at the last look
  before its own cost took it away (CR 113.7a), and the unit gets the class that is its own but for the
  answers: a row of `mana_riders` or `mana_only` with a `Mark` (`mana_rider::marked`, the one place), so it
  pays what the unmarked unit pays (CR 106.6). Pay counts the units of each question on the spell
  (`link::MANA_FROM`), which the permanent keeps. A program whose rows do not hold every set of answers
  refuses `compile:mana sources`. Persisting units have their marked rows from 96 up
  (`mana_rider::PERSIST_FROM`), the odd ones until end of turn, and turn into marked plain mana. A unit of a
  chosen creature type has no row: the top bits of its class byte, one for each question, hold the answers and the
  rest its type's rank (`mana::typed`, `Program::typed_mana_asks`); a reader of classes asks `typed::kind`. With more
  than five questions, or more named types than the rest can number (125 beside one question, 61 beside two), the
  byte has no answers: then a card that makes such mana and passes a question as printed refuses
  `compile:mana sources`, and one that comes to pass it in the game is a capacity stall. What such a unit is for
  is said by its two type attributes, or, with the generic attribute clear, by a row of `Program::typed_mana`
  (`mana::typed_row`, at most three; it pays generic mana all the same). The mana of a source that
  chose no type is in the pool and pays for nothing (ruling of 2022-02-18). Only the mana of a cast is kept: an ability that asks what activated it refuses.
  "Using mana produced by this" asks of one permanent, so its question is of the name of that face
  (`mana_rider::of_itself`), no other may ask of a name, and the permanent whose mana a player has holds
  `link::PRODUCED` for it until another of the name takes it over: the ability hears a spell when its own source
  does. Two permanents of different names have two questions and stand in one pool; a second one of the same name
  that makes mana while the first one's is still in that pool is a capacity stall (`mana::spent::produce`). An
  entry grant of counters asks the mana spent on what enters (`entering::spell_fact`, CR 614.12).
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

![Each ready mana source goes to a fixed, flexible, multi-unit or approximate bucket before exact matching.](img/05-mana-supply.svg)

A tapped source's `{T}` abilities are skipped on one status read before any decode (`activate::mana_mask`), by the potential and by automatic payment alike.

An activation's `lost` set holds two slot sets: the sources whose mana ability sacrificing them leaves a chosen cost leg short, and the sources whose `{T}` leaves a tap leg short (CR 602.2b, 601.2h). A source in the first set is barred only if its ability sacrifices it; one in the second is barred if its ability taps it, so a source a tap leg needs does not also pay the mana.

- **Self-sacrifice and chosen battlefield sacrifices count.** A mana ability
  whose only cost past `{T}` sacrifices its own source (`leg::SACRIFICE_SELF`)
  or controlled permanents (`leg::SACRIFICE`, `leg::SACRIFICE_OTHER`, CR
  605.1a, 601.2g, 602.2b, 701.21a) counts in `potential::legs`: `{T}` once per
  source; `!tap` ignores summoning sickness (CR 302.6) and activates once per
  qualifying set of `n` permanents (never self for `SACRIFICE_OTHER`). `{T}`
  does not conflict with sacrifice (CR 601.2g), each permanent is sacrificed
  at most once across self- and chosen-sacrifice abilities (CR 118.10,
  acyclic), `bar.lost` half 0 is excluded, and `SlotPot` marks overflowed.
  The flexible-mana flag counts cost-free abilities only, so a sacrificing
  source with one ability per colour is still read as flexible alternatives.
  A "sacrifice this" ability without `{T}` is read after the source's other
  abilities (`potential::slot::scan`): when one of those taps the source and
  none sacrifices it (and the source has no ability with a mana cost), it
  counts on top of them as a source of its own, tapped first and then
  sacrificed (CR 605.3a, 602.2, 701.21a); `slot_mana` reports both shares
  together, so a convoke tap gives up the tap and the sacrifice. Otherwise it
  is one more alternative.
- **Tap-untapped and graveyard-exile mana abilities count.** A mana ability
  whose cost past `{T}` taps untapped permanents you control
  (`leg::TAP_UNTAPPED`, CR 605.1a, 601.2g, 602.2b, 118.3, 118.10) or exiles
  cards from your graveyard (`spell_legs::EXILE_FROM_GRAVEYARD`, CR 406.2)
  counts in `potential::legs`: `{T}` once per source (excluding self as a tap
  helper, CR 107.5); `!tap` ignores summoning sickness (CR 302.6) and activates
  once per qualifying set of `n` objects (including the source itself for
  `leg::TAP_UNTAPPED` when untapped and passing `l.filter`). Tap helpers come
  from free untapped permanents (excluding `skip`, `bar.lost` half 1, and
  counted `{T}` mana sources so no `{T}` source is double-counted, CR 118.10),
  each consumed at most once per walk and excluded from convoke/improvise
  re-counting (CR 702.51a, 702.126a). Graveyard cards are claimed at most once
  per walk and excluded from delve affordability (`delve::units_slow`, CR
  702.66a). A `{T}` mana ability with a one-permanent tap leg that finds no
  helper but counted `{T}` sources is counted after the walk
  (`potential::legs::convert`, CR 605.1a, 601.2g, 118.10): one counted source
  is the helper, its unit leaves the supply, and the ability adds its own in
  its place, so a permanent tapped for the cost never also pays with its own
  mana. When the source's `{T}` also makes a counted cost-free unit, the pair
  is one coupled entry of no mana cost that forfeits that unit and the
  helper's (`Coupled::push_pair`, CR 605.3a): both units, or the ability's
  one. A helper counted with two or more units of one type (with or without
  sacrificing itself) is paired by the same entry, which forfeits all of its
  units: those units, or the ability's one. A source whose cost-free side is
  two or more `{T}` abilities of one unit each forfeits the one unit the walk
  counted for them: one flexible unit of their types (a `flex_word`), or the
  cell unit when they share one type. A sacrifice outlet (a cost-free mana
  ability without `{T}` whose one cost sacrifices another permanent) leaves to
  its own ability a permanent whose every mana ability is cost-free and
  sacrifices it, whichever the walk reads first, and after the walk each one
  its own ability counted is traded the same way: its units, or one more
  activation of the outlet (`potential::legs::trade`, CR 118.3, 601.2g). A
  permanent a tap leg tapped can still be sacrificed (CR 701.21a): the outlet
  takes it as any other, and when the tap leg's pairing taps such a
  self-sacrificing permanent, the entry's other side is the tap leg's unit and
  the outlet's (#6514). One whose own ability also takes what other sources
  share (a hand card, another object, life) is not left, so its claim cannot
  starve a source read later: read before the outlet, it is traded the same
  way; taken by the outlet, it is traded back after the walk only when what
  the walk left still pays its ability, which is walked again with the
  outlet's takes given back: its mana, or the outlet's units for it and for
  each object the outlet took that the ability takes instead. With two
  outlets the takes are not told apart and nothing is traded back (#6528).
  A helper is also a `{T}` source whose own mana ability carries a pool leg
  (a graveyard exile, say): only that ability tapped it (`Pools::own_tap`), so
  the pairing may take it. A mana ability without `{T}` whose leg taps two or
  more permanents is paired when the free helpers (the source itself among
  them) are one short: one counted source joins them and gives up its unit;
  with two or more short, nothing is paired. `claimed_pools` runs the same
  pairing and keeps only those free helpers as taken, so they are no convoke
  or improvise candidates; a paired source stays as before, its tap-pay unit
  merging with the mana the pairing already traded (CR 605.3a, 702.51a, #6529).
  The walk picks for every payment at once, by slot order and unit shape, so
  a total its supply does not pay is asked again when some leg looked at a
  permanent and a source of the seat has a tap leg (`Met::taps_again`,
  `potential::one_pay::pays_for_taps`): for each permanent a leg looked at, a
  walk where its own mana is left out and any tap leg may take it (only for a
  mana shape the pairing does not trade, `legs::convert::reads`), then one
  where no other source's tap leg takes it. Each is a payment the rules allow,
  so the cast or activation is listed when one pays (two sources that tap each
  other, or a helper whose mana shape the pairing does not trade; CR 605.3a,
  118.3, #6405). The exact-potential prefilters of the cast and activation
  listings leave such a total to that test.
  A forage leg (`spell_legs::FORAGE`, CR 701.61a) counts
  as the legs it stands for: three graveyard cards, claimed beside every other
  graveyard exile, else one Food sacrificed (`potential::legs::yard`, #6529).
  Delve may take those cards instead, so a delve or convoke cast whose test
  fails while a forage leg took cards is tested once more with every forage
  leg counting nothing (`Env::forage_off`, `cast::convoke::forage`). A `{T}`
  source whose graveyard leg has no card left once the walk's held and lost
  cards are out is no counted source, so a tap leg may tap it
  (`legs::yard::short`, CR 118.3, #6480). `potential_cells_only` hands off to the full walk when one is met
  and `SlotPot` marks overflowed so `without_slot` recomputes accurately.
- **A fixed life payment counts while the seat has life to pay.** A mana
  ability whose only extra cost past `{T}` (and optional self-sacrifice or
  control restriction) is `leg::LIFE` (CR 118.3, 119.4, 119.8, 605.1a) counts
  while the seat can lose life and the running total fits in `seat.life` (each
  source charges its highest counted `leg::LIFE` sum; `SlotPot` marks itself
  overflowed, `keeps_payable` subtracts the tested ability's life cost, and
  automatic payment uses fixed-life sources after free ones and before
  self-sacrificing ones). The walk charges life in the order it meets the
  sources, so when one got less life than it could use (`Met::life_short`)
  and the supply does not pay a total, the listing walks again for that total
  alone (`potential::pays_for_life`): a life-cost ability whose one unit pays
  none of the total's pips under its `admit` is left out, and its life kept
  for the others (CR 119.4, 601.2g, 106.6).
- **The window keeps the life its own cost takes.** While an ability is paid for,
  its life legs and the symbols announced as 2 life are owed (`Bar::owed`): a mana
  ability that costs more life than there is beside them is not listed, and every
  walk of the window starts with that life spent (`Bar::spends`, CR 119.4, 118.3,
  601.2h). Without it a payment that can no longer be made could go on for ever
  beside a source that turns one mana into one mana (#7057). Nothing is kept while
  a source can still give life (`bar::gives_life`, CR 119.3). A cast owes the life
  of its symbols, of its own cost part and of the cards spliced onto it in the same
  way (`cast::costs::owed_life`, #7066); the listing of a cast does not count it yet
  (#6761).
- **Payment agrees with the listing.** The window lists a sacrificing
  mana ability, and automatic payment activates one, only when the pool,
  what that ability adds and every other source's potential still pay the
  locked total, so a flexible gem offers the colours that pay and no other
  (`activate::sacrifice`). Automatic payment tries life-cost sources after the
  mechanical sources cannot pay and sacrificing sources last: a seat whose free
  lands pay keeps both its life and its artifact. Either step takes a source
  only when the payment cannot be made without that kind: when the pool and
  the other sources pay the total alone, the free ones and those whose cost the
  seat decides (a discard, a mana cost) among them, it takes none and the
  window is posed, so the life or the permanent is spent only by the seat's
  choice (CR 605.3a, 601.2g; #6520). The life step's question is one walk with
  the life spent (`sacrifice::rest_pays`), made on the first ready life source;
  the sacrifice step's is the walk it already makes. A source that gives up
  another permanent (rule 5) is out of that rest, as a loss the payer would
  pick itself, with one exception: when even the life cannot pay without some
  permanent going, the rest without any life also counts one such source whose
  object the payment spends nothing else of (no source it may still use, or a
  free one tapped first; `chosen::try_one_covers`). If that pays, the payer
  takes neither the life (#6533) nor a sacrificing source (#6541): the payment
  loses one permanent and no life, and either would be a loss on top. While the
  life and the free sources pay, the payer still pays the life rather than give
  up a permanent.
- **A tap gives up the source's other abilities.** Tapping a source for one
  of its `{T}` mana abilities spends the others, as a sacrifice spends the
  source. While the pool cannot pay, a source with two or more ready
  cost-free or fixed-life `{T}` mana abilities (or one beside a `{T}` ability that
  sacrifices it) lists only those that pass the same test: the pool, what
  the ability adds and every other source's potential (less the tested
  ability's life cost) still pay the locked
  total. A land that adds one mana or, with a count met, two, lists only
  the second for a cast that needs both, and a land of two colours lists
  only the colour still owed. Without the rule the window offered an answer
  whose only continuation was abandon, the rollback posed the same decision
  again, and a policy that answers by the store alone repeated it until the
  decision cap. When no such ability of a source passes, the source lists
  them all as before: the window is stuck and offers abandon, or the
  potential undercounts what the tap adds (a mana trigger, CR 106.12a), and
  the rule must never take away the only way to pay. The potential pairs another
  source's tap cost with a permanent before the total is known, so an ability it
  does not pay after gets a second look: the judge is asked (below), and where it
  does not know, the bound of the next item on what tap costs may add decides: what
  may still pay stays listed, though nothing on the board may finish it (#6408).
  What the bound refuses is tried with each permanent choosing the other way
  (`tap_cost::pairing`, `one_pay::pays_for_taps`; #6881): one way that pays lists it;
  a source its ability took away adds nothing to that bound (CR 701.21a). That second
  look only adds to the list, and only runs where a tap cost could take another
  permanent, or where some mana ability can take a permanent that is already tapped:
  a source tapped for its mana is still on the battlefield, so another cost can
  sacrifice it (CR 118.3, 701.21a), and the second look counts it as tapped, not
  gone (#6923). A source with one ability, an ability with a mana cost, and a window whose pool
  already pays are not tested (`activate::sacrifice`,
  `crates/gx-core/tests/mana_window_exact.rs`). An ability whose cost taps
  another permanent has the stricter test of the next item. The cast and activation
  window, the attack and block cost window and the answer path read the one
  listing, so an answer naming an unlisted ability is refused.
- **A cost that taps another permanent gives that permanent up too.** A
  mana ability with a `leg::TAP_UNTAPPED` spends the permanents the cost taps,
  and its source when the cost has `{T}` (#6793: with none, the source may be one
  of them, and it can be activated again): they make no `{T}` mana and pay no
  other source's tap cost (CR 118.3, 118.10). While the pool cannot pay, the window lists it only when
  some set of permanents that can pay the cost, none of them needed by the
  frame's own cost, leaves the total payable: the pool, what the ability adds
  and the potential of the seat with that set tapped (`tap_cost::another`;
  #6734). One set is enough, since the seat picks it after it activates the
  ability. What is tapped can still be sacrificed for mana, a cost that asks
  for no untapped permanent (701.21a, `SkipSlots::tapped`). When each set
  fails, whichever way the other sources choose (`one_pay::pays_for_taps`), the
  ability is not listed, also when it is its source's only one: as a sacrificing
  one is not. The test says nothing, and the item above decides, for a spell
  with convoke, improvise or delve, beside a "tapped for mana" trigger (CR
  106.12a), past 64 sets or 128 walks, and when a walk had no room for its
  supply. A walk lets few tap costs take a permanent that makes mana (#6408), so its
  supply can be short and is no proof: an ability is left out only when the total
  also stays unpaid with every use of a tap cost the untapped permanents allow
  added to the mana of the sources without one (`tap_cost::more`). The source of an
  ability whose own cost has `{T}` is none of these permanents (CR 602.2b, 118.3;
  #6906). A permanent that makes mana and pays a cost counts once there while each
  cost is only `{T}` and taps, for one mana, and at most 6 such permanents and 64
  choices of uses are
  involved; else it counts twice, so the bound is never too low for tap costs. It
  takes all other mana from the ordinary walk, so its "no" is not certain where that
  walk is short for life, for a sacrifice, or for a card the payment itself puts into
  the graveyard. In doubt the ability is listed. Still listed though they may end in a rollback: one the bound
  allows and the board does not, a mana ability of another kind that taps the
  permanent such a cost needs, and, for an activation whose own cost taps
  permanents, one
  that leaves it too few of several.
- **The question which permanent to tap keeps to the same rule.** While a mana
  ability activated in a cast's or an activation's mana window pays its cost, a
  permanent is listed only when some set the cost can still take holds it and leaves
  the total payable, by the test and the bound of the item above
  (`tap_cost::pick`; CR 601.2g, 118.3; #6734). For a cost of two taps each question
  asks it again of what is left to pick, and an answer the question does not list is
  refused. All permanents are listed when none passes, past 64 sets, with convoke,
  improvise or delve, beside a "tapped for mana" trigger, when a mana ability of the
  seat costs life or gives up a card or permanent, and outside a payment. Automatic
  payment asks no such question and picks by its own rule.
- **The question for one unit's colour asks the judge.** "Two mana in any combination of
  colours" asks once for each unit. In a mana window a colour is left out only when the
  judge (below) says no: with the unit in the pool in that colour and the units still to
  come in any colour, the payment cannot be finished (`activate::unit_pick`; CR 601.2g,
  605.3a, 106.1b; #6840). An answer the question does not list is refused. All colours are
  listed when every one is a no, when the judge does not know, for units that must differ,
  and outside a payment.
- **The potential less an activation's own sources is read off the full one
  where both walks take the same steps.** An exact full potential that pays
  answers for every permanent left out that is no mana source and that no cost
  leg of any walk looked at (`afford::less::known`, `Met::took`): a source
  changed for another (`convert`) or a leg of a "tapped for mana" trigger's walk
  that looked at the slot makes the question a walk; the trigger alone does not,
  as it adds only what its own legs read. A potential built short is asked again
  (`pays` of it), not walked. One mana source left out is taken out of the full
  potential unit by unit, with what the "tapped for mana" rows add for it alone
  (`manatrig::alone`); a coupled entry of the potential stays unless an ability
  of that source is itself coupled-shaped, and a source with a life or object leg
  (`shares`), or one whose unit is not found in the cells, still walks. One
  priority list so reads the book in sources plus abilities, not their product
  (`crates/gx-core/tests/mana_walks_scaling.rs`).
- **An activation's cost leg keeps its permanents out of the mana.** A
  sacrifice (one whose power, toughness or mana value the effect reads too),
  return, exile or counters leg is paid after the mana (CR 602.2b,
  601.2h, 118.3), so once the potential less its barred sources pays, the
  listing keeps a set of the leg's candidates in the first half of a `Lost` set
  and walks again (`afford::kept`). Their mana abilities that take them away,
  and other sources' sacrifice legs, cannot have them, but their `{T}` mana
  still counts. A candidate with no such mana ability that no leg of the full
  walk looked at is kept with no walk. Keeping every other candidate is one
  walk. When that walk does not pay, the sets of the size the leg still needs
  are searched. This is the twin of the cast's required-sacrifice check
  (#6241). Two candidates that each make the other's mana, or an outlet's only
  creature, no longer list an activation no payment completes
  (`crates/gx-core/tests/activation_kept_mana.rs`).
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
  holds at most ten (`spell::MAX_ABILITIES`); more is refused `engine:ability count`. A slot with more than the eight
  its inline masks hold is marked as one with many given abilities is (`act_sets::OVERFLOW`) and decoded from the program.
- **A chosen colour is read where the mana is added.** "Add one mana of the
  chosen colour" (CR 607.2, 106.1) is one `ADD_MANA` word whose type nibble
  is the reserved `mana::CHOSEN`, never stored in a pool: the potential
  resolves it to the colour the source chose as it entered when it builds
  that source's units, and `ADD_MANA` resolves it when the op runs, so the
  unit is blue for a permanent that chose blue and pays a `{U}` pip. A
  source with no mark — the choice never made, or a permanent that left the
  game (400.7) — resolves to no word and adds nothing (106.5), as mana of no
  type does.
- **Mana for another player pays nothing here.** An `ADD_MANA` whose player is not
  the ability's controller, or is chosen as it resolves, gives no unit to the
  potential, the search or automatic payment (`potential::word::yield_raw`, CR 106.4,
  601.2g). What a permanent could produce, what it is tapped for and what a trigger
  adds for "that player" read the word whoever gets it (`word_of`, CR 106.7, 106.12a).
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
  one tap: the abilities of a permanent share its one `{T}`, CR 605.3a, so it
  adds one unit under one class, never one per class), and otherwise count
  their first ability only and add one to `env.mana_approx`.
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
- **A loop that adds no mana takes none away.** "Each opponent gains 1 life", the greatest power
  among a set and a count of others of a type are loops of the routine. One that holds no `ADD_MANA`
  and cannot be left early runs to its end whatever the board holds, so what stands beside it is added
  as without it (CR 605.3b, 608.2c; `potential::branch::silent`). A loop that adds mana itself can run
  no times and still guarantees nothing. "Each player adds" is compiled as the controller's own mana and a loop over
  the others, whose mana pays nothing of the controller's (CR 106.4; `potential::word::others_mana`). `gx-bench`'s `single_sources` test puts every permanent of the
  release with a mana ability alone on the battlefield and asks for the spells it pays for.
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
  checks the upper bound `s.units()` against the pips' total and the group-set
  bound, then, for a table of over 32 states, first takes each source once onto
  the open pips (`Table::greedy`: a "yes" is a real payment, a "no" says
  nothing), and else fills one table (`mana::multi::table`, fixed array, no
  allocation). It holds, for each number of pips paid of each typed and `{S}`
  group, the most generic pips the sources so far pay beside them; every
  source, fixed and flexible units included, updates it once. The work is
  sources x states x one source's choices, never the product of the sources'
  choices (#4205). A cost past the table's 4,096 states (over twenty typed pips
  of five types) is decided by trying every split. That is exact
  payability; when `s.multi.len == 0` it costs one byte test. `SlotPot` marks
  itself overflowed whenever a source enters `s.multi`, so removing a
  sacrificing source falls back to `try_potential_into_without` for an exact
  recompute. `plan_flex` ignores `multi` (`debug_assert!(s.multi.len == 0)`):
  automatic payment activates real abilities and never builds a `Multi`.
  **Declared limits** (counted in `env.mana_approx`, falling back to the first
  ability in `s.cells`): (1) more than `mana::MULTI` distinct multi-unit
  buckets (or more than `u8::MAX` sources in one bucket), (2) more than
  `mana::ALTS` distinct `(restriction key, amount)` groups on a multi-unit
  source after deduplicating identical keys to their largest amount: each group
  with multiple types at amount `> 1` ("two mana of any one colour") becomes
  one `ONE_TYPE` alternative whose units are all of one type the source picks
  among the mask's bits, single-type groups stay fixed keys and single-unit
  multi-type groups become flexible masks, and the table offers such a source
  each type its mask has (CR 106.1), and (3) non-constant,
  branched, or multi-`ADD_MANA`-op alternatives that are not a single
  unbranched constant `ADD_MANA` word.
- **A mana ability with a mana cost converts mana.** A mana ability is one
  whatever its cost (CR 605.1a), and the caster may activate one while paying,
  its cost paid from mana the other sources make (601.2g, 605.3a). Such a
  source is no unit: a `{T}` ability with a mana cost, no other cost part and
  up to two unbranched constant `ADD_MANA` words (`mana::COUPLED_WORDS`, so a
  two-colour filter land `{1}, {T}: Add {A}{B}` is exact) is held in `s.coupled`
  (`gx-core::mana::coupled`, up to `mana::COUPLED` entries, identical sources
  counted; past that `env.mana_approx`). The walks note a slot only when its
  own walk ends without a ready cost-free mana ability, it met a coupled-shaped
  one, and the source can pay `{T}` (`potential::coupled`, one flag; a tapped,
  summoning-sick, or free-mana-capable source would not be pushed anyway), and
  only then walk the sources once more;
  a source with a ready cost-free mana ability is counted by it alone (its one
  `{T}`; where that side is more than one constant word, `env.mana_approx` counts
  the conversion left out, and no answer is refused on that supply), and the
  cells-only walk hands such a board to the full one. When the
  plain supply does not pay, `mana::pays` tries each number of activations of
  each entry and each way to pay their costs from the cells and flexible units,
  then the matching on what is left plus the yields: a land that pays the
  ability pays nothing else, and the colour it spends is gone. It only ever
  refuses past its limits (a yield pays no other such ability's cost; a unit
  restricted to a use the paid-for ability does not meet pays no such cost,
  while one for the abilities of its card types or subtypes does, in the search
  and in the window alike, and a rider unit always does; a source of several
  alternatives pays it from one alternative, whose other units stay in the pool,
  those of a colour choice as the colour the paid pip names, or still one colour
  to choose; 512 search steps), so no listed cast is
  unpayable. `Supply::units` adds each entry's net gain, an
  upper bound. A hybrid symbol in such a cost compiles to the ability once per
  half; the entry holds the second half beside the first (`Coupled::half`) and
  the search pays either (CR 107.4e). A source with several such `{T}`
  abilities of different costs (`{1}, {T}` for one colour, `{2}, {T}` for
  another) holds each as an entry of one tap group (`Coupled::tie`,
  `potential::coupled::tie`): the search activates one of them for its one
  `{T}`, never two (CR 605.3a, #6409); a full supply gives up such a later
  ability before another source's entry, and each one doubles the search's
  512 steps. A yield whose units are each of a colour
  picked on its own is held as flexible units (CR 106.1b). The window activates such an ability like any other: its
  `Activate` frame pays its cost from the pool. Paid filters without `{T}`
  (repeatable, `REPEAT`), split colour-choice rows (folded into a type `mask`),
  and `SACRIFICE_SELF` / `REMOVE_COUNTERS_SELF` / `LIFE` / `ONCE_PER_TURN` /
  `ONCE_EVER` / `REQUIRES_CONTROL` / `REQUIRES_SAME_NAME` legs are modeled in `s.coupled`
  with bounded multi-step chaining across entries (a `LIFE` leg draws on the
  same life budget as the walk's other life-cost sources, so an entry's uses
  are the life left divided by its cost); zero-mana
  `REMOVE_COUNTERS_SELF` and once-per-turn/ever mana abilities also count in
  `free` (with non-`{T}` counter-removal counted per counter in `potential::legs`).
  A paid source of several units of one chosen colour ("{1}, {T}: add two
  mana of any one colour", one ability per colour, the same count in each)
  is one entry whose word keeps its count and a type mask; `mana::pays` tries
  one type at a time for all its units (CR 106.1: they share the choice),
  only a type some pip of the cost or of an entry asks for, plus one other
  when generic is owed.
  A paid source whose abilities are every whole bundle of `n` units over
  two or more types (two of A, one each of A and B, or two of B: one ability
  per bundle) is one entry of `n` units each chosen on its own among those
  types (`INDEPENDENT`), up to 8 bundles. Exactly two other whole bundles
  (constant, up to two types and 15 units a type, no restriction class) are
  one entry whose two words are the bundles packed as counts per type
  (`BUNDLE_PAIR`): the search tries each as the entry's yield. Any other set
  of bundles keeps the first bundle's answer and counts in `mana_approx`: a
  cast that needs a later bundle is not listed until the mana is made by hand.
  One ability whose constant words are more types than an entry has words
  ("{5}, {T}, sacrifice it: add one of each colour") is one `BUNDLE_PAIR`
  entry of that bundle twice, so every unit of it is added (CR 106.1, 605.1a);
  such a source that a leg of the walk already sacrificed is not pushed (CR
  118.3: it cannot also sacrifice itself). A paid `{T}` ability of a permanent
  a leg of the walk sacrificed keeps its entry, but the leg's known constant
  word is its `RETURNED` helper: taken out before its cost is paid and added
  back with its yield, so that mana pays anything but that ability's cost (its
  mana abilities are activated before its `{T}` is paid, and a sacrificed
  source cannot tap: CR 601.2g, 601.2h, 118.3); the leg takes such a source
  last (`coupled::spare_kind`, #6401). In the window, a generic cost of
  more than two units paid from the pool leaves the one or two units the total
  still needs (`activate::filter`, CR 601.2g). The choice is among the units that
  cost admits, restricted ones too; restricted mana it does not admit stays in the
  pool and changes nothing (CR 106.6; #6921).
  An ability of that shape whose cost also discards a card, sacrifices another
  permanent or exiles a graveyard card (`potential::coupled::pooled`; "{B},
  {T}, discard a card: add {B}{B}{B}", "{B}, {T}, sacrifice a creature: add
  {C}{C}{C}") is pushed too once the walk's leg budget claims what that leg
  takes from what the walk's own legs left (`legs::Budget::claim_coupled`, CR
  118.3, 118.10); a source a leg of the walk tapped or sacrificed is not, and
  neither is a claim that would sacrifice a source whose own mana ability
  sacrifices it. A tap-leg source still takes such a source as its helper
  before the entry is read. Beside convoke, improvise or delve the entries
  whose cost takes a permanent or a graveyard card are taken out first
  (`coupled::drop_takers`): they could take what a tap-pay unit or delve
  counts. An entry that gives up its source's tap-pay unit counts that one
  unit in `Coupled::units_upper`, not the word's mask (CR 702.51a).
  The `offers --boards` sweep (`gx-bench` example) checks the listing against the window on
  seeded boards: FAIL is a listed action that is not payable, UNDER a payable one not listed,
  and ILLEGAL (#6451) an action the search completes only by an order the rules forbid: a
  mana ability that moves off the battlefield a permanent an earlier, non-mana part tapped
  for convoke or improvise, or whose own source already left (CR 601.2g, 601.2h, 702.51a,
  702.126a). Mana restricted to artifact uses pays an artifact's mana-ability cost in both
  the listing and the window (#6453, CR 106.6, 605.1a), and a permanent that one mana
  ability taps or sacrifices adds no tap-pay unit for convoke or improvise (#6472).
- **One matching.** Supply is the pool's cells plus the flexible buckets
  (each bucket node has capacity equal to its unit count); a unit pays
  one pip of any group its mask admits, or one generic pip, matched by
  augmenting paths as before (Hall's condition holds iff each pip finds
  one). `plan_flex` also returns each bucket's assigned type (automatic
  payment keeps unmerged count-1 buckets via `Flex::push` so each index
  maps one-to-one to a source).
- **Zero when absent.** `Features::flex_mana`, computed when the
  program is built, is false when no card has two or more cost-free mana
  abilities: the scan then stops at each source's first ability as before
  and the matching runs over the 12 cells only.
- **Repeated production.** "Add three mana of any one colour" (a
  constant count, the choice made once, CR 106.1, 106.4) is the same
  choice of ability with the product as each ability's amount; "add two
  mana in any combination of" a few types (a choice for each unit) is one
  ability per combination where those are at most a face's 8; more are
  refused `shape:mana each unit`, but for two to ten units of any of the five
  colours, whose types are picked as the effect resolves.
  A count that is not a constant is refused `shape:mana repeat amount`. A
  unit group cannot be one flexible unit because its units are tied to one
  type; `control::activate::potential` reads such sources into
  `gx-core::mana::multi` counted buckets up to the declared limits above
  (`mana::MULTI` buckets, `mana::ALTS` distinct keys, single constant
  `ADD_MANA` words), counting any source past those limits in `env.mana_approx`.
- **Restricted mana.** A unit added with a restriction on how it is spent
  carries a restriction class in its key (CR 106.6, 106.6a). Classes 1 to 63
  are structural, six bits (`gx-compile` `routine::mana::class`): the spells the
  mana may cast in bits 3 to 5 and the abilities it may activate in bits 0 to
  2, each one of eight card-type groups (none, any, creature, artifact,
  planeswalker, instant or sorcery, non-creature, land). Class `64 + k` is row
  `k` of the program's table `Program::mana_only` (`gx-prog::mana_only`, at most
  64 rows): one filter of the spells it pays, one of the sources whose abilities
  it pays, whether those may be off the battlefield, and the costs that are of
  neither (CR 118.12, 116.2, 508.1h). A prohibition is the same row read from
  the other side: every spell but those it names, every ability, every other
  cost. Any filter the engine reads is a class, so a union, a supertype, a mana
  value, an owner and the zone a spell is cast from are no cases of their own.
  A cost that a card names (to foretell, to turn a permanent or a creature face up,
  to unlock a door, to equip, to gain a Class level, a power-up, a disturb cost, a
  cost with {C} in it) is one bit of the row (`mana_only::cost`), and who pays says
  which bits its cost has (`masks::spell_costs`, `ability_costs`, `other_costs`). A
  program with a 65th wording is refused by name as it is linked (`compile:mana
  subtypes`), never given the class of another; the census and the tables made of
  every card judge each card with a table of its own (`Subtypes::next_judged`).
  Any production can be restricted (`Effect::AddManaOnly`): a fixed one, a choice
  of one type, a counted one.
  A payment's `admit` mask (a `u128`) holds the classes that pay for it, and one
  judge fills it (`control/admit/masks.rs`: `mask_of` for a spell, `source_mask`
  for an ability, `cost_mask` for any other cost), which the listing
  (`admit::listing`, `admit::spell_to_be`), the frame (`admit::admit`) and a
  harness all ask. A spell is read as it is on the stack, or as it would be
  there (CR 601.3e, 613.1), with the flashback it was given when it is cast for that
  (CR 702.34a); a source as it is now; the
  matching already refuses a unit whose class bit is clear. With
  `Program::has_restricted_mana` false the mask is 0 after one flag. Mana
  that is restricted empties with the step as any mana (CR 106.4).
- **Activations.** A non-mana ability is listed when the pool pays its
  mana cost or the seat's potential does (CR 602.2b applies 601.2b to
  601.2i; `activate::afford`: one potential per listing, computed only for
  an ability the pool does not pay). With `{T}` in its cost and its source
  itself a mana source, the potential is taken less that source (601.2h,
  602.5a). A mana ability with a mana cost is listed with priority when the pool pays
  it, or when the pool and the seat's other plain sources do, those that cost `{T}` and
  nothing else (CR 605.3a, 602.2b, 601.2g; #6782). They are added one at a time
  (`afford::quick`): most such costs are paid by one of them, and by none in a seat
  tapped out. Where they leave the answer open (a source with a cost of its own pays, or the
  ability's own cost, life counted, could take what they need, CR 118.3, 119.4) and the
  potential has the mana, the payment judge is asked, about what the ability's own window will
  list, with half of a play's part of the listing's allowance ("One allowance for a listing"). Only
  its certain yes lists the ability (`question::pays_mana`): in doubt it waits for its mana in the
  pool, since the seat can always make the mana first. When
  the pool does not pay, its `Activate` frame opens an undo mark and poses the
  window (`TOTAL` to `MANA`), so a payment given up takes back what was tapped
  for it (CR 734.1). When the pool pays, no window is posed.
  Inside a payment such an ability reads the pool alone, since the payer can
  float the mana in the same window first, but
  for one case (`activate::afford::fed`, CR 605.3a, 113.7a): inside a payment
  window, a mana ability with a mana cost, no `{T}` and a source it keeps is
  also listed when another ready mana ability with no mana cost must
  sacrifice that source (its one candidate), its mana with the pool pays the
  cost, and the window's total stays payable (the step cannot be taken back,
  as for a sacrificing source); with another candidate the floated order pays
  the same. Floating
  that mana first would take the source before the ability is activated, so
  its `Activate` frame poses a window of its own for the cost (`TOTAL` to
  `MANA`), the sacrifice happens there, and the ability, apart from its source
  once activated, still adds its mana. That window lists no ability of this
  shape of the same permanent, so none is activated twice before its limit
  is marked, and lets in no other one unpaid, so such windows never nest.
  It is not listed while the cost that the window pays still needs its source
  (118.3). Inside a payment, every payment further out keeps its own source
  too, and what was tapped for convoke (`costs::outer::further`,
  `convoke::spent`): no mana ability gives them up, a tapped creature's own
  sacrifice included, while a condition or a cost reduction still counts them
  (CR 601.2f, 602.5b, 702.51a). So each position of a
  payment has listed answers that lead back to priority (test
  `payment_window_search::exit`).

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

Which X up to that are offered is a question of targets (601.2c), answered for each X by
one function (`candidates::feasible::x::window`), read by the listing (the least such X is
what it pays), the announcement and its answer. X can matter through a target filter
that reads it, a word of X targets, a cost leg, and the spell's own mana value (202.3e)
against protection from a mana value (702.16a). In the last case the legal X need not
begin at 0 nor lie together, so each is judged by itself, with the mana value it gives.
What restricted mana pays for can read the mana value too (106.6): where a row of `Program::mana_only` does, each X
up to the one from which no row changes is priced with the mana that it admits (`costmods::by_x::ByX::admit`), in the
listing and in the announcement; an X that is paid in objects or life besides is priced as X = 0 (a known limit).
This runs only while such a permanent is on the battlefield; without one, a spell with
`{X}` and a target pays one walk over the battlefield. A spell with a mode whose target filter reads X is judged the same
way always (`feasible::x::of_modes`; 700.2a): an X is possible when as many modes as the spell needs have their
targets at it. No other static form reads a
source's mana value: "hexproof from" holds colours and card types, and a player has no
protection from a quality.

A cost paid in place of the mana cost holds only its own `{X}` and its own hybrid and Phyrexian symbols: both stand in
its casting record (`Casting::x`, `Casting::symbols`; 107.3a, 107.4e, 118.9). `cast::origin::instead` is the one lookup
of the record that a cast pays instead, and `Casting::price` gives the spell its cost, for the list, the payment search
and the locked total. Where the record has no `{X}` the spell's X is 0 (107.3b): `cast::origin::x_unpaid` says so, and X
is not asked for. The symbols are announced as those of a mana cost are (`cast::flex::symbols`, below). The compile path
refuses `{X}` in a foretell cost, and more than `Symbols::MAX` symbols in one record.

A card with disturb is cast from its owner's graveyard as its back face (`cast::origin::disturb`;
702.146a, 712.8c): the record is the front face's, the action names face 1 cast as `TRANSFORMED`, and
every test of the cast reads that face. That face has no mana cost, so the record's is the only one.

A card with harmonize is cast from its owner's graveyard as one with flashback is, for the record's mana, and
may have one creature tapped to cost less (`cast::origin::harmonize`; 702.180a). The caster is asked for the
creature at the start of stage `TOTAL`, after the targets and before the total is locked. The rule has it
chosen with the cost (702.180b), before the targets, by the same player: the target decision offers what can
be paid with some creature or with none, so the same casts can be made. The creature is a `TAP_PAID` link row
of the spell, as an improvise tap leaves, so the frame stores nothing. The power it has untapped comes off
the generic mana (118.7a); then the total is locked and it is tapped, before the mana window, and no mana
ability may give it up. A creature is offered when the cast can be paid with it tapped, which is found by
doing it and taking it back (`control::real`); so is casting with none.

X can also make the spell cheaper: a cost modifier may read its mana value ("mana value 5 or
greater costs {1} less", 202.3e, 601.2f), and then a price asked at one X says nothing of the
next. While such a modifier applies, or a target can take something off the cost,
`costmods::by_x` prices each X by itself up to the one from which every comparison has its last
answer; from there on the total rises with X again, so of the X above it only the least that the
targets allow is asked about, and the binary search holds. The X are those that the targets, the
legs of the cost (life, cards) and the rules against casting allow (`by_x::Allowed`). The listing
offers the spell when one of them can be paid (`by_x::listed`), a kicker or a cost choice is asked
when one X pays for it (`kick::Pay`), and an X that cannot be paid between two that can is not
offered (`by_x::XTop`). What a target adds to the cost is asked at each of these X with the
targets legal at that X, by the listing and by the announcement (`announced::priced`).

Two other questions come before X and ask the same function. An alternative cost that
holds X itself (118.9, 107.3a) is a way to cast the spell when one X its leg allows also
leaves the targets legal (`x::alt_some`); the listing reads that, and the announcement
asks "which cost" only while both ways have such an X. A mode (601.2b) is offered when
one X the caster can pay serves it, every mode chosen before it and as many more as the
spell needs (`modes::at_x::offered`).

#### What an activation costs

A change of what activated abilities cost (CR 602.2b, 601.2f) is a row
of the same cost modifiers, marked `flag::ABILITIES`: `which` is the word for the sort of ability a trigger hears by
(`ability_sort`), the filter reads the ability's source, or with `TARGETING` its target. The walk over the
sources is the one the spells use (`costmods::each_source`). A program with such a row says so on each ability it reads
out (`Ability::priced`, in the unused `effect.additional`); `activate::ability_of` and the activation's frame
then count the changes in the ability's cost (`activate::costs::reduce::price`), so that each question whether it costs mana
reads the changed cost: an ability that cost none has one now, one reduced to nothing still pays `{0}` (118.5). What
asks about the target is added where a target's own reduction is (`reduce::locked`): the least of the targets
for the listing, the chosen one for the total. Only generic mana is changed, first more and then less
(118.7a); what the printed cost has too little of comes off the mana that X adds (`Ability::cut_left`, 107.3a),
and the mana that the ability's own text adds. A reduction that can't take the last mana doesn't compile: it counts
after the symbols are announced (601.2b, 601.2f), and `price` runs before. A mana ability has these changes too, if a
row says so (`ability_sort::MANA`), and the payment's search and the count of the mana read the changed cost
(`question::steady` says when it can change as the seat pays; 605.3b). A rule that makes them cheaper may bring
one to nothing, so a program with such a row has `Features::flex_mana`. In a program without a row for its sort the
cost is one byte test for an ability.

#### Coupled sources (no exact layer)

There is no bounded search over coupled sources: the exact layer (`EXACT`, 6
sources per seat, 730 leaves) was retired on 12-02 with its epic (#51, #619
closed), and the direct scans do its work. A mana ability counts in the
potential when it is free: no mana cost and no cost part past `{T}` but
sacrificing its own source, a chosen battlefield sacrifice (`leg::SACRIFICE`,
`leg::SACRIFICE_OTHER`), tapping untapped permanents (`leg::TAP_UNTAPPED`),
exiling cards from your graveyard (`spell_legs::EXILE_FROM_GRAVEYARD`; a
spell cast from that graveyard is no candidate while its cast is tested, nor
are as many other cards as its escape cost exiles, those no leg looked at
first, less one for each card a ready cost-free mana ability puts there by
sacrificing its own nontoken source before the costs are paid
(`legs::yard::to_come`, CR 601.2g-h, #6480): the listing walks again without
them when a leg looked at one,
`Listing::hold`, `Listing::reserve`, CR 601.2a, 702.138a, #6400, #6426; the
re-walk for life, `pays_for_life`, leaves them out too),
discarding or exiling cards from your hand (`leg::DISCARD`,
`spell_legs::EXILE_FROM_HAND`; every candidate card but those that what the
mana is for needs, "Hand cards kept back" below), removing counters from itself (`leg::REMOVE_COUNTERS_SELF`), once-per-turn/ever
limits, an "activate only if" restriction (read with a spell cast from the
graveyard already on the stack: a walk that read one, `Met::cond`, is walked
again with the card put there under an undo mark, `Listing::hold`, CR 601.2a,
602.5b, #6479; when the cast potential of a priority decision read one, the
decision is listed again with each hand card tested the same way,
`hold::relist_moved`, after one test of `Env::cond_read` per decision, #6492; only when the move can change what the
walk read: a count of a hand or of exile, a counted mana amount or branch (each also sets `Env::cond_read`) or the empty
stack a sorcery-speed mana ability needs, `Met::always`; on a board that reads a hand
or the stack, any characteristic but a counted power, or a power that a condition or an unnoted read takes,
`Met::fields` and `Met::reads_unnoted` against `chars::hand_stack_writes`; or a card a cost leg looked at, #6575), or a fixed `leg::LIFE` payment within
the seat's life (`potential.rs`, `free`), or a mana-cost conversion (`mana::coupled`).
Variable life and other chosen-object costs (a random or whole-hand discard,
battlefield exile) stay out of the potential. So a
payable cast that needs one may go unlisted; nothing is ever paid wrongly,
because payment runs the real abilities one decision at a time.

**The source kept for an outer cost.** While an ability that needs its own source is paid
for, a mana ability's cost may not take that source, and one function says for which cost
(`costs::outer::Outer::refuses`, asked by the listing's walk, the window and the pick; CR
118.3, 601.2g, 601.2h, 602.2b). A source the outer cost taps is refused for every cost. A
source it only sacrifices, exiles or returns, or puts counters on or removes them from, is refused
for a cost that gives it up, and may be tapped: mana comes before costs, and a tapped permanent can
still leave or lose a counter.
It can be tapped once only, for its own mana or for another source's cost, so in this window
the judge is asked about each listed mana ability (`tap_cost::given`): with what it taps
tapped, what it adds in the pool and the life its effect takes gone, can the payment be
finished? A sure no hides it. One that has to tap the source is hidden on "not known" too, if
the payment surely pays now. The window's own test (several abilities on one `{T}`) must not
hide one because another of them may tap the source now: what that test lists while the source
is kept stays, unless the judge says a sure no, and another one comes back on a sure yes. The
question which permanent to tap leaves the source out when
the judge knows a better one. The walk can
count such a source for both, so there a no of the judge offers the way out although the walk
finds the mana (`question::ask::cannot`). Automatic payment keeps to its rules' step until nothing pays after it;
then, or when they have none, it takes a step of the judge's plan, unless the plan holds one
the rules never take by themselves.

**A source that the cost taps and then gives up.** The parts of a cost are paid in the order they
are written in, so "tap an untapped creature, sacrifice this" can be paid with the source alone (CR
601.2h, 602.2b; `costs::spent`). The engine takes the source where its player has nothing else to
tap for that part; then the ability needs it untapped, and no mana ability may use it. Beside another
creature it does so only where the judge is sure that the payment cannot be made with that one tapped,
since it has to make the mana (`question::beside`): the ability is listed on the judge's sure yes, and
each question of its window is asked that way. The counting walks never read it so. With `{T}`, for
more than one tap, or in a mana ability, the source stays out of the tap.

**What the cost taps is not mana too.** The count leaves out a source that the tap leg cannot do
without. It does not see two creatures that it can each do without and that make the mana
together, or another source that gives up or taps the one that is left. So when it says yes for an
ability that taps what it chooses, and there are not enough permanents whatever the mana takes
(ones no mana ability wants, or more than so many units can take), the listing asks the judge
(`afford::spared`; CR 118.3, 602.2b, #6938). A sure no takes the activation off the list; "not
known" leaves it on.

**A source that is off can still start.** The walk counts no source whose condition fails now (CR
602.5b). Where a payment can make the condition hold, as when an artifact given up for mana adds to a
power that is counted, the walk notes that it left the source out (`costs::payable`), and the search
is asked. A count of permanents by what they are only grows less while a cost is paid
(`requires::stays_off`), so it notes nothing.

**Hand cards kept back.** One function says which hand cards a mana ability's
cost may not take, for every walk (`legs::held::reserved`, CR 601.2a, 601.2g-h,
602.2b, 118.3, 118.10; #6751, #6655, #6755). It asks what the mana is for:

- the cast a listing tests (`Env::hand_for`, set by `Listing::ask_for`, or
  `Env::hand_kept` by `Listing::with_leg`): the card itself while it is still in the hand, and as many
  of the cards that can pay the spell's own discard or exile as that cost takes;
- the activation or special action a listing tests (`afford::pays_with_admit`,
  `cost_only::ready_in`): its own card when it is worked from the hand, and the
  same count for its cost;
- else the payment open on the frame stack, below any mana ability's frame: a
  spell on the stack has left the hand, so only its cost still counts;
- else nothing: a cost an effect asks for, an attack or a block cost.

A listing still shares one walk that keeps nothing. A test whose kept cards a leg
of that walk looked at is walked again with them kept (`held::differs`); every
other test reads the shared walk. Two sources that want the same hand card are
given it in slot order, so a payable play may go unlisted when only the later one
pays; `offers --boards --hands` counts these.

The cost of a special action, "unless you pay" and "you may pay" are asked about in one place,
`activate::cost_only::ready_in`: with the count first and, where a mana ability can give more than was counted
(`afford::worth`, the same gate as an ability's), with the search (`question::offered::made`; CR 116.2, 118.12,
605.3a). A card in the hand that a special action works from is kept there in the search too.

The omission is reported, never a stall. A walk that has no room for a source,
or counts it narrower than it is, bumps `env.mana_approx`
(`crates/gx-core/src/control/activate/afford.rs`,
`crates/gx-core/src/control/cast/convoke.rs`), and the real-game bench
reports it per game as `mana_approx` and `mana_approx_max`
(`crates/gx-bench/src/real_cmdr/playable.rs`). `is_exact` reads the
counter: a potential built short skips the affordability prefilter and the
listing answers as it did before. A measurement of unlisted casts that matter
is the only thing that reopens the retired layer.

Two couplings are built, each in its own walk:

- Object cost legs (sacrifice, discard, exile, tap) meet Hall's condition: for
  every subset of at most 4 chosen legs of one pool, the slots fitting at least
  one leg number at least the sum of their counts, a slot counted once
  (`crates/gx-core/src/control/activate/costs.rs`, `pool_ok`).
  Life legs sum, and a sacrificed source is no candidate for another leg.
- Convoke and improvise: an untapped creature is a convoke unit of its colours
  with `generic` (CR 702.51a), an untapped artifact an improvise unit of no type
  with `generic` (CR 702.126a), for a spell with the keyword
  (`crates/gx-core/src/control/cast/convoke.rs`, `units`, `pays`).
  A waterbend cost is a part of a cost (`HELPED` in `crates/gx-prog/src/part.rs`)
  that lets each untapped artifact or creature of the payer pay one generic mana of
  it (CR 701.67a), for a spell, an activated ability, a ward or a payment an effect
  asks for. Where it is an X (`HELPED_X`), the search is asked about each X with as many
  helpers (`xcost::helped`, `x_leg::mana`), and a spell pays it also when its mana cost is
  not paid (CR 107.3a, 118.9d). What helps by that part alone pays for that many generic mana and no
  more, though the total has others (CR 701.67b). The number is locked with the
  total (`cast::total::HELP`). The walk counts so many of those that make no mana
  (`convoke::grant::room`), and the packed search holds the limit
  (`payment::table::Play::most`); the judge does not, and says nothing where the
  total has more generic mana than the part.

One object pays one tap, so a permanent that is both a mana source and a
convoke or improvise candidate is counted once. When its mana unit is
unrestricted and its mask covers its colours (a green creature that taps for
`{G}`), the mana unit dominates and the tap unit is not added. Otherwise the
source becomes one `Multi` bucket of exclusive alternatives, its mana and its
tap unit (`merge_slot_tap_pay`, `convoke.rs`;
`gx-core::mana::multi`), so a `{T}: Add {R}{R}` green creature still convokes
`{G}`. A source that cannot be merged keeps its mana and is counted in
`mana_approx`. Mana abilities come before the tap that pays (CR 601.2g,
601.2h, #6407), so whatever a mana ability taps or sacrifices does not also
tap to pay: its own "sacrifice this" ability with no `{T}` forfeits its tap
unit (`coupled::exclusive::tap_word`), and a permanent another source's leg
sacrifices or taps adds no tap unit (`legs::kinds::taken`). Mana that neither
taps nor gives up its source (a life or once-each-turn ability with no `{T}`)
comes first and its tap unit is added beside it (`coupled::exclusive::keeps_unit`).
A leg's victim is the walk's choice, made before the spell is known, so
`convoke::kept` also builds the supply where those candidates are kept out of
every mana ability's costs and tap to pay, and keeps the one that alone pays
the total asked about (`kept::Want`: the listing's total, or the cast frame's
locked plan, or before stage `TOTAL` the total it would lock; CR 601.2f), else
the one that alone pays the spell's printed cost, else the one that pays more.
It also leaves each candidate no leg took out of the kept set in turn, so a leg
may take that one instead: a land that taps another creature taps the one whose
colour no pip needs, and the one the walk chose convokes (`kept::left_out`,
#6473). Each mix is tried once per kind of candidate (`kept::first_of`: its
signature, name, power and toughness), with no count limit: copies and tokens
of one card make the same supply for a leg's filter by type, subtype, colour or
power, so a board of many like creatures costs a few walks.

A test that leaves a source out of the supply (the window's, for an ability that
gives the source up) reads each candidate's mana without that source too
(`tap_cost::needs`): a creature whose mana abilities each tap or sacrifice
others and are short of them then makes no mana, and its convoke tap counts
(#6952). Not where the ability tested takes others itself: it may take that
creature.

#### The judge

Its callers are in the table below. Every other listing and window still answers as described
above. The walk
gives each object one use before it knows the total, and second tries repair the boards where
that was the wrong one. `gx-core::judge` answers for such a board in one place: with these
objects, this pool and this life, can this total with the play's own object costs still be paid?

**The question** (`judge::Question`) is plain data; the judge reads no store. It holds the pool,
the life, the locked total with its `admit` mask, the mana abilities, what the play's own cost
takes, and three sets of objects: tapped, gone, in the graveyard. So one caller today and two
intended ones (the listing and automatic payment, #6704) ask the same thing:

- the listing asks it of the position;
- the mana window asks it of the position after one more answer: what that answer used is in the
  sets, its mana is in the pool;
- automatic payment takes the first step of the plan that comes with a yes (`Plan::steps`, after
  `Plan::thin` has left out what the payment does not need).

A step of a plan is carried out through `control::question::Way::act` only. It names the one
ability to activate and the mana that is to add, with a type for each unit the player picks (CR
106.1b, 605.3a). The judge counts a source with a row for each colour as one ability, whose name is
`judge::MANY`: the row that adds the type the plan needs is found by paying with each type in turn.
Where none is found the caller has nothing to do, which says nothing of the payment.

A cost that is one whole or another (a choice of costs, a mode) is one question each.
So is each way to pay a play's hybrid and Phyrexian symbols (CR 107.4e, 107.4f, 601.2b): the caller
names the way, and the life it takes is owed with the rest. A way that takes more life than the
player has now is offered where the search says that a mana ability gives it first (CR 119.4, 601.2g).

**One thing for two costs** (`question::twice`, CR 118.3, 119.4, 601.2h, 602.2b). The walk does not
hold what the play itself takes, so it can count one hand or graveyard card, one life total or one
creature for a mana ability and for the cost its mana pays. A yes of the walk is asked of the judge
where that could be, and only a certain no, for every way to pay, takes the play off the list. That
is where:

- the play's own cost takes an object or asks for one that has to stay (a card to show), or taps, delve
  or an effect help to pay it, and the walk met a mana ability that takes an object;
- the walk met a mana ability that taps other permanents, whatever the play takes;
- the play's own life and what the mana abilities could take are together more than the seat has;
- creatures help to pay and a mana ability costs mana: that mana could be a creature's own, for
  abilities only (CR 106.6);
- a mana ability costs mana and another one's cost takes a permanent: what is given up for the first one's
  mana cannot use that ability any more (`cast::twice::fed`).

A no of the count is asked about too where it ended early over the mana abilities that cost mana
(`mana::Told::Open`), for a cast as for an activation. A step of a cast before the mana window that finds no
way by the count and is not told by the judge asks the packed search, as the listing did (`cast::kick`).

A mana ability that another permanent's effect gives ends when that permanent leaves (CR 604.2, 611.3b).
`judge::Use::needs` names the giver, so the judge uses the ability before it gives the giver up. It is told
where one static effect alone gives the ability, the ability costs no mana, and the giver is another
object, on the battlefield (`question::given`). Elsewhere a no stays "not known" once the giver can leave.
A payment window that asks what is left once a giver goes first leaves out the abilities it gave
(`Asked::gone_first`). `judge::Use::quick` names in the same way the only effect that gives a new creature
the haste its {T} needs (CR 302.6), where the creature has none of its own.
What else such an effect gives is told too where it changes no payment (`given::told`): an ability that
adds no mana, a keyword like flying while no cost picks by keywords, a size while no cost and no amount
reads one.

A cost paid from two zones (craft, CR 702.167a; a forage, CR 701.61a) is two parts of the play's own cost,
one for permanents and one for graveyard cards (`question::mixed`). The judge is asked once for each way
to divide it: a yes to one is a yes, and only a no to all is a no.

**Mana spent as though it were of another type** (CR 609.4b) changes no cost. Every total of a cast, in a
listing and on the stack, for its X, its kicker and its modes, asks one function how the seat may spend
mana on this card (`cast::origin::top_permit::any_type::how`; a listing asks `listed`, which keeps the
rules it walked): a rule over the spell, asked of the face that is cast, the permission it is cast by, or the
effect that lets it be cast as it resolves (`Env::spend_for`, set while that cast is asked about; CR 608.2g).
The total stays as it was determined (CR 601.2f), so {G}{G} with {1} less is still two mana. How it may be
paid goes with the mask that says which restricted mana may (`admit`), as one of two bits (`mana::any`): any
mana pays as any colour, or as any type. So whoever is told a total and its mask is told this: the listing,
the bound of X, both judges, automatic payment and the payment. In a `Cast` frame it is locked beside the
total, in the byte behind it, for its source can leave to pay for it. Only mana is spent so. What helps
to pay is spent as what it is: a card exiled with delve and an artifact tapped for improvise pay for generic
mana, a creature tapped for convoke for that or for a symbol of its own colour (CR 702.51a, 702.66a,
702.126a). So `mana::any::eased` lets the taps pay as many symbols as they can first, and any mana pays for
what is left.

The judge is not asked where the card's move to the stack changes what a mana ability may take or
what its condition reads (CR 601.2a): it doesn't know that. Where a target could make the
cast cost less (CR 601.2f) it is asked at each such price (`costmods::eased::prices`), and not at all
where the X or the number of targets is still to choose, nor for a spell with `{X}` while a modifier
reads its mana value: a higher X can cost less than the least (CR 202.3e). Every other
play costs a few tests of what the walk noted.

All ways and prices of a play spend one purse here, half of the play's part of the listing's allowance
(below). On a full board, where that is less than 16 steps of the search (`twice::STEPS`), nothing is
asked and the play stays listed. The listing remembers the answer for the card, and for equal cards
that the play is not refused.

A play the walk does not find (`question::ask::cast`) also asks both ways to pay its cost with one purse,
its part of the allowance. Where the first way runs out over mana of different colours, which is asked
about after the rest, only what the rest took is charged (`Purse::another_way`): the second way has as
much as without such a source.

A graveyard cast that exiles more other cards than lie there (`cast::origin::escape`) goes on when the
sources that give themselves up make up the difference (`legs::yard::to_come`), or when the cost of some
mana ability could give up another permanent or discard a card (`legs::yard::buries`). In the second case
it is listed only on a sure yes: one payment has to put enough cards there and still pay (CR 601.2g-h, 702.138a).

**What an answer is worth** depends on what the question leaves out, and its type says it. Callers
never see the `judge::Question` itself.

- A *choice* left out (a mana ability, a way to help pay) could only help. A yes is a real way to
  pay all the same; a no is "not known" instead (`Asked::left`).
- A *cost or a limit* left out (life the play still pays, a permanent it still taps or gives up, a
  use that is spent) could only hurt. A no stands; a yes means nothing. Such a question is a
  `Partial`: it answers no or "not known", and has no plan.

`Asked::says` gives yes, no or not known, `Asked::way` a yes with its plan (`Way`), bound to the
question it answers, and `Partial::says` no or not known. What differs from the position a question
was read in goes in with it (`Change`: another total, more mana in the pool, life paid, objects
tapped or gone).

Every caller has a line here, with what its question leaves out that could hurt. A new caller adds
its line, and asks a `Partial` unless the last column says "nothing".

<details>
<summary>Every caller: 13 rows</summary>

| Caller | Uses | Leaves out that could hurt |
|---|---|---|
| the colour of one unit (`activate::unit_pick`) | no | nothing |
| the pips a creature's tap pays (`cast::convoke::split`) | yes, no | nothing; where an effect replaces a tap, what is chosen but not tapped yet could be counted twice: `Partial` then |
| a listed target, with what it adds to the total (`cast::costmods::taxed`) | no | what the cast's own cost takes besides mana: `Partial` |
| the mana that a mana ability's own cost takes (`activate::filter::judged`) | yes, no | nothing: the objects its cost takes, the life and the use are in the question (`question::used`), and a loss of life besides counts for a yes and not for a no. Where it takes graveyard cards: `Partial`, and the count's units stand. After 32 questions for one pick: not known |
| a play the walk hides (`question::ask::{cast, alternative, activation}`), and the cost or the X of a begun cast (`question::ask::announced`) | yes | nothing: the play's own cost is in the question |
| a hidden mana ability, and each other one of its source (`activate::sacrifice::judged::{next, rows}`) | yes | nothing; the mana the ability's own cost takes is tried unit by unit |
| what a mana ability gives up or taps (`activate::sacrifice::judged::dead`) | no | the mana, the life and the use of that ability: `Partial` |
| a step of automatic payment (`activate::sacrifice::auto::instead`) | no | what `question::used` leaves out: not known then, and the step stands. An eighth of one question's work, for a payment has many steps |
| a listed mana ability (`question::after`) | no | nothing; an ability that could be activated before its source is given up works on after that too, which can only turn a no into a yes (`Asked::outlast`) |
| what is tapped for convoke or exiled for delve (`cast::{convoke, delve}::losing`) | no | the same; each way the picks can stand for pips is asked about |
| the way out of a payment (`activate::sacrifice::judged::pays`, `question::ask::cannot`) | yes, no | nothing |
| a listed cast or activation that the walk pays for, where one thing could serve two costs (`question::twice`) | no | nothing |
| an attacker, with its attack cost (`combat::afford`) | yes, no | nothing for a cost of mana alone, the only kind there is: one payable with life has to go into the question. Where a tap could turn off a mana ability in it (CR 602.5b): `Partial` |

**A window's share.** Which object to give up is asked once for each group of equal objects (two that
can change places in every payment, `Asked::equals`), and not at all where all are equal or only one is
left. A window that asks several questions gives each the same part of what the judge may spend on one
(`Asked::share`, `judge::WORK`): the pick shares one allowance among its groups, the other types of a
hidden source share half of one. That is counted steps, never time, and depends on the board alone, not
on the order of the objects. A question that runs out is counted once more (`judge::count`): each
object left to tap has a weight, no activation adds more than what it taps weighs, and where the pool and
all that is left weigh less than what is due the answer is a no. Else it is "not known": the object stays
listed, the hidden ability stays hidden.

</details>

**The reader** (`control::question::window`) makes the question of the payment a frame stands in:
the pool, the locked total, what the play's own cost still takes (with the life for symbols
announced as life, CR 107.4f), the seat's mana abilities, and
the taps and graveyard cards that help to pay for a spell. A mana ability it cannot hold is left
out and noted (`question::left`): one with a cost of another kind, one that adds an amount
that is not constant and is not read as described below, or returns a permanent to the hand, where it could be discarded. So is one
with a condition (CR 602.5b) once something can leave its zone (`left::OFF`): a yes then needs no
such ability, and there is no certain no. It stays in where the condition counts permanents by what they
are, enough are left without all that a cost in the question could take, and no effect has its source among
that (`steady::on`). A type that another ability of its source adds without a
condition stays. It asks
nothing at all (`question::Skip`) for a cast with a spliced card, a cost of its own of another
kind, a condition that reads its own source, a replacement of the mana, or
more objects than the arrays hold. An object the payment already tapped to help pay is given up
for no mana, while its own abilities still work (CR 601.2g, 601.2h).

An amount that *counts the board* (`activate::question::counted`) is read when it is the one thing
left out and nothing in the question can change the count: the ability counts permanents by what
they are, and no cost in the question gives up, exiles or discards something; or it counts the
counters on its own source, which such a cost leaves alone. Besides, no mana ability of that source changes
counters by its cost, none has another effect than mana, and no static ability has a condition
paying could change (`question::steady`). A count of cards in a hand or of
what is tapped stays unread. An ability that adds nothing by the count, or by a type that was not
chosen, is left out without a note (CR 106.4, 106.5, 605.3b). A count is whole, too, beside a cost
that gives something up, where it is the same without all that such costs could take.

Once what is played has left the hand, *what an ability would add now*
(`activate::question::exact`) is read first: a power, a count that asks for one, and the way that the
board takes through a condition ("add {G}{G} instead"). It stands only if no cost in the question
gives anything up and no counter moves (`Asked::sized`): such a payment taps permanents, takes life
and adds mana, which changes none of these. Otherwise the question is read again without it.

Where the payment can change the count, or the amount depends on a condition, the *least* it can be
is read (`counted::Reads::least`): the count without everything that some cost of the question could
take, and for a condition that can end the smaller of its two sides. A source with that amount is a
real one, so a yes stands; the note stays, so there is no no.

**What counts the cards of a graveyard** (`activate::question::yard`) is read once what is played is on
the stack (CR 601.2a), as the least it can be, if `{T}` and mana are all the ability costs. The
question is read without it, and its rows stand behind the others (`question::turn::YARD`). They only
add ways to pay, and more to try on the same allowance: so every question is asked without them
first, whoever asks (`Asked::after`), and a yes stands. Where that leaves it open, it is asked with
them too, for what is left of the same allowance; a listing asks every way to pay without them before
it asks one with them (`Purse::first`). So reading a count hides no answer that is found without it,
and no play may cost more for it.

**The most a count of a graveyard can become** (`activate::question::most`) is read for a caller that
wants a no alone (a target that adds a cost). All that the costs of the question could take is put into
its owner's graveyard under an undo mark, the counts are read there, and it is taken back: a payment
that cannot be made with those amounts cannot be made at all (CR 601.2h, 608.2h). It is not read
where anything else is left out, where a condition or an effect could change with what moves, or
where a cost could take the source that counts.

**A counter that a mana ability puts on its own source** besides its mana
(`activate::question::after::puts`, CR 122.1, 605.3b) hides nothing of that mana where `{T}` lets it
happen once. It is not read beside a static ability with a condition or an effect worked out anew
from the objects there are, nor beside a cost or an activation condition that could ask for a size
(`Asked::puts`).

**A card discarded for mana** (`activate::question::fall`) is counted by a source that counts the
graveyard (CR 605.3a, 608.2h). Where a cast has no yes and an amount is left out, one such discard is
made under an undo mark, the question is asked on that board, and the discard is taken back: a yes
is a plan that begins with it, and anything else changes nothing. The listing, the step that picks
how a spell is paid, and the mana window ask so. It is not tried where an effect could replace the
move (CR 614.6) or a triggered ability hears it (CR 603.2). One card of each kind that the counts, or
the abilities that can discard it, tell apart is tried, so the order of the hand and of the permanents
does not decide what is offered; never two in a row.
The values of X a cast can announce are asked about on one reading of the board and of each discard,
and share what one question may cost; so the highest X that is offered can be lower than the highest
that could be paid. The answer that picks an X asks about that X alone, with the full cost.

**Two mana of different colours** (`activate::question::differ`, CR 105.1, 106.1b) are a few uses of
one ability, each with some of the colours for its first unit and the others for its second, so
that no payment takes one colour twice. Together they hold every pair. An ability that could be used
twice is left out and noted. While the ability's own cost is paid, its mana is to come in one of
these ways (`activate::question::coming`), so that the cost takes the mana the rest can do without.

These many uses must not cost another source its answer, because the work of a question is bounded by
their number. So one question is asked as two (`Asked::after`): first without the uses of different
colours, and without what follows from them (a smaller count, a condition that could end), where a yes
stands; else with them. In a listing the
second has what the first left to spend, and at least half; in a payment under way it has as much as
the first. A use whose
mana the play and its costs cannot be paid with is not in it (CR 106.6).

**An effect after the mana** (`activate::question::after`) is passed over only where it waits: a
trigger set up for later goes on the stack when a player would get priority, which is after the
payment (CR 603.3, 603.7, 603.12), and a mark that keeps the source from untapping later (CR
502.3). Any other effect beside the mana leaves the ability out, noted.

**A counter put on as a cost** (CR 118.3, 122.1) is held for an ability with a limit of uses each
turn: the limit is what ends it. Where a counter could change what the question reads, such as a size
that a cost, a condition or a static ability looks at, the ability has no use in it, noted.

**Counters removed as a cost** (CR 118.3, 122.1, 602.2b) limit how often an ability without `{T}` is used: the
counters on its source, shared by all such abilities of it. The source can be the one whose own ability is paid
for, with `{T}` in that cost: removing a counter doesn't tap it (CR 601.2g, 605.3a). The walk behind the
priority list leaves out all of a source that the cost taps, so there the list asks the judge. Counters that
the play's own cost removes from that source are not there for its mana ability, in the list and in the window;
a no is noted where the two name different kinds. Left out and noted where another mana ability of the source puts some on or removes some
beside `{T}`, and, as above, where a counter could change what the question reads.
A counter that the play takes from one permanent of its payer's choice (`Asked::add_near`) can be one that a mana
ability leaves: the permanent has to be there with it at the end. Only +1/+1 and -1/-1 counters are asked about so,
as what they are taken from is read again after each step; other kinds are left out and noted.

**An alternative cost that taps permanents** (CR 118.9) is asked about when the walk without those
permanents cannot pay: one of them can have a mana ability with no `{T}`, used before it is tapped.
The tap is the cast's own cost in the question, so what it taps is tapped for nothing else.

**A mana ability that costs mana** goes in with its cost (`Use::fee`): the total its activation
locks (`costs::reduce::total`, CR 601.2f), with the mask of an ability of its source
(`admit::listing`, CR 106.6), not the spell's. Left out and noted are a cost lowered by a count of
permanents, which the payment could change, and a symbol to announce (CR 107.4e), which a mana
ability has no step for: the compiler makes one ability of each half of a hybrid symbol
(`layout::split`), so no compiled card has one. A choice of colours is a row for each, joined into one ability
that adds any of them (`Asked::join`) where they share a limit (CR 602.5b): "no more than three
times each turn" is what is left of three. With no `{T}`, limit or object to take it is limited by
the mana alone. The judge makes the mana for a cost
before the activation. The rules also allow the activation first and that mana after, in its own
window (CR 605.3a), which differs only when that mana gives up the ability's own source (CR
113.7a): where another ability can, the question is noted (`left::FED`).

Damage a mana ability deals and life it loses besides are not counted by the judge. As a rule they never
help, so a no stands: lifelink gives back what the damage took. They help where damage of a lifelink
source takes no life of its player (infect, another recipient or a redirect, CR 120.3b, 614.9), or an
effect raises a gain, changes a loss of life, or puts more than nothing in the place of damage (CR
614.1a, 615.5). What one activation leaves its player more (`Use::gives`) is read from the replacement
loop itself, on the event that the ability would cause, in the best order that player can choose
(`activate::question::comes`; the loop writes nothing). It counts as nothing where it is not sure: the
ability's amount is no constant, the damage goes to a target or comes from another source, another player
chooses, an effect can be declined or is there once. It counts as nothing too while something on the
battlefield could turn off with a tap or at another life total (CR 611.3a), or an effect changes a
payment of life (CR 118.3b, 119.4; `comes::steady`).
Where the answer is no yes, `question::gain` activates each `{T}` ability that gives life first, each once
its own cost is there, reads the abilities that cost more life than there was, and asks what is left. A
yes to that is a way to pay (`Why::Gain`), and an attack is offered (CR 508.1i). Anything else changes
nothing: a no stays a certain no. Where life is paid too, a yes is unknown if the
plan's abilities take more of it than the payment leaves (`Use::hurts`, `Asked::sure`, `Why::Hurt`;
CR 119.4, 120.3a). That is any amount where the amount is no constant, or an effect replaces damage or
a loss of life (CR 614.1a). A creature
only tapped to help loses nothing. More life still owed than there is (a mana ability took it) is a no.

A card a mana ability sacrifices or discards is there for a graveyard cost paid after it (CR 601.2g,
601.2h): the cost names it (`Take::from`) although it is not in the graveyard yet, so a mana
ability short of cards now is in the question too. Named are the caster's own nontoken cards whose
move nothing replaces (CR 404.2, 111.7, 614.1a). A forage is two abilities of one source, the exile
and the Food (CR 701.61a); without `{T}` and with a limit it is left out and noted.

A mana ability with a cost of another kind it cannot pay yet is noted when it could be paid later.

What an activation could switch on is noted too (`question::frees`, `left::OFF`), so a no is
unknown then. After any activation: a mana ability whose condition fails now (CR 602.5b), a
permanent with a conditional static ability or prohibition (CR 611.3a), an effect that reads what
is tapped, an untap cost, a counter put on as a cost. When something can leave its zone for mana:
an effect or a prohibition whose source is among it (CR 611.3b, 614.17; "can't be activated", a
loss of abilities, a change of types), or one that is worked out anew from other objects. Of one that is
worked out anew for its condition alone, only what that condition looks at counts (`steady::anew`). What another
player's object gives itself alone (size, keywords, what it may do in combat) matters to no payment
(`steady::apart_from`; CR 118.3). It asks
what could change, not whether that helps, so some colours stay listed for nothing.

Some conditions stay as they are while a player only taps permanents, gains or loses life, spends
counters and adds mana. What a condition looks at and what a step changes are said in the same words
(`gx_prog::touch::Touch`): store facets, and the zones of the objects they are of. Each kind says its own in
its own row: the condition of a static ability in `static_cond::gate` (CR 611.3a), a test of a filter in
`filter::atom::ROWS`, a count of this turn in `tally::ALL`, a condition or a part of a cost in
`gx_prog::part`. A tree of conditions looks at what any of its conditions looks at. The payment names
no kind: it asks whether the two sets meet (`question::steady`), and a no stands where they do not. A
condition of a static ability without a row does not compile (`engine:static condition reads unknown
state`).

<details>
<summary>Full numbers: what a payment changes, 7 rows</summary>

| Step | What it changes |
|---|---|
| every mana ability | what is tapped; the uses of abilities this turn; the mana pool, and what the stack keeps of it |
| the payer's own spell as it goes to the stack (CR 601.2a) | the cards in the hand and on the stack: once it is there, or where the listing asks again with it there, nothing |
| life paid, lost or gained | the payer's life total, life gained or lost this turn; another player's life total only where a mana ability gives life (`touch::OTHERS_LIFE`) |
| damage to a player (CR 120.3a, 120.3b) | the same, damage dealt this turn, and the counters of a player |
| a counter put on something or removed | the counters of permanents and what a land could produce (CR 106.7); only of the source, where a condition reads that source alone (`steady::apart`) |
| energy paid (CR 107.14) | the counters of a player |
| an object that leaves | which objects are in the zone it leaves, and in the graveyards, hands, libraries, exile and the command zone; a size that counts any of them; what a land could produce, where a land leaves or the amount of some land is counted or depends on a condition |

</details>

A power or a toughness is read as everything that an effect may count for it. Nothing in a payment
changes whose turn it is, a designation (CR 702.131c, 726.2), what attacks or blocks (CR 506.4), what is
attached, or a count of spells cast: an ability that triggers waits (CR 603.3). Of another player a
payment taps nothing, and changes the hand and the graveyard only by a permanent that goes there
(CR 400.3).

Where something could leave its zone for mana, a condition on that zone is in doubt, but for one
that reads its own source alone, where that source stays. A mana ability that has a condition is not
counted on then.

What is begun already goes on (`Asked::begun`). A mana ability under way changes what the parts of its cost
change, those that are paid already too, until the whole cost is paid (`Ability::changes`), and what its
effect does, read from the events that its ops may emit (`Ability::does`). A card that is cast from a graveyard leaves it (CR 601.2a). All that a payment
can change is in doubt where an ability under way does more than a question holds, and where an effect
replaces the damage, the loss or the gain of life of a mana ability (CR 614.1a).

An ability that adds no mana as it is printed (the one that stands for a color no land could
produce, CR 106.5, 106.7) is left out without a note.

A mana ability whose own cost is being paid is not in the question: its source is tapped or it is
off. What that cost can still take is named beside the question (`question::hand`), and counts as
able to leave. An object offered for that cost whose going could itself turn something on is never
hidden (`question::holding`); an effect on its own source alone is no reason, for nothing that is left
feels it end. While it is being paid no amount that counts the board is read if it moves
something (`Hand::moves`), and there is no certain no if a mana ability's damage or loss of life gives
life or could once an effect on it is gone (CR 120.3f, 119.4).

Nor is there a certain no when a cost can move something and an effect replaces such a move, unless it
puts the object into exile, a library or the command zone: it may stay, the cost paid all the same, and be there for the next (`question::stays`,
CR 118.11, 614.6).

**The answer** is yes with a plan, no, or unknown. A window hides an answer only on a no;
automatic payment steps only on a yes; on unknown the caller does what it does without the
judge. These are never a no:

- the caller left out something that could help (`Question::more`): the notes above, and a
  "tapped for mana" trigger. What the caller leaves out can only help, so a yes
  stands. What could also hurt, a replacement of the mana, is not asked at all;
- a card the payment puts into the graveyard and no cost names could pay a graveyard cost: one the
  play's own cost gives up, one a replacement may move, any when a cost takes only some cards
  (`Question::fed`);
- the order of two activations of abilities that feed each other's graveyard cost is open
  (`Why::Order`);
- the search spent its work (`judge::search::WORK`): nodes times abilities in the question, 4,096 in
  all, so a question costs the same at the most whatever its size. It also ends after `BUDGET` payments
  asked for (256; fewer where there are more abilities than 16), or as many numbers of times as nodes
  for sources that cost only life or mana, past the first number of each (a number
  is never more than the life the sources before leave allows); and spent half as much again with each type of a
  source that picks one as an ability of its own (`judge::by_colour`): a type fixed early rules out
  more. `few_questions_run_out_of_steps` (`payment_window_search/budget.rs`) holds how often that may
  happen on dealt boards;
- a mana ability only its mana cost limits adds two or more units, so nothing says how often it is
  worth activating, or two objects with such abilities leave for one cost (`Why::Order`);
- the question does not fit the fixed arrays, or its mana the supply's.

**The search.** Each object is given at most one tap (its own `{T}`, a part of another source's
cost, a part of the play's, or convoke and improvise) and at most one way to leave (its own
sacrifice, another source's cost, the play's), CR 118.3. Six things keep it small and right:

- *A bound from above.* Before each object, the most mana every ability could still add, objects
  without their uses counted for everything at once. When even that does not pay, the branch is
  cut. The bound is never too low.
- *A count of the objects* (`judge::search::spare`). An object is tapped once and moved away once (CR
  118.3). For the objects one or more costs choose from: what the play and the abilities settled on
  still take of them is owed, and those left make no more, of each type and in all, than the best
  ability makes with each. An ability whose own mana cost has a type nothing makes is left out, one whose
  mana neither the total nor a mana cost admits (CR 106.6) too if it gives up nothing and gives no life, and
  no object is given to the cost of one whose source is used for something else. What this needs is
  made ready only when the plain sum of the mana does not already say no.
- *Equal objects in one order.* Two objects that can change places in every payment (the same
  abilities, takers, state) are given their uses in one order. An object given its uses before
  both, and used by one of them, switches this off: the change would move its use too.
- *A second use.* A card given up for a mana ability may also be the card of a later graveyard cost.
- *An order at the end* (`judge::order`). An object leaves after everything else it is used for,
  and what is tapped to pay the total does not leave for mana before it (CR 601.2g, 601.2h). An
  activation never takes what another one needs but by such a leaving, so the plan is found by
  making any activation that can be made next; if some are left, they form a circle.
- *The exact matcher at the end.* `mana::pays` decides over the pool and the mana made, so
  restricted mana, snow and mana of any colour are matched as everywhere.

**Mana that costs mana** (`Use::fee`, `Question::fees`; CR 602.2b, 605.3a). The bound counts such an
ability for what it adds past its cost. Where one is used the order and the payment are one search
(`judge::fees`):

- what is made without mana goes first, since it takes nothing another activation needs;
- then each ability with a mana cost that could be made next is tried. After each step
  `judge::flow` matches every unit to a pip: a cost already paid takes only units made before it,
  one still to come takes any but its own mana, the total takes any. While something is still to
  come this says no only when no way of going on pays; at the end it is exact;
- an ability with no `{T}`, no object and no limit of its own ("{1}: Add {G}") is tried after every
  step. With `c` units in and one out, `units / c` uses are enough: in a shortest payment no use
  goes back to an earlier one through such abilities alone, so each has `c` units of its own made
  by other means. An object with one leaves only after the others a cost could take.

Delve takes the cards in the graveyard that no cost took, and what a mana ability sacrificed or
discarded before (CR 702.66a, 601.2h). Whether the spell has delve is a fact of its own
(`Question::delves`): with an empty graveyard the set of cards is empty too, and mana abilities can
still put cards there. A replacement that could catch such a card makes a no unknown (CR 614.1a).
One that exiles every card, and whose source the payment cannot give up, leaves the card out for
certain (`activate::never_falls`).

**One allowance for a listing** (`question::listing`). A listing asks about one play after another, and
a question the judge can't answer costs the most. So its plays share `LISTING` steps. Each has the
same part of that, set by how many could be asked about: the spells the listing looks at (every card
and each face) and the permanents' abilities with a mana cost. Abilities of cards in a hand or a
graveyard are not counted, so with those a listing can take more. The board alone gives that number,
so no answer depends on which play is asked about first. How far a search gets with its part can
depend on the order of the permanents. A play that asks several questions uses its part up from one
to the next (`Purse`). Past its part a question ends as not known. `priority::enumerate_suffix`
begins and ends the listing; one that asks nothing writes no more than that. In between the pool and
the mana abilities are read once and copied for each question (`over`). They are read again for a
cost that takes life, where that changes how often one can be activated, and for one that gives up
something an amount counts, unless a mana ability could give it up too, since then no count holds it.
Outside a listing nothing is kept, and the part is the same. Getting a question ready costs much on a
crowded board, so a listing asks about 16 paid mana abilities at most, fewer where the board is read
again (`listing::MANA`).

**The abilities of one object stand together** in a question. The search counts them as one block, so
apart they would give a no to what can be paid. They are sorted once everything is written into it,
and the judge answers a question where they stand apart with "not known" (`Why::Apart`).

**Checked** against a player that makes every activation in every order: `payable_search/judge.rs`
on the invented cards, from every position the player reaches, and `tests/judge.rs` on dealt
questions with the shapes those cards leave out. Each plan is played out as well. What it says on
boards of real cards is counted by `offers --boards --windows --judged`.

##### Who asks the judge

**The listing** (`question::ask::{cast, activation}`) asks where its walk over the sources finds too
little mana for a play and could be wrong: a cost looked at a permanent another could use, the mana
abilities could use up all the life there is, or the walk left something out (`Met::contested`), and all
sources together make enough (`question::reach`). The walk gives each permanent to one cost only, in the
order it meets them, and counts no life that a mana ability gives. So it leaves out one that costs more life
than there is, and notes it: another can give the life first (CR 119.4, 601.2g). On a yes the play is listed.
An ability that works from a hand or a graveyard (cycling) is asked about like any other, and so is a
cast from the graveyard with flashback or aftermath (`question::ask::from_yard`, CR 702.34a, 702.127a), by the way to cast that the listing tests (`cast::Way`).
It is not asked where that no is sure (`mana::lacks`): the whole supply, with the yield of every mana ability that costs
mana given at no cost, holds too little that may pay for it (CR 106.6). The count's own search proves nothing: it gives up
on three such abilities in a row (CR 601.2g).
Where that cost moves the card itself (embalm), no other card stands in for it (`Asked::add_itself`, CR 702.128a).
A spell with `{X}` is asked about at the least X that has a target (CR 107.3a, 601.2c), also beside a
required cost that taps or sacrifices something, unless that cost reads X itself. A cast that has
begun asks again where a step chooses between two costs (CR 118.9, 601.2b), and for each higher X
(`question::ask::announced`). Beside such a required cost it also asks which X the walk offers and
nobody can pay (`question::ask::refuses`): the walk counts what that cost takes as mana too (CR
118.3). Each X with a certain no is left out, one between two others too where the price falls with
X, and none is while the spell still has targets to choose, which could make it cheaper. When every
X would go, all stay.

A cast is paid for with its card on the stack (CR 601.2a), so a count of the hand is one less. Where
that can change what the walk read, the listing tests the card again with a walk made there, and only
that test asks the judge: what the cast's own cost takes and the mana abilities are read with the card
on the stack too (`cast::on_stack::with`). `ask::cast` takes the board to read as a value only
`Listing::reads` makes, so no caller can leave the test out.

**A permanent whose effect stops mana can be given up for mana itself** (`activate::question::freed`, CR
601.2g, 605.3a, 611.3b). The question reads each mana ability on the board as it is, so mana that comes
only once the permanent is gone is in no question. Where the judge says no yes, such a permanent is given
up under an undo mark, the question is asked there for the same total (CR 601.2f), and the permanent is
put back. Which permanents count is read, not listed: one of the seat's mana abilities has to be there
after that was not there before. The mana that a source adds only until then can be taken first, a second
permanent can be given up after the first, and where the judge does not hold a source, the walk is asked
on that board. The listing, an announced X, the mana window and automatic payment ask the same way. A
listing looks for these permanents once, and only where a cost looked at a permanent whose static ability
does more than give a bonus.

**The mana window** (`activate::sacrifice::judged`) asks where a test of its own hides an ability
that could be activated. On a yes the first ability of the judge's plan is listed, and with it
every other hidden ability, of any source, after which the judge says yes: a source that adds one
of several types is an ability for each, and each type that pays is offered (CR 601.2g, 106.1b).
That another ability of the source passes the test is no reason to hide one: a permanent tapped for
convoke can turn a source's second ability on (CR 602.5b, 702.51a), and its first is then tested too.
The question is built once for the window and takes a part of one question's work for each ability.
A mana ability of the play's own source that neither taps it nor gives it up is asked about too
(CR 602.2b). When the window's own bar leaves no mana ability at all, the judge is asked before the
payment is given up. An attack or block cost's window asks the same way. "Not known" changes nothing.
**What a mana ability gives up or taps** is a second question (`judged::dead`, CR 118.3): while a spell
or an ability is paid for, an object after which nothing pays is not offered. If that is said of every
object, all are offered. The packed search is asked first (`packed::window::pick`): what is left of the
mana ability is a row of its own (`rows::Rest`), used once and before any other, and each object is asked
about with that row. It is there although the ability's own `{T}` has tapped its source, or its use of the
turn is marked. The judge, and the test for a tap, are asked only about the objects that the search does not
know. To them a cost that returns a card to a hand is no question: the card could be discarded for mana,
which they do not hold. An attack or block cost's payment does not ask this yet.

**An answer the window lists itself** can use up what the rest still needs (CR 601.2g, 118.3): a mana
ability that taps the creature another cost has to take, gives it up, or pays with the only mana that
fits; a creature tapped for convoke whose own mana is needed; a card delve exiles that a source of mana
has to exile. `question::after` and `question::helped` ask about the payment after each such answer, and
it is left out on a sure no. These rules keep an answer that pays on the list:

- Nothing is left out unless the judge first says that something surely pays.
- Nothing is left out where the question leaves something out, or life could come while a cost is in hand.
- An answer that the judge's own way to pay starts with, or leaves alone, isn't asked about.
- If no answer would be left, all are listed.

The list is made first. The judge is asked only where a source could use something up
(`activate::sacrifice::Eats`), where the play takes an object itself, or where the list has an ability
that no test could decide beside another one of its source (`Lister::loose`): the source may give a
second use that the test does not count, and then the choice of colour matters. The window takes exactly
the answers it lists (`pay::losing::refused`). The pick lists of convoke and delve ask the same of each pick beside those
picked before, and delve's list lowers its largest number of cards where they're all alike.

Most payments stand whatever is answered, and a cheap test says so before the judge is asked
(`pay::plenty`, `activate::potential::surely`). It adds up the pool, the sources with plain mana
abilities, and the creatures that could convoke. It counts each source once, for the least that any use
of it gives. A source counts for nothing if its amount, condition, cost or right to be spent is more
than `{T}` and fixed mana. The payment stands if that pays:

- the total, together with the most generic mana one of the abilities costs;
- the total again with any one source taken out, where an ability takes one object, since the object
  could be that source.

The window counts so once (`pay::finish::free`), where the play's own cost takes no object and no life: mana
says nothing of whether those are still there. Where the payment stands, every answer that costs `{T}` or
gives up its own source alone is listed at once, unless that source helped to pay, and nothing is searched:
the board is read for the search only when an answer comes that the count does not cover. A tap is checked by the same question for that one
ability, not by making the list again (`activate::pays_by`). On its fixed boards the payment check asks the
search about each answer that the count lists (`mutant::compared`, 16 "The payment check").

The test gives no answer, and the judge is asked, where an ability costs mana of a type or several
objects, or the play's own cost takes life or an object. A kind of cost it has no name for counts as
taking something. The one exception is an object that serves tapped, beside abilities that cost `{T}`
alone. In a debug build the judge is asked wherever a test says that it need not be, and it is an error if
it refuses a listed answer there (`pay::losing::twin`).

**What the window lists** (`pay::finish`, CR 601.2g, 602.2b, 605.3a): every answer after which the payment
can still be finished, and no other while there is one. For each mana ability the player could begin, the packed
search says whether a way to pay is left once it is announced (`question::packed::window`). Its own mana cost
may be made after that, so an ability is listed before its mana is there. Where the search does not know,
the older tests decide (`pay::before`).

A mana ability announced inside a payment gets a window of its own where the pool does not pay its mana cost
(`afford::fed::opens`). Where the pool pays, it gets one only if paying at once loses the payment around it and
another answer first saves it: other mana pays for it, or its source is given up in between, which the ability
does not need any more (CR 113.7a; `pay::finish::waits`). An ability under way is not announced again before it has
resolved (CR 605.3c).

**How deep.** The undo buffer holds four marks. The spell or ability that is paid for takes one, and so does each
mana ability whose cost has a part besides mana and `{T}` (a sacrifice, life), until it has resolved. The frames
under way hold three together. The fourth is free for a caller: a search opens its own on a posed list and
answers by number, so the list counts the marks of the frames, not those that are open. The third is for the ability
that is being paid for. One announced where only that is left waits for its mana without a mark and takes it as the
first part of its cost is paid (`activate::room::late`, `room::mark`), for until then it has written nothing. So
abilities can be announced inside each other as deep as the board allows (CR 602.2b, 605.3a). Given up before that,
such an ability leaves the mana made for it in the pool, which CR 734.1 allows; one that has its mark takes it back. An
ability that costs mana and `{T}` alone takes no mark. Past four abilities under way the search does not know, and the
older tests list only what the pool pays for.

**The way out**, "give the payment up" (CR 601.2h, 734.1), is offered where the walk finds too little
mana, unless the judge finds a way the listed answers can carry out. The mana cost of a mana ability
needs care: the engine picks that mana itself, asking the judge only up to a bound (`filter::judged`),
and past it the plan can need the unit it takes. Where the ability also takes its `{T}`, an object or
one of a number of times, that comes to an end: each activation leaves less, and the window after
one that took the wrong mana asks again and offers the way out once nothing pays. An ability that
only mana limits (`{1}`: add `{G}`) can lead back to the same window for ever, so a payment whose plan
has one lists the plan's next ability and the way out. A certain no counts in one place: where the play gives its source up, the way out is
offered even if the walk finds enough mana, since the walk does not see what else is due
(`question::ask::cannot`).

A source an ability's own cost gives up can be tapped before that (CR 601.2g, 601.2h). Where that cost
also taps what it chooses, the engine lets no mana ability tap the source (`costs::outer`, #7090), so
a yes the window acts on does not count that way (`Asked::as_asked`).

For each source this window asks about each set of permanents a tap cost could take
(`tap_cost::given::leaves`). It asks no more than the list needs: the payment as it stands once for a
listing, one of the sets that differ only in equal objects (`Asked::like`), no set after the one that
settles the row (a yes; for a row listed already that need not tap the given source, any answer but
no), and one of the sources that are equal, of the same card, only tap or cost life, and whose
abilities have the same numbers (`Asked::twins`: two effects that came in another order number them
otherwise). An answer that is not known is never taken over for an equal object: the judge may get
further with that one.

#### Cost parts

A cost is a mana cost and a list of parts (`gx_prog::spell::Leg`: a kind, a number, a filter). What a
kind is stands in one place, the table in `gx_prog::part`: one line for each kind, which makes both
the kind's number and its entry (`Part`). A kind cannot be written without an entry, and a number
with no line is a part that nobody can pay. An entry answers:

| Field | Question |
|---|---|
| `does` | what paying it does: tap, untap, exert, show, put or remove counters, give up, pay life or energy, count a use, or nothing (a condition, a note for the effect) |
| `takes` | who or what is taken: nobody, the source, the permanent it is attached to, objects the payer picks, objects drawn at random, every object that fits |
| `from`, `to` | the zones the objects come from, and where one that is given up goes |
| `flags` | the exceptions: "another", what the effect reads afterwards, a part not asked about in advance |

The rules code reads the entry and no list of kinds of its own:

- whether a part can be paid, and with which objects (`activate::costs::payable_without`, `pick`,
  `yard::{zones, takes_from}`);
- the event that pays it (`activate::costs::event::of`), one maker for an activation, a cast and a
  payment made as an ability resolves. Whether an object can pay asks about the same event
  (`event::cant_give`, CR 614.17b), so what is offered and what is paid cannot disagree on it;
- what the payment judge counts as gone (`lost`).

Life is paid by one function, `activate::costs::life::pay`: a part of a spell's cost, a part of an ability's,
and the symbols announced as life (CR 107.4f, 119.4). It proposes the loss through `act`, so replacement
effects change it and triggers see it (CR 118.3b). The caller moves its frame on first, as a replacement may
ask something, and takes the play back where the life cannot be paid.

A part whose number is the announced X (CR 107.3a, 601.2b, 602.2b) is a kind of its own whose entry names the
plain kind (`plain`): X permanents tapped or sacrificed, X cards exiled or shown, X counters, X energy. X is
announced before the targets are chosen, at most what the whole cost can take, and the cost stage reads the
part as the plain kind of that X (`activate::xcost`). Two objects or more of one part are one pick list
(`activate::costs::several`), cards that are shown too: they stay in the hand, so the list is what keeps one
from being shown twice.

A new kind is one line of the table. A kind that needs more than one event (exert, loyalty, the
source's own counters) names its own function in `activate::costs::run`.

#### Real steps inside a listing

`control::real::trial` makes steps of a payment by the rules code itself, on the game itself, lets
its caller read the board there is then, and takes everything back. A step is a mana ability and the
answers to what it asks. It is what answers a step that packed records cannot hold, and what those
records are compared with.

- It runs the frames it pushes by the handler table and never by `step`, which would return the
  decision that is already pending.
- It takes a savepoint ([03](03-events-journal.md#savepoints-d6)) and no undo mark. A mana ability
  with cost parts begins without the mark it has in a game, so a trial fits under any marks.
- The undo raises the generation of every facet it touched (D11), so no view and no memo made in the
  trial is fresh after it, and none made before it is wrongly fresh. The one it puts back is that of
  `CONTROL`, the tag of the pending decision, which no view is keyed by. What a listing keeps in
  `derived` and in the working memory is set aside before and pulled again after (`real::Aside`).
- A question that puts one card on the stack or gives one permanent up under an undo mark
  (`cast::on_stack::with`, `activate::question::fall`) ends the same way (`real::taken_back`): the list
  goes on over the views, so they are those of the board as it is again. Debug builds ask it before
  every entry of the walk (`real::stands`).
- An ability with a random or hidden result (chance, a shuffle, a draw, a look, a reveal) is not
  begun: nobody may look at such a result and take it back (CR 734.1).
- A trial opens no payment window: mana that a step costs has to be in the pool.
- The payment search names the units that pay for its step, and they pay at once (`activate::pay_with`;
  CR 118.3a). What the engine itself would take is worked out only where that way is not in the list:
  asked at every step, that one question took nearly all the time of a long listing.

`gx-scenario`'s `trials` test runs every scenario with trials made inside every listing
([16](16-scenarios.md#real-steps-inside-a-listing)).

#### Packed rows

`gx_core::payment` holds what a seat's mana abilities cost and add as flat records, and what one
step does to them: `payment::table::Seat` (832 bytes, one row of 10 bytes for each way to use an
ability) and `payment::table::State` (124 bytes, the position).
`control::activate::rows::build` makes both from the board, and is where the rules are:

- A row is the ability's cost parts by their entries ([Cost parts](#cost-parts)): its `{T}`, life or
  energy, what becomes of its source, at most one set of objects to pick from with their number, one
  limit (uses this turn, counters on the source) and its mana cost after reductions.
- An ability that this payment can never use has no row: one that needs priority (CR 602.5d,
  602.5e), or whose condition fails and cannot change while a cost is paid (CR 602.5b).
- Abilities of one source, one after the other, that differ only in the type of their mana, in the
  order of the types, share a row. The ability for a type is then the row's own plus the number of
  the row's types below it.
  In a payment window the ability asked about gets a row for its own type: in place of the shared one if
  its source is used once, beside it if it can be used again (`window::rows_of`). No row says whether the
  shared one is one ability with a choice of types or as many abilities. One is not begun again before it
  has resolved (CR 605.3c), another can be. So where nothing pays but a use of the shared row inside the
  one beside it, the answer is "not known" (`Next::beside`).
- A forage is two rows of one ability, one that gives up a permanent and one that exiles cards of the
  graveyard (CR 701.61a; `parts::ways`).
- What a row cannot hold makes it **open**: a second pick part, a sum, X, a counter put, a
  condition that a cost can change, mana that is replaced, an amount that is not told. No step that
  could change such a condition or amount is made ahead; mana, life and damage in fixed numbers hang on
  nothing (`packed::fixed`).
- A triggered mana ability resolves at once (CR 605.4a), so what it adds is part of the row that it
  hears (CR 106.12a; `rows::heard`). Which ones hear a tap is asked with `mana_trigger::hears`, as
  the rules code does. The row takes the mana where the trigger adds fixed units, or units of a
  chosen type. "One mana of any type that land produced" is one more unit of the type that the row makes, and
  where the row picks among types, of the one picked: a land for {R} or {G} makes {R}{R} or {G}{G}
  (`heard::of_tap`). The count of the list leaves that unit out where the type hangs on a choice and notes the
  source, so that the search is asked (`manatrig::chosen_with`, `Met::left_out`). As it resolves, its routine
  reads the types made from `ctx.event_b`. It is open beside a trigger that does anything else, that hears one type of a choice,
  whose mana is another player's, or whose filter reads what a cost can change; and, where one hears a
  sacrifice (CR 605.1b), if the ability gives anything up. Where a cost can take the trigger's own source,
  the step that takes it is open (`Triggers::hears`) and every source has rows, for a tap adds less after
  it. The list asks the search about such a board (`Met::hears_beside_legs`): the count hears every tap.
  A source that its own cost gives up is gone when the ability resolves. The rows that hear it as it
  last was (CR 113.7a, 608.2h) are pended as it leaves, with its image, and never reach the stack
  (`trigger::tapped`); a trigger whose own source is given up so hears nothing (CR 603.10).
  One that adds mana of the colour its source chose, or for each of some permanents, is read as the board is now
  (`ForMana::words`); where a step could change that count the source is an open step (`rows::heard::counts`).
- A condition and a counted amount are read once, when the table is built (`rows::reads`). The row
  stays closed only where every thing they read is named there and no step in the table changes it:
  a counted permanent none of which a cost can take, counters that no mana ability moves, what left
  this turn while nothing can leave, the lands a "could produce" reads (CR 106.7). What is tapped,
  life, the hand, sizes and all that is not named make the row open.
- A total of power (CR 208.1, 602.5b) moves by the powers that leave (`rows::total`): one that is short
  stays short, and one that is met without what could leave stays met. Where an effect works a size out
  from the board, one that is short stays short only if each such size adds up permanents, for it falls as they are
  tapped or leave (`total::short`). Else, or where a mana ability moves counters, nothing is told and the row is open.
- Life that an ability gives its player is part of its row, as life below 0 (CR 119.3, 119.4): a fixed
  amount, or one counted from the board, for its player alone or for each player. It pays for life that
  another step or the play itself takes after it. Such a source keeps a row of its own and is no plain
  mana, so automatic payment sees what it does. A gain that is replaced, prevented, or hangs on the order of
  what it is changed by makes the row open.
- Life that an ability gives each other player or takes from them, 1 for each, is a mark on its row where a
  condition looks at another player's life (`Row::far`; CR 119.3, 611.3a). The step is open, but all else that the
  row says holds, so of sources that are alike only the first is tried. Nor is it tried again after a closed
  step: the same way with it first was tried, and where a row is not the same after it the answer is "not known"
  (`Search::was_first`, `deep::turned`). Another amount makes the row open.
- A step of a closed row can still be open, by the object it taps or gives up. A tap is open while
  something reads what is tapped or replaces a tap. A size that counts what is untapped reads it only where the
  play, a condition or a mana ability looks at a size (`total::shrinks`, `total::sized`; CR 602.5b, 613.4). A leaving is open while something reads what is
  in the zones (where each such condition counts the permanents of a player that pass a filter, only for
  one that passes it: `steady::missed`, CR 611.3a), and for an object that gives anything to others (a static ability, a replacement,
  a lasting effect, an attachment) or whose own leaving is replaced (CR 614.1). A static ability that
  only changes its own source's power, toughness and keywords, or what that may do in combat, gives nothing
  to others (`steady::of_itself`; CR 604.3, 613.1f, 613.4). A condition or an amount that reads such a size makes its own row
  open (`rows::total`, `rows::reads`).
- A condition leaves the steps open that change what its row says it looks at, and no others
  (`gx_prog::touch`).
  An open row without a mana cost that looks at sizes, or counts what is there, is asked by the rules code
  with every step before it made, so that it opens none of them; no object is like another then, and no row
  is free (`Seat::heeds`; CR 602.5).
- An open step is for the rules code ([Real steps inside a listing](#real-steps-inside-a-listing)).
  What the play costs is read again on the board after it, of the ability as it was announced before the step
  (`packed::Announced`): what gave it may be gone, and its place be another ability's (CR 602.2b, 113.7a).

The abilities are walked once and the board once (`question::steady::felt`), and only for what some
cost or effect in the table can bring about. An object that no row can make leave has no bit in
`Seat::go_open`: nothing reads it.

The table is of the board it was built from: an object that was tapped or gone then has no use in it,
so it is stale once anything untaps, enters or changes, and good along one payment.

`gx-scenario`'s `packed` test holds the rows against the rules code: at every decision of every
scenario each closed step is made both ways, alone and after one other, and the two boards have to
agree in zones, tapped objects, life, energy, mana, and in the rows usable next with their picks
([16](16-scenarios.md#real-steps-inside-a-listing)).

`payment::search` says whether a play can be paid from the rows, and with which steps; a stop at one of
its limits is `Limit`, never no. `control::question::packed::fill` makes its question from a payment of
the game: the cost comes from the readers the judge has, the sources from `rows::build` once the card is
on the stack (CR 601.2a, 601.2g). A play that can be paid in several ways (a cost choice, a hybrid or
Phyrexian symbol) is one question for each. Automatic payment asks it and makes its plan
(`control::pay::auto`, "Automatic payment"). A cost of mana alone, as to attack or to block
(CR 508.1h, 509.1d), is a question without a play (`Of::Mana`): combat asks it
([10](10-combat.md)).

`control::question::offered` puts it in the list of plays: whether a cast or an activated ability that is
not begun is listed for what it costs. The count over the sources answers where nothing could be wanted
twice. Life could be, where a mana ability pays some and all of them could take more than there is, as a
cost or as they resolve (CR 119.4; `Met::life_tight`). Where something could, each way to pay is asked: one
yes lists the play, a no to all hides it. At `Limit`, and for a play that cannot be asked about yet
(`packed::Left`: a part of an ability's cost that reads X, a price that depends on the target, the cost of
a mode), the judge's answer stands. An ability with `{X}` is asked about at the least X that leaves its
targets legal (`question_listed::least_x`; CR 107.3a, 601.2c). Each question may cost the same, however
many the list asks, and no answer is kept, so what it says of a play does not depend on the others. A mana
ability that costs mana is still the judge's question, out of one budget for the listing (#7517).

A card in exile, in a library or in a graveyard is asked about at the price its own test has
(`cast::twice::placed`): the cost of the way it is cast, the mana and the part that the permission adds, and each way of a
choice of its costs (CR 601.2a, 601.2f, 118.9d). A way to cast that the graveyard card itself has, as flashback, is asked
about as that way. With an X in the cost the count's answer stands, and so it does where the
judge has none.

A spell whose own cost takes more life than there is can still be cast if a mana ability gives enough life
first, and only a total with mana in it lets one be used (CR 119.4, 601.2g). So a cast for no mana is
refused at once, as one that a resolving spell allows for free.

A cast from another zone, or for another cost, that the count pays for is asked about too where its own cost
could take what a mana ability takes: a card to discard, to show or to exile, a permanent, life
(`cast::twice::elsewhere`; CR 118.3, 118.9d). `offered::spell` asks with the card on the stack (`Of::Spell`):
the cost of that way, once for each price that targets make of it, with all that helps to pay. A sure no takes
it off the list. The mana symbols that leave a choice, and a part that only this way to cast asks for
(retrace, jump-start), are not in the question, which is then easier to pay than the cast: its no still holds.
What the count does not pay for is asked about from any zone too, for the printed cost and for the card's own
alternative costs, once a permission has let it be cast (`question::listed`, `question::modes`; CR 601.2a, 601.2g).

A choice made while a cast is announced is a question of its own (`question::choice`): a target that adds
to the cost, and how a symbol is paid. The caller works out the total with that choice in it and the life
its symbols owe; the search says whether that can be paid, with the symbols still to be announced paid
some way. Where the pool and plain sources alone pay, and the cost takes nothing else, the count is exact
and nothing is asked. How a symbol of an activated ability is paid is asked the same way, each time
(`activate::flex`; CR 602.2b), and so is the highest X of one, where the count is not exact
(`xcost::pays_begun`; CR 107.3a, 601.2b). An ability whose X can't be 0 is listed only where its least X can
be paid (`xcost::least`, `xcost::pays_least`), and one whose cost asks about its target only where some
target's total can (`activate::targets::priced`; CR 601.2c, 601.2f). Where the search ends at a limit or cannot hold the play, the
older answer stands. CR 601.2b, 601.2c, 601.2f, 601.2h, 107.4e, 107.4f.

- **A cost paid from two zones.** Craft exiles permanents or graveyard cards, some of each if need be (CR
  702.167a); a forage is one or the other (CR 701.61a). The play has two parts for it (`Play::split`), and
  the search is asked once for each way to divide it, graveyard cards first (`payment::search::divide`): a
  yes to one is a yes, only a no to all is a no. The payment window asks the same way.
- **An optional cost with a part that is no mana.** Kicker, bargain, conspire, teamwork, "you may behold" and
  "you may blight" are one record, `flag::KICK` with a leg (CR 702.33a, 601.2b); which kinds of part a cast
  pays is one flag of the parts table (`gx_prog::part`, `flag::CAST`). It is offered where the search pays the
  whole cost with it (`required_cost::together`): one permanent is the part or the mana that it makes, not
  both (CR 118.3).
- **A required cost paid one way of several.** "Discard a card or pay {2}" is one record for each way
  (`flag::CHOICE`), with that way's mana and its part that is no mana (CR 118.8, 601.2b). The list asks about
  one way after another, whatever zone the card is in, and the spell is there for the first that can be paid:
  what the way takes makes no mana for it (`cast::twice`). The announcement offers the ways the search says yes to, in printed order, before targets
  and X; where there is only one it asks nothing. The frame holds the number of the way
  (`required_cost::way_of`), and all that is paid later reads that record.
- **A cost for the time of the cast.** "As though it had flash if you behold a Dragon" is the card's flash permission
  (`flag::FLASH_FOR`) with a part that is no mana (CR 601.3c, 701.4a). It is asked for and held back from the mana only
  where the permission is needed (`cast::flash_for::wanted`), and paid beside the other parts (`flash_for::leg`).
- **A blight of X.** X is at most the greatest toughness among the caster's creatures, as the text says (CR 601.2b); a
  creature is chosen for X 0 too (CR 701.68b), so the listing asks about a blight of one (`cast::x_leg::least`).
- **An optional cost that makes the spell cheaper.** Bargain or evidence with "costs {2} less if" is a choice of two
  ways, one that pays nothing and one with the part and what it takes off (`Casting::cheaper`). "Sacrifice any number of
  creatures. This spell costs {2} less for each" is one record for every way (`Casting::often`): the way is the number of
  times (CR 118.8b, 601.2b). Each way is asked about at its own price, so a way is offered only where it can be paid, and
  with an `{X}` only where an X with a legal target can be. What is taken off is a reduction, after every increase, the
  commander tax too (CR 601.2f, 903.8): before the card is a spell, the list says with which optional cost it asks
  (`required_cost::as_paid`), after that the spell's own word of optional costs does.
- **A part by total, and one that takes nothing away.** Teamwork taps creatures of a total power, evidence
  exiles cards of a total mana value (`Play::sum`; CR 702.194a, 701.59a). At the end of a way to pay, the search
  tries the object that adds the most for it first, and leaves one for the mana or for another part only with all
  that could do the same there. A part that shows a card or puts counters on a creature asks only that so many are
  still there (`Play::near`; CR 701.4a, 701.68a). For a part that untaps them, one that is untapped counts once
  a step taps it: a creature is tapped for mana and untapped for the cost (CR 601.2g, 602.2b). A question has room for one part of each of the two kinds.
- **A part that takes counters.** So many from among permanents, or off one of them, are a part by total (`Play::sum`) whose
  objects stay free for anything else (`Sum::spares`). What a mana ability spends of them is never read ahead: the part
  names the cell of each object (`Sum::cell`), and every end test adds what is left there in the position (`Sum::met`;
  CR 118.3, 601.2h). A row that removes +1/+1 or -1/-1 counters is open, so the board is read again after it. With too
  few there and no mana ability that puts some, no step is tried (`Own::NEVER`). Two cells of one object that could
  both pay leave the question open (`Left::Counters`). Which parts have the list ask the search at all is told by the
  parts table (`Part::vies`), not by a list of kinds (CR 602.2b).
- **A part whose objects go together.** "Discard three cards with different names", "exile two cards from a single
  graveyard" is a part of its own kind (`Takes::Group` in `crates/gx-prog/src/part.rs`), with the relation that every two of its objects
  stand in (`flag::TOGETHER`; CR 201.2a, 201.2b, 404.2). One function says it of two objects
  (`control::choose::rule::together`). The pick list offers an object only while it and what is picked are among
  as many as the part takes (`rule::completes`), so no pick is a dead end. The search has it as a part by total to which
  each object adds 1 and which knows what goes together with each (`Sum::with`). The compiler takes up to four
  objects, and refuses such a part in a mana ability or beside another part that takes objects.
- **Several parts at once.** A cast can ask for more than one part that is no mana: the cost paid in place of
  its mana cost, what retrace, jump-start or escape asks for, a required cost, a kicker (CR 118.8, 118.9d).
  `costs::own_legs` lists them, and the question holds them all, so no object pays for two (CR 118.3). They are
  paid one after the other (`splice_legs`): first one that leaves its objects where they are, last one that
  any object pays (CR 601.2h). What a pick would take from a later part, so that this one lacks objects, isn't offered
  (`costs::needed_after`): the count is exact (`activate::costs::Apart`).
- **What comes to the graveyard for the play's own cost.** A card that a mana ability puts there can pay
  such a part (CR 601.2g, 601.2h), but never one that takes the source of the ability itself. Where the
  part asks for card types alone, the front face says whether a card will do (CR 712.8a). Where it asks for
  more, or an effect reaches into the graveyard, that step is open.
- **What is wanting as a play begins.** An ability is in the list though its cost takes cards of the
  graveyard, or life, that are not there yet, if a mana ability can bring them and the search says that they
  are enough (`costs::payable_later`; CR 601.2g, 602.2b). The other parts have to be payable at once.
  So is a spell from the hand whose required cost lacks such cards, and of a cost choice ("forage or pay
  mana") that way is offered as the spell is announced (`required_cost::refilled`; CR 601.2b).
- **Open steps.** The search first looks for a way without one. Then it has the rules code make an open
  step after the closed ones before it (`packed::steps`), and asks again on the board that is there
  then: at most 32 real steps a question, 4 open ones along a way, else `Limit(Open)`. A source whose
  units are all of one type is used once for each type that matters. Which types do is told by the fees in
  the table, so a no on a board with a new fee is `Limit(Open)`.
  While such a step is made no question leaves a choice out, a colour among them (`Env::planned`): the plan
  names it, or the unit stays any colour until a later step or the total names one.
  A step after which a permanent is gone that has to stay, as one that was tapped for convoke, is no way
  (`Steps::kept`; CR 601.2g, 601.2h, 702.51a): the board that is read then would not know of it.
- **Which open step comes first** (`deep::guess`). The search looks for a way with every open step taken as
  if the records held it, but for the rows that do not say their mana. The first open step on that way
  is made first, with the type that its mana has there. A way with more open steps than may still be made
  one after the other counts only where there is no other. That is an order and no answer: what the rules code
  makes of the step decides, and every other way is searched after it, the same step with another type too.
  Of these a row that does not say its mana comes first, then the other open rows: where only that mana pays,
  each step made before it is wasted.
- **What an open row reads.** While an open row has a condition that moves, or an amount that is not
  told, every step that can change it is open too (`packed::read`), so none is made ahead of it.
- **An ability whose source leaves.** An ability with a mana cost, no `{T}` and a source that stays can be
  announced, its source given up for the mana that pays it, and paid then (CR 113.7a, 602.2b, 605.3a),
  once (605.3c), and not if that ability itself gave its source up, by whichever of its rows. Of two such
  abilities one was begun inside the other: the one paid for last was begun first, so it was not used once a
  source of the two had left (`State::again`). The records can't always tell: with a third such ability used
  since, two on one source, a row of several types that may be several abilities, or
  a limit that may be a counter on the source, a way that needs it is `Limit(Open)`. So is a no after an
  open step that leaves such an ability with another cost, other mana or other uses.
  The table after an open step keeps the abilities of a source that the way to it gave up
  (`Board::begun_before`), so it can still pay with one that was begun before, the one that is under way
  too. It keeps all of them or none: none where one picks something or does not say its mana.
- **Plain mana that a step takes away.** Where an open step leads to no, it is made once more with all
  plain mana made before it, or the answer is `Limit(Uses)` where a plan has no room for that. The same
  board after it, whichever mana is made already, needs no second search. Else a way that makes only a
  part of it before is left out, so the answer is no more than `Limit(Open)`. The second making is left out where
  it is known to come to the same (`Search::same_plain`): no source of plain mana is left to tap, as units of
  an earlier step whose type is open are in the pool already; or all those sources are still there, no tap is
  open, and the step makes mana, life and damage in numbers of its own, with no cost that untaps
  (`payment::table::Step`).
- **Boards that do not pay.** A question remembers each board after a real step from which the play was not
  paid (`search::known`), by the board, what is under way and the fingerprint of the game (`Real::mark`, the
  one of [loop detection](04-control-stack.md)), and does not search it again. A limit is not
  remembered. What the way to the board left out is asked each time it is reached.
- **What the play needs in place** (`Play::keep`): the source whose `{T}` or counters are still to be paid
  (CR 118.3), and what helps to pay already. Once it has left nothing pays for the play, so its leaving is no
  open step, whatever else it does. Where an effect replaces zone moves it stays open, for the permanent could
  stay (CR 614.1a).
- **The card of a cast not begun** (`Board::card`). It is on the stack before any mana ability is activated
  (CR 601.2a, 601.2g). The real steps of a question begin with it put there (`on_stack::stay`), and the play
  is read from the zone it came from (`Asked::from`). The rows are read with the card there too where its
  way to the stack could change what the seat has: a count of the hand or of a graveyard, or what reads one.
- **A cost that fills the graveyard.** The costs are paid in any order (CR 601.2h), so a card that one
  part of the play's own cost puts into the graveyard, as the land discarded for retrace, can be taken from
  there by another. The end of the search looks for that where the parts are not paid without it
  (`End::leave`): so many of the two are then one part, which takes a card for both. A card that
  one part puts there also pays one generic mana with delve (`Feeds::Delve`, `End::fed`; CR 702.66a). The window
  ends then with that mana unpaid (`cast::delve::after::owed`), the pool pays the rest, and the cards to exile
  are one more part of the cast's own cost, the last (`after::leg`). Where such a card could pay for
  a part that asks for a total too, or for more than one part, or for delve beside a part that takes cards of
  the graveyard, a way without it is a way, and none is not known (`Feeds::More`). A cast pays the parts that
  take from the graveyard last.
- **A full pool.** The pool holds 12 kinds of mana. Where a way does not fit, the answer is
  `Limit(Pool)` unless another way does.

`gx-scenario`'s `asked` test asks it at every decision of every scenario about each play that is listed
or that the judge is asked about, and about the payment that is open. The plan of a yes is played by the
rules code and has to end paid; where there is a no, every answer is tried, and none may. `payment_truth`
holds it against the program that tries every order. Neither compares it with the judge: where they
differ, the real steps decide.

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
candidates as slot + 16 ascending, and pays through `act`: one object at its
answer, several together after the last ("Several objects of one cost part").
A leg that taps creatures for their total power (crew, saddle: CR 702.122a,
702.171a, 601.2h) is one pick list, as delve's is: the cost stage pushes an
`OBJECT` `Choose` frame over the `Activate` frame (`activate::costs::power`)
whose candidates are marked once, when it opens. A pick taps nothing; it
keeps a signed running total (CR 107.1b) in the frame's `filter` word, and
the decisions are the same as ever, one per creature and then `DONE`. It
lists a creature only while the total stays reachable after it (the running
total, that creature's power and every other candidate's positive power sum
to N or more), offers `DONE` once the total is reached, accepts only a listed
pick, and ends when the total is reached and nothing listed is left. When it
ends, every pick taps in one batch through `act`: a replacement or a "becomes
tapped" trigger sees one payment (603.2), and an activation given up before
`DONE` has tapped nothing. A creature whose negative power would leave every
completion short is never listed, where it once was, failed the leg and
rolled the activation back to a decision posed over the same store ("Dead
ends" above).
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

#### Several objects of one cost part

A part that moves two objects or more ("sacrifice two creatures", "discard two cards", "exile three
other cards from your graveyard", a forage, evidence) moves them in one batch through `act`, in the
cost of a spell, of an ability and of a payment made as an ability resolves (CR 601.2h, 602.2b,
118.12). So a trigger that counts events sees one (603.2c), and permanents that leave together see
each other leave (603.10a); a replacement still takes each object on its own (614.6).

The part is one pick list, as crew's is: the cost stage pushes an `OBJECT` `Choose` frame over the
`Cast` or `Activate` frame that pays (`control::choose::several`), its candidates marked once. The
decisions are the ones it posed before, one per object with the same codes, but a pick moves nothing;
the last pick hands all of them to `cast::several` or `activate::costs::several`, which records what
the effect reads of them (400.7j, 608.2h) and moves them. The frame's `reg` byte, which names a
register only over a `Resolve` frame, is 1 on this list and 0 on the others over the same two frames
(delve, convoke, crew); `several::paid_by` tells a reader which payment a list belongs to. A forage
drops the Food from the list once a card is picked and ends at a Food (701.61a). Evidence offers
`DONE` once the mana values picked reach `n` (701.59a). A discard at random draws all its cards first,
one `Chance` row each over the cards not drawn yet, and moves them together (701.9b).

Parts that one action pays (the source and another permanent sacrificed, the source and two more cards
exiled, three permanents of three colours sacrificed) are one event too
(`activate::costs::together`): neighbours in the cost that send what they take to the same place. One
list holds what any of them may take. After each pick it keeps an object only if the picked ones and it
can each pay a part of their own (118.3); the rest can then always be picked. The ability's own source
goes with the last pick. Craft writes two exiles, which are two actions (702.167a).

The objects of a batch go in ascending slot order, as those of any other batch do, not in the order of
the picks. Still one at a time: a part that taps or untaps, one that puts or takes counters, and
`spell_legs::PUT_FROM_HAND_TOP`, whose picks are the order of the cards.

So many counters from among permanents (`spell_legs::REMOVE_COUNTERS_AMONG`, 118.3) are one list too, a
pick for each counter: it goes at once, and its permanent stays on the list while it has one more
(`activate::costs::among`). A spell's own cost and one beside it (118.8) are paid by the same list. A cast is
listed only when the counters are there before its mana is made: those that a mana ability of the same payment
would put on a permanent are not counted (a known limit).

A save made between two picks by an engine that moved each object at its pick holds no list and has
the picks counted in the frame that pays (`cursor`, or `part` bits 4 to 7). The list opens at the
first pick only, so such a payment is finished as it was begun.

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

A permanent that makes a spell cost less for a target it has (`flag::TARGETING`
without `flag::INCREASE`), and the spell's own words that do (`TARGETS_MATCH`), count
before that target is chosen: `costmods::eased`. What is announced before the targets (X,
a kicker, the way a symbol is paid) is priced with the choice of targets that takes the
most off, less what those targets add. Where X says which targets are legal, each X is priced
by itself with the targets legal at it (`costmods::by_x`), so an X that nothing pays between two
that can be paid is not offered; an X that only a tax on every target leaves unpaid still is. A
kicker is priced at each X too, with the targets it adds (702.33g), and entwine with those of every
mode (702.42a). The walk over the targets leaves out what can do no better than what it has. It looks at most at 1,536
objects and keeps at most 8 different ways to change the cost; past either all that some target
could take off counts, so nothing payable is hidden. A word whose number of targets is chosen
first ("any number of") takes nothing off. CR 601.2b, 601.2c, 601.2f.

The listing asks for the plain cost first; only where that cannot be paid, and a
permanent could take something off, does it walk the targets the cast could take and ask
again, once for each way they change the cost. At the last word of targets
(`costmods::eased::last`) a target after which the total cannot be paid is not offered,
and neither is choosing no more targets, on a clear no of the judge and while something
else is left. A target taken before a later word, and a mode, still are. CR 601.2c,
601.2f, 601.2h.

A static of another player's permanent that makes a spell cost more for a target
it has (`flag::TARGETING` with `flag::INCREASE`) is asked of the packed search, and of the
judge where that has no answer: `costmods::taxed`. The target decision puts the total with that target's added
cost to it and leaves the target out on a clear no; a place with no other
candidate that must be filled lists them all, and the cast is taken back as
before. An effect about the spell ("spells that target a creature you control")
applies once however many targets pass its filter (`flag::ONCE_PER_SPELL`), so a
further target adds nothing; an ability each object of a set has itself applies
once for each of them that is a target (113.10). What the judge does not know stays
offered. Nothing is asked for a target without an added cost.

Where a later word still needs targets, a target that could be paid for by itself is asked about
once more with what those need (`taxed::whole::together`): it is left out when no choice for them can
be paid for beside it. Of candidates that change the cost alike and that the later places take alike
one is tried, all of a decision within the 96 places and 768 totals of one search; where those
end, a target stays. Not asked: a word whose number of targets X sets, a target that reads X, and
where something could take the cost down (CR 601.2c, 601.2f, 601.2h).

Two targets of one word that share a card type or a creature type, or that share none
(`Filter::Alike`), are judged together (`cast::shared`). While the first is chosen, an object that
no second goes with is not offered; the second is then judged against the first. On resolution both
are looked at again (CR 608.2b): where the two no longer share what they must, both are illegal.
Where one of them has left, the other is judged as if the pair still held, for no record of what
the first was is kept. That is right only where the effect does nothing with one alone (an exchange,
a fight), so the compiler refuses a pair that must share a creature type, whose cards return the
other (#7754). A changed target or a copy's new one must keep the property with the target
that stays (CR 115.7, 707.10c). CR 601.2c, 608.2b.

A target that must be a player of some quality ("target player who controls more creatures than
they do", "another target player") is judged by `target::quality`, with the comparison of two
players that trigger conditions use (`trigger::cond::compare`). The same question is asked as the
player is chosen, as a target is changed, and on resolution (CR 608.2b), so a player who no longer
has the quality is an illegal target. A quality that counts only as the ability is activated is not
lowered yet.

A target "of an opponent's choice" of a spell or an activated ability (`side::PickRules`,
`cast::chooser`): with several opponents the controller names the one who chooses, just before that
target, and only an opponent who has a target to choose can be named. "They control" is that
opponent, up to the resolution and for a copy too. The target is still the controller's, so
"you control" and hexproof are read for the controller. CR 601.2c, 602.2b.

A target "chosen at random" (`PickRules` with `chooser::AT_RANDOM`; `trigger::chooser::draw`) is
nobody's choice: as the ability is put on the stack or activated, one `Chance` row picks among the
targets the decision would list, each as likely, and it is written as a chosen one is. One legal target
is no draw; with none a triggered ability is removed (CR 603.3d). A spell with such a target is refused.

Where the filter of a target reads X and every X that is found payable is refused, the lowest of the
next eight X above them that is not refused is offered in their place: the search for a payment tries
one discard at a time, so it can miss that one (CR 107.3a, 601.2b, 601.2h).

A target can lower the cost too: by a static ("spells that target a creature cost {2}
less") or by the spell's own words ("if it targets a tapped creature",
`TARGETS_MATCH`). What the target asked about takes off is in its total. Where a choice
still to come could take something off, nothing is asked: a later place in the cast, and
in the listing a place the cast may leave empty, a further mode or a mode with a cost.
The target decision of a spell with `TARGETS_MATCH` (`cast::target_pay`) leaves out what
the judge refuses as well.

The listing leaves out a spell when no whole choice of the targets it needs can be
paid for (`costmods::taxed::whole`), for each way the listing tests: the printed cost, an
alternative cost, another zone (flashback), kicked, and each mode that has a cost of its
own with that cost (`taxed::Way`). The places are filled in order, each with the
targets before it chosen and those without an added cost first; the added costs are
summed, one for each object or once for an effect about the spell, and a target that
needs a higher X adds that. Of the objects that change the cost alike and that every
later place takes alike, one is tried. A hybrid
or Phyrexian symbol is asked about each way it can be announced, with the life it
takes. A modal spell is left out when fewer of its modes than it must choose have
such a choice. Where a condition or a static could read a hand or the stack, a no is
asked for again with the card on the stack. At most 96 places are filled, 768 totals asked
about and 32 ways to announce tried; past that the spell is offered. Before the search each
place is read alone: one whose every object adds a cost that cannot be paid hides the spell
at once, also when the choices are more than are tried. A player adds nothing, and is no target
of a place that asks for another than the one that has it (115.3). An X of an alternative cost
changes what is given up for it and not the total (118.9d), unless a modifier reads the mana
value. Still as before in the listing: an alternative cost beside a target that reads X. CR
601.2a, 601.2b, 601.2c, 601.2f, 601.2h.

Inside the cast the same search is asked at each announcement before the targets
(`whole::announced`): a mode, a value of X and a way to pay a hybrid or Phyrexian symbol are left
out when no choice of targets after them can be paid for, with what is announced already in
the total, counted once: an X announced before a symbol pays for the target that needs it.
A symbol still to be announced is asked about in each way it can be paid, up to 32 ways for all of
them together (`whole::begun`); with more it counts as nothing.
A kicker, an entwine cost, a gift and an alternative cost come before the modes, and are asked
about with each mode that could follow (`announced::optional`): a kicker or gift after which no
targets can be paid for is not offered, and with one cost left the cast takes it unasked.
Each of these questions counts the symbols that are announced after it, in every way they can be paid
(`kick::Pay::searched`).
A further mode is asked about together with the modes chosen before it, and what is announced after
the modes with all of them (CR 700.2a, 700.2c).
When that would leave out every choice, all are listed. An announced X counts in the mana
value (CR 202.3e), so where a cost modifier reads that of a spell with `{X}` a higher X can
cost less: the listing and the choice of X then ask at each X ("X max"), and another decision
before X is answered does not ask (`Active::by_value`).

A word that needs X targets (`Program::target_counts`; #7049) takes them all at one price
(`taxed::number`): the X objects that add the least, once for each set of the effects that apply
once, with the objects that bring no other such effect. Each sum is a lower bound and one of them is
met, so an X is left out only when no X targets can be paid for, and with it every higher one. In
the listing X = 0 needs none of them. At a target decision of such a word, also past eight places
(`cast::run`), a target is left out when it and the least the targets after it add cannot be paid;
a word with no minimum counts none after it. A target that adds a coloured cost, and a permanent or
the spell itself that takes something off for a target, are not told, and nothing is left out.
Each object is read once for a decision and counted by its kind (`number::Crowd`), and the judge is
asked about the highest cost first: a payment for it is one for less, a no for less is one for more,
and where its search ends at the limit no lower cost is tried. An X the judge would add ("X max") is
not added for such a word beside a permanent that makes a target cost more (`announced::told`).

Where a target's filter reads X, a higher X has other targets, and one of them can add less. So each
X is asked about by itself, with the targets legal at it, and left out on a no
(`announced::by_targets`). The first one asked about is the highest that leaves the mana the targets
add; what the judge says of it and of the next mostly tells the others (CR 601.2c, 601.2f, 601.2h).
CR 107.3a, 601.2c, 601.2f, 601.2h.

#### Total cost (601.2f)

Base (mana cost, or the chosen alternative cost; an unpayable cost stays
unpayable unless an alternative replaces it, 118.6a), plus additional costs,
plus increases, minus reductions in the order 118.7a to 118.7g: generic
reductions touch only generic and never `{S}` (107.4h), coloured reductions
beyond the coloured part reduce generic (118.7c), and so on. One routine, run
once, locked.

A condition of a cost is a number: 1 while it holds, else 0. A reduction under
one, one alternative cost (118.9), flash with no added cost (601.3d) and "cast
only if" (601.3) are each a plain record with that number beside it
(`Program::cast_extra`, `CastExtra::number`, [02](02-ir-program-filters.md)). So
is a reduction by a number the record cannot count itself: a greatest power, the
opponents still in the game (702.125a), a sum over two zones. The ops that count
a number stand behind the end of the spell's own routine, where no resolution
reaches them, so a permanent spell has such a routine too. The engine runs them
alone for the caster (`gx-core::control::cast::affinity`), before any choice of
the spell is made, so a condition may read players and the objects of a zone and
nothing the spell chooses. The card is on the stack while a cost is counted (CR
601.2a, 601.2f), for the offer as for the charge, so no count of a hand or a
graveyard has it in. A cost reads its number as the total is determined and then
holds the total; flash and "cast only if" read it as the spell is begun. Two
equal records on one face are refused, as no reader could tell which number is
whose.

"If you revealed a Dragon card or controlled a Dragon as you cast this spell"
asks two things of the cast. The card shown is an optional additional cost, a kick
record with its bit. What was controlled is a condition beside that record, read
once as the spell becomes cast, all costs paid (CR 601.2i), and kept in the bit of
a second kicker, which no such face has (`gx-core::control::cast::noted`,
`kick::NOTED`). The condition of the text is then "kicked": either bit. The
permanent has both bits; a copy was not cast and has the first alone (CR 707.10).

Hybrid (`{a/b}`, `{2/c}`, CR 107.4e, 202.3f) and Phyrexian (`{c/P}`, `{a/b/P}`,
CR 107.4f, 202.3g) mana symbols sit in an optional side-list (`Program::flex_pips`)
beside the fixed 8-lane `Pips` vector (`Program::has_flex_pips` guards it, so
ordinary cards pay nothing). When present, stage 1 (`cast::flex`, CR 118.13,
601.2b) poses one `Choose` decision per symbol (omitting the 2-life option when
the caster has fewer than 2 remaining life, CR 118.3), stage 5 expands the
chosen halves into the base `Pips` and `CostPlan.life` before increases and
reductions apply (CR 118.7e, 118.7f), and stage 7 pays any locked life via
`LoseLife`.
A cast for another cost than the mana cost announces the symbols of that cost
instead (`Casting::symbols`, CR 118.9). The list tells the search every way to
pay them, also for a cast from a graveyard or the library
(`question::offered::spell`).

Where only mana of one colour may be spent on the `{X}` of an activated ability (CR 107.3a, 106.6),
bits 4 to 7 of the `X_MANA` leg's number name the colour (`spell::x_place`), and `activate::xcost` adds
the announced X to that colour's place in the total, not to the generic part. The most X that is offered, the
locked total and the payment then read one cost, and no unit of mana is judged twice. The rest of the cost is
paid with any mana.

An activated ability whose cost is its source's mana cost (CR 118.6, 202.1,
602.2b; a granted encore paid with the card's own cost) carries the leg
`spell_legs::MANA_COST_OF_SOURCE`. The decode of a granted ability
(`act_sets::with_source_cost`, from `ability_at` and `Reader`) adds the printed
mana cost of the face it names to the ability's own `Pips`, and the `Activate`
frame, which reads its ability by routine, adds the same (`activate::source_cost`),
so the listing's afford test and the locked total see one base, and increases and
reductions apply after it (CR 601.2f by 602.2b, 118.7). `{X}` in that cost is 0 (CR
107.3g: `Pips` has no X lane and `Spell.x` is not read). The source's hybrid and
Phyrexian symbols (`Program::flex_pips` of its face) are announced as the
ability's own at the leg's place among its symbols, and their life is paid at
that leg in the cost stage (CR 107.4e, 107.4f, 118.13). A source with no mana
cost is never offered the ability (CR 118.6; the readiness test in
`activate::try_ready_in`), as a flashback cost equal to a no-cost card's is
unpayable. The face is the object's printed one: a graveyard card has no copy
value, a double-faced card shows its front face (CR 712.6a), a prototype card
its full cost (CR 719.2), and a split card face 0, the combined card (CR 709.4b).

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
list stays ascending. A spell that asks for less once kicked, because a target is the
unkicked spell's alone or "any number" of modes may be none, is listed when only its
kicked form can be cast: from any zone, for any cost (118.9d) and as something resolves
(`kick::easier`, asked by `origin::printed_testable_for`).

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

**A permission whose spells cost something** (CR 118.8, 118.9; `origin::top_permit::cost`). Beside the
rule `PLAY_LIMITED` stands one that names a cost record of the same face, found by counting the rules
before it that name one. The listing offers the card where a permission without a cost covers it and
it can be cast for its own, or where one with a cost covers it and both can be paid; the player says
which permission is used before the card moves (601.2a). A cost rather than the mana cost goes the
way of a cost that a rule gives for every spell (`origin::ruled`), and no other alternative cost is
asked for (118.9a). A cost beside the spell's own is one part that is no mana, and one byte of the
plan says which (0 for none): it is paid with the other parts at `COSTS`.
Whether either can be paid is one question of the packed search, with every part of the cast, its mana, what helps and
each way of a choice of costs in it. While it is asked `Env::cost_for` names the cost: one rather than the mana cost is
the only one that `ruled::nth` finds, one beside it is one more part (`ruled::beside`). A spell that is cast face down
has no part of its card's, and takes no cost rather than its {3}, which is an alternative cost itself (118.9a, 708.4).

A third graveyard permission is a fact of the game, not of the program (CR 601.3). For one card
("you may cast that card from your graveyard this turn") it is a `PERMIT` mark, the same as for a
card in exile. For every spell of a kind it is a rule of the turn, one `marks::link::TURN_RULE` row:
`cast::origin::turn_permit` offers the cards of the graveyard it covers as mode 10 in the operand
and in `cast_as`, with the same printed tests, the same printed price, and no exile on the way out.
The turn sweep frees the row when any turn begins (514.2). The listing costs one bitmap word test
when the program has no casting record and the pool holds no live row; the slots are merged with the
casting records' by slot number, so the codes stay ascending.

**A card of another layout** (`cast::origin::faced`). Every permission offers the
face a card shows as it offers a plain card, so a transforming, modal, Adventurer,
bestow or prototype card is cast the normal way from wherever a plain one is; a
split card or a Room has no such cast (CR 709.3). A permission to play an exiled
or milled card (`exile_permit`) also offers the further faces a cast from the
hand does (`faces::options`): the other face of a modal card that is no land, a
half, the inset, the card bestowed or prototyped, but never a fused cast (CR
702.102a) and an aftermath half from a graveyard alone (702.127a). Their operand
is the hand cast's, face and mode, as the spell is the same; a permission that
changes what is paid (mana of any type, {2}) offers face 0 only, since its own
cast-as mode is what says so.

A permission of an effect whose spells cost something rather than their mana cost (CR 118.9; "pay life equal
to its mana value") has the record of that cost in its own row (`side::Permit::cost`, price `price::COST`); one
that a permanent gives while it stands, or that a player has until a time, has it where a rule for every spell
has its own. All go the way of such a rule (`origin::ruled`, whose face number says which of the three the
record is of), so X is 0, no other alternative cost is asked for (118.9a), and what the spell costs besides
stays. The operand is face nibble 7 of the exile permission, and 14 or 15 for a further face. Those two are {2}'s
as well: a card is exiled by one effect, and none gives both. The one entry stands for one cost, so the front
end reads no such cost over exile but life equal to the mana value, and two permissions never differ in it;
another cost is refused until the operand can tell them apart.

A flashback a card was GIVEN (`cast::origin::given`, CR 702.34a, 113.10) is read from the card's own
given statics (`GrantedStatic::casting`) while it lies in its owner's graveyard, and is listed beside
what the card prints: one offer at its mana cost, or one for each half of a split card at that half's
cost and timing (CR 709.3a). The cast carries mode 27, so it is exiled as it leaves the stack and goes on
if what gave the ability is gone. "A card with flashback" counts it (`chars::fill_family`). A program that
gives none answers from one bit.

Retrace, jump-start and a permission at the card's own cost can be given too (CR 702.81a, 702.133a, 601.3).
They leave the cost to the card, so each face the card is cast as from a hand is offered, at any cost of that
face (`given::ways`, face nibbles 7 to 10 under `YARD` for the faces 1 and 2; nibble 14 under `FACE_DOWN` is a face-down cast with retrace, CR 702.37c). A retrace cast is marked in the
frame's `ability` word (`price::RETRACED`) and not by the cast-as mode, which stays the half's, inset's or
prototype's. The card discarded is a part of the cost beside the face's own (`costs::own_legs`), and one card pays
for one part (`given::both_paid`): a cost of the card's own, a buyback for example, is offered only if a card is
left (CR 118.3).

Escape, harmonize and mayhem that a card was given cost its own mana cost, so each face has them at that face's
(`given::costed`, CR 702.138a, 702.180a, 702.187b): face nibbles 1 to 12 under `FLASHBACK`, three faces for escape
with the fewest cards to exile, escape with the most, harmonize and mayhem. Each is an alternative cost, so no other
one is asked for (CR 118.9a). On the stack the card has the ability no more, and the frame's `ability` word says what
it is cast for (`price::HOW`): the number of cards escape exiles, 1 to 5, or one of the other two. The face keeps its
own cast-as mode; with harmonize the mode is a given flashback's, which exiles the card. The spell's own cost is paid
before the cards for escape are exiled, so a card discarded for it can be one of them (CR 601.2h), and the listing
counts it unless it would be exiled instead (`escape::beside`, CR 614.6). The spell is designated as escaped only where its card prints escape too, as only such
a card asks (CR 702.138b).

For a face-down cast the question is what the card would be given once it is turned face down, a 2/2 creature card
with no name and no subtypes (CR 601.3e, 702.37c): `given::given_down` asks a walk of the layers that commits
nothing (`chars::face_down_given`). So a land card with morph has the retrace that nonland cards are given, and a
card has none that its own creature type is given.

![Graveyard cast listing: records or a live mark gate the walk; three permissions produce CAST codes.](img/05-graveyard-casts.svg)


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

![Mode bits give a target range that stages 2 and 4, resolution and copying reuse.](img/05-mode-ranges.svg)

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
  `Program::mode_when(routine)` is a count a condition decides as the modes are chosen
  (601.2b; a trigger's too, 603.3c): the condition with the pick while it holds and the
  pick while it does not; `mode_pick` is then the least and the most of both. When the condition is a cost paid
  as the spell is cast (`cond::KICKED`: "if this spell was kicked, choose both instead"), the cost is declared
  first, so the least is that of the count without it, and the cost is offered only if as many modes as the paid
  count asks for have their targets (`cast::modes::several::kick_dead_end`; 601.2, 601.2e, 700.2a). "Any number"
  asks for none.
- **A fact of the cast.** "If you controlled a [permanent] as you cast this spell" is a `mode_when` of a
  spell without modes: it is asked once, as the spell becomes cast and its costs are paid
  (`cast::modes::several::as_cast`, CR 601.2i), and the answer is the spell's mode word (bit 0 it held, bit 1
  it did not, beside `stack_word::AS_CAST`), so what happens in response changes nothing. A copy was
  not cast: the fold of `CopyStack` writes "it did not" for it (CR 707.10), whoever controlled what.
- **Cursor.** Choosing the last mode writes the frame's cursor to the first
  target of the chosen modes; the target stage skips the targets of the modes
  not chosen and ends past the last chosen one. Target `i` keeps its index
  `i` in the stack object's targets run and in register `ri`, so a routine
  reads its mode's targets from the registers whichever mode ran.
- **Activated abilities.** A modal activated ability (CR 602.2b) has its mode asked
  in the `Activate` frame's own stage (`activate::modes`, stage 11), after the ability is
  on the stack and before the cost announcement and the targets: the same listing
  test, the pick written as a mode word of the ability's choice run, and the cursor
  set on the mode's first target. The compiled row carries `modes` and `mode_targets`
  like a trigger's, and `mode_history` for "choose one that hasn't been chosen": the
  modes chosen are marked on the source as they are chosen (`trigger::targets::mark_mode`).
  A pick of several modes in an activation is not built.
- **Resolution.** The recheck loads and tests the range only. "Has targets, none
  legal" counts the range, so a mode with none is never countered for another
  mode's targets.
- **Copies.** The copy has the original's choice run, hence its mode; its new
  targets (707.10c) start at the range's first. A target with no legal object
  keeps the copied one and the others may still be changed (707.10c, 115.7d;
  `cast::modes::feasible_copy`, modal or not); where the places must differ
  (115.3) and cannot all be filled, the copy keeps every copied one.
- **Routine.** `MODE rM` once, then for each mode `m`: past the first,
  `DIV rM, rM, #2`; then `DIV rT, rM, #2`, `MUL rT, rT, #2`, `NE rT, rM, rT`
  (bit `m` of the word: the op set has no bitwise `AND`), `JUMP_IF_NOT rT,
  #next`, the mode's effects. Every chosen mode runs, in printed order (700.2a);
  a "choose one" word has one bit, so it runs one mode as before. A body that
  does not fit eight registers so is lowered once more and reads the word anew for each mode (`MODE rM`,
  `DIV rM, rM, #2^m`), so that no register keeps it while a mode runs. The same
  mode again (700.2d; at most 16 places, `MAX_MODES`) with a payment in it is
  refused (`engine:payment in a repeated mode`).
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

**One window for both frames.** An activation whose total has mana goes
from its total (stage 5) to the mana window (stage 9, `control::pay`, the
cast's stage 6 code), then pays at stage 7, also when the pool already
pays it (601.2g, 602.2b); one with no mana in its total, and a cast
that pays no mana cost, go straight to stage 7. A mana cost of `{0}`, printed or
reduced to it, is paid at the window (118.5), for an activation too
(`stages::zero_mana`). The compiled ability keeps the amount of mana only, so for `{0}` beside
other parts of an activation's cost the program says what is printed
(`Program::prints_zero_mana`, asked only when the total came to no mana). Automatic payment never asks for
mana the pool has, so with it on a pool that pays skips an activation's window,
and so does the pool for a cost-only frame (118.12). Beside a pool that pays,
an activation that still taps other permanents lists only the mana abilities
that leave it enough of them (`TapCost::due_after`).
`DONE ABANDON` rolls the activation back to its mark (734.1). So does a part of the cost that
taps, moves or untaps the source when the source is gone by then (`costs::gone`, CR 118.3, 400.7):
a mana ability can sacrifice it as it resolves.

**The payer says which mana is spent (118.3a, 601.2h, 602.2b; `control::spend`).** At
stage `PAY` a cast or an activation has written nothing of its payment. When two
ways to pay leave different mana behind, the frame poses one `Choose` there, an
option for each way: `CHOOSE | 0` is the way the engine takes when it does not
ask, `CHOOSE | n` the `n`th way in pool cell order. The answer pays at once.
Nothing is stored: the list is worked out from the pool, the locked total and the
mana the cost admits each time it is read. Inside another payment, a way after
which the judge says no for that payment (601.2g) is left out, unless it says so
of every way; one way left is taken without a question. The judge is asked where a
filter's own pick asks it (`filter::judged`), and for at most 32 ways: with more,
all are listed. With more ways than a list of actions holds (`legal::LIST`,
1,024), or where that is not known after 4,096 takings tried, nothing is asked and
the engine takes its own way. Automatic payment asks nothing. A declaration of
attackers or blockers asks the same at its stage `PAY` (508.1j, 509.1f); it is a payment inside no other, so no
way is left out. The mana paid to change or repeat a die roll (706.2) still takes the engine's own way.

**A tap in the cost comes after the mana (601.2g, 601.2h).** The permanents
that conspire, an alternative, an additional, a flashback or a spliced cost taps
are chosen and tapped at stage `COSTS`, after `PAY`. The payer may tap them for
mana first while enough others stay untapped: `cast::tap_leg` puts the last ones
the cost can take in the window's `bar`, and gives automatic payment the leg to
spare permanents for (`TapCost`, as for an activation's tap cost).

**Convoke and improvise actions (702.51a, 702.51b, 702.126a).** A `Cast`
frame whose spell face carries a `flag::TAP_PAY` casting record
(`gx-core::control::cast::convoke`) also opens the payment window whenever an
untapped, phased-in permanent its controller controls meets the record's
`per_types` and can pay a nonzero pip of the locked plan (matching colour for
W–G, or any matching permanent for generic; summoning sickness does not stop
tapping). The window lists one action, `CHOOSE | convoke::OPEN` (before
`delve::OPEN` and `DONE`/`ABANDON`), which poses one `OBJECT` `Choose` frame of
the eligible permanents capped at the payable pips in `PLAN` (offering only
candidates that keep the pick set assignable, plus `DONE`). Picks change nothing
until the list closes; on delivery, picks tap in one `act` batch (tap
replacements and triggers see it; suspended batches hold their delta on the
`Cast` frame) and lower `PLAN` inside the cast's undo mark. Which pips they pay
is not asked. The matching with the most coloured pips stands, the other picks
paying generic, while its rest can be paid now or by mana still to come (601.2g
before 601.2h): the pool pays it, or the judge says yes, or, when the judge does
not know, the window's supply pays it. Otherwise another assignment is taken
(`convoke::split`, #7012): the first whose rest the pool pays, then one the
judge says yes to, then one the supply pays. With {W}{W} in the pool, nothing
else to make mana and {G}{W}{W} to pay, a green and white creature pays {G}; with
a source that costs {1} and makes {G}{W} it pays {W}. It is settled as the list
closes, so among several that can still be finished the caster is not asked
which. A delivered batch
also records each tapped permanent on the spell (a `CONVOKED` link row for a
creature, `TAP_PAID` for any other) and sets a reserve bit. From then on the
window does not offer a mana ability that sacrifices, exiles or returns one of
them. That holds for its own ability and for another source's chosen cost:
mana abilities come before costs are paid, and the tap was part of paying them
(601.2g, 601.2h). `convoke::spent` puts them in the first half of the window's
`bar`, and `costs::pick` leaves them out of a mana ability's chosen-leg
candidates. A mana ability that leaves them where they are is still offered,
since activating it first is a legal order. Cast listing
affordability and `pay::stuck` count tap-pay permanents alongside mana potential
double-counting ready free mana sources, and generic-only tap-pay permanents
(colourless creatures for convoke, artifacts for improvise) reduce generic
demand without ever paying `{C}`.

![Activate frame stages: propose, total, no mana or mana window, pay, costs, commit.](img/05-activate-flow.svg)

**A payment during a resolution (118.12, 608.2c).** "You may pay [cost]; if
you do, [effect]" compiles to two `PAY_COST` ops over one result register (the
**ask** and the **pay**) and an `If` on that register. The cost is a
synthetic cost entry (`Program::cost_ability`, never listed on a face) keyed
by the resolving routine and the payment's number. The question is asked only
when the payer can pay now (118.12: a cost that cannot be paid cannot be
chosen; where a part takes a card that only a mana ability of the same payment
puts into the graveyard, the payment search says so, and the mana window opens
even if the pool pays); a yes pays inside an undo mark through an `Activate` frame flagged
`COST_ONLY`, with no stack object and no priority.

![ASK and PAY ops: a yes or no Choose, a cost-only Activate frame, and a register that records the outcome.](img/05-ask-pay.svg)

The register is written **inside** the mark, so one rollback undoes the
payment and the "paid" answer together. The `Resolve` frame is suspended at
the op after the pay while the frames above it run; nothing in it changes.

**Automatic payment (game option).**

![Autopay at the mana window: the pool pays, a rule pays, or the window is posed.](img/05-autopay.svg)

The option is chosen at setup (`game::Options`) and written by `GameSetup`
into bit 2 of 13's seat header `flags`, so replays and blobs carry it; it is
off by default. Each time the window would open, `control::pay::auto::step` looks at
the current state and does one of three things: the pool pays, so the payment goes on
(CR 601.2h); a plan is carried out; or the window is posed. There are three ways to a plan:

1. **Sources that only tap.** Where mechanical sources pay the total, the documented rule below
   says which of them, and activates the lowest-slot one through the same `activate::begin` a
   window answer calls. It is asked only where the rest of the cost can be paid whatever is
   tapped (`rest::needs_untapped`): not where a part of the cost taps something but its source, or
   takes only what is untapped, and not while the cost takes more life than the payer has
   (`auto::short`, CR 119.4) or another part of it can't be paid as the game stands (`rest::payable`,
   CR 118.3), as an escape that is one card short of its exile. While that is so, a pool that pays the
   total does not end the payment either.
   The kind of a part says it ("Cost parts"), so a new kind is told without a word here.
2. **Everything else** is the payment search's ("Packed rows"). Its plan is carried out to the
   end at once ("The plan of the search", below).
3. **A cost that the search does not hold**, as one that a resolving ability makes (CR 118.12) or one with
   a part of a kind that it has no word for, is still paid (`pay::rest`). The mana comes before the other
   parts and the player picks for those later, so what is made has to leave each of them payable and no
   more. Where a part needs what is untapped, the documented rule is tried first. Then the search is asked
   without the parts that it does not hold, or, if it cannot read the rest either, without all those that
   take other objects (`question::Without`). Its plan is carried out, and the rules code says whether each
   part can be paid on the board that stands then (`costs::rest_payable`, `cast::costs::payable`). For a
   mana ability inside another payment, that one has to be payable too: where the search sees no way, the
   rules code makes the rest of the ability and the search is asked again (`steps::finishes`). Where one
   can't be paid, or that is not known, all of it is taken back and the window is posed. This is for
   automatic payment alone: what a window lists for such a cost, the older tests say.
   `gx-core/tests/autopay_cost_parts.rs` plays every kind of cost part, and a new kind has to be in it.

- **Mechanical source.** A mana ability (605.1a) with a `{T}` cost and no
  other cost, no target, and an effect of `ADD_MANA` ops whose amounts are
  constant or counted from the board (the units the ability adds if it
  resolves now, as the mana potential reads them; CR 106.4, 605.3b). Where a
  size counts untapped permanents, that reading has the source tapped already:
  its `{T}` is paid before the amount is counted
  (`potential::branch::own_tap`, CR 602.2b). A count of
  none adds none (CR 106.5), so that source is not mechanical at that opening.
- **A source that asks a colour is the seat's.** A mana ability whose routine
  stops for a colour (one unit, or one for each of several units, CR 106.1b,
  605.3b) is not mechanical: the rule does not tap it. The plan of the search does,
  with the colours the total needs. Where the seat activates it by hand, it answers
  each colour itself.
- **The rule.** Among all subsets of ready mechanical sources whose mana,
  together with the pool, pays the locked total, `autopay::plan::best` chooses
  the subset smallest by, in order: fewest creature sources (reading
  Layer-4-aware types from `chars`), fewest sources in total, and the
  ascending list of their slots compared element by element, lowest first. The
  frame activates the lowest-slot source of the chosen set (using its assigned
  ability when flexible): at the next opening that source is tapped and its
  mana is in the pool, so the optimal subset is the same set minus that
  source. Each source is chosen at most once, and the rule reads only the
  store and `chars`, so one state gives one plan. Interchangeable sources (the
  same creature flag and the same mana: many basics of one type) are walked
  as one class: by the third key, a best set holds a class's lowest slots, so
  the search picks how many of each class to take, never which ones. The set
  it finds is the one the walk over every subset finds; only the nodes spent
  fall, so a large cost over many basics stays inside the budget. When the
  search's candidate cap (`MAX_CANDS`), node budget (`MAX_NODES`), or a non-uniform multi-ability
  source makes `plan::best` return `None`, the engine falls back to the
  flexible step below (when the program has flexible sources) and then to the
  greedy loop (fewest types, ties by lowest slot, coloured pips in W, U, B, R,
  G, C order before generic and `{S}`). The search covers flexible sources, so
  it runs first whether or not the program has any (D-XPAR1).
- **Planned once.** After a tap the new plan is the old one without that
  source, so the rest of the plan is followed and not searched for again
  (`autopay::kept`; a flexible source's type is still assigned on the pool
  found). Why nothing better can have appeared: a subset that pays after the tap
  pays before it together with the tapped source, and adding one and the same
  lowest slot keeps the order of two subsets under all three keys. This holds
  while the store moved by that tap alone, which each opening tests: the same
  question, the pool as the plan said, one tapped bit moved, no facet moved but
  `TAPPED`, `POOL`, `ACT_LOG` and `CONTROL`, and no `chars` output. A board with
  a source whose count or condition reads tapped bits keeps no plan. A mana
  trigger, a permanent that entered or a source that became a creature fails the
  test, and the rule plans again. The rest lives in the `Ctx`, starts empty with
  each `step` and is never part of the game.
- **A source that costs mana.** The list of plays counts such a source as a conversion
  (`activate::filter`): some mana the other sources make goes into its cost, and its yield comes
  out. Its cost can often be paid with different units of the pool. Where the seat activates it by
  hand in a window, it takes those units after which the payment around it goes on, the ones that
  bring it nearer first; the payment judge says no to units after which nothing pays
  (`filter::judged`, CR 601.2g, 605.3a, 118.3a).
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
- **The plan of the search.** `auto::carried` asks the search about the window
  (`question::packed::steps::ask_but`), and makes what its plan says, in its order: each mana
  ability with the object it takes, the type it adds and the mana that pays its own cost, then the
  creatures and artifacts that help with convoke or improvise, and the cards that delve exiles
  (CR 601.2g, 605.3a, 702.51a, 702.66a, 702.126a). The decisions of an ability of the plan are
  answered from the plan (`activate::flag::PLANNED`), and never by a rule of their own. All of it
  stands under one mark: where a step does not go as planned, the pool does not pay the total
  at the end, or the undo buffer has no room for all of it, the mark is undone and the window is posed.
  So a payment is never left half made, a plan never stops a game, and
  nothing of a plan is kept from one opening to the next.
- **What a plan may take.** A payment has many plans, and the payer cares which. Each mana ability
  has a set of losses (`question::packed::loss::of`), read from its cost parts and its effect: other
  permanents are tapped; life is paid or lost; a permanent or a card of the graveyard is given up;
  anything else. The search is asked with the lightest set first (`loss::TIERS`): nothing but the
  sources' own taps and mana; then other permanents tapped; then life; then a permanent in place of
  life; then both. The first plan found is the one carried out. A plan that would take the last of the
  payer's life is none (`Terms::lives`), so the next set is asked for. So it is where the real steps of
  the search run out in a set (`Limit(Open)`): a heavier plan may be found with fewer of them, and each
  ability that takes something and that it can do without is left out of it. A set is left out when no
  ability that was left out before fits it.
- **Still asked.** The window is posed where no plan in those sets pays, or the search does not say
  (the last set ends at its real steps, another limit, or a play that its records do not hold). So these stay the player's choice: an ability
  that discards or exiles a card of the hand, returns a permanent, takes or puts a counter, pays
  energy, or leaves its source tapped through an untap step, or that has any other effect than mana
  and a loss of life; and mana that takes the last of the payer's life (CR 119.4, 704.5a). Modes, X
  and divisions are still announced at stages 1 and 3.
- **Activations, attacks and blocks.** A non-mana ability whose total the pool does not pay
  opens the same window at its stage 9 (`control::pay`, shared with the cast), and a cost to attack
  or to block does in its own frame (`control::combat::pay`): the same function answers there. The
  rule never taps the activation's own source when its cost has `{T}`.
- **Cost.** The rule for sources that only tap reads the pool, `chars` (controller and Layer-4
  types) and the battlefield segment's slot status, and writes nothing itself. The search is asked
  where that rule gives nothing. Both run in stack storage with zero allocation (D2).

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

#### As of when

A body's object references are read at different times (#6643): a target is acted on as
announced (CR 601.2c), its information is read as the instruction runs (608.2h), or as it was
before the body moved it, or its controller as the body began (608.2c); the object a step made
is read after that step (400.7); a host, an event's object and a paid object are read as they
last existed (608.2h, 113.7a, 400.7j). `gx-compile::routine::asof` decides this in one pass
per routine body:

- `asof::Plan::of(body)` runs once, in `routine::new_text`, over the walk of
  `routine::targets` (exhaustive over the IR). It gives each `ObjRef` one `Tag`: the
  reference, what is read of it (`Act`, `Info`, `Controller`, `Owner`) and the time
  (`Announced`, `Now`, `Start`, `Before`, `After`, `LastKnown`). `asof::decide` is the rule.
- A paid object's number is written on the spell or ability as the object is paid
  (`cast::paid_cost`, `activate::costs::power_x`). Beside it goes one `PAID_OBJECT` link row
  (`cast::paid_object`): the owner is the spell or ability, the value the 16-bit tag of the
  object it took, tapped or gave up. The choice of a source of damage offers what the rows of
  the objects on the stack name (609.7a). A copy gets rows of its own (707.10). A cost whose
  object the text does not read writes none, and neither does a returned attacker whose text
  reads only whom it attacked. The turn sweep frees the rows of an owner that is gone. Such a row
  never takes room from another record: any other record that finds the pool full takes one over. A
  payment or a copy takes a free row, else one of a dead owner, else one of a token that is gone and paid for nothing (below);
  with none of these it is left without, counted in `env.stalls`. The object is then no choice, and the game goes on. A save
  from before the row has none, and there the choice does not offer the object.
- A token, or a copy of a spell, that has ceased to exist is a choice too, when something waiting to act
  names it: the source of an ability, an object that paid, a target, an object of a trigger's event, a
  shield or a delayed trigger (609.7a, 111.7). It has no slot, and a choice is a set of slots, so
  another slot stands for it (`choose::departed::stand_ins`): that of its own ability, else that of
  another ability on the stack, else a free slot that held something before; with none left the token is
  no choice. A client is told what it was, and so is a seat view, but for a free slot, which it lists as
  unlisted. The filter asks how it last looked (608.2h): from the last-known-information row an ability holds, else
  from two link rows of the token, `GONE_CARD` and `GONE_LOOKS`, which `act::gone_token` writes as it
  leaves. A token that nothing named until it left, such as the object of a trigger's event, gets them
  as a source is chosen or before the next `PAID_OBJECT` row (`gone_token::settle`). Only a program in which a player chooses a source has
  them (`rare::SOURCE_PICK`, read off the ops, granted abilities included), so any other game pays one
  bit test per batch. They are kept while something names the token, on later turns too. The others are
  freed (`gone_token::forget`) by the turn sweep, before more are written, before a `PAID_OBJECT` row is
  written, and as a source is chosen (the last two by `settle`). So a loop that uses up a token each time round is still seen as
  one (104.4b), and only a token that something names takes a slot. What may be chosen is read again
  before each decision of the choice (`mixed::again`), since a player may leave in the middle (800.4a).
  A `PAID_OBJECT` row holds four bits of the incarnation, so it fits a token sixteen incarnations before
  or after as well. It means the oldest one that is remembered, and none is written while an older one is:
  a token that only its payment would name is then left out. With fewer than two free rows
  none is written, any other record that finds the pool full takes them, and the token is then no choice;
  the pool is as large as before. The `PAID_OBJECT` row of such a token goes with them or before them
  (`LinkSet`'s `reclaim`, `gone_token::unpay`), so it never comes to mean a later token.
  A delayed trigger that holds a set of objects lists the remembered ones that are gone behind the members of
  its group as it fires ([08](08-triggers.md)), so the ability on the stack names them, and a copy of it too. A save from before the rows loads and plays as it did, without that
  choice, unless an ability's last-known-information row still tells what the token was.
- The routine's prologue reads the plan, never the body: `Plan::before` names the targets
  copied at pc 0 (the target LKI above), `Plan::start` the controllers read at pc 0,
  `Plan::moved` and `Plan::counted` the counts and history tests made first, and
  `Plan::after_return` and `Plan::too_early` the two reads that refuse.
- `census_target_reads` walks, with a walker of its own, the `Spell`, `Activated` and
  `Triggered` bodies of each pool card's front face that compile, and their reflexive bodies,
  and fails when an `ObjRef` there has no tag or the pass tags one the walker did not meet.
  It does not check the time a tag names (the time and the prologue's masks come from one
  computation), nor other faces, delayed-trigger bodies, token and granted abilities, class
  levels or the moved sets. Before an effect family reads a tag, those bodies join the
  census or a reference with no tag refuses (#6643, slice 2).
- `census_rows_digest` prints one digest over every card's compiled rows and, asked, writes
  one line per card, so "this slice changed no program" is a `cmp` of two files.

The effect families still pick their operand themselves (`Text::copy`); the issue's PR split
moves them onto the tags.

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

**Sets during resolution.** A routine that declares k set registers
gets a `Resolve` frame with a set tail of 8 + k x S/8 bytes
([04](04-control-stack.md#data)); the push zeroes it and the pop drops it.
Set-producing ops collect what their own batch moved or created (400.7j), and
every other incarnation bump clears the slot from every set (400.7); the design,
its measurements and the rejected designs are in
[02](02-ir-program-filters.md#set-registers). The frame holds a reference on the
LKI record of each member that left the battlefield, so Before-phase reads work
until it pops (608.2h, D17).

**Divide at cast (601.2d).**

![Divided targets: a Choose number per target stores shares in the choice pool, read by TARGET_SHARE.](img/05-divided-targets.svg)

Stage 3 asks the caster for target i's share, one `Choose` of kind number per
target, offering only 1 to (left minus targets still to come), so each target
gets at least one and the total comes out exact (601.2d, no dead end). Shares
are u16, two to a choice-pool word, after the mode word at the stack object's
`choice_at`, written under the undo mark by the `StackWord` event
(`gx-core::control::cast::divide`).

Resolution reads them with `TARGET_SHARE`; an illegal target's share is simply
not dealt (608.2b), and new targets keep the shares by index (115.7f). Measured:
114 pool cards carry a divided target spec, at most 5 constant targets or X.

**Cast during resolution (608.2g).** The `CAST` op pushes a `Cast`
frame above the `Resolve` frame ([04](04-control-stack.md#algorithms)). That
frame runs stages 0 to 8 as usual with its own undo mark, skips the 601.3 timing
test, and on `CastCommitted` returns to the `Resolve` frame with no priority.

<details>
<summary>Full numbers: flags of the CAST op, 7 rows</summary>

| `CAST` flag | Meaning | CR |
|---|---|---|
| free | the alternative cost "without paying its mana cost": the cost plan's base is zero; additional costs still apply | 118.9, 118.6a, 601.2f |
| may | the caster may decline: `Choose` offers `DONE` | 608.2g |
| copy | cast a copy of the card, not the card | 707.12 |
| any number | one pick list with `DONE` (any number may be none), posed again after each cast over the candidates left, so the caster picks the order: set register `a` keeps the candidates not yet cast and `a + 1` is the list the pick replaces (`cast_flag::ANY`) | 608.2g, 608.2d, 107.1c |
| instant or sorcery face, permanent face | "cast an instant or sorcery spell" and "cast a creature spell" test the face being cast, not the card: an adventurer creature card is offered as its instant Adventure by the first and never by the second (`cast_flag::INSTANT_FACE`, `SORCERY_FACE`, `PERMANENT_FACE`); a "mana value N or less" beside it is the op's cap, on the same face; any other test ("shares a card type with it", "mana value equal to ...") is a filter in the cap's place that each face has to pass (`FACE_FILTER`) | 601.3e, 715.3a, 709.3a |
| exiled, exiled if | the spell is exiled instead of being put into a graveyard (`cast_flag::INTO_EXILE`). With `EXILE_FILTER`, the last free bit, only a spell that passes a filter is: its words stand behind those of the filter of the face, and it asks the face as it is cast ("if an instant or sorcery spell cast this way ...") | 614.1a, 715.3a |
| for a cost | the madness cost; with operand c a number, the cost of that permission of the routine (`side::Permit::cost`, price `price::COST`), which the effect names rather than the mana cost. The frame keeps the permission's row in `aux` while the cast is asked for, so the offer and the cast read the one cost | 702.35a, 118.9 |
| mana value cap (operand c) | the resulting spell's mana value is checked at stage 4; above it, rollback | 702.85a, 701.57a |

</details>

The `Resolve` frame guards that contract: it counts the cast requests it meets in
one transition (`Ctx::cast_repeats`, keyed by op index and card) and refuses
one that repeats the last more than `control::CAST_REPEAT_LIMIT` (3) times in a row
with `ExecError::CastRepeat`, failing the step with `StepError::Exec(pc)`: an op
that asks again for a cast that made no progress is an error, never a spin inside
one `step` that poses no decision. The count lives in the `Ctx`, not the store, so
every `step` and `apply` starts it empty; it costs one compare and one store per
request and nothing on a resolution that asks for no cast
(`crates/gx-core/tests/hidden_cast_refused.rs`, a deliberately broken routine).

An op that asks for a cast asks once for a card. The `Resolve` frame runs the op
again when the `Cast` frame pops, and at once when the cast cannot begin and no
frame is pushed: a stale card, split second, a face with no spell, a face with no
mana cost that is not cast free (118.6a), a target that cannot be chosen (601.2c)
or a legendary instant or sorcery with no legend (205.4e). `CAST` clears the card
from its set before it asks, so its re-run goes on to the next candidate.
`COPY_STACK_OBJECT` asks after its copy's batch and `HIDDEN` counts the request as
a batch of the op (`iter`), so their re-run restarts as done: a hidden card that
was not cast stays in exile (`crates/gx-core/tests/hidden_cast_refused.rs`).

`HIDDEN` reads the faces and halves of its card from the table a `CAST` uses
(`begin_cast::options_of`, CR 709.3, 712.9, 716.3). A card with one option that is
not a land is cast at once. Any other goes through the face question with
`cast_flag::PLAY`: the frame keeps the options that can be cast and, while the
player has a land play left on their own turn (305.2), the faces that are lands. It
asks which when two or more are left. A picked land enters by a `ZoneMove` with the
cause `Play` and that face up. An effect that says "cast" has the bit `0x100` in the
op's operand and goes without `PLAY`: a land is never cast (305.9), so no land face
counts. The compile sets it for the cast of an `Effect::MayCast`.

"You may play the exiled card" is not asked when none of those options can be
played (CR 608.2d): the pick list for the hidden card is posed only after the same
test its play starts with (`exec::hideaway::hidden_unplayable`,
`begin_cast::filter_options`).

`HIDDEN` emits no batch of its own. The card it names is face down in exile, and
the cast turns it face up (406.3a: just before it is played) as the first row of
its `PushSpell` batch (`control::cast::begin::push_spell`), after the cast's undo
mark opened. A cast that cannot begin opens no mark and emits nothing, so the card
stays face down and no seat learns it; a cast that begins and is then not made
rolls the turn-up back with the move (601.2e, 734.1). The same holds for any card
face down in exile that is cast face up; one cast face down (`cast_as::FACE_DOWN`)
is not turned up.

**Unchosen targets** (CR 601.2c, 608.2b). A targets-run entry holds a seat
(below `SEAT_LIMIT`, so seat 0 is the zero word) or an ObjRef. The first
`StackWord` of a run allocates it and writes every other entry
`stack_word::UNCHOSEN` (`u32::MAX`, an ObjRef no layout's slot holds), so a
target not chosen yet, an "up to" target left by `DONE` and a target of a mode
not chosen are told apart from seat 0: the recheck makes it a dead register
and counts it as no target, `TargetCount` skips it, and a view lists none.

`CHANGE_TARGETS` runs during resolution too: it pushes `Choose` of kind targets
over the stack object's targets pool, checks only the final set (115.7e) with
`gx-core::target`, and writes each change by `StackWord`; a copy that may
choose new targets is the same op after `COPY_STACK_OBJECT` (707.10c). A
copy's decision lists, beside the legal candidates, the target the copy has,
even one that became illegal (707.10c, 115.7d), and a target so kept is not
judged again; a changed target (115.7a) is only ever offered legal ones. A word
"for each opponent" or "for each player" has a place for each seat counted from the
controller, so a copy that another player controls first takes each target to the
place that names the player it was chosen for (`cast::places`, 707.10c).

**"Can't cast" rules (CR 101.2, 601.3, 601.3a).** A permanent that says a player
can't cast some spells is a `CANT_CAST` row among its face's player rules. "Can't"
beats every permission, so `cast::ban` is asked where all casts meet and by no single
permission: over the finished priority listing, in the test of a cast during a
resolution (608.2g), when a card is suspended (702.62a), and at 601.2e over the
finished spell. A program without such a card reads one bit of `Program::rare`.

"Only any time they could cast a sorcery" (CR 307.5) is such a rule under the bit `NOT_SORCERY_TIME`: it binds while its
player has no main phase of their own with an empty stack. It is asked as a cast begins, never over the finished
spell, which is itself on the stack by then; in a resolution the resolving object is on the stack, so nothing is cast.

A card's own permission is asked last, and only of a cast by priority: a cast during a resolution has no test of its
time (CR 608.2g). One without a surcharge may cost the permanent instead (`rider::OWN_FLASH`, CR 307.5a): a spell that
nothing else let be cast keeps that in its facts word as the cast commits. No copy has it (CR 707.10). The permanent it
becomes gets a delayed trigger, and at the next cleanup step whoever controls that permanent sacrifices it.

A card that an effect gives flash off the battlefield (CR 702.8a) has it as the spell it would be, so
`cast::flash` reads that beside the permissions of the player.

A ban that an effect gives a player may ask about what the effect found as it was made (CR 608.2h, 611.2d): the
name chosen, a name of an object, or a spell's mana value. The rule has the bit `KEPT` and the effect's record keeps the
value in `regs[0]`; a rule whose filter reads the chosen name keeps a name id, any other a mana value, for which 0
is a value like the rest. An object without a name makes no record, one with two names (CR 709.5) makes two.

A ban on spells "with the same name as the exiled card" (CR 201.2a, 607.2a) has the bit `EXILED`. Its filter reads a
name as one on a chosen name does, and `ban::exiled_names` gives it each name of each card linked to the permanent, both
of a split card (CR 709.4a), so the ban ends when the card leaves exile or the permanent leaves the battlefield.

A spell with `{X}` can escape such a rule by its X (601.3a, 202.3e). The rule is one
more bound on X in `candidates::feasible::x`, beside the targets and the cost legs, so
one question decides the listing, the modes, the choice of an alternative cost and the X
offered: is there an X that all of them leave, and can it be paid? `ban::list` asks it
by running the listing again with `Ctx::ban_for` set to that one spell, so with the
permission, the mana and the costs of the cast itself. What cannot be told is offered.

**Rollback (CR 734, 601.2e).** At 601.2a the frame asks the journal for an
undo mark and stores it in `mark`; every event since then sits in the
journal's fixed mark buffer in every mode ([03](03-events-journal.md)).
An illegal proposal undoes those events newest first, then truncates the
control stack to the `Cast` frame's `below` ([04](04-control-stack.md)).
`CastCommitted` closes the mark. A mark buffer overflow is a capacity stall,
counted and visible to the gate, never a fork ([D6](00-decisions.md)).

![Mana abilities with library effects are kept across rollback; keep records are re-emitted after the undo.](img/05-keep-records.svg)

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

**Ruling: what a rolled-back cast keeps** (the one rule; [04](04-control-stack.md)
points here). A mana ability activated during the failed cast is kept (CR 734.1)
when it moved a card to a library, moved a library card to a zone other than the
stack (a draw or a mill a replacement lets through), shuffled a library, or
revealed library cards (a replacement that sends a card into a library revealed
does the first, third and fourth at once); and when its mana was spent on a kept
one, which makes every earlier mana ability of the cast kept when a kept one
paid a mana cost. Every other mana ability is reversed with the mark: a tap,
life paid, a sacrifice to a graveyard, a card revealed from a hand.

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

**Ruling: what a rolled-back cast keeps** (the one rule; [04](04-control-stack.md)
points here). A mana ability activated during the failed cast is kept when it
did one of the first four things below (or its mana was spent by a kept one), and is reversed otherwise (CR 734.1):

<details>
<summary>What a rolled-back cast keeps: 6 classes</summary>

| Class | Kept | Example |
|---|---|---|
| A card moved to a library | yes | a sacrificed source a replacement sends to its owner's library |
| A library card moved to a zone other than the stack | yes | a draw or a mill a replacement lets through |
| A library shuffled | yes | the shuffle that follows a card joining a library |
| Library cards revealed | yes | the reveal a replacement adds as a card joins a library |
| Mana spent on another mana ability that was kept | yes | every earlier mana ability of the cast, when a kept one paid a mana cost |
| Anything else: tapping, life paid, a sacrifice to the graveyard, a card revealed from a hand | no | undone with the mark; the card or permanent is as before |

</details>

734.1 makes reversal optional, so keeping a reversible ability is legal and
never wrong; reversing a kept one is. A card cast from exile face down turns
face up under the cast's mark
([`begin.rs`](../../crates/gx-core/src/control/cast/begin.rs), `push_spell`) and
is hidden again on rollback: an exile or hand reveal is not a library reveal.

Status at `86bb5ea73`: the mark buffer, the keep record and the re-emit exist
(`gx-state` `keep`, `rollback`), but no engine path calls `keep` yet
(`crates/gx-core/tests/rollback_keeps.rs` plays the caller), so today every mana
ability of a failed cast is reversed, including the four classes above. One
scenario per class (`scenarios/734`) follows the caller; until then none can
pass.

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
battlefield. For an Aura put onto the battlefield without
being cast (303.4f), the seat it enters under chooses the object or player it is
attached to (`gx-core::control::replace::entry`; players since #6809).

#### Splice (CR 702.47, 612.10)

Splice is a static ability that works from its owner's hand (CR 702.47a): as
that seat casts a spell of the named quality, it may reveal one or more cards
with splice from hand, add their splice costs as additional costs (CR 601.2b,
601.2f, 601.2h, 118.8) and append their rules text after the main spell's own
text (CR 702.47b, 612.10). The spell keeps the main spell's characteristics and
loses every splice change when it leaves the stack (CR 702.47c, 702.47e, 400.7).
Built (`gx-core::control::cast::splice` and `control::resolve::splice`; #5791, #5809, #5843,
#5859) to the design approved on 2026-12-16 (#3498, option A). Left: the record that lets
another engine's log name the spliced cards (#3498). Splice
reuses casting records, hand picks, linked-ability marks and the fused-spell
multi-routine walk, adding no store region, frame byte, event kind or decision
kind.

| Piece | Design |
|---|---|
| IR (`gx-ir`) | `Keyword::Splice { onto, cost }` appended last in `Keyword` (after `VentureOnlyByName`) |
| Program (`gx-prog`) | `Casting` record with `flag::SPLICE` (next free bit, `1 << 30` at `696aef7d1`), `subtype` or `per_types`, `pips`, optional `alt: Leg`; no new `Program` method |
| Store (`gx-state`, `gx-core`) | 3-bit `spliced` field in the facts word's reserve (`01-slot-facts.toml`, bits 58 to 60 and id 52, not carried) plus six link ids `SPLICE_0..SPLICE_5` (`gx-core::marks::link`, `0x7F78..=0x7F7D`) |
| Cast (`gx-core::control::cast`) | stage 1 after modes, before targets: `Choose` (`HAND`, min 0, `DONE`) to pick cards, then one `HAND` pick per position except the last for order; `Reveal`, `LinkSet` and `Designate` under the undo mark |
| Resolve and copies (`gx-core`) | `Resolve` walks main then parts in mark order (`flags` bit 128 `SPLICED_PART`, generalising `fused::to_right`); a reader that finds the waiting op by its pc (a choice's filter) takes the running part's text (`fused::text_in`), never the host's; `copy_to` and copy readers truncate targets to the main spell (CR 707.2) |

**Data.**

- **IR and program.** `Keyword::Splice { onto: Box<crate::filter::Filter>, cost: Box<crate::cost::Cost> }`
  appends at the end of `gx-ir`'s `Keyword` enum (pure append, no existing
  variant shifts). `gx-compile::casting` emits one `gx_prog::casting::Casting`
  record with `flag::SPLICE` (`1 << 30` at `696aef7d1`): `subtype` holds the spell subtype (such as Arcane) or
  `per_types` holds the card-type bits ("instant or sorcery"), `pips` holds the
  splice mana cost and `alt` holds the one non-mana leg (`leg::NONE` for
  mana-only). Every `.casting(` reader in `gx-core` and `gx-view` ignores
  `flag::SPLICE` rows so a splice record is never treated as a way to cast its
  own card. `gx-bench`'s real-card program copies casting rows verbatim, so no
  bench source edit is needed.
- **Store facts and marks.** The `Cast` frame's `flags` byte has all eight bits
  taken and its `reserve` byte belongs to convoke and costs; the `Resolve` frame
  is 56 of 56 bytes with `flags` bit 128 free. Splice therefore takes one 3-bit
  `spliced` field in the slot facts word's reserve
  (`docs/hld/layouts/01-slot-facts.toml`, bits 58 to 60, not
  carried, designation id 52, allocated through `gx_state::facts`): `0` not yet
  asked, `1` asked with none spliced, and `1 + k` (`2..=7`) for `k` spliced
  cards. Each spliced card is one `LinkedAbilityRecord` on the spell's `ObjRef`
  with link id `SPLICE_0 + i` (`gx-core::marks::link`, six `ENGINE`-range ids
  `0x7F78..=0x7F7D`, `NON_TAG_VALUED`; `0x7F77` is `CONVOKED`) and `value` the spliced
  card's `u16` card id. Because neither the uncarried fact nor the
  object-lifetime marks follow the spell off the stack, CR 702.47e and CR 400.7
  hold without cleanup code.

**Stage 1, targets, total and costs.**

- **Candidates (stage 1, CR 601.2b, 702.47b).** After modes and before targets,
  when `Program::has_casting()` holds and the spell's `spliced` fact is `0`,
  stage 1 walks the caster's hand once for cards with a `flag::SPLICE` record
  whose quality (`subtype` or `per_types`) the spell on the stack matches. Each
  card may be spliced at most once per spell (CR 702.47b). A candidate is
  offered only when every target of its spell routine has a legal choice
  (CR 702.47b), the combined target count fits the 8-target run, the card count
  fits the 6-card cap and the spell's total with it stays payable (the joint
  feasibility kickers use; "Dead ends" above).
- **Reveal and order (no new decision kind).** One `Choose` of kind `HAND`
  (minimum 0, with `DONE`) collects the spliced cards. Because a `HAND` pick set
  delivers slots in ascending slot order, choosing two or more cards poses one
  more `HAND` pick per position except the last ("which spliced card's effect
  happens next", CR 702.47b). Delivery emits, under the cast's undo mark: one
  `Reveal` per spliced card (all seats; the card stays in hand, CR 702.47a), one
  `LinkSet` per position `(spell, SPLICE_0 + i, card_id)`, and `Designate`
  setting `spliced = 1 + count` (`1` when none were spliced, gating re-entry).
- **Targets (stage 2, CR 702.47d, 601.2c).** `propose` enters stage 1 whenever a
  matching splice candidate exists. Once stage 1 delivers `k` spliced cards,
  `n_tgt` grows by the sum of their target counts, and target index `i` reads
  its spec from the part owning `i` — the main spell first, then each spliced
  card in chosen order — writing into the spell's single targets run.
- **Total and payment (stages 5 and 7, CR 702.47a, 601.2f, 601.2h, 118.8).**
  Stage `TOTAL` adds each spliced card's `pips` as an additional cost before
  increases and reductions apply to the whole spell. Mana-only splice costs land
  first; non-mana splice legs (tap an untapped creature, sacrifice permanents of
  a subtype, exile cards from your graveyard, return a creature to hand) are
  paid one leg per spliced card in stage `COSTS` in 601.2h order. Built
  (`gx-core::control::cast::splice_legs`): the splice record's `alt` leg is the
  one non-mana part (`TAP_UNTAPPED`, `SACRIFICE`, `MOVE`, `EXILE_FROM_GRAVEYARD`,
  at most one per card, written by `gx-compile::mech::splice` through
  `casting::alternative`); a card is offered only while the caster has enough
  permanents or cards for its leg (CR 601.2b). The frame's `part` byte, unused
  from `COSTS` on, holds the spliced card being paid (every leg after `PAY`,
  601.2g); each leg is paid by the
  pick `costs::answer` already makes, the cast's own leg after the spliced
  cards', and last a second one of its own (index 15 is the first of the two).
- **Rollback (CR 734, 601.2e, 601.2h).** `Reveal`, `LinkSet`, `Designate` and
  `StackWord` all emit inside the cast's undo mark ([D6](00-decisions.md)), so
  an abandoned or illegal cast rolls back the reveal, splice marks, `spliced`
  fact and targets together.

**Part walk at resolution (CR 702.47c, 702.47d, 608.2b, 612.10).**

- **Recheck.** Stage 1 of `Resolve` tests every part's target specs against the
  spell's single targets run (main spell first, then spliced parts in mark
  order). If the spell has at least one target across all parts and every target
  is illegal, the whole spell fails to resolve and leaves the stack without
  effect (CR 702.47d, 608.2b). Otherwise the main part's dead target bits sit in
  `dead` and the dead bits for targets past the main part wait in `half_dead`
  (up to 7 bits). On a fused split spell (CR 702.102b) the right half's bits stand
  below them, since its targets come first; `fused::to_right` takes its own and
  leaves the rest.
- **Execution and set tail.** The `Resolve` frame's set tail is sized for the
  largest set-register count across the main spell and every spliced part. Every
  part runs with `ctx.self` equal to the spell on the stack, so self-references,
  damage sources and characteristics (colour, mana value, types) are the main
  spell's (CR 702.47c).
- **Advancing parts.** When the main routine ends (a fused spell's: its right half's, CR 702.102d)
  and the spell's `spliced` fact is above `1`, the frame turns to the next part:
  it reads the lowest remaining `SPLICE_0..SPLICE_5` mark on the spell, loads
  that part's targets from the run into registers `0..`, slices its dead bits
  out of `half_dead` into `dead`, empties the set tail, resets `pc`, `iter` and
  `aux` to `0`, sets `flags` bit 128 (`SPLICED_PART`) with `explicit_routine`
  set to that card's spell routine and emits `LinkClear` for that mark. Clearing
  each mark as its part starts lets a suspension mid-part resume in the active
  part (`routine` in the header) and lets the next transition pick the lowest
  remaining mark with no new frame byte; `LinkClear` is journalled like any
  event, so undo restores it. When no `SPLICE_*` mark remains, the spell leaves
  the stack (CR 608.2n, 702.47e).

- **A spell gone before its later text (CR 608.2m).** A spell that its own text moves
  off the stack still resolves fully, but its slot and targets run
  go with it. So before a text that may do so (`control::resolve::later`) the
  parts not begun are written as link rows of the spell, which stay when their
  owner is gone: `LATER_TEXT` (the routine of a fused spell's right half; a
  spliced part, which comes after that half, has its `SPLICE_i` mark already), and one `LATER_SEAT` or
  `LATER_OBJECT_0..LATER_OBJECT_7` per target still legal at the recheck, by its
  place from the end of the run. The end of each text turns the frame to the next
  part from those rows and frees them. A fused spell's header `routine` then names
  the half that runs, as a spliced part's does. No row is written for any other
  resolution.
- **A spell or ability whose player leaves while it resolves (CR 608.2m, 800.4a).** The rest
  of its text reads from its stack object: a spell's X, kicks, mana value, facts, divided
  amounts and later targets, an ability's source, X, amount, choices and event objects. So
  the departure leaves the slot of that object, and of the routine that runs in place of its
  draw (CR 614.11; `later::departing` finds each by its `Resolve` frame, whose targets were rechecked and whose leave does not wait), and its
  frame removes it when the text has ended, before state-based actions and before anyone
  gets priority: an ability by `PopStack`, a spell by the move its departure would have
  made (`leave::held_move`: its owner's card, a token or a copy ceases to exist, another
  player's card is exiled; never its owner's graveyard). By the rules it has ceased to
  exist: `zone::ceased` (a stack object that a seat in the header's `left` mask controls,
  or a spell such a seat owns) says so, and counts and choices of objects
  (`exec::each_match`), actions on an object (`exec::obj_ops::live_existing`, `MOVE_SET`),
  targets (`target`), damage sources (`control::choose::mixed`) and the server's stack
  list and count leave it out. The rules monitor allows it only while a `Resolve` frame
  names it and no one has priority. No field is stored for it. One thing is later than the
  rules say: another player's card is exiled when the text ends, not as its caster leaves,
  which only the rest of that same text could tell.

**Copies (CR 707.10, 707.10c).** A copy of a spliced spell has the same texts
spliced onto it, in the same order, with their targets. The cards to splice are
chosen and paid for as the spell is cast (CR 601.2b, 702.47a), and a copy copies
every choice made then; the official rulings on `5b17d3c5`, `96fe9bab` and
`d660f6a0` say so in words. That splice is a text-changing effect (CR 612.10)
and no copiable value (CR 707.2) does not take it from the copy of a spell.

The copy has marks of its own: `facts::COPY_MASK` takes the `spliced` field, and
the op that makes the copy stages one `SPLICE_i` row for each of the original's,
owned by the copy, in the batch of the `CopyStack`. So the copy does all its
texts whatever becomes of the original, a copy of the copy has them too, and
each spell clears only its own marks as it resolves. The whole targets run is
copied; a player who may choose new targets for the copy (CR 707.10c) is asked
for those of the spliced texts as well, and a copy made for one new target (CR
707.10d, 707.10e) is made only if every text's targets could be that one, and
has it for all of them. Within a spliced text "this spell" is the copy (CR
702.47c).

**Caps.**

- At most **6 spliced cards** per spell (bounded by the 3-bit `spliced` field
  values `2..=7` and `SPLICE_0..SPLICE_5`).
- At most **8 targets in all** per spell (bounded by the targets run and 8
  registers; at most 7 targets across spliced parts so their dead bits fit
  `half_dead`).
- Past any cap, the candidate card is not offered at stage 1 — never silently
  dropped.

**Read-sets, write-sets, costs and cross-engine.**

- **Facets.** Stage 1 reads `ZONE` (hand) and `chars` (spell quality, target
  legality) and writes `KNOWN` (`Reveal`), `LINK` (`LinkSet`), `DESIGNATION`
  (`Designate` of `spliced`) and `CONTROL`. Resolution reads `DESIGNATION`
  (`spliced`) and `LINK` (`SPLICE_*`) and writes `LINK` (`LinkClear`) plus each
  part's own writes.
- **Hot-path cost and allocations.** Priority listing does not change (splice
  never makes an uncastable spell castable). Per cast: one
  `Program::has_casting()` check (already read) and, when set, one hand walk at
  `propose` and stage 1. Per spell resolution: one bit-field read on the slot
  facts word that `fused::lookup` already loads. Allocations: none
  ([D2](00-decisions.md)).
- **Search and cross-engine (D22).** Splicing `k` cards adds up to `k` `HAND`
  picks and, for `k >= 2`, `k - 1` order picks; the initial pick set is
  order-free, so search shares transpositions with other `HAND` picks. No new
  decision kind is added. Until the cast intent carries spliced card indices in
  order and L0's `StackRec` (`12-blob-stack.toml`) carries a spliced spill, the
  vizier keeps its `action:payment-splice` refusal and splicing games abstain in
  cross-engine translation.
- **Rejected alternatives.** A dedicated `splice` store pool and a 64-byte
  `Resolve` frame (design B) spend protected layout capacity for a 30-card
  mechanic against [D23](00-decisions.md). A copy-exception patch in
  `11-patch.toml` (design C) makes spliced text copiable and breaks CR 707.2
  without special-casing every copy path.

#### X-bounded target word past eight places (design, owner decision 2026-12-18, #6080)

Before this design "X target ..." was spread over the places the other targets leave of eight
(`cast::count`), so the announced X was capped at eight (CR 601.2c, 107.3: the rules
cap X only by the legal targets and what can be paid, CR 601.2f-h). Seen at
`8385270fe`: an activation "untap X target lands" announces 0 to 8 whatever mana is
available. The engine holds at most eight target places throughout (`targets_of`,
the up-to masks, the frame registers), and the stored layouts are not widened.

Design (option b). An X-bounded word is one place, a *run word*, whose picks are
stored as a counted run in the targets pool and read at resolution by a set op:

1. **Storage.** A stack object's `targets_at` run holds up to `stack_word::MAX_TARGETS`
   (255, the 8-bit count of a `StackWord` event) entries and is allocated with the count of
   its first write, so X, announced first (CR 601.2b), sizes it: entries `0..n` are the spec
   places, entries `n..n+X` the run word's picks. A run of up to `MAX_RUN` (32) entries has
   the short run word, a longer one the long form (`stack_word`, #6670); `targets_of` still
   reads at most eight. A run past 255, or one the targets pool (160 entries at two seats,
   320 at four) has no free piece for, is a counted capacity stall, never a cut (D6).
2. **IR and program.** One appended `ObjSet` variant names the run word's picks (last
   in its enum, D-LABEL) and one new op in `gx-prog` loads them into a set register
   in the frame's set tail. `Program` gets a default-bodied `run_word(routine)`
   accessor (0: none) so no implementor is forced to change.
3. **Cast.** After X, the word's place repeats its pick X times (one `DONE`-less
   decision per entry, an earlier pick never offered again, CR 601.2c). The X window
   (`count::window_for`) counts the word's legal candidates, not its places, so X is
   offered up to the candidates and the mana (CR 601.2b, 601.2f).
4. **Resolution.** The recheck (CR 608.2b) walks the run: a pick that is illegal is
   dropped from the set; the spell or ability does nothing only when every target,
   run picks included, is illegal. The set op skips the dropped picks.
5. **Copy (#6457).** A copy takes the whole run (`CopyStack`). Its new targets (CR
   707.10c, and a changed target, 115.7a) walk the run as written, to its last chosen
   pick (`cast::run::Run::keep`): the number of targets is the one chosen, so no pick is
   open and an unchosen entry stays unchosen. Each pick lists its legal candidates, the
   target it has among them while legal, else `DONE` keeps it; a pick whose one answer
   is keeping is not asked. An "X target" word's X past the run's room is offered and is a
   counted capacity stall once announced. An open run ("up to X", "any number", a number
   read from the game) starts with at most 32 entries and grows by up to 32 each time it is
   full with a candidate left (CR 601.2c, #6670; `cast::run::grows`): the `StackWord` that
   writes the entry just past the last, with the larger count, moves the run to a new piece
   of the pool in one fold. It stalls only when it can't grow (`DONE` before that ends it).
   Engine points: `open-run-never-grows` ends the word at the first 32 entries,
   `grown-run-forgets-its-targets` loses the picks made before.
   No pick is left with no answer (#6491): a pick an earlier one displaced (it took the
   target the pick holds) must change, since one object is named once for its word (CR
   115.3). Every pick has the word's spec, so the later picks can all be answered while
   the displaced ones are no more than the legal targets no pick holds; only a change
   from a target no longer legal lowers that margin. Such a pick may change only while
   the margin is above 0, else it is kept as it is, unasked (`cast::run::must_keep`).
   A copy's places of one word whose specs are the same (#6506) take the same rule
   (`cast::resolving::place_must_keep`), and such a word needs no legal target for each
   place to open the copy's new targets (`joint::copy_words`): a place whose target is
   gone may still take a spare legal one (CR 707.10c, 115.7). A word of two to four
   places lowered in the filter form (#6522: no continuation bits, each later place "not
   the earlier target" for every earlier one and marked as its word's, the same spec once
   those are dropped, and no place outside the word reading its targets;
   `joint::filter_word`) takes the same rule: a place may not keep a target an earlier place of its word now holds
   (`joint::word_repeats`), and the margin replaces the joint lookahead, which would ask
   a later place to change even where it may keep a target that left. A word "from a single
   graveyard" (each later place compares its card's owner with the first one's) is judged by
   `cast::shared`: a first card needs a card of its graveyard for every later place whose
   card still stands, and a place the change made illegal is asked with neither its old card
   nor `DONE` (CR 115.7d). An "up to" word takes the same margin, for the number of targets
   stays: `DONE` leaves the rest of the word as it is, so it is no answer while an earlier
   place holds a later one's target (`cast::resolving::done_tears`, CR 115.3; engine point
   `copy-done-keeps-a-repeat`). The mark tells
   such a word from a second word "another target" of the same spec, whose target a
   copy may leave unchanged though illegal (CR 707.10c): the lowering writes a fixed
   word's exclusions as `Filter::WordPlace` (an IR variant read as `SameObject` of that
   target), and the compiler reads it back as `SameObject` and flags that atom's value
   with `atom::WORD_PLACE` (`TARGET_REF` tests the value's low byte, so the flag changes
   no result). Any other word whose places differ keeps the joint lookahead and the old
   test.

Slices: PR 1 this note; PR 2 the `ObjSet::RunWord` variant, the `RUN_WORD s, index`
op (reads the X entries of the run from `index`, drops a pick that is gone; `gx-core`
test with nine picks) and the `Program::run_word` accessor (the storage needs no
change: a run is already one `StackWord` allocation); PR 3 the front and
compile lowering of the word to a run word, the cast loop, the X listing and a soak check of "X target creatures" above
eight, the scenario for nine mana sources and nine lands (X up to 9) and the mutant
with the old cap (an engine point needs a scenario to kill it). Protected: the
appended `gx-ir` variant needs the owner's sign-off.

PR 3 is split. Slice 3a (gx-compile, `Program::run_word` table): a body that reads
`ObjSet::RunWord` compiles as a word (`routine::word`): `RUN_WORD sK, #n` at the top
(`n` = the body's places, where the picks start), a `FOR_EACH_IN` over it whose loop
register is the word's own place, and `Row::run_word` / `AbilityRow::run_word` = `n + 1`
(0 for none), read by `gx-bench`'s `real::upto`. The front did not emit the form until slice
3b (the front spread of "X target" to one place plus `RunWord`, the cast loop, the X
window over candidates, the nine-source scenario and the old-cap mutant) flips both
together, because a body lowered to a run word needs the repeated pick to fill it.

Slice 3b, spells: `lower::xrun` lowers a modeless spell's one "X target" object word (effects
`Destroy`, `DestroyNoRegen`, `Tap`, `Untap`, `SkipNextUntap`, `AddCounters` on it) to one place and
`ObjSet::RunWord`; `cast::run` decides entries `n..n + X` (no pick twice, no `done`) and rechecks them
on resolution (item 4). Ward, becomes-target, "targets" conditions, cost modifiers and target queries
read the whole run. Slice 3b, activated abilities (CR 602.2b): `lower::xrun` takes an activated
ability's word alike; `activate::targets::picks` steps the cursor past the word's place and decides
entries `n..n + X` through `cast::run::list` and `cast::run::pick`, and `activate::xcost` lists X
through the same window over candidates (`count::window_for`), so X above eight is announced when it
can be paid. Engine point `x-run-capped-at-eight` (`run::room`) is the old cap.

Read numbers and triggers (#4344 design B, slice 4; it follows slices 2 and 3 below and replaces
their note that an activated ability's open word keeps the spread). `lower::xrun` also takes an
activated ability's open word, and a lone "up to N target" word whose N is read from the game
(`lanes::m1_t4_read`: counters, times kicked, a count of objects) on a spell or an activated
ability; the word's `read` (`Program::trigger_count`) is kept over the one place. Such a run is open
and is sized before its first pick is written: the candidates, at most the number read and at most
32 (it grows past that when full, below), so the number is read once, as the targets are chosen (CR 601.2c, 602.2b; `run::read_cap`).
`activate::targets::picks` sizes the run as a spell's is and `DONE` ends it. A triggered ability's
run is picked at its `TriggerOrder` frame (`trigger::run`, CR 603.3d): the pc steps past the place,
each pick is `targets::BASE` plus its entry, listed by `run::list` and written by `run::write`, and
`DONE` ends the word; the trigger row names its run (`TriggerRow::run_word`), and `gx-compile` still
refuses a trigger count that an X bounds. The front lowers a trigger's lone "any number" or read
word as a spell's (`lower::xrun`), and `gx-bench`'s `real::upto` serves a trigger routine's run word
(`run_word_of`, `any_run_word`). A trigger's word of exactly N targets, N read, is the same run with no `DONE`
(`CountRead::exact`): with fewer candidates than N the ability is removed (`cast::run::short`, CR 603.3d). Engine point `trigger-count-ignored` (`trigger::count::read_count`) lets the
picks run past the number read; `trigger-run-held-to-eight` (`trigger::run`) holds a trigger's run
to the eight places the spread had.

A mode's word (#6639): a modal spell's one "X target" or "up to X target" object word is a run
word too, where it is the last target word of its mode, each word before it in the mode is one
fixed target, and the mode's effects are those `lower::xrun` takes (`lower::modeword::run_mode`,
`xrun::gathers`); before, the word was spread over the places the other modes left of five, so X
of five or more was never offered. The word keeps one place in its mode's range and its count
entry; its picks follow the places of every mode (`n` is the body's whole target list), so the
word's place need not be the body's last. Only the chosen modes' targets are chosen (CR 700.2c):
`cast::run::of_obj` gives a modal spell no run when the word's place is outside the chosen modes'
ranges (the modes are chosen before X, CR 601.2b), so no pick is asked and an X past the run's
room is no stall; with the mode chosen the target stage steps over the word's place wherever it
lies and goes on to the picks after the last place of the chosen modes (`cast::modes::targets_stage`).
Two such words in one spell, a spell whose modes repeat or have a budget, and a modal ability's
"any number" word keep the spread. A spread that holds an object word below the picks its text allows
is refused by name, in a mode as in an ability (`shape:word of any number past eight places`,
`total_word::CUT`, #4344); two are left: a word of damage prevented to its objects and by them
(two rows of the shield table each), and a word of a kicked branch. So "any number of target" objects in
a mode, whose place the engine looks for before the picks (`cast::run::place_of`), and two such words in
one ability are off until they have runs. An open run's pick with no candidate left is not asked, as an
"up to" place is not (CR 601.2c, 115.6; `upto::only_done`): the cast goes on as if `DONE` were
chosen. An activated ability's open X word still asks it (no compiled card has one). A copy
that takes new targets reads the picks it holds, each asked anew, and holds none for a mode its
original left unchosen (CR 707.10, 707.10c, 700.2g). Only a spell's target stage knows the
chosen modes, so gx-compile refuses a run word in a modal activated or triggered ability by
name (`engine:modal ability run word`, `routine::ability_run_index`); the front lowers none.
Wrong lowering `modal-x-word-keeps-places` (`lower::modal`) keeps the spread; engine points
(`cast::modes`): `run-word-of-unchosen-mode-picked` asks the picks whatever modes were chosen,
and `modal-run-word-picks-skipped` ends the stage at the last chosen place.

Open words (#4344 design B, slice 2): the same lowering takes a modeless spell's one "up to X
target" or "any number of target" object word. Its count entry has no X minimum ("up to X": the
place's max bit only; "any number": no bit, which `gx-compile` accepts only when the body reads a
run word), so the run is *open*: each pick lists `DONE`, which ends the word and leaves the rest
of the run unchosen (CR 601.2c, 115.1d). An "any number" run is sized at its first write: the
count of the run already written, else the places plus the word's candidates, at most 32 (full, it grows: "Storage" above). A pick
that a per-target cost would leave unpayable is not offered and the word ends, as at a place
(`per_target::capped`, CR 601.2f). `RUN_WORD` reads the picks to the run's end (for an X word,
`n + X`), skipping the unchosen entries. Other effects over the word keep the spread until a
later slice adds their `routine::word` forms, and so does an activated ability's open word
(`activate::targets::picks` neither sizes nor ends an open run yet).

A word beside others (#4344): "up to one target" may stand before the run word. A prevention of the
damage the word's objects deal, damage to each of them with a quality, and a change on what the word's
move puts onto the battlefield are read from the run. A full table while such a spell resolves is a
counted stall before any of the step is done, so the cast can be taken back.

A total or a comparison over the word (#4344, CR 601.2c, 202.3): "any number of target ... with total mana value
N or less", "with equal toughness" and "that each have a different mana value" are run words too, with a
`Program::target_totals` row that names the word's place. `cast::candidates::total` stays the one place that adds and
compares: a pick is not offered when it would break the row beside the picks already made (`run_bars`), the write
checks it again (`run_takes`), and with only `DONE` left the word ends unasked. As the spell or ability resolves the picks
still legal must keep to the row (`run_keeps`); if they do not, every one of them is an illegal target (CR 608.2b). For
the new targets of a copy only the final set counts (CR 115.7e): a pick is offered when the picks still to come, each on
its own target or another, can bring the set within the row, at the least they can come to (`completes`), and a target
that is no longer legal counts for nothing. Until one is changed each may be kept as it is (CR 707.10c, 115.7d); after that
one that breaks the set has to change, which the lowest bit of the frame's flags remembers. A program with no such row pays one bool test. Targets of different players keep their eight places.

More effects (#4344 design B, slice 3): `lower::xrun` also takes a move of the word to another
zone (CR 400.6) and a continuous effect on it (CR 611.2c), which `routine::word` already compiles as
one loop over the set (`RUN_WORD`, `FOR_EACH_IN`, the effect on the word's place register). Beside
the word's effects a body may exile the spell itself (CR 608.2n) or make a continuous effect on
other objects; neither names the word. A shuffle into libraries keeps the spread, because the
compile step shuffles a word's set once only when every pick is the controller's own card (CR
701.24a). Engine point `run-word-reads-eight-picks` (`exec::run_word`) reads only the first eight
picks.

Divided amounts (#4344 design B, slice 5): `xrun::divided` lowers the object word of a spell, or of an
activated or triggered ability (CR 602.2b, 603.3d), with an amount read as its targets are chosen ("X damage divided as you choose among any number of target
creatures", or the amount a count or the greatest power among its caster's creatures) to one
place and an open run word, its
damage or counters on `ObjSet::RunWord` with the place's `Value::Share`. A constant amount takes the same form where the word stands after other targets.
A place past the last optional one is of another word, takes no share and may name a target of the
divided word again (`upto::divided_end`, CR 115.3). The word reads the amount as its own bound, the
announced X or a `Body::read` number, since each target takes at least 1; the amount divided is
that same number (`Spell::divide` = `DIVIDE_WORD`, `cast::run::allowed`, CR 601.2d), so there is
one reader. After the picks, the share stage asks each chosen pick its
share in entry order (`divide::next`, `run_split`, the bounds `share_bounds` gives a place), and
share `e` is the share of targets-run entry `e`: the choice run holds a share per entry of the
targets run (`divide::words`, two to a word after the mode word). A divided run grows as any open
run does, up to the 62 entries whose shares a choice run of 32 words holds (`divide::MAX_SHARES`:
61 targets, as the word itself takes an entry); one more is a counted capacity stall. So no gx-ir
variant and no layout change is needed. At resolution `routine::word` loops the picks, and the share of each is
`RUN_SHARE rK, r<place>, #n` (0xBC): the share of the entry, from `n`, that holds the loop's
object; a pick the recheck wrote out holds no share (CR 608.2b). Engine point
`divided-run-held-to-seven` (`divide::run_cap`) holds the word to the seven places of the spread,
`divided-amount-held-to-eight` (`run::allowed`) divides at most 8 whatever X is, and
`run-shares-swapped` (`exec::run_word`) reads the neighbouring entry's share.

"Any target" (CR 115.4, #4344): a word that names objects and players is a run word too, when all that is done
to its picks is damage. A pick that is a player is their seat in the targets run, as at a place; `cast::targets::code_of`
is the one reader that tells a seat from an object, for the listing, the check of a pick, the recheck and new targets.
At resolution `RUN_WORD` takes the objects, and a second loop in the same batch, `FOR_EACH_SEAT` over the set `PICKED`,
takes the players that are still legal targets (CR 608.2b, 608.2f); `RUN_SHARE` finds the share of either. Engine points
`run-reads-a-player-as-a-slot` and `run-word-drops-players`. A word of players alone keeps its places: a game has at
most eight players.

What stays spread (#4344 design B, slice 6): every other word whose number can pass eight keeps
the places the other targets leave of eight. The crate test `census_spread_words` (`gx-compile`)
holds that set per card:

- It counts, for each compiled card of the pinned release, the words whose number can pass eight
  and the compiled rows with a run word. Player words and counts of players are not counted: a
  game has at most eight players.
- A card with more words than run words must be listed in `tests/census_spread_words.ids`, a
  list kept by hand as a union: its Oracle id, the fewest places a spread word of the card is
  held to, and why, with the issue that tracks it. A change that compiles a new spread word
  fails its own pull request.
- The places are measured from the compiled rows' up-to masks (#6639: two modal words were
  listed as spread over eight places while their mode held them to four and five). A card held
  to fewer places than its line says fails; one held to more prints `raise me`.
- A listed card that moves to a run word passes, and its line is printed as stale.
- The causes today: a total over the picks, two words
  in one body (four places each), a kicked branch's word beside the other branch's target
  (seven places), a branch that also changes the cards its word puts, and a word in a
  reflexive trigger.
- The same test file holds modes: a compiled card's rows hold at least the modes its announced
  mode lists print.

Effects beside the word (#4344 design B, slice 7): `lower::xrun` also takes the word's effects
that `routine::word` already gathers but the lane did not accept. These are a put onto the
battlefield (CR 110.2a), a phase-out or an airbend, a token copy of each pick (CR 707.2), and a
branch whose arms hold only acts on the word (CR 608.2c). A shuffle into the library is taken
when the word's filter names the controller's own cards, so one library is shuffled once (CR
701.24a). Beside them a body may hold any effect that names neither the word nor its place: a
draw, a life change, tokens, a scry, a delayed trigger, or a count of the cards the word's act
moved. The count reads the one `MOVE_SET` of the gathered set (CR 608.2c). Two first-pass
refusals now name the set (`compile:one object as a set`), so the gathered retry runs: a
shuffle of the run word (`dest::shuffled`) and an exile returned at the next end step
(`until::exile_objs`). 33 cards leave the spread, 25 of them spells. Engine point
`move-set-stages-eight` (`exec::sets::move_set`) stages only a moved set's first eight members.

Places before the word (#4344 design B, slice 8): the word may be the last target spec after
specs of one fixed target each, such as a target player or a target creature you control (CR
115.1). Those keep their own places, and the word's place and picks follow them.

- The front (`lower::xrun`) keys every check to the word's place. An effect beside the word
  may name the other places, such as a life loss of the target player (CR 119.3). Damage from
  another place to each pick is an act on the word (CR 120.3), and so is doubling the
  counters of each pick (CR 701.10e). A shuffle is taken when every pick is a card the
  controller owns or the target player owns. The compile step then shuffles that player's
  library, named by its place's register (CR 701.24a).
- The engine: a place write names the run's whole count, so the first place chosen allocates
  the whole run (`cast::run::whole`, `trigger::run::whole`, the activation's target write).
  A program with no run word pays one bool test there.
- The word's filter may read an earlier place, as in cards in the target player's graveyard.
  X is announced (CR 601.2b) and an open run is sized before that place is chosen. Both take
  the choice there that leaves the word the most candidates (`candidates::feasible::joint::most`).
- Five cards leave the spread, and one more compiles. That card is an "any number" spell with
  a cost for each target past the first; `per_target` already counts the run's picks.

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
| `Resolve` set tail | `INCARNATION` of swept slots | `CONTROL` (through `FrameSet`) |
| stage 3 divide | the divided spec's total | the choice pool (through `StackWord`) |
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

![Priority listing reuses the memo when keys match, else lists from nothing and refreshes the Supply.](img/05-listing-memo-flow.svg)

**The key.** Both views are built (#6703). A `Supply` entry's key is the stamp and the
timing bit below. A listing memo's key adds the combat bit and, for some entries, the step.
All are read after the listing's
`sba_cand` pull (`control::priority::enumerate`), so `ce`, `chars`
and the activation sets are current:

- **The stamp**: `sealed` of the wrapping sum of the generation of every store
  facet except `TURN`, `TURN_PLAN` and `CONTROL`, plus the `chars` output
  generation (`CHARS_OUT`, `crates/gx-view/src/derive.rs`). Generations only
  go up and every event bumps the facets of its write-set, so within one
  `derived` the sum moves whenever a facet it covers is written. Rollback sets
  dirty and bumps every facet it restores (`crates/gx-state/src/event/emit/marks.rs`),
  so a state rolled back to never matches a key filled after the mark. `CHARS_OUT`
  carries what a dynamic static condition (CR 611.3a) does to characteristics,
  which no stamped facet shows. A key of 0 never matches (`sealed` is never 0),
  so a zeroed `derived` (a new epoch, a blob import) has no valid entry.
- **The timing bit**: whether the seat may act at sorcery speed now
  (`targets::sorcery_now`:
  its own turn, a main phase, an empty stack; CR 307.5, 602.5d). This is the
  timing column, reduced to the one bit every sorcery-speed read of the listing takes:
  `targets::ready`, the Class level bar (`class.rs`),
  loyalty (`costs/loyalty.rs`) and the cast listing's sorcery test
  (`control/cast.rs`, `cast/origin.rs`).
  `Timing` has two values, `Instant` and `Sorcery` (`gx_prog::spell::Timing`).
- **The combat bit** (memo only): whether the turn is in the combat phase with an attacker
  declared.
- **The step** (memo only, flag `STEP_EXACT`): the turn plan's cursor and step number. They are
  compared only when the fill met something that reads the step: an activation condition, a turn
  bound on a cast, or a permit to cast from exile.

The three facets left out are what moves when nobody acts
(`docs/hld/spec/events.toml`):

- `StepBegin` writes `TURN` and `TURN_PLAN`, `StepEnd` writes `TURN`,
  `PriorityTo` writes `CONTROL` and `TURN`, and frames and answers write
  `CONTROL`.
- The listing reads the active seat only through the timing bit, and the step through the
  timing bit, the combat bit and `STEP_EXACT`.
  The active seat changes only at `TurnBegin`, which also writes
  `CONTROL_SINCE`, the tallies and `PENDING`, all stamped.
- No view reads `CONTROL` (asserted at
  `crates/gx-state/src/event/emit/derived.rs`).

**Why the key has more than the timing bit.** Some abilities say when they may be activated,
for example only during combat (CR 602.5b), and some casts are allowed only in part of a turn
(CR 601.3). With the timing bit alone, an entry filled in one step would be read in a later
step where the answer differs, and that breaks invariant I8 below (a valid entry equals a
listing from nothing). The added parts follow from I8. The owner decision D-IL1 was written
before they existed and names only the stamp and the timing bit.

So a round in which every seat passes leaves every seat's stamp where it was, and
the next listing of a seat is a hit when its timing bit and combat bit did not flip and, for a
`STEP_EXACT` entry, the step is the same. Every other
facet stays in the stamp until a lane proves the listing does not read it
(tuning, below).

**A dynamic condition the stamp cannot see.** A `ce` build that records a
dynamic static condition of the `OTHER` kind may read anything
(`crates/gx-view/src/derive/dynamic.rs`). While the fresh mask carries
`DYN` with that code, both views are bypassed: no read, no fill. The memo is also bypassed
while a wrong engine is switched on, and both are bypassed under `Env::forage_off`. The known kinds
read `TAPPED`, `CONTROLLER`, `DESIGNATION`, `ZONE`, `PHASING`, `CHARS_BASE`,
`CE` and `LIFE` (`dynamic.rs`), all stamped.

**`mana_potential`: the cached `Supply`.** `try_potential_into`
(`crates/gx-core/src/control/activate/potential.rs`) is the one full
walk every caller shares: the activation listing's `Afford`
(`crates/gx-core/src/control/activate/afford.rs`), the cast listing's
full form (`cast.rs`), special actions, combat checks and payment,
kicker and announce.

- It becomes a read of seat `s`'s entry when the entry's key equals the key
  now, and a walk that stores the `Supply` and the key otherwise.
- The entry also stores whether the walk was exact (no declared limit counted,
  `afford.rs`), since a cached read does not move `env.mana_approx`.
- The walks that leave a source out (a reserved `{T}` source, a lost set, a
  bar) are not cached: they are IL5's `SlotPot` work. The cells-only fast path
  of the cast listing (`cast.rs`) stays as it is.

**`cast_cand`: the listing memo.** `priority::enumerate` lists, in canonical
order, pass, special actions and lands, mana abilities, casts, then other
activations. The memo holds the middle three as action
codes, with a count per segment, and is read in their place:

- **Hit**: the codes are pushed into the sink in order. A sink that stops (an
  `nth` search) stops the read as it would stop the listing.
- **Miss**: the three listings run as today. When the sink keeps every code
  (`Sink::all`, the `fill` path) and the
  three segments fit, the codes are copied from the list just written into the
  seat's memo with the key; an `nth` listing fills nothing.
- **Split second** (CR 702.61a) and an empty stack are functions of `STACK` and
  `chars`, so they are the same under an equal key: what the fill listed under
  split second is what a hit pushes.
- Pass, lands and special actions stay outside: they are cheap and read the
  land count of the turn.
- **A second copy in one listing.** A card's later copy reuses the earlier copy's
  payability answer, but in a program whose restricted mana may pay for one copy
  and not for another: a row that reads the zone, the owner, a commander or a
  keyword that may be given (`Program::mana_tells_copies_apart`), or an effect that
  reaches cards of one zone (CR 106.6, 611.3a). It reuses the target answer too when every target of the spell
  is a player chosen by a filter that reads neither X nor another target (CR
  601.2c): no candidate then depends on the slot cast from
  (`candidates::seats_only`). Any spell with an object target, a mode or a
  division scans again, because an object candidate can be the slot itself. The
  copy answers before the program read: a refused card at once, and a card the
  listing has found to target players only (`Listing::seats_only`) with no read
  at all (`list_help::copy_again`).
- **A program with no casting records.** The casting-record tests (a turn bound,
  a flash-for surcharge, a required cost, the alternative-cost fallback) are
  compiled out of the listing for such a program: the listing is chosen once
  per call by the program's `has_casting` fact (`list_help::list_other`), and
  its per-card test (`cast::castable`) takes a `CASTING` parameter, so a program
  with records lists through its own copy that reads them. In that copy the
  choice is made again per card: a face with no casting records (one read of
  the program's `casting` rows for the face) takes the lean test, so a real
  deck's hand pays the record tests only for the faces that have records.
  Either answers the same.

![Listing memo entry states Empty, Valid and Stale.](img/05-listing-memo-states.svg)

**Fork, rollback, import.** Fork copies `generations` and skips both views'
bytes past the activation sets (`crates/gx-state/src/fork.rs`). So that a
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
| memo per seat: 16-byte header (stamp at 0, flags at 4, step cursor at 5, the mana, cast and activation counts at 6, 8 and 10, step number at 12) and 636 codes | 16 x S / N | 2,560 | 2,560 |
| memo codes per seat at most | (2,560 - 16) / 4 | 636 | 636 |
| `derived` growth | | 0 | 0 |

</details>

The `Supply` entry holds `mana::Supply` as little-endian bytes. The memo's
codes are `legal::code` words. A list of more than 636 such
codes, or one the legal buffer (1,024 codes)
did not hold whole, is not stored: a miss next time, never a stall. The
retired 32-byte `cast_cand` entry, 1,568-byte seat header and 4-byte source entry
records stay in `docs/hld/layouts/` only because the layout lock never drops a
record; their titles say so.

**Tuning, not started.** The stamp holds every facet but three, which is
exact and may miss more than it must: a write the listing never reads (the
random source's position, a known mask, history) still moves the key. IL3's
census and the hit counters (IL10, IL11) say which facets move between a seat's
listings; a facet leaves the stamp only in a lane that shows the listing does not
read it and runs the oracle below. A key per seat (the seat's sources, their
tapped bits and `chars` generations, so another seat's tap does not invalidate it)
is the next step if the counters show `Supply` misses whose seat's own sources did
not move.

IL3, a census taken before the memo was built, expected that the stamp could not hit the
listing at all. The built memo does hit. Callgrind counts, before and after:
`legal@4` 1,956 to 709 (measured at `95d23b075b`, #6703);
`real_cmdr_game@4` 16,690.9 to 15,958.2 (measured at `95d23b075b`, #6703). The
[proposed revision](#proposed-revision-incremental-listing) below would keep each seat's list
and re-test only what each event could change. It is not started and waits for the owner.

**The oracle.** Invariant I8 for these two views: an entry the key calls valid
equals a listing from nothing.

- Built: `crates/gx-core/tests/mana_cast_memo_parity.rs` compares both views with a fresh
  listing on invented boards: the supply kinds, sorcery timing, combat windows, upkeep
  abilities, leaving combat, an `nth` listing, a reused fork buffer and rollback.
- Not built: a check of every hit in debug builds, where the three listings run again with the
  memo off and the codes must be equal, and every cached `Supply` read is compared with a
  fresh walk.
- Not built: `crates/gx-bench/tests/listing_memo_oracle.rs` (IL11) plays the two four-seat
  Commander games of `policy_cost::verify` (a heuristic and a random one) and
  the Commander search sims, which fork and roll back, with the all-seat switch on:
  at every priority pose, every seat whose entries the key calls valid is listed
  again from nothing and compared, so a stale entry fails at the pose after the
  write that made it stale, not only when it is read.
- The game hashes of `crates/gx-bench/tests/activation_listing.rs` stay equal
  before and after each lane: the same list at every decision under both
  policies.

**Expected saving per decision** (written before the build; #6703 has the measured rows). A hit saves the cast and activation listings;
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

**The lanes** (IL7 to IL10 landed as #6703; IL11 is not built): IL7 the layout records, IL8 the
regions, the key and fork, IL9 the cached `Supply`, IL10 the memo, IL11 the
oracle over the Commander games. IL9 waits for IL1, IL4 and IL5, which edit
`afford.rs` and `potential.rs`; none of them edits a file IL1, IL2 or IL3 edits
before those land.

#### Proposed revision: incremental listing

**Status: a proposal, not started, waiting for the owner; not the design of record.** It was
written before the listing memo was built, so its case has to be measured again against the
memo. Until the owner approves it, the listing memo above (D-IL1's key, "`cast_cand`:
the listing memo", its byte rows and its half of the fork paragraph) stands and
nothing here is built. On approval this replaces them and IL10's scope.

**The idea.** Each seat keeps its priority list between its decisions as
entries, one per thing it might do (play this land, cast this face, activate
this ability), each holding the answers to the tests that decide it. Every
event leaves a short change record saying what it could have affected. At the
seat's next listing only the entries those records name are tested again; the
rest stand. Drawing a land adds that card's entries and tests nothing else.
Playing it removes them, adds the land's mana ability, and re-tests only
whether each entry can be paid, so a spell the new land pays for appears then,
not before.

![Incremental listing: re-test only entries the change records name, then apply the timing gate.](img/05-incremental-listing.svg)

**What an entry holds.** Its action code, and an answer to each of four tests,
each one of untested, no or yes:

- **own**: what the seat's own state decides: the legend rule (CR 205.4e), a
  turn bound, the Class level, `{T}` (untapped, not summoning sick, not
  prohibited), the other costs (counters, life, sacrifices, loyalty once a
  turn);
- **targets**: some legal choice exists for every target (CR 601.2c, 602.2b);
- **pay**: the seat's potential pays the total cost (CR 601.2f, 601.2g);
- **flash**: for a sorcery-speed card, whether a permanent of the seat grants
  it flash (CR 702.8a).

It also holds what selects it for a re-test: whether it needs sorcery speed or
a land drop, whether its own test reads the seat's other permanents (the legend
rule, convoke, sacrifice costs), whether its cost depends on its targets, and
the union of its targets' zones, types and player bit, read from the program's
`Target` specs (`crates/gx-prog/src/spell.rs`).

An entry is listed when every answer is yes (flash counts only when the
timing gate is closed) and its gates are open. An untested answer is tested
only when every other answer is yes and the gates are open, so a closed gate
costs no target or payment work.

**Change records.** `emit` appends one to a short shared ring after it folds an
event that a listing can read, and `chars` appends one for each slot whose
entry it changed (beside `set_chars_moved`,
`crates/gx-view/src/chars/commit.rs`). Each seat remembers how far into
the ring its last listing read. There are six kinds:

<details>
<summary>Full numbers: the six kinds of change record, 6 rows</summary>

| Record | Says | The seat's next listing |
|---|---|---|
| **card** (slot) | a card entered, left or changed in a zone a seat plays or casts from: its hand, the command zone, an adventure in exile, a zone a cast permission names | drops that card's entries and adds them again, every answer untested |
| **source** (slot, seat) | a permanent entered, left, tapped, untapped or changed | drops that permanent's ability entries and adds them again; re-tests own for the seat's entries that read its other permanents |
| **mana** (seat) | the seat's mana may have moved: a source tapped, untapped, entered or left, its pool changed | re-tests pay for every entry of the seat, from one walk of its potential |
| **target** (zone, types) | an object in that zone, with any of those types, entered, left or changed in a fact the program's target filters read; zone 0 is the seats | re-tests targets (and pay, where the cost depends on targets) for every entry, of any seat, whose targets can name it |
| **seat** (seat) | the seat's record moved: life, counters, commander tax | re-tests own and pay for the seat's entries |
| **rebuild** (seat, or every seat) | anything not classified, or too wide to track | lists that seat from nothing, as today |

</details>

Timing has no record. The timing gate is read at every listing: the active
seat, the step, an empty stack and the land drops left (CR 307.5, 305.2), and
split second (CR 702.61a), which closes the cast and activation entries as a
group. A step change re-tests nothing.

**Which event leaves which record.** Records go by the event's kind, its
zones before and after, and the facets it writes. A kind writing only facets
no listing reads (the read audit below) leaves none.

<details>
<summary>Full numbers: change records by event kind, 12 rows</summary>

| Events | Records |
|---|---|
| `PriorityTo`, `StepBegin`, `StepEnd`, frames, decisions, `MarkOpen`, `MarkClose`, `Chance`, `Reveal`, `LookAt`, `Conceal`, `AddTurn`, `AddStep`, `SkipNext`, `DropTurn`, `PendingLki`, `TargetLki`, `SaveLine`, `EmptyBatch`, `Act`, `Tally`, `DamageDealt`, `SbaChecked`, `TailOwed` | none |
| `Draw`; a `ZoneMove` into or out of a hand or the command zone; a `ZoneMove` into or out of a graveyard or exile while the program has cast permissions or adventures | card; target for a public zone a target can name |
| `ZoneMove`, `PhaseOut`, `PhaseIn` into or out of the battlefield (a land played, a creature dying) | source, mana (its controller), target (battlefield) |
| `PushSpell`, `PushAbility`, `PopStack`, `CopyStack`, `TriggerPut` | card when the object came from a hand or the command zone; target (stack); as `ZoneMove` for where a resolved object goes |
| `Tap`, `Untap` | source, mana (its controller); target (battlefield) only when the program's target filters read `TAPPED` |
| `DeclareAttacker`, `DeclareBlocker`, `RemoveFromCombat`, `ReselectAttack`, `CombatSnap` | target (battlefield) only when the program's target filters read `COMBAT` |
| `AddCounters`, `RemoveCounters`, `Attach`, `Unattach`, `Designate`, `Undesignate`, `TurnFaceUp`, `TurnFaceDown`, `SetFace`; `MarkDamage`, `ClearDamage`, `DeathtouchSeen` when the filters read them | on an object: source, and target for its zone; on a seat: seat, and target (seats) |
| `AddMana`, `SpendMana`, `EmptyPool` | mana |
| `GainLife`, `LoseLife`, `CastCommitted` | seat; target (seats) for life |
| `LinkSet`, `LinkClear` | source for a loyalty activation link (CR 606.3); rebuild of the named seat for a cast permission (CR 601.3); rebuild of every seat for a chosen value a cost modifier reads |
| `TurnBegin`, `GameSetup`, `Restart`, `SeatLeaves`, `GameOver`, `ControlChange`, `Shuffle` of a hand, `CeAdd`, `CeEnd`, the shield and delayed kinds, the reserved kinds (`OwnerChange` to `MarkerDrop`); rollback | rebuild of every seat (`ControlChange`: its two seats) |
| a `chars` entry that changed | as the zone it is in: source and target on the battlefield, card in a hand; rebuild of every seat when the slot is a cost modifier's, a player rule's or a tap prohibition's source |

</details>

A program with mana triggers rebuilds a seat on any of its mana records: its
potential reads other permanents' triggers (`potential/manatrig.rs`). The
records above are a first cut: each "rebuild" can become narrower in a lane
that shows by the oracle that it is exact.

**The owner's example, step by step.**

1. The seat draws a land: one card record. Its next listing adds the land play
   and any cast faces for that card; nothing else is tested. The land play is
   listed when the timing gate is open and a land drop is left.
2. It plays the land: a card record (the land left its hand), a source record
   and a mana record. The listing drops the land's entries, adds its mana
   ability, and re-tests pay for the seat's entries, from one walk of the
   potential. A spell the new land pays for is listed now.
3. Another seat passes: no record. The list stands, with no test run.
4. The step changes to combat: no record. The timing gate closes the
   sorcery-speed entries as a group.

**Order.** A fresh listing posts pass, then land plays and special actions,
mana abilities, casts, and other activations, each ascending by code
(`crates/gx-core/src/control/priority.rs`). The class sits in the
code's top byte, in that order (`SPECIAL` 0x10, `MANA` 0x20, `CAST` 0x30,
`ACTIVATE` 0x40; `crates/gx-core/src/legal.rs`, `254-256`), and every
operand starts with the slot (`activate.rs`, `land.rs`,
`cast/list_help.rs`). So the entries are kept sorted by code; an added
entry goes in at its place, and posting walks them in order. Face-up special
actions, and land plays while any face-down permanent is out, are listed fresh
as today (`priority.rs`) and merged by code.

**Where it lives.** In `cast_cand`, in place of the listing memo that is there now
(the region sizes are pinned by
`crates/gx-state/tests/memo_records.rs`). The memo record is retired.

<details>
<summary>Full numbers: the `cast_cand` bytes, 7 rows</summary>

| Part | Bytes | Four seats | Eight seats |
|---|---|---:|---:|
| `cast_cand` region (01 ledger) | 32 x S/2 | 10,240 | 20,480 |
| change ring: 16-byte header, 192 records of 4 bytes | 784 | 784 | 784 |
| per seat: 16-byte header, 195 entries of 12 bytes | 2,356, padded to 2,360 | 9,440 | 18,880 |
| entries per seat at most | | 195 | 195 |
| left reserved | rest | 16 | 816 |
| `mana_potential` bytes used | | 0 | 0 |
| `derived` growth | | 0 | 0 |

</details>

A seat with more than 195 entries, or whose last read is more than 192 records
behind the ring, lists from nothing (counted, never a stall). The census below
measures the largest entry count; a Commander seat is INFERRED to need about 70
(15 lands, 15 other permanents with up to three abilities, eight hand cards).

The layout files have no "proposed" marker and the lock never drops a record,
so `docs/hld/layouts/` is unchanged until approval. On approval the lane adds
these records, retitles `05-listing-memo` as retired and runs
`tools/spike/freeze_check.py --write`:

```toml
[record]
name = "05-listing-ring"
title = "Listing change ring: 784 bytes at the start of cast_cand; a 16-byte header and 192 change records"
size = 784
offsets = true
fields = [
  { name = "head", bytes = 4, type = "u32", kind = "dirty", note = "records appended since the epoch began; the next goes at head mod 192" },
  { name = "reserve", bytes = 12, kind = "reserve" },
  { name = "records", bytes = 768, type = "u32 x 192", kind = "dirty", note = "kind (card, source, mana, target, seat, rebuild) in bits 24-31; then a slot and a seat, a seat, or a zone code and type bits" },
]

[record]
name = "05-listing-seat"
title = "One seat's incremental listing: 2,360 bytes in cast_cand after the change ring; a 16-byte header and 195 entries"
size = 2360
offsets = true
fields = [
  { name = "read", bytes = 4, type = "u32", kind = "dirty", note = "the ring head at the seat's last listing" },
  { name = "flags", bytes = 1, type = "u8 bits", kind = "index", note = "bit 0 valid; bit 1 the last listing overflowed" },
  { name = "reserve", bytes = 1, kind = "reserve" },
  { name = "n", bytes = 2, type = "u16", kind = "index", note = "entries held" },
  { name = "reserve", bytes = 8, kind = "reserve" },
  { name = "entries", bytes = 2340, type = "listing entry x 195", kind = "index", note = "sorted by code" },
  { name = "reserve", bytes = 4, kind = "reserve" },
]

[record]
name = "05-listing-entry"
title = "A listing entry: 12 bytes"
size = 12
offsets = true
fields = [
  { name = "code", bytes = 4, type = "u32", kind = "index", note = "the action code (legal::code)" },
  { name = "answers", bytes = 1, type = "u2 x 4", kind = "index", note = "own, targets, pay, flash: 0 untested, 1 no, 2 yes" },
  { name = "gates", bytes = 1, type = "u8 bits", kind = "index", note = "sorcery speed, land play, own test reads other permanents, cost depends on targets, targets a seat" },
  { name = "zones", bytes = 1, type = "u8", kind = "index", note = "union of its targets' zone codes (spell::Target::zones)" },
  { name = "reserve", bytes = 1, kind = "reserve" },
  { name = "types", bytes = 2, type = "u16", kind = "index", note = "union of its targets' type bits; all ones for a target of any type" },
  { name = "reserve", bytes = 2, kind = "reserve" },
]
```

**Fork, rollback, import.**

- **Fork** copies the ring and each seat's used bytes (header and `n` entries),
  so a search child goes on listing incrementally. The alternative is to clear
  each seat's valid bit, so that the child's first listing of each seat is a
  rebuild (decision 3).
- **Rollback** appends a rebuild of every seat. Narrowing it to records for the
  slots the journal restores is a later step (decision 4).
- **Blob import** zeroes `derived` (12, import row): no seat is valid, and every
  first listing is a rebuild.

**The read audit.** Every fact the listing reads, and the record that re-tests
it, traced at f44d59f4d (the cited lines were re-checked on 1a206676c's tree).

<details>
<summary>Full numbers: the read audit, 22 rows</summary>

| # | Read | Where (`crates/gx-core/src/control/`) | Facts | Re-tested by |
|---|---|---|---|---|
| 1 | the `sba_cand` closure | `priority.rs` | `ce`, `chars`, `sba_cand` with the activation sets | pulled at every listing, as today; `chars` changes leave records |
| 2 | the seat with priority | `priority.rs`, `624` | header `HOLDER` | one list per seat |
| 3 | empty stack, split second | `priority.rs`, `625-628` | the stack; each stack object's card, face and `base`; live `ce` records; `chars` keywords (CR 702.61a) | the timing gate, every listing |
| 4 | any mana or other ability | `priority.rs` | the seat's activation sets; the program | source |
| 5 | cast permissions | `cast/list_help.rs`, `cast/origin.rs`, `cast/origin/turn_permit.rs` | program flags; `PLAY_PERMIT` and `TURN_RULE` rows naming the seat; its graveyard; exile (CR 601.3) | card; rebuild for the permission |
| 6 | the cards walked | `cast/list_help.rs` | the seat's hand, its commanders in the command zone (CR 903.8), its cards on an adventure in exile (CR 716.3d) | card |
| 7 | turn bound | `cast.rs`, `cast/turn_bound.rs` | the seat's `turns_taken` (CR 601.3) | rebuild at `TurnBegin` |
| 8 | legendary spell | `cast.rs`, `cast/legend.rs` | the seat's legendary creatures and planeswalkers (CR 205.4e) | source (own, other permanents) |
| 9 | sorcery timing, flash grants | `cast.rs`, `cast/flash.rs`, `player_rules.rs` | active seat, step, stack (CR 307.5); the seat's permanents' player rules (CR 702.8a) | the timing gate; rebuild for a player rule's source |
| 9a | "can't cast" rules | `cast/ban.rs`, `player_rules.rs` | every seat's permanents' `CANT_CAST` rows and the spell's types, colours and mana value (CR 101.2, 601.3), and the X that make a mana value (601.3a), only when `Program::rare` has `CAST_BAN` | none: a program with such a card filters the finished listing |
| 10 | targets | `cast.rs`, `../target.rs`, `crates/gx-prog/src/filter.rs` | candidates' zone, incarnation, phasing, controller, `chars`; each filter's reads; the live seats; hexproof player rules (CR 601.2c, 115.1) | target; rebuild at `SeatLeaves` and for a player rule's source |
| 11 | cost modifiers | `cast.rs`, `cast/costmods.rs` | battlefield statics: phasing, card and face, Class level, `chars` controller and `LOST_ALL`, counters, chosen values (CR 601.2f) | rebuild of every seat for a modifier's source |
| 12 | potential and pool | `cast.rs`, `activate/potential.rs`, `activate/potential/manatrig.rs` | the seat's mana sources and pool; its mana-trigger rows (CR 601.2g, 605.1b) | mana; rebuild with mana triggers |
| 13 | tap prohibitions | `activate/costs/tap.rs` | `repl_index` rows that keep the seat's permanent untapped (CR 614.17c) | rebuild for a prohibition's source |
| 14 | commander tax, convoke | `cast.rs` | the seat's commander part; its untapped creatures and their colours (CR 903.8, 702.51a) | seat; mana (a tap) |
| 15 | activators walked | `activate/listing.rs`, `activate/walk.rs` | the seat's activation sets; each member's zone and status | source |
| 16 | abilities decoded | `activate.rs`, `activate/listing.rs` | granted abilities and `LOST_ALL` in `chars` | source (from `chars`) |
| 17 | Class level, colour identity | `activate.rs` | the source's `ctl_base`; the seat's commander identity | source |
| 18 | ability timing and targets | `activate.rs`, `activate/targets.rs` | as rows 9 and 10 (CR 602.5d) | as rows 9 and 10 |
| 19 | `{T}` | `activate.rs`, `activate/pay.rs` | the source's tapped and summoning-sick bits; `chars` creature and haste (CR 302.6) | source; rebuild at `TurnBegin` |
| 20 | other costs | `activate.rs`, `activate/costs/requires.rs`, `activate/costs/loyalty.rs`, `107-111` | the seat's permanents, counters, life and starting life; loyalty's once-a-turn link and the turn number (CR 606.3) | source; seat; rebuild at `TurnBegin` |
| 21 | affordability | `activate.rs` | as rows 12 and 13 | as rows 12 and 13 |
| 22 | hand abilities | `activate/listing.rs`, `activate/hand.rs` | the seat's hand | card |

</details>

What no listing reads, so no record is needed:

- Another seat's hand or library: permissions walk only the seat's own
  graveyard and exile (row 5), and targets are public objects and seats
  (row 10).
- Another seat's record, but for the header's `left` byte
  (`crates/gx-core/src/control/mod.rs`, moved only by `SeatLeaves`) and
  its permanents' player rules.
- An object's `DAMAGE`, `DEATHTOUCHED`, `TIMESTAMP`, `CONTROL_SINCE`, `HISTORY`
  and `PILE`, except through a target filter that reads them.
- `TURN`, `TURN_PLAN` and `CONTROL` but through the timing gate; `RNG`,
  `PENDING`, `LKI` and `KNOWN` at all: no view reads them
  (`crates/gx-state/src/event/emit/derived/reads.rs`) and no listing
  module names their fields (searched at f44d59f4d). The oracle holds this.

**The filter read-set gap (issue #2235), fixed.** Target records for `TAPPED`,
`COMBAT` and damage changes go out only when the program's target filters read
those facets, so the records rest on the filters' read-sets.
`Filter::with_reads` (`crates/gx-prog/src/filter.rs`) added no facet for two
atoms; it now adds, to `self_reads`:

- `COMMANDER` (CR 903.3, 903.3a): `DESIGNATION | CHARS_BASE`. The commander
  marker is the slot's `cmdr` byte, which `verify::slot_facets` books as
  `DESIGNATION` (a `Designate` write), and the token and copy status bits are
  `CHARS_BASE` (`verify.rs`, `STATUS_FACETS`). An earlier draft of this
  section said `ZONE | CHARS_BASE`; the facet tables say otherwise.
- `ATTACKING_SEAT` (CR 508.1b): `COMBAT`, the facet `DeclareAttacker`,
  `RemoveFromCombat`, `ReselectAttack` and `CombatSnap` write.

`crates/gx-prog/tests/declared_atom.rs` pins both read-sets. The one consumer
of `self_reads` today is `ce::delta::status_scoped`, so a static whose filter
tests the attacked seat now sets `STATUS_SCOPE`.

**A static sees the attacked seat.** The layer walk's `Facts` carry the
combat header and the combatant rows, and a static's program filter that tests
the attacked seat (`Filter::reads_defender`) fills the candidate's defender
from the attacker's row (`gx-view::chars::attacked`, CR 508.1b): a seat target
answers a player, a planeswalker or battle target answers none. So "creatures
attacking you get -1/-0" (`static pump -1/+0 creatures where attacking-you` in
the scenario DSL) applies after the declaration and the read-set fix above
re-walks it when combat moves (CR 611.3a). Scenario
`a-static-reaches-only-creatures-attacking-you`, engine point
`StaticAttackedSeatUnseen`. The declared-defender high nibble
(`ATTACKED_CONTROLLER_THIS_COMBAT`) stays unfilled in the walk.

**Exactness.** A test's answer is a function of the facts its read-audit row
lists. Every write to such a fact leaves a record that re-tests that answer
(the two tables above), or is read live at every listing (the timing gate).
The order is the code order a fresh listing uses. What no record covers is in
"what no listing reads", and the oracle holds it:

- **Every listing, in debug builds and tests**: the seat is listed again from
  nothing with the entries off, into a local buffer, and the two lists must be
  equal code for code. `listing_memo_oracle` (IL11, planned) runs this at every priority
  pose of the two Commander games and the search sims, which fork and roll back.
- **Registered mutants**, one per record kind, each caught by that check: no
  card record on `Draw`; no mana record on `Tap`; no source record on a
  loyalty `LinkSet`; no target record when a creature enters the battlefield;
  no record from `chars`; no seat record on `CastCommitted`; the timing gate
  ignoring split second; an entry added at the end, not at its place.
- **A record table test** in `gx-state` gives every kind in
  `docs/hld/spec/events.toml` a row equal to the table above; a new kind fails
  it until classified.

The listing's report counter `env.mana_approx`
(`crates/gx-core/src/control/env.rs`) counts only the potential walks
the listing actually makes, so it reads lower than a listing from nothing.
`activate/costs/lost.rs` already accepts this for a report counter that
no hash or decision reads (decision 2).

**The census.** `listing_reuse_census`
(`crates/gx-bench/tests/activation_listing.rs`) gains, for the heuristic and
random games and the bench rows `policy_heuristic`, `search_sim_cmdr_d32_fork`
and `real_cmdr_game@4`: per decision, the answers re-tested by kind (own,
targets, pay) against the answers a fresh listing tests; the rebuilds by cause
(rebuild record, overflow, ring overrun, fork, rollback); and the largest entry
count a seat held.

**Expected gain, INFERRED.** The listing is 24.4% of a decision's instructions
(round-2 perf pass, Callgrind, measured at `977914509` on branch
`perf/stack-2`, not on main, not re-measured here: 16,937 instructions a
decision; the cast listing 15.11%, the activation listing 9.27%). In the
heuristic game about 40 listings a turn are INFERRED to split like this:

<details>
<summary>Full numbers: listings a turn by what they re-test, heuristic game, 6 rows (INFERRED)</summary>

| Listing | Share of listings | Work against a fresh listing |
|---|---:|---:|
| rebuild (`TurnBegin` for every seat, rebuild records) | 12% | 100% |
| pay re-tests (a land, a cast, a tap) | 25% | 35% |
| target re-tests (an object enters, leaves or changes) | 25% | 15% |
| card added (a draw) | 5% | 10% |
| nothing re-tested (others passed, a step changed) | 33% | 0% |
| weighted | | about 25% |

</details>

Re-tests then cost about 25% of today's listing, and reading the ring and
walking the entries to post them about 2% to 3% of a decision. That makes the
saving about 15% of a decision, between 12% and 17%, all INFERRED. In search,
rollback rebuilds every seat until decision 4's narrowing, so the gain there is
smaller. `emit` pays a kind test per event and about 5 to 10 instructions per
record appended.

**The earlier draft's per-seat counters are dropped.** They answered "did
anything this seat reads change"; the change records answer "what changed",
which a listing needs to re-test only that. A rebuild record does the
counters' remaining job, so the 48-byte record they needed in `mana_potential`
is not proposed.

**Lanes.**

- **IL8a** the read-set fix (#2235) and an atom test: done (12-05). The
  scenario waits on the defender TODO above.
- **IL8b** the records and lock lines, the ring, `emit`'s and `chars`'s
  appends, the record table test, and the census columns, with the listing
  still fresh: the census counts what the records would re-test.
- The owner's go or no-go on the census (decision 5).
- **IL10** the entries: add, drop, re-test and post, the fork copy.
- **IL11** the every-listing check, `listing_memo_oracle` and the mutants.

**Where the lanes stand (12-05).** The perf program wound down with IL8a
landed and the rest open. What a later lane picks up:

- **TODO IL8b**, then the census. The uplift above (12% to 17% of a heuristic
  Commander decision, less in search until rollback narrows) is still
  INFERRED; the census is what turns it into a number, and decision 5's bar
  gates IL10 on it.
- **TODO: kinds the record table does not name.** `TriggerPend`, `StackWord`,
  `GroupLki`, `SourceLki`, `LibraryOrder`, `LibraryRandomBottom`, and
  `Shuffle` of a library. Proposed: `StackWord` leaves target (stack); the
  rest leave none (they write the library, pending rows or images no
  listing reads). The record table test makes each one a decision.
- **TODO: what `emit` cannot know.** `emit` (`gx-state`) has no program and
  no `chars`, so it cannot tell whether the program's filters read `TAPPED`
  or `COMBAT`, whether a link is a loyalty link, or which types an object has.
  Proposed: `emit` appends the superset with a record kind per cause (target
  on a tap, on combat, on damage) and the zone's one-hot code, and the
  listing drops the kinds its program does not read; `chars`' appends carry
  the types.
- **TODO IL10, IL11** as listed.


**Owner decisions.**

1. Adopt the incremental listing in place of D-IL1's listing memo.
2. Let `env.mana_approx` count only the potential walks made, as above.
3. Fork copies the lists (proposed: search keeps its gain) or clears them.
4. Rollback rebuilds every seat in the first version; narrowing it to the
   restored slots is a later lane.
5. The bar the census must clear before IL10. Proposed: re-tested answers at
   most half of a fresh listing's on the heuristic game.
6. Whether the cached `Supply` (IL9) is kept per seat until that seat's next
   mana record: the pay re-tests read it.

**Additive or not.** The bytes are: the records are carved from `cast_cand`,
whose region the listing memo holds now; `derived`, the store, the event kinds and the
facets do not change. That is the reserve-byte class the owner pre-approved on
2026-11-29, to be listed at the wave's end. The layout files stay protected,
so that pull request still needs `owner-ok`. The design is not: it replaces
the D-IL1 memo, adds record appends to `emit` and `chars`, and the read-set fix
changes `self_reads` for two atoms. Decision 1 is the owner's.

**Proposed glossary rows** (added on approval):

| Term | Definition | Not | Owner |
|---|---|---|---|
| **listing entry** | One thing a seat might do at priority (play a land, cast a face, activate an ability), kept in `cast_cand` with its action code and its own, targets, pay and flash answers, each untested, no or yes. | a legal action code; the retired 32-byte `cast_cand` entry | 05 |
| **change record** | A 4-byte note `emit` or `chars` appends to the listing change ring: what an event could have affected (a card, a source, a seat's mana, a target zone, a seat, or everything), so a seat's next listing re-tests only those entries. | the journal (03); a dirty bit | 05 |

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
- A question of an announcement with no answer is never asked
  (`control::no_answer`): the one place every question passes takes the cast
  or activation back (601.2, 602.2, 734.1), removes the trigger (603.3c,
  603.3d) or keeps a copy's target (707.10c). It is a net, not a way to
  list: the monitors note each time it holds (`R-OFF-4`, clause 3), and the
  corpus and the seeded boards fail on it.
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
| Coupled sources (filter, life, chosen sacrifice) | 601.2g | left out of the potential; `mana_approx` counts it; a cast needing one may go unlisted, never paid wrongly |
| Mana of an undefined type | 106.5 | `AddMana` with an empty type adds nothing |
| Spell whose cost is unpayable | 118.6 | not listed unless an alternative cost applies |
| Target became illegal between 601.2c and 601.2e | 601.2e | stage 4 rechecks; rollback |
| A spell cast during resolution cannot begin or cannot complete | 608.2g, 601.2c, 734 | cannot begin: no `Cast` frame is pushed and the op does not ask again (`CAST` goes on to its next candidate, `HIDDEN` ends with the card in exile, still face down); cannot complete: rollback to its own mark; the `CAST` op clears the card from its candidates and offers the rest |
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

![gorge status by CR group for casting and resolving; linked abilities are the weakest group.](img/05-gorge-ids-followed.svg)

Linked abilities (607) are gorge's weakest group: 4 of 23 ids follow.

How each engine decides that a spell is affordable:

| Engine | Method | Simulates payment? | Exact? |
|---|---|---|---|
| gaussian | one exact matching over the seat's cached supply, coupled sources (filters, life, chosen sacrifice) left out of the potential, counted in `mana_approx` | no | exact over what it counts; a cast needing a coupled source may go unlisted, never paid wrongly |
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
