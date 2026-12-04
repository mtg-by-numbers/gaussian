# Roadmap: where the build is today

One chart of the whole buildout, with a line at "we are here". The target is a
mostly playable four-seat Commander engine by 2026-12-31; what comes after that
date is in [everything in](hld/15-everything-in.md).

![Buildout: what is done, what is in work, what is planned](img/roadmap.svg)

## Waves

<!-- waves -->

## How to read it

<details>
<summary>Full numbers: how to read it, 6 rows</summary>

| Mark | Meaning |
|---|---|
| Solid bar | Finished work, or the time already spent on work still open |
| Pale bar | The time left on work that has started |
| Grey bar | Planned work that has not started |
| Arrow at the end | The work continues past the milestone |
| Vertical line | We are here: the time the data was last updated |
| Broken axis | The first day is drawn by the hour, later days by the day |

</details>

A solid bar shows time, not how complete the work is. The **Measure** column
carries the count that says how complete it is, where one exists. End dates
after the line are estimates by the project lead; they move when the data file
is updated.

## The same data as a table

<details>
<summary>Every workstream as a table: state, dates and measure, one row each</summary>

<!-- roadmap-table:begin -->
As of 2026-12-04 20:46 UTC.

| Area | Workstream | State | Start | End | Measure |
|---|---|---|---|---|---|
| Milestones and owner gates | Flow gate: landing, overlap, issue changes in | planned | Dec 06 | Dec 06 | F1, F3, F4 merged; seams cut in; lanes at target, 8 ready |
| Milestones and owner gates | Lockstep on: every decision compared, all day | planned | Dec 08 | Dec 08 | two hand runs; 26 to 48 of 200 excluded |
| Milestones and owner gates | M1b: all 400 cards of four decks compile | planned | Dec 10 | Dec 10 | 353 of 400; 46 cards blocked by 58 refusal kinds |
| Milestones and owner gates | M1: verdict MET, owner closes issue #1548 | planned | Dec 12 | Dec 12 | verdict NOT MET: 46 cards blocked by 58 refusal kinds; issue #1548 open |
| Milestones and owner gates | M2: four decks agree across engines | planned | Dec 19 | Dec 19 | 0 of 174 compared games identical |
| Milestones and owner gates | M3: rule decks, bots, search and net, a person | planned | Dec 31 | Dec 31 | 0 of 4 parts met; eight decks in the verdict |
| Rules first: ledger and lockstep | Scenario ledger: rules proven by mutants | in work | Nov 29 05:54 | Dec 31 and on | 600 of 3,329 rule ids |
| Rules first: ledger and lockstep | Rule stories: reached rules first | in work | Dec 04 | Dec 31 and on | 91 story issues open, unranked |
| Rules first: ledger and lockstep | Cross-engine state comparison | in work | Nov 29 22:16 | Dec 19 | 0 of 174 compared games identical |
| Rules first: ledger and lockstep | Adapters encode every decision | in work | Dec 04 | Dec 08 | 26 to 48 of 200 games excluded |
| Rules first: ledger and lockstep | Lockstep with the reference engine, standing | in work | Dec 04 | Dec 31 and on | both directions run by hand: the follower reads a leader's answers, so either engine can lead (#1933, #1960); no standing daily run yet |
| Rules first: ledger and lockstep | Each first difference diagnosed by rule | in work | Dec 04 | Dec 19 | 11 difference classes named on Dec 04; the class census is a tool |
| Rules first: ledger and lockstep | One written payment rule, every engine | in work | Dec 04 | Dec 09 | leader, follower and driver write and follow the M record; the probe reads mana-add events, each colour option alone (#1955); offered-source sets report-only (XPAY4, XPAY5); payment class not zero |
| Rules first: ledger and lockstep | Proof strength: red-first, coverage ratchet | in work | Dec 02 02:23 | Dec 12 | red-first in; ratchet report-only |
| Rules correctness | Review rounds of main so far | done | Nov 29 08:00 | Dec 04 20:46 | 206 of 211 bug issues closed |
| Rules correctness | Open findings burned down, engine first | in work | Dec 04 | Dec 08 | 5 bug issues open of 211; one engine (#1994), four server, record or tooling |
| Rules correctness | Shipped limits get their finishing briefs | planned | Dec 04 | Dec 06 | six merged compile-gap pull requests each name a leftover with no brief (#2008, #2026, #2034, #2036, #2039, #2048) |
| Rules correctness | Class guards: a check closes a defect class | planned | Dec 05 | Dec 10 | label, test-data listing and census-data checks in (#2020, #2031); the other classes open |
| Rules correctness | Control returning at turn start (#426) | done | Dec 04 | Dec 04 03:48 | reorder and CR 302.6 scenario merged; #426 closed |
| Rules correctness | Structure owed: link registry, LKI, features | in work | Dec 03 | Dec 12 | facts word, link registry (CORE-2 links, CORE-3 word choice), target look-back end to end (#1896, #1911), shared LKI row in; features word queued |
| Rules correctness | Granted abilities as layer-6 grants (#1587) | in work | Dec 04 | Dec 07 | granted trigger op, a Role's attack trigger and the grant-ability IR variant lowered, refused by name in compile (#2052); activated and mana abilities queued |
| M1: four precon decks, every card real | Verdict and replay tests, lists, substitutes | done | Dec 02 05:54 | Dec 02 20:30 | tests in; games end with substitutes |
| M1: four precon decks, every card real | Card families lowered and compiled so far | done | Dec 02 07:18 | Dec 04 20:46 | 254 to 353 of 400 in two days |
| M1: four precon decks, every card real | Shared pieces: kinds blocking 3 or more cards | in work | Dec 04 | Dec 06 | 353 of 400 compile; 46 cards blocked; 58 refusal kinds, the largest blocking 4 cards |
| M1: four precon decks, every card real | Commanders: four of four compile | done | Dec 04 | Dec 04 20:46 | 4 of 4 |
| M1: four precon decks, every card real | No stall: rollback loop, pool capacity | in work | Dec 04 | Dec 06 | soak loop classes fixed (#1787, #1792); each named capacity stall replayed with the pool that ran out (#2054); a seed that no longer stalls reports drift (#2067) |
| M1: four precon decks, every card real | Long tail: items ranked by cards cleared | in work | Dec 04 | Dec 10 | 46 cards blocked by 58 refusal kinds; the ranked tail lands a lane at a time (M1S-4, M1S-5, M1T-7, M1T-8, M1T-10, M1T-13, M1T-14b) |
| M1: four precon decks, every card real | Link, deck check, seeds end, repeat, replay | planned | Dec 08 | Dec 12 | run on the four committed lists: NOT MET at the link, 46 cards blocked; not on every merge yet |
| Flow: from brief to merge | Built: gate, merge queue, pins, brief queue | done | Nov 29 05:30 | Dec 04 20:46 | one required check, batches, file queue |
| Flow: from brief to merge | Seams 3: cut the shared lines | in work | Dec 04 | Dec 05 | S-a (forward macro, slot codec) and S-c1 (plan codes) in; M1T, M1-IR2 and core-rules seams appended once each (#1893, #1948, #1977); S-b to design |
| Flow: from brief to merge | Pipeline train: 18 held items, 7 solo pull requests | planned | Dec 04 | Dec 05 | gate lanes and cost-dealt shards in (#1854); 0 of 7 batches landed; 18 items held |
| Flow: from brief to merge | Landing by script, no agent per landing | planned | Dec 04 | Dec 05 | finished lanes wait for an agent to land |
| Flow: from brief to merge | One finding, one issue; review before merge | planned | Dec 04 | Dec 06 | 16 grouped issues open; 40 findings unfiled |
| Flow: from brief to merge | M1 count measured on every merge, and gated | planned | Dec 04 | Dec 05 | local script today; GATE5A1 rides batch PIPE-B2 |
| Flow: from brief to merge | Runner floor: never zero runners | planned | Dec 04 | Dec 06 | one 8 hour gap with no runner, Dec 03 |
| Flow: from brief to merge | Pins reach main once per batch | planned | Dec 06 | Dec 09 | one merge in five is a pins pull request (32 of 164 since Dec 04 14:10) |
| Flow: from brief to merge | Coordinator loop as a script | planned | Dec 06 | Dec 10 | ten rungs read by an agent each tick |
| Flow: from brief to merge | Briefs in issues; fleet tools in own repo | planned | Dec 10 | Dec 16 | designed; not started |
| Decks chosen for the rules they exercise | Next decks picked by unproven rules reached | planned | Dec 10 | Dec 12 | 117 lists measured for kinds, not rules |
| Decks chosen for the rules they exercise | Card families the chosen decks need | planned | Dec 12 | Dec 29 and on | 6,897 of 31,593 cards compile |
| Decks chosen for the rules they exercise | Verdict and lockstep on each added deck | planned | Dec 15 | Dec 30 | four of eight decks in the verdict test |
| Decks chosen for the rules they exercise | Lowering families: shapes, sets after a move, cost parts | in work | Dec 04 | Dec 17 | 339, 149 and 130 cards clear alone over 117 lists; a chosen permanent moved (#2057: 219 to 164 shapes) and a permanent moved as a cost (#2060) lower |
| Decks chosen for the rules they exercise | Lowering families: layouts, Prototype first | planned | Dec 17 | Dec 29 | 1,133 pool cards need a layout; none in the four M1 lists |
| Bots, search and nets | Baseline policies and the portable bot view | done | Dec 02 04:59 | Dec 02 15:19 | five baselines, bot view, three adapters |
| Bots, search and nets | Heuristic bots play the real decks | in work | Dec 02 10:16 | Dec 17 | plays substituted lists; real lists wait |
| Bots, search and nets | Default policy port: the in-walk heuristic as hbot | in work | Dec 04 10:43 | Dec 12 | uniform-random baseline proven, keywords and colours on the view, CardFacts and the hbot frame with its land drop in; HB3 to HB9 in, HB10 queued |
| Bots, search and nets | Search S0: tree-simulation bench and counters | in work | Dec 04 | Dec 09 | flat playout planner, the simulation loop and four report-only Commander search-sim rows in; pay plans and the duplicate-rollout and revisit-rate measures in (#1992, #2009, #2021, #2023) |
| Bots, search and nets | Search S1: redeal by known masks, leak test | done | Dec 04 09:31 | Dec 04 10:18 | redeal by known masks with its fairness test in, under its cost bar; paired harness in |
| Bots, search and nets | Search S2: tree core with a heuristic leaf | in work | Dec 04 11:49 | Dec 14 | PUCT tree, edge keys and macro edges in; first tree-against-heuristic A/B report-only; a settled leaf, widening and a transposition table (default off) in (#2061, #2066, #2069); leaf waits on hbot |
| Bots, search and nets | Search S3: first strength gates on M1 decks | planned | Dec 14 | Dec 19 | paired harness has flat and tree arms; strength gates wait on M1 |
| Bots, search and nets | Search S4: held worlds, resume, early stop | in work | Dec 04 | Dec 23 | each world dealt once and copied after (#2046), an exact gap stop (#2037), no repeated (candidate, world) pair (#2013) in; resume left |
| Bots, search and nets | Evaluator interface with a heuristic body | planned | Dec 08 | Dec 12 | stub and header check only |
| Bots, search and nets | Int8 net, SIMD kernels, batch driver | planned | Dec 12 | Dec 22 | eight briefs held |
| Bots, search and nets | First net from heuristic and search games | planned | Dec 17 | Dec 26 | no training data yet |
| Bots, search and nets | Search S5: network leaf and prior | planned | Dec 22 | Dec 29 | waits on S3, nets and a first net |
| Bots, search and nets | Search S6: hosted search seat | in work | Dec 04 | Dec 29 | a search seat in the server with caps, answering through a base policy outside its searched points (#2045); strength gates wait on S3 |
| Bots, search and nets | Search S7: self-play loop and value target | planned | Dec 29 | Dec 31 and on | waits on S5 |
| Bots, search and nets | Observation sinks, lab CLI, decision replay | planned | Dec 12 | Dec 24 | first sink in; three briefs held |
| A person at the table | Server and web client, built early | done | Nov 29 13:00 | Nov 30 21:00 | lobby, tables, bot seats; parked |
| A person at the table | Server and web findings fixed, unparked | planned | Dec 12 | Dec 17 | 13 issues parked; no lane until M1 |
| A person at the table | Reference web client seats a person | planned | Dec 15 | Dec 22 | client served; no real-deck game tried |
| A person at the table | Service phases, spectator, WASM client | in work | Dec 04 | Dec 31 and on | watcher lines and watching tables in (#2035, #2042); finished records carry their source seat, replay checked (#2029); phases and WASM held |
| A person at the table | Everything in: subgames, team variants | planned | Dec 31 | Dec 31 and on | landing plans written; stub only |
| Speed | Bench suite, gate on instruction counts | in work | Nov 29 10:32 | Dec 31 and on | 10,583 instr. per decision |
| Speed | Search-speed levers: listing, fork, chars, start-up | in work | Dec 04 | Dec 08 | fork by use, one-link table, chars scope and tap patches, dirty-reach block read, release index cache in; a size counts over its members (#1889), one reach per batch (#1947); SP4, PERF-RC1 left |
| Speed | Accepted costs paid back | in work | Dec 03 | Dec 12 | paybacks and speed levers merged (#1760, #1774, #1794, #1795, #1888, #1986, #1989); no list of costs |
| Speed | Structural passes from the game profile | planned | Dec 12 | Dec 24 | held behind M1 except paybacks |
| Speed | Incremental legality: reuse a seat's listing | in work | Dec 04 | Dec 10 | payment test narrowed, empty pool shortcut, reuse rate report-only, memo records in; reserved-source walk its own function (#1976); listing memo queued |
| Docs | Site and this roadmap in step with main | in work | Nov 29 03:04 | Dec 31 and on | roadmap and site in step every 6 hours; article 15 (what a search remembers) and 16 (filters) in, with the 32-core scaling page (#1993) |

Measures filled from the data: bench counts at `921ff6e8f4`; ledger and census counts at `56138f5e70` ([manifest](hld/spec/bench-manifest.json)).
<!-- roadmap-table:end -->

</details>

## Where each number comes from

| Number | Source |
|---|---|
| Rule ids homed | [`tools/spike/check.py`](../tools/spike/check.py) over the rule-group docs |
| Rule ids that follow | The scenario ledger, [scenarios](hld/16-scenarios.md): a scenario counts only when a wrong engine fails it |
| Cards that compile | The front-end census test over the pinned parser release, [IR and program](hld/02-ir-program-filters.md) |
| Instructions per decision | [Benchmark results](bench/methods.md#bench-results), the four-seat transition |
| Review findings | [Reports](reports/README.md) |

The rule ids that follow and the compiled count are read from the newest row of
[analytics](analytics.md) (`docs/hld/spec/analytics.json`), never typed.

## Keeping it current

The chart and the table are generated from [`roadmap.json`](roadmap.json) by
[`tools/site/roadmap.py`](../tools/site/roadmap.py). The JSON is the plan: names,
start and end estimates, gates and each row's `done_when`. Progress is not typed
there. A row names what proves it in `links` (issue or pull request numbers, a
milestone, a label, or a branch or title pattern with the number of pull requests
`expect`ed), and the published site reads them from GitHub each time it builds
([`tools/site/roadmap_live.py`](../tools/site/roadmap_live.py)): a row is done when
every linked issue is closed and every linked pull request merged, in work while a
linked pull request is open or merged or an open linked issue is `in-progress`, and
its measure leads with the counts. "We are here" is the newest commit. A row with no
links keeps its written state and shows "not linked" on the site. The committed
chart and table draw the JSON as written; a change to the plan is an edit to the
JSON, a run of the tool, and a commit of all three.
