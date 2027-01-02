# Replacement and prevention

Every event batch is tested against `repl_index` before any member is written, so the common event pays one AND and one branch. At a choice the staged batch moves into a `Replace` frame.

An op never writes an event directly: it calls `act` with an event batch, often
of one. Replacement is phase 1 of 03's [batch
contract](03-events-journal.md#event-batches): every proposed member is tested
against `repl_index`, a view in `derived` whose buckets are keyed by 03's bucket
keys, (kind, qualifier), before any member is written. An empty bucket costs one
AND and one branch, so the common event pays nothing for CR 614 to 616. When
entries apply, `act` keeps the earliest CR 616.1 replacement class present, asks
the deciding seat when a choice is needed, and records each applied entry so it
never applies twice (CR 614.5).

At a choice the whole staged batch moves inline into a `Replace` frame,
16 bytes per event, because nothing in `Scratch` survives a decision
([D2](00-decisions.md), [D7](00-decisions.md)). Only after phase 1 does `act`
run look-back, `emit` and after-write ([D4](00-decisions.md)).

## Rules designed here

- CR 614 (replacement effects), 615 (prevention effects), 616 (their interaction).
- CR 120.4b and 120.4c: the replacement stages of the `DEAL_DAMAGE` op (drawn in
  [CR 120 Damage](../rules/120-damage.md)).
- Rule docs that point here: [614 to 616](../rules/614-616-replacement-prevention.md),
  [120](../rules/120-damage.md), [703 to 704](../rules/703-704-turn-and-state-based-actions.md) (704.5f and 704.5g regeneration and the 704.7 can't-lose replacements),
  [705 to 706](../rules/705-706-coins-and-dice.md) (706.2b roll modifiers).

## HLD

### Context

![How act probes repl_index, runs entries in a Replace frame and emits final events](img/07-repl-context.svg)

`gx-core::replace` owns the probe, the `Replace` frame and the entry routines;
`gx-view` derives `repl_index` from the program and the store. Shields are
canonical and live in the store ([D1](00-decisions.md)); the index only points
at them. Self-replacement effects (CR 614.15) never enter the index: they
compile as a branch of the proposing routine, so CR 616.1a holds by
construction.

### Flow

![The act loop over members and replacement entries, with the suspend and restart path](img/07-repl-flow.svg)

Members are replaced in batch order, each to completion. A modified member
is probed again with its applied set, so newly applicable entries appear
(CR 616.2) and spent ones drop out (CR 616.1f). Events an "instead" routine
produces join the batch right after their parent, keep its batch id and
inherit its applied set (CR 614.5). While no choice is needed the staged rows
sit in `Scratch`; at the first choice they are copied into the `Replace`
frame, and on resume the frame's rows are the batch. After phases 2 to 4 the
frame pops and the op, restarted at its pc, finds the result in its result
register and continues without probing again.

**Per-event cost.** The probe is one generation compare (is `repl_index`
current?), one AND of the kind bit against the index's u128 kind mask (and of
the zone-move class against its u16 mask for a `ZoneMove`), and one branch: about 4 instructions for an event nothing replaces. The observe step
costs the same against `trig_index` ([08](08-triggers.md)). With k candidates
the probe adds k signature tests (2 to 4 instructions each) and the residual
ops of those that pass, then one more probe per application.

### Decisions

<details>
<summary>Full numbers: decisions, 9 rows</summary>

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Who probes | `act`, before `emit`; `emit` only journals, writes, sets dirty and bumps generations | probe inside `emit` and suspend it | [D4](00-decisions.md): a suspended `emit` forces a mid-write resume; `act` restarts its op at a pc instead |
| Where applicability is found | `repl_index` bucket per 03 bucket key (kind, qualifier; `ZoneMove` by zone-move class), a u128 kind mask | scan every object per event (Forge, XMage); rebuild an index per event (phase.rs) | an empty bucket is one AND; CR 614.4 needs only entries that exist before the event |
| Self-replacement | compiled inline in the proposing routine | an index class sorted first | CR 614.15 says it is part of the effect itself; CR 616.1a then holds by construction; gorge does the same |
| Replacement classes | one 3-bit `class` per entry: can't, control, copy, back face, other | one flat choice | CR 614.17c, 616.1b to 616.1e; Forge's `ReplacementLayer` and XMage's ETB event split show the need |
| Who chooses | the decider diagram below | the event's player (XMage) | CR 616.1 |
| Applied tracking | an E-bit `applied` set in the `Replace` frame, inherited by child events | a global "has run" flag per effect (Forge) | CR 614.5, 616.1f; a per-event set survives nested replacements and forks |
| Suspension for a choice | the `Replace` frame on the control stack, the staged batch inline at 16 B per event; the op restarts at its pc | a callback into the seat; the staged batch in `Scratch` | `step()` must return at every decision, and a fork or an L1 blob at that decision must carry the batch ([D2](00-decisions.md), [D7](00-decisions.md)) |
| Prevention | same index; a shield is a store record with a remaining amount | a separate prevention pass | CR 615.1 and 616.1 treat both alike; [D1](00-decisions.md) puts shields in the store |
| ETB replacements | probe the entering object's own definition against its projected `chars`, built in `Scratch` | look only at objects already on the battlefield | CR 614.12; [D2](00-decisions.md) |

</details>

## LLD

### Data

![ReplEntry, 16 bytes](img/07-repl-entry.svg)

![Shield, 16 bytes](img/07-shield.svg)

![Replace frame at four seats, 64 + 16k + pad8(24m + 2p) bytes, drawn with one staged event, one run and four payload words](img/07-replace-frame.svg)

#### Sources

A slot's definitions are the program's for a real card: `Program::repl_defs(card,
face)` (`gx-view::repl_index::defs`), read only when the program answers
`has_repl_defs` true, so a program that serves none pays one flag test per slot
visited and a real card lists no entry. A real card's own shapes are lowered by
`gx-front::lower::replace` and compiled by `gx-compile::replace`; the two M1
shapes are the combat-damage prevention of the source and a gain-life amount
plus a constant. A reserved stub card id
(`repl_index::stub::FIRST` up) keeps its hand-built definitions in the stub
table instead, for the scenarios and the test card set. The slot's card and face
are what the entry is built from; the other tests (zone, phasing, face-down,
the `chars` layer-6 flag) are the same for both, so a program-served source is a
source the quiet test and the three refresh forms treat exactly as a stub one
(`build::lists`, `build::has_entries`, `build::may_hear`). `may_hear`, which answers which kinds the index could hear without a refresh, asks the same counter test as the refresh (`counters::lists`: a battlefield permanent with a shield or a finality counter), so a counter put on after the last build is heard (CR 122.1c, 122.1h).

While phase 1 runs, the staged batch lives in `Scratch` (`repl_ev` and
`repl_applied`, borrowed through `WorkParts` for one `Rows` scope and returned
on exit; nothing in `Scratch` survives a decision, [D2](00-decisions.md)).

The frame is variable-size: 64 bytes plus 16 per staged event at four seats, 104
plus 16 per event at eight, then the applied-set runs and the payload, padded to
a multiple of 8 ([04](04-control-stack.md)'s frame table). Rows before `cursor`
are final, the row at `cursor` is being replaced under `applied` and `cand`, and
the rest wait.

A waiting row keeps its own applied set (CR 614.5, 616.1f): an "instead" child
waits under its parent's set, so the frame stores, after the rows, `m` runs,
each a first row, a length and one E-bit set shared by that stretch of rows (24
B at four seats, 44 at eight); a waiting row in no run holds the empty set. One
run per "instead" is the common case, so a batch with none costs nothing; more
than 32 runs is a counted capacity stall.

<a id="packed-rows"></a>**Packed rows** (`gx-core::control::replace::packed`). When the
plain frame, or the question posed above it, has no room on the control stack, the
batch is written with header flag 1 and its rows packed; a batch that fits is
never packed, so its frame is byte for byte the plain one. The fixed fields, the
runs and the payload stay as they are. In place of the rows stand:

- four u16 words: the window's first row, its row count, the asked row's place in it
  and the bytes of the records;
- the window: the rows of the object asked about, 16 bytes each, so an answer is
  written in place as in a plain frame;
- one record for each other row, in order, padded to a multiple of 8: how many
  records back (at most 15) the row it is like stands, 0 for none, a u16 with a bit
  for each byte that differs, then those bytes. A record is never like a row of the
  window, which an answer changes.

An unknown header flag, a size that does not match or a record that is not whole is
a bad frame. The working rows are the limit that is left: 256 tokens that each ask one
question as they enter (CR 614.12a), three rows each, fill the 768 (`MAX_ROWS`). At four
seats the undo record is full before that, between 210 and 215 such tokens: a counted
stall. At eight seats, of more than the rows hold, as many are asked as fit, and the
others enter with nothing their text gives (`gx-core::act::entering::late::spare`): a
wrong result, but the game goes on. A batch from an older engine's save is judged by the
384 rows of that engine (`late::as_older`), so it goes on as it did there.

The batch's staged payload (03: the shuffle orders of its `Shuffle` rows, the
8-word records of its `ShieldAdd` rows, the header word and slot ids of its
`LibraryOrder` rows, and the records and locked sets of its `CeAdd` rows)
follows the runs as `p` u16 words, each `Shuffle`/`LibraryOrder` row's `c` and
each `ShieldAdd`/`CeAdd` row's `a` rebased to its words there, so nothing of
the batch waits in `Scratch` ([D2](00-decisions.md)); a `ShieldAdd`,
`LibraryOrder` or `CeAdd` whose words are not staged is a malformed batch. A
row whose words are staged gets its own copy, so rows that name one staged
slice hold one copy each, and the frame is sized on that count rather than on
the staged slice: a batch that aliases is never cut short by the smaller
staging tier. More than 256 words is a counted stall. On resume the payload is
copied to the front of `Scratch`'s payload staging.

A replacement that sends a card to a library stages a shuffle marker after the
card's own move (CR 401.3, 701.24a). Phase 3 settles it, once per library per
batch, after the last row of the batch that names a card of that library (a
move out of it or into it, or a draw from it), not at the marker: the shuffle
moves card identity between the library's slots, so a row written after it
would name a card no longer there. A batch that mills several cards one of
which is shuffled back writes every mill row, then the shuffle.

#### Entry numbering ([D17](00-decisions.md))

The frame's sets and the `ChoiceMade` action code name entries by their
`repl_index` number, so the number is pinned as a function of the store alone:
the battlefield's indexed slots in slot order, each slot's definitions in
definition order, those of the statics it was given in the order of its layer-6 grants (CR 113.10, 613.7;
`repl_index::given`), the slot's counter rules entries (122.1c, 122.1h), a
commander's 903.9b rules entry right after its slot's own
(a marked card in any zone but the command zone, [13](13-multiplayer.md)), then
the live shield rows in row order. A battlefield slot is
indexed when it is neither phased out nor face down and its `chars` entry has
not lost all abilities in layer 6 (CR 613.1f; `chars` is itself a function of
the store); the numbering and the refresh apply this one test, so a permanent
that lost its abilities shifts no number.

A refresh, in any of its three forms ("Incremental behaviour"), must produce
this numbering. Answering a frame pulls the index first, and every form writes
the slot entries in slot order and then the shield rows in row order, so no
rescan follows the pull in release builds: the frame never refuses an answer
for its numbering. Under `cfg(debug_assertions)`, `check_numbering` guards the
pull with `debug_assert!(gx_core::replace::numbering_ok(..))` and
`gx-view::repl_index::build` counts how many times each of the three refresh
forms (full, slots, shields) ran (`form_counts` / `reset_form_counts`, compiled
out of release builds) so tests prove every form runs and holds the pinned
order. `gx-core::replace::numbering_ok` (and `gx-view::repl_index::numbering_in_order`
for `gx-view` tests) stays the tests' oracle of the order, not a release
runtime gate. Keying by source ObjRef and definition index
instead was not chosen: an ObjRef does not fit the 24-bit action operand, and
every set would become a variable-length list. A departure renumbers the
entries under an open frame ([13](13-multiplayer.md#algorithms), CR 800.4a):
its rebuild translates the frame's applied sets transiently, by keys read
before the departure batch. A key is what the entry is (its source ObjRef,
shield row, routine, event kind, qualifier, class and flags, the flags
carrying the 903.9b `RULES` marker) and its place among the entries of the
same source and shield row with that same identity, so two identical
definitions still pair off in order. A departure that adds or removes another
entry of a surviving source (an ended effect of the leaver gives back its
abilities; a commander's 903.9b rules entry appears or goes) moves no key: an
entry that applied stays applied and one that did not is still offered
(614.5); the frame still stores numbers.

`repl_index` lives in `derived` and is rebuilt from the store and the program.
Every width scales with the seat count S: there are E = S/4 entries, and
per-slot arrays have one element per slot
([01](01-store-identity-zones.md#byte-ledger) gives S and the bytes).

<details>
<summary>Full numbers: entry numbering (D17), 7 rows</summary>

| `repl_index` part | Element | Count |
|---|---|---|
| `entries` | `ReplEntry`, 16 B | E |
| `live` | E bits | 1 |
| `bucket` | E bits | 128 dense bucket ids: one per bucket key in use (03; 67 today, `bucket::COUNT`), the top five (123 to 127) hold the refresh's kept words ("Incremental behaviour"), ids `COUNT` to 122 (56 today) are free for the deferred kinds (D24; [15](15-everything-in.md)) |
| `kinds` | u128: OR of the live entries' kind bits | 1 |
| `zq` | u16: OR of the live entries' zone-move classes | 1 |
| `cant_lose` | u8: bit `k` set when seat `k` cannot lose the game right now (CR 104.3a), from the live slot entries whose shape drops a `SeatLeaves` loss | 1 |
| `by_object` | u16, first entry of a slot, `0xFFFF` = none | one per slot |
| `next` | u16, next entry of the same slot, `0xFFFF` = end | E |

</details>

The parts sum to 6,759 B at four seats and 13,499 B at eight, the `repl_index`
row of [01](01-store-identity-zones.md#byte-ledger)'s ledger. The mask byte
comes out of the padding after the region, so the region still ends on the
same 8-byte boundary and `derived` does not grow.

The store's shield table has S/16 rows, 40 at four seats and 80 at eight, with
an S/16-bit free mask (648 B and 1,296 B, 01's ledger row). Generations and
dirty bits for the index sit in `derived` ([D1](00-decisions.md)).

Bucket keys are 03's (kind, qualifier) pairs ([D5](00-decisions.md)). A
zone-move replacement names `ZoneMove` and the zone-move classes it can hit
("would die" is `Die`, "would be put into a graveyard from anywhere" is `Die`
and `ToGraveyard`), and its qualifier row adds the cause mask
(`Destroy` for "would be destroyed"). Until `gx-prog` carries qualifier rows,
they live in a `gx-view` table, `repl_index::qual`, and so does the one kind-row
that is not a cause: `qual::COMBAT`, a `DamageDealt` row whose `flags` bit 0 is
set (CR 510.2), for "prevent all combat damage" (a zone move never passes it).
A draw replacement names `Draw`, damage
names `DamageDealt`, life names `GainLife` or `LoseLife`, counters name
`AddCounters`, and a skip names `TurnBegin` or `StepBegin`. A key no card
replaces has an empty bucket and a clear bit in `kinds` or `zq`.

### Algorithms

**Probe** (in `act`, before `emit`):

```text
probe(E, applied):
  repl_index.pull()                            # refresh dirty slots; one compare when current
  if repl_index.kinds & bit(kind(E)) == 0: return EMIT       # u128
  q = kind(E) == ZoneMove ? ZQ[cause][from][to] : NONE     # zone-move class (03)
  if q != NONE and repl_index.zq & bit(q) == 0: return EMIT
  c = repl_index.bucket[BUCKET[kind(E), q]] & repl_index.live & ~applied
  for e in bits(c):                            # ascending entry id, deterministic
    if !qual_test(entry.qualifier, E): clear e # cause, from and to zone masks
    elif !sig_test(affected(E), entry.affected_filter): clear e   # (sig & mask) == want
    elif !sig_test(source(E), entry.source_filter): clear e
    elif residual ops of either filter fail: clear e
    elif entry.shield and store.shield[entry.shield].remaining == 0: clear e
  return c == 0 ? EMIT : REPLACE(c)
```

**Replace frame step** (CR 616.1):

![Choosing among replacement candidates: class filter, Choose decision, routine result, re-probe](img/07-repl-choice.svg)

"Can't" wins over every replacement (CR 614.17c). The classes after it are
control, copy, back face and other (CR 616.1b to 616.1e). A prevented event
still runs its riders (CR 615.5). A `Replace` frame holds staged rows and no
set tail, so when replacement routines are compiled, a replacement that needs a
set register must refuse `engine:set in a replacement`.

Several candidates are not a choice when every order gives the same game, and
then the first applies and nobody is asked. That holds only when they are one
ability several times over: equal entries but for the source, whose sources are
the same card (the copied one, of a copy) under the same controller; mandatory, not for one use, with no
shield row, and a routine that spends nothing of its source (umbra armor
destroys its Aura, so two of them are still a choice). One other effect among
the candidates brings the whole choice back. Regeneration shields on one
permanent are the exception to "no shield row": they are exact copies that end
together, each a state of its own, so they are not asked either. Equal
plain damage shields are not asked when each applies for all it can
("Shields" below).

What another effect changes about an object that enters has one form, `gx_ir::enter::Changed`: what enters, whether
only an object that wasn't cast, and the change (tapped, untapped, more counters, exiled instead; CR 614.1a, 614.1c,
614.1d). `gx-front` `lower/replace.rs` reads it, `gx-compile` `replace/entering.rs` makes the row, for a permanent that
says so and, as a shield row, for a spell or ability that says so for a time. Two more changes are shuffled into the
owner's library instead (`routine::ZONE_REPL` argument `SHUFFLED`) and tapped and attacking (`ATTACKING`,
[10](10-combat.md)). The filter reads the object as it would
exist on the battlefield (CR 614.12); "wasn't cast" is a fact of the move, so it is the row's qualifier (`UNCAST`,
`UNCAST_CARD`); so is "from exile or after being cast from exile" (`FROM_EXILE`), which reads where the spell was cast
from in the facts of its object (CR 601.2a). Counters for the creature that the spell's own cost returned to a hand read
the mana value the payment wrote down as that creature left (CR 608.2h). A token that would be exiled instead of entering is not created (CR 701.7a). More counters are added
to those the object enters with, so what changes the number of counters sees them; several such effects are never
ordered.

"And it wasn't cycled" is a fact of the move too: the discard that pays for a card's own cycling carries a mark, and the
row's qualifier `UNCYCLED` leaves that one out (CR 702.29a). "Has cycling" is asked of the object where it still is: a
permanent that lost its abilities has none, one that copies a card with cycling has it (CR 613.1f, 707.2). No program
gives cards in a hand cycling yet; the first that does is read here too.
What would go to a graveyard may go to an end of its owner's library instead (`ZONE_REPL` arguments `LIBRARY_TOP`,
`LIBRARY_BOTTOM` and, revealed first, `REVEALED_BOTTOM`; `replace::zone_redirect`). The owner orders cards that go to one
end at one time (CR 401.4). So each such move gets a marker row behind it (`act::placed`: a `Shuffle` row with a cause byte
of its own), and when every replacement has applied, the batch waits while two or more markers name one end of one
library. The owner picks the card that goes next (`control::replace::entry::placing`), and its move is put in front of the
others'. A marker whose card is alone or goes elsewhere after all (CR 616.1, 903.9b) is dropped; none is written. The
others are told of such moves in the order of the objects' numbers, not in the owner's ([17](17-wire-protocol.md)).
A card that a spell or ability of an opponent has you discard may go on top so, revealed (`REVEALED_TOP`), and not only in
place of the graveyard: "anywhere else" is exile too, where madness has sent it by then (CR 616.1f).

"Enters tapped" about a permanent that enters tapped already changes nothing, so it is
left out of the order and not applied (`gx-core::replace::alike`; CR 616.1f). It stays while an
"enters untapped" effect applies, since the last of them decides.

What an entering permanent does itself is one of these effects, for a card and for a created token
(CR 614.12a, 616.1e; `gx-core::act::entering::own`). A choice in it is answered when the player applies
that effect, not after all the others: a reveal, a type, a colour, a word, one of two sizes, riot,
unleash and read ahead (`gx-core::act::entering::asks`). The `Replace` frame then waits at its `CHOOSE`
stage with an empty candidate list under the `Choose` frame that asks, and phase 1 goes on from the same
row after the answer. With no other effect on the permanent nothing changes. "Enter as a copy" is asked
before the order (CR 616.1c), and what the copied card does itself is then in the order like a printed
card's (`gx-core::act::entering::copying`). Asked before the order are the choices that pick objects
(devour, amplify, tribute) and one that another permanent gives: every result of the order can be reached
that way. One case is left out: a copy that enters together with a permanent whose own entry was staged
with the batch, as nothing met it, has its copied entry staged with the answer too.

What the effect that puts a permanent onto the battlefield says of it as it enters, "if it's a creature,
it enters with a +1/+1 counter on it" or "if it's a creature, it's a Zombie in addition", is one gate
(`gx-core::act::entering::when`; CR 614.1c, 614.12, 608.2c). The routine stages a `LinkSet` row
`ENTERS_WHEN` behind the move (`DESIGNATE r, #ENTERS_WHEN, #filter`), and behind it the counters and effects
it guards. The test is made of the permanent as it would exist on the battlefield, before what else replaces
the entry reads it, and the gate goes, with what it guards when the test fails. For a permanent that may enter
as a copy the gate waits in the `Replace` frame until that is answered (CR 616.1c). "If that card is a
creature card" asks the card instead and has no reader here.

"Under the control of an opponent of your choice" (CR 616.1b) is asked before everything else the entry does but
the copy (CR 616.1c), for what is left is read of the permanent as that player would control it (CR 614.12;
`gx-core::act::entering::under`). A lone opponent is not asked about. The answer stands in the position bits of the
move, which a battlefield has no other use for (`gx_state::zone::with_under`), so every reader of who controls what
enters sees it. A permanent that enters as a copy is asked once it is known what it copies.

"It enters with your choice of a flying counter or a first strike counter" (CR 614.1c, 614.12a) stages one
counter of each kind behind the entry and the question `COUNTER_CHOICE` before them. The answer comes ahead of
what else replaces the entry, in turn order with the other players' questions, and takes away the counters
that were not chosen (`gx-core::control::replace::entry::counters`), so a doubler sees only the chosen kind.

"Instead create one of each" of several tokens is one effect and one entry
(`gx-core::replace::each_token`; CR 614.1a). When it applies, it takes every
creation row of the event it meets, not only the one at the cursor, and is spent
for all rows that player creates (CR 614.5).

**The creation of tokens** (`gx-core::replace::creation`; CR 111.1, 614.1a,
616.1, 616.1g). The tokens one creation makes for one player are one event over
several rows. An instruction that names several kinds of token is one creation
for each kind: an effect that changes the number or kind of the tokens applies to
each of them (published ruling on 885d68de, 2021-06-18), so "plus an additional"
adds one token for each kind.
At the first row of the event, phase 1 finds the effects on the creation over all of
them ("twice that many", "plus an additional", "instead create"), has that player
order them, and applies each once, to every token it meets. The tokens of another
player are an event of their own. Only when none is left does phase 1 look at how
the token of a row enters, which is an event inside the creation: it stages the
token's own entry and what permanents add to it, for the token that is created
(`gx-core::act::entering::late`), and then asks for the effects on that entry
("enters tapped"). A batch suspended at such an effect saves nothing for this. Rows before the
cursor have their entry and rows after it do not, and at the cursor the entries
the question offers tell which of the two it is about.

An entry can ask something before its counters are replaced (read ahead, riot,
unleash, devour, amplify, tribute). Phase 1 then stops at that token
(`Phase1::Ahead`) and the frame at its `AHEAD` stage saves the place: `cursor` is
the creation row + 1, with the applied sets of that row and of those after it. A
`cursor` of 0 is a question about a card of the first player of the batch, before phase 1.

Players answer in turn order (CR 101.4): the players before a card that asks something early
order the effects on their own rows first. Phase 1 therefore stops at the first row of
that card's player (`gx-core::replace::apnap::early_turn`), asks all early questions of that
player, and goes on with their rows. The frame saves that row + 1 in `cursor`, with the bit
`TURN` (`gx-core::replace::phase1`), which tells it from a token's place; nothing of the
rows from there on is settled. The entry questions of the players before are asked there
too, before the early ones. When no early choice comes sooner, phase 1 stops for such a question as
well, at the first row after its player's, so nobody behind orders anything before it is answered. The player's rows begin at the first of their moves: a
token made for another player can stand between a move and its question (`rider::join`). Phase 1 reads the
state before the batch (CR 614.12), so an answer gives the rows before no new effect, and
they are not looked at again. It can make a token, when the death of a devoured creature is
replaced. The token stands in turn order: before what enters for the players behind the one who creates it
(`rider::join`), so an earlier player orders its effects before the later player goes on (CR 101.4d), and
phase 1 stops at it while a choice of a player before that one is open (`apnap::waits_for_earlier`). A batch about one player never stops there.

The token a replacement creates is named by the card whose ability the source has (`replace::rider::token_of`):
the copied card of a permanent that is a copy (CR 707.2), and of a merged one the component that says it
(702.140e), never the source's own card.

An entry of a merged permanent says which component it is of (`reserve` of the entry, 0 for the top;
`gx-view::repl_index::face_of` alone reads it back), so its filter, its condition and its row are read on the card that
has the ability (702.140e). The index is derived: nothing of it is saved.

A token made in place of a death, a sacrifice or another move goes with that move
(`gx-core::replace::rider`; CR 614.6, 800.4a). While the batch is staged, the
creation row holds the slot of the object that moves in the high half of `a`, in
place of the card, which `b` has too; the tokens a doubler makes from it hold the
same one. If a player leaves during a question and the move is dropped, its tokens
are dropped as well (`control::replace::rebuild`). A token made in place of damage to
a player (CR 615.5) holds that player's seat there, and goes when that player leaves. A token added once for the whole
creation stays while any other token of that creation does. The card goes back into
`a` before the batch is written.

Cards that opponents mill in place of damage to a player go when that player leaves too
(`gx-core::replace::milled`). While the batch is staged, `b` of such a row, which a move into a
graveyard does not use, holds that player's seat; a library too short for all the damage also notes on one of its rows whose
damage lacks how many cards. When the batch is built again, the rows that go are those of the deepest
cards, so the others are the top ones (CR 701.17a). `b` is 0 again before the batch is written.

Only the entries of a batch that takes all abilities away as its objects enter
are still staged with the batch, for the token first meant (CR 613.1f).

**Decider** (CR 616.1):

![Who decides a replacement: player, entering controller, controller or owner, then APNAP](img/07-repl-decider.svg)

An object in a hidden zone has no controller, so its owner decides. The frame
does not split one event: every staged row is its own sub-event with its own
decider (CR 616.1 names the affected object's controller, so the literal rule
is per object), and phase 1 walks the rows in batch order. Before it starts,
a batch that an entry hears — a `repl_index` entry, or a staged entry choice
still waiting for its answer (CR 614.12a), which no `repl_index` entry has to
hear — and whose rows are not yet in APNAP order is
sorted by decider, the active player's rows first and then each seat in turn
order (CR 101.4); the sort is stable and keeps a move together with the
`Attach`, `AddCounters` and entry-choice mark rows that name the object it
makes. So the
questions of one batch come in APNAP order, whatever order the proposing
effect staged its rows. A batch nothing hears is emitted as proposed. A joint
choice over several entering objects (CR 614.12b) is not a decider question:
it stays with the ETB projection below.

**ETB projection** (CR 614.12): a `ZoneMove` to the battlefield computes the
entering object's `chars` in `Scratch` as if it were on the battlefield (its
own statics plus the `ce` entries that would apply), then adds its own
definition's ETB entries to the candidate set for this event only. Cost: one
`chars` computation per entering object whose definition or affecting `ce`
carries an ETB replacement; otherwise zero.

Built today: the narrow, common case, without the index. An entering card's
own entry modifiers (`Program::entry`: it enters tapped, CR 614.1d, or with
counters, 614.1c and 122.6) rewrite its `ZoneMove` once, in `act`, after the batch is
staged and before `own_first` and any probe (`act::entering`). "Tapped" and
"with N counters" commute with every other replacement, so no 616.1 order
arises: they apply first. "Tapped" is bit 9 of the move's `b`: the fold sets
the status, and no `Tap` event means the permanent never "becomes tapped"
(701.26a). Each counter kind adds an `AddCounters` row naming the object the
move makes (the slot's next incarnation, 400.7), after the move and any
`Attach` of it; its amount is fixed or the X its spell was cast with (107.3m).
An entry grant (counters that another permanent gives: "each creature you control enters with
an additional counter", fixed or one per counted permanent) adds the same rows:
`Program::entry_grants` lists a card's `Grant` records, and `act::entering::grant`
reads them from every phased-in, face-up permanent the entering object's controller
already has, tests each against the printed face the object enters as (a face-down
entry has no subtypes), and counts a scaling grant before the batch is written,
so neither the entering object nor anything entering with it is counted
(CR 614.12). A grant may instead
carry an "as it enters" choice another permanent gives (riot, unleash, read ahead:
`grant_flags::CHOICE`): `grant::counters` returns the choices that met the object, and
`own::granted` stages their mark rows before its counters, the same rows the object's
own entry stages; each riot or unleash instance asks (CR 702.136b, 702.98a; the answers ride one mark, a haste answer kept), and only read ahead is asked once (CR 702.155c). A granted unleash's bar on blocking is a combat check of the granter's face (the objects of its set with a +1/+1 counter can't block, CR 702.98a, 611.3a, 613.1f), so it ends with the granter, and the mark of a granted unleash alone never bars (`chosen::UNLEASH_GRANTED`).
A spell that an effect has enter with more counters ("that creature enters with two additional
counters") carries them as a mark, one link id for each row of `gx_prog::enter::ENTERS_WITH`,
summed over every such effect; `own::granted` adds them to the same counters, so a replacement
of the event sees them all (CR 614.1c, 616.1). The mark is the spell's: a copy of it, and the card as
any later object, has none (CR 400.7, 707.10). A spell that gains bloodthirst has its row too: the number holds the
condition beside the count (`gx_prog::enter::under`), which is asked as the permanent enters (CR 614.12, 702.54a).
A game whose program has no grant (`has_entry_grants()` false) pays one
flag test per entering move. A program that has grant cards pays the pass only
while a permanent *on the battlefield* carries grants: the gate walks the
battlefield once per batch, off the slots and their copiable values, with no
`chars` pull (`act::entering::gate`), and a layer-1a copy effect
— which gives a permanent another card's face inside `chars` alone (CR 613.2a,
707.2) — opens the gate, so a copy of a granter still grants. A grant card in a
library, or a granter that has left, costs nothing. When the pass runs, the
batch's granters are read once — one `chars` pull, one walk of the battlefield,
each granter's `Grant` list kept — and a scaling grant's count is kept per
(granter, grant) and reused for every entering object of that controller, since
the entering objects are not on the battlefield before the batch is written
(CR 614.12); a thirty-third granter is a counted capacity stall, never a
dropped grant.

![The entering-the-battlefield test: no-listener path or staged batch with entry rewrite](img/07-repl-entry-rewrite.svg)

A row that names the object a move makes (an Aura's `Attach`, an entry's
`AddCounters`) reads the nearest `ZoneMove` of its slot before it
(`act::entering::made`, through `Regions::makes`): in the departure rebuild
for both, so a bystander's concession keeps it and a departure that takes
the move takes it, and in phase 1 for an `Attach` and an object `AddCounters`, so a
redirected entry (exile instead of the battlefield) drops its counter rows
(CR 614.12, 122.6). What stays for the full projection: an entry from
a `ce` (`ReplacementActive::Battlefield`), a grant that is not a counter, one with a
condition, a payment or a choice, and an entry whose result a later
replacement reads (each refused by name in the lowering). The full
projection replaces the staged copy with candidates in the index, and the
rewrite becomes the first entries those candidates apply.

**Entry choices** (CR 614.1c, 614.12, 607.2, 205.3m, 105.1): "as this
enters, choose a creature type" and "... a colour" are the entry's own
replacement effects that need a decision. `Entry::choose` names
the kinds of value (`gx-prog::chosen`); staging inserts one staged mark row per
kind after the move (and after any `Attach` or `TurnFaceDown` of it, before
the counter rows), a `LinkSet` naming the object the move makes and holding
the pending value `MARK_PENDING`, and reports the batch as one that owes a
choice. `act` then holds the whole batch in a `Replace` frame at its entry
stage (`step` `ENTRY`) instead of running phase 1: nothing of the batch is
written, so the permanent is not yet on the battlefield (CR 614.12). The
frame's handler asks each staged mark in turn — one `Choose` frame per
answer, of kind `TYPE` (one action per creature-type subtype id of the
program, ascending) or `COLOUR` (W U B R G) — of the entering permanent's
controller-to-be (the stack or battlefield controller, else the owner) and
writes the answer into that row; a chooser who left the game (CR 800.4a), or
a program with no creature type, drops the row and the permanent enters with
no choice made. With no mark left the frame runs phase 1 on the batch it
held, so the answer and the move are one batch: a trigger that looks at the
entering permanent already finds the mark (607.2). The mark is a
links-pool row (`gx_core::chosen`: `CHOSEN_TYPE_LINK` holding a subtype id,
`CHOSEN_COLOUR_LINK` holding a colour index), so it goes with the object: a
new object is a new permanent with no choice (CR 400.7), and the turn sweep
(`control::activate::costs::clear_turn_marks`, which frees the unearthed and
echo marks the same way) frees the row once the object it names no longer
resolves, while a live permanent keeps its mark. One batch making several
such entries asks its choices in APNAP order (CR 101.4), each move grouped
with its own mark row.

A chosen player (CR 607.2d) is one more kind, read by five things and never by a relation to "you": an effect
(`GET` of the kept value), a filter ("the chosen player controls", atom `CHOSEN_PLAYER`), a counted size (count
word code `COUNT_CHOSEN_PLAYER`: the count that player would make as "you"), a damage replacement
(`PLAYER_CHOSEN`, alone or beside that player's permanents) and a step's trigger row (seat byte
`CHOSEN_PLAYER`). With no choice, or once that player left the game, each finds nobody (CR 800.4a), and a copy
made after the entry has no choice (CR 607.5a). A face that names the chosen player and chooses none as it
enters is refused.

The player an Aura is attached to (CR 303.4b) is a player relation of an entry too (`PLAYER_ENCHANTED`), read from the
Aura's host when the event happens, so it follows a move and finds nobody once the Aura is attached to no player.

A type chosen that way can switch on another permanent's "enters with an additional counter" (CR 616.1f;
`gx-core::act::entering::retype`). Such a type is asked before phase 1, like read ahead (operand `c` of its
mark is 1), after the other early choices of its player: the counters are an event inside the entering, so what applies to them comes after the choice
(616.1g). The new counters join the object's row of that kind, and every effect on counters reads the object
with the type it named (`act::entering::grant::entering_read`, CR 614.12). One effect applies unasked, and
for several that differ the player gets the ordinary question (616.1).

An effect that exiles an object instead of letting it leave the battlefield in any other way
(`Effect::ExileIfLeaves`, CR 614.1a) writes that same unearthed fact by `DESIGNATE obj,
DESIGNATE_LEAVES_EXILED`, with no end step of its own: one mark and one redirect for both.

![The staged entering batch with a mark that awaits an answer in a Replace frame](img/07-repl-entry-choice.svg)

Cost: an entry without the flags pays one flag test in the entry rewrite,
and a batch with no staged mark never sees the entry stage.

**Devour and amplify** (CR 702.82a, 702.38a, 614.12a): "as it enters, sacrifice any number of
creatures" and "reveal any number of cards from your hand that share a creature type with it" are
entries (`Entry::devour`, `Entry::amplify`: the counters each pick earns) asked at the read-ahead
stage: one `DEVOUR_LINK` or `AMPLIFY_LINK` mark after the move and one placeholder +1/+1 counter row.
Devour of a quality (CR 702.82c) holds that quality in `conds[0]` (`Entry::devours`), and the question offers
the permanents its controller controls that have it; without one it offers creatures.
The question is one `Choose` frame of the object kind with a minimum of none and `DONE`, never a yes or
no for each creature, over the creatures its controller controls or the cards of its hand that share a
creature type. That type is one of the creature as it enters, with the exceptions of the copy it is (CR
614.12, 707.9b, `gx-core::act::entering::picks`). An exception made together with a token is a patch the store has
only once the batch is written: every reading of an entering object takes it from its `PatchAdd` row,
and the patch it is made on from that one's (CR 707.8a; `gx-core::act::entering::exceptions`). What already moves in the batch is no choice, a
creature sacrificed for another permanent of it among them (CR 614.13a). When the creature can't enter
any more because a player left, its
sacrifices and reveals leave the batch with its move (CR 800.4a, `replace::rebuild`).
A chosen creature that left with its owner is not devoured: the mark and the counter row count one less
(CR 702.82a, 800.4a, `replace::entry::devour::uncount`).
`replace::entry::devour::picked` writes the answer into the held batch: a sacrifice (or `Reveal`) row for each pick before the entering move, the counter row
set to N for each pick (dropped for none), and the number devoured on the mark the permanent keeps
(CR 702.82b); the amplify mark is taken out.
What enters as a copy is asked, and earns its counters, by the text of what it copies, and so are tribute and
read ahead (CR 707.2, 614.12, `replace::entry::copy::entering_face`).

**Tribute** (CR 702.104a, 702.104b, 614.12a): "as it enters, choose an opponent; that player may put N
additional +1/+1 counters on it" is an entry (`Entry::tribute`) asked at the read-ahead stage like unleash:
one `TRIBUTE_LINK` mark after the move and one placeholder +1/+1 counter row. The mark holds `MARK_PENDING`
until an opponent is chosen (a word-kind `Choose` over the opponents still in the game, skipped when one is
left), then `TRIBUTE_ASKING` plus that opponent's seat while they answer (a second word-kind `Choose`, seated
at the opponent: 0 pays, 1 declines), then `TRIBUTE_PAID` or `TRIBUTE_UNPAID`, which the permanent keeps.
`replace::entry::tribute` settles the counter row to N or none. "If tribute wasn't paid" is
`Cond::TributeNotPaid`, the row `cond::TRIBUTE_UNPAID`: it reads the mark when the event occurs and is not
asked again on resolution, since the answer is fixed once the permanent is on the battlefield.

**A price as it enters** (CR 614.1c, 614.12a, 118.12, 119.4): "you may pay 2 life",
"you may reveal a Dragon card", "sacrifice a Forest instead" is one entry (`Entry::price`):
one part of a cost (`gx_prog::part`), what hangs on it (enters tapped without it, goes to
the graveyard instead, one or more +1/+1 counters with it, or one for each object paid),
whether a permanent of that kind counts as well, and whether the player may decline. It is
one more staged mark (`control::replace::entry::price`), asked before phase 1, so the rows
that a payment puts in the mark's place meet the replacements of a loss of life, a discard
or a sacrifice. What can be taken is the cost code's answer (`activate::costs`), less, for a
part that moves it, what the batch moves already (614.13a); a player who can't pay is not
asked. Life is a question of two answers, its amount in the row's operand; objects are one
pick list. A sacrifice that is replaced is still paid (118.12). The life row's source is the
permanent, so a departure that takes the permanent takes the payment too (800.4a).

**Entering as a copy** (CR 614.1c, 614.12, 616.1c, 707.2, 707.5, 707.6): "you may have it enter as
a copy of a permanent" is an entry (`Entry::copy`: the permanents it may copy, and whether it
enters tapped) asked first, at the read-ahead stage. Staging inserts one `ENTRY_COPY_LINK` mark
after the move and none of the rest of its entry. The answer is a permanent on the battlefield now, or a
card in a graveyard when the text says so (it is still there, whatever moves with the batch: CR 614.12a),
that passes the filter as `chars` reads it (a choice, so hexproof does not matter), or none (kind
`TYPE`, as an Aura's host choice: `CHOOSE | 0` is none); with nothing to copy nothing is asked.
Once the answers are in, `act::entering::copying::restage` stages the entry the chosen permanent's
copiable values name (`ChEntry::copy`), else the printed one, and for a permanent one `CeAdd` of the
built-in layer-1a routine `BUILTIN_ENTRY_COPY_ROUTINE`, in the entering batch, lasting while it is on
the battlefield (CR 603.6a). A created token has the text of the card it copies, so it is asked too, once its creation is settled, each token for itself, and it stops the batch at its own row (CR 707.5, 616.1g). A copied card's own "may enter as a copy" is asked again, the records staged so far say what the entry is now (CR 707.5, 614.5, 616.2; declining keeps that card as printed). A permanent that only leads back to a
state the entry already had (the same copied values, tapped or not as it is now) is not offered: that
is a lap of an optional loop (CR 733.2), so the asking ends whoever answers (`copying::Chain`). Counters
the same text adds to the copy ("an additional +1/+1 counter if it's a creature") are in the entry's
counter cells, marked `copy::WITH`: at most two pairs, each under a test of the object as it enters,
of the permanent it copies, or under none (`Entry::copy_counter`), and none when it copies nothing (CR 614.1c,
614.12); they join the counters of the copied text in one event. Cost: the
read-ahead path of a batch whose move has such an entry; the grant gate (`act::entering::gate`)
opens for a battlefield move while a layer-1a record lives, and for this record only when
the card it copied carries entry grants.

**What follows a prevention** (CR 615.5, 615.12): damage that can't be prevented stays, and what
follows is still done. `replace::then::place` decides it for every prevention entry: "that many"
(`routine::that_many`) counts the damage there was, and its rows are staged behind the damage; "for
each 1 damage prevented this way" counts none. So "put a +1/+1 counter" has two arguments,
`ALL_PUT_THAT_MANY` and `ALL_PUT_COUNTERS`. The front reads the event's amount as the first and
the performed prevention as the second (`replace_then::Much`).

**What takes the place of damage** (CR 614.1a, 614.6, 615.5): counters put or removed, cards milled or
exiled from a library, or tokens, for each 1 damage, a multiple of it, or a fixed number. Up to two
steps are one row of the program's body table (`gx_prog::repl::body`, `Program::repl_body`); equal rows of
several cards are one. The entry's routine is `PREVENT` with an argument from `0xE00`, whose low byte names the row. The
entry has the `PREVENTION` flag when the damage is prevented, and no flag when something else happens
"instead". `replace::body` takes the damage row away and stages the steps. Counters and tokens stand
behind the last damage of the batch, and "that many" counters for damage of several sources at one time
are one event (CR 615.5). A step says whether it counts the damage there was or the damage prevented
(`Step::prevented`; `then::place` decides as above). Two copies of an effect that each
change their own permanent are a choice (CR 616.1), and the one chosen takes all the damage of that
time (`body::one_for_all`).

**Another number of counters** (CR 122.1, 122.6, 614.1a): one entry whose affected code names permanents,
players or both, so it applies once to a kind put on a thing (614.5). Who puts them is the seat of a
permanent's row; a player's row names who gets them, so there it is who controls the spell or ability at
work, or the source of the damage (120.3b, 122.6a). "If an effect would put" is qualifier `PUT_BY_EFFECT`: it
passes over a row of cause `NOT_BY_EFFECT` (a cost, a turn's lore counter, a result of damage). Counters an
entry has changed are an effect's from then on, so they lose that cause (614.16).

A body whose one step is `MORE` or `PREVENT` leaves damage: `replace::body::change` reads a number as
the damage would be dealt (`body::number`: the counters of a kind on the replacement's permanent, that
permanent's power, or the creatures its controller controls) and adds it to the amount or takes it
off (CR 614.1a, 615.1).
`SET` makes the amount the step's own number. `SHUFFLE_IN` stages the move of what the damage would be
dealt to and the shuffle of its owner's library, which is shuffled wherever the object goes (CR 701.24c);
`HEAL` stages a `ClearDamage` before the damage, which is dealt (CR 120.6).

A body row holds what the damage itself must be (`Body::when`, `Body::than`): at least or at most so
much, or of a source that shares a colour with the creature. `body::hears` asks it beside the filters, on
the amount and the source the row has when the question comes, so damage another effect has changed is asked
about anew (CR 616.1f). A condition on the board is a `Program::repl_cond` row and not a field here.

**Shields** (CR 615.7 to 615.11): a shield's routine prevents
`min(amount, remaining)` and the reduced damage continues. A shield is
created by `ShieldAdd` (kind 86): a prevention effect is a continuous
effect (CR 615.1a), but its shield row lives in the store's shield pool
and the `ce` table is not involved. A
use emits 03's `ShieldUse` with the amount used, which lowers `remaining` in
place and ends a used-up shield. A "next
time" shield (CR 615.8) is event-scoped: it serves every row of the source
that used it first, and no row of another source in that batch, and it ends
with the batch. A second row of the same source adds its amount to that one
`ShieldUse` row (whose `a` is the source), because the fold frees the shield at
the first. For two or more sources aimed at one shielded recipient in a
batch, the shield's affected player chooses which damage is prevented (CR 615.7).
Every shield of the batch is weighed together (`replace::contest`), because each
1 damage is prevented while some shield that applies to it has something left. An
answer is listed only when a legal end follows it: no damage is left that a shield
with something left could prevent, and a shield prevents less of a source than it
could only when the rest of it is used up on other sources. This is a matching of
shields to damage rows and not a sum, since a shield may apply to some of the
sources only. What earlier answers promised is read from the staged rows, and nothing is
stored for it: a shield that applies to an earlier row which still deals damage must be used up,
unless it moved that damage there (614.5, 614.9; the moved row stands right behind its use).
A frame keeps the applied sets from the open row on only, so one promise is lost at a question
on a later row: that of a shield used in part on damage another shield then prevented. Another effect that changes a row's amount counts
in the order that leaves the most to choose (CR 616.1), and it is not offered where it would break a
promise. For a "next time" (`ONCE`) shield, the legal list offers plain apply
and, where a legal end follows, decline (`DECLINE | i`), the decline being the one answer a non-optional
entry allows. For a finite shield that is not "next time", the legal list
offers that decline and one apply code per split amount
`a` in `lo..=hi` (`i | a << 16`, at most `m = min(left, row_amount)`), kept in
strictly ascending canonical order; `use_shield` then prevents `a` on that row
and stages `ShieldUse` for `a`, leaving `left - a` for later rows. A shield with
no other answer than all it can lists the plain code. Nothing is asked when one answer
is left in all, or when the candidates are equal plain shields that each apply for as much as
they can; two shields that differ, or one with a further effect (CR 615.5), stay a choice. The life
of such an effect is one gain for all the damage its shield prevents of the batch
(`replace::rider::shield_gain`): its row stands behind the last damage the shield can still be used
on, so an effect on the gain meets the whole of it, once (614.5). A
contest weighs the shields and the later damage that are linked to the open row: a shield applies
to both, directly or through other rows. Shields of other permanents have no part in it. It
holds 32 shields and 32 kinds of damage rows (`replace::matching`): a kind is the set of shields that
apply, and where a "next time" shield is among them also the source. Where more are linked, no
split and no decline is offered on that row: a shield applies for as much as it can, unasked when it is the
only effect. Because the split
amount lives in bits 16 to 23 of the 24-bit `CHOOSE` operand (8 bits, 0 meaning
greedy apply for every non-split candidate), a contested finite shield with
`m > 255` lists no amount codes and falls back to plain greedy apply or decline
(counted 8-bit limit). Damage that
can't be prevented (CR 615.12) is a `DamageDealt` row whose `flags` bit 1
(`DEALT_UNPREVENTABLE`) is set, staged by `DEAL_DAMAGE_UNPREVENTABLE`: each
applicable prevention still applies once (the applied set, CR 615.12a), a
shield stages a `ShieldUse` with `b = 0` and leaves `remaining` untouched, a
static prevention changes nothing, and the row is dealt in full. A use that
prevented nothing triggers no "damage is prevented" watcher (CR 615.13).
"Damage can't be prevented" as a printed ability, or for a turn, is an entry of class CANT with the
routine `NONE | NOT_PREVENTED`: phase 1 applies it first of all, before protection, and it sets that
bit on the row (`shield::settles`). A game without such an entry pays one bit test for each damage row.

**What was prevented** (CR 615.13, `replace::noted`). When an ability waits for prevented
damage, each prevention stages an `Act` row of action `DAMAGE_PREVENTED` at the batch's end, with the
damage's source, the amount and which prevention it was. A static ability, a shield counter and
protection (702.16e) stage theirs as they apply, so it stays with the rows a `Replace` frame saves.
A shield's comes from its final `ShieldUse` rows when phase 1 is done, since a use can still grow; a
shield that regenerates or moves the damage stages none. An ability triggers once for each prevention
of a batch, for all its sources (`trigger::dmgtrig`). With no card that has such an ability (`Program::has_prevented_trigger`) no row
is staged, and what is staged goes again when none of them waits at the batch's end. A shield
row does not say which resolution made it, so one effect that shields several recipients (615.11)
counts once for each.

**Body shield rows** (D-M1S-3; CR 614.1, 615.1): a replacement or prevention
effect created by a resolving spell or ability is staged by the `SHIELD` op
(`ShieldAdd`) into a shield row with flags bit 3 (`shield_flag::BODY`) set.
`rider` holds the creating routine id (the resolving stack object's
`stack_ability`), `recipient` holds the fixed affected object or seat (or `15`, no
seat, when the definition's filter decides, so no seat's departure ends the row), `remaining` holds the prevention amount
(`0xFFFF` = all) or one bound value for a non-prevention row, and `controller`
holds the creating seat. `repl_index` builds the entry from
`Program::repl_routine(rider)` when `Program::has_repl_routines()` is true and
writes no entry when the routine is not served. A definition may name filter
rows of its routine (side table `SHIELD_ROW`, `gx-prog::side`): "you" in one is the row's
`controller` and the source its `source`. `Effect::MakeReplacement` is the one record
of such an effect (`gx-front::lower::replace_made` reads it, `gx-compile::routine::made`
compiles it): the row keeps the one object or player the effect names, and what the effect
describes is a filter. An effect worded as a permanent's own replacement is
`Effect::MakePrinted`: the same reader reads the words, `replace::row` compiles them and each row
becomes a shield row; the player the effect names is the one the row keeps. A body row says what happens in
place of damage or of a draw (`gx_prog::repl::body`). "Except the first one they draw in each of
their draw steps" is the qualifier `LATER_DRAW`: the `Step` frame of a draw step keeps how many cards
the active player had drawn as it began (`control::step::draws`). Body rows share the shield
table's existing cleanup and departure lifetimes.

**Regeneration shield** (CR 614.8, 701.19): a shield row with flags bit 0 set
indexes as routine `REGENERATE` on `ZoneMove` of cause `Destroy`, and its
recipient is the shielded object. `replace::regen` rewrites the destruction row
in place into `Tap`, `ClearDamage` (all damage), `RemoveFromCombat` when the
object is an attacker or a blocker in the combat table, and `ShieldUse` (`b` 1,
`a` the shield's source), so the regenerated permanent stays and the shield
is spent. A move that is not a destroy (toughness 0, sacrifice, state-based
legend rule) never meets it. A card's ability adds the row as it resolves
(`gx-core::exec::effect`). A destruction flagged `NO_REGEN` is not replaced (701.19c), and a
static regeneration replaces each destruction and uses no shield (701.19b); both are in
`gx-core::replace::regen`.

**Counter rules entries** (CR 122.1c, 122.1h): a counter's own rule is no
ability of the permanent it is on, so these entries are built by the rules and
not by a card's definition (`gx-view::repl_index::counters`). A battlefield
permanent with a shield counter gets two: prevention of the damage dealt to it
(`DamageDealt`, flags `PREVENTION`) and "would be destroyed" (`ZoneMove` cause
`Destroy`), both routine `COUNTER_INSTEAD`, which replaces the row with the
removal of one counter of the kind in the routine's argument — one counter,
never one per counter (122.1c). A permanent with a finality counter gets a
`ZoneMove` row whose battlefield-to-graveyard class is redirected to exile
(`REDIRECT`, 122.1h). Presence reads the slot's counters, so `repl_index`
takes `facet::COUNTERS` as a slot input and a counter event re-lists the slot.

**Shield lifetime.** Every shield has one owner that frees it: the `ShieldUse`
fold for a used-up shield, `ShieldEnd` (kind 80) for the rest. Both free the
whole row and zero it, journalled through the `SHIELD_ROW` undo pool code.
`ShieldUse` journals `SHIELD_REMAINING` while the shield stands: a use that
spends the row goes straight to the free path, whose row record already holds
`remaining`, so it writes no second record for the same bytes (#469).

A body row whose text reads the object that made it (CR 615.5) keeps that object's last-known row from when it
leaves (CR 608.2h), as a delayed record does (`act::delayed_source`; [08](08-triggers.md)): `source` is then the
LKI row + 1, one reference to it, and `emit::maker` reads who made the row either way. Used up, such a row is
not freed but stands for nobody (`emit::shield_spent`): the ability that runs the text takes the last-known row
over, and a `ShieldEnd` frees the shield's.

The row's `expires` nibble names the clock that ends it
(`emit::shield_dur`, read through `emit::dur`): 0, end of turn; 1, until its
controller's next turn; 2, static, which no clock ends; 3, end of combat. A
row written before the nibble meant anything holds 0, the end-of-turn code, so
it ends at cleanup exactly as it did, and codes 4 to 15 read as static, so a
row cannot spell a clock end that no point names. `control::leave::Ends` is
the point: `Cleanup` ends the end-of-turn rows and the rows whose recipient no
longer resolves, `TurnBegins(seat)` the "until your next turn" rows of that
seat, `EndOfCombat` the end-of-combat rows, and `Leavers(mask)` a departure's.

<details>
<summary>Shield ends when: 7 rows</summary>

| Shield ends when | Freed by |
|---|---|
| used up, or a "next time" shield used once (CR 615.8; damage that can't be prevented stages no use of it, 615.12) | the `ShieldUse` fold, which frees the row when `remaining` reaches 0 ([03](03-events-journal.md), kind 50) |
| its end-of-turn duration ends, "this turn" included (CR 514.2) | `control::step`'s cleanup (`wear_off`): one `ShieldEnd` per live end-of-turn row in the 514.2 batch. A shield made by a resolving effect lasts until end of turn unless its caller picks another duration |
| its controller's next turn begins (CR 611.2b) | `control::turn`'s `ended` stage, in the batch the turn's `CeEnd` rows fill, and not at another seat's turn |
| the combat phase ends (CR 511.3) | `control::step`'s `end_combat`, in the batch the combat removals fill |
| its recipient no longer resolves (CR 400.7) | the cleanup batch, whatever its duration; inert until then |
| its recipient leaves or a leaver owns its recipient; a leaver owning only its source ends nothing (CR 800.4a) | the departure's first batch (`control::leave`), one `ShieldEnd` each, staged before any of the leavers' objects cease, so a recipient still resolves to its owner when a large departure splits (#427) |
| a static row's clock: never | nothing but a use, a departure or a later effect frees it |

</details>

Cost: the walk reads the free mask's words first and stops when every row is
free, so a game with no shield pays a few word compares per cleanup, per
departure and per turn start (the store hands it the mask and the rows alone,
not the whole `Facts`, and a turn start asks the shield pool one question
before the duration watch asks its own); with a live row it visits the set
bits of the used words, one `trailing_zeros` a live row, rather than testing
every row, and it reads the slot table only when a departure, or a cleanup
meeting a row that no clock ends, asks whether a recipient still exists
(`control::leave::shield_ends`). The state-based check pays none of it.

#### Skip (CR 614.10, 614.1b)

The `Turn` and `Step` frames call
`act(TurnBegin)` or `act(StepBegin)` from their own begin stage, after the
frame is pushed, so the frame exists to resume when the batch waits in a
`Replace` frame (`control/turn.rs:438-490`, `control/step.rs:270-290`). A skip
routine drops the event, so nothing scheduled for that occurrence happens
(CR 614.10a). Whether the event happened is read from the fold's own
mark, never from the batch's emitted count (an instead routine emits other
rows): the turn plan's `turn_no` for `TurnBegin`, its `step_no` (moved by
every `StepBegin`) for a step, against the value the frame recorded before
proposing. A skipped step puts the `Turn` frame's last completed node back,
so the entries queued after it do not run. A phase skip matches `StepBegin` of
the phase's first step and drops the whole phase. "Skip, then do X" (CR 614.10b) is an instead routine.

#### Damage (CR 120.3, 120.4, 615)

An op or procedure that deals damage proposes the damage itself, one
`DamageDealt` row per source and recipient (a source, b recipient, a seat below
`SEAT_LIMIT` or an ObjRef, c n, flags combat). Damage that must be simultaneous
(CR 120.9; combat damage, 510.2; "deals N damage to each creature") is one batch
of such rows, so `DEAL_DAMAGE` also works inside an open batch.

The probe tests each `DamageDealt` row on its own: a prevention entry or a
shield row (an object's or a seat's, matched on the row's recipient) lowers its
`c` or drops it, and a damage replacement (double, redirect, plus N) rewrites
it, each to completion like any member.

When phase 1's cursor moves past a final `DamageDealt` row, `act` stages that row's results right after it, with empty applied sets, and the cursor goes on through them, so they are probed in turn (a life-loss or counter replacement applies to them):

- to a seat, `LoseLife` of n (120.3a; poison with infect, 120.3b)
- to a planeswalker, `RemoveCounters` of n loyalty (120.3c)
- to a creature, `MarkDamage` of n (120.3e; -1/-1 `AddCounters` with wither or infect, 120.3d; the deathtouch flag, 702.2b)
- to a battle, defense removed (120.3h)
- lifelink adds `GainLife` of n for the source's controller (120.3f).

A row whose recipient cannot be dealt damage (gone, CR 400.7, or not a creature,
planeswalker or battle on the battlefield, 120.1a) or whose `c` is 0 (120.8) is
dropped there with no results.

So the `DamageDealt` row that reaches phase 3 reports what was really dealt to
that recipient, in the same batch as its results, and fully prevented damage
leaves no row. The results read the pre-batch `chars` of source and recipient,
as one simultaneous event must. The cursor passes each row once, so a batch
resumed from its `Replace` frame never stages a result twice.

#### Draw (CR 614.11)

`act(Draw)` runs whether or not the library is empty;
only an unreplaced draw from an empty library writes `SEAT_STATUS`, the
drew-from-empty flag that 704.5b reads ([03](03-events-journal.md), [09](09-sba.md)).

What takes the place of a draw may ask, look at cards or read what it did itself (body act `RUN`,
`gx_prog::repl::body`). Such a routine can't run inside `act`: it needs frames. The row of the draw
becomes an `Act` row with cause `act_kind::DRAW_ROUTINE` (a the source, b the routine, c the number
of key rows behind it, the seat the player who would draw), and phase 1 stops there (CR 121.2: what
was before it in the batch is done first). `control::replace::ran` does the rest:

- The batch waits in its `Replace` frame at stage `RUN` (4). `begin` puts the routine on the stack as
  an ability with a `Resolve` frame over it and sets stage `RAN` (5).
- When the routine ends only that ability ceases: no player gets priority, no state-based action is
  checked and no trigger is put on the stack (CR 117.3b, 603.3, 704.3 speak of a resolution, and the
  one going on is the effect that draws). Then the batch goes on with its next draw. The replaced
  draw gives no card to the rest of its effect (CR 121.6c, 614.11b).
- A draw the routine makes itself is still the event that was replaced (CR 614.5), so it starts with
  the effects applied so far. A key row names each of them: a its source with the incarnation, b its
  shield and routine, c its kind, qualifier and class, flags its place among equal ones. The numbers
  of the replacement index would not do: the routine moves cards and the index is numbered anew. A
  source that left and came back is another object (CR 400.7) and may apply.
- What the routine does is caused by the controller of the permanent whose effect it is, also when that
  isn't the player who would draw (`ran::cause`; CR 109.5, 614.6): a card that asks whether an opponent
  makes its owner discard it is answered from there. This is our reading; no ruling names the case.
- The "you" of the routine is the player who would draw. If they leave the game the routine ends with
  them (CR 800.4a) and the draws of the others go on. An effect for a number of draws is used up before its
  routine asks anything, so it is gone with nobody (`control::replace::ran::use_shields`; CR 614.5).
- An effect may make such a replacement for a draw to come ("the next time you would draw a card this turn, ...
  instead"). Its routine is a trigger row of the card that no event triggers, as a printed one's is
  (`layout::granted::made_in_place_of_draws`); the body row names it, and the card is the source also when it is gone.
  A routine that needs a target of the ability that made it is refused (`compile:target register`): nothing keeps it.
- "If you can't, you lose the game" counts what the instruction before it moved (`lower::pay::moved::must`; CR 609.3).
- No row of this kind is committed. A frame without room for the keys and more than 16 equal effects stop by name
  (`StepError::Unbuilt`).
- A draw could be made while a cost is paid, by damage that a mana ability deals (CR 605.3b, 615.5). Its routine
  would run there and then, above the `Activate` frame. The one card that leads there is off by name (`b187aeeb`,
  `gx-front` `lower/held.rs`): automatic payment answers a question of another player, and a player who loses the
  game as the cost of an attack is paid leaves it open.
- A draw that no routine makes pays one look at the kind of the top frame (`ran::resolves`), and only
  when some effect could replace it.

"One or more cards" and "two or more cards" are about all the cards of one instruction (CR 121.2a), which such an
effect meets before any of the single draws is looked at (CR 616.1g):

- Where such an effect applies, `DRAW`, the draw step and the monarch's draw stage one row in place of their draws:
  an `Act` with cause `act_kind::ABOUT_TO`, as for a scry, with the qualifier `DRAWS` and the number of cards in c
  (`replace::whole_draw`). Its text runs as above, for the player who would draw, and "that many" is the number.
- Two cards that an effect puts in place of one draw are such an instruction again (`drawn::again`). When no effect
  is on it, it is its single draws again (`drawn::expands`).
- An instruction of which that player can't draw even the first card is left alone: nothing takes the place of what
  can't happen (CR 614.17c). One who may draw one of two cards "would draw two" (CR 121.2b).

The same row and frame run what follows damage that was prevented, when a step of the static rewrite can't say
it (CR 615.5: "that damage is prevented, then ..."; `replace::body`, `replace::drawn::behind`):

- One effect follows all the damage of one time with one row, whose high half of b is the amount of all that
  damage. The rows stand behind every other row, so the rest of the damage and its results are written first.
- A text that follows a prevention is no part of the damage, so what it does starts with nothing applied. A text that an
  "instead" puts beside the damage (`body::change`: the source deals it, and the effect deals that much to another player) is
  a part of the one event as it was changed (CR 614.5, 616.1f): its row has the applied set of the damage, key rows
  name each effect as behind a draw's routine, and the damage the routine deals starts with them.
- The routine reads that amount as a trigger on that damage would (`Ctx::EventN`). Its "you" is the controller of
  the effect as the damage would be dealt. Damage that can't be prevented is still followed (CR 615.12), but a text
  about what was "prevented this way" has nothing to follow.
- It runs in the middle of a payment too, as a routine in place of a draw does. What triggers in it waits until the
  cast is over (CR 603.3).
- A player's loss of the game and the destruction of an object become such a row too (`Repl::TextInstead`;
  `replace::body::in_place`; CR 104.3, 614.6, 701.8a). The row keeps the object, which the text names as the other
  object of its event (`ObjRef::EventOther`). An effect for the next time is used up by it.
- A state-based action that such a text replaced was still an action: the `Sba` frame turns to stage `FOLLOWED`, and
  the actions are checked again before a player gets priority (CR 704.3; `control::sba::followed`).
- Two permanents whose texts do something to the permanent itself, or keep a card exiled with it (CR 607.2a), are two
  effects, and the affected player chooses (CR 616.1): their step is about `on::SOURCE` (`spends_its_own`).
- An effect that sends one spell elsewhere as it resolves is a created row of that spell (`Repl::AsResolves`;
  CR 608.2n, 614.1a): its qualifier is `RESOLVED`, so a spell that is countered goes to the graveyard, and it goes
  with its source gone (CR 611.2a). What follows the exile ("it becomes plotted", "return it") is the text behind it.
  Rebound that is given is such a row with rebound's own routine (CR 702.88a), and the program says that it has rebound.
- A move to a graveyard that goes to exile and has "when you do, ..." or anything else behind it that no step says
  has a row of its own for each object that moves (`replace::body::behind_move`; CR 614.6, 603.12a). The row names
  the card in exile, not the object that left (CR 400.7), so a text can return it later. A text that asks what the
  object was, or how many there were, is not read.
- An object that goes to exile instead is exiled with the source of the effect (CR 607.2a). On a face with an ability
  that reads those cards, the row of the move has one more step, which writes the link behind the move and what the
  source has the ability from (CR 607.5): the link is there though the source left at that time. A replacement that an
  effect makes, and one of an object's own move, is refused on such a face.
- What a text moves in place of a loss could die at the same time, and then a player chooses where it goes: such a
  text is not read.
- What is done *instead* of damage is part of that event (CR 614.6) and is never such a row: the front end refuses
  what no step says.

Known: while the routine runs, and so while it asks, its ability is an object on the stack, and a count
of the objects there would include it. No routine of a compiled card makes such a count. Before a card
whose routine reads the stack, or lets a player do so, comes on, that object has to be left out of what
the rules see of the stack: the one place that lists its objects skips the ability of a `Resolve` frame
right above a `Replace` frame at stage `RAN`.

**Protection** (CR 702.16e; w5-attach2): protection from a quality is a
prevention effect that is always on, so it is not an index entry. Phase 1
checks a `DamageDealt` row before its probe: a live damaged permanent whose
`chars` protection byte names one of its live source's colours loses the row
(result `PREVENTED`). It prevents all of the damage, so its place among
plain replacement entries (616.1) cannot change the outcome, and those are
not probed. A prevention that does something when applied is different: a
shield is used up (CR 615.7), a static prevention removes or puts counters or
has another rider (615.5), and a shield counter's prevention removes the counter
(122.1c). The row is probed and those entries are the
candidates of the 616.1 choice, asked of the damaged object's controller.
Applying one does its work and protection then prevents what is left;
declining one is protection first, so nothing of it happens. A shield with an amount and a
further effect (615.5), or one that moves the damage (614.9), also lists the parts of the amount
(615.7), behind the other codes so that these keep their index in a save or a recording, when the rest is sure to be used up on damage of other sources that neither protection nor
another shield prevents. Splits that need such damage are not listed: no frame records that a shield
was used in part on damage that protection then removed. A plain shield lists no parts, since they
change nothing.
A plain prevention is not asked about, static or a shield for all of the damage that is not "next time":
either order leaves no damage. Such a shield applies unasked, so its use is heard
as a prevention (CR 615.13). The order can still matter to such a trigger, which hears one application
for all sources of a batch: that choice is not offered. Damage that can't be prevented (CR 615.12) is skipped by it. Cost: one `chars` byte per damage row probe, and the
source's colours only when that byte is set. A departed source's last known
colours are not read.

**Damage to another recipient** (CR 614.9). Routine form 15 (`UMBRA_ARMOR`) uses its 12-bit
argument as a sub-code (`repl_index::permanent`): 0 umbra armor, 1 damage to the entry's source
permanent, 2 damage to the entry's controller. `apply_entry` dispatches 1 and 2 to
`replace::damage_to`, which sets the `DamageDealt` row's recipient `b` and nothing else: the amount,
the damage source and the combat and can't-be-prevented flags stay. The destination must still be
a phased-in creature, planeswalker or battle on the battlefield, and neither seat may have left; if
not, the entry does nothing to the row. The entry is class other with no prevention flag, so 615.12
damage is redirected too. The entry is already in the row's applied set (614.5), and the phase 1
loop probes the changed row again (616.1f), so a prevention or doubling of the new recipient applies.
Life loss, marking, lifelink and commander damage are staged from the final row.

A redirect a resolution creates (CR 614.9, 615.7) is a plain shield row whose `rider` holds the
routine id of sub-code 1 or 2 (`permanent::shield_redirect`: no prevention flag). `damage_to` reads
the destination off the row: `Shield::source` (the permanent that made it) or its controller. The
covered part (all of the row, or the next N) becomes a row of its own for the new recipient, the rest
is dealt as before, and a `ShieldUse` takes the covered amount. A chosen source lives in
`Shield::source`, so a shield to "this" cannot also key on one: it refuses (as a chosen target does).
A body shield row can redirect too: its definition's sub-code says where to, and 6 is the object the
row keeps as its recipient (whom the damage was for is then a filter row). Damage dealt to that object
anyway stays. A body row that only changes the amount is one of the static forms (multiply, add); "the
next time" stages one `ShieldUse` with the first damage it changed, which ends it (CR 614.1a, 615.8).

"The next time damage would be dealt to this creature" is all the damage of one time, whatever its sources; "the next
time a source would deal damage" is that source's. The first is refused at compile: a prevention that covers a part of
that damage can meet it source by source, and the order the player chose for all of it is not kept (CR 615.7, 616.1).
An effect that names one object ("the next time target creature would deal combat damage") keeps that object as its
row's recipient, and its definition calls it its own source; the text that follows the damage is of what made the
effect (CR 113.7). It lasts when its maker has left the game, so one in place of damage that only its maker carries
out is refused (CR 800.4b).

### Read-sets and write-sets

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| probe | `repl_index` (view); signature of the affected object and of the source (`CHARS_TYPES`, `CHARS_ABILITIES`, `CONTROLLER`, `ZONE` bits) plus each filter's `ctx_reads`; `SHIELDS` | none |
| `Replace` frame | `CONTROLLER`, `OWNER` (decider), `TURN` (APNAP order) | `CONTROL` (frame push with the staged batch, registers, pop) |
| entry routine | the routine's compiled read-set | the write-set of the events it emits |
| shield add, use, end (`ShieldAdd`, `ShieldUse`, `ShieldEnd`; `CeAdd` and `CeEnd` write `CE` only) | `SHIELDS` | `SHIELDS` |
| index refresh for a slot | `SLOT_INPUTS` (`crates/gx-view/src/repl_index.rs`): `ZONE`, `INCARNATION`, `CHARS_BASE`, `PHASING`, `FACE_DOWN`, `DESIGNATION`, `LINK`, `CONTROLLER` (the can't-lose mask's source seat); and `SEAT_INPUTS` (same file): `SHIELDS`, `CE` | `repl_index` (view) |

### Incremental behaviour

![Life of a replacement entry: absent, live, spent](img/07-repl-shield-life.svg)

An entry's presence depends only on the source's zone, abilities and phasing
(CR 614.4), or on a shield row. **Quiet refresh:** a stale index keeps its
bytes when `SHIELDS`' generation equals view word 13 (its value at the last
build) and no slot the dirty summary names with a dirty input, or the view's
owed set names ([03](03-events-journal.md#incremental-behaviour): a take by
another view, or `chars` flipping the slot's `LOST_ALL` flag), was a source at
the last build or is one now; a move of a slot that never was a source costs
one test, and a rebuild runs only for a source. `CE`
stays in the stamp but not in the sum, since every zone move writes it and no
entry reads a record. Filters are not part of presence: they run at probe
time, so a change of controller or type never touches the index.

**Three rebuild forms.** When the quiet test fails, the refresh picks the
cheapest form that writes the same bytes as a rebuild from zero (the numbering
above holds in all three). Three facts choose: whether the view was ever
built (and whether the game's commander test is unchanged since), whether a
slot that is or was a source is dirty or owed, and whether only the shield
rows moved.

![Which part of repl_index is rebuilt: Full, Slots or Shields](img/07-repl-rebuild.svg)

**Given replacement effects** (CR 113.10, 614.1a). A static whose rows are replacement definitions
(`GrantedStatic::repl`) is given like any other: the walk of `chars` keeps its routine in the grantee's chain, a later
"loses all abilities" drops it (613.1f), and a chain that changes owes this view the slot. `repl_index::given` lists the
rows with the grantee as their source, so "you" is its controller and "this object" the grantee. Such a row names what it is
about by a fixed code (the grantee, what that is attached to, a player, anything), as a filter row belongs to the face that
gives it. A program that gives none (`Program::gives_replacement`) pays one flag test a refresh, and a game whose grant
pool is empty one read more; no slot is looked at.

The kept words are what make the two cheaper forms possible. They sit in the
top five bucket sets (ids 123 to 127, which no bucket key uses): the
source-slot set takes four (S bits, one per slot that has entries) and the
counts take one (the slot-entry count, then a byte recording whether the build
tested commanders). **Slots** costs O(sources + S/64) and never O(S);
**Shields** never reads a slot.

### Cost and allocation

- Event with a clear kind bit: one generation compare, one AND, one branch.
  Most events in a game: damage, life change and zone moves on a board with no
  replacement sources.
- Event with k candidates: k signature tests, the residual ops of the few
  that pass, then one more probe per application.
- Pull: shields only, O(shield rows + entries removed); a source change,
  O(sources + S/64) plus the dirty and owed slots; a full rebuild, O(slot
  high-water mark), only on a first build, an owed rebuild or a
  commander-test change.
- Allocation: none. The index is fixed arrays in `derived`, shields fixed rows
  in the store, the ETB projection in `Scratch`.

### Invariants and verify

- `verify` rebuilds `repl_index` from scratch (every object in every zone,
  every shield row, every rules-sourced entry) and compares `live`, `kinds`
  and every bucket.
- Every application adds its entry to `applied`; an assert fails if a probe
  returns an entry already in `applied` (CR 614.5).
- Nested `Replace` depth is not counted yet: no entry routine proposes
  events through `act`, so nothing nests. When routines do, `act` counts the
  nesting and depth never exceeds 8 (a compile-time card error, not a silent
  stop).
- An answer is all or nothing: phase 1 runs on the frame's rows before
  anything is written, and the pop and phases 2 to 4, or the next frame's
  push, run under one undo mark, so a refusal leaves the frame and the batch
  as they were.
- When `step()` returns a replacement choice, every staged row of the batch is
  in the `Replace` frame and `Scratch` holds none (D2); `verify` clears
  `Scratch` at every decision and the game must continue identically.
- `emit` never reads `repl_index`; the probe never reads a facet outside the
  entry filters' declared read-sets (checked under `verify` by recording reads).

### Failure modes

<details>
<summary>Full numbers: failure modes, 9 rows</summary>

| Case | CR | Handling |
|---|---|---|
| Two replacements each want to apply first | 616.1 | decider chooses; one application per probe |
| One replaces a destruction, one the move contained in it | 616.1g, 614.8 | the first; the second waits until no effect on the destruction is left (`qual::destruction_first`) |
| One changes a token creation, one how the token enters | 616.1g, 614.12 | the first; the entry is staged for the token created, after the last effect on the creation (`replace::creation`) |
| Replacement source leaves during the event | 614.4 | entries are fixed at the probe; a later probe sees the refreshed index |
| A replacement would apply to its own output | 614.5 | `applied` inherited by modified and instead events |
| "Can't" and a replacement on the same event | 614.17c | class can't wins; only the inline self-replacement already ran |
| Unpreventable damage meets a shield | 615.12 | rider runs, shield not reduced |
| A token-creation or counter replacement on an event a replacement produced | 614.16 | child events go through `act` and probe the same buckets |
| Index entry cap or shield table full | none | a counted capacity stall, visible to the gate; never a dropped entry |
| A staged batch too large for the control stack at a choice | 616.1 | a counted capacity stall; [04](04-control-stack.md#staged-batch-capacity) counts the events that fit |

</details>

## How the reference engines do it

![One square per gorge rule id over CR 614 to 616, coloured by status.](img/07-gorge-cr614.svg)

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
| gaussian | 1 AND and 1 branch | k signature tests, then one probe per application |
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

<details>
<summary>Full numbers: scenarios, 13 rows</summary>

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
| A "next time" shield on a player; two sources hit the player in one batch: the player chooses which source is served, the other is dealt (`scenarios/615/owner624-*`) | 615.7, 615.8 |
| Lethal damage kills creatures of three seats in one batch, each seat's "dies, exile instead" choice asked in APNAP order, not batch order (`scenarios/616/owner624-*`) | 101.4, 616.1 |
| Wrath of God over five creatures, two with "if it would die, exile it instead" from two sources: the owner orders; a fork at the choice finishes the same batch from the `Replace` frame | 616.1, D2, D7 |

</details>
