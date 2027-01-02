# Continuous effects and layers

`chars` is refreshed, never rebuilt: only the re-derive set is walked through the CR 613 layers (dependency order for layers 2, 4, 5, 6 and 7; see [Approximations](#approximations)). A transition that writes nothing a layer reads costs one AND.

`chars` is never rebuilt from nothing during play. `chars` has one entry per
slot and a signature for every slot (D9). `derive` is pull-based (D4): a read of
`chars` while its inputs are dirty refreshes first, in dependency order `ce`,
then `chars`, then the indexes.

The refresh runs the CR 613 layer walk only over a **re-derive set**: the
objects whose layer inputs were written, closed under the `ce` entries that
reach them, and re-walked until the set stops growing. A transition that writes
no facet any `ce` entry or layer reads costs one 64-bit AND. The target design
builds the dependency graph of CR 613.8 per layer from a compile-time candidate
test (write-set of one effect meets read-set of another), confirmed by trial
application, and re-checked after each application only for candidate pairs;
until that graph is built, each layer applies in CDA-then-timestamp order
(CR 613.3, 613.7; see [Approximations](#approximations)).
Terms: [glossary](../glossary.md).

## Rules designed here

| CR | Designed here | Rules doc |
|---|---|---|
| 604 (all) | static abilities as `ce` entries, CDAs, the zones a static functions in, no LKI for statics | [604-static-abilities](../rules/604-static-abilities.md) |
| 611 (all) | effects from resolution (store `CeRecord`) and from statics (`ce` view), durations, locked affected sets | [611-612-continuous-and-text](../rules/611-612-continuous-and-text.md) |
| 612 (all) | text maps in layer 3, text slots in routines and filters | [611-612-continuous-and-text](../rules/611-612-continuous-and-text.md) |
| 613 (all) | the layer walk, sublayers, timestamps, dependencies, player and rules effects | [613-layers](../rules/613-layers.md) |
| 707 to 732 (layer 1 inputs) | face state and copy effects feed sublayers 1a and 1b | [11-copy-faces](11-copy-faces.md) |

## HLD

### Context

![Where derive sits: program parts and the store feed gx-view::derive, which writes ce entries, chars and the spill pool](img/06-layers-context.svg)

The store holds only canonical rules state: objects with their face state,
timestamps and the store's `CONTROLLER`, `CeRecord`s and locked sets (D1).
`ce`, `chars`, the spill pool, generations and dirty bits live in `derived`
(D1); the walk's working copies live in the caller's per-thread `Scratch` (D2),
dead between refreshes and never forked. A game is {program, store, derived}:
fork copies both buffers, undo restores the store and sets dirty the facets of
the undone events, and `verify` rebuilds `derived` from the store.

The hard part is that `chars` feeds `ce`: a static exists only if its ability
survives layer 6, and an effect's affected set reads characteristics that
earlier layers produced. Both are resolved inside one walk, not by a refresh
order between two views.

### Flow

![How one chars entry is read: dirty test, status-only shortcut, refresh ce, walk, diff, grow loop, commit](img/06-layers-chars-flow.svg)

A read finds the slot's inputs dirty when `emit` set a layer-input facet since
the last refresh. Status facets (tapped, attacking, token, phased out) only copy
into the signature unless a `ce` filter reads them. Otherwise `ce` refreshes
first (new statics become entries), R is seeded with the dirty objects and the
members of changed entries, and the walk repeats until R stops growing. Several
events in one frame step share one walk because nothing refreshes until a read.

### Decisions

<details>
<summary>Full numbers: decisions, 12 rows</summary>

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Unit of recomputation | re-derive set R, closed under `ce` reach, walked layer by layer | full rebuild on every check (Forge, XMage); per-object on-demand walk with epoch caches (gorge) | CR 613.1 is a function of the whole board, but most transitions touch one or two objects; a set walk keeps the board-level order (613.8) and touches only R |
| Where effects live | resolution effects as `CeRecord` in the store; static effects only in the `ce` view | both in the store | 611.3a: a static's effect is a function of the board, so storing it would duplicate state and invite drift; 611.2c makes resolution effects state |
| Walk direction | layer-major (all of R at sublayer 1a, then 1b, ...) | object-major (each object through all layers) | 613.8 dependency and 613.6 "started" are properties of an effect across all objects in one layer; object-major walks (gorge) can order one effect pair differently per object |
| Dependency detection | compile-time candidate mask, confirmed by trial application on the layer's input values | declared dependency tags per effect class (XMage); trial application of every pair (Forge); static kind-vs-filter predicate only (phase.rs) | 613.8a needs an actual change, which only a trial shows; the mask keeps the trial off the common path where no pair can interact |
| 613.8c re-evaluation | after each application, re-test only candidate pairs among the remaining effects | rebuild the graph after each pick (Forge); fix the graph once (phase.rs, most buckets) | exact, and candidate pairs are rare |
| Dependency loops | strongly connected components; edges inside a component are dropped, its members keep timestamp order and still wait on outside providers | remove every simple cycle's edges (Forge) | 613.8b; Tarjan is linear in edges and needs no allocation with fixed arrays |
| Layer 1 inputs | face state in the store (face index, face-down profile, merge pile) plus copy effects; see [11-copy-faces](11-copy-faces.md) | card-state objects swapped in place (Forge, gorge) | one walk owns every characteristic, so copy and face changes are ordinary inputs with timestamps |
| Text changes | compile tags every replaceable word in routines and filters as a **text slot**; layer 3 yields a small text map per object | rewrite the text and recompile | 612.2 changes words used in a rules role; a text slot is exactly such a word, and swapping operands needs no compiler at run time |
| Durations | `CeRecord.dur_kind`; turn and step frames emit `CeEnd`; each batch of `act` ends "for as long as" effects | prune inside the layer pass (phase.rs); a watch inside `emit` | the view stays a pure function of the store; ending an effect is a mutation (611.2b); `emit` never probes (D4), so the watch belongs to `act` |
| `chars` coverage | one 56-byte entry per slot and a signature for every slot, with a spill pool for long lists | entries only for objects an effect reaches (a "trivial object" cap) | D9: the signature carries zone, controller and status bits no face table holds, and a cap turns a large token board into a stall |
| Scratch | the walk's working copies in the per-thread `Scratch` | in `derived` | D2: dead between refreshes, so forking it is waste |
| Simultaneous timestamps | APNAP, then each player's chosen order as a decision recorded in the blob | a fixed default | D15: 613.7m leaves the order to players |

</details>

## LLD

### Data

![How the layer records relate: CeRecord, LockedSet, CeEntry, MemberSet, ChEntry, ChSpill](img/06-layers-records.svg)

Store records (canonical, D1):

![CeRecord, 28 bytes](img/06-ce-record.svg)

![Locked set, 64 bytes at four seats](img/06-locked-set.svg)

A locked set is S/32 u32 words, one bit per slot: 16 words at four seats, 32
at eight. The store holds 16 sets and a free mask ([01](01-store-identity-zones.md#byte-ledger)).

Derived records:

![CeEntry, 32 bytes](img/06-ce-entry.svg)

![ChEntry, 56 bytes](img/06-ch-entry.svg)

![ChSpill, 16 bytes](img/06-ch-spill.svg)

`ChEntry.gen` is a per-slot counter, not a game-wide clock: a reader keeps the
slot's `gen` it last saw and refreshes when the two differ. A counter that would
wrap past 65,535 resets to zero and bumps the `chars` view's u32 epoch in
`derived`; every reader compares (epoch, `gen`), so the pair only goes up within
a game ([D11](00-decisions.md)) and no reader mistakes a wrapped count for an
unchanged slot.

#### Can't have or gain (CR 113.11, "can't have or gain flying")

A static that says "lose [keyword] and can't have or gain [keyword]" is one
layer-6 `RemoveKeywords` part with the bit `gx_prog::cant_have::CANT_HAVE` in
its argument. Its entry sorts by the greatest timestamp (`ce::static_ts`), so it
applies after every grant and every keyword counter of the layer, older or
newer, and no other reader of the layer needs to know of it. In a dependency
order (613.8) it also waits for each effect that gives a keyword it bars; an
effect that reads the keyword waits for it, by the usual trial.

A resolving spell or ability does not create the part of its effect that would
give the keyword to such an object, even if the ban ends before the effect does.
`ADD_EFFECT` asks the entries that bar a keyword as it makes the record: the
record of those objects has bit 7 of its `layer` byte, and its third register
names what it leaves out (`gx_prog::cant_have::code`: one bit for each of the
keywords a card bars, only ever appended to). Objects that can have different
keywords get a record each. `event::emit::record_layer` is the one reader of the
`layer` byte, `ce::entry_part` the one that takes the keywords out. An effect
with nothing left out writes the bytes it always wrote.

The ban itself is not saved or committed: the next walk reads it from the live
entries, and an LKI copy needs only the result.

Store records for last known information (D17): an LKI record copies the
56-byte `chars` entry, and the departing object's spill chain is copied into
the store's own LKI spill pool, so no store record points into `derived`,
which `verify` may renumber. The copied entry's `spill` field then names an
`LkiSpill` id (0 none). Freeing the LKI record (its reference count reaches
zero) returns its chain to the pool's free list.

Copying that chain is not built: no LKI copy holds a spill chain, because
copying it is D-LKI3's question and the derived `chars` spill pool writes only
the granted-trigger lists below (a layer-4 subtype change past the eight inline
cells is a capacity stall, [02](02-ir-program-filters.md#failure-modes)).
An LKI copy therefore keeps all eight inline subtype cells, and it copies neither
pool link: its `spill` field names the store's own pool, and its `granted`
count is zeroed, so a copy never claims a granted chain it does not hold
([facts.rs](../../crates/gx-state/src/facts.rs)).

The pool's first kind is `FACTS` ([D-ARCH1](00-decisions.md)): an object that
leaves with a nonzero facts word ([01](01-store-identity-zones.md#facts-word))
takes one entry holding it — `count` 4, `items` the word's four little-endian
u16 words — and the row's copied `spill` field names it, so a trigger that
resolves after its source left reads the word its source had (CR 608.2h).
Holders of one departed object share its LKI row, so the word is stored once;
a row freed takes its entries with it. The two pools share `ChSpill`'s kind
numbering and name no code in common: `lki_spill_kind::FACTS` is 0 and
`chars_spill_kind::GRANTED_TRIGGER` is 1.

Kind `ATTACHED` (6) keeps what was attached to an object that left (CR 608.2h,
113.7a): the fold that holds a departing source's row reads the host's
`attach_head` chain before the batch moves it, and writes the attached objects'
`ObjRef` words, three an entry, at most two entries (six objects). A host with
more keeps the first six and sets bit 7 of the last entry's `count`: a record
cut short, which no departure stalls on. A host with nothing attached has no
chain and takes no entry. A count of "attached to this" whose source is gone
reads that list, whichever zone its members are in now; a cut-short list is a
pool capacity stall there, never a shortened count.

<a id="granted-abilities"></a>**Granted abilities (CR 113.10, 613.1f).** The
`chars` walk applies a layer-6 `GrantTrigger` part to each of its members and
records the part's routine in walk order; a `RemoveAll` part applied to that
member drops every grant recorded for it so far (113.10b), and a grant applied
after that adds again (113.10c). At the end of the walk the pool is rewritten
canonically, unless every walked slot got the list the pool already holds for
it, when the rewrite would write the same bytes (`granted::lists_kept`): entry 0
is the pool header, its u16 high-water mark (one past the
last used entry) at bytes 0-1; chains follow from entry 1 in ascending slot
order, six routines an entry, routines in walk order; each `ChEntry.spill`
names its chain's head and `ChEntry.granted` counts its routines. A game with
no grant therefore writes nothing — header 0, every link 0, every byte zero —
and the same packing from an incremental walk and from a full rebuild is byte
equal. `trig_index` lists each routine with the granted-to object as its
source, so that object's controller controls the trigger (CR 603.3a). The
`Scratch` table holds the records of the walk alone: a slot outside R keeps
its chain in the pool, and the rewrite moves that chain inside the pool
(chains that move down first, in ascending order, then chains that move up, in
descending order, then the chains of R from the walk's records), so a game's
grants and a walk's are bounded by the pool alone: the table has a word for
each item the pool holds, so a full walk, which records every slot's grants,
fits. Writing the records to the pool in pieces would destroy the committed
lists the walk is compared with. More chain entries than the pool holds is a
counted capacity stall.

A layer-6 `AddKeywords` part that grants protection from a quality a colours
mask cannot hold (CR 702.16a, 613.1f) carries the id of its filter in `arg`
bits 56 to 63 (`Program::granted_protection_filter`) and `PROTECTION_FILTERED`
in the colours byte. The walk records the id in the same chain as the granted
routines, in an entry of its own kind (`chars_spill_kind::GRANTED_PROTECTION`
is 3, one entry for each run of up to six of one kind, in walk order); a static
grant whose quality reads its granter's entry choice (CR 607.2d) either resolves
"from the chosen colour" inline to a WUBRG bit in layer 6 (`PROTECTION_CHOSEN`
without `PROTECTION_FILTERED`) or records `(id, marks)` pairs under
`chars_spill_kind::GRANTED_PROTECTION_CHOSEN` (kind 8). The colour and the player of those
marks share six bits (`choice_code`): the player is the one its granter chose or, for the
quality "each of your opponents", the player whose static or effect it is, whoever controls the permanent
later (CR 702.16k). Every colour that the commanders of a player don't have in their identity (CR 903.4) is resolved the same way to colour bits, those of
the player who controls the granting permanent then, and to nothing for a player with no commander. In "[objects] your opponents control" the "your" is the permanent's controller (CR
109.5) and nothing is recorded. A granted once-each-turn
triggered ability records `(routine, ts13)` pairs under
`chars_spill_kind::GRANTED_ONCE_TRIGGER` (kind 9), so `trig_index` keys each
granted instance by its granting effect's timestamp (CR 113.2c, 602.5c, 613.7). A `RemoveKeywords` part
naming protection drops the ids recorded so far, and a `RemoveAll` part drops
every grant. `chars::protected_from` reads the chain only behind the
`PROTECTION_FILTERED` bit, on its cold path.

The granted list is the card's own: a static's `GrantTrigger` part and an
effect's both name a routine of the card whose routine made them, so a spell
that gives a creature a triggered ability until end of turn (CR 611.2a) lists
it past the card's printed triggers, numbered before the card's static grants.
The effect record holds the part until cleanup (CR 514.2), after which the
walk no longer records the grant.

A granted activated ability (CR 113.10a) rides the same chain: a layer-6
`GrantActivated` part records its routine exactly as `GrantTrigger` does, and
the two are told apart by the program window that serves the routine
(`trigger_by_routine` or `ability_by_routine`), so `trig_index` skips it and
`act_sets` reads it. An object's activated abilities are one index space: the
face's printed ones `0..own`, then its granted ones `own + j` in chain order;
under `LOST_ALL` only the printed bits clear, because the walk already dropped
the grants applied before the removal. A ninth index is a counted
`sba_cand` capacity stall. The card's own row holds a granted ability's row
after its printed ones (`Row::granted_abilities`); `Program::ability` serves
only the printed ones, `ability_by_routine` all of them.

A granted replacement effect (CR 113.10, 614.1a) is a granted static with replacement rows (`GrantedStatic::repl`) and no
layer part; `repl_index` lists the rows with the grantee as their source ([07](07-replacement.md)).

A filter that asks which kinds of ability an object has now ("creatures with no
abilities") joins all of these in `chars::abilities`; the walk reads the grants it
has recorded for the slot, any other site the entry's chain.
"Hexproof from [quality]" given in layer 6 (CR 702.11d) keeps its colour byte or its one card type there too
(`chars_spill_kind::GRANTED_HEXPROOF`); several card types are a part each. A grant to an object that had no "hexproof from" at that
point is marked: what the face prints was lost before, and the grant does not give it back.
The same chain keeps an object's base power and toughness (`chars_spill_kind::BASE_SIZE`)
as layer 7b leaves them, only where they differ from the copied face's and only in a
program with `rare::BASE_SIZE` (CR 208.4b).

"Has all activated abilities of" a set of cards (CR 113.10, 613.1f) is one part,
`GrantActivatedOf`: the cards linked to its source in exile, or cards in
graveyards. It saves nothing. The walk reads the set as it applies the part
(`chars::granted::of_set`, `FULL_WALK`), so a card that enters or leaves the set
changes the list at once, and each routine goes into the same chain, the oldest
card's first. Its use mark has the timestamp of the card, so "only once each
turn" stays with the card while others come and go (CR 602.5b). A face-down card
gives nothing, nor does an ability that works from another zone.

The set may be one of permanents on the battlefield (`SET_BATTLEFIELD`): of a card type, a subtype and supertypes,
under a controller, other than the source, with no name of the source's (CR 201.2a) or with a +1/+1 counter. Such a
permanent gives what it has, printed, copied, given and by its basic land types alone (CR 305.6). The part therefore
depends on every effect that gives or takes what a member has (CR 613.8a): its static sorts behind them in layer 6,
and among themselves such a static waits for another whose holder is in its set, two that wait for each other going by
their timestamps (613.8a, 613.8b; `chars::dep::abilities`). The other must have an ability to give as the
walk stands, asked through the function that gives. Nothing looks further: what a third static may
hand it later is asked again after each effect applied (613.8c). A walk asks this only in a game with two such parts.

An ability of the set that is linked to another of its card stays linked to that one alone (CR 607.5),
apart from the same text of another card and from the receiver's own. The walk tells the card it is of.
As such an ability goes on the stack, a `LINK_ORIGIN` row keeps the tag of that card beside it, and one
beside each card it exiles; `ce::linked::card_of` is the one test "did this ability, or one linked to it,
exile this card" of every reader, and an ability of the source's own has no such row. A count of its
resolutions (CR 603.7h) keeps the tag in `RESOLVED_ORIGIN` for the turn. What the receiver chose is no
choice for it (CR 607.5a, `MADE_UNLINKED`). A linked mana ability of a set is a counted capacity stall.

#### Keywords of a set

"Has flying as long as a creature card in a graveyard has flying, and the same is true for ..." and the
effect that finds the same among a player's creatures (CR 113.10, 613.1f) ask one question,
`chars::granted::keywords_of::Found`: which keywords of a list do the objects of a set have? A keyword
with a quality (landwalk, "hexproof from", protection) comes with each quality that one of them has
(CR 702.14a, 702.11d, 702.16b).

- A static's part is `GrantKeywordsOf`: one word (`gx_prog::keyword_set`) holds the list and the set, which
  is the creature cards in every graveyard, or those in exile, with a counter of one kind or not, or the
  cards of any type exiled with the source (`LINKED`, read by `ce::linked::members`, CR 607.2a). It is
  read each time the layer applies the part (CR 611.3a), so its entry asks for a full walk. A card there has
  what its face says; one that has lost its abilities has none. For each thing found the walk applies the
  `AddKeywords` part that any other grant is, so a loss of all abilities, a ban and the trace need no case
  of their own.
- An effect finds the keywords once, as it is made (CR 611.2c): `KEYWORDS_OF` fills two registers from what
  the permanents have now, or creature cards in a graveyard, and the `ADD_EFFECT` after it keeps them in its record. Its parts carry the list and
  each reads its own bits (`entry_part`); a reader of the part alone sees the whole list, which is never less.
  All plain keywords, the basic landwalks with one other, the "hexproof from" qualities and the colours of
  protection fit in one record. A second landwalk of no basic type, each card type of "hexproof from" and each
  other protection are effects of their own, made straight after it.
- Those later effects have the next timestamps, not the same one. No other effect can tell: nothing is made
  between them, they end together, and all of them only add.
- An effect that doesn't have room for all its records and locked sets is a counted stall before the first is
  made.
- No part gives a quality that a permanent's own choice names, and a shared protection would keep the Auras
  that the first one keeps (CR 702.16n). So an effect whose list has protection is refused by name; so are the
  cards exiled for an object's own delve, as a cost writes no link.

The abilities a copy effect gives are linked in the same way to themselves alone (CR 607.5), also as a copy of
the same card: `chars::chosen::Choices::copied` tells the effect by its number, `MADE_UNLINKED` keeps that beside a linked
ability made meanwhile and each card that one exiled, and `card_of` compares it. The object's own pair finds its
cards again once the copy effect has ended. The copy effect a permanent was under as it left is kept for the triggers of
its leaving (`gx-core::act::left_copy`, CR 603.10a). What a pair exiled stays in exile once its effect
has ended, unless its other ability is on the stack: a later copy of the same card is another effect.
The number is kept in the third register of the effect's record: the smallest that no live copy effect and no row of
`MADE_UNLINKED` has as the effect is made (`gx-core::exec::effect::copied`), so it cannot come back while a card is
still named by it. Only a program with such linked abilities (`rare::LINKED`) looks for one.

A granted static ability (CR 113.10, 604) is a row of the card's statics past
its own (`Row::granted_statics`), read by its routine alone
(`Program::granted_static`): a layer-6 `GrantStatic` part records the routine
in the same chain and makes the static's entries as the walk reaches them. Its
condition is asked of the object that has it, and its rules about a player hold
for that object's controller (`control::player_rules`, behind the side-table bit
`GIVEN_RULES`; CR 109.5). `gx-compile::layout::granted::grant_all` alone says
which kinds of ability can be given.

A granted mana ability (CR 605.1a) is such a row too, and a choice of mana
types is one row per type, as a printed one is. The mana scans (the potential,
the cells-only walk, the mana window) read index `i` past the face through
`activate::plain::ability_in`, and only a printed ability enters their
plain-ability memo, since a granted index names no face's ability. A program
with a granted cost-free mana ability has flexible sources
(`Features::flex_mana`): the grant joins whatever the permanent prints.

![LKI spill pool header, 8 bytes](img/06-lki-spill-pool.svg)

![LkiSpill, 16 bytes](img/06-lki-spill.svg)

<details>
<summary>Full numbers: can't have or gain (CR 113.11, "can't have or gain flying"), 10 rows</summary>

| Part | Where | Count | Record |
|---|---|---|---|
| `CeRecord` | store | ledger in [01](01-store-identity-zones.md) | 28 B |
| locked set | store pool | ledger in 01 | S bits |
| object timestamp, keyword-counter stamps | store, per slot | ledger in 01 | `timestamp` u32 in the slot; stamps on counter entries |
| `CeEntry` | derived (`ce`) | ledger in 01 | 32 B |
| member set (an entry's affected slots) | derived (`ce`) | ledger in 01 | S bits |
| layer orders, candidate pairs, `ReadIndex` | derived (`ce`) | ledger in 01 | per-layer arrays; `ReadIndex` is 64 facets x a bit per entry |
| `ChEntry` | derived (`chars`) | exactly S | 48 B |
| `ChSpill` | derived (`chars`) | ledger in 01; S/2 to start, entry 0 the header | 16 B; the granted-trigger kind holds six routines |
| LKI spill pool | store | S/8 entries after an 8-byte header ([01](01-store-identity-zones.md#byte-ledger) gives the bytes) | 16 B |
| walk work copies, started bits per effect id, walk-made entries, walk member sets, grant records | `Scratch` (D2) | up to S objects; one bit per effect id; up to 64 walk-made entries; up to 64 effects started per walk; 6 (S/2 - 1) grant records, the pool's items (word 0 the count) | 48 B and 16 B per object in R; 32 B per walk-made entry; S bits per started effect; 4 B per grant |

</details>

Running out of `CeEntry`, member sets, locked sets, spill or LKI spill entries,
walk-made entries, or walk member sets, is a declared
capacity stall: the game stops with a named error and the gate counts it.
`ChEntry` cannot run out: every slot has one.

#### Records from a resolution

![From a resolving routine to a CeAdd record, the layer walk and the cleanup that ends it](img/06-layers-resolution.svg)

`ADD_EFFECT` (`gx-core::exec::effect`) stages one `CeAdd`. Its parts are the
running routine's part list from the op's first part to the next gap
(`Program::part(routine, i)`); the routine is the stack object resolving it.
A part marked `from_regs` names in `p` and `t` the registers whose values the
record's `regs` copy now (CR 611.2d). The scope is one locked object or the
members of a set register copied into a free locked set (CR 611.2c): one record
for the whole set, never one per object. Its controller is the routine's, its
timestamp the store's next (613.7), its end cleanup (514.2), or, by the duration
code, the controller's next turn (`UNTIL_YOUR_NEXT_TURN`) or the source leaving
the battlefield (`WHILE_ON_BATTLEFIELD`, 611.2a) or that and its phasing out
(`WHILE_PHASED_IN`, 611.2b, 702.26f): `until` is the source, and a source
already gone makes no record. "Until this card is cast from exile" (`UNTIL_CAST`, 611.2a) names
the card its ability's cost exiled; `gx-core::control::cast::until_cast` ends it as that spell
becomes cast (601.2i), and no check does: a card that leaves exile another way was not cast.
"You may pay to end this effect" (`UNTIL_PAID`, 116.2c, 611.2a) ends by the special action of
`gx-core::control::special::end_effect` alone, taken by the record's controller for the cost `Program::end_cost`
gives, or as its one object leaves; for as long as it lasts that object has lost the ability that made it.
"For as long as this card is encoded on that creature" (`WHILE_IN_EXILE`, 702.99c) names the card the
resolving spell became in exile. The `Check` watch ends it as the card is there no more or its one creature has
left the battlefield, whoever controls either; a card that did not get to exile makes no record.
A clock kind `NEXT_TURN_OF` (7) holds a player-control
effect (CR 724.1) until the turn of the seat in its `regs[0]` begins; it is a
clock kind, so a record of it costs the turn-start sweep and nothing else.
"During that player's next turn" (`DURING_NEXT_TURN_OF`, 20; CR 611.2a, 500.7) names a seat in `until` and
sleeps: `dur::asleep` says so, and every reader of the records that apply asks it. As a turn of that seat begins,
`gx-core::control::step::ends` writes the record again in its place with the same locked set and timestamp, until
end of turn; for "its controller's next turn" `until` is `OF_ITS_CONTROLLER` and the turn is that of whoever
controls its one object as a turn begins, once what ended then has (CR 109.4); a skipped turn does not begin, and for a player who left it ends (CR 800.4m).
"During that combat phase", of one that the same resolution added (`DURING_ADDED_COMBAT`, 21; CR 500.8, 611.2a), sleeps too:
`until` is how many added combat phases of the turn waited as it was made. The newest always comes first, so that number
names one of them until it begins; then the record is written again in its place, until end of combat. It ends with a phase
that is skipped (500.11), and in the cleanup step of a turn whose phase never came (725.1).
"For as long as it remains tapped" (`WHILE_AFFECTED_TAPPED`, 22; CR 611.2b, 400.7) tracks the one object in `scope` (`until = 0`, watched via `ce_watch`): it begins only if that permanent is tapped (or tapped in the same batch), ends permanently when it untaps or leaves, and does not resume if tapped again.
"During that extra turn" (`DURING_EXTRA_TURN`, 23; CR 500.7, 611.2a) sleeps too: `until` is the extra turn's tag (`1..=15`, `turn_plan.extra_turns`). When that turn begins, the record is written again in its place as `END_OF_TURN` with its own timestamp; when that turn is skipped or dropped (CR 500.11, 800.4j), the record ends.
"Its controller's next combat phase" (`END_OF_COMBAT_OF`, 15) is that of whoever controls its one object as the phase goes
on, too; `until` only names the combat phase it was made in, which is not the next. Only rules take a sleeping one: a
value found as it is made is refused (`engine:next turn effect changes`). The priority loop runs the `Check` watch
before each state-based check, so the second ends at once. Cost: only routines
that hold the op pay; one record is one `CeAdd` and the set is copied once.

With every locked set held (`gx-core::exec::effect::full_sets`), the record of a
set that has emptied ends and its set is used again. With none empty, the records
that only add to P/T (one 7c part), have one controller and end together are
written as their sum: a member of `n` of them gets `n` times the amount, one set
for each binary digit of `n`, each with its own amounts in `regs`. Additions in 7c
commute (613.4c), so no P/T moves, and 16 sets become at most 5. For any other
effect, a locked set of one member is written again scoped to that object, its
timestamp kept.

When the record table itself is full (`gx-core::exec::effect::full_records`),
the fixed +P/+T records on one object that share a source, a duration and a
controller become one record holding the total (613.4c). Anything else that
fills either pool is a counted staging stall.

A repeated indefinite effect (same source, routine, part, scope, controller and
values) ends its older record when the part list only sets states and has a
layer-4 part (`end_superseded`, #3203), so a source that animates a permanent
again and again holds one record, not one for each activation. The older record
stays when another live effect has a part in a layer the record writes and either
was stamped after the older record or has a scope that may read a characteristic
(a filter that is not its source alone): a record, or a static that functions now
(`exec::effect::guard`). With two records the order is the first, the other
effect, the second (613.7, 613.8c); with one it is the other effect last, so the
result could differ. A copy effect on the board refuses too. Known gap: a static
that is off at the time of the repeat and returns later with its older timestamp
is not seen.

A rules-only effect over a live set (`Recipient::Live`, `ADD_EFFECT` with the
`LIVE_SCOPE` bit; 611.2c) makes an unlocked record instead: `scope` none, the
`locked` flag clear, no set copied, and the part carries the five tests of
`Part::filter` (its scope's types and controller relation, read from the
effect's controller). The walk tests each object against them at every refresh
until the end of the turn, as for a static, so an object that starts to match
later is reached and one that stops is not. A set that needs a program filter
beside the five tests ("creatures without flying") is not built:
`gx-compile::effects::live` refuses it by name.

### Algorithms

**Built-in control part (`EXCHANGE_CONTROL`, CR 701.12b).** `EXCHANGE_CONTROL`
(`gx-core::exec::exchange`) stages two indefinite layer-2 `CeAdd` records
scoped to each permanent's live `ObjRef`, carrying swapped controllers and the
synthetic routine id `ce::BUILTIN_CONTROL_ROUTINE` (`0xFFFE`; `0xFFFF` stays
`NO_RECORD`). `ce::part_of` resolves `(BUILTIN_CONTROL_ROUTINE, 0)` to a
layer-2 `Op::Control` part with `arg: Part::EFFECT_CONTROLLER`, and delegates
every other routine to `Program::part`, so both `ce` and `chars` handle control
exchanges without a per-card part entry.

**Layers and sublayers.** Each effect part names one layer or sublayer: `1a`
copy, `1b` face-down, `2` control, `3` text, `4` type, `5` colour, `6` ability,
`7a` CDA P/T, `7b` set P/T, `7c` modify P/T and counters, `7d` switch, then
`player` (613.10) and `rules` (613.11). Layers 2 to 6 apply CDA entries first
(613.3). The rules layer's four flags-byte bits are the attack and block
restrictions and the attack requirement; bit 0 of the signature's `spare`
byte is "does not untap during its controller's untap step"
(`gx_view::chars::cant_untap`, CR 502.3), and bits 1 and 2 are the block
requirements an effect sets, "all creatures able to block it do so" and "must
be blocked if able" (`gx_view::chars::block_reqs`, CR 509.1c). A bit holds no
number: two effects that say the same count as one requirement.

![The layer order from sublayer 1a to the signature rebuild, with the live set loop](img/06-layers-sublayers.svg)

Copy exceptions apply in 1a (707.9) and face-down profiles in 1b (708.2);
their result is the copiable values (613.2c). Layer 6 applies grants, removals
and keyword counters by stamp; statics that exist after layer 6 become live at
later layers (613.6).

A granted keyword that carries a value (ward's cost, toxic's N) is never stored
in a `ChEntry` field: the grant's value lives in the `AddKeywords` part's `arg`,
and the reader traces the layer walk at the event that needs the total, as ward
and toxic do (`chars::layer6_trace`, `gx-core::trigger::layer6`, 702.21a,
702.164a-b). `layer6_trace` runs the same from-zero walk a refresh runs over
the caller's scratch and reports every layer-6 entry it applies, in order, with
whether the target was in that entry's member set at that moment; it commits
nothing. So a filter reads the characteristics the walk held there (a layer-7c
pump changes nothing), a started multi-part effect applies to the set it fixed
in its first layer (613.6), and a dependency applies before the effect that
depends on it (613.8a) -- a replay of the final entry would get all three
wrong. A `RemoveAll` or a `RemoveKeywords` in the trace clears the running
total, and a later grant applies after it (613.1f, 613.7).

#### Started is per effect (613.6)

An effect that starts to apply in one layer keeps applying to the same objects
in every later layer it has a part in, even if layer 6 removes the ability that
generates it. "Started" therefore belongs to the effect, not to one of its
entries: every `CeEntry` names its effect id (its `CeRecord`, or the static as
source and ability), and the walk keeps one started bit and one fixed member set
per effect id in `Scratch`.

An effect with a layer-4 part and a layer-6 part (a type change that also grants
an ability) that started in layer 4 still applies its layer-6 part when an
earlier layer-6 entry removes the source's abilities, and to the members fixed
in layer 4.

#### Statics made mid-walk

A layer-1 copy effect gives an object the copied
statics, and a layer-3 text change can create or rewrite one (a changed land
type in an anthem's text).

After sublayer 1b and after layer 3, the walk scans `work[o]` for o in R for
statics with no `ce` entry and adds them as walk-made entries in `Scratch`, with
the object's timestamp (613.7a) and a new effect id; they join the live sets of
every later layer of the same walk, and a static that the change removed stays
dormant from that layer on. At commit, the `ce` refresh turns walk-made entries
into ordinary entries with the same order, so the next walk sees the same result
(`verify` checks it).

In layer 6, applying `Op::GrantStatic` to member `g` records `(g, R)` in the
grant chain (kind 1) and adds one walk-made entry per part of `R` to
`Scratch.walk_made` (`src = g`, `flags = GRANTED | WALK_MADE`, `MULTI` if
several parts, `ts = max(grant ts, g's slot ts)` per 613.7a, a fresh effect id
above `ce`'s, and `R`'s condition for `g`). They join layer 6 and later layers
in `(layer, ts, effect)` order—through `chars::dep` alongside `ce`'s entries
when the layer is ordered by dependency, refilling the open list whenever
applying a group adds or revokes walk-made entries (613.8c), and probing an
unapplied `Op::GrantStatic` as a provider through the entries it would grant on
each object it reaches (depth 1: real cards never nest granted statics, and a
nested `Op::GrantStatic` is refused uniformly at walk prep with a counted
capacity stall, 613.8a); a later `RemoveAll` drops unstarted ones
(113.10b), an earlier one does not (113.10c), and an already-started effect
keeps applying (613.6). Granted walk-made entries are never committed:
`Op::GrantStatic` carries `FULL_WALK`, so every walk rebuilds them. The
same part in the rules layer is no ability (613.11): it is how an effect says
that its object can't become untapped (614.17), and losing all abilities leaves it.

A grant that would leave more than 32 entries pending is held folded: one entry
a part, whatever the number of its objects, with two walk member sets (all its
objects, and per part those still to come). The entry stands for the object
whose turn is next, with that object's own timestamp, effect id and condition,
and the next one takes its place in key order when it applies, so equal grants
stay as many effects as they are (113.10, 613.7a). A `RemoveAll` takes only the
objects it reaches out of the sets. A layer ordered by dependency looks at each
effect, so there the entries are written out again and the 64 still hold.

**The walk over R.** At most 25 lines; `work` is in `Scratch` (D2).

```text
derive_chars(dirty):
  R  = objects whose dirty facets meet CHAR_INPUTS (ZONE CHARS_BASE COUNTERS TIMESTAMP ATTACH CONTROLLER DESIGNATION CE)
  R |= members (old and new) of ce entries added, removed, or whose source's facets meet ctx reads
  R |= dependency clusters that R meets                       # see below
  loop:
    work[o] = layer-0 values of o (face table, or copy source)  for o in R
    for layer in 1a..7d, player, rules:
      live = entries at layer whose ability exists in work[src] (or src not in R), or started[e.effect] (613.6)
      order = layer_order(layer, live)                          # 613.3, 613.7, 613.8
      if layer == 6: cant[o] = prohibitions in live, for o in R  # 113.11, before any grant
      while order not empty:
        e = pick(order)                                         # earliest ready; re-test candidate pairs (613.8c)
        if not started[e.effect]: members[e.effect] = filter(e, work) unless e.locked   # 611.3a, 611.2c
        started[e.effect] = true                                # one bit per effect, all layers
        for o in members[e.effect] & R: apply(e, work[o])
      if layer in {1b, 3}: add walk-made entries for new statics in work[R]   # 613.6
    diff[o] = chars fields where work[o] != chars[o]
    grow = members gained or lost by entries whose read-sets meet diff
         | members of entries whose source is in diff and ctx reads meet it
         | all members of entries whose board reads meet any diff
    if grow subset of R: break
    R |= grow
  commit work[R]; rebuild signatures; bump gen, set changed = diff[o]
```

Cost: one pass is `sum over layers of (live entries + |R| x entries reaching R)`.
`R` grows monotonically and is bounded by S, so the loop runs at most once per
growth; typical transitions converge in one pass.

#### Membership without a scan

An entry's member set is maintained, not recomputed. When an object's chars
fields or store facets change, it is re-tested only against the live entries
whose filter read-sets meet the change: O(live entries) signature tests for that
object, never a board scan. A lord that enters fills its member set once, by
iterating the zone segment its filter's zone bit names (the battlefield) and
testing each signature (about 6 instructions per object). Later transitions
touch the set only through the per-object re-test. Entries that affect one
object (an Aura's "enchanted creature", a locked single target) keep an ObjRef
scope and have no set.

A `CeRecord`'s `part` names the first layer part of its routine; the record
expands to that part and each following layer part, up to the first part that
is not a layer part, one `CeEntry` each. A routine whose parts belong in
separate records ends each run at a non-layer part.

**Phasing** (CR 702.26b, 702.26d): only a filter scope leaves phased-out
objects out of its members. An ObjRef or locked scope still applies to a
phased-out object, which is the same object when it phases in. A "for as long as"
duration (`WHILE_PHASED_IN`, `WHILE_CONTROLLED`, `WHILE_TAPPED`, `WHILE_CONTROLLED_AND_TAPPED`, `WHILE_COUNTER`) ends as the
permanent it tracks phases out (CR 702.26f): that is the source, or for `WHILE_COUNTER` the
affected permanent, and never just what the effect took. A "for as long as"
duration ends at once: `gx-core::act::lapse` runs the watch after every batch `act` writes, until
nothing more ends, so the next instruction of the same resolution, or the untapping after a phasing
batch (CR 502.3), no longer sees the effect.
`WHILE_ON_BATTLEFIELD` goes on (CR 702.26d): "until it leaves the battlefield", what a permanent
entered as (a copy, its haste) and a suspected record. So does a Ring-bearer record, though
stored as `WHILE_CONTROLLED` (`gx-core::control::step::ends::outlasts_phasing`). A save from
before `WHILE_PHASED_IN` holds "for as long as it remains" as `WHILE_ON_BATTLEFIELD`, and plays
on so.

**A duration that ends before its effect begins** (CR 611.2b): the effect does nothing, also when the
source is tapped, controlled or phased in again as the ability resolves. `gx-core::act::while_over` writes a
link row (`WHILE_OVER`, freed as a turn begins) on each ability on the stack whose text has such a
duration on its source, with the batch that untaps the source, gives it to another player or phases it
out. A trigger that waits to be put on the stack is noted on its source with its batch, and the row moves
to the ability. `ADD_EFFECT` reads it before it makes a record. A copy of the ability does not take it
(CR 707.10): it is no characteristic and no choice, and the copy's own duration has not ended. A counter
duration needs none: every ability with one puts the counter itself. Only a program with such a text pays
(`rare::SOURCE_WHILE`). A save from before the row has none, and an ability on its stack is read by the
source's state alone.

**Dependency candidates and the order of one layer (target design).**

![How two CDA effects are ordered: same class test, trial-apply, edge, Tarjan SCC, earliest ready](img/06-layers-dependency.svg)

This is the target CR 613.8 dependency-ordering design (built for layer 2's
control effects, layer 4's type and subtype effects, layer 5's colour effects,
layer 6's ability removal vs. unstarted static effects and its keyword
membership trial, and layer 7's
per-sublayer P/T effects in `chars::dep` — see
[Approximations](#approximations)). A pair is a candidate only when both or
neither are CDAs (613.8a) and B's write facets meet A's self, context or board
reads, or B removes or rewrites A's ability. The trial applies B to the layer
input of A's scope and asks whether A's members, text, existence or output
changed (613.8a); if so A waits for B. Edges inside a strongly connected
component are dropped (613.8b); the pick is the earliest-timestamp entry with
no unapplied provider, and after each application the remaining candidate pairs
are re-tried (613.8c). The earliest open entry is tried first, alone: when it
waits for nothing it is the pick whatever the later ones wait for, so their
pairs are not tried for that pick.

"Output changed" means that what the part does changed, not that its result
differs on the object as it stands. A subtype part tried against B's card
types is compared from equal starting subtypes, so only the card types may
make the difference (a creature type cannot be added to an object that is no
creature, 205.3d). A part that finds its work already done, such as a second
making of the same until-end-of-turn effect, still adds the same types to the
same object (613.8a): it has not changed, so it does not wait for a later
effect that takes the card type away, and the number of makings never changes
the answer (613.7).

**Twins.** Once a layer's run, before its first pick, each effect gets its
set of twins: two makings of one effect on one locked object, that is, the same
number of entries from live records, each pair equal in source, scope,
routine, part, layer, flags, zones, text map and reserve, with the same started
bit, and records of equal registers and controller. Their timestamps and ids
differ, and so may their filter and value, which a record holds as a hash. Until
one of them applies, the candidate test gives and gets the same answers for all
of them, so it is asked once for a set of providers, and one row is written to
all open twins; a twin that provides for another stands for the whole set, so
the twins wait for each other. This is the cost of an effect repeated until end
of turn: n makings cost about n trials, not n squared. Twins are still separate
effects: each applies at its own place, so an older static that reads what the
effect adds goes between two of them (613.8c). Nothing outlives the run, and
applying a group changes only its own started bit, so the sets hold within it.

The candidate test reads only the program (write-set of B's routine part, the
read-sets of A's filter and value, A's ability id) plus the layer. `ce` keeps
the list of candidate pairs per layer, rebuilt when a layer's live entries
change. A **dependency cluster** is the union of the potential scopes of a
layer's candidate entries; when R meets a cluster, the whole cluster joins R, so
trial application always sees true layer-input values.

**Layer-6 keyword membership trial.** A layer-6 static whose scope filter reads
keywords (`CHARS_ABILITIES`) is the dependent entry; another layer-6 effect of
the same CDA class that gives or takes keywords (`AddKeywords`, `RemoveKeywords`,
`RemoveAll`) is a provider when applying it, as one whole effect, to scratch
copies of its members changes a copy's keyword set and so changes the
dependent's membership (613.8a). It mirrors layer 7's P/T trial and runs after
the ability-removal existence test. The gate `delta::keyword_reached` sets
`ABILITY_REACHED` only when such a pair is on the board, so a game with no
keyword-reading layer-6 scope keeps the plain loop and runs no trial. A pair
needs a keyword bit in common: an effect that gives trample changes no
membership of a scope that tests flying. An effect
that started in an earlier layer keeps its member set (613.6).

A potential scope is wider than the current members: for a candidate pair (A, B)
it holds every object that would pass A's filter if B rewrote the fields B's
routine part may write, found by one signature test with those bits cleared from
A's mask (`(sig & (mask & ~writes(B))) == (want & ~writes(B))`). Objects A does
not affect now but would affect after B's trial application (a land that becomes
a creature for a creature lord) are in the cluster, so the trial can see A's
membership change (613.8a(b)). Clusters are empty on most boards.

#### Static scopes

![The membership test for one slot against a static scope](img/06-layers-membership.svg)

A static's scope is the five tests of `Part::filter` (the source only, the
attached object, one of some card types, the controller relation and "other").
A scope that needs more (a subtype, a colour, a supertype, a keyword, a
negation, a second card type, a token) also carries a **program filter**, the
whole set filter compiled as for an effect (02 "Filter form"), and a member must
pass it after the five tests (CR 611.3a). The filter is tested against the
entry as the layers stand when the effect applies (CR 613.6): a candidate built
from the walking `chars` entry, whose subtypes are the entry's own cells after a
layer-4 change and the face's through the copy value otherwise. A creature that
gains a subtype in layer 4, or becomes a copy of one that has it, is a member at
the next refresh; one that loses it stops being one. A pump for flying creatures
in layer 7c sees a keyword granted in layer 6 (CR 613.1f applies before 613.4c).
An effect from a resolution does not use this: its members are fixed once at
resolution (CR 611.2c).

<details>
<summary>Full numbers: the atoms a static scope may use, 9 rows</summary>

| Atom | Read from | Re-walked when it changes | Decision |
|---|---|---|---|
| subtype | the entry's cells, or the face through the copy value | yes: a layer-4 change or a copy dirties the slot | built |
| colour, keyword, supertype, two types, any of, not | the entry's signature | yes: they are `chars` fields | built |
| token | a signature status bit fixed for the object's life | not needed | built |
| owner, same object, card | fixed for the object's life | not needed | built |
| tapped, attacking, blocking | signature status bits, patched without a walk (`chars/patch.rs`: no layer reads them) | yes: `ce::head::special::STATUS_SCOPE` walks a slot whose status alone moved while such a filter is live (CR 506.4, 611.3a) | built |
| commander | the slot's commander marker (`chars::candidate`) | not needed: setup writes it and a zone move keeps it | built (`Filter::Commander` in `statics`) |
| power, toughness compare | the entry's power and toughness while layer 7 applies | a dependency (CR 613.8a) in a layer 1 to 7 part, so it stays refused there; in a rules-layer part the scope is tested after the whole walk reads final values (CR 613.11) | built for a rules-layer part (`Op::Rule`), refused (`engine:static filter compare`) otherwise |
| keyword filter on a keyword grant | the entry's signature; the grant is layer 6 and writes the same field | a dependency (CR 613.8a): the layer-6 keyword membership trial orders the grant after the effect that gives or takes the keyword it reads | built |
| more than four clauses | | | refused (`compile:filter clauses`) |

</details>

The program supplies the filters (`Program::has_part_filters`,
`Program::part_filter`, by routine and part). `has_part_filters` is a fact of the
program, read once per walk: with it false, `members` never asks for a filter and
the per-slot path is the five tests alone. With it true, an entry costs one table
lookup per walk and each slot in R one filter test (at most four clause compares;
a subtype atom adds one program lookup). `ce/delta.rs` needs nothing: a static
that is not self-scoped already reaches the whole battlefield.

A filter that names zones off the battlefield ("creature cards you own that aren't on the battlefield",
`gx-ir`'s `Scope::Elsewhere`) also reaches the cards there, hidden ones included (CR 109.2a, 611.3a): when such an
entry comes or goes the seed takes the zones its filter lets through (`chars::scope::off_zones`), and one that stays
costs nothing for them.

#### Timestamps (613.7)

The store header holds a u32 stamp counter. `emit`
assigns stamps for zone entry, attachment, turning face up or down, transforming
or converting, and counters of a keyword kind (613.7c); the object's statics
take the later of its stamp and the granting effect's (613.7a). Simultaneous
stamps (613.7m) are assigned in APNAP order, and within one player in the order
that player chooses: a decision (D15), asked through a `Choose` frame and
recorded in the blob as a `SetDecision` event's result.

The decision is offered only when two of that player's stamped objects have
entries or keyword counters in one layer, where order can change a result;
otherwise the order is slot order, and the blob records it the same way. 613.7n
puts an object's own statics before the resolving effect that set it.

![Life of a layer record: pending, active, dormant, ended](img/06-layers-timestamps.svg)

A `CeRecord` is pending once written (611.2), a static once found live (611.3);
the first layer of the walk that reaches it makes it active and fixes a locked
set. While active, a static's members are re-evaluated on each walk (611.3a).
`CeEnd` ends it for a duration or because its source left (611.2b, 611.3b); a
static whose ability is absent before its first layer stays dormant (613.6).
The store header counts the live records whose duration ends only at a named
point (`ce_clock`: end of turn, until a step, until your next turn, end of
combat) and those tested at every check (`ce_watch`), kept by `CeAdd` and
`CeEnd`, so a step end or a check with nothing that can end there is two
compares; a step end pulls `chars` only when a live record is
`WHILE_CONTROLLED`, the one duration that reads the layer-2 controller (D12).

The `ce` header also keeps, in `special` bits 21 to 28, the seats that control a
live "until your next turn" record (`ce::next_turn_seats`; CR 611.2b). Every
`ce` build writes it from the records it already walks, so it is a cache with
no store byte: a zeroed `derived` rebuilds it, and a rollback restores the
records and so the mask. A turn start runs the duration watch only when a
watched kind is live, or a clock record is live and either its seat is in the
mask or a record was written since `ce` last built (`ce::records_unseen`).
The turn start's second layer-2 follow runs only when that watch proposed a
row, since only an ended record can return a control.

#### Type, colour, size and ability changes (`gx-ir::cda`)

A change that sets or adds card types, creature types or colours, sets base
size, or removes all abilities is one `gx_ir::cda::Cda` (`CdaChange` and a
`cda` flag), lowered by `gx-front::lower::cda` from a static ability or a
continuous effect. Each is one part of an existing walk `Op`:

<details>
<summary>cda changes and the walk op each lowers to: 6 rows</summary>

| Change | Layer | Walk `Op` |
|---|---|---|
| add or set card types (613.1d) | 4 | `AddTypes`, `SetTypes` |
| creature types, set or add; all types (613.1d, 702.73a) | 4 | `SetSubtypes`, `AddSubtypes`; all types is `ch_flag::ALL_CREATURE_TYPES` |
| colours, set or add (613.1e) | 5 | `SetColors`, `AddColors` |
| lose all abilities (613.1f) | 6 | `RemoveAll` |
| base size (613.4a, 613.4b) | 7a for a CDA, else 7b | `SetPt` |
| base size from a count (604.3a, 613.4a) | 7a | `SetPtCount` |

</details>

A characteristic-defining ability (604.3) is a part whose scope is its own
source and whose `cda` flag sorts it first within its layer (613.3). The
front end lowers a counted size of its own source (`gx-front::lower::cda::size_count`)
when the printed size is a count; any other counted size there refuses
`shape:variable cda`, and the printed `*` base is 0/0 until the ability applies
(208.2a). A resolved effect that sets base size to a number it works out as it is made
("base power and toughness X/X", a count) is `Change::SetBasePtExpr`: the number is read
into the effect's two registers and `Op::SetPt` takes it at layer 7b (613.4b, 611.2c). The engine reads a counted size as a pair of walk ops that multiply a `(p, t)`
pair by a count of the effect controller's permanents or hand: `Op::SetPtCount` sets
power and toughness at layer 7a (a counted CDA, 604.3, 613.4a), `Op::ModPtCount`
adds them at 7c ("gets +1/+1 for each ...", 613.4c, 107.1a; a static pump of one
count on both sides, `Change::PumpExpr`). The count is `n` in `arg`: low 16 bits the card
types the counted objects must have (0 any, any of its bits), bits 16 to 17 the relation (0 any,
1 you, 2 an opponent; the counted object's controller, or its owner when the count reads
graveyards), bits 32 to 47 a subtype id (0 none), bit 18 (`COUNT_HAND`) counts the
cards in the controller's hand instead (its bits 16 to 17 then name whose hand: the
effect controller's, or with `COUNT_HAND_HOST` the controller of the object its source is
attached to, 301.5f, 303.4m), and bits 19 and 20 the graveyards
(`COUNT_YARD`, `COUNT_PLUS_YARD`). Bits 23 to 31 and 48 to 63 are the tests a counted set
makes past its type mask, relation and subtype: bit 23 `COUNT_UNTAPPED` the counted objects
must be untapped (110.5), bit 24 `COUNT_OTHER_SOURCE` or bit 25 `COUNT_OTHER_ATTACHED` one
object is skipped ("each other creature", 611.3a, 109.2; "other than the enchanted
creature", 301.5f, 303.4m), bits 26 to 31 a keyword bit index + 1 the counted objects must
have (702, "each creature you control with flying"), and bits 48 to 63 card types they must
have none of (205.2, "each noncreature, nonland card"). `arg` is full, so a second word,
`Part.ext: u16` (and `Operand.ext` in a filter; both sit in existing padding), holds further tests: bits 0 to 4 the
supertypes the counted object must have (the signature's super byte as a mask: "basic", "snow"),
bit 7 (`EXT_FLAGS`) says bits 8 to 15 are tests and not a pump's signed multipliers (a count with
both keeps its refusal): bits 8 to 12 the colour the counted object has (any of the mask, read
from the walked signature after layer 5, 105.2, 613.1e: "each white permanent you control"),
bit 13 `EXT_ATTACHED_SOURCE` the counted object is attached to the effect's source (301.5,
303.4: "each Aura attached to it"; a phased-out object is not counted, and an attach or detach
dirties the `ATTACH` facet, which the walk reads), bit 14 `EXT_TOKEN` the counted object is a
token (111.1), bit 15 `EXT_COUNTERS` the count is the counters of the kind `arg` names (bits 0 to 7) on the
effect's source and no set of objects (122.1, 604.3: "for each charge counter on it"; a static
pump's alone), or of every kind when that byte is `ANY_COUNTER`. The counters a player has are the
seat word instead (`COUNT_CMDR_CASTS` with the seat counter's kind): the controller's, or with
`COUNT_OPPONENTS` (bit 8) those of the opponents still in the game added up (102.3, 800.4a). Bits 9 to 12 of that word name
any other amount that is no count of permanents (`gx_prog::count::amount`, bits 0 to 7 its number): the
controller's life total, a number less the greatest one, the opponents' hands, the players, their
graveyards, the controller's party, or the cards exiled with the source and their size (607.2a, 208.3a), the Auras and Equipment attached to
the source's host (301.5, 303.4; their subtype ids in bits 32 to 63), or an amount of the object the part
changes, worked out for each one (`amount_each`: the counters of a kind on it, its creature types, ten at
most, the other creatures that share one with it, its mana value, or how many colours it is, 122.1, 205.3m,
702.73a, 202.3, 105.2).
A set of permanents that no bit of the word says ("modified", "transformed", a chosen colour, a name, four subtypes) is counted by the filter beside the static, the place of "as long as you control a [filter]"
(`of_it::FILTERED`, `static_cond_filter`): one filter for a static, so a condition or a second such set
refuses (`engine:static count filter place`), and so does a filter that reads what a payment's judge of sizes
cannot ask (`engine:static count filter reads …`). Such a count is worked out again as an attachment moves
(700.9) by what every counted size has: `FULL_WALK`, and the attachment's dirty slot. Bits 32 to 47 of the
word say that each permanent adds its mana value or its counters of a kind in place of 1
(`of_it::EACH_MANA_VALUE`, `of_it::EACH_COUNTERS`, 202.3, 122.1).
`Part::seat_codes` is what each wakes on; one reader, `chars::scope::count::amount`, works it out. A counter put on or taken off the source dirties its `COUNTERS` facet, which
`ce` reads (`SLOT_INPUTS`), and a counted entry then re-walks the battlefield as for any
counted size. Bit 5 (`EXT_DISTINCT_TYPES`) counts different values, not objects: under `COUNT_YARD`
the card types among the graveyard cards (205.2a), else the basic land types (305.6, one land can
have several) or the colours (105.2, colourless is none) among the counted permanents, the property
in `arg` bits 26 to 31 (so no keyword test then; a static pump's alone: "for each basic land type
among lands you control"). Bit 6
(`EXT_FORM`) puts a second form in `arg` bits 48 to 56, a code and its value: code 0 divides the count by
2 to 15, rounded up or down, before the multipliers (107.1a); codes 1 to 15 are free. A walk tests `ext` only when it is not zero. The bit table is one module,
`gx_prog::count`; bit 22 stays where it is. A count of untapped objects reads a
status bit, so `ce` sets `head::special::STATUS_SCOPE` for it and a tap alone re-walks the
board rather than patching the slot's status (611.3a, 110.5). Phased-out permanents are not counted
(702.26b). Either op makes its entry take the full walk, because its value
depends on other objects (`Op::is_pt_count`): the counted objects are the
battlefield's and the counting object may be in any zone (604.3), so the seed
adds the entry's own source (and a locked set's members, 611.2c), an attached
part's host or an ObjRef's object, and the battlefield slots the part's scope
reaches (its members, 611.3a), never every used slot
([Incremental behaviour](#incremental-behaviour)). The rest of the battlefield
segment and the graveyard segments keep their committed entry in the walk, so
`Walk::count`, `count_yards` and `count_over` read them without a walk: a slot
outside R has no changed input, so its committed entry is what a fresh walk
would give it. A scope the walk decides itself (a started multi-part effect's
fixed set, 613.6) still puts the whole segment in R. A count may also read the
graveyards: bit 19 (`COUNT_YARD`) counts the cards of the graveyards the count's
players clause names instead of battlefield permanents, its relation read from
the card's owner (404.1, 604.3), and bit 20 (`COUNT_PLUS_YARD`) counts both
zones under the same card types and subtype (107.1a); only a part with one of
those bits walks the graveyard segments, and a card its owner no longer has in
the game counts nothing (800.4a). The type mask matches an object with any of
its bits (205.2a), so "artifact and/or enchantment" is one count. The
compile side (`gx-compile::cda::part`) lowers every non-CDA static change
through the same mapping as resolved effects (`effect_op`), and lowers a
counted-size CDA to `Op::SetPtCount` through `gx-compile::count` (the card
types, the relation and the subtype packed from the counted set; `COUNT_HAND`
for a hand; `COUNT_PLUS_YARD` for a battlefield count added to a graveyard
count of one quality), and refuses the remaining CDA shapes by part
(`engine:cda types`, `engine:cda creature types`, `engine:cda colours`, `engine:cda size`,
`engine:cda count` for a count of any other shape, `engine:cda count colour`, `engine:cda count chosen colour`
(a count that reads a colour) and `engine:cda count all hands` (every seat's hand), `engine:cda abilities`).

The colours a card sets for itself ("is all colors", "is colorless"; CR 604.3, 105.2) are no layer part: they
hold in every zone and nothing in layer 5 comes before them, so `gx-compile::layout` makes them the face's colours
in place of its cost's, as for a printed devoid, and `layout::identity` counts them (CR 903.4). A card whose
colours are no part of its identity is refused (`shape:cda colour identity`): the IR has no place for it.

#### Static conditions (CR 611.3a, 604.1)

A static ability may apply only while a condition holds. The single table of
condition codes and their properties is `gx-prog::static_cond::gate` (one row per
code: the store facets and the zones it reads, `DYN_CODES` wake bit, whether decided at the `ce` build, in the
layer walk, or by another rule, index packing in `CeEntry.reserve`, negation, and
combat tap reads; re-exported through `gx-view::ce::part::static_cond` and
`gx-compile::statics::cond`). Build-time conditions (`When::Build`) drop false
entries at the `ce` build; walk-time conditions (`When::Walk`) keep their entries
and are tested in `chars::Walk::cond_holds_plain`; `When::Elsewhere` codes never
produce `ce` entries.

**One reader (CR 611.3a, 614.12).** What a condition asks is written once, in `chars::scope::board`:
a `Board` gives the objects' entries, the layer walk's or the committed views', and the questions are asked
of it. What decides how a permanent enters is considered before it is there: a condition of its own that
counts permanents, mana symbols or entries does not count it, and one that counts the cards of the zone it
leaves does. Only a test of the permanent itself reads it as it would exist on the battlefield
(`chars::entered`). So `gx-core::act::entering` holds no list of conditions. It asks `entered::holds` for the
permanent's own statics of layers 2 to 5, and `entered::exists` for the statics of the permanents
already there: a static whose condition fails makes no effect that what enters could meet. The count of a
keyword's instances (`gx-core::trigger::keyword`, CR 113.2c, 702.25b) asks `entered::exists` too. The column
`enters` of the gate table says which codes can be asked of an entering permanent. A static that
decides what enters by any other is refused when it is compiled (`engine:static condition as it enters`).

**Negation (CR 611.3a, 508.1c, 509.1b).** "Can't attack unless you control ..." is a restriction under the negation of a
gate (`StaticCond::Not`, one level). It is no code of its own: the gate keeps its code, its
reader, its argument and its `dyn_code` bit, and the top bit of the argument's count byte
(`static_cond::NOT`) turns the answer round in `chars::scope::negate::turned` whenever
`gx-prog::static_cond::gate(code).negatable` holds. A gate whose source slot is gone holds
neither way. The count byte then holds at most 127. A negated union of conditions, or a
negated test of another player's board, is not lowered.

**Subtype in the graveyard (CR 611.3a, 404.1, 205.3).** "As long as there's a Lesson card in your graveyard"
(`StaticCond::YardAtLeast` over one subtype) is the gate `YARD_SUBTYPE_AT_LEAST`: the argument is the subtype's
program id and the count; it shares the `YARD_AT_LEAST` `dyn_code` bit and counts the controller's own
graveyard cards of any type. A filter past one card-type mask or one subtype refuses `engine:static yard filter`.

**Thresholds (CR 611.3a, 205.2a, 402.1, 709.4).** "Four or more card types among cards in your graveyard"
(`StaticCond::YardTypesAtLeast`, code `YARD_TYPES_AT_LEAST`) and "at least `n` cards in your hand"
(`HandAtLeast`, `HAND_AT_LEAST`) are walk-time gates of the controller's own graveyard and hand. Both
share the `YARD_AT_LEAST` `dyn_code` bit: they read slot `ZONE` and `INCARNATION` and printed types,
which that bit already pulls. The types are folded by `chars::sig::type_bits`, as a resolving
`COUNT_DISTINCT` folds them: a card with two types counts both, a split card the types of both halves. "At
most `n`" of the hand or life is the negation of "at least `n + 1`"; "drawn two or more cards this turn" is
`TurnHistory(Draws, 2)`. "Seven or more cards in exile" (`ExileAtLeast`, `EXILE_AT_LEAST`, CR 406.1) is the same
gate over the cards of every player in exile, face-down ones too, and wakes with the same bit; a filter beside the
row counts only the cards it accepts ("a card you own in exile that has an Adventure"). "No cards in your library" is
the negation of `LibraryAtLeast(1)` (`LIBRARY_AT_LEAST`, CR 401.3), of the same bit. "Four or more card
types among cards exiled with this creature" (`LinkedTypes`, CR 607.2a) is `LINKED_CREATURE_CARD` with the number
of card types in its argument: it folds the types of the source's linked cards. "Three or more cards exiled with this creature"
(`LinkedAtLeast`) is the same row with the flag `CARDS_THEMSELVES`, which counts the cards.

The first four read a designation, which the `ce` stamp already covers. The codes from
`static_cond::DYNAMIC` on read board state. A program whose statics use one sets
`Program::has_dynamic_static_conds`; each `ce` build records in its header which classes
of dynamic code it met on a static that functions in its zone, whether or not the
condition held (`ce::head::dyn_code`), and a refresh rebuilds only when something a
recorded class reads moved:

- **`SOURCE_UNTAPPED`, `SOURCE_ATTACKING`.** They read their own source's status, which
  is no input of the `ce` stamp: a tap leaves the stamp fresh while the entries are out of
  date. So the pull tests the dirty slots itself before its fast path and refreshes `ce`
  before `chars` (`derive::dynamic`) when a slot dirty in `TAPPED` or `COMBAT` may be such
  a source: its card has such a static on its up face (`ce::status_source`), in any zone
  and whether or not the condition holds now, since a false condition has no entry to
  find its source by. Another permanent tapping or attacking reads nothing these
  conditions read and rebuilds nothing.
- **The host-monarch codes.** They read the source's attach link, whether the host is
  still there, the host's store controller and that seat's designation: `ATTACH`, `ZONE`,
  `CONTROLLER` and `DESIGNATION`, all inputs of the `ce` stamp. The pull forces nothing
  for them: a write of one makes `ce` stale, and its quiet test rebuilds when a slot is
  dirty in a slot input or the seats holding the monarch designation differ from the ones
  the header recorded at the last build (the designation moving from one seat to another
  leaves "some player is the monarch" as it was).
- **The codes that read a seat** (`LIFE_AT_LEAST`, `LIFE_OVER_START` and the like). The
  pull tests the seats' dirty bits, of the game's seats only: the setup of a two-seat game
  in a four-seat store marks all four, and no refresh takes a bit of a seat past the count.
  `chars` takes the this-turn tallies' facets once it has walked, since no view's refresh
  reads them; `sba_cand` takes the facets it reads. A seat bit left set rebuilds at every
  pull.
- **`DURING_YOUR_TURN`** is compared as state: the header holds the active player `chars`
  last walked with (`ce::head::ACTIVE_SHIFT`), and the pull walks again when another
  player is active. The dirty bit of seat facet `TURN` would not do: every pass of
  priority writes it.
  While neither that player nor the static's source moved, the static counts
  nothing and reaches each permanent as an unconditional one does, so a walk for
  another change leaves its members alone (`chars::seed::history::turn_only`).
- **A scope that reads the per-object history flags** is recorded as `TURN_HISTORY`. A
  fold that writes a flag marks a seat's tallies or the slot, and a rollback marks the
  slot. While a tally bit is set the battlefield is in R: the flag decides whom the
  effect reaches, so a permanent that was or is now in the scope is walked.
- **A class decided at the build** (`SOURCE_UNTAPPED`, `SOURCE_ATTACKING`:
  `dyn_code::BUILD_TIME`). While the condition is false its source has no entry, so the
  quiet test reruns the build when any slot is dirty in a slot input, counters aside: a
  source that leaves or turns can drop the class unseen. A class the walk decides keeps
  its source's entries, so the tests made for every static find the source, and no other
  permanent's move reruns the build.
- **A code with no class** (`dyn_code::OTHER`) rebuilds at every pull, the rule a new code
  starts under until its reads are written down.

A pull that finds nothing moved keeps that answer with the generations of all it
depends on (`derive::dynamic`). Until one of them moves, the next pull is answered from
them before any store region is looked up, and a reader that asks whether a pull would do
anything (`derive::fresh_or_answered`) hears no, as on a board with no such condition.

A program with no dynamic condition
never takes that path. `CONTROLS_AT_LEAST` carries `FULL_WALK` and packs its code and
static index into `CeEntry.reserve`, so `chars` walks the entry's members and reads the
battlefield's committed entries from the walk, and decides the condition inside
`Walk::live` against layer-4 types and layer-2 control.
A count of names or controllers alone, final before layer 4, may gate a layer-4 effect too, and that effect depends on none there.
A layer-4 effect gated on a count of card types is a dependent of every layer-4 provider whose trial
application would make the count hold: it waits for them whatever the timestamps (CR 613.8a),
the condition is final after layer 4 (CR 611.3a), a loop of such waits falls back to timestamp
order (CR 613.8b), and a multi-part effect whose first part failed the count applies no later part.
`LIFE_AT_LEAST` and `LIFE_OVER_START` are packed the same way and read a seat, not a
slot: the first compares the controller's life total with `n`, the second compares it
with `n` over the starting life total the seat facts record (`START_LIFE`,
`gx_state::facts`, CR 611.3a, 119.1, 103.4), so both carry `FULL_WALK` and both re-walk
`chars` when the seat's `LIFE` or `DESIGNATION` facet moves: they share one wake bit with
`MAX_SPEED` and `HAS_DESIGNATION` (`SEAT_LIFE`).

**A tree of conditions** (`COMPOUND`): "as long as it's your turn and you control four Mountains",
"unless an opponent has ten or less life". The row's code says only that its condition is the tree
`Program::static_cond_tree` gives: a `gx-prog::cond_tree::Tree` of "and", "or", "not" and "some
player of a group", whose leaves are rows of the codes above with their argument and filter. The
tree knows no code and allocates nothing; it has at most `MAX_NODES` (12) nodes and `MAX_DEPTH` (5)
levels, and a larger one is refused as the card compiles (`engine:static tree size`).

- **Where it is decided**: in the walk (`chars::scope::compound`), each leaf by the evaluator a
  static of that code alone uses. A leaf decided at the build, or with no class, is refused by name
  (`engine:static tree leaf ..`), and every part of the static sits in layer 6 or later, so what the
  leaves read is final when the tree is asked (CR 613.1, 613.8) and no effect waits on it.
- **What wakes it**: the wake bits of its leaves, recorded together by the build. A reader that
  looks at entries by their code asks a tree's leaves instead (`ce::cond::any_code`).
- **What a payment changes**: a tree that reads permanents, a hand, a graveyard or life is refused by name
  (`engine:static tree changed by a payment`) unless every part of the static says only how its object
  attacks, blocks or untaps, which no cost reads. Beside such a tree the payment search can run out of real
  steps before it finds the way to pay ([05](05-cast-resolve.md), "Real steps inside a listing"; #7638, #7780).
  A tree or a designation beside a part about other objects than its source is refused too
  (`engine:static for others ends in a payment`): the search takes the end of that part for a change that a
  cost could feel, and offers a creature for a sacrifice that loses the payment (CR 601.2g, 611.3b).
- **"Some player"**: the condition below is asked of each player of the group in turn, who stands as
  its "you" (CR 109.5). The players are those in the game (CR 800.4a), so the tree also wakes when a
  player leaves. A condition of the source or its host is refused there.

### Worked example: six effects on one creature

An invented 1/1 flyer, worked by hand from CR 613 and 113.10 (not measured); the grant-then-loss half is
exercised by `scenarios/113/a-real-granted-ability-and-a-later-loss-of-all-abilities.scn`. The walk runs
layer by layer across the objects being refreshed, in the order of "Layers and sublayers" above.

<details>
<summary>Full table: the example, layer by layer, 8 rows</summary>

| Layer | What applies | The object after it |
|---|---|---|
| 0 | the printed face | 1/1, flying |
| 1a | copy effect (ts 1) | 3/3, vigilance, a trigger (flying is replaced) |
| 6 | grant (ts 2): a trigger | 3/3, vigilance, own trigger, granted trigger |
| 6 | loses all abilities (ts 3) | 3/3, no abilities (grant dropped, 113.10b) |
| 6 | gains haste (ts 4) | 3/3, haste only (later than the loss, 113.10c) |
| 7b | set base P/T 0/1 (ts 5) | 0/1, haste |
| 7c | other creatures +1/+1 (ts 0) | 1/2, haste |
| 7c | one +1/+1 counter | 2/3, haste |

</details>

The copy replaces the printed values, so the flying is gone. "Loses all abilities" removes everything before it,
including the granted trigger; the haste granted later stays. A set-base effect in 7b runs before a bonus in 7c
even though the bonus is older.

### Read-sets and write-sets

<details>
<summary>Full numbers: read-sets and write-sets, 10 rows</summary>

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| `ZoneMove` event | none | `ZONE`, `TIMESTAMP`, `CE` (the moved slot's bit cleared in every locked set) |
| `Attach` event | none | `ATTACH`, `TIMESTAMP` of the attached Aura or Equipment |
| `TurnFaceUp`, `TurnFaceDown`, `SetFace` (transform, convert and the other face-change codes, D5) | none | `CHARS_BASE`, `TIMESTAMP` |
| `AddCounters`, `RemoveCounters` | none | `COUNTERS`, keyword-counter stamps |
| `CeAdd` (resolution of a continuous effect) | `chars` of the targets (to lock the set) | `CE`, `TIMESTAMP` (its stamp, 613.7b) |
| `CeEnd` | none | `CE` |
| `ce` refresh | `ZONE`, `INCARNATION` (an entry names its source as an object), `CE`, `COUNTERS` (the CR 122.1j hone counter's built-in part); chars fields `CHARS_ABILITIES`, `CHARS_TEXT` of sources | `ce` entries, layer orders, member sets |
| `derive` walk | `CHAR_INPUTS` of R, `ce` | `chars` entries of R: their view generation and changed mask, over the chars fields `CHARS_COPY`, `CHARS_NAME`, `CHARS_TEXT`, `CHARS_TYPES`, `CHARS_SUBTYPES`, `CHARS_COLORS`, `CHARS_ABILITIES`, `CHARS_PT`, `CHARS_CONTROLLER`; no store facet (D12) |
| an effect part | its filter's `chars_reads`, `self_reads`, `ctx_reads`, `board_reads`; its value's reads | its layer's chars fields only (`chars_writes` in [02](02-ir-program-filters.md)) |
| duration check in `act` | each "for as long as" condition's reads | emits `CeEnd` through `act` |

</details>

### Incremental behaviour

![The incremental refresh loop: input test, seed, walk, diff, new members](img/06-layers-incremental.svg)

"Inputs" are the `ReadIndex` and `CHAR_INPUTS`; when the write-set meets
neither, `chars` is untouched at the cost of one AND. After a commit, the views
that read the changed chars fields refresh when next read.

R is seeded from the dirty summary
([03](03-events-journal.md#incremental-behaviour)): the slots whose summary bit
is set and whose mask meets `chars`' slot inputs, found a summary word at a
time, so a one-slot change reads one word and one mask; the 64 masks of a summary
word are read as one fixed block, so the per-bit test carries no bounds check (a
short last block reads each mask singly). The scan, the walk
and the commit stop at `derived`'s slot high-water mark (no slot past it is
ever dirty), and a refresh that only patches status bits commits nothing, so a
one-slot refresh costs the slots in use, not S.

**A counted size's reach.** A part with `Op::SetPtCount`, `Op::ModPtCount` or a
`CONTROLS_AT_LEAST` condition reads other objects' walked entries after the walk
(604.3, 613.4a): the seed adds every full-walk entry's source, its locked set or
named object, an attached part's host, and the battlefield slots its scope
reaches (`seed::counted_reach`, testing each committed entry the way the walk's
`scope_ok` does), so exactly the slots that can take the counted P/T are walked.
`seed_walk` gives every other battlefield and graveyard slot its committed entry:
no input changed there, so it is what a fresh walk would give it, and the three
counters keep reading `walk`. A status-only patch on a battlefield slot the
scope does not reach is kept. A reach the seed cannot decide before the walk (a
started multi-part effect's fixed set, 613.6; a dependency among layer-2 control
entries, see "Header bits") still puts the whole segment in R, except a
multi-part effect whose every part names one object (itself, what its source is
attached to, or a characteristic-defining part, with no locked set): its fixed
set can hold only that object (`seed::names_one`).

**A slot no count reads.** A counted size and a static condition read the
battlefield and, for a few, more: the length of a hand, the graveyards, the cards
exiled with a source (a commander, in every zone), never an ability or a spell on
the stack. `unread::zones` takes the zones the board's own entries and recorded
conditions read; the battlefield and exile always count as read. A condition code
names its zone mask in `gx-prog::static_cond::gate` (read through
`static_cond::zones`); an unlisted code reads every zone. Codes
that share a `dyn_code` bit read the zones of all of them, but for the hand and the
graveyard gates, which the entries tell apart. A dirty slot
whose committed entry and whose store slot are each in none of them, or free,
moves no count (`seed::unread`). So beside a count of the battlefield a card drawn,
cast or discarded is walked alone, and `derive::dynamic::dirty` passes it over.
Both ends are compared because a freed slot may have been a permanent at the last
walk. A walked card may have a counted size itself, so `seed_walk` still loads the
entries the count reads. An added entry, a seat that left or came back, or
`CONTROL_REACHED` takes the counted reach as before. The departed seats are
compared with the ones the last such walk saw (`ce::head::LEFT_SHIFT`): the facet
a departure marks is written by every draw too.

**The wide reach waits for a reason.** A live removal of abilities (613.1f) and a
dependency pair (613.8a) put every slot an entry can reach in R, because one
change may alter who else is affected. They do so only when such a change
happened, by the same test as a counted size (`unread::counts_moved`): an entry
came or went, a slot changed in a zone a count reads, a seat left, or something a
dynamic condition reads did. A status-only
change is none of these unless a scope reads the status (`STATUS_SCOPE`), so a tap
is patched. An object off the battlefield takes effects from itself and from records
that name it (611.3a), and its own slot is walked, so the order of the other effects cannot
change it.

**An entry that reaches nothing.** A one-part effect whose one object is not in R,
or whose scope is filtered while R holds no battlefield slot, writes nothing, so
the walk passes it before it decides its condition or its count
(`Walk::reaches_none`). An effect of several parts goes on: its first part fixes
the members and the condition the later ones use (613.6).

**One pass for every source that counts the same objects.** A counted P/T part
applies in layer 7, when control, types and subtypes are final for the walk
(613.1b, 613.1d, 613.4), so the walk keeps its last count by seat
(`scope::count::BySeat`) and answers each source from it. A count with a subtype
reads each candidate's subtypes, so it is kept for the seat that asked only; a
count with another test is taken as before.

**A linked card.** The row that links an exiled card to its source (607.2a) may
be written after the walk that saw the card enter exile, and it marks its owner
in facet `LINK`, which is in no stamp of `chars`. While a condition reads those
cards, the pull tests the facet itself (`dynamic::link_moved`), for the rows such
a condition can read; the walk takes the bits, which owes the slots to
`repl_index`.

**Layer 2's "you".** A control effect's controller (the "you" of "you
control enchanted creature", CR 613.1b) is read from its source's walked entry
*as layer 2 stands when the effect applies*. Under CR 613.8a, a control Aura's
effect depends on a later layer-2 effect that changes the Aura's own
controller, so the target dependency graph would order the later effect first
and give the enchanted permanent to the Aura's new controller. `chars::dep`
does that when the header's `CONTROL_REACHED` bit is set (see
[Approximations](#approximations)); both walks read the Aura's controller the
same way, from the source's walked entry. A walk over R
with any member puts the source of every layer-2 entry in R only when the
header's `CONTROL_REACHED` bit is set (see "Header bits" below): a source that
no other control entry can reach keeps the controller it was committed with, so
one control effect adds nothing. `ce` decides the bit at build, from layers 1
and 2 only, so it costs nothing when no control effect is in play; when an
attachment moves while `CONTROL_REACHED` is set (or on a layer-2 entry's source
while `CONTROL_ENTRY` is set), `ce` rebuilds to re-decide it.

**Rollback.** A rollback sets dirty what the forward event set dirty, from the
restored bytes: a restored `attached` link sets the host it names before and
after dirty (`hosts_moved`, the function `emit` uses for `Attach`, `Unattach`
and zone moves; a host whose chain the edit did not write holds no changed
byte of its own), and restored game fields set the game's seats dirty with
`GameSetup`'s write-set (`setup_seats`).

A commit whose entry
differs in a chars field sets that slot's bit in the **`chars` moves** (01 "slot
summaries"), which `sba_cand` reads and clears
([09](09-sba.md#incremental-behaviour)); a commit that changes only status bits
(a tap) sets none.

When some commit moved a chars field, the refresh bumps the **`chars` output
generation** (view word 9, `derive::CHARS_OUT`); views that depend on `chars`
put that word in their stamps instead of `chars`' own generation, so a `chars`
refresh that moved no field (a tap) leaves them fresh and their fresh-mask bits
set.

`chars` takes every dirty bit it reads at once; the views that read the same
bits and are stale are told through their owed sets, not by `chars` leaving the
bits set ([03](03-events-journal.md#incremental-behaviour), "The owed sets").
A commit that flips an entry's `LOST_ALL` flag (a removal of abilities, CR
613.1f, begun or ended) records the slot in the owed set of `trig_index` and
`repl_index`: they read that one bit of `chars`, so a refresh that moved other
fields does not rebuild them.

**Rows that move with their cards.** A search redeal may move a hidden library
or hand slot's committed row to the slot that received its card, instead of
re-deriving it, when a guard holds ([`chars::adopt`](../../crates/gx-view/src/chars/adopt.rs)):
both slots are live and in one library or one hand, agree in every field
`chars` reads besides the card's identity (owner, controller, status, counters,
attachments, face state), owe nothing to any view (no dirty bit a built view
reads, no owed-set bit), hold no granted abilities, and are not pinned (`pinned`
folds the owed and granted tests into the same pass as the pins, so `row_moves`
reads no `derived`), that is
not the source of a `ce` entry that stays put or of a record, not a locked member (CR 611.2c) and
not named by a trigger or replacement index (CR 604.3). A slot whose `ce` entries are all
characteristic-defining parts of an unconditioned static with no scope of its own (CR 604.3, 613.3;
`ce::relocate`) is a rider, not a pin: its entries go to the new slot with its card
(source, timestamp, then walk order and numbers again, the order of two such entries of one
timestamp being their sources' slots), and a deal that could not move a rider's row
marks the slot dirty, so `ce` is rebuilt whole. A card dealt to the slot it came from keeps its row.
The adopted row keeps the slot's `gen` as a commit does (up by one, a
wrap bumps the epoch), with `changed` naming every field (a superset: an image of a row clears it),
but sets neither the `chars` moves nor an owed set, since
the guard proved no dependent view holds anything for either slot; `adopted`
then bumps the `chars` output generation and clears its dependents from the
fresh mask. A redeal judges each slot once per root (`plain_slots`: the slots that
agree with their owner's first hidden slot) and each pair from two bits. The row equals what a rebuild writes (invariant 8 is unchanged);
`tests/adopt_rows.rs` and gx-search's `tests/deal_rows.rs` check it against a rebuild.

Keyword counters (CR 613.7c) apply in layer 6 at their own timestamps: before
each non-CDA layer-6 entry, those stamped since the previous one; a CDA, which
sorts first whatever its timestamp (CR 613.3), moves no window; the last window
includes the stamp `u32::MAX`.

Status bits in the signature (tapped, attacking, token, phased out) copy from
store facets on the next read of the slot and never start a walk unless a `ce`
filter reads them (the `ReadIndex` says so). `emit` only sets dirty; it never
writes `chars` (D4).

#### Pull order and staleness (`gx-view::derive`)

`derive` refreshes the stale views in the read view's dependency closure in
view-id order: `ce` 0, `chars` 1, `trig_index` 2, `repl_index` 3, `sba_cand` 4,
`mana_potential` 5, `cast_cand` 6, `seat_view` 7 (D4). A view is stale when its
view generation is 0 (not built in this game epoch) or its **input stamp**, the
wrapping sum of its input facets' generations, has changed since its last
refresh; a fresh view costs one compare.

The stamp is exact because generations only go up (D11) and every set-dirty in
`emit` and rollback bumps the same facets. Before any stamp, a pull tests the
**fresh mask** ([03](03-events-journal.md#incremental-behaviour)): when the bits
of the whole closure are set it returns at once, with no store read and no
layout check; the layout checks then run only on the refresh path.

#### Shared dirty bits

One facet's dirty bits can feed several views. A view
clears a facet's dirty bits only when every other built view that reads that
facet is fresh, so no reader misses a write. A bit left set is only re-tested at
the next refresh, which costs a test and changes no result.

**Which slots a rebuild asks.** A rebuild visits slots in ascending order, so entries
keep their numbers (613.7). When no card has a static that works off the battlefield, it visits
only the battlefield, stack, exile and command segments. Otherwise it visits every slot, but asks the program for the statics of a card in a
library, a hand or a graveyard only when the program names the card
(`Program::statics_off_field`): some face of it has a static that works off the
battlefield (CR 113.6b, 604.3). Any other card there has no static that functions
where it is, so asking it would add no entry.

**Quiet refresh of `ce`.** A stale `ce` keeps its entries and header when a
rebuild would write the same bytes: it was built before; no record or locked
set was written since (view word 10, the **record-write count**, which `emit`
bumps on `CeAdd` and `CeEnd` and rollback on every record, free-mask or
locked-set restore, equals view word 11, the count at the last build; the
`CE` facet cannot say this, being in every zone move's write-set); no static
entry's source has a dirty non-attach input; no slot with a dirty non-attach
input has a static that functions in its zone (CR 604.5, 604.6); no slot with a
dirty controller or zone moves the header's control bit (`CONTROLS`, "Header
bits"): its `ctl_base` set under a clear bit, or clear under a set bit that no
layer-2 control entry holds; while `CONTROL_REACHED` is set, no slot is dirty in
`ATTACH` (and while `CONTROL_ENTRY` is set, no layer-2 entry's source is dirty
in `ATTACH`), so attachment moves re-decide `CONTROL_REACHED` while boards with
no control entries stay quiet; and, while some live record has a locked scope
(CR 611.2c), no slot is dirty in the non-attach inputs, since a zone move takes
the moved slot out of every locked set (CR 400.7) and the header checksum may
read the sets, unless the sets are read as the last build read them: no
`RISKY` header bit is set, the checksum a fresh sum gives equals the header's
(it holds only the records that cannot change narrowly) and each record
entry's off-battlefield flag equals its set's now (`locked_as_built`, asked
once, out of line). A condition decided at the build (`dyn_code::BUILD_TIME`)
leaves its source with no entry while it is false, so while its code is recorded
a slot dirty in a slot input is loud only if it is or was a source
(`was_or_is_source`): it has such a static now, or the `chars` entry the last
build committed put it outside library, hand and stack. A permanent that enters
is none; one that stood on the battlefield and leaves is, unless looked up. A
condition the walk decides keeps its entries true or false, so a source's own
tap moves none. The test walks the dirty summary, never S. A game with no
statics and no resolved effects never rebuilds `ce` after its first build.
`incremental_oracle` proves the gate against a rebuild from zero, with
statics, a CDA working in every zone, and plain and locked records.

**What a rebuild of `ce` tells `chars`.** A rebuild that is not quiet builds
the new entry list beside the old one and compares them in walk order
(`ce/delta.rs`). The header's flags then say how much `chars` must walk.

![How a new ce list is compared with the old one to choose no flag, narrow or wide](img/06-layers-dirty-bits.svg)

A **narrow** diff covers statics and resolved effects that were added or
removed and that change no control, remove no abilities, copy nothing and carry
no `full_walk` (`narrow_entry`). For each, the **delta set** (S bits in `ce_orders` at byte
offset 16) gains the slots the entry reaches: the host of an attached part, the
source of a self or characteristic-defining part, else every battlefield slot. A
second set (**added**, S bits at offset `16 + S / 8`) records sources whose
every entry is new, which `chars` has never walked with: the seed skips its
controller comparison for them (CR 613.1b). The seed adds the delta set to R as
extra members. A removed effect's locked set (611.2c) is cleared with it, so for
one the delta set gains every battlefield slot, where its members were; an entry
whose set held an object elsewhere says so (`flag::OFF_FIELD`), and its end walks
every slot. A change in the checksum of the live records'
bytes also makes the diff wide.

A **wide** diff is any other: R is then every slot an entry can reach, and the
delta set gains what the old entries reached. No other slot can move: one that is
not dirty and that no entry reaches, before or after, keeps its layer-0 values.
The seed widens R the same way when a source's controller, or a control effect,
moved. Only a refresh from zero, or one whose new list went over the old one
(`UNKNOWN`), walks every slot. `chars` clears the flags and both sets
(`16..16 + S / 4`) when it consumes them. A third S-bit set,
**`REACH_SRC`** (at offset `16 + S / 4`), is rewritten from the final entry list
at every build and preserved by `take_changed`: bit `si` is set when some live
entry has `scope == NONE` and is not a CDA with source slot `si`. When no
layer-2 control entry is live, the seed's widening test intersects the dirty
summary with `REACH_SRC` a 64-bit word at a time instead of scanning every entry.

**A removed counted CDA is narrow.** `narrow_entry` also takes a removed
characteristic-defining static that carries `full_walk`. It applied to its
source alone (604.3, 613.3), so the delta set gains that one slot. The seed's
counted reach walks whatever still counts.

**A live removal of abilities walks what the entries reach.** While some entry
removes all abilities (`REMOVE_ALL`, CR 613.1f), whether a static exists at a
layer depends on its source's walked abilities (613.6), and a source that loses
or regains them changes every object its statics reach. So R holds every slot
an entry can reach (`chars::seed::reached`), not every slot: the battlefield
segment; the graveyards and the stack once a static's filter names one of them
(611.3a; the compiler refuses a static scope in any other zone, `engine:static filter zone`);
every entry's source, which its self-only and characteristic-defining parts
reach in any zone (604.3, 113.6) and whose own walk decides 613.6; the object
that source is attached to (301.5f, 303.4m); and each locked set's members and
named object (611.2c). A slot outside them is off the battlefield, is not
dirty, and no entry reaches it, so its committed entry is the one a walk of
every slot gives it. A static scope that reaches another zone must widen this
set first. A static with a condition on the turn or the board (`counted_reach`)
takes the same zones: "during your turn, cards in your graveyard have
flashback". `remove_all_reach` checks it against a rebuild from zero.

A dependency pair in layer 4, 5, 6 or 7 (613.8a) takes the same R: its trial must
see every object a provider reaches, and those are the slots above, never a
library. `dependency_reach` checks it the same way.

Layer 4's bit stays clear for a pair the compiled scopes prove independent
(`ce::apart`): both are statics whose filter says "you control", they have two
controllers, neither has a condition on the board or reads attachments, and
nothing in play changes control. Each then reaches and reads its own player's
permanents only, controllers are fixed before layer 4 (613.1b), so applying one
changes neither what the other applies to nor what it does there. Two
controllers alone prove nothing: an effect that says "all" or "each" reaches the
other player's permanents, and its pair is kept, as is one with a basic land
type set that reaches the other's source (305.7).

<a id="header-bits"></a>**Header bits.** The `SPECIAL` word (u32 at byte offset
8 of `ce_orders`) is written at every build, so a refresh tests one word and
never decodes the list. Bit 31, `READS_HAND_STACK`, says that a counted size or
condition reads a hand or the stack (`unread::zones`); a cast's listing tests it
before it judges targets with the card on the stack (05, CR 601.2c), and only
when the program says some static may read either zone (`Program::has_hand_stack_reads`,
read once with the environment), so a program without one pays no read per card.

The move of a card from a hand to the stack changes only what a hand or the
stack count reads, so the listing then asks what that can write
(`chars::hand_stack_writes`): power and toughness when every such part is a counted
power or toughness and no part or condition reads power or toughness; the
source alone when the part is a characteristic-defining or self-only one;
every field otherwise. It tries the move only when the in-hand test passes (the
listing refuses a cast that fails it whatever the stack gives) and a target
filter reads a field written (or X, an earlier target or a computed operand),
and, for the power-or-toughness case, a counted object is in a zone the target
takes candidates from. A candidate is judged by its characteristics, zone and
status, and the card is never its own candidate, so with none of these the stack
has the candidates the hand has (CR 601.2a, 601.2c).

<details>
<summary>Full numbers: header bits, 6 rows</summary>

| Bit | Value | Set when | Read by |
|---|---|---|---|
| `REMOVE_ALL` | 1 | some entry removes all abilities (CR 613.1f) | the seed's widening test: R is every slot an entry can reach (the battlefield, every entry's source and the object it is attached to, every locked set and named object), whatever is dirty |
| `CONTROLS` | 2 | some entry changes control, or a slot's `ctl_base` is away from its base | control follow (`ce::controls`), and the quiet test of `ce` (a dirty slot whose `ctl_base` flips it) |
| `COPY` | 4 | some entry is a layer-1a copy (CR 613.2a) | `chars::copies`, which `act_sets` and `trig_index` call to decide whether a slot's abilities come from a copied face |
| `CONTROL_ENTRY` | 8 | some layer-2 `Control` part is live (only layer-2 `Control` parts set this bit; any `Control` part sets `CONTROLS`) | the seed's widening test (runs the entry loop only when set), the quiet test, and the build, which sets `CONTROL_REACHED` only when this bit is set |
| `CONTROL_REACHED` | 16 | a static control entry's source can be reached by another control entry | the seed: when R is not empty, every layer-2 source joins R; and the quiet test of `ce`, which rebuilds to re-decide the bit when an attachment moves while it is set |
| `FULL_WALK_ANY` | `1 << 17` | some live entry carries `flag::FULL_WALK` | the seed's widening test: R is the counting sources, their locked sets and the battlefield slots their scopes reach, without scanning the entry list; `seed_walk` gives the rest of the battlefield and graveyard segments their committed entry, so the count reads them without a walk |
| `head::KEYWORD_SCOPE` (`FLAGS` bit 4) | `16` | some layer-6 entry's scope filter reads a keyword (`delta::keyword_reached`) | `walk_entries` at layer 6 (`dep::needs_counter_order` checks whether R holds a matching keyword counter and routes the run through `dep::order`, CR 122.1b, 613.7c, 613.8a) |

</details>

An effect whose filter or value reads a field that its own layer or a later
layer writes, outside a candidate pair, carries `full_walk`: when it is live,
R is every object in its scope. Compile reports each such effect; the expected
count in real decks is small and is measured.

### Cost and allocation

<details>
<summary>Full numbers: cost and allocation, 7 rows</summary>

| Transition shape | Work |
|---|---|
| no write meets `ReadIndex` or `CHAR_INPUTS` (priority pass, mana tap with no tapped-filter effect) | one 64-bit AND |
| a vanilla creature enters, no effects reach it | R = 1; one walk of 11 layers with no live entries; one test per live entry whose filter could take it; one signature build |
| a lord enters | R = 1 + its members; one pass over the battlefield segment (one signature test per object) fills its member set, once |
| a land enters under a counted pump | R = the land + the pump's members; the rest of the battlefield and the graveyards take their committed entry, so the count needs no walk |
| a creature enters under 3 lords | the creature is tested against the live entries (3 hits); no scan |
| an anthem with 200 tokens on the battlefield | 200 member bits and 200 entries in R; no cap (D9) |
| any refresh while an ability-removing effect is live | R = the battlefield, the entries' sources and what they are attached to, and the locked sets; libraries and hands keep their committed entries |
| two type-changing effects in one layer that interact | cluster joins R; one trial per candidate pair per pick |

</details>
<a id="control-follow"></a>**Control follow** (CR 613.1b, 110.2, 302.6,
506.4; w5-attach3). Layer 2 decides control; the store's `CONTROLLER` follows
it so the folds that depend on control (summoning sickness and its clear at
turn begin, removal from combat) see it.

![The control sweep before a state-based check](img/06-layers-control-sweep.svg)

- Where: `gx-core::control::follow::sync`, at the top of `sba::check`, so it
  runs at every 117.5 hook and at the cleanup's 514.3a check: after every
  batch that can change a layer-2 result and before any player receives
  priority or the turn moves on. It performs no state-based action, so a
  cleanup that only returns control gives no priority.
- The turn start: after the seat's "until your next turn" durations end,
  `follow::sync_as_turn_begins` runs a second time, inside the turn-begin
  window. Its `ControlChange` rows carry `AS_TURN_BEGINS`, so the fold clears
  the returned permanent's sickness: the control came back as the turn began,
  before the turn's first step (CR 611.2b, 302.6), and `TurnBegin`'s clear ran
  before the durations ended.
- Gate: `ce`'s header `CONTROLS` bit ([`ce::controls`]), set at build when
  an entry's part is `Op::Control` or a slot's `ctl_base` is set. The store
  cannot keep the count: a static's ops live in the program, which the folds
  do not read.
- Phased out: the walk skips a phased-out permanent, so its store controller stays
  the player it phased out under, whatever happens to the effect that gave the
  control (CR 702.26a, 702.26d). `phasing::untap` reads it.
  Two follow layer 2 while they are out: one whose wait for a departed player is over, so its
  controller has it before the next turn begins (CR 702.26n, 302.6), and one that no player in
  the game controls, which is exiled (CR 800.4c).
- Back while phased out: in a turn's first untap step, as phasing meets what is out (CR 502.1), or
  where that step is skipped, `follow::while_out::turn_began` marks each phased-out permanent that layer 2 gives back to that player, its base controller, with
  the facts bit `HELD_WHILE_OUT`. The `ControlChange` that follows once it is phased in
  then clears its sickness (CR 302.6, 702.26d), and the next walk clears the bit. Without
  it nothing in the state says whether the borrowing ended before or after that turn began.
  An Aura that is out with the permanent and gives control of it has not ended, so it is
  not marked. A borrower whose own borrowing shows again under one that ended gets no mark:
  the permanent is new for them until their next turn begins. A store saved without the
  bit plays on as if none was marked.
- Stamp: after a pass that found nothing to move, the sync stores
  `CHARS_OUT + gen(CONTROLLER)` in the last 4 bytes of `sba_cand`
  ([`sba_cand::follow_seen`]). Both generations only go up, so while the stamp
  still matches — read after the `chars` pull, on the first pass of a call —
  nothing a walk could find has moved and the walk is skipped; a pass that
  emitted rows leaves the stamp alone, and its rows move `CONTROLLER`, so the
  next call walks once and stamps.
- Base: the slot's `ctl_base` (seat + 1) is the controller layer 0 seeds
  while the store controller follows an effect away from it (110.2). The
  `ControlChange` fold saves it on the first change away and clears it on the
  change back, so an ended effect returns control by the same walk.
- 110.2a: a resolving permanent spell keeps its controller through the
  stack-to-battlefield `ZoneMove` (`zone::reset_transient`).
- Cost: with no control change in the game, one `ce` pull (the `sba_cand`
  pull needs it anyway) and one header bit per check; with one, a walk of the
  used slots (a zone compare, a `chars` controller read per permanent) at the
  first check after a stamp moved and one `ControlChange` per permanent that
  changes hands. `ce`'s build pays one byte read per slot for `ctl_base`.

No allocation: `ce`, `chars` and the spill pool are fixed arrays in
`derived`; the walk's work copies come from `Scratch` (D2). Instruction
counts per transition are measured from day one by `gx-bench` against these
shapes.

### Invariants and verify

The `verify` feature is not built. Today the rules monitors ([invariants](00-invariants.md)) and
debug checks run in its place. As designed, under `verify`, after every transition: rebuild `ce` from a scan of the store
(records, every object's statics in its zone), set R to every object, compute
every layer's dependency graph by trial application of **every** pair (not only
candidates), walk, and compare with the incremental `chars` and `ce` entry by
entry (members, order, values). A missed edge is reported as an unsound
candidate mask for the named pair of routine parts.

Undo restores the store only; it sets dirty the facets of every undone event,
so the next read re-derives R exactly as after a forward event. Asserts: every
`ChEntry` of an occupied slot is current when read; a locked entry's members are
a subset of its record's locked set; layer orders are a permutation of the live
entries; every member set equals a fresh signature scan; stamps are unique
within one store.

### Failure modes

<details>
<summary>Full numbers: failure modes, 13 rows</summary>

| Case | CR | Handling |
|---|---|---|
| Ability removed in layer 6 after its effect applied in layer 4 | 613.6 | the effect's started bit keeps all its later-layer parts live for the members fixed in layer 4 |
| A copy effect or text change creates a static during the walk | 613.6, 707.2, 612.2 | walk-made entry joins every later layer of the same walk |
| An object B's trial would bring into A's scope is outside R | 613.8a | potential scope with B's write bits cleared puts it in the cluster |
| LKI spill pool exhausted | none | capacity stall, counted; high-water mark reported per game |
| Ability removed before its first layer | 613.6, 611.3a | entry stays dormant this walk |
| Dependency loop | 613.8b | SCC; timestamp order inside, outside providers still respected |
| Text change rewrites the word that defines another effect's scope | 612.2, 613.8a | layer-3 candidate pair (text write meets filter text slot) |
| Static on an object in hand or on the stack | 604.5, 604.6 | `ce` refresh includes statics whose zone mask names that zone |
| Static's source left the zone | 604.7, 611.3b | no LKI: entry disappears with the source |
| Resolution effect's target leaves and a new object takes the slot | 611.2c, 400.7 | `ZoneMove` clears the bit; ObjRef incarnation fails |
| X in a resolution effect | 611.2d | value stored in `CeRecord.regs` at resolution |
| Simultaneous stamps for one player | 613.7m | a decision recorded in the blob (D15) |
| Pool exhausted (entries, member sets, locked sets, spill) | none | capacity stall, named and counted |

</details>

### Approximations

- **613.8 is built for layers 2, 4, 5, 6 and 7 (CR 613.8, 613.3, 613.7).**
  `chars::dep` orders layer 2's control entries when `CONTROL_REACHED` is set
  (a static control entry waits for a control entry that reaches its source
  and would give it another controller), layer 4's type and subtype entries
  when `TYPES_REACHED` is set (a type- or subtype-filtered entry waits for a
  same-CDA-class entry whose scratch trial application changes its scope
  membership), layer 5's colour entries when `COLOUR_REACHED` is set (a
  colour-filtered entry waits for a same-CDA-class colour-writing entry whose
  scratch trial application changes its scope membership, CR 613.8a, 613.1e),
  layer 6's ability entries when `ABILITY_REACHED` is set or when
  `head::KEYWORD_SCOPE` is set and a slot in R holds a matching keyword counter
  (an unstarted static entry—printed or walk-made from `Op::GrantStatic`—waits
  for a same-CDA-class `RemoveAll` entry that reaches its source and sets
  `LOST_ALL` on a scratch copy of that source, CR 613.8a, 613.6; `RemoveKeywords`
  is never a provider because `Program` carries no static-to-keyword link;
  keyword counters stay outside the solver's entry and group tables and act as
  providers through the existing timestamp window, so any number of counters
  orders without a counter cap or fallback, CR 122.1b, 613.7c, 613.8a; an
  unapplied `Op::GrantStatic` is asked through the entries it would grant on
  each object it reaches (depth 1; a nested `Op::GrantStatic` is refused
  uniformly at walk prep with a counted capacity stall), and any granted
  walk-made entries join the same solver loop in layer 6 and layer 7 as `ce`'s
  entries do, refilling when applying a group adds or revokes them, CR 113.10,
  613.8c), and layer 7's
  sublayers 7a–7d when `PT_REACHED` is set (a P/T-filtered entry waits for a
  same-sublayer, same-CDA-class P/T-writing entry—including walk-made granted
  statics—whose scratch trial application changes its scope membership, CR
  613.8a, 613.4; `+1/+1` and `-1/-1` counters still apply after the 7c entry
  run via `counter_pt`);
  loops fall back to timestamp order (613.8b), and waits are decided again
  after each application (613.8c); more than 256 entries or 64 distinct
  effects in a run is a capacity stall, while a trial over more than 32
  members runs again in windows of 32
  slots (`dep::trial::windowed`, #1994: a token army's anthem stalled four-seat
  games), each window's copies tried as one pass would. Layer 1a needs no ordering:
  a copy part reaches only its own object, so its membership never changes.
  Sublayer 1a is built: copy entries sort first, and the walk applies that run in
  timestamp order before the `layer::WALK` sweep (`chars.rs`, the leading `L1A`
  loop; `chars/copy.rs`; `ce::part::layer::built` lists `L1A`). Sublayer 1b
  is not a part entry: face-down profiles are the store's own (11). The
  player layer is not built (`ce::part::layer`). Of layer 3 only the names that an
  effect sets are built (`Op::SetName`, CR 612.8): its entries sort before layer 4's
  and ride that layer's sweep, so the walk has no pass for them; the text maps are not.
- **Power and toughness are `i16` (layer 7, CR 613.4, 122.1).** `chars` holds
  both as `i16` (`ch-entry` layout), and the counter step clamps the sum to
  `i16::MIN..=i16::MAX` (`gx-view/src/chars/members.rs`, `counter_pt`); the
  counters themselves count on to `0xFF_FFFF`. A game that reaches the bound
  (a creature near 32767 after repeated "put X +1/+1 counters on it, where X is
  its power" activations) is past any real result, so the engine keeps the
  type and the follower comparison excludes such a game as `i16-bound`
  (`tools/xengine/parity/parity.py`, #3015) instead of counting it as a
  difference.
- **A static filter comparing power or toughness refused in layers 1 to 7 (CR 613.8a).**
  `chars` orders layers 2, 4, 5, 6 and 7 by dependency (trial application,
  loops by timestamp, a re-test after each application, 613.8, 613.8a to
  613.8c), but the compiler still refuses a static filter that compares power
  or toughness in a layer 1 to 7 part (`engine:static filter compare`, see
  [Static scopes](#static-scopes)); a rules-layer part takes it. The walk
  enters the dependency path only when `ce` sets one of five header bits;
  `tests/dependency_gates.rs` derives seeded random boards with the bits as
  `ce` sets them and with all five forced open and compares every `ChEntry`.

## How the reference engines do it

![Layers ordered by dependency in each engine, gaussian highlighted.](img/06-layers-ordered.svg)

Layers and sublayers counted: 1a, 2, 3, 4, 5, 6, 7a, 7b, 7c, 7d (the ten that
can hold two effects). phase.rs omits colour and switch
([`has_dependency_ordering`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/phase-ast/src/types/layers.rs#L64));
Forge omits colour, modify and switch
([`CONTINUOUS_LAYERS_WITH_DEPENDENCY`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/staticability/StaticAbilityLayer.java#L47));
XMage orders layers 3 to 6; gorge orders layers 4 and 6.

![gorge rows by layer rule group, coloured by status.](img/06-gorge-layer-groups.svg)

| Group | Rows | Follow |
|---|---:|---:|
| 604 | 8 | 6 |
| 611 | 13 | 9 |
| 612 | 11 | 5 |
| 613 | 41 | 22 |

Of 613's 41 rows, 13 are partial (`refs.py --stats 6`), including 613.8 to
613.8c.

| Criterion | gorge | Forge | XMage | phase.rs | gaussian |
|---|---|---|---|---|---|
| Recompute scope | one object at a time, on demand; active list cached by event epoch | everything, every check | every permanent reset, every action | everything, with an entered-objects fast path | re-derive set R |
| How a dependency is found | trial match per object (layers 4, 6) | trial application of each pair | declared tags per effect class | effect-kind vs filter-reads predicate | candidate mask, then trial |
| 613.8c re-evaluation | no (coverage note) | yes: graph rebuilt before each pick | no | only for referenced-grant buckets | yes, candidate pairs only |
| Loops | timestamp when no progress | remove simple-cycle edges | partial, in layer 6 | SCC, timestamp inside | SCC, timestamp inside |

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|
| gorge | [`abilityDependencyOrder`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/chars/derive.go#L899), [layer-4 order](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/chars/types.go#L231), [`Engine.active`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/layers.go#L873) | Derives one object through all layers when asked; the sorted active list is reused while the event log and the continuous version stand still; walk-scoped memos cut repeats | partial | Dependency is simulated against the derived object's own match only, so one effect pair can order differently for different objects; layers 1, 2, 3, 5 and 7 use timestamp only; coverage marks 613.8 to 613.8c, 613.7a and 613.7c partial. |
| Forge | [`checkStaticAbilities`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameAction.java#L1076), [`findStaticAbilityToApply`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameAction.java#L1273), [cycle removal](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameAction.java#L1363) | Clears every static effect, then per layer repeatedly picks the next static by building a graph: for each pair it applies the other, checks whether the first's existence, affected cards or (control layer only) results changed, then undoes | partial | Dependency by trial is the most faithful test of the four, and the graph is rebuilt before every pick (613.8c). But effects from resolved abilities skip the graph; "what it does" is compared only in the control layer; colour and P/T modify sublayers have no dependency; every pick costs a trial per pair, and every check redoes all layers. |
| XMage | [`ContinuousEffects.apply`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/effects/ContinuousEffects.java#L973), [`applyLayer`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/effects/ContinuousEffects.java#L1167), [`isDependentTo`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/effects/ContinuousEffectImpl.java#L404), [`GameState.applyEffects`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameState.java#L674) | Resets every permanent and reapplies all effects after each action; dependency is a match between tags an effect class declares it has and tags it declares it waits for | partial | Tags are written per card class, so an undeclared interaction is silently timestamp-ordered; layer 2 is reapplied until control stops changing rather than ordered; no dependency in layers 1, 2 or 7; 613.8c not re-evaluated in layers 3 to 5. |
| phase.rs | [`evaluate_all_layers`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/layers.rs#L3685), [`flush_layers`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/layers.rs#L5641), [`order_with_dependencies`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/layers.rs#L10058), [`depends_on`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/layers.rs#L10695) | Resets every battlefield object to base and reapplies all layers, looping while durations lapse; a dirty lattice (clean, entered objects, full) allows an incremental pass only for entering objects after an escalation scan; dependency is a fixed graph from a kind-vs-filter predicate, ordered by Tarjan SCC | partial | The predicate marks a dependency whenever a type or ability writer meets a filter that mentions types or abilities, without checking that the application changes anything, so it can order independent effects out of timestamp order; colour and switch sublayers are timestamp-only. Its SCC handling of loops (members wait for outside providers) is what we take. |

## What we take and what we avoid

Take: Forge's trial application as the definition of "depends on", with its
graph rebuilt after each pick; phase.rs's SCC loop rule and its dirty lattice
idea, generalised from entered objects to any re-derive set; XMage's
flag-then-settle shape for durations. Avoid: full rebuilds per check (Forge,
XMage, phase.rs full path), declared dependency tags (XMage), state-blind
predicates without a trial (phase.rs), and per-object dependency order
(gorge).

## Scenarios

<details>
<summary>Every scenario and what it proves: 17 rows</summary>

| Scenario | Proves |
|---|---|
| An effect that makes a creature an artifact and grants it an ability (layers 4 and 6) keeps granting after an earlier-stamped layer-6 effect removes its source's abilities | 613.6, effect id |
| A creature that becomes a copy of a lord (layer 1) pumps others in layer 7c in the same walk | 613.6, 707.2, walk-made entry |
| A creature lord and an effect that turns lands into creatures: the lands are in the cluster before the trial | 613.8a, potential scope |
| A creature with five granted abilities dies; a trigger reads its LKI abilities after the slot is reused | 608.2h, D17, LKI spill pool |
| "Can't have or gain flying" with an earlier timestamp than a flying grant: the creature has no flying either way | 113.11, the last entry of the layer |
| One slot changed 65,536 times in a loop: its reader still refreshes | D11, chars epoch |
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

</details>
