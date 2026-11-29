# Intents in, views out: the wire protocol and what a client is for

A client of gaussian never decides what is legal. The server lists each
decision's options with stable ids, the client answers with one of those ids,
and the server checks the answer before the engine sees it. This article shows
that protocol, the reasons behind each part of it, and what that leaves a
client to do.

| A client sends | A client is sent |
|---|---|
| who it is (`hello`: game, seat, token) | its seat's view of the board, with hidden cards left out |
| an answer: the decision's tag and option ids | the decision, with every legal option listed |
| a request: `resync`, `export`, `bye` | the events it may see, and each card's definition once |

Sources: the design topic [17](../hld/17-wire-protocol.md) (sessions and the wire
protocol), [04](../hld/04-control-stack.md) (decisions, the legal list, action codes),
[12](../hld/12-state-blob.md) (the seat view), and the code in
[`crates/gx-server/src`](../../crates/gx-server/src) and
[`crates/gx-client/src`](../../crates/gx-client/src).

## The shape

```mermaid
flowchart LR
  subgraph client[Client]
    R["render view"] --> I["read input"]
  end
  subgraph server[gx-server]
    CHK{"answer listed?"} -->|yes| ENG["engine applies"]
    CHK -->|no| REF["refused"]
    ENG --> FIL["filter per seat"]
  end
  I -->|"answer: tag, ids"| CHK
  FIL -->|"update, decision"| R
  REF -->|refused| R
```

The client holds no rules. Everything that needs rules (what may be done, what
it does, who may see it) runs on the server, against the one store.

## One decision round

```mermaid
sequenceDiagram
  participant A as answering client
  participant S as server
  participant E as engine
  participant O as other clients
  S->>A: decision with options
  A->>S: answer tag and id
  S->>S: check tag, seat, id
  S->>E: apply listed index
  E-->>S: events, next decision
  S-->>A: update, its events
  S-->>O: update, their events
  S-->>A: next decision
```

The next decision goes only to its answering seat, which may be any seat. Every
seat that may see at least one event of the transition gets an `update` with the events it may see
([`Session::publish`](../../crates/gx-server/src/session.rs)). A seat sees no
other seat's options.

## The message set

<details>
<summary>Full table: the message set, 12 rows</summary>

| Direction | `t` | Carries | Sent when |
|---|---|---|---|
| client | `hello` | `v`, `game`, `seat`, `token` | first line of a connection |
| client | `answer` | `v`, `tag`, `ids` | the seat's decision is waiting |
| client | `resync` | `v` | the client lost track (or was told `rollback`) |
| client | `export` | `v` | after the game, to fetch the replay |
| client | `bye` | `v` | leaving; the seat may join again |
| server | `welcome` | `game`, `seat`, `seats` | after a good `hello` |
| server | `view` | `seq`, `view`, `defs` | after `hello` and `resync` |
| server | `decision` | `seq`, `tag`, `seat`, `answerer`, `kind`, `multi`, `stack`, `options`, `view`, `defs` | to the answering seat only |
| server | `update` | `seq`, `events`, `defs`, `rollback` | to each seat that may see an event of the transition |
| server | `over` | `seq`, `winners`, `life`, `turns`, `decisions`, `halt` | to every seat when the game ends |
| server | `refused` | `tag`, `reason` | an answer or request was not taken |
| server | `replay` | `setup`, `answers` | the answer to `export` once the game is over |

</details>

Every message carries `t` and `v` (the protocol version, 1 today:
[`VERSION`](../../crates/gx-server/src/session.rs)). The members are listed in
full in 17's [LLD](../hld/17-wire-protocol.md#messages-from-a-client).

## A worked exchange

Seat 0 joins, is asked its first priority decision of a turn, sends a stale tag,
then plays a land. Lines are abridged (`...`), and ids and slots are
illustrative; `>` is client to server, `<` server to client.

```text
> {"t":"hello","v":1,"game":"g1","seat":0,"token":"9f2c...e1"}
< {"t":"welcome","v":1,"game":"g1","seat":0,"seats":4}
< {"t":"view","v":1,"seq":41,"view":{"seat":0,"active":0,...,"turn":5,"step":3,
     "seats":[{"seat":0,"life":20,"hand":6,"library":88,"graveyard":0},...],
     "zones":[{"z":"hand","zs":0,"objs":[{"o":37,"card":17,"own":0,"ctl":0},...]},...]},
   "defs":[{"card":17,"name":"...","types":...,...},...]}
< {"t":"decision","v":1,"seq":41,"tag":912,"seat":0,"answerer":0,"kind":"priority",
   "multi":false,"stack":0,
   "options":[{"id":0,"act":"pass"},
              {"id":268435493,"act":"play_land","src":{"o":37,"card":17,"own":0,"ctl":0}},...],
   "view":{...}}
> {"t":"answer","v":1,"tag":911,"ids":[268435493]}
< {"t":"refused","v":1,"tag":911,"reason":"stale tag: the posed decision is 912"}
> {"t":"answer","v":1,"tag":912,"ids":[268435493]}
< {"t":"update","v":1,"seq":42,"events":[{"k":"move","seat":0,
     "obj":{"o":37,"card":17,"own":0,"ctl":0},"to":{"z":"battlefield"},"cause":...}]}
< {"t":"decision","v":1,"seq":42,"tag":913,...}
```

The refused answer changed nothing: the same decision, with the same tag, still
waits ([test](../../crates/gx-server/tests/session.rs)). Seats 1 to 3 got the same
`move` with the card in it, because the battlefield is public. Had seat 0 drawn
instead, they would have got `{"k":"draw","seat":0,"obj":{"o":52,"own":0,"ctl":0}}`:
the slot, never the card.

## Why the client sends intents only

A client is code someone else runs. Each thing it could claim is something the
server already knows, so the server never asks.

<details>
<summary>Full table: why the client sends intents only, 7 rows</summary>

| A client could claim | The server instead | Where |
|---|---|---|
| which seat it is | binds the connection to the seat whose token it showed, once | [`Host::hello`](../../crates/gx-server/src/host.rs) |
| that it is its turn to act | checks the seat is the posed decision's answering seat | [`Session::check`](../../crates/gx-server/src/session.rs) |
| which decision it answers | checks the tag is the posed decision's tag | `Session::check` |
| that a move is legal | looks the id up in the options it listed itself | [`Posed::index_of`](../../crates/gx-server/src/posed.rs) |
| several moves at once | allows it only for a declaration, all or none | `Session::answer` |
| what is in a hidden zone | never sends it, so there is nothing to claim | [`view::visible`](../../crates/gx-server/src/view.rs) |
| the game's history | fetches the export only from the server, after the game | `Host::handle` |

</details>

A client that sends garbage gets `refused` and the game does not move. Nothing a
client sends can change state except an id the server listed, from the seat it
listed it for.

## Why a list of options, not a rules library in the client

```mermaid
flowchart TB
  subgraph thick["Client computes legality"]
    T1["rules in client"] --> T2["server re-checks anyway"]
    T2 --> T3["two rules engines"]
  end
  subgraph thin["Server lists options"]
    N1["server enumerates once"] --> N2["client picks an id"]
    N2 --> N3["one rules engine"]
  end
```

| Choice | Chosen | Alternative | Why |
|---|---|---|---|
| who computes legality | the server, once per decision (`legal::enumerate` in [`posed::pose`](../../crates/gx-server/src/posed.rs)) | the client, and the server re-checks | a server must check anyway, so a second rules engine in the client is cost with no trust gained; it can only disagree |
| option id | the engine's action code (class in bits 24 to 31, operand below) | the option's index in the list | an index changes when the list changes; a code names the same action every time it is listed ([04](../hld/04-control-stack.md)) |
| option description | structured: `act`, `src`, `target`, `cost`, `ability` | display text | a browser, a bot and a terminal each render it their own way |
| a declaration | several ids in one answer, applied in order, all or none (D16) | one id per message | a whole-board attack is one intent; a bad id half-way must leave no attacker declared |

Stable ids also make a log readable: an answer `268435493` means "play the land in
slot 37" in any decision that lists it. A client can keep its own keyboard
bindings or remembered choices keyed by id, and they stay correct as the list
around them changes.

## What each seat is told, and never told

```mermaid
flowchart TB
  S["object in an event"] --> K{"known holds seat?"}
  K -- no --> H["slot only"]
  K -- yes --> F{"face down?"}
  F -- no --> V["slot and card"]
  F -- yes --> C{"seat controls it?"}
  C -- yes --> V
  C -- no --> H
```

| Told | Never told |
|---|---|
| its own hand, every graveyard, the battlefield, the stack, exile, command | another seat's hand, any library: their counts only |
| each event kind on the public list, with public operands | frame, effect, designation and history events; a shuffle's new order |
| a card's definition (name, types, power, toughness, cost) the first time that card is visible to it | the card table of the game, which would reveal every deck |
| its own options, when it is the answering seat | another seat's options |
| the export (setup, seed and every answer), once the game is over | the export while the game runs: it holds every deck and the seed |

The rule is one function, [`view::visible`](../../crates/gx-server/src/view.rs),
over the store's `known` mask (CR 400.2, 708.2). Every object on the wire is
written with `o` first and `card` right after it, only when visible, so a test
reads the bytes of a whole game and fails if a hidden slot is ever followed by a
card ([`no_seat_is_sent_another_seats_hidden_cards`](../../crates/gx-server/tests/session.rs)).

Definitions go once per seat ([`view::Defs`](../../crates/gx-server/src/view.rs));
`resync` forgets what was sent and sends the seat's view with every definition it
needs, so a client that lost its state recovers from one message.

## Setup plus answers is the whole game

```mermaid
flowchart LR
  SU[("setup:<br/>decks, seed")] --> RP["re-run engine"]
  AN[("answers<br/>in order")] --> RP
  RP --> RE["replay"]
  RP --> BUG["bug report"]
  RP --> REC["crash recovery"]
  RP --> SP["spectator catch-up"]
```

The engine draws every random result from the store's generator, seeded by the
setup ([03](../hld/03-events-journal.md)), and the session folds every event of
the game into one hash ([`Session::chain`](../../crates/gx-server/src/session.rs)).
So the export, one `replay` line of setup plus answers, plays again to the same
hash, answers and result; a test checks it for a whole game and for a cut-short
game of random seats
([`replay_of_the_export_is_identical`](../../crates/gx-server/tests/session.rs)).

| Use | Built today? | How |
|---|---|---|
| replay of a finished game | yes | `Session::replay` over the export |
| a bug report | yes | the export line is the whole reproduction |
| reconnection | yes, from the live session | the token again, then `resync` ([17](../hld/17-wire-protocol.md#a-seats-connection)) |
| crash recovery | no: proposal | store answers as they are taken; rebuild the session by replay ([18](../hld/18-production-service.md)) |
| spectating | no: proposal | a view with no seat's hidden cards, behind a delay ([18](../hld/18-production-service.md)) |

Tokens never enter the game: they come from the system's random source and only
authenticate a connection
([`token`](../../crates/gx-server/src/bin/gx-server.rs)), so they do not touch
determinism.

## Why JSON lines first

| Property | JSON lines | What a binary or WebSocket transport changes | What it does not change |
|---|---|---|---|
| framing | one message per line; the writer never emits a raw newline ([`json`](../../crates/gx-server/src/json.rs)) | WebSocket: one message per text frame | the message set and its members |
| reading it | a person can read a line in a terminal | binary: needs a decoder to read | validation, visibility, ids |
| size | decimal numbers, member names in every message | binary: smaller, fixed-width fields | what a seat is told |
| browsers | need a bridge to reach TCP | WebSocket reaches a browser directly | the server's checks |
| dependencies | hand-written writer and reader; `deny.toml` allows no JSON crate | WebSocket: a crate allowed in `deny.toml`, or a bridge process | the engine: none of this is in a core crate |

The transport is the last layer. Everything that matters (what is listed, what
is checked, what is hidden) is decided before a byte is framed, so a second
transport carries the same lines and needs no new trust.

## Versioning

| What | Versioned how | Today |
|---|---|---|
| a message | `v` in every message | 1; a `hello` of another version is refused ([`Host::hello`](../../crates/gx-server/src/host.rs)) |
| an export | `v` in the `replay` line | 1; `parse_replay` refuses another ([`wire`](../../crates/gx-server/src/wire.rs)) |
| an option id | the engine's action code layout ([04](../hld/04-control-stack.md)) | not versioned on the wire: proposal in [18](../hld/18-production-service.md) |
| the cards | the pinned face release (IR schema 229, [`ogram`](../../crates/gx-front/src/ogram.rs)) | not named in the export: proposal in 18 |

A new member in a message is a compatible change; a client skips members it does
not know. A changed meaning is a new `v`. An export is only as stable as the
engine and cards it was played on, which is why 18 proposes pinning both.

## What a client is for

| A client does | A client never does |
|---|---|
| renders the view, the events and the options its own way | decides what is legal |
| reads input and maps it to listed ids | sends an id it was not offered and expects it to work |
| keeps local preferences: layout, key bindings, sorting | keeps game state the server did not send |
| proposes conveniences (auto-pass, a shortcut) as ordinary answers the server checks | holds or guesses hidden cards |
| asks for `resync` when unsure | trusts its own copy over a `resync` |

The terminal client is an example of the whole contract: it keeps the definitions
it was sent, the last decision and the last eight events, numbers the options,
and turns a typed number into the listed id; the server checks the rest
([`term`](../../crates/gx-client/src/term.rs)). Auto-pass is a client answering
`pass` on its seat's behalf; a CR 733.2 shortcut, a run of actions proposed at
once, is designed in [04](../hld/04-control-stack.md) as `apply_run` with each
action checked in turn, and is not built.

## Kinds of client

<details>
<summary>Full table: kinds of client, 6 rows</summary>

| Client | Status | Reads | Where |
|---|---|---|---|
| terminal | built | the lines of one seat, rendered in 100 columns | [`gx-play`](../../crates/gx-client/src/bin/gx-play.rs), [`term`](../../crates/gx-client/src/term.rs) |
| bot, in the server | built | its seat's lines, answered through the same `Host::handle` | [`net::spawn_bot`](../../crates/gx-server/src/net.rs), [`bot`](../../crates/gx-server/src/bot.rs) |
| bot, over TCP | built (in a test) | four of them play a whole game | [`tcp_game`](../../crates/gx-server/tests/tcp_game.rs) |
| test harness | built | a session's lines in process, no socket | [`tests/session.rs`](../../crates/gx-server/tests/session.rs) |
| browser | planned (`gx-client::wasm`, empty) | the same lines over a WebSocket | [17](../hld/17-wire-protocol.md#what-a-browser-client-and-the-reference-web-clients-adapter-need) |
| spectator | planned | a seatless view behind a delay | [18](../hld/18-production-service.md) |

</details>

A bot is not special: it reads the `decision` line a person's client reads and
answers with an id, so every bot game exercises the protocol end to end. Four bot
clients over TCP give the in-process driver's game exactly: the same winners,
life totals, decisions and turns.

## References

- [17: sessions and the wire protocol](../hld/17-wire-protocol.md): the full message set, option members, failure modes.
- [04: the control stack](../hld/04-control-stack.md): decisions, the legal list, action codes, tags, `apply_run`.
- [12: the state blob](../hld/12-state-blob.md): the seat view and redaction the server will read when they land.
- [11: anatomy of the reference server](11-anatomy-of-a-reference-server.md): the code behind this protocol.
- [18: from reference server to production service](../hld/18-production-service.md): the plan for users and history.
- [RFC 8259](https://www.rfc-editor.org/rfc/rfc8259) (JSON) and [RFC 6455](https://www.rfc-editor.org/rfc/rfc6455) (WebSocket).
