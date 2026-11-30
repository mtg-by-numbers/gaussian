# From reference server to production service

This page plans the path from the reference server ([17](17-wire-protocol.md),
[article 11](../blog/11-anatomy-of-a-reference-server.md)) to a service with
users, tables, stored games and history, in four phases. **Phase 1 is built**
(below); phases 2 to 4 are proposals with their alternatives named. Terms:
[glossary](../glossary.md); decisions [D1 to D24](00-decisions.md) win over
this page.

### Phase 1 as built

```mermaid
flowchart TB
  subgraph setup[Table]
    direction LR
    C["create: format, seats"] --> T["table"]
    T --> K{"deck check"}
    K -- refused --> T
  end
  subgraph play[Game]
    direction LR
    S["session"]:::key -->|"answer, concede"| A["append entry"]
    A --> PUB["publish lines"]
    A --> R[("game record")]:::store
  end
  subgraph back[Resume]
    direction LR
    RS{"same hash?"} -- no --> H["held: alarm"]
  end
  K -- all four in --> S
  R -->|"replay"| RS
  RS -- yes --> S
```

| Phase 1 items built | Tests over a real socket | Soak: bot games on one host | Soak wall time |
|---|---|---|---|
| 6 of 6 | 4, plus 4 in process | 24 games, 28,104 answers, cap of 8 held | 6 to 8 s (test build) |

<details>
<summary>Full numbers: phase 1 items, 6 rows</summary>

| Item (roadmap order) | State | Where | Test |
|---|---|---|---|
| create a table over the wire | built: `create` names a format row and four seat kinds; the server makes the id, the tokens and, at start, the seed | [`Host::create`](../../crates/gx-server/src/host.rs), [`table`](../../crates/gx-server/src/table.rs) | [`a_table_created_over_the_wire_checks_decks_and_plays`](../../crates/gx-server/tests/lobby.rs) |
| decks checked | built: names to ids of the server's program, at most 100 cards, then `gx-prog::format::deck::check` (CR 100.2a, 903.3) | [`table::read_deck`](../../crates/gx-server/src/table.rs) | the same test: an unknown card, `Size(59)` and `CommanderCount(0)` refused |
| concession | built: `concede`, a recorded leave, then `control::leave` (CR 104.3a, 800.4a) | [`Session::concede`](../../crates/gx-server/src/session.rs) | [`a_concession_over_the_wire_is_recorded_and_replays`](../../crates/gx-server/tests/lobby.rs); in process at 24 points of a game, and 36 concessions over 18 games replayed to the same hash at every entry ([`record.rs`](../../crates/gx-server/tests/record.rs)); the terminal client's `c` key ([`lobby_flow.rs`](../../crates/gx-client/tests/lobby_flow.rs)) |
| line caps | built: 16 KiB lines (17 "Failure modes"); now also ids per answer, answers per game, games held and a table's wait | [`net::Limits`](../../crates/gx-server/src/net.rs), [`host::Caps`](../../crates/gx-server/src/host.rs) | [`the_hosts_bounds_hold`](../../crates/gx-server/tests/lobby.rs), [`limits.rs`](../../crates/gx-server/tests/limits.rs) |
| an append-only record per game | built: pins, seat kinds, setup, then one line per answer or leave with the event hash after it, appended before any seat is told | [`record`](../../crates/gx-server/src/record.rs) | [`a_failed_append_undoes_the_answer`](../../crates/gx-server/tests/record.rs) |
| resume by replay | built: at start (`--records DIR`) or at a seat's next `hello`; the hash compared at every entry; a torn last line cut off | [`record::resume`](../../crates/gx-server/src/record.rs), [`Host::resume`](../../crates/gx-server/src/host.rs) | [`a_game_resumes_by_replay_in_a_new_server`](../../crates/gx-server/tests/lobby.rs), [`a_torn_tail_is_cut_and_a_diverging_record_is_held`](../../crates/gx-server/tests/record.rs) |

</details>

The default table is a Commander table. `gx-web` seats the four decks of
`gx-bench::real_cmdr` (one commander each, 40 life, CR 903.6, 903.7) and
`gx-web --classic` keeps the 20-life bench table the bench compares against;
`gx-server --commander` seats the same decks. A person brings a deck with
`POST /api/table` (17 "Commander at the table"), read by the same
`table::read_deck`. A lobby's bot seats hold their commanders: `Lobby`
carries `bot_commanders` by seat, which `real::commander_lobby` fills and
`Host::create` seats for a format row with the commander rule only (a
constructed row starts a plain game); a table that cannot start is released
at once, not left to age out. The browser's lobby ([21](21-web-client.md)) starts
tables beside the default one: a deck by id (built in or imported), one
person and three bots, each table with its own program linked from the card
pool, at most `--tables N` of them.

The soak ([`soak.rs`](../../crates/gx-server/tests/soak.rs)) runs eight clients
creating three bot tables each against a cap of eight games. Every game ends,
is recorded and freed; then the host holds no game, and its bot-thread and
connection counters are back to zero.

<details>
<summary>Full numbers: decisions taken in phase 1, 11 rows</summary>

| Decision | Chosen | Alternatives | Why |
|---|---|---|---|
| The program of a table | one program of the whole lowerable release, loaded once per process; decks are card names of it | a program linked per game from its deck lists | phase 1 as built. The link now exists: `gx-bench::real_cmdr::link` (`Pool::load` once per process, `link` per table from its lists, `Linked::check` per deck); wiring it into tables is brief lobby-cmdr |
| Deck facts | identity, produced colours and land types from each card's faces (`gx-compile::layout::deck_facts`), kinds from its row, the legality word from the release's statuses ([15](15-everything-in.md) "Legality word") | legal in every field (the first phase 1 build) | a constructed row's check refuses a card banned or not legal in its field (CR 100.2a); every pool card is Commander-legal |
| Deck size | at most 100 cards per seat on this server | the format row only | the four-seat store keeps 160 slots per seat; a format with no maximum must not fill them |
| Bot seats' decks | the server's default decks (the bench's four), by seat | a deck in `create` | a bot makes no deck choice; a person's deck is the one checked |
| Who may create | any connection, before `hello` (friends on a LAN) | accounts | accounts are phase 2; the games cap bounds what one connection can make the server hold |
| A recorded leave (open question 1) | an entry in the one ordered list: `{"leave":seat}` among the answers, export version 2 | a separate list of (position, seat) | one append-only stream: a resume reads it in order, and a leave's place is its position |
| A left seat's pending decision | the engine withdraws every decision kind ([13](13-multiplayer.md) "Leave"); the session answers nothing for a left seat and records only the leave; a decision still posed to one is refused as an engine fault and undone | the session closing it with a neutral option (the first phase 1 build); leave it posed (the game stalls) | a concession is allowed at any decision (CR 104.3a); the record holds nothing the engine did not ask |
| Record format | JSON lines, one file per game, the event hash after every entry, the result as the last line | binary; one hash at the end | a resume compares at every entry, so a divergence names its entry; a torn tail is one line |
| Durability | `sync_data` after each append by default; `--no-sync` writes to the operating system only | always sync | a process crash loses nothing either way; only a power loss needs the sync |
| Seat tokens of a recorded game | a `<game>.seats` file beside the record, owner-only | in the record; new tokens at resume | the record holds no secret and is exported; a resumed seat joins with its old token |
| Freeing | a game over with no person seated is freed (its record stays); a table not started within 30 minutes is freed; both checked at each `create` and each leave | a timer thread | no clock thread; nothing grows without a `create` |

</details>

<!-- main-table -->
<details>
<summary>Full numbers: today and proposed, 6 rows</summary>

| Today ([`gx-server`](../../crates/gx-server/src)) | Proposed service |
|---|---|
| one process, one game made at start | many tables, games created by players |
| a bearer token per seat, printed once | accounts, and a short-lived token per seat taken |
| answers in memory | setup plus answers stored as the system of record |
| TCP lines | the same lines over TCP and a WebSocket bridge |
| no clock, no concession | service-side clocks; leaving recorded as part of the game |
| visibility computed in the server | the core seat view, also for spectators |

</details>

## Rules designed here

| Rule | What this page plans | Rule doc |
|---|---|---|
| 104.3a | a concession reaches the engine as a recorded leave | [100-105](../rules/100-105-general.md) |
| 800.4 | a timeout or abandonment ends in the engine's leave procedure | [800](../rules/800-multiplayer.md), [13](13-multiplayer.md) |
| 400.2 | spectators and history never see what a seat could not, until the game is over | [400-408](../rules/400-408-zones.md) |

This page homes no rule id: each is designed in the doc it names; this page plans
the service around them.

## HLD

### Context

```mermaid
flowchart LR
  subgraph edge[Front doors]
    FD["connection front door"]
    API["account and lobby API"]
  end
  subgraph play[Game workers]
    GW["worker: sessions"]
    RW["replay worker"]
  end
  subgraph data[Stores]
    REL[("relational store")]
    LOG[("answer log")]
    OBJ[("object store")]
  end
  BUS{{"message bus"}}
  FD -->|"route by game"| GW
  API --> REL
  GW -->|"append answer"| LOG
  GW -->|"finished game"| OBJ
  GW --> BUS
  BUS --> FD
  RW --> LOG
  RW --> OBJ
```

<details>
<summary>Full numbers: context, 8 rows</summary>

| Role | Holds | Stateless? |
|---|---|---|
| connection front door | client connections (TCP and WebSocket), the seat a connection proved | yes: a dropped door loses connections, not games |
| account and lobby API | sign-in, tables, decks, matchmaking | yes |
| game worker | live sessions, one game on one thread at a time | no: rebuilt by replay |
| replay worker | re-runs stored games for history, checks and migration | yes |
| relational store | accounts, tables, decks, game index and pins | durable |
| answer log | per game: setup, then every answer and leave, append-only | durable: the system of record |
| object store | finished games: export, event log, final blob | durable |
| message bus | lines from workers to the doors holding each seat | no |

</details>

### Flow

```mermaid
sequenceDiagram
  participant C as client
  participant F as front door
  participant W as game worker
  participant L as answer log
  C->>F: answer tag and ids
  F->>W: answer from seat
  W->>W: check against options
  W->>L: append answer
  L-->>W: durable
  W->>F: lines per seat
  F-->>C: update and decision
```

The answer is appended before any seat is told about it. A worker that crashes
after applying but before the append has told no one; replay rebuilds the game
without that answer, and the client sends it again.

### Decisions: identity and tables

<details>
<summary>Full numbers: decisions: identity and tables, 8 rows</summary>

| Decision | Proposed | Alternatives | Why |
|---|---|---|---|
| Accounts | an account id per person; sign-in by a standard federated identity protocol or passkeys; passwords optional | seat tokens only, as today | a history, a rating and a ban need a stable identity |
| Session token | a server-side session per sign-in, revocable | a self-contained signed token | revoking one stolen session must be immediate |
| Seat token | minted when an account takes a seat: bound to account, game and seat, short-lived, revocable | today's static per-seat token printed at start ([`token`](../../crates/gx-server/src/bin/gx-server.rs)) | a token that leaks lets no one else sit; `hello` keeps its form and its constant-time compare ([`Host::hello`](../../crates/gx-server/src/host.rs)) |
| Authorisation | roles: player (own seat), spectator (per table policy), table owner (start, remove before start), moderator (abort, read finished exports), operator | one admin flag | each role is one check at the door or the API |
| Tables | a table is a setup under construction: format row, four seats, decks, spectator policy | a game made at process start, as today | a game is created only when every seat holds a checked deck |
| Matchmaking | a queue per format and pod size; private tables by invitation first | ratings from the start | four-seat pods need four players; ratings can follow the history |
| The seed | drawn by the server from the system's random source when the game starts; secret until it ends | chosen by a player or a client | the seed and the decks determine every library order |
| Decks | stored per account; checked with `gx-prog::format::deck::check` when a seat is taken and again at start | checked only at start | an illegal deck should be refused at the table, not after three seats wait ([`deck.rs`](../../crates/gx-prog/src/format/deck.rs)) |

</details>

### Decisions: persistence and history

<details>
<summary>Full numbers: decisions: persistence and history, 8 rows</summary>

| Decision | Proposed | Alternatives | Why |
|---|---|---|---|
| System of record | per game: the pins, the setup, then every answer and every recorded leave, in order, append-only | a state blob after every answer; the event log | setup plus answers is the whole game (tested: [`replay_of_the_export_is_identical`](../../crates/gx-server/tests/session.rs)); everything else is derived |
| Write order | append the answer, then publish its messages | publish first | no seat is ever told of a move a crash could lose |
| Snapshots | none at first: resume by replay; later a state blob every K answers | a blob per answer | a whole game's engine work is about 30 million instructions (estimate below), a few milliseconds |
| Event log | derived by replay, stored with a finished game for history browsing | stored live per transition | it is re-creatable; storing it live costs writes on the hot path |
| Version pins | each game records the protocol version, the engine build, a hash of its linked program and the face release | latest build only | an answer is an action code of one engine build over one program ([04](04-control-stack.md)); another build may list different options |
| Old games | replay with the pinned build; migrate a game to a new build only when its replay there gives the same event hash | migrate all on upgrade; never migrate | a card-data or rules fix may change what a stored answer means |
| A replay | re-execution of the record by a replay worker, cached as the event log and final blob | a video-like stored stream | one mechanism for history, checks and recovery |
| Exports | to the game's players after it ends; public only by their choice | public by default | an export holds every deck list |

</details>

### Decisions: play and operation

<details>
<summary>Full numbers: decisions: play and operation, 9 rows</summary>

| Decision | Proposed | Alternatives | Why |
|---|---|---|---|
| Reconnection | a new `hello` with a fresh seat token takes over the seat and closes the older connection; then `resync` | refuse while the old one is open, as today ([`Host::hello`](../../crates/gx-server/src/host.rs)) | a half-open connection must not lock a player out |
| Spectators | a seatless view (objects known to every live seat), streamed behind a delay of whole turns; the full export only after the game | live; an omniscient stream | a spectator talking to a player must learn nothing the table has not (CR 400.2) |
| Clocks | a clock per seat in the worker, outside the engine; it never enters the store | timers in the engine | the engine reads no wall clock, so replays stay exact |
| Timeout | after a grace period, the seat's clock runs; when it ends, the seat leaves the game, recorded in the log | auto-pass | a recorded leave replays exactly; an auto-pass would have to guess an answer |
| Concession | a `concede` message, recorded, then the engine's leave procedure (CR 104.3a, 800.4a) | answer `pass` until dead | built in phase 1: [`Session::concede`](../../crates/gx-server/src/session.rs) calls `control::leave` ([`leave.rs`](../../crates/gx-core/src/control/leave.rs)) |
| Ownership | one game lives on one worker; games are sharded by game id; doors route by game id (sticky) | any worker serves any line | a session is one in-memory store; moving it is a replay |
| Crash recovery | another worker replays the game's record and takes it over | standby copies | replay is cheap and already tested |
| Transport | a WebSocket bridge process in front of the TCP lines | a WebSocket crate in the server | `deny.toml` allows no WebSocket crate ([17](17-wire-protocol.md#decisions)) |
| Upgrades | live games finish on the build they started on; new games start on the new build | restart everything | stored answers are pinned to a build |

</details>

## LLD

### Storage

| Item | Size per game | Basis |
|---|---|---|
| answers, JSON as the export writes them | at most about 11.6 KB | 1,053 posed decisions in the four-seat real-card game ([search sim](../bench/methods.md#search-sim)), at most 11 bytes per id (a u32 and a comma); most are `pass`, id 0 |
| deck lists in the setup | at most about 2.4 KB | 400 card ids at most 6 bytes each |
| the same record, binary | about 5 KB | 4 bytes per answer, 2 per card id |
| a state blob, if kept | about 23,700 B, at most 32 KB | 12's section table ([12](12-state-blob.md)) |
| the event log | 16 bytes per event row | 03's row; rows per game: to be measured |

So a million finished four-seat games are at most about 14 GB of records as JSON,
before compression, plus whatever event logs and blobs history keeps. At
Commander settings the fixed policy's game posed 1,353 decisions (search sim), so
records grow about in step.

### Compute and memory per game

```mermaid
xychart-beta
  title "One game, million instructions"
  x-axis ["engine work", "per-answer copies", "replay, engine"]
  y-axis "million instructions" 0 --> 150
  bar [30.5, 106.1, 30.5]
```

<details>
<summary>Full numbers: compute and memory per game, 6 rows</summary>

| Estimate | Value | Inputs |
|---|---|---|
| engine work per game | about 30.5 million instructions | `real_game` 28,918 per posed decision x 1,053 decisions ([results](../bench/methods.md#bench-results)) |
| the server's all-or-none copies | about 106 million | `fork` 100,800 per copy x 1,053 (Callgrind counts every word; overstated) |
| CPU per game, both | about 15 to 46 ms | 137 million at 1 to 3 instructions per cycle, 3 GHz ([how to read](../bench/methods.md#how-to-read-these-numbers)) |
| resume by replay, engine only | about 3 to 10 ms | 30.5 million instructions; a replay path need not copy per answer |
| memory per live game | about 222 KB plus `Scratch` and queues | store and `derived` at four seats ([search sim](../bench/methods.md#search-sim)) |
| live games per GiB | under about 4,800 | 1 GiB / 222,232 B |

</details>

JSON writing, filtering and transport are not measured. People think for seconds
per decision, so a worker's limit is memory and connections long before CPU: a
core idles through a human game. Replacing the per-answer copy with an undo mark
cuts the largest bar ([article 11](../blog/11-anatomy-of-a-reference-server.md#where-it-allocates-and-why-the-engine-does-not)).

### A game's life in storage

```mermaid
stateDiagram-v2
  [*] --> Table: create table
  Table --> Table: seat and deck
  Table --> Live: all seats checked
  Live --> Live: append answer
  Live --> Resuming: worker lost
  Resuming --> Live: replay matches
  Live --> Finished: over sent
  Finished --> Archived: export, event log
  Archived --> Archived: replay verify
  Archived --> [*]: retention ends
```

On resume and on finish the replay's event hash is compared with the hash the
live worker recorded ([`Session::chain`](../../crates/gx-server/src/session.rs));
a difference is the **divergence alarm**: the build, the program or the record is
not what the pins say, and the game is held for a person to look at.

### Reconnection and resync

| Case | Today | Proposed |
|---|---|---|
| connection drops | the seat is marked not joined; the same token joins again and gets `view` and the waiting decision | the same, through any front door |
| old connection still half-open | the new `hello` is refused: "seat already connected" | the new connection takes the seat over |
| a rollback undid events already sent (CR 734) | `update` carries `rollback`; the client asks for `resync` | the same |
| a worker restarts | replay from the record at start or at the seat's next `hello` (phase 1) | the same, on another worker |
| a gap in `seq` seen by a client | not checked by the terminal client | the client asks for `resync` |

### Clocks, disconnects and leaving

```mermaid
flowchart LR
  P["decision posed"] --> A{"answer arrives?"}
  A -- yes --> N["next decision"]
  A -- no --> G{"grace over?"}
  G -- no --> A
  G -- yes --> CL{"clock left?"}
  CL -- yes --> A
  CL -- no --> LV["record leave"]
  LV --> EL["engine leave"]
```

The clock and the grace period are service state, kept beside the session; the
only thing that reaches the record is the leave, at its place among the answers.
The export today is setup plus answer ids only
([`wire::replay_line`](../../crates/gx-server/src/wire.rs)), so a recorded leave
needs a second kind of entry in the record and a new export version.

### Never trust the client: a checklist

<details>
<summary>Full numbers: never trust the client: a checklist, 14 rows</summary>

| Check | Today | Where, or proposed |
|---|---|---|
| an answer is a listed id from the answering seat, with the posed tag | yes | `Session::check`, `Posed::index_of` |
| a refused answer changes nothing | yes | `Session::restore`; tested |
| hidden cards never leave | yes | `view::visible`; tested on the bytes |
| the export only after the game | yes | `Host::handle` |
| token compare in constant time | yes | `host::same` |
| one connection per seat | yes | `Host::hello` |
| JSON nesting limit | yes, 512 | [`gx-front::json`](../../crates/gx-front/src/json.rs) |
| a cap on line length | yes, 16 KiB, then close | `net::Limits::line` |
| a cap on ids per answer | yes: at most the options listed | `host::answer` |
| a cap on answers per game, games held, a table's wait | yes: 20,000, 64, 30 minutes | `host::Caps` |
| rate limits per connection, account and address | no | proposed, at the front door |
| a bounded queue per seat | yes: past 1,024 waiting lines the seat is cut off and resyncs | `net::Limits::waiting` |
| the seed and decks never come from a client in a running game | yes: the seed is drawn at start; a deck is card names, checked before the game | `Host::start`, `table::read_deck` |
| fuzzing the parsers | no | proposed: `gx-front::json`, `wire::read_answer`, `wire::parse_replay`, `Host::handle` |

</details>

Timing is a side channel no check closes: how long a player thinks, and whether
an `update` arrives, are visible to the table. Spectator delay is the defence for
viewers; players see what they would at a real table.

### Observability

| Signal | Keyed by | Why |
|---|---|---|
| structured log line per message | game id, `seq`, tag, seat | a bug report names a game and a decision; the record replays it |
| answer latency, refusals by reason | worker, refusal kind | a client bug shows as a spike of one refusal |
| live games, connections, memory per worker | worker | the capacity limit is memory |
| replay time and divergence alarms | build, program hash | a build that diverges must not take new games |

### Deployment and upgrades

```mermaid
flowchart TB
  NB["new build ships"] --> NG["new games use it"]
  NB --> OG{"live games on old?"}
  OG -- yes --> KEEP["old workers drain"]
  OG -- no --> RET["retire old workers"]
  RET --> ARC{"stored games pinned?"}
  ARC -- yes --> RV["replay verify on new"]
  RV --> EQ{"hash equal?"}
  EQ -- yes --> RP["re-pin game"]
  EQ -- no --> HOLD["keep old replay build"]
```

A card-data release or a rules fix gives a new program hash or engine build. New
games use it at once; stored games keep their pins until a replay on the new
build gives the same event hash. A fix that changes a stored game's result is
the expected case for some games: those keep an archived replay build, or their
stored event log and final blob stand as the record.

### Privacy and retention

| Data | Kept | Proposed retention |
|---|---|---|
| account (identity, display name) | until the person deletes it | deletion removes the identity; their games stay, pointing at a removed account |
| deck lists | private to the owner; revealed by an export only after a game | as the account |
| game records | answers and pins, no personal data beyond account ids | as long as history is offered; a person may ask to be unlinked |
| connection logs, addresses | for rate limiting and abuse | days, not months |
| spectator streams | not stored | none |

A game record holds no free text and no addresses: setup, answers, leaves and
pins. Unlinking a person replaces their account id in the game's index; the
record itself must stay whole to replay.

### Roadmap

| Phase | What ships | Needs from the engine | Risk |
|---|---|---|---|
| 0 Reference (today) | one process, one game, four seats, TCP, printed tokens | nothing more | none: a demonstration |
| 1 Friends on a LAN (built) | create a table over the wire, decks checked, concession, line caps, an append-only record per game, resume by replay | a program holding the decks' cards (the whole release, decided above); a recorded leave reaching `control::leave` (built) | legality is not in the program; every release card counts as legal |
| 2 Invited tables | accounts, seat tokens, the relational store, the WebSocket bridge, a browser client, clocks, reconnection takeover, version pins | nothing in the core; the browser client (`gx-client::wasm`, empty) | pin discipline: a game without pins cannot be replayed later |
| 3 Public lobby | matchmaking, spectators behind a delay, history browsing, metrics, the divergence alarm, rate limits, fuzzing | the core seat view and redaction (`gx-view::seat_view`, `gx-blob::redact`), for seatless views | a leak of hidden information to spectators |
| 4 Public service | sharding by game, several builds side by side, upgrades with games in flight, retention, formats beyond four seats | a session over other layouts (`store::n8` exists); shortcuts (`apply_run`, 04) | operations: many builds to keep replayable |

### Engine work and service work

<details>
<summary>Full numbers: engine work and service work, 6 rows</summary>

| Needs engine work | Why | Status |
|---|---|---|
| seat view and redaction in the core | spectators and history must use the one visibility rule, not the server's copy of it | `gx-view::seat_view` reports not built; `gx-blob::redact` is empty |
| game creation over the wire | a game from deck lists needs a program holding their cards | built for phase 1 over the whole release's program ([`real.rs`](../../crates/gx-server/src/real.rs)); a program linked per game waits on `gx-compile::link` |
| formats beyond four seats | the session is typed to `store::n4` | `n8` layout exists ([`store.rs`](../../crates/gx-state/src/store.rs)) |
| a WebSocket or binary transport | `deny.toml` allows no crate for it | a bridge process avoids it |
| leaving the game through a session | concession and timeouts | concession built; the engine withdraws every decision of a left seat, the session answers none for it |
| shortcuts proposed by a client | CR 733.2 runs | designed as `apply_run` in 04, not built |

</details>

<details>
<summary>Full numbers: engine work and service work, 6 rows</summary>

| Pure service work |
|---|
| accounts, sign-in, sessions, seat tokens, roles |
| tables, lobbies, matchmaking, deck storage (the deck check itself exists) |
| the answer log, replay workers, the event log and blob archive, version pins |
| clocks, grace periods, reconnection takeover, spectator delay |
| front doors, routing, sharding, crash recovery, upgrades |
| rate limits, size caps, fuzzing, metrics, logs, retention |

</details>

## How the reference engines do it

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|
| gorge | not read for this page | not read | not established | the hosted services were not compared here |
| Forge | not read for this page | not read | not established | as above |
| XMage | not read for this page | not read | not established | as above |
| phase.rs | not read for this page | not read | not established | as above |

## Scenarios

<details>
<summary>Full numbers: scenarios, 6 rows</summary>

| Test (proposed) | Proves |
|---|---|
| kill a worker after every k-th answer of a whole game, resume on another | the same event hash and result as the uninterrupted game |
| a recorded concession at a random point, exported and replayed (built: 24 points, `record.rs`) | the same hash; the leave lands at the same place |
| a takeover `hello` while the old connection is open | the old connection is closed; the seat is sent its view once |
| every line to a spectator of a whole game | no card in a zone some live seat cannot see, and nothing newer than the delay |
| a stored game replayed on a new build | equal hash re-pins it; unequal holds it and raises the alarm |
| the parsers under a fuzzer | no panic, no allocation beyond the caps |

</details>

## Glossary additions

- **table**: a game being set up: format, seats, decks, spectator policy; it becomes a session when every seat holds a checked deck.
- **game record**: the pins, setup and every answer and recorded leave of one game, append-only; the system of record.
- **version pins**: the protocol version, engine build, program hash and face release a game was played on.
- **divergence alarm**: a replay whose event hash differs from the hash the live game recorded.
- **seatless view**: what is known to every live seat; what a spectator is sent, behind a delay.

## Module map additions

`record` and `table` are built (phase 1); `clock` is a proposal.

| Crate | Module | Owns | Mechanisms |
|---|---|---|---|
| `gx-server` | `record` | the game record: pins, setup, answers, leaves; append, replay and resume | `table` |
| | `table` | tables, seats, deck checks before a session exists | `decision` |
| | `clock` | per-seat clocks and grace periods, outside the store | `decision` |

## Open questions

1. Answered in phase 1: a recorded leave is an entry in the one ordered answer list (`{"leave":seat}`).
2. How long must an old engine build stay runnable for history: until every game pinned to it is re-pinned, or for a fixed window?
3. Should the spectator delay be in turns or in decisions, and may a table's players choose it?
4. When snapshots arrive, should a resume start from the state blob (L1, [12](12-state-blob.md)) or from the store's own bytes?

## References

- [17: sessions and the wire protocol](17-wire-protocol.md); [articles 10 to 12](../blog/10-wire-protocol-and-clients.md).
- [13: multiplayer](13-multiplayer.md): leaving the game.
- [Bench results](../bench/methods.md#bench-results) and [search sim](../bench/methods.md#search-sim): the measured inputs of every estimate.
- [RFC 6455](https://www.rfc-editor.org/rfc/rfc6455): the WebSocket protocol, for the bridge.
