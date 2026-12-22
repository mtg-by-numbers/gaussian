# The browser client and its lobby

The browser client is the reference web client (the gorge project's `web/`, Apache-2.0),
built at the commit `tools/spike/pins.toml` pins with gaussian's facelift overlay
(`deploy/client/overlay/`) and served by `gx-web` (`crates/gx-web`); none of the
client's own source is kept here. A visitor opens `/`, picks a deck from the
dropdown or pastes a list, and starts a four-seat Commander table: their seat and
three bots, 40 life each (CR 903.7). The server is authoritative: the page sends
intents (a deck id, a pasted list, an answer's index) and the server checks every one. Terms: [glossary](../glossary.md); the table
protocol is [17](17-wire-protocol.md), "Adapter to the reference web client"; the
image is [20](20-container-image.md).

![overview](img/21-overview.svg)

| Measure | Value |
|---|---|
| Client bundle | 640 kB of script, 182 kB of style (199 kB and 30 kB gzipped) |
| Overlay | 7 replaced files and 1 theme stylesheet; the client's other 600 files as pinned |
| Runtime dependencies of the page | none: Svelte compiles away; no font, script or image from the network |
| Server start with the lobby | about 4 s (the card pool is lowered and compiled once) |
| Table start (link a program for four decks, run the bots to the first decision) | under 0.1 s on the development machine |

## Lobby API

Every route answers JSON; a refusal is `{"code","message"}` with a status that says
which kind of refusal it is. Routes that read or act on a table take the seat's token
(`?token=` or `Authorization: Bearer`, compared in constant time): the table's own
routes, `POST /api/concede`, `POST /api/table` and the event stream. `POST /api/subscribe` and
`/api/unsubscribe` take no token: the stream's session id (128 random bits, sent only in its
`hello`) is the credential, and an unknown session or another table's id is 404 `no_session`
(the overview's `*` is 200 and changes nothing). The deck
routes carry the deck's own token: an import answers with an `owner` token, and
`DELETE /api/decks/<id>` needs it (401 `unauthorized`). The other lobby routes take none, and are bounded
instead (request size, list lines, tables). The two that change state without a seat's token
(`POST /api/tables`, `POST /api/decks`) and the delete refuse a request that is
not the page's own, with 403: the `Host` must be `localhost`, a loopback or
private-network address (10/8, 172.16/12, 192.168/16, 169.254/16, fc00::/7, fe80::/10) or a
name the operator gave with `--host NAME` (`bad_host`), an `Origin` if sent must be that same host (`bad_origin`), and the body must
be declared `application/json` (`bad_content_type`), which a page on another site cannot
send without a preflight the server never answers.

<details>
<summary>Full numbers: served for the reference client, 8 rows</summary>

The routes the reference client calls that the lobby answers itself, from the shared
dispatch in `crates/gx-web/src/serve.rs`; the client's other routes are under
"Reference client routes".

| Route | Answers |
|---|---|
| `GET /api/tables` | every table's `TableInfo` |
| `GET /api/tables/<id>/matches` | the one match; no token; 404 `gone` for a table that ended or a server that restarted |
| `GET /api/tables/<id>/matches/1/view` | the seat's view with its pending decision; 401 `unauthorized` for a wrong token |
| `GET /api/tables/<id>/matches/1/events?since=` | the log from a sequence number |
| `GET /api/tables/<id>/matches/1/pending` | the seat's pending decision; 409 `conflict` when none is pending |
| `POST /api/tables/<id>/matches/1/intent` | an answer `{"seq","player","choices"}`, by bearer token |
| `POST /api/tables/<id>/matches/1/undo` | 409 `unsupported`: undo is not offered |
| `GET /api/stream`, `POST /api/subscribe`, `/api/unsubscribe` | the event stream and its focus (token for the stream, session id for the focus) |

</details>

<details>
<summary>Full numbers: test and script routes, 9 rows</summary>

The routes the reference client does not call, from `crates/gx-web/src/lobby.rs` and
`serve.rs`: what a test or a script uses to list, import and check decks, start a table
and concede.

| Route | Answers |
|---|---|
| `GET /api/lobby` | what this server offers: card release, card data, saved decks kept, art, tables in play and the cap |
| `GET /api/decks/<id>` | one deck and its cards, each with the engine's verdict and the card data's facts; 404 `unknown_deck` |
| `POST /api/decks` | import `{"name","commander","list"}`: 400 `bad_deck` (unknown names, up to ten shown), 409 `no_carddb`, 413 over 16 KiB; a list that fails the deck check is answered with its reasons and `"saved":false`, and is not kept; a kept deck's answer carries its `owner` token |
| `DELETE /api/decks/<id>` | delete an imported deck and its file, with its `owner` token; 401 `unauthorized` without it, 403 `built_in` for a built-in deck, 404 `unknown_deck` |
| `GET /api/card?name=` | one card's facts by a name the seat can already see |
| `POST /api/tables` | start `{"deck","bots":3}`: 400 `unknown_deck`, `unplayable`, `seats`; 429 `table_limit` (every table is fresh, or in play); gives `id`, `token`, `join` |
| `POST /api/table` | a new table for the seat's token with an optional `deck` for the human seat: 401 without the token, 409 `unsupported` when the table takes no deck, 413 over 4 KiB, 400 `too_many` over 100 names or `refused` |
| `POST /api/concede?token=` | the seat concedes (CR 104.3a); the bots play to the end |
| `GET /art/<set>/<number>` | a local art file, only with `--art DIR`; otherwise 404 and the page draws its placeholder |

</details>

## Tables

The pre-made table (`--game`, its link printed at start) is always first and is never
removed. A table the lobby starts gets its own id, seat token and seeds, and its own
program: the four decks' cards linked from the card pool, owned by the table and dropped
with it. At most `--tables N` (8 by default) lobby tables exist. At the limit a new table takes
the place of a finished table, then of one whose person has conceded, then of the stalest
table that has had no use for 256 requests to the service, open streams or not: a counted
age, never a clock. Use is a request with the table's token that changes or reads its game
for a person: a create, a seated answer, a concession, and a stream's first subscribe; a
ping, a re-subscribe or an idle stream is not. The dropped table is conceded first, its
streams get a last `match_end` frame (`aborted`, reason `inactivity`), and its link
answers 404 afterwards. A tab closed on a table therefore cannot lock the lobby; a table
in play, or one started a moment ago, is never taken, so a server whose every table is
fresh answers 429. A table also takes at most 20,000 answers, then halts. A table keeps its stream frames only from the oldest open stream's cursor on (none when no stream is open, since a stream starts from the board's primer, not from past frames); a stream whose cursor was dropped starts again from the primer.

![Tables](img/21-tables.svg)

A table asks the toss winner who takes the first turn (CR 103.1) before any hand is dealt: when the winner is the person, the first decision is its own `starting_player` prompt, headed "You won the toss. Who goes first?", with one button per seat; a bot that wins answers by its own policy and the person is not asked.

Commander is always four seats. The lobby offers one person and three bots; seats for
more people at one table are not built yet, and the server refuses any other count.

## Decks

A deck is a list by Oracle id: one commander and the 99. The built-in decks are the
four Commander decks the bench builds (`c1` to `c4`) and the four 20-life bench decks
(`b1` to `b4`, shown as not Commander decks). A visitor imports a deck as card names,
which the server resolves through the card data set. A deck is offered for play only if
every card is one the engine seats (it lowers and compiles) and it passes the Commander
deck check (CR 903.5: one commander, 100 cards, no card the release lists as not legal or
banned in Commander, copies, colour identity; with card data, also no card it lists as
banned or not legal, and a card it has no commander row for, shown as `unknown`, falls to
the release's legality); otherwise the lobby shows why: how many cards the engine cannot
play and which, or the deck check's reason in words. A list that fails either check is
answered with those reasons and is not saved, so failed imports never fill the store (at
most 64 saved decks); a saved deck is removed with `DELETE /api/decks/<id>` and its owner
token, and the lobby page offers that for the deck chosen. At 64 saved decks an import
evicts the deck least recently used to start a table (a deck never used counts from its
import; a counted age, not a clock) instead of refusing. The owner token is kept in the deck's
file (`owner` line); a file from before owners has none, and nobody can delete that deck until
it is evicted.

![Decks](img/21-decks.svg)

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

## Reference client routes

The client calls the reference project's routes; `gx-web` answers them in that
client's shapes from a module of their own (`crates/gx-web/src/reference/`) over the
deck store, the lobby tables and the card data above. A game is always four-seat
Commander with one person: whatever else the client may ask for (another format or
seat count, a bot deck, another bot policy, a paired bot, a mulligan allowance,
substituted cards) is refused by name with 400, never quietly replaced. The tokenless
`POST`s take the same `Host`, `Origin` and JSON rule as the lobby's own. What gaussian
cannot supply is said through `GET /api/capabilities`: no draft events, no paired
bots, and an `offer` (formats, seats, mulligans, whether a pod takes the person's
deck) that the lobby panel reads to show only those choices.

![Reference client routes](img/21-reference-client-routes.svg)

<details>
<summary>Full numbers: the reference client's routes, 15 rows</summary>

| Route | Answers |
|---|---|
| `GET /api/capabilities` | `events` false, `engine`, `manual_mana`, `paired_bots` empty, `offer` |
| `GET /api/decks` | `DeckInfo[]`: `format` (`constructed` for a deck with no commander), `commander`, `refused` with the reason, plus the lobby's summary fields |
| `GET /api/bot-policies` | the one policy the server runs (`--bots`), as the default |
| `GET /api/stats/decks` | an empty tally: no bot-only games are played here to count |
| `GET /api/cards/named?exact=` | name, mana cost and type line (card data set), rules text (card release); 404 `unknown_card` |
| `POST /api/decks/check` | `DeckReport` on `{"format","text"}`: commanders, identity, `legal`, problems, unknown names, unsupported cards; nothing saved |
| `POST /api/games` | `{"format":"commander","seats":4,"human_deck"}` or `"decks":[{"seat":0,"text"}]`; no deck draws a playable one; gives `table`, `match`, `seat`, `token`, `join` (the seed is kept back); 400 `deck_refused` with the report, `unknown_deck`, `unplayable`; 429 `table_limit` |
| `POST /api/feedback` | 404: feedback is not collected (the page hides its badge) |
| `GET /api/tables` | every table's `TableInfo` |
| `GET /api/tables/<id>/matches` | the one match |
| `GET /api/tables/<id>/matches/1/view`, `events`, `pending` | the seat's view, log and decision |
| `POST /api/tables/<id>/matches/1/intent` | an answer, by bearer token |
| `POST /api/tables/<id>/matches/1/undo` | 409: undo is not offered |
| `GET /api/stream`, `POST /api/subscribe`, `/api/unsubscribe` | the event stream and its focus |
| `GET /art/named?exact=` | with `--art DIR`: `{"name","image_uris":{"normal":"/art/blob/<stem>.jpg"}}` when `DIR/index.tsv` names the card and `DIR/<stem>.jpg` exists, else 404 (also 404 without `--art`); the index holds one `<card name>\t<stem>` line per name, read once at start, the first line for a name wins and a stem is 64 lowercase hex characters |
| `GET /art/blob/<stem>.jpg` | the image, `image/jpeg` with a year-long `Cache-Control`; 404 for any stem that is not 64 lowercase hex characters or has no file |
| `GET /art/token?...` | 404: the client draws its token placeholder |

</details>

## The client

`tools/web/client.sh OUT` assembles the client: the pinned `web/` (downloaded, or
copied from a local checkout named by `GX_CLIENT_SRC`) and the few files outside it
that the client's own tests read, then the overlay, then `npm ci`; `check` runs the
client's own type check, lint, unit tests and build. The image's client stage does the
same ([20](20-container-image.md)). An overlay file replaces an upstream file only
while that file's checksum is the one in `deploy/client/replaced.sha256`, so a pin bump
that changed it stops the build instead of silently dropping an upstream fix.

The facelift is a theme, not a rewrite: `src/gaussian.css` re-points the client's own
colour, type and radius tokens at the docs site's palette (dark by default; light with
the system or `?theme=light`, remembered), and adds one focus ring and the hover,
disabled and busy states. Replaced files: `index.html` (title, no downloaded fonts, the
card-facts base `/api`), `src/main.ts` (loads the theme), `PlayVsBot.svelte` (reads
`capabilities.offer`; a pod gets a deck dropdown), `Overview.svelte` (the masthead) and
`SiteFooter.svelte` (names this engine and says card images are shown only when the
server's operator provides them) with its unit test `SiteFooter.svelte.test.ts`, and
`Transcript.scroll.test.ts`, whose paused-log test waits for the live follow scroll to
settle before it pauses (#659: the queued scroll to the tail otherwise lands after the
cursor row was scrolled into view). Up to 900 px the stylesheet makes the game table
one column (the hand in a full-width band under the identity bay and the action cluster,
the rail below the board, the stack first and then the prompt; to 720 px the phase names go too) and the hand scrolls sideways inside that band: the cards sit
side by side at their own width, the band snaps card to card, each card's controls stay
on the card, and the page never scrolls sideways. It hides the Protocol setting, since
the server serves Native only, and Undo (with its key), since an answer is final. A table opens in the four-player layout unless the browser holds a saved one
(`src/main.ts`). The overlay's `e2e/gaussian.spec.ts` drives a real `gx-web` through the lobby and a game
and takes the screenshots, at 1280x720 and 390x844, and measures the table at 1920, 1280, 820 and
390 px in both themes (nothing runs off the side, no button under 24 px, no cut phase name, text at 4.5 to 1); the narrow run holds the hand to
eight cards and checks the last card's controls. It runs against a `gx-web` with the card
release, not `--demo`, which serves one table and no lobby.

## Decision-kind census

Every decision the engine poses reaches the client as a numbered option list (the six
engine kinds, `Choose` split by topic and operand: [27](27-decision-api.md)), so a kind
the client has no label for is still answerable. What was open was proof, and wording.
`crates/gx-web/tests/web_census.rs` plays four whole four-seat games on the real-card
decks over HTTP the way the client does, the person's seat answered by a script that
takes a legal option at every prompt, and tallies each decision by the `kind` and ask
the client was shown. It fails on an unanswerable decision (an empty option list where
the answer needs one, or an intent the adapter refuses) and on a game that does not end.
It skips, saying so, without the card release.

Where the labels stand: `Library`, `Replacement` and `StateBased` picks have their own
prompt text and a cast's kick, X and share asks read as what they answer, each pinned by
`crates/gx-web/tests/choose_topic_label.rs`. A plain pick still reads "choose one".

<details>
<summary>Full numbers: the census, measured at main <code>fe161cf9</code></summary>

| `kind` shown | Ask | First option | Decisions |
|---|---|---|---|
| `priority` | your priority | pass | 743 |
| `choose` | pay mana | mana | 45 |
| `blockers` | declare blockers | block | 32 |
| `attackers` | declare attackers | attacker | 12 |
| `mulligan` | keep or mulligan | keep | 4 |

836 decisions over 4 games, 5 kinds, 0 unanswerable. The scripted games reach only
these five. The harness requires `priority`, `mulligan`, `attackers` and `blockers`, and
prints every other kind it meets, so a new one shows up in the table.

</details>

**Not yet shown by a played game:** the topics above that the scripted games did not reach
(library, replacement, state-based, kick, X, share, trigger order, targets, a damage
division) are covered by label tests, not by a game that poses them. The bar this leaves
is the owner's: one recorded full four-seat game by a person, or the overlay's browser
e2e (`e2e/gaussian.spec.ts`, which needs `GX_WEB_URL` and a running `gx-web`, so it runs
outside the gate), on one of the eight M3 decks. A person's game cannot be scripted, and
this section is not that record ([#2918](https://github.com/mtg-by-numbers/gaussian/issues/2918)).
