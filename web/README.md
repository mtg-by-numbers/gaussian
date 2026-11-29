# web: gaussian's browser client

The page `gx-web` serves: a lobby at `/` (choose a deck, start a four-seat Commander
table, resume one by its link, import a deck), the table at `/t/<id>?seat=0&token=<hex>`,
and a deck's cards at `/decks/<id>`. Design and API:
[docs/hld/21-web-client.md](../docs/hld/21-web-client.md).

Written for this repository (Svelte 5, Vite, TypeScript, no UI library). It speaks the
table protocol `gx-web` already served to the sister project's client
([17](../docs/hld/17-wire-protocol.md), "Adapter to the reference web client"), but no
file was copied from that client. Apache-2.0, as the rest of the repository.

## Build and run

```sh
cd web && npm ci && npm run build                 # writes web/dist
cargo build --release -p gx-web
GX_CARDDB=/path/to/carddb target/release/gx-web --web web/dist --data .spike/gx-data
# lobby: http://127.0.0.1:7342/
```

`GX_CARDDB` names the card data set's directory (the one holding `public/cards/`); unset,
the lobby says card details are unavailable. `--data DIR` (or `GX_DATA`) keeps imported
decks. `npm run dev` serves the page with hot reload and proxies `/api` to `GX_WEB`
(default `http://127.0.0.1:7342`).

## Check and test

```sh
npm run check                                     # svelte-check, TypeScript
GX_CARDDB=/path/to/carddb npm run e2e             # Playwright against a real gx-web
GX_CARDDB=/path/to/carddb npm run shots           # screenshots into ../.spike/shots/
```

The end-to-end tests start `target/release/gx-web` themselves on `127.0.0.1:0` (read
the port from its startup line; `GX_WEB_BIN` names another binary) and need the card
release at `.cards/oracle-grammar/` and a built `web/dist`. They are not part of
`tools/gate.sh`.

## Dependencies

All are build-time only; the built page loads nothing from the network.

| Package | Why |
|---|---|
| `svelte`, `@sveltejs/vite-plugin-svelte` | the components, compiled to plain script |
| `vite` | the build and the dev server |
| `typescript`, `svelte-check`, `@tsconfig/svelte` | type checks |
| `@playwright/test` | the end-to-end tests and the screenshots |
