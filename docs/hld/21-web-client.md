# The browser client and its lobby

gaussian's own browser client lives in `web/` (Svelte, Vite, TypeScript) and is
served by `gx-web` (`crates/gx-web`). A visitor opens `/`, picks a deck, and starts a
four-seat Commander table: their seat and three bots, 40 life each (CR 903.7). The
server is authoritative: the page sends intents (a deck id, a seat count, an answer's
index) and the server checks every one. Terms: [glossary](../glossary.md); the table
protocol is [17](17-wire-protocol.md), "Adapter to the reference web client"; the
image is [20](20-container-image.md).

```mermaid
flowchart LR
  L["Lobby /"]:::key -->|"GET /api/decks"| D[("deck store")]:::store
  L -->|"POST /api/tables<br/>deck, bots = 3"| S["gx-web:<br/>check, link, seat"]:::engine
  S -->|"join link + seat token"| T["Table /t/id"]:::key
  T -->|"GET view, POST intent"| S
  L -->|"/decks/id"| V["Deck view"]
  V -->|"GET /api/decks/id"| D
  D -. "card facts" .-> C[("card data set<br/>GX_CARDDB, read only")]:::store
```

| Measure | Value |
|---|---|
| Client bundle | 90 kB of script, 19 kB of style (32 kB and 5 kB gzipped) |
| Runtime dependencies of the page | none: Svelte compiles away; no font, script or image from the network |
| Server start with the lobby | about 4 s (the card pool is lowered and compiled once) |
| Table start (link a program for four decks, run the bots to the first decision) | under 0.1 s on the development machine |

## Lobby API

Every route answers JSON; a refusal is `{"code","message"}` with a status that says
which kind of refusal it is. Routes that read or act on a table take the seat's token
(`?token=` or `Authorization: Bearer`); the lobby's routes take none, and are bounded
instead (request size, list lines, tables).

<details><summary>Full numbers: every route the client calls</summary>

| Route | Answers |
|---|---|
| `GET /api/lobby` | what this server offers: card release, card data, saved decks kept, art, tables in play and the cap |
| `GET /api/decks` | every deck: id, name, commander, colour identity, card count, `playable`, unsupported count, `problem` |
| `GET /api/decks/<id>` | one deck and its cards, each with the engine's verdict and the card data's facts; 404 `unknown_deck` |
| `POST /api/decks` | import `{"name","commander","list"}`: 400 `bad_deck` (unknown names, up to ten shown), 409 `no_carddb`, 413 over 16 KiB |
| `GET /api/card?name=` | one card's facts by a name the seat can already see |
| `POST /api/tables` | start `{"deck","bots":3}`: 400 `unknown_deck`, `unplayable`, `seats`; 429 `table_limit`; gives `id`, `token`, `join` |
| `GET /api/tables/<id>/matches/1/view` | the seat's view with its pending decision; 401 a wrong token, 404 `gone` |
| `GET /api/tables/<id>/matches/1/events?since=` | the log from a sequence number |
| `POST /api/tables/<id>/matches/1/intent` | an answer `{"seq","player","choices"}` |
| `POST /api/concede?token=` | the seat concedes (CR 104.3a) |
| `GET /art/<set>/<number>` | a local art file, only with `--art DIR`; otherwise 404 and the page draws its placeholder |

</details>

## Tables

The pre-made table (`--game`, its link printed at start) is always first and is never
removed. A table the lobby starts gets its own id, seat token and seeds, and its own
program: the four decks' cards linked from the card pool, owned by the table and dropped
with it. At most `--tables N` (8 by default) lobby tables exist; a finished table makes
room for a new one, and a live one is never dropped, so a full server answers 429.

```mermaid
stateDiagram-v2
  [*] --> Live: POST /api/tables (room under the cap)
  Live --> Live: intent, bots play to the next decision
  Live --> Over: a seat wins, or the person concedes
  Over --> Dropped: a new table needs the room
  Dropped --> [*]: its link now answers 404 gone
```

Commander is always four seats. The lobby offers one person and three bots; seats for
more people at one table are not built yet, and the server refuses any other count.

## Decks

A deck is a list by Oracle id: one commander and the 99. The built-in decks are the
four Commander decks the bench builds (`c1` to `c4`) and the four 20-life bench decks
(`b1` to `b4`, shown as not Commander decks). A visitor imports a deck as card names,
which the server resolves through the card data set. A deck is offered for play only if
every card is one the engine seats (it lowers and compiles) and it passes the Commander
deck check (CR 903.5); otherwise the lobby shows why: how many cards the engine cannot
play and which, or the deck check's reason in words.

```mermaid
flowchart TB
  N["names from the visitor"] --> R{"in the card data?"}
  R -- no --> X["400: the unknown names"]
  R -- yes --> O["Oracle ids"]:::key
  O --> P{"every card seatable?"}
  P -- no --> U["kept, not playable:<br/>unsupported cards listed"]
  P -- yes --> K{"Commander deck check"}
  K -- fails --> I["kept, not playable:<br/>the reason"]
  K -- passes --> OK["playable"]:::engine
  U --> F[("data dir: decks/id.deck")]:::store
  I --> F
  OK --> F
```

Saved decks are files under `<data>/decks/<id>.deck` (`--data DIR` or `GX_DATA`): a
`#gaussian deck v1` line, then `name`, `commander` and `card <oracle id> <count>`
lines, tab separated. Without a data directory they last until the server stops, and
the lobby says so.

## Card data

Card facts come from the card data set's `public/` directory (tab-separated files),
read at run time and read only from the directory `GX_CARDDB` names; no path is built
in. Unset or absent, the lobby says card details are unavailable, import is off, and
nothing else changes. Read: `cards/` (name, layout, mana cost, mana value, type line,
colours, colour identity, keywords, paper), `legality/` (the `commander` row) and
`printings/` (set, collector number, rarity, date; the art reference). Rules text comes
from the engine's pinned card release. Facts join the engine's cards by Oracle id, and
none is written to a tracked file. The SQLite file is not read: the `public/` files
carry every fact the client shows.

## The page

The client is plain components over a few shared tokens: a book serif for names and
numbers, the system sans for the interface, a cool paper ground and a brass mark for
whose turn it is. Every decision is answerable by keyboard (1 to 9 pick, P passes, Enter
confirms, arrows move between choices), focus is always visible, every mana symbol has
its own shape and letter, light and dark follow the system or a chosen theme, and motion
stops when reduced motion is asked for.
