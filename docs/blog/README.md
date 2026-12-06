# Articles

Thirty-five articles for readers outside the project, in five sections. The first argues
for the design against the alternatives; the second is how the bots are built: search, what
a position is worth, and nets; the third is how the code gets built; the fourth explains
parts of the engine, and each of those will move into its design doc; the fifth is a series
in three parts on talking to, using and extending the engine.

## Why this design

1. [Lessons from gorge and dirac](01-gorge-lessons.md): what an earlier engine did the hard way, and the decision and check each lesson became.
2. [Why effects are routines](04-effects-are-routines.md): which abilities become data and which become programs, against four other engines.
3. [How players and bots talk to an engine](19-engine-interface-differences.md): a survey of engine interfaces, and how the harness bridges gaussian and gorge decision by decision.
4. [Intents in, views out](10-wire-protocol-and-clients.md): why a client sends only listed option ids, and what that leaves a client to do.
5. [From server to service](12-from-reference-server-to-service.md): why a stored game is its setup and answers, and what that buys a service.

## Bot development

How a bot looks ahead, what a position is worth, and how a net plugs in.

6. [How a search looks ahead](13-search-primer.md): a primer on tree search for a four-seat pod, hidden cards, budgets and depth, read from gorge.
7. [Copy, undo or play it out](09-search-copy-undo-playout.md): what a search step costs each way, measured, and what that means for self-play.
8. [What gorge's search taught us](14-search-lessons-and-direction.md): the primer's open questions answered, four-seat depth and cost measured, and where gx-search goes.
9. [What a search remembers, and how it pays](15-search-memory-and-payment.md): a position cache tested before it is built, payment plans as search edges, and edge keys for look-alike objects.
10. [What makes the search fast](17-search-knobs.md): every knob of gx-search, its value on main, the measurement that set it, and what was rejected.
11. [What a position is worth](25-belief-signals-mixing.md): what today's leaf gets wrong, a ladder of small stages with a panel that shows whether the search is converging, and the signals, belief and mixing that follow.
12. [One interface for many nets](24-one-interface-for-nets.md): three learned players read side by side, what can be carried over, and the encoder, model and evaluator contract a private net plugs into.
13. [One turn ahead](26-one-turn-ahead.md): how far a simulation gets at three budgets, what the search assumes about hidden cards, what scoring a leaf one to four turns out is worth, and the loops and the hang that measuring it found.
14. [Held worlds](28-held-worlds.md): three search keys that hold a few hidden-card worlds and let a simulation resume where its world left off, which of them change play, why resume is exact, what it saves, and whether the seat plays as well.
15. [Where the search loses](29-where-the-search-loses.md): whether the leaf tells moves apart, whether the search improves on it, what seeing hidden cards and a matched opponent model are worth, the one change that helped (not searching opponents' choices) and what it costs, and a screen finding that failed in real games.
16. [Cheaper decisions, same games, part 3](30-cheaper-decisions-3.md): the four exact cuts since part 2, two on the search seat and two on a decision, what each skips, why the games stay the same, its number and base, and the cut left out.
17. [Nets that plug in](34-nets-plug-in.md): the interface from the engine's state to the search and the crate that owns each step, every signal the leaf reads, rows/2 and the training record with one real observation, and how signals are mixed and normalised, with one real leaf worked by hand.

## How it is built

18. [Building with agents](08-building-with-agents.md): the loop of briefs, gates, reviews and fix-forward, and what broke.
19. [Cheaper decisions, same games](23-cheaper-decisions.md): what was changed to make a decision cost fewer instructions, why each change leaves every game exactly as it was, and the options still open.
20. [Cheaper decisions, same games, part 2](27-cheaper-decisions-2.md): every pass since part 1, what it cut, its measure and the conditions behind its number, the search seat's own measure, and the loop.

## How it works

These explain one part each and will move into the design doc named.

21. [The crate map](00-series-map.md): the crates, build time against run time, one transition ([overview](../hld/00-overview.md)).
22. [From Oracle text to bytes](02-oracle-text-to-bytes.md): the front end, one invented card end to end ([program and filters](../hld/02-ir-program-filters.md)).
23. [What it lowers to](03-what-it-lowers-to.md): the program's records, ops and filters ([program and filters](../hld/02-ir-program-filters.md)).
24. [One door](05-one-door.md): the store, `emit`, undo marks and the log ([store](../hld/01-store-identity-zones.md), [events](../hld/03-events-journal.md)).
25. [Frames, not call stacks](06-frames.md): the control stack and resumable decisions ([control stack](../hld/04-control-stack.md)).
26. [Proving the rules](07-proving-the-rules.md): scenarios, the CR ledger and the static gate ([scenarios](../hld/16-scenarios.md), [compliance](../compliance.md)).
27. [A reference server](11-anatomy-of-a-reference-server.md): the server's pieces and one answer through the code ([wire protocol](../hld/17-wire-protocol.md)).
28. [Filters](16-filters.md): how the engine checks "target creature an opponent controls" and its kin, what a check costs, why 120 cards are refused, and the three-phase plan ([program and filters](../hld/02-ir-program-filters.md)).
29. [How a filter is lowered](21-lowering-a-filter.md): one filter from card text to the compiled inline record, stage by stage, and what each stage refuses.
30. [Cards with more than one face](18-card-layouts.md): transform, modal, Adventure, split, sagas, rooms and kin: which face shows in each zone, and what is on main versus designed.
31. [Continuous effects](20-layers-copy-grants.md): the layers, copy effects and granted abilities, traced through one object ([layers](../hld/06-layers.md), [copy and faces](../hld/11-copy-faces.md)).
32. [What happened this turn](22-history.md): where the engine keeps turn history, what it costs, when it clears and how a condition reads it.

## Working with the engine

One way in per job, and the build profile each one uses.

33. [Talking to the engine](31-talking-to-the-engine.md): what crosses the boundary (decisions, answers, seat views), sessions and seats, the messages, bots, nets and other engines.
34. [Using the engine](32-using-the-engine.md): setup, the four build profiles, one command per job, run files and the repro kit.
35. [Extending the engine](33-extending-the-engine.md): a card through the front end, a rule with a scenario and a mutant, the IR, a bot, and the pull request path.

Articles link gaussian's docs and gorge's source at pinned commits, so a link shows the
text the article was written against; numbers in them are as of those commits.
