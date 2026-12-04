# Articles

Seventeen articles for readers outside the project, in three sections. The first argues
for the design against the alternatives; the second is how the code gets built; the third
explains parts of the engine, and each of those will move into its design doc.

## Why this design

1. [Lessons from gorge and dirac](01-gorge-lessons.md): what an earlier engine did the hard way, and the decision and check each lesson became.
2. [Why effects are routines](04-effects-are-routines.md): which abilities become data and which become programs, against four other engines.
3. [How a search looks ahead](13-search-primer.md): a primer on tree search for a four-seat pod, hidden cards, budgets and depth, read from gorge.
4. [Copy, undo or play it out](09-search-copy-undo-playout.md): what a search step costs each way, measured, and what that means for self-play.
5. [What gorge's search taught us](14-search-lessons-and-direction.md): the primer's open questions answered, four-seat depth and cost measured, and where gx-search goes.
6. [What a search remembers, and how it pays](15-search-memory-and-payment.md): a position cache tested before it is built, payment plans as search edges, and edge keys for look-alike objects.
7. [Intents in, views out](10-wire-protocol-and-clients.md): why a client sends only listed option ids, and what that leaves a client to do.
8. [From server to service](12-from-reference-server-to-service.md): why a stored game is its setup and answers, and what that buys a service.

## How it is built

9. [Building with agents](08-building-with-agents.md): the loop of briefs, gates, reviews and fix-forward, and what broke.

## How it works

These explain one part each and will move into the design doc named.

10. [The crate map](00-series-map.md): the crates, build time against run time, one transition ([overview](../hld/00-overview.md)).
11. [From Oracle text to bytes](02-oracle-text-to-bytes.md): the front end, one invented card end to end ([program and filters](../hld/02-ir-program-filters.md)).
12. [What it lowers to](03-what-it-lowers-to.md): the program's records, ops and filters ([program and filters](../hld/02-ir-program-filters.md)).
13. [One door](05-one-door.md): the store, `emit`, undo marks and the log ([store](../hld/01-store-identity-zones.md), [events](../hld/03-events-journal.md)).
14. [Frames, not call stacks](06-frames.md): the control stack and resumable decisions ([control stack](../hld/04-control-stack.md)).
15. [Proving the rules](07-proving-the-rules.md): scenarios, the CR ledger and the static gate ([scenarios](../hld/16-scenarios.md), [compliance](../compliance.md)).
16. [A reference server](11-anatomy-of-a-reference-server.md): the server's pieces and one answer through the code ([wire protocol](../hld/17-wire-protocol.md)).
17. [Filters](16-filters.md): how the engine checks "target creature an opponent controls" and its kin, what a check costs, why 120 cards are refused, and the three-phase plan ([program and filters](../hld/02-ir-program-filters.md)).

Articles link gaussian's docs and gorge's source at pinned commits, so a link shows the
text the article was written against; numbers in them are as of those commits.
