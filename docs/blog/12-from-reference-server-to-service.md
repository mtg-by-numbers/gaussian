# From server to service

The [reference server](../hld/17-wire-protocol.md#worked-example-the-life-of-one-answer) plays one game for four
seats on one machine and forgets it when the process ends. A service has accounts, many
tables, games that survive a crash, and a history people come back to. One idea carries
most of the way there; the plan, with every decision and its alternatives, is design
doc [18](../hld/18-production-service.md). Everything below is a proposal unless it
says built.

| Kept as it is | Added around it |
|---|---|
| intents only: an answer is a listed option id | accounts, roles, seat tokens per account |
| nothing hidden on the wire | spectators who see only what every seat sees, late |
| setup plus answers is the whole game | that record stored, and games resumed from it |
| one rules engine, on the server | clocks, concession, reconnection, upgrades |

## One idea carries most of the plan

Re-running the engine on that record resumes a game after a crash, serves history and
replays, checks two builds for divergence and moves a game to a new build.

A gaussian game is a pure function of its setup and its answers: the seed is in
the setup, and every random result comes from the store
([17](../hld/17-wire-protocol.md#determinism); tested by
[`replay_of_the_export_is_identical`](../../crates/gx-server/tests/session.rs)).
So the service stores only that record, append-only, and writes each answer
before telling any seat about it. Everything else (the board, the event log, a
replay to watch) is re-created by running the engine again.

That is cheap. A whole four-seat game of real cards is about 30 million
instructions of engine work, a few milliseconds of one core, and its record is at
most about 14 KB as JSON (estimates from the
[bench results](../bench/methods.md#bench-results) and the [search sim](../bench/methods.md#search-sim),
worked in [18](../hld/18-production-service.md#storage)).

## The catch: an answer means something only on one build

An answer is an engine action code, chosen from the options one engine build
listed over one program of cards. A rules fix or a new card-data release can list
different options at the same point, so an old record may not replay. The plan
pins each game to its protocol version, engine build, program and card-data
release, and moves a stored game to a new build only when replaying it there
gives the same event hash. When the hash differs, the **divergence alarm** fires
and the game keeps its old pin.

## What players will notice

<details>
<summary>Full table: what players will notice, 8 rows</summary>

| Feature | How it is planned |
|---|---|
| sign in, sit, play | an account; a short-lived seat token per seat taken |
| tables and matchmaking | private tables first, then a queue per format for four-seat pods |
| decks | stored per account, checked with the engine's deck check before the game starts |
| dropped connection | join again from anywhere; a new connection takes the seat over |
| clocks | kept by the service, never by the engine; when a seat's time runs out it leaves the game, and that is recorded |
| concession | a message that becomes the engine's leave procedure (CR 104.3a, 800.4) |
| spectating | a delayed, seatless view; the full game only after it ends |
| history | finished games replayed on demand; exports to their players |

</details>

## The road

| Phase | Ships |
|---|---|
| 0 Reference | one process, one game, printed tokens |
| 1 Friends on a LAN | tables created over the wire, stored records, resume by replay (`create`, `--records` and `resume` exist in `gx-server`) |
| 2 Invited tables | accounts, a browser client over a WebSocket bridge, clocks |
| 3 Public lobby | matchmaking, spectators, history, abuse limits |
| 4 Public service | sharding, several builds side by side, more formats |

Most of this is service work around the engine. Of the four things that needed the engine itself,
two are built (the seat view and redaction in the core, and a session applying a concession) and one
is partly built (game creation over the wire runs over the whole release's program; a program linked
per game waits on `gx-compile::link`). Sessions beyond four seats are not built. A WebSocket transport
is blocked only by the dependency policy, which a bridge process sidesteps (18, "Needs engine work",
checked at 1f5d0c29c).

## References

- [18: from reference server to production service](../hld/18-production-service.md): the plan, its decisions, estimates and roadmap.
- [10: intents in, views out](10-wire-protocol-and-clients.md) and [11: anatomy of a reference server](../hld/17-wire-protocol.md#worked-example-the-life-of-one-answer).
- [17: sessions and the wire protocol](../hld/17-wire-protocol.md).
