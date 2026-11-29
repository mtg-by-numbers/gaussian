# gx-web

An HTTP and Server-Sent-Events adapter that lets the reference engine's
browser client play one four-seat gaussian game: seat 0 in the browser,
seats 1 to 3 played by `gx-server` bot policies. The adapter only
translates; every answer is checked by the session. Design and the full
protocol mapping: [docs/hld/17-wire-protocol.md](../../docs/hld/17-wire-protocol.md),
"Adapter to the reference web client".

## Run

1. Run `tools/cards/fetch.sh`: it downloads the pinned card release, checks it and links it at
   `.cards/oracle-grammar/` at the workspace root (gitignored; card names are read from it at run time).
2. Build the reference client once, outside this repository, and note the
   directory holding its `index.html` and `assets/` (a prebuilt copy ships
   with the reference engine's server as its embedded web directory). It is
   served as is and never committed here.
3. Start the adapter and open the printed URL:

```sh
cargo run --release -p gx-web -- --web /path/to/client-dist
# gx-web: listening on 127.0.0.1:7342, game g1, seed <drawn>
# seat 0: http://127.0.0.1:7342/t/g1?seat=0&token=<random>
```

Options: `--listen ADDR` (`127.0.0.1:0` picks a free port), `--seed N` (the
session's seed; by default drawn from the system's random source, printed for
the host and sent to the client only once the game is over; the bots' seed is a
second draw), `--bots fixed|random`,
`--no-autopay` (pay mana by hand in the client's payment window), `--game
ID`, `--demo` (a table of invented cards, `src/demo.rs`, showing counters,
an Aura, X and ordered triggers; it needs no card release).

The URL's token is the seat's credential; anyone holding it plays seat 0.
Art is off: the client draws its placeholder for every card.

## Test

```sh
cargo test -p gx-web
```

`tests/web_game.rs` plays a whole game over HTTP the way the client does and
checks the frames, the views and the request limits; it skips, saying so,
when the card release is absent.
