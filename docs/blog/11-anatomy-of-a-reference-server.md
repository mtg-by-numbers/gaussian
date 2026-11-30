# A reference server

`gx-server` is a small program that seats four players at one game and speaks
the [wire protocol](10-wire-protocol-and-clients.md) to them. It is a reference:
it shows what the engine needs around it to be played by people, with every
promise pinned by a test, and it says plainly what it does not do yet. This
article walks through its pieces, follows one answer through the code, and
lists its limits.

Sources: [17](../hld/17-wire-protocol.md) (the design), the crate
[`gx-server`](../../crates/gx-server/src) and its tests, the terminal client
[`gx-client`](../../crates/gx-client/src), and the bench pages
([results](../bench/methods.md#bench-results), [search sim](../bench/methods.md#search-sim)).

## The pieces

```mermaid
flowchart LR
  subgraph clients[Clients]
    TP["gx-play"]
    BT["bot thread"]
  end
  subgraph srv[gx-server]
    NET["net"] --> HOST["host"]
    HOST --> SES["session"]
    SES --> POSE["posed"]
    SES --> VIEW["view"]
    HOST --> WIRE["wire"]
    VIEW --> JSON["json"]
  end
  subgraph core[Engine]
    ENG["gx-core apply"]
    LEG["legal enumerate"]
    ST[("store")]
  end
  TP --> NET
  BT --> HOST
  SES --> ENG
  POSE --> LEG
  VIEW --> ST
```

<details>
<summary>Full table: the pieces, 11 rows</summary>

| Piece | File | Responsibility | Deliberately does not |
|---|---|---|---|
| session | [`session.rs`](../../crates/gx-server/src/session.rs) | one game: setup, step, check an answer, apply it all or none, write each seat's messages, export and replay | know about sockets, tokens or threads |
| posed | [`posed.rs`](../../crates/gx-server/src/posed.rs) | list a posed decision's options once; map an option id to `apply`'s index | describe options or decide visibility |
| view | [`view.rs`](../../crates/gx-server/src/view.rs) | the visibility rule; a seat's view, events and options as JSON | change state; it only reads the store |
| wire | [`wire.rs`](../../crates/gx-server/src/wire.rs) | the client messages, the export line, a typed reading of `decision` | validate an answer against the game |
| json | [`json.rs`](../../crates/gx-server/src/json.rs) | the JSON writer: members in written order, never a raw newline | parse (the reader is `gx-front::json`) |
| host | [`host.rs`](../../crates/gx-server/src/host.rs) | games by id, seat tokens, one line from a seat, replies | do any I/O |
| net | [`net.rs`](../../crates/gx-server/src/net.rs) | TCP: a reader and a writer thread per connection; bot seats | parse or judge a message beyond `bye` |
| bot | [`bot.rs`](../../crates/gx-server/src/bot.rs) | the fixed and random policies, over the `decision` message only | read the store or the session |
| real | [`real.rs`](../../crates/gx-server/src/real.rs) | the bench's real-card game as a setup | build a program from deck lists |
| `gx-server` binary | [`bin/gx-server.rs`](../../crates/gx-server/src/bin/gx-server.rs) | flags, tokens from the system's random source, bot seats, exit when done | host more than one game |
| terminal client | [`term.rs`](../../crates/gx-client/src/term.rs), [`gx-play.rs`](../../crates/gx-client/src/bin/gx-play.rs) | draw a seat's board in 100 columns, number the options, send the chosen id | validate beyond "is this a listed number" |

</details>

The split follows the rule that each question has one home. Only `posed` knows
how the engine poses a decision today, and only `view` decides what a seat may
see; when the engine's own seat view lands, `view` reads it and nothing on the
wire changes ([17](../hld/17-wire-protocol.md#context)).

## The life of one answer

```mermaid
sequenceDiagram
  participant R as reader thread
  participant H as host
  participant S as session
  participant E as engine
  participant W as writer threads
  R->>H: line from seat
  H->>H: parse, read answer
  H->>S: answer from seat
  S->>S: check, copy store
  S->>E: apply index
  E-->>S: outcome, event rows
  S->>S: list next options
  S->>S: filter events per seat
  S-->>H: lines queued per seat
  R->>W: notify all
  W-->>W: take lines, write
```

<details>
<summary>Full table: the life of one answer, 14 rows</summary>

| # | Step | Code |
|---|---|---|
| 1 | The connection's reader thread reads one line; `bye` ends the loop | `net::connection` |
| 2 | Lock the host; parse the line | `Shared::lock`, `Host::handle`, `wire::read` |
| 3 | Read `tag` and `ids` (each a u32), or reply `refused` | `wire::read_answer` |
| 4 | The seat is the connection's, fixed at `hello` by a constant-time token compare | `Host::hello`, `same` |
| 5 | Check: a decision is posed, this seat answers it, the tag is its tag, at least one id | `Session::check` |
| 6 | Several ids only for a declaration | `Session::answer` (`NotMulti`) |
| 7 | Copy the store and `derived`, for all or none | `Session::snap` |
| 8 | For each id: find it in the listed codes, `apply` its index under the `Full` journal | `Session::apply_one`, `Posed::index_of`, `Session::engine` |
| 9 | Record the answer; list the next decision's options once | `Session::settle`, `posed::pose` |
| 10 | Any refusal: restore both copies, clear the legal list's tag, reply `refused` | `Session::restore` |
| 11 | Fold this transition's events into the game hash | `Session::publish`, `fold` |
| 12 | Per seat, write an `update` of the events it may see | `Session::update`, `view::write_event` |
| 13 | Write the `decision` for its answering seat, or `over` for all | `Session::decision_line`, `over_line` |
| 14 | Unlock; notify; each writer takes its seat's lines and writes them | `Host::take`, `net::write_loop` |

</details>

Steps 5 to 10 are the whole trust boundary: a client's bytes reach the engine
only as an index the server found in its own list.

## Threading and waiting

```mermaid
flowchart TB
  subgraph threads[Threads]
    L["listener"]
    RD["reader per connection"]
    WR["writer per connection"]
    BOT["thread per bot"]
    MAIN["main: wait for end"]
  end
  LOCK[("one host lock")]
  CV{{"one condvar"}}
  RD --> LOCK
  BOT --> LOCK
  WR --> LOCK
  RD -->|"notify all"| CV
  CV -->|wake| WR
  CV -->|wake| BOT
  CV -->|wake| MAIN
```

<details>
<summary>Full table: threading and waiting, 7 rows</summary>

| Property | How | Where |
|---|---|---|
| one writer of game state | every line is handled under one `Mutex<Host>` | `net::Shared` |
| waiting | one `Condvar`; every handled line, join and leave notifies all | `Shared::wait` |
| writing | a writer drops the lock before it writes to its socket | `net::write_loop` |
| bots | a bot thread answers under the lock through `Host::handle`, from its seat's lines only | `net::spawn_bot` |
| latency | `TCP_NODELAY`: one line is one message, sent now | `net::connection` |
| a dropped seat | the seat is marked not joined; it joins again with the same token and is sent its view and the waiting decision | `Host::leave`, `Host::hello` |
| ending | the process exits when the game is over and no person is connected | the binary's `run` |

</details>

A session never waits on a connection: an answer that does not come simply
leaves the decision posed. One lock is enough for one game of four seats; it is
also the first thing a busier server replaces ([18](../hld/18-production-service.md)).

## Where it allocates, and why the engine does not

<details>
<summary>Full table: where it allocates, and why the engine does not, 6 rows</summary>

| Allocation | Where | How often |
|---|---|---|
| the store, `derived` and `Scratch` boxes | `Session::new` | once per game |
| the event rows of one transition | `Collect`, the `Full` journal's sink | per transition |
| the option list | `posed::pose` | per decision |
| a copy of the store and `derived` | `Session::snap` | per answer |
| every message string and the definitions sent | `session`, `view`, `json` | per message |
| a line read and its parsed value | `net`, `wire` | per message |

</details>

The engine's core crates are `no_std` with no `alloc` (D2, [14](../hld/14-speed-alloc.md)):
a transition allocates nothing, which the benches check (0 allocations on every
row of [results](../bench/methods.md#bench-results)). The server is an edge crate: it allocates
freely, on threads the allocation checker does not arm, and none of its work
changes engine state. The same engine, stepped by a search with no server, pays
none of this.

<!-- gen:answer_chart -->
![One answer, four seats: the engine's decision against the per-answer copy, Callgrind Ir](img/11-answer.svg)
<!-- /gen:answer_chart -->

<!-- gen:answer -->
An estimate from two measured rows: `real_game` (14,937 instructions per posed decision of a real game, the policy reading the legal list included) and `fork` (74,205 per copy of the store and `derived`, which the per-answer snapshot is), both Callgrind at four seats on the release profile (fat link-time optimisation, 1 codegen unit), measured at `b8f12d7605` ([results](../bench/methods.md#bench-results)). Callgrind counts every copied word, so the copy is overstated against wall time; JSON writing is not measured. Even so, the all-or-none copy costs more than the decision it protects; an undo mark is the engine's own way to take back an attempt (`search_mark`: 23,463 per action tried, apply included) and is the obvious replacement.
<!-- /gen:answer -->

## The tests that pin its promises

<details>
<summary>Full table: the tests that pin its promises, 6 rows</summary>

| Promise | Test | How |
|---|---|---|
| a game over the wire is the in-process game | [`four_bot_clients_over_tcp_match_the_driver`](../../crates/gx-server/tests/tcp_game.rs) | four TCP clients, each reading only its own lines, play the bench's real-card game; winners, life, decisions and turns equal the driver's |
| an invalid answer changes nothing | [`invalid_answers_are_refused_and_change_nothing`](../../crates/gx-server/tests/session.rs) | wrong seat, stale tag, unlisted id, no id; then a bad token, a malformed line, a bad id through `Host`; hash, answers and decision count unchanged |
| a declaration is all or none | [`a_declaration_takes_several_ids_or_none`](../../crates/gx-server/tests/session.rs) | two attackers and a bad id: refused and restored; two good ids: both applied |
| no hidden card leaves | [`no_seat_is_sent_another_seats_hidden_cards`](../../crates/gx-server/tests/session.rs) | every line of a whole game, to every seat, searched for each hidden slot followed by `card` |
| an export replays exactly | [`replay_of_the_export_is_identical`](../../crates/gx-server/tests/session.rs) | a whole fixed game and a cut-short random one: the same hash and answers, and the same export |
| the terminal client fits | [`a_whole_game_renders_in_100_columns`](../../crates/gx-client/tests/term.rs) | every board and option line of a whole game fits 100 columns |

</details>

Each test skips, saying so, when the card release is absent, so they prove
something only where the release is present.

## Honest limits today

<details>
<summary>Full table: honest limits today, 9 rows</summary>

| Limit | Where it shows | What lifts it |
|---|---|---|
| four seats only | `Session` is typed to `store::n4`; the binary makes four tokens | a session generic over the layout (`n8` exists in `gx-state`) |
| TCP only | `net` serves lines over TCP; `deny.toml` allows no WebSocket crate | a bridge process or an allowed crate ([10](10-wire-protocol-and-clients.md#why-json-lines-first)) |
| one fixed game, made at start | the binary builds the bench's setup; no message creates a game | linking a program from deck lists, and a create message ([18](../hld/18-production-service.md)) |
| visibility computed in the server | `view` reads the `known` mask; `gx-view::seat_view` reports not built | the core seat view and `gx-blob::redact` ([12](../hld/12-state-blob.md)) |
| no persistence | answers live in memory; a crash loses the game | append answers to a store; rebuild by replay ([18](../hld/18-production-service.md)) |
| tokens are bearer secrets, no accounts | printed once at start; whoever holds one is that seat | accounts and short-lived seat tokens ([18](../hld/18-production-service.md)) |
| one lock for every game | `Mutex<Host>`; every change wakes every writer | a lock or a thread per game |
| no line length limit | `BufRead::lines` reads to the newline | a cap per line and per answer |
| no concession or clock | there is no message for leaving the game; time is not read | a recorded leave and service-side timers ([18](../hld/18-production-service.md)) |

</details>

None of these is hidden in the code: each is a module doc, a type, or a flag. They
are what a reference leaves out so that what it does keep (one rules engine,
intents only, nothing hidden on the wire, setup plus answers as the whole game)
stays small enough to read in an afternoon.

## References

- [17: sessions and the wire protocol](../hld/17-wire-protocol.md): decisions, failure modes, allocation sites.
- [10: intents in, views out](10-wire-protocol-and-clients.md): the protocol and the client contract.
- [14: speed and allocation](../hld/14-speed-alloc.md): `no_std`, the allocation checker, sign-offs.
- [Bench results](../bench/methods.md#bench-results): `real_game`, `fork`, `search_mark`.
- [18: from reference server to production service](../hld/18-production-service.md): the plan beyond these limits.

<!-- gen:provenance -->

---

*Provenance.* Measured at `b8f12d7605` with uncommitted changes to `crates/gx-bench/src/suite.rs` on 2026-11-30 02:24 UTC, release profile (fat link-time optimisation, 1 codegen unit), binary SHA-256 `cadd686596a0db21`. Counters and tools: Callgrind from valgrind-3.26.0; the hardware counter from perf version 7.0.14; rustc 1.98.0 (88d9e12ae 2026-08-18); C library glibc 2.43; hardware-counter host x86_64 cpu family 26, model 68, stepping 0, kernel 7.0.0-44-generic, 1-minute load 18.9 to 18.2 on 32 cores. Reference engines: gorge and dirac at gorge `28d54c578e`; their numbers are not reproducible from this repository unless a row says so. Every number on this page with its source file, row and counter: [`bench-manifest.json`](../hld/spec/bench-manifest.json). Re-make it: `python3 tools/bench/article_charts.py`.
<!-- /gen:provenance -->
