# Sessions and the wire protocol

A person plays gaussian through a **session**: one seated game held by
`gx-server`, stepped by the engine and spoken to over a small versioned
**wire protocol** of JSON lines. The server lists each decision's legal
actions once as **options** with stable ids, takes an **answer** back, checks
it against what it listed and applies it; every seat is sent only what it may
see (CR 400.2), and bot seats read the same lines a person's client reads.
Terms: [glossary](../glossary.md); decisions [D1 to D31](00-decisions.md) win over this page.

| At a glance | |
|---|---|
| Messages | 8 from a client, 9 from the server (pinned by `crates/gx-server/tests/golden/wire.txt`); one JSON object per line over TCP, a version in each |
| An option's id | the engine's action code: the same action has the same id every time it is listed |
| Hidden information | a card goes to a seat only when the slot's `known` mask holds that seat (CR 400.2, 708.2) |
| Limits | a 16 KiB line, 10 s to `hello`, 64 open connections, 1,024 waiting lines per seat |

## HLD

### Context

![Context](img/17-context.svg)

- `posed` is the one function that knows how the engine poses a decision:
  it reads the legal list `step` left in `Scratch` (`legal::posed`) and the
  decision's `topic`, listing again only on a tag miss.
- `view` asks the engine what a seat may see: `gx-view::seat_view::sees_at`
  per slot, the same rule `gx-blob::redact` applies to a blob
  ([12](12-state-blob.md)): the slot's `known` mask, which the folds narrow to
  the controller for a face-down permanent.
- Options are decoded with `gx_core::legal::operand` (every object operand —
  targets, hand, permanent and legend choices — adds `operand::OBJECT_BASE`;
  for a target answer, values below it name a seat); a `CHOOSE` option names
  its target only when the decision's topic is `Target`.

### Flow

![Flow](img/17-flow.svg)

The session steps the engine under the `Full` journal into a collector, so
it knows every event of a transition ([03](03-events-journal.md)). After the
transition it writes one `update` per seat with the events that seat may
see, then the next `decision` to its answering seat, or `over` to all.

### Decisions

Encoding, transport and option ids are the choices a client sees first; the
rest keep a seat honest (validation, hidden information, tokens) and a game
replayable (determinism, export).

<details>
<summary>Full numbers: every decision with its alternatives, 13 rows</summary>

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Encoding | JSON objects, one per line; a version number in every message | a binary frame; the state blob's sections | readable in a terminal and a browser; a seat view of the blob needs the redaction in `gx-blob::redact` (12) |
| JSON code | the writer is hand-written in `gx-server::json`; the reader is `gx-front::json` | a third-party JSON crate | `deny.toml` allows no JSON crate; `gx-front` needs only `gx-ir`, so sharing its reader makes no cycle |
| Transport | TCP with JSON lines | WebSocket | `deny.toml` allows no WebSocket crate, and a hand-written WebSocket framing is not worth its risk; the browser client runs over HTTP and Server-Sent Events through a server outside this repository, so it needs none |
| Option id | the engine's action code (class and operand, [04](04-control-stack.md)) | the option's index in the list | an index changes when the list changes; a code names the same action every time it is listed |
| Validation | the answer's tag must be the posed decision's, its seat the answering seat, each id listed | trust the client's index | the client sends intents only; a refused answer changes nothing |
| Declarations | several ids in one answer, all or none; a declaration is a set (CR 508.1, 509.1), so the session sorts the ids before applying them: an attack's into option-list order, a block's by attacker row, then blocker slot, which keeps one menace attacker's blockers adjacent (CR 702.111b) (an id the decision does not list is refused with its name), and the declaration stays open until `done` because another creature could still be added; any other multi-id answer keeps its order. The session copies the store and `derived` first and restores both on any refusal | one id per message only | D16's whole-board form; a bad id half-way must leave no attacker declared |
| Hidden information | an object's card goes to a seat only when the slot's `known` mask holds that seat, and a face-down object's only to its controller | send everything and trust the client | CR 400.2, 708.2; the bytes are checked by a test |
| Events | a fixed table of event kinds is sent, each with its public operands only; frame, effect, designation and history kinds are never sent | every event row | a shuffle's order or a hidden choice's value would leak hidden cards |
| Card definitions | sent once per seat, the first time a card is visible to it | the whole card table at join | the card table would reveal every deck |
| Determinism | the export is the setup plus every answer, in order; replay re-plays it | a store blob per decision | the same setup and answers give the same game (03 "Randomness": the seed is in the setup) |
| Seats and tokens | one random token per seat, issued when the game is created; the hello must carry it | open seats | a connection acts for one seat only |
| Export | over the wire only after the game is over | at any time | the setup holds every deck and the seed |
| Layout | the four-seat store (`store::n4`) | generic over layouts | four-seat pods are the headline ([13](13-multiplayer.md)); the bench decks are four |

</details>

## Rules designed here

| Rule | What this topic designs | Rule doc |
|---|---|---|
| 400.2 | what a seat is sent: hidden zones and face-down objects (708.2) stay hidden | [400-408-zones.md](../rules/400-408-zones.md) |
| 117.3, 601.2 | a decision is posed to one seat; the answer is one listed action | [04](04-control-stack.md) |
| 508.1, 509.1 | a declaration may be answered with several ids at once (D16) | [10](10-combat.md) |
| 103.5 | the mulligan decision on the wire like any other | [04](04-control-stack.md) |

This page homes no rule id: each row's id is designed in the doc it names;
this page fixes how a decision and its answer cross the wire.

## LLD

### Messages from a client

A connection's first line is `hello` (a seat) or `create` (a table, then the
connection closes). A seat of a table sends `deck` until every seat holds a
checked deck; then the game starts ([18](18-production-service.md), phase 1).

![Messages from a client](img/17-messages-from-a-client.svg)

<details>
<summary>Full numbers: every client message and the server's answer, 8 rows</summary>

| `t` | Members | Server's answer |
|---|---|---|
| `create` | `v` 2, `format` (a `gx_prog::format` row), `seats` (four of `human`, `fixed`, `random`), `autopay`, `start_choice` (default true), `deal` (optional, see "Fixed deal") | `created`, then the connection closes; or `refused` ("server full: games", a bad format or seat kind) |
| `hello` | `v` 2, `game`, `seat`, `token` | `welcome`, then `table` while the table waits for decks, else `view` and the `decision` if it is this seat's; or `refused` and the connection closes. A game the server does not hold but has recorded is resumed by replay first |
| `deck` | `v`, `main` (names, or `[name, count]` pairs), `commanders` (names) | `table` to every person seated; or `refused` naming the first failure: an unknown card, over 100 cards, or the deck check's error (`Size`, `Copies`, `CommanderCount`, ...) |
| `answer` | `v`, `tag`, `ids` (one id, or several for a declaration) | the next `update`s and `decision`, or `refused` |
| `concede` | `v` | the seat leaves the game (CR 104.3a, 800.4a): every seat's `update`s and the next `decision`; or `refused` (the game is over, the seat already left) |
| `resync` | `v` | `view` with every definition the seat needs, then the `decision` again if it is this seat's; `table` before the game starts |
| `export` | `v` | `replay` once the game is over, else `refused` |
| `bye` | `v` | the connection closes; the seat may join again |

</details>

The message set, each kind's member names and its direction are pinned by the golden file [`wire.txt`](../../crates/gx-server/tests/golden/wire.txt), checked by [`wire_golden`](../../crates/gx-server/tests/wire_golden.rs) (`GX_BLESS=1` rewrites it).

### Messages from the server

`welcome` and `view` answer a `hello`; each transition sends `update`s and the
next `decision`; `over` ends the game and `replay` answers `export`.

<details>
<summary>Full numbers: every server message and its members, 9 rows</summary>

| `t` | Members | When |
|---|---|---|
| `welcome` | `v`, `game`, `seat`, `seats` | after a good `hello` |
| `update` | `v`, `seq`, `events`, `defs`, `rollback` when a rollback undid events already sent (CR 734) | after a transition, to each seat that may see at least one of its events; here and below `seq` counts the messages written to this recipient, without a gap, so it tells nothing of what others were asked. While another seat is asked something in the middle of a cast, an activation, a resolution or a check (kind `choose` or `trigger_order`), the events wait and come with the answer: that seat may be asked only because of a hidden card, and in a game in which it isn't asked nothing stops there. So a client shows another seat's cast, with its targets and costs, or what a spell does, at once when it is done and not step by step; of a choice that players make one after the other a seat is told the earlier ones before its own `decision` (CR 101.4). No seat is told whose answer the game waits for, for any kind of question (`session/held.rs`; CR 400.2, 402.3) |
| `decision` | `v`, `seq`, `tag` (the number of this decision among those posed to this seat), `seat`, `answerer`, `kind`, `multi`, `stack`, `topic`, `picked` when the decision is an open APNAP round over objects (CR 101.4b: the earlier seats' picks as this seat sees them, a pick it may not know without its `card`, CR 101.4a) or a pick or vote for an object that the players make one after the other; `votes` on each of `picked` that has some, its votes so far, when the picks are votes (CR 701.38a; additive); `votes` on the decision when it is a vote for a word: an array, how many votes the option of each `n` has so far (CR 701.38b, 101.4b; additive), `min` and `max` when the decision is a `Choose` pick list over objects (CR 609.3 remaining bounds clamped to open candidates), `ask` or `pay` when a cast frame asks, `options`, `view`, `defs` | to the answering seat of the posed decision |
| `view` | `v`, `seq`, `view`, `defs` | the answer to `resync` and to `hello`; while events wait for the recipient, the game as it was before them |
| `over` | `v`, `seq`, `winners` (seat mask), `life`, `turns`, `halt` when the engine stopped | to every seat when the game ends |
| `refused` | `v`, `tag` when it was an answer, `reason` | after an answer or request the server did not take |
| `replay` | `v` 2, `setup` (`seed`, `mask` when not 0, `life`, `format`, `autopay`, `decks`, `commanders`), `answers`: option ids, and `{"leave":seat}` at a concession's place | the answer to `export` |
| `created` | `v`, `game` (the server's id), `tokens` (one per seat, empty for a bot seat) | to the creating connection only |
| `table` | `v`, `game`, `format`, `seats` (`kind`, `deck`: whether a checked deck is in) | after `hello` and each taken `deck`, to the table's seated people |

</details>

`kind` is one of `priority`, `choose`, `trigger_order`,
`declare_attackers`, `declare_blockers` and `mulligan`; `multi` is true for
the two declarations. `topic` names which choice a `choose` is (`plain`,
`mana`, `target`, `announce`, `hand`, `permanent`, `yes_no`,
`replacement`, `state_based`). A cast frame's announcement adds `ask`: `x`,
`mode` or `share` (CR 601.2b, 601.2d). `source` is the object that asks: the spell being cast, the
source of the ability being activated, the trigger being put on the stack or the object that is
resolving, when the seat may know it or it is on the battlefield or the stack; a decision no object
asks has none (`gx_core::control::cast::asker`). The mana window (CR 601.2g) adds
`pay`: `obj` (the spell), `cost` (the locked total of 601.2f) and `owed` (what
the pool cannot pay, `gx-core::mana::owed`), both in pip-vector order (W, U,
B, R, G, C, snow, generic).

### An option

An option is its stable `id` plus a structured description: what it does
(`act`), its source object, and a cost, target or operand where it has one.

<details>
<summary>Full numbers: every option member, 13 rows</summary>

| Member | Holds |
|---|---|
| `id` | the stable option id: the engine's action code |
| `act` | `pass`, `keep`, `mulligan`, `play_land`, `turn_face_up`, `suspend` (CR 116.2f), `foretell` (CR 116.2h), `plot` (CR 116.2k), `end_effect` (CR 116.2c), `mana`, `cast`, `activate`, `choose`, `order`, `attack`, `block`, `done` or `abandon` (a mana window that can never pay gives up the cast, CR 601.2h, 734.1) |
| `src` | the source object: `o` (its number, [Object numbers](#object-numbers)), `card` when visible, `own`, `ctl`, `st`, `dmg` |
| `cost` | a spell's mana cost in pip-vector order (W, U, B, R, G, C, snow, generic); from the command zone, the commander tax is in the generic part |
| `from`, `tax` | on a cast from the command zone: `command`, and the commander tax (CR 903.8) |
| `target` | `{"seat":s}` or an object, for an attack and for a target of a spell or ability being cast or activated (115.1) |
| `ability` | an activation's ability index |
| `permit` | on a `play_land`, only when not 0: the same land played with another of the permissions that cover it and differ, in the order of their permanents (CR 601.3); the first has no `permit` |
| `attacker`, `attacker_row` | the attacker a block names, an object; its place among the attackers ([Object numbers](#object-numbers)) |
| `n`, `own` | a `choose` option's operand, and the owner of the object numbered `n - 16` when `n` is at least 16 (targets, hand, permanent and legend choices; `operand::OBJECT_BASE`) |
| `src` on `choose` | the object a hand, permanent, legend or library choice picks (additive, #2424): `o`, `card` only where the seat may know it (CR 101.4a, 400.2), `own`, `ctl`; a client shows the card, never `n`. With `gone` 1 (additive, #7116) it is a source of damage that has ceased to exist (CR 609.7a): `card`, `own` and `ctl` are its last known information, and `o` is the number of the ability on the stack that refers to it |
| `operand` on a `choose` decision | what a non-object option's `n` means (additive, #2437): `colour` (0 to 4, W U B R G), `player` (a seat), `damage` (an amount), `as-unblocked` (1: the attacker assigns its combat damage as though it weren't blocked, 0: not; CR 609.4), `type` (a subtype id), `target` (a player or permanent that what enters attacks or enchants, CR 508.4, 303.4f; the option has `target`, as one of a target has), `library` (the card that goes next to one end of its owner's library, among those that go there at one time, CR 401.4: of cards put on top the last one ends on top; the option has `card`, which its owner always knows), `name` (a name index), `word` (a word index); a client labels each option by it. A decision in an APNAP round over objects also lists `picked` (CR 101.4b), which the client shows |
| `about`, `later` on a `choose` decision | where a number is chosen for each of several objects (CR 608.2d), the object this question is about, and how many are asked about after it; of a total shared out, the largest `n` offered leaves one for each of those. For an amount of combat damage (`operand` `damage`, CR 510.1c, 510.1d) `about` is the creature or planeswalker that takes it, `later` how many come after it in the division, and `given` lists who has how much of it so far, each `{"obj":object,"n":amount}`. Where the question is what an entering object attacks or enchants (CR 508.4, 303.4f), `about` is that object; a token isn't there yet, so its `about` has `card` alone |
| `src` on `order` | the pending trigger's source object (CR 603.3b) |

</details>

### The seat view

`view` holds `seat`, `active`, `priority`, `left`, `turn`, `step` (04's base
step list), one row per seat (`life`, and counts of `hand`, `library`,
`graveyard`, plus `pool`, its cells of a unit key and a count, when not empty), and `zones`: the seat's own hand,
every graveyard, the battlefield, the stack, exile and the command zone, each
object written as an option's `src` is. No library and no other seat's hand
is listed; their counts are in the seat rows.

A viewer that is no seat (a spectator, #650, #781) is written the same view
named by `viewer` instead of `seat`: `public` (sent an object's identity only
when every seat still in the game may know it, CR 400.2, and no hand at all)
or `all` (every live object, every seat's hand first; a bot-only table, where
no seat's hidden card can leak). A spectator is written `update` and `view`
lines only, never a `decision`; a session with no spectator attached writes
none (`Session::watch`).

After those members a listed object carries its board facts, each only when
present: `ctr` (counter kind and count pairs, CR 122; public), `att` (the
number of what it is attached to, CR 701.3; public), `tg` (a stack object's targets,
seats or objects, CR 601.2c), `trig` and `src` (an ability on the stack: `trig` is 1 for a
triggered ability, CR 603.3, absent for an activated one, CR 602.2; `src` is the number of its source
while that is in a zone, CR 113.7, and absent for an inherent trigger or a source that left), `atk` (the
seat an attacker attacks, or that defends the planeswalker or battle it attacks, CR 508.1b, 310.9), `blk`
(an attacker's live blockers' numbers in pair order, CR 509.1) and `blkd` (1 while the attacker is
blocked, CR 509.1h; it stays set after the blockers leave), and, only for a battlefield object the seat
knows or one that is face down (its face-down characteristics are public,
CR 708.2; `seat_view::public_chars`), `pt` (power and toughness after layer
7) and `kw` (keyword bits after layer 6), read from `chars` (CR 613.4). A face-down object
on the battlefield or the stack also carries `ty`, its type bits now, so a
client that is not sent its card still writes its type line; the adapter
writes such an object as a nameless creature with no mana cost, and gives
its controller the card's name only as `face_down_peek` (CR 708.2a, 708.5). The session pulls `chars` before
writing a view; when a layer it does not build is live the pull fails and
no `pt` or `kw` is sent. Nothing is computed for the wire: counts and links
are store fields, numbers are `chars` entries.

In a Commander game (CR 903) a seat row also carries `cmdrs` (its commander
card ids, public, 903.3), `cmd_casts` (casts of each from the command zone so
far, 903.8; the tax is twice that) and `cmd_dmg` (combat damage this seat has
taken, one cell per seat and commander in seat order, 903.10a), and an object
the seat knows carries `cmdr` when it is a commander, wherever it is. Each is
written only when present: a game without commanders sends the same bytes as
before. A `cast` option from the command zone carries `from` `command` and
`tax`, and its `cost` already holds the tax in the generic part. A decision
that is a commander's move offer (the 903.9a state-based offer, or the 903.9b
replacement) carries `offer` `commander` and `obj`, read by `Posed` from the
frame (`commander::open_return`) or the replacement index entry
(`repl_index::commander::owner_decides`); no engine code was added.

Every object reference is written with `o` first and `card` right after it,
and `card` only when visible: a hidden object can never appear as
`"o":<number>,"card"`, which is what the hidden-card test searches the bytes for.

### Object numbers

A slot keeps its card for the whole game, and slots are given in deck order, so a slot would tell a seat that was
shown a card once which card lies face down later (CR 400.2, 402.3, 406.3, 708.5). So every recipient (each seat, and
the public spectator) is told its own number for an object (`view::Numbers`):

- An object it knows when the object is first there (CR 400.7) is numbered by its slot, until a card of that player
  that it knew is hidden from it. Each card of that player that it sees from then on gets a drawn number, or its slot
  would tell whether that card or an equal one is seen again. What it knew all along, as a commander that never left the
  public zones, keeps its number, and a token gets its slot. One it does not know gets a number
  past every slot and below 4,080, drawn from the game's seed and `mask`, the recipient, the slot, the
  incarnation and a count. Once that object is gone the number is free, and another object often gets it: the same
  number later says nothing about the two being one card.
- The number stays while it is that object: a permanent turned face down where all saw it is still that permanent. A
  card hidden again in a library, and a hidden card of a library that is shuffled, gets another. So do all hidden
  cards of a hand after an event names one there, and when one that was known there is hidden again.
- A `move` whose object had another number in a public zone carries it as `was`. It is absent for what came from a hand
  or a library, and where several objects arrived face down at once.
- The engine works on several objects in slot order, which would tell their slots apart. So hidden objects of a view are
  listed by number among their places, and so are events in a row on hidden objects of one owner. Attacks and blocks
  declared together, and permanents tapped, damaged, taken over or the like at once, come by number when one of them is
  hidden or has a drawn number (own cards included), as do the options on objects (including `trigger_order` options and
  their `n` row numbers on the wire; native bots receive engine action codes in the same `told_order`, while a search
  seat's searched decisions still see the engine's order), what was picked and the blockers of an attacker.
  For `declare_attackers`, when at least two attackers are offered and any of them is hidden or has a drawn number (own
  or stolen), the session offers options in told order, buffers single-step picks, and applies the complete set to
  `gx-core` in engine slot order (`session::attack`), so the attack cursor is not touched; while picks are buffered, the
  `decision` carries `"given":[{"src":<obj>,"target":<seat|obj>},...]` in told numbers so a reconnecting or second
  client sees what has already been declared, and like `session::divide`, a game resumed from a record mid-declaration
  restarts that declaration from its start.
  A `trigger_order` option's `src` and a `PushAbility` event's `with` follow the object's incarnation (`resolve`), or
  LKI with the departed object's told number when the source has left its zone, never reading an unrelated occupant of
  the slot. A freed slot reused after a seat leaves (or after holding a drawn object) gets a fresh drawn number.
  `view::told_as` says it of each kind. So do objects that came to a zone at once, in the events and in the view's list.
  A graveyard keeps its order across separate events (CR 404.2), while cards put into a graveyard at once in one batch
  come in told-number order when any of them is hidden or has a drawn number.
- `attacker_row` is such a place too: the rows of the attackers are dealt out by their numbers. A client finds the
  attacker by the option's `attacker`, not by counting `attack` events.
- An option's `id` and `n` hold the number in the slot's place. The session finds the posed option with that id for that
  seat; the engine's own code is refused as not listed, or a guess would tell a slot. A record and a native seat use the
  engine's codes (`Session::answer_codes`).

A recipient's numbers go on with what it is told: event by event as its `update` is written, each event with the
numbers of that moment, then up to the game as it stands. So while events wait for it ([Events sent](#events-sent)) its
numbers wait with them. Who is written nothing is counted as told, so a replayed or resumed game gives the same ones.
The all-seeing viewer is told slots. Cost: one slot read per slot and recipient, per engine step.

`mask` in the setup is a second draw from the system's random source. Shuffles and bots use the seed; were the numbers
drawn from it alone, they would be one more way to look for it. It is written in the record, so a replay gives the same
numbers. It is 0, and not written, where the seed is named (`--seed`) and in older records.

### Events sent

![Events sent](img/17-events-sent.svg)

<details>
<summary>Full numbers: every event kind sent and its operands, 8 rows</summary>

| Event kinds | Sent as | Operands sent |
|---|---|---|
| `ZoneMove` | `move` | `obj`, `was` (its number before, when that was another), `to` (zone and its seat), `cause` |
| `Draw`, `Tap`, `Untap`, `PhaseOut`, `PhaseIn`, `TurnFaceUp`, `TurnFaceDown`, `Unattach`, `RemoveFromCombat`, `ControlChange`, `CastCommitted`, `PushSpell`, `Reveal`, `LookAt` | their names in snake case (`cast` for `PushSpell`) | `obj` (and `seat` where the row has one) |
| `Attach`, `DeclareAttacker`, `DeclareBlocker`, `MarkDamage`, `DamageDealt`, `PushAbility` | `attach`, `attack`, `block`, `mark_damage`, `damage`, `ability` | `obj`, `with`, and `n` and `combat` for damage |
| `GainLife`, `LoseLife`, `AddMana`, `SpendMana`, `AddCounters`, `RemoveCounters`, `StepBegin` | their names | `seat` or `obj`, `n` |
| `Shuffle`, `EmptyPool`, `TurnBegin`, `PriorityTo` | their names | `seat` only: a shuffle's new order stays home |
| `PopStack`, `SetFace`, `Chance`, `SeatLeaves`, `GameOver` | `resolve`, `set_face`, `chance`, `seat_leaves`, `game_over` | `obj` and `cause`; a chance's `bound`, purpose and, but for a draw that orders hidden cards (purpose 6, it would tell their order), `value`; a seat mask |
| `LinkSet` of a secret choice, as it is revealed (CR 101.4) | `chose`, one for each answer | `seat`, `obj` (what asked), `n` (a number; a word by its place from 1; a player by the bit of the seat); before the reveal nothing is sent |
| every other kind | not sent | none |

</details>

An object in an event is written as in the view, with `card` only when the
object was visible to the receiving seat as the event, with all that happened
at the same time, left it (CR 400.2, 701.20a): the collector keeps the object
with the event. A card that is revealed and then put into a library is named
in its `reveal` and not in its `move`. What lies face down
as its owner leaves is revealed (CR 708.9), as is a foretold card (CR 702.143f):
its `move` carries `o` and `card` although it is in no zone; a token or a copy has
no card to name. `game_over` lists the face-down permanents and spells and the
foretold cards as `shown`, absent when there are none.

### Visibility

![Visibility](img/17-visibility.svg)

The `known` mask is the `ZoneMove` fold's ([01](01-store-identity-zones.md)):
every seat in a public zone, the owner in its hand, no seat in a library.

### A seat's connection

![A seat's connection](img/17-a-seat-s-connection.svg)

A dropped seat joins again with the same token and is sent a `view` and
the posed decision: the session never waits on a connection.

### Determinism

A session is a pure function of its setup and its answers: the setup's seed
(drawn from the system's random source when the game is created, unless the
host names one, and printed by the server; a constant default would let any
client replay the deal offline) seeds the store's generator before `game::start`, and every random result is
drawn from the store ([03](03-events-journal.md)). The session folds every
event row of the game into one hash; a replay of the export gives the same
hash, the same answers and the same result (tested).

A concession is part of the game: the export's version 2 writes it as
`{"leave":seat}` among the answers, where it was made, and a replay concedes
there. The engine withdraws every decision a left seat was posed and asks
it nothing after ([13](13-multiplayer.md) "Leave"), so the session answers
nothing for it and the record holds only the leave; a decision still posed to
a left seat would be the engine's fault, refused and undone. A replay reaches
the same event hash at every entry, with concessions at many points (tested,
[`record.rs`](../../crates/gx-server/tests/record.rs)). Version 1 exports
(answers only) are still read. The game record of
[18](18-production-service.md) is the same entries, one line each, with the
event hash after each.

**Fixed deal.** A `create` may carry `"deal":{"seed":u64,"toss":seat,
"libraries":[[name,...] x 4]}` for reproducible and cross-engine games. The
seed is any integer from 0 to 2^64 - 1; a negative or fractional seed is
refused with a reason that names the seed, and the setup writes the seed
unsigned. Each
library lists a seat's cards top first and must be that seat's deck less its
commanders as a multiset (CR 103.3, 103.5); otherwise the `create` is
refused naming the seat and the first card that does not match, and a bot
seat is checked at once, a person's deck when the table starts. `toss` is the seat that wins the random result (CR 103.1). A dealt table runs every
transition with a recorded chance source: the toss, each live seat's opening
shuffle (the permutation that makes its named library; a seat that leaves before
the deal is skipped) and every later result (mulligans and later shuffles draw
from `seed`) are stored in their events, so a replay never reads a generator
([`deal.rs`](../../crates/gx-server/src/deal.rs); tested in
[`w11_deal.rs`](../../crates/gx-server/tests/w11_deal.rs) and
[`deal_concede.rs`](../../crates/gx-server/tests/deal_concede.rs)). `start_choice`
(default true) makes the toss winner choose the starting seat through one
`choose` listing the four seats (CR 103.1) before any hand is dealt; `false`
makes the toss winner start. Both are part of the setup the record and the
export carry (`start_choice`, `deal`; absent means off). The reference web
client's tables still draw the starting seat.

### Read-sets, costs and allocation

None of these paths is in a core crate, and none changes engine state: the
engine's own per-transition cost is the same as under the bench driver plus
the `Full` journal's appends. The session's allocation sites are listed in
the module docs and below; none is on an armed thread.

<details>
<summary>Full numbers: each session path's cost, 6 rows</summary>

| Path | Runs | Cost | When no session runs |
|---|---|---|---|
| collector `append` | per event, under `Full` | one push, with a copy of the slots of the one or two objects it names | nothing: the engine is generic over the journal; other callers keep `NoJournal` and its empty log |
| event filter | per event, per seat | one table lookup by kind, plus one `known` read per object operand of the kept copy | not reached |
| option listing | per decision | one `legal::enumerate`, as the bench driver | not reached |
| option description | per option | one slot read; a cast also reads the program's spell row | not reached |
| seat view | per decision, for the answering seat only | O(slots in the listed zones) | not reached |
| answer check and snapshot | per answer | one scan of the listed codes and two copies (store and `derived`) | not reached |

</details>

<details>
<summary>Full numbers: each allocation site, 8 rows</summary>

| Allocation | Where | How often |
|---|---|---|
| the store, `derived` and `Scratch` boxes | `Session::new` | once per game |
| the event rows not yet told to every seat | the collector | per transition, reused only by length |
| the game before the events that wait for a seat | `session::held` | per question that holds them back |
| the legal list | `posed::pose` | per decision |
| a snapshot's two boxes | `Session::answer` | per answer |
| every message string, and definitions sent | `session`, `view`, `json` | per message |
| a seat's waiting lines | `session`, `host` | per message |
| a line read, a parsed value | `net`, `wire` (through `gx-front::json`) | per message |

</details>

### Failure modes

![Failure modes](img/17-failure-modes.svg)

<details>
<summary>Full numbers: every failure and its handling, 19 rows</summary>

| Case | Handling |
|---|---|
| malformed line, unknown `t` | `refused`, nothing changes |
| wrong token, seat taken, no such game | `refused`, connection closed |
| answer from a seat no decision waits on, stale tag, unlisted id, no id, several ids for a non-declaration | `refused` with the reason; state, answers and event hash unchanged (tested) |
| one bad id in a declaration's list, or in any later group of one seat's chained answers (`Session::answer_chain`: a declaration then its `done`, a trigger order's rows) | the whole chain is refused; one snapshot restores the store and `derived`, the legal list's tag is cleared (04 "Flow"); the record is appended once, after the chain's last id |
| the engine refuses a transition | `refused` with the engine's error, state restored |
| an answer makes more happen at once than the engine has room for (`CapacityExceeded`) | `refused` with a reason that says so, state restored: the question stands, and the seat gives another option or concedes. A bot is given the next option instead; when it has none left, or a game's bots were refused 64 times, `over` with `halt` (`session::full`) |
| the engine halts at a frame with no handler | `over` with `halt` |
| a rollback reaches events already sent (CR 734) | the next `update` carries `rollback`; the client asks for `resync` |
| a line longer than 16 KiB | before `hello`: `refused`, connection closed; after: connection closed (`net::Limits::line`) |
| no `hello` within 10 s | `refused` ("no hello"), connection closed (`Limits::hello`) |
| a 65th open connection | `refused` ("server full"), closed at once (`Limits::connections`) |
| more than 1,024 lines wait for a seat (it sends and does not read) | the seat is dropped: connection closed, its waiting lines freed; it joins again and is resynced (`Limits::waiting`). Dropping lines instead would leave the client's state wrong without telling it |
| one write to a seat blocks for 30 s | the seat is dropped as above (`Limits::write`) |
| a seat's connection ends for any reason (a panic in the handler included) | the seat leaves and every line waiting for it is freed; a seat no connection holds keeps no lines |
| a `create` while 64 games and tables are held | `refused` ("server full: games", `host::Caps::games`); finished games with no person seated, and tables that waited out `Caps::table` creates for their decks, are freed first ([18](18-production-service.md), "Freeing") |
| a line for a game the host has let go | the seat's next write is `refused` ("game closed: <reason>"), then the connection closes; the reason says which path took it (`host::Closed`: reaped, a table that waited out its creates, or `seat N handler panicked: <message>`) |
| an answer with more ids than the decision lists | `refused`, nothing changes |
| an answer or concession past 20,000 in one game | `refused` ("the game reached its answer limit", `Caps::answers`); the game holds where it is |
| the record cannot be appended | `refused` (`record: ...`); the answer is undone and no seat is told of it |

</details>

## What a browser client and the reference web client's adapter need

The module map names `gx-client::wasm` (the browser client) and
`gx-client::adapter` (the reference web client's adapter); neither is built.
From this protocol they need:

1. A WebSocket transport carrying the same lines, one message per text
   frame: a bridge process, or a WebSocket crate allowed in `deny.toml`.
2. The `decision` message as is: `options` with stable ids and structured
   descriptions, so an adapter maps its own action shapes onto ids without
   re-running rules (D22's intents are the same idea between engines).
3. The `update` stream and `resync`, so a client keeps a board without the
   store; `defs` for names, types, power and toughness, and costs.
4. For the adapter: a seat-view message keyed by its own object ids. Slots
   are reused after an object ceases to exist, so the adapter keeps its own
   map from (number, the `move` event that put it there) to its ids.

## The web server is outside this repository

The browser client and the HTTP server behind it moved out on 12-27, so this repository holds the
engine and no web code. That server is an adapter: it imports the engine as crates pinned at a
commit, runs `gx-server` sessions in its own process, and reads only the seat's own lines (`update`,
`decision`, `over`, and the `view` of a `resync`), so it cannot send a card the seat may not know
(CR 400.2). It answers through `Session::answer_chain`, `Session::concede` and `Session::mute`, asks for advice
with `Session::advise`, and searches on a copy from `Session::position`.

It builds against public items of `gx-server`, `gx-bench` (`real_cmdr`), `gx-front`, `gx-compile`,
`gx-policy`, `gx-encode`, `gx-scenario`, `gx-alloc` and the core crates. An item there with no caller
in this repository may still have one in it.

## Worked example: the life of one answer

`gx-server` is a reference: it shows what the engine needs around it to be played by people, and each
promise below is pinned by a test under [Scenarios](#scenarios). Each question has one home. Only `posed`
knows how the engine poses a decision, and only `view` decides what a seat may see.

<figure class="strip"><ol>
<li><b>Clients</b><span>gx-play over the network, or a bot thread</span></li>
<li><b>Host</b><span>net, wire: reads a line, finds the seat's session</span></li>
<li class="hi"><b>Session</b><span>checks the answer, poses options, filters the view</span></li>
<li><b>Engine</b><span>gx-core apply, legal enumerate, the store</span></li>
</ol><figcaption>An answer passes from a client through the host to its session, the only piece that touches the engine.</figcaption></figure>

<details>
<summary>Full table: the pieces of the server, 11 rows</summary>

| Piece | File (in `crates/gx-server/src`, the client in `crates/gx-client/src`) | Responsibility | Deliberately does not |
|---|---|---|---|
| session | `session.rs` | one game: setup, step, check an answer, apply it all or none, write each seat's messages, export and replay | know about sockets, tokens or threads |
| posed | `posed.rs` | list a posed decision's options once; map an option id to `apply`'s index | describe options or decide visibility |
| view | `view.rs` | the visibility rule; a seat's view, events and options as JSON | change state |
| wire | `wire.rs` | the client messages, the export line, a typed reading of `decision` | validate an answer against the game |
| json | `json.rs` | the JSON writer: members in written order, never a raw newline | parse (the reader is `gx-front::json`) |
| host | `host.rs` | games by id, seat tokens, one line from a seat, replies | do any I/O |
| net | `net.rs` | TCP: a reader and a writer thread per connection; bot seats | parse or judge a message beyond `bye` |
| bot | `bot.rs` | the fixed and random policies, over the `decision` message only | read the store or the session |
| real | `real.rs` | the bench's real-card game as a setup | build a program from deck lists |
| `gx-server` binary | `bin/gx-server.rs` | flags, tokens from the system's random source, bot seats, exit when done | judge a game |
| terminal client | `term.rs`, `bin/gx-play.rs` | draw a seat's board in 100 columns, number the options, send the chosen id | validate beyond "is this a listed number" |

</details>

![The life of one answer, from the reader thread to the writer threads.](img/17-life.svg)

<details>
<summary>Full table: the life of one answer, 13 rows</summary>

| # | Step | Code |
|---|---|---|
| 1 | The connection's reader thread reads one line; `bye` ends the loop | `net::connection` |
| 2 | Lock the host; parse the line | `Shared::lock`, `Host::handle`, `wire::read` |
| 3 | Read `tag` and `ids` (each a u32), or reply `refused` | `wire::read_answer` |
| 4 | The seat is the connection's, fixed at `hello` by a constant-time token compare | `Host::hello`, `same` |
| 5 | Check: a decision is posed, this seat answers it, the tag is its tag, at least one id | `Session::check` |
| 6 | Several ids only for a declaration | `Session::answer_chain` (`NotMulti`) |
| 7 | Copy the store and `derived`, for all or none | `Session::snap` |
| 8 | For each id: find it in the listed codes, `apply` its index under the `Full` journal | `Session::apply_one`, `Posed::index_of` |
| 9 | Record the answer; list the next decision's options once | `Session::settle`, `posed::pose` |
| 10 | Any refusal: restore both copies, clear the legal list's tag, reply `refused` | `Session::restore` |
| 11 | Fold this transition's events into the game hash; per seat, write an `update` of the events it may see | `Session::publish`, `Session::update` |
| 12 | Write the `decision` for its answering seat, or `over` for all | `Session::decision_line`, `over_line` |
| 13 | Unlock; notify; each writer takes its seat's lines and writes them | `Host::take`, `net::write_loop` |

</details>

Steps 5 to 10 are the whole trust boundary: a client's bytes reach the engine only as an index the server
found in its own list.

**Threading.** Readers, writers and bot threads share one `Mutex<Host>` (`net::Shared`), so one thread
writes game state. Every handled line, join and leave notifies one `Condvar`, which wakes the writers, the
bots and the main thread. A writer drops the lock before it writes to its socket; a bot answers under the
lock through `Host::handle`, from its seat's lines only; sockets set `TCP_NODELAY`. A dropped seat is
marked not joined, joins again with the same token and is sent its view and the waiting decision. A session
never waits on a connection: an answer that does not come leaves the decision posed. One lock is enough for
one four-seat game, and it is the first thing a busier server replaces ([18](18-production-service.md)).

**What one answer costs.** The core crates are `no_std` with no `alloc` (D2, [14](14-speed-alloc.md)); the
server is an edge crate that allocates freely, on threads the allocation checker does not arm, and none of
its work changes engine state (sites above under "Read-sets, costs and allocation").

<!-- gen:answer_chart -->
![Per answer, the server's copy of the store costs more than the engine's own decision (four seats, Callgrind Ir).](img/17-answer.svg)
<!-- /gen:answer_chart -->

<!-- gen:answer -->
An estimate from two measured rows: `real_game` (13,230 instructions per posed decision of a real game, the policy reading the legal list included) and `fork` (50,973 per copy of the store and `derived`, which the per-answer snapshot is), both Callgrind at four seats on the measured profile (thin link-time optimisation, 16 codegen units), measured at `3dbe90d5e2` ([results](../bench/methods.md#bench-results)). Callgrind counts every copied word, so the copy is overstated against wall time; JSON writing is not measured. Even so, the all-or-none copy costs more than the decision it protects; an undo mark is the engine's own way to take back an attempt (`search_mark`: 17,593 per action tried, apply included) and is the obvious replacement.
<!-- /gen:answer -->

**Limits of the reference.** Four seats only (`Session` is typed to `store::n4`; `n8` exists in
`gx-state`; planned, D30: the session takes the play layout, so the two-seat build seats two). One lock for every game. Seat tokens are bearer secrets with no accounts: whoever holds one is
that seat. A concession is recorded as a leave, and there is no game clock. The visibility rule is
computed in `view` from the `known` mask, though `gx-view::seat_view` and `gx-blob::redact` now exist
([12](12-state-blob.md)). The production plan for the rest is [18](18-production-service.md).

## How the reference engines do it

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|
| gorge | [`sse.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/server/host/httpapi/sse.go#L23), [`api.ts`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/web/src/lib/api.ts#L254) | HTTP routes plus one Server-Sent-Events stream per page; the client reads the seat's view and decision by GET and answers by POST with a bearer token | sound for a browser: no WebSocket needed | the web server outside this repository speaks it |
| Forge | not read for this page | not read | not established | as above |
| XMage | not read for this page | not read | not established | as above |
| phase.rs | not read for this page | not read | not established | as above |

The host protocols have not been compared.

## Scenarios

<details>
<summary>Full numbers: scenarios, 8 rows</summary>

| Test | Proves |
|---|---|
| four bot clients over TCP play the bench's real-card game to the end | the same winners, life and turns as the in-process driver |
| invalid answers | each is refused; nothing changes |
| several ids for a declaration, one of them bad | all or none (D16) |
| a whole game, every line to every seat | no hidden card is sent (CR 400.2) |
| two games that differ only in a question to one seat: an opening hand, a drawn card, cards looked at | every line to the other seats is the same to the byte, `over` included (CR 400.2, 103.6) |
| export and replay, a whole fixed game and a cut-short random one | the same event hash, answers and result |
| a whole game rendered by the terminal client | every line fits 100 columns |
| a declaration's attack and its `done` chained, a bad id after the `done` | all or none across the chain; one record append for the whole chain |
| the terminal client creates a table, sends a deck list, plays and concedes | the server takes each line; the left seat is asked nothing |

</details>

## References

- Comprehensive Rules at the pin: the URL in [`tools/spike/pins.toml`](../../tools/spike/pins.toml); rule ids only here.
- [RFC 8259](https://www.rfc-editor.org/rfc/rfc8259): the JSON data interchange format.
- [RFC 6455](https://www.rfc-editor.org/rfc/rfc6455): the WebSocket protocol, for the planned browser transport.
- [26 policies](26-policies.md) and [Bots and policies](../policies.md): in-process native bot seats (`native-<baseline>`) through `gx-policy` and live-table refusal of clairvoyant seats.

<!-- gen:provenance -->

---

*Provenance.* Measured at `3dbe90d5e2` on 2027-01-02 03:15 UTC, measured profile (thin link-time optimisation, 16 codegen units), binary SHA-256 `9dd6dbe70b2010c6`. Counters and tools: Callgrind from valgrind-3.26.0; the hardware counter from perf version 7.0.14; rustc 1.98.0 (88d9e12ae 2026-08-18); C library glibc 2.43; hardware-counter host x86_64 cpu family 26, model 68, stepping 0, kernel 7.0.0-44-generic, 1-minute load 18.9 to 18.2 on 32 cores. Reference engines: gorge and dirac at gorge `28d54c578e`; their numbers are not reproducible from this repository unless a row says so. Every number on this page with its source file, row and counter: [`bench-manifest.json`](spec/bench-manifest.json). Re-make it: `python3 tools/bench/article_charts.py`.
<!-- /gen:provenance -->
