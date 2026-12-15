# Articles

Sixteen articles for readers outside the project, in five sections. The first argues
for the design against the alternatives; the second is *Building a bot*, a series in six
parts on how the search works, what it costs, and how neural search fits inside it; the
third is how the code gets built; the fourth is how the rules are proved, with pointers to the
worked examples that moved into the design docs; the fifth is a series in three parts on talking to, using and
extending the engine.

## Why this design

1. [Lessons from gorge and dirac](01-gorge-lessons.md): what an earlier engine did the hard way, and the decision and check each lesson became.
2. [Why effects are routines](04-effects-are-routines.md): which abilities become data and which become programs, against four other engines.
3. [Engine interfaces compared: how players and bots talk to one](19-engine-interface-differences.md): a survey of engine interfaces, and how the harness bridges gaussian and gorge decision by decision.
4. [Intents in, views out](10-wire-protocol-and-clients.md): why a client sends only listed option ids, and what that leaves a client to do.
5. [From server to service](12-from-reference-server-to-service.md): why a stored game is its setup and answers, and what that buys a service.

## Bot development

*Building a bot*, a series in six parts: how a search looks ahead, what one step of it costs,
the exact cuts that made a decision cheaper, and how neural policies, quantization, and distillation plug into it. Where the search bot and its nets stand today,
and what is still to be tested, is one page: [The search bot and its nets](../search-bot.md).

6. [How a search looks ahead](13-search-primer.md): a bot plays many futures in its head and keeps the best; here is how, in a four-player game.
7. [Copy, undo or play it out](09-search-copy-undo-playout.md): every imagined move has to come back, and how it comes back sets the price of thinking.
8. [Cheaper decisions, same games](23-cheaper-decisions.md): a decision cut from about 20,500 instructions to 14,900, and every game played exactly as before.
9. [Cheaper decisions, same games, part 2](27-cheaper-decisions-2.md): nine more exact cuts, and the biggest waste was asking a bot to choose when it had one choice.
10. [Cheaper decisions, same games, part 3](30-cheaper-decisions-3.md): four more exact cuts, two on the search seat and two on a plain decision.
11. [Neural search, quantization, and distillation](34-neural-search-and-distillation.md): policy and value heads in four-seat `max-n`, what carries over from MageZero, bit-exact `i8` quantization, and the GPU GNN to CPU student loop.

## How it is built

12. [Building with agents](08-building-with-agents.md): the loop of briefs, gates, reviews and fix-forward, and what broke.

## How it works

13. [Proving the rules](07-proving-the-rules.md): scenarios, the CR ledger and the static gate ([scenarios](../hld/16-scenarios.md), [compliance](../compliance.md)).

The other explainers of this section now live in their design docs, as worked examples:

- [Build time and run time](../hld/00-overview.md#build-time-and-run-time): the crate tiers.
- [One card to bytes](../hld/02-ir-program-filters.md#worked-example-one-card-to-bytes) and [lowering a filter](../hld/02-ir-program-filters.md#worked-example-lowering-a-filter): the front end and filters, with what is [built and open](../hld/02-ir-program-filters.md#filter-capacity-built-and-open).
- [One door, one cast](../hld/03-events-journal.md#worked-example-one-door-one-cast) and [what happened this turn](../hld/03-events-journal.md#worked-example-what-happened-this-turn): the store, `emit`, undo marks and turn history.
- [A cast across a decision](../hld/04-control-stack.md#worked-example-a-cast-across-a-decision): frames, not call stacks.
- [Six effects on one creature](../hld/06-layers.md#worked-example-six-effects-on-one-creature) and [a card with more than one face](../hld/11-copy-faces.md#worked-example-a-card-with-more-than-one-face): layers, copies, grants and faces.
- [The life of one answer](../hld/17-wire-protocol.md#worked-example-the-life-of-one-answer): the reference server.

## Working with the engine

One way in per job, and the build profile each one uses.

14. [Talking to the engine](31-talking-to-the-engine.md): what crosses the boundary (decisions, answers, seat views), sessions and seats, the messages, bots, nets and other engines.
15. [Using the engine](32-using-the-engine.md): setup, the four build profiles, one command per job, run files and the repro kit.
16. [Extending the engine](33-extending-the-engine.md): a card through the front end, a rule with a scenario and a mutant, the IR, a bot, and the pull request path.

Articles link gaussian's docs and gorge's source at pinned commits, so a link shows the
text the article was written against; numbers in them are as of those commits.
