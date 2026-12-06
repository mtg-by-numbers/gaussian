# Articles

Thirty-six articles for readers outside the project, in five sections. The first argues
for the design against the alternatives; the second is *Building a bot*, a series in fifteen
parts on how the bots are built: search, its cost, what a position is worth, and nets; the
third is how the code gets built; the fourth explains parts of the engine, and each of those
will move into its design doc; the fifth is a series in three parts on talking to, using and
extending the engine.

## Why this design

1. [Lessons from gorge and dirac](01-gorge-lessons.md): what an earlier engine did the hard way, and the decision and check each lesson became.
2. [Why effects are routines](04-effects-are-routines.md): which abilities become data and which become programs, against four other engines.
3. [How players and bots talk to an engine](19-engine-interface-differences.md): a survey of engine interfaces, and how the harness bridges gaussian and gorge decision by decision.
4. [Intents in, views out](10-wire-protocol-and-clients.md): why a client sends only listed option ids, and what that leaves a client to do.
5. [From server to service](12-from-reference-server-to-service.md): why a stored game is its setup and answers, and what that buys a service.

## Bot development

*Building a bot*, a series in fifteen parts: how a bot looks ahead, what that costs, what a
position is worth, and how a net plugs in.

6. [How a search looks ahead](13-search-primer.md): a bot plays many futures in its head and keeps the best; here is how, in a four-player game.
7. [Copy, undo or play it out](09-search-copy-undo-playout.md): every imagined move has to come back, and how it comes back sets the price of thinking.
8. [What gorge's search taught us](14-search-lessons-and-direction.md): what our older engine's search learned the hard way, and what we built from it.
9. [What a search remembers, and how it pays](15-search-memory-and-payment.md): three places where a search's learning leaks, measured before we fixed any of them.
10. [What makes the search fast](17-search-knobs.md): a dozen settings decide how much one decision costs; none of them has made the bot win more yet.
11. [What a position is worth](25-belief-signals-mixing.md): our bot's judgement said playing a land made things worse, and the search believed it.
12. [One interface for many nets](24-one-interface-for-nets.md): three learned players from other engines share one shape, and one contract can hold them all.
13. [One turn ahead](26-one-turn-ahead.md): the search sees about one turn ahead, and more thinking does not change that.
14. [Held worlds](28-held-worlds.md): the search spends half its time redoing work; letting a simulation resume cuts that without changing a game.
15. [Where the search loses](29-where-the-search-loses.md): not the hidden cards, but its opponents' choices.
16. [Cheaper decisions, same games](23-cheaper-decisions.md): a decision cut from about 20,500 instructions to 14,900, and every game played exactly as before.
17. [Cheaper decisions, same games, part 2](27-cheaper-decisions-2.md): nine more exact cuts, and the biggest waste was asking a bot to choose when it had one choice.
18. [Cheaper decisions, same games, part 3](30-cheaper-decisions-3.md): four more exact cuts, two on the search seat and two on a plain decision.
19. [Nets that plug in](34-nets-plug-in.md): one position followed from the engine to the number the search uses, worked by hand.
20. [First trained nets](35-first-trained-nets.md): three traps in play, a two-round Commander loop, and where the single-core CPU went.

## How it is built

21. [Building with agents](08-building-with-agents.md): the loop of briefs, gates, reviews and fix-forward, and what broke.

## How it works

These explain one part each and will move into the design doc named.

22. [The crate map](00-series-map.md): the crates, build time against run time, one transition ([overview](../hld/00-overview.md)).
23. [From Oracle text to bytes](02-oracle-text-to-bytes.md): the front end, one invented card end to end ([program and filters](../hld/02-ir-program-filters.md)).
24. [What it lowers to](03-what-it-lowers-to.md): the program's records, ops and filters ([program and filters](../hld/02-ir-program-filters.md)).
25. [One door](05-one-door.md): the store, `emit`, undo marks and the log ([store](../hld/01-store-identity-zones.md), [events](../hld/03-events-journal.md)).
26. [Frames, not call stacks](06-frames.md): the control stack and resumable decisions ([control stack](../hld/04-control-stack.md)).
27. [Proving the rules](07-proving-the-rules.md): scenarios, the CR ledger and the static gate ([scenarios](../hld/16-scenarios.md), [compliance](../compliance.md)).
28. [A reference server](11-anatomy-of-a-reference-server.md): the server's pieces and one answer through the code ([wire protocol](../hld/17-wire-protocol.md)).
29. [Filters](16-filters.md): how the engine checks "target creature an opponent controls" and its kin, what a check costs, why 120 cards are refused, and the three-phase plan ([program and filters](../hld/02-ir-program-filters.md)).
30. [How a filter is lowered](21-lowering-a-filter.md): one filter from card text to the compiled inline record, stage by stage, and what each stage refuses.
31. [Cards with more than one face](18-card-layouts.md): transform, modal, Adventure, split, sagas, rooms and kin: which face shows in each zone, and what is on main versus designed.
32. [Continuous effects](20-layers-copy-grants.md): the layers, copy effects and granted abilities, traced through one object ([layers](../hld/06-layers.md), [copy and faces](../hld/11-copy-faces.md)).
33. [What happened this turn](22-history.md): where the engine keeps turn history, what it costs, when it clears and how a condition reads it.

## Working with the engine

One way in per job, and the build profile each one uses.

34. [Talking to the engine](31-talking-to-the-engine.md): what crosses the boundary (decisions, answers, seat views), sessions and seats, the messages, bots, nets and other engines.
35. [Using the engine](32-using-the-engine.md): setup, the four build profiles, one command per job, run files and the repro kit.
36. [Extending the engine](33-extending-the-engine.md): a card through the front end, a rule with a scenario and a mutant, the IR, a bot, and the pull request path.

Articles link gaussian's docs and gorge's source at pinned commits, so a link shows the
text the article was written against; numbers in them are as of those commits.
