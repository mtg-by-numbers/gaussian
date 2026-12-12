# Talking to the engine

This is part 1 of three. Part 1 is what crosses the boundary between gaussian and whoever
plays it: people, bots, nets and other engines. [Part 2](32-using-the-engine.md) is how to
run it: binaries, run files, scripts and build profiles. [Part 3](33-extending-the-engine.md)
is how to change it: cards, rules, the IR and the pull request path. Each part names one
way in per job. Where the tree still has several, it names the one to use and the issue
that removes the rest.

[Engine interfaces compared: how players and bots talk to one](19-engine-interface-differences.md) compared
gaussian with other engines. This page is gaussian only. Read from gaussian `origin/main`
at `a4b6c7f91` (2026-12-06).

<figure class="strip"><ol>
<li><b>Engine stops</b><span>one seat, a list of legal actions</span></li>
<li><b>Decision</b><span>kind, topic, options with stable ids</span></li>
<li class="hi"><b>Answer</b><span>the decision's tag and one or more ids</span></li>
<li><b>Check</b><span>right seat, right tag, every id listed</span></li>
<li><b>Update</b><span>each seat gets only what it may see</span></li>
</ol><figcaption>Everything that talks to gaussian runs this loop. Only decisions, answers and seat views cross the boundary.</figcaption></figure>

## 1. What crosses the boundary

Three things cross, and nothing else.

- **A decision.** One seat is asked one thing. It has a `kind` (priority, choose,
  trigger order, declare attackers, declare blockers, mulligan), a `topic` for a choose
  (mana, target, hand, yes or no, and so on) and a list of **options**. An option's id is
  the engine's action code, so the same action has the same id every time it is listed.
- **An answer.** The decision's `tag` and one id, or several ids for a declaration of
  attackers or blockers. A declaration is taken whole or refused whole. A refused answer
  changes nothing.
- **A seat's view.** Public zones, the seat's own hand and counts for the rest. Events
  after each step, filtered to what that seat may see. Card definitions are sent once per
  seat, the first time a card is visible to it.

The store never crosses. A client cannot read another hand or a library, and it cannot
undo. A whole game is its setup (decks, seed, options) plus the answers in order. The
server can export that pair once the game is over, and replaying it gives the same game.

The rules for each of these are in
[Sessions and the wire protocol](../hld/17-wire-protocol.md). Why the client sends only
listed ids is argued in [Intents in, views out](10-wire-protocol-and-clients.md).

## 2. One way in per job

| You are | The way in | Crate | What it speaks |
|---|---|---|---|
| a person in a browser | `gx-web` | `gx-web` | HTTP requests, and a server-sent event stream for updates |
| a person at a terminal, or a client in any language | `gx-server`, joined by `gx-play` or your own client | `gx-server`, `gx-client` | JSON lines over TCP |
| a bot written in Rust | the `Policy` trait, seated by its registry name | `gx-policy` | in process: a seat view and a decision in, an index out |
| a net or an evaluator | an encoder from a seat view to fixed rows | `gx-encode` | in process |
| another engine, decision by decision | the canonical form | `gx-oracle` | sorted 64-bit actions, objects named by deal id |

`gx-web` is what the container image runs, and it is the server for people. `gx-server`
is the host for terminals, scripted clients and bot seats. Both run the same session code
and check answers the same way.

## 3. Sessions and seats

A **session** is one seated game held by a server. A seat has a kind:

- `human`: a person or a client joins it with a token;
- `fixed` or `random`: a baseline bot the server plays itself;
- `native-<name>`: any bot in `gx-policy`'s registry, played in process.

The server issues one random token per human seat when the game is made. The first line
a client sends is `hello` with the game, the seat and the token. A connection acts for
that one seat only. A dropped client joins again with the same token and is sent its view
and the open decision; the session never waits on a connection.

To play a game from a terminal, with card data linked (part 2, section 1):

```sh
cargo run --profile fast -p gx-server -- --seats human,fixed,fixed,random
# it prints the seed, the token and the gx-play command that joins seat 0, for example:
cargo run --profile fast -p gx-client --bin gx-play -- \
  --connect 127.0.0.1:7341 --game g1 --seat 0 --token <token>
```

`gx-play` prints the board and numbered options at each decision. Type a number, several
numbers for a declaration, `c` to concede or `q` to leave. With `gx-server --lobby`, a
client makes its own tables with `create` and sends its deck with `deck`. `gx-play --connect
127.0.0.1:7341 --create human,random,random,random --deck my-deck.txt` does both.

To play in a browser, build the client once and point `gx-web` at it:

```sh
tools/web/client.sh .spike/client all
cargo run --profile fast -p gx-web -- --web .spike/client/server/gorged/webdist
```

`gx-web` prints a join URL with the seat's token. The other three seats are bots
(`--bots fixed` by default).

## 4. The messages

The message set is small and pinned. The golden file
[`wire.txt`](../../crates/gx-server/tests/golden/wire.txt) lists each message and its
member names, and a test fails when the code and the file differ.

| From the client | From the server |
|---|---|
| `hello`, `create`, `deck` | `welcome`, `created`, `table` |
| `answer`, `concede` | `decision`, `update`, `over`, `refused` |
| `resync`, `export`, `bye` | `view`, `replay` |

Every line is one JSON object and carries a version, `v`. A client that loses track
sends `resync` and gets its full view and the open decision again. `export` is refused
until the game is over, because the setup holds every deck and the seed.

## 5. Bots

A bot implements one trait. It is asked one decision at a time and returns the index of
one legal action.

```rust
pub trait Policy {
    fn info(&self) -> &'static Info;
    fn reset(&mut self, seed: u64, seat: u8);
    fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, cx: &Ctx) -> u16;
}
```

Four rules come with it, and the drivers and tests hold every bot to them:

- **No hidden cards.** A `SeatView` has no path to another hand or a library. A bot that
  reads them is a different trait, `ClairvoyantPolicy`, and no live table seats one.
- **No randomness of its own.** The only random draw is `gx_policy::draw`, a pure function
  of the game seed, the seat and the decision's number ([Seeding](../seeding.md)).
- **No allocation, clock or panic** inside `choose`.
- **Always an index** into the decision's list.

A bot is seated by its name in `gx_policy::registry`, and the name works in three places:

| Where | How |
|---|---|
| a served table | seat kind `native-<name>` in `gx-server --seats` |
| a batch of games | `policy = "<name>"` under `[[seat]]` in a run file (part 2) |
| a paired comparison | `--candidate <name> --field hbot` on the `pair` driver (part 2) |

`hbot` is the default bot. The usual way to write a new one is to wrap `hbot` and own only
the decisions you care about. [Writing a bot](../bot-howto.md) walks through that, and
[Registering a bot](../bot-howto.md) has every step, in the tree or in a crate of your own.

## 6. Nets and other engines

**A net** reads a seat view through an encoder: a named, versioned function in `gx-encode`
that writes fixed rows. A net file's header names the encoder and its hash, and the
registry checks that name and hash against the encoders it holds. A search asks an evaluator what a
position is worth; the evaluator may run a net over those rows.
[The search bot page](../search-bot.md#nets-the-model-contract) has the contract, and
[Encoders](../hld/22-encoders.md) has the design.

**Another engine** talks to gaussian through the canonical form in
`crates/gx-oracle/src/canon.rs`: every decision becomes a sorted list of 64-bit actions,
objects are named by their deal position, and a hash of the visible state is taken at each
sync point. Both engines answer with one shared policy, and a comparer names the first
line where the two traces differ. The contract is
[Canonical decisions](../hld/26-policies.md#canonical-decisions); article 19 has the harness.

## 7. What does not cross, on purpose

- **Undo.** Search forks and undoes in process; the wire has no undo.
- **The store or a blob of it.** A seat view is built from the store each time.
- **Events a seat may not see.** A shuffle's new order, a hidden choice's value and the
  engine's own frame events are never sent.
- **A handshake or capability list.** The version number is the only negotiation today.
  A front end that adds names and per-viewer ids is a layer over this wire, not an engine
  change (article 19, section 2).

## Where it lives

<details>
<summary>Where it lives: files</summary>

- Session, checks and seat filter: `crates/gx-server/src/` (`session`, `posed`, `view`).
- Browser server: `crates/gx-web/src/` (`serve.rs`, `serve/stream.rs`, `lobby.rs`).
- Terminal client: `crates/gx-client/src/bin/gx-play.rs`.
- Bots: `crates/gx-policy/src/` (`registry.rs`); a paired harness in `crates/gx-run/`.
- Encoders: `crates/gx-encode/src/`.
- Canonical form: `crates/gx-oracle/src/canon.rs`, `trace.rs`.

</details>
