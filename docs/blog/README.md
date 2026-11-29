# Articles: how gaussian is designed and built

A series in thirteen parts. A game in gaussian is an immutable **program**, a flat
**store** and a **control stack** inside the store; the articles take those three
apart, then show how the rules are proved, how the code is being built, and how
people play it over the wire. The
[series map](00-series-map.md) draws the crate graph and the build vs run split.

<details>
<summary>Full numbers: articles: how gaussian is designed and built, 13 rows</summary>

| # | Article | Read it for |
|---|---|---|
| 00 | [The series map](00-series-map.md) | the crates and the build vs run split |
| 01 | [What gorge and dirac taught us](01-gorge-lessons.md) | each lesson, the decision it became, and its enforcement |
| 02 | [From oracle text to bytes](02-oracle-text-to-bytes.md) | the front-end pipeline, one invented card end to end |
| 03 | [What it lowers to](03-what-it-lowers-to.md) | the program: ops, filters, keyword templates, counts |
| 04 | [Why effects are routines](04-effects-are-routines.md) | data vs programs, and what happens to a card we cannot lower |
| 05 | [One door](05-one-door.md) | the store, `emit`, undo marks, the log |
| 06 | [Frames, not call stacks](06-frames.md) | the control stack and resumable decisions |
| 07 | [Proving the rules](07-proving-the-rules.md) | scenarios, the CR ledger, the static gate |
| 08 | [Building it with agents](08-building-with-agents.md) | waves, reviews, fix-forward, and what broke |
| 09 | [Copy, undo or play it out](09-search-copy-undo-playout.md) | what a search step costs, redeals and runouts, and self-play throughput |
| 10 | [Intents in, views out](10-wire-protocol-and-clients.md) | the wire protocol, what a seat is told, and what a client is for |
| 11 | [Anatomy of a reference server](11-anatomy-of-a-reference-server.md) | the server's pieces, one answer through the code, its tests and limits |
| 12 | [From reference server to service](12-from-reference-server-to-service.md) | the plan for users, stored games and history ([18](../hld/18-production-service.md)) |

</details>

## Reading paths

```mermaid
flowchart LR
  A00["00 map"] --> A01["01 lessons"]
  A01 --> A02["02 front end"] --> A03["03 program"] --> A04["04 routines"]
  A01 --> A05["05 store"] --> A06["06 frames"]
  A04 --> A07["07 proving"]
  A06 --> A07 --> A08["08 agents"]
  A06 --> A09["09 search"]
  A06 --> A10["10 wire"] --> A11["11 server"] --> A12["12 service"]
```

Read 01 first: it says why the design looks the way it does. Readers who know
compilers can go on at 02; readers who care about data-oriented design, at 05.

The articles link gaussian's docs and gorge's source at pinned commits, so a link
shows the text the article was written against. Numbers in them (store sizes,
op counts) are as of those commits; the design docs in this site are current.
