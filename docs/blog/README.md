# Articles

Twenty-eight articles for readers outside the project, in five sections. The first argues
for the design against the alternatives; the second is *Building a bot*, a series in nineteen
parts on how the bots are built: search, its cost, what a position is worth, and nets; the
third is how the code gets built; the fourth is how the rules are proved, with pointers to the
worked examples that moved into the design docs; the fifth is a series in three parts on talking to, using and
extending the engine.

## Why this design

1. [Lessons from gorge and dirac](01-gorge-lessons.md): what an earlier engine did the hard way, and the decision and check each lesson became.
2. [Why effects are routines](04-effects-are-routines.md): which abilities become data and which become programs, against four other engines.
3. [How players and bots talk to an engine](19-engine-interface-differences.md): a survey of engine interfaces, and how the harness bridges gaussian and gorge decision by decision.
4. [Intents in, views out](10-wire-protocol-and-clients.md): why a client sends only listed option ids, and what that leaves a client to do.
5. [From server to service](12-from-reference-server-to-service.md): why a stored game is its setup and answers, and what that buys a service.

## Bot development

*Building a bot*, a series in nineteen parts: how a bot looks ahead, what that costs, what a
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
19. [Nets that plug in](34-nets-plug-in.md): the interface a net implements, what goes in, and how its value is mixed with the hand-written signals.
20. [First trained nets](35-first-trained-nets.md): three traps in play, a two-round Commander loop, and where the single-core CPU went.
21. [Commander nets: a results log](36-commander-nets-results.md): five generations, deep search, a matrix of search types and 18 offline nets; a living page with a dated log.
22. [Perceiver nets, value targets, and the mirror-pod ceiling](37-perceiver-and-value-targets.md): compiled-IR `CardFacts`, the first positive `prior=net` lift (`+6.0 pp`), placement vs TD($\lambda$) value targets, option cross-attention, and why 16-deck round-robin is next.
23. [Richer self-play, variable search depths, and testing a fast-crush risk signal](38-selfplay-diversity-and-risk.md): four zero-allocation self-play knobs (`--rotations`, `temp`, `noise`, `sims_pool`), `512` unique `iter5` games in `29` minutes, `768`-game Blackwell scaling, and live `max_n` findings on simplex compression and playout-cap policy gating.
24. [Playout-cap gating, adaptive 1,000-sim search, GPU pattern mining, and `iter6`](39-playout-cap-gating-adaptive-search-and-iter6.md): breaking the `42.0%` ceiling to `44.0%` at `200` sims (`+9.0 pp` from non-muting MTG auxiliary heads) and `54.0%` under adaptive `1,000`-sim budgeting, Blackwell GPU delusion & Q-leverage mining, and `-14.8%` to `-19.1%` bit-exact engine speedups.

## How it is built

24. [Building with agents](08-building-with-agents.md): the loop of briefs, gates, reviews and fix-forward, and what broke.

## How it works

25. [Proving the rules](07-proving-the-rules.md): scenarios, the CR ledger and the static gate ([scenarios](../hld/16-scenarios.md), [compliance](../compliance.md)).

The other explainers of this section now live in their design docs, as worked examples:

- [Build time and run time](../hld/00-overview.md#build-time-and-run-time): the crate tiers.
- [One card to bytes](../hld/02-ir-program-filters.md#worked-example-one-card-to-bytes) and [lowering a filter](../hld/02-ir-program-filters.md#worked-example-lowering-a-filter): the front end and filters, with what is [built and open](../hld/02-ir-program-filters.md#filter-capacity-built-and-open).
- [One door, one cast](../hld/03-events-journal.md#worked-example-one-door-one-cast) and [what happened this turn](../hld/03-events-journal.md#worked-example-what-happened-this-turn): the store, `emit`, undo marks and turn history.
- [A cast across a decision](../hld/04-control-stack.md#worked-example-a-cast-across-a-decision): frames, not call stacks.
- [Six effects on one creature](../hld/06-layers.md#worked-example-six-effects-on-one-creature) and [a card with more than one face](../hld/11-copy-faces.md#worked-example-a-card-with-more-than-one-face): layers, copies, grants and faces.
- [The life of one answer](../hld/17-wire-protocol.md#worked-example-the-life-of-one-answer): the reference server.

## Working with the engine

One way in per job, and the build profile each one uses.

26. [Talking to the engine](31-talking-to-the-engine.md): what crosses the boundary (decisions, answers, seat views), sessions and seats, the messages, bots, nets and other engines.
27. [Using the engine](32-using-the-engine.md): setup, the four build profiles, one command per job, run files and the repro kit.
28. [Extending the engine](33-extending-the-engine.md): a card through the front end, a rule with a scenario and a mutant, the IR, a bot, and the pull request path.

Articles link gaussian's docs and gorge's source at pinned commits, so a link shows the
text the article was written against; numbers in them are as of those commits.
