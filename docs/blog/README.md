# Articles

Thirteen articles for readers outside the project, in three sections. The first argues
for the design against the alternatives; the second is how the code gets built; the third
explains parts of the engine, and each of those will move into its design doc.

## Why this design

1. [Lessons from gorge and dirac](01-gorge-lessons.md): what an earlier engine did the hard way, and the decision and check each lesson became.
2. [Why effects are routines](04-effects-are-routines.md): which abilities become data and which become programs, against four other engines.
3. [Copy, undo or play it out](09-search-copy-undo-playout.md): what a search step costs each way, measured, and what that means for self-play.
4. [Intents in, views out](10-wire-protocol-and-clients.md): why a client sends only listed option ids, and what that leaves a client to do.
5. [From server to service](12-from-reference-server-to-service.md): why a stored game is its setup and answers, and what that buys a service.

## How it is built

6. [Building with agents](08-building-with-agents.md): the loop of briefs, gates, reviews and fix-forward, and what broke.

## How it works

These explain one part each and will move into the design doc named.

7. [The crate map](00-series-map.md): the crates, build time against run time, one transition ([overview](../hld/00-overview.md)).
8. [From Oracle text to bytes](02-oracle-text-to-bytes.md): the front end, one invented card end to end ([program and filters](../hld/02-ir-program-filters.md)).
9. [What it lowers to](03-what-it-lowers-to.md): the program's records, ops and filters ([program and filters](../hld/02-ir-program-filters.md)).
10. [One door](05-one-door.md): the store, `emit`, undo marks and the log ([store](../hld/01-store-identity-zones.md), [events](../hld/03-events-journal.md)).
11. [Frames, not call stacks](06-frames.md): the control stack and resumable decisions ([control stack](../hld/04-control-stack.md)).
12. [Proving the rules](07-proving-the-rules.md): scenarios, the CR ledger and the static gate ([scenarios](../hld/16-scenarios.md), [compliance](../compliance.md)).
13. [A reference server](11-anatomy-of-a-reference-server.md): the server's pieces and one answer through the code ([wire protocol](../hld/17-wire-protocol.md)).

Articles link gaussian's docs and gorge's source at pinned commits, so a link shows the
text the article was written against; numbers in them are as of those commits.
