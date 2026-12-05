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
| Vertical line | We are here: main's newest commit when the site was built |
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
As written in `roadmap.json` (its newest done row ends 2026-12-05 02:21 UTC); the published site draws it at main's newest commit, with every count measured when it builds.

| Area | Workstream | State | Start | End | Measure |
|---|---|---|---|---|---|
| Milestones and owner gates | Flow gate: landing, overlap, issue changes in | planned | Dec 06 | Dec 06 | F1, F3, F4 merged; seams cut in; lanes at target, 8 ready |
| Milestones and owner gates | Lockstep on: every decision compared, all day | planned | Dec 08 | Dec 08 | two hand runs; 26 to 48 of 200 excluded (counted by hand: two cross-engine runs; no standing run publishes a summary) |
| Milestones and owner gates | M1b: all 400 cards of four decks compile | planned | Dec 10 | Dec 10 | measured when the site builds; the four committed lists, measured on main |
| Milestones and owner gates | M1+: five precon lists with no stand-ins, and the whole Foundations set | in work | Dec 16 | Dec 16 | in work: the seam is merged (#2249: stub files for 25 lanes, IR 44, a per-seat this-turn damage tally; every new variant refused by name, no census change per #2249); the permit, dig and repl chunks are running. Start measure: lists compile 96, 98, 61, 97 and 95 of 100 (all five commanders compile; 53 distinct cards blocked, 39 of them in list three); the Foundations set: 325 of 517 cards compile, 192 blocked (measured on main at the M1+ scope, before #2225) (counted by hand: the M1+ scope's start measure on main, before #2225; the M1+ lists are not committed) |
| Milestones and owner gates | M1: verdict MET, owner closes issue #1548 | planned | Dec 12 | Dec 12 | measured when the site builds; the verdict waits on none blocked; issue #1548 |
| Milestones and owner gates | M2: four decks agree across engines | planned | Dec 19 | Dec 19 | 0 of 174 compared games identical (counted by hand: the cross-engine run on main at 605f78fbd; parity.py output is not published) |
| Milestones and owner gates | M3: rule decks, bots, search and net, a person | planned | Dec 31 | Dec 31 | 0 of 4 parts met; eight decks in the verdict (counted by hand: the M3 parts) |
| Rules first: ledger and lockstep | Scenario ledger: rules proven by mutants | in work | Nov 29 05:54 | Dec 31 and on | 600 of 3,329 rule ids |
| Rules first: ledger and lockstep | Rules chunks: lists, scenarios, mutants | in work | Dec 04 | Dec 08 | R0 list classes and 31 mutant rows (#2158, #2164: 146 ids n/a); R2, CR 100-399, 10 ids follow (#2178); oracle faces, the seam for proofs on real cards (#2185); R6, 12 compile-time ids proven on real cards with compile-toggle mutants (#2193); CR 400-616, 15 ids (#2180); CR 700-905, 707.4 and 903.4a (#2200; 708.10 cited, stays partial); engine points checked in the gate and in the release binary (#2215, #2222), two more landed fixes guarded by registered mutants (#2223: 903.9a, 122.1j); CORE-5: a new keyword counter restamps the old ones and regeneration is a destruction replacement, both proven by scenario and mutant (#2230, CR 613.7c, 614.8) |
| Rules first: ledger and lockstep | Rule stories: reached rules first | in work | Dec 04 | Dec 31 and on | story issues, unranked |
| Rules first: ledger and lockstep | Cross-engine state comparison | in work | Nov 29 22:16 | Dec 19 | 0 of 174 compared games identical (earlier run); on main at 605f78fbd, four substituted decks, forced canonical minimum payment, 1000 seeds: 191 of 1000 identical under the canon-fixed policy (171 of 1000 before the XE-M2, XE-A3 and XE-A4 work), 15 of 1000 under canon-heuristic, 3 of 1000 under canon-random; 0 excluded, 0 stalls (a hand run, not standing) (counted by hand: the cross-engine run on main at 605f78fbd; parity.py output is not published) |
| Rules first: ledger and lockstep | Adapters encode every decision | in work | Dec 04 | Dec 08 | 26 to 48 of 200 games excluded earlier; in the 1000-seed run at 605f78fbd no game is excluded, and gaussian reports 0, 5 and 3 unencodable decisions (fixed, heuristic, random), all after the game's first difference; the canonical mana plan reads a proved two-unit arm (#2210), unless-you-pay is posed as UNLESS (#2213), combat damage as DIVISION (#2218), trample over planeswalkers asks the excess split (#2229, CR 702.19c); the blocker walk offers BLOCK on a menace attacker only while a second blocker is possible (#2246, CR 702.111b); a divided spell's later target lists leave out earlier picks (#2233, CR 115.3) (counted by hand: the cross-engine run on main at 605f78fbd; parity.py output is not published) |
| Rules first: ledger and lockstep | Lockstep with the reference engine, standing | in work | Dec 04 | Dec 31 and on | both directions run by hand: the follower reads a leader's answers, so either engine can lead (#1933, #1960); no standing daily run yet; the standing gorge driver and the ARRANGE and DIVISION decision kinds in (#2100) |
| Rules first: ledger and lockstep | Each first difference diagnosed by rule | in work | Dec 04 | Dec 19 | 11 difference classes named on Dec 04; the class census is a tool |
| Rules first: ledger and lockstep | One written payment rule, every engine | in work | Dec 04 | Dec 09 | leader, follower and driver write and follow the M record; the probe reads mana-add events, each colour option alone (#1955); offered-source sets report-only (XPAY4, XPAY5); payment class not zero; the canonical mana plan reads a proved two-unit arm (#2210), an unless-you-pay election is marked and posed as UNLESS (#2213), combat damage is posed as DIVISION (#2218); a must payment gets its cost entry (#2228, CR 118.12); a source with five two-of-one-colour alternatives counts as two units of any one colour it picks (#2247, CR 605.3a) |
| Rules first: ledger and lockstep | Proof strength: red-first, coverage ratchet | in work | Dec 02 02:23 | Dec 12 | red-first in; ratchet report-only |
| Rules correctness | Review rounds of main so far | done | Nov 29 08:00 | Dec 05 02:21 | 218 of 229 bug issues closed |
| Rules correctness | Open findings burned down, engine first | in work | Dec 04 | Dec 08 | #2156 half fixed in #2212 (the replacement index hears a shield or finality counter put on after the last build); the engine review of Dec 04 (#2155) and two rounds of slop fixes (#2173, #2188) merged; open: #2146, #2149, #2152, #2156, #2161 (engine and view), #1994, #2192, four server, record or tooling |
| Rules correctness | Shipped limits get their finishing briefs | planned | Dec 04 | Dec 06 | six merged compile-gap pull requests each name a leftover with no brief (#2008, #2026, #2034, #2036, #2039, #2048) |
| Rules correctness | Class guards: a check closes a defect class | planned | Dec 05 | Dec 10 | label, test-data listing and census-data checks in (#2020, #2031); the other classes open |
| Rules correctness | Control returning at turn start (#426) | done | Dec 04 | Dec 04 03:48 | reorder and CR 302.6 scenario merged; #426 closed |
| Rules correctness | Structure owed: link registry, LKI, features | in work | Dec 03 | Dec 12 | facts word, link registry (CORE-2 links, CORE-3 word choice), target look-back end to end (#1896, #1911), shared LKI row in; features word queued; once-each-turn is a trigger condition (#2157, IR 36); a spell you cast that is countered triggers wherever it goes, with a look-back at the stack (#2238, CR 603.10e; "this spell is countered" still refuses) |
| Rules correctness | Granted abilities as layer-6 grants (#1587) | in work | Dec 04 | Dec 07 | granted trigger op, a Role's attack trigger and the grant-ability IR variant lowered, refused by name in compile (#2052); activated and mana abilities queued |
| Rules correctness | Partial rows burned down by chunk | in work | Dec 04 | Dec 10 | chunks 1, 8, 9, 12a, 12b, 13a and 13b, and PB-2, PB-3a, PB-4b in (#2059, #2075, #2079, #2081 to #2085, #2091, #2096, #2064, #2090, #2070); acts, casting, copies, layers and triggers chunks queued |
| Rules correctness | Can't be regenerated: the clause kept through lowering | in work | Dec 04 | Dec 06 | the seam Effect::DestroyNoRegen in (#2175); Destroy carries the clause to DESTROY_NO_REGEN and no shield applies (#2182, CR 701.19c); the other effects (#2146) open |
| M1: four precon decks, every card real | Verdict and replay tests, lists, substitutes | done | Dec 02 05:54 | Dec 02 20:30 | tests in; games end with substitutes |
| M1: four precon decks, every card real | Card families lowered and compiled so far | done | Dec 02 07:18 | Dec 05 02:21 | 254 to 386 of 400 in three days |
| M1: four precon decks, every card real | Shared pieces: kinds blocking 3 or more cards | in work | Dec 04 | Dec 06 | measured when the site builds; M1Z census fixes (#2095), the activation condition (#2087), a this-way, performed-amount and devotion chunk (#2144), and the m1-d chunk (#2196: player rules, damage-history filter, host-monarch static, tap any number, objects after a move, sacrifice N, blocker maximum) in |
| M1: four precon decks, every card real | Commanders: four of four compile | done | Dec 04 | Dec 05 02:21 | 4 of 4 |
| M1: four precon decks, every card real | No stall: rollback loop, pool capacity | in work | Dec 04 | Dec 06 | soak loop classes fixed (#1787, #1792); each named capacity stall replays from a state blob cut one decision before it, so a card change elsewhere in the four lists cannot move the gate (#2086, #2186); a seed that no longer stalls reports drift (#2067) |
| M1: four precon decks, every card real | Long tail: items ranked by cards cleared | in work | Dec 04 | Dec 10 | measured when the site builds; landed: M1Z-1, M1Z-2 (#2095), the m1 chunk (#2144), chunk CG (#2167), the m1-d chunk (#2196, +17 cards), the combat chunk (#2206, +1) and counted attack declarations (#2219, +1; CR 508.3d) |
| M1: four precon decks, every card real | Link, deck check, seeds end, repeat, replay | planned | Dec 08 | Dec 12 | measured when the site builds; run on the four committed lists by hand; not on every merge yet |
| Flow: from brief to merge | Built: gate, merge queue, pins, brief queue | done | Nov 29 05:30 | Dec 05 02:21 | one required check, batches, file queue |
| Flow: from brief to merge | Seams 3: cut the shared lines | in work | Dec 04 | Dec 05 | S-a, S-c1 and the M1T, M1-IR2 and M1Z seams in (#1893, #1948, #1977, #2094); one wave seam per wave: IR 35 (#2136: Saga, split, double-faced, Rooms, bands, Prepare, Mutate, unearth, kicked-only target), 36 (#2157), then 37 to 39 (#2166, #2170, #2175), every new variant refused by name; IR 40 with the M1 combat seam (#2201: ReselectAttack, event kind 94, RESELECT, `Cond::DuringStep`, a declared-defender facts field), 41 (#2211: `TriggerEvent::AttacksWith`) 42 (#2221: `Casting::KickerCost`) and 43 (#2238: `TriggerEvent::Countered`) and 44 (#2249: the M1+ seam, lane stub files and appended variants refused by name), live; S-b to design |
| Flow: from brief to merge | Pipeline train: 18 held items, 7 solo pull requests | planned | Dec 04 | Dec 05 | gate lanes and cost-dealt shards in (#1854); 0 of 7 batches landed; 18 items held (counted by hand: the batch plan) |
| Flow: from brief to merge | Landing by script, no agent per landing | in work | Dec 04 | Dec 05 | a scripted lander finishes green lanes with no agent and no longer arms auto-merge; a freshness-gated sweeper merges; an agent is called only for a conflict or a red check |
| Flow: from brief to merge | One finding, one issue; review before merge | planned | Dec 04 | Dec 06 | 16 grouped issues open; 40 findings unfiled |
| Flow: from brief to merge | M1 count measured on every merge, and gated | planned | Dec 04 | Dec 05 | measured when the site builds; the site measures each list's compiled and blocked counts on every publish (the M1 rows); no gate yet |
| Flow: from brief to merge | Runner floor: never zero runners | planned | Dec 04 | Dec 06 | one 8 hour gap with no runner, Dec 03 |
| Flow: from brief to merge | Pins reach main once per batch | planned | Dec 06 | Dec 09 | one merge in five is a pins pull request (32 of 164 since Dec 04 14:10) (counted by hand: merges on Dec 05) |
| Flow: from brief to merge | Coordinator loop as a script | planned | Dec 06 | Dec 10 | ten rungs read by an agent each tick |
| Flow: from brief to merge | Briefs in issues; fleet tools in own repo | planned | Dec 10 | Dec 16 | designed; not started |
| Decks chosen for the rules they exercise | Next decks picked by unproven rules reached | planned | Dec 10 | Dec 12 | 117 lists measured for kinds, not rules |
| Decks chosen for the rules they exercise | Card families the chosen decks need | planned | Dec 12 | Dec 29 and on | 6,897 of 31,593 cards compile |
| Decks chosen for the rules they exercise | Verdict and lockstep on each added deck | planned | Dec 15 | Dec 30 | four of eight decks in the verdict test |
| Decks chosen for the rules they exercise | Lowering families: shapes, sets after a move, cost parts | in work | Dec 04 | Dec 17 | 339, 149 and 130 cards clear alone over 117 lists; a chosen permanent moved (#2057) and one moved as a cost (#2060) lower; kicker cost branches lower onto the kicked-only slot (#2177); a choice from hand onto the battlefield (+42, #2080); static amounts, discard legs and proliferate (#2167); granted-ability lowering queued |
| Decks chosen for the rules they exercise | Filters: record core, gates, scopes, consumers | in work | Dec 04 | Dec 12 | needs word, combined patches, subtype sets, operand slots and one prepared context per scan (+25 compiled, #2168); StaticCond::ControlsWhere seam (#2166); consumers in: X in target filters with castability, computed reads at target and block sites, routine operands from registers, another target (#2194); gates and scopes queued |
| Decks chosen for the rules they exercise | Lowering families: layouts, Prototype first | in work | Dec 04 | Dec 29 | 1,133 pool cards need a layout; none in the four M1 lists; the engine for adventure and split (#2138), a resolving cast that chooses a face (#2165), the wave seam variants (#2136) and the Layouts II Program surface (CR 715, 703.4f, 704.5s, 702.155; #2190) and transform and modal double-faced cards, both faces, colour indicators and real-card faces (+85 compiled; #2208) in; adventure, split, fuse and aftermath cards lower, compile and play (+110 compiled; Omen and Room refused by name; #2225, CR 716, 709.4, 702.102, 702.127); rooms, day and night, mutate, prepare and bands chunks queued |
| Decks chosen for the rules they exercise | Sagas: lore counters and chapters | done | Dec 04 | Dec 05 02:06 | lore counters, chapter abilities, final-chapter sacrifice and read ahead; Saga cards lower and compile (+26, #2190); read ahead asks the number before replacements modify it, and counter replacements see an entering permanent's controller (#2231, CR 702.155b, 614.12) |
| Bots, search and nets | Baseline policies and the portable bot view | done | Dec 02 04:59 | Dec 02 15:19 | five baselines, bot view, three adapters |
| Bots, search and nets | Heuristic bots play the real decks | in work | Dec 02 10:16 | Dec 17 | plays substituted lists; real lists wait |
| Bots, search and nets | Default policy port: the in-walk heuristic as hbot | in work | Dec 04 10:43 | Dec 12 | uniform-random baseline proven, keywords and colours on the view, CardFacts and the hbot frame with its land drop in; the search seat can follow hbot's card facts as the walk (#2245); HB3 to HB9 in, HB10 queued |
| Bots, search and nets | Search S0: tree-simulation bench and counters | in work | Dec 04 | Dec 09 | flat playout planner, the simulation loop and four report-only Commander search-sim rows in; pay plans and the duplicate-rollout and revisit-rate measures in (#1992, #2009, #2021, #2023); the simulation loop is its own module (#2102), a `search-tree-tt` arm in the pair example (#2093) and a transposition-rate example (#2071), report-only; `search_tree_cmdr_s100_skip` and `_opp0` bench rows (#2204) |
| Bots, search and nets | Search S1: redeal by known masks, leak test | done | Dec 04 09:31 | Dec 04 10:18 | redeal by known masks with its fairness test in, under its cost bar; paired harness in |
| Bots, search and nets | Search S2: tree core with a heuristic leaf | in work | Dec 04 11:49 | Dec 14 | PUCT tree, edge keys and macro edges in; first tree-against-heuristic A/B report-only; a settled leaf, widening and a transposition table (default off) in (#2061, #2066, #2069); leaf waits on hbot; a cast's payment plans as macro edges behind `Config.payment_plans` (#2135, #2137, #2197); objects with the same card and different public state are different edges (#2078); opponent narrowing, skip-pass and pair-arm knob suffixes in (#2191); the seat plays the payment plan it chose and a played-card leaf arm is in, default-off (#2245, no default moved) |
| Bots, search and nets | Search S3: first strength gates on M1 decks | planned | Dec 14 | Dec 19 | paired harness has flat and tree arms; strength gates wait on M1 |
| Bots, search and nets | Search S4: held worlds, resume, early stop | in work | Dec 04 | Dec 23 | each world dealt once and copied after (#2046), an exact gap stop (#2037), no repeated (candidate, world) pair (#2013) in; a redeal moves hidden rows with their cards, first pull per world -90% and world plus pull -49% Ir, exact (per #2243, measured at f35ee33fc5); resume left |
| Bots, search and nets | Evaluator interface with a heuristic body | planned | Dec 08 | Dec 12 | stub and header check only |
| Bots, search and nets | Int8 net, SIMD kernels, batch driver | planned | Dec 12 | Dec 22 | eight briefs held |
| Bots, search and nets | First net from heuristic and search games | planned | Dec 17 | Dec 26 | no training data yet |
| Bots, search and nets | Search S5: network leaf and prior | planned | Dec 22 | Dec 29 | waits on S3, nets and a first net |
| Bots, search and nets | Search S6: hosted search seat | in work | Dec 04 | Dec 29 | a search seat in the server with caps, answering through a base policy outside its searched points (#2045); strength gates wait on S3 |
| Bots, search and nets | Search S7: self-play loop and value target | planned | Dec 29 | Dec 31 and on | waits on S5 |
| Bots, search and nets | Observation sinks, lab CLI, decision replay | planned | Dec 12 | Dec 24 | first sink in; three briefs held |
| A person at the table | Server and web client, built early | done | Nov 29 13:00 | Nov 30 21:00 | lobby, tables, bot seats; parked |
| A person at the table | Server and web findings fixed, unparked | planned | Dec 12 | Dec 17 | parked; no lane until M1 |
| A person at the table | Reference web client seats a person | planned | Dec 15 | Dec 22 | client served; no real-deck game tried |
| A person at the table | Service phases, spectator, WASM client | in work | Dec 04 | Dec 31 and on | watcher lines and watching tables in (#2035, #2042); finished records carry their source seat, replay checked (#2029); phases and WASM held |
| A person at the table | Everything in: subgames, team variants | planned | Dec 31 | Dec 31 and on | landing plans written; stub only |
| Speed | Bench suite, gate on instruction counts | in work | Nov 29 10:32 | Dec 31 and on | 10,583 instr. per decision |
| Speed | Search-speed levers: listing, fork, chars, start-up | in work | Dec 04 | Dec 08 | fork by use, one-link table, chars scope and tap patches, dirty-reach block read, release index cache in; a size counts over its members (#1889), one reach per batch (#1947); SP4, PERF-RC1 left; fork copies only the used part of the derived regions and a seat view builds its offset table lazily (#2143), control events fold the frame kinds over a region view the compiler can drop (#2183); the #2184 per-decision target of 2.1x: hot event folds and the step loop (#2217), a cast listing that tests the pay before the target search (#2216), derived views that skip unchanged entries and seat-only markings (#2220); the replacement index stays quiet for a counter event that changes no source entry (#2237) |
| Speed | Accepted costs paid back | in work | Dec 03 | Dec 12 | paybacks and speed levers merged (#1760, #1774, #1794, #1795, #1888, #1986, #1989); no list of costs |
| Speed | Structural passes from the game profile | planned | Dec 12 | Dec 24 | held behind M1 except paybacks |
| Speed | Incremental legality: reuse a seat's listing | in work | Dec 04 | Dec 10 | payment test narrowed, empty pool shortcut, reuse rate report-only, memo records in; reserved-source walk its own function (#1976); a second copy whose targets are all seats reuses the first copy's target answer (#2203); listing memo queued; an activation is announced only when payable (#2074); the listing memo chunk queued (IL9 to IL11); the incremental listing, a list plus a delta per change, is a proposal in review (#2234, #2240), not built |
| Docs | Site and this roadmap in step with main | in work | Nov 29 03:04 | Dec 31 and on | roadmap and site in step every 6 hours; articles 15 and 16 in, then six more (search knobs, card layouts, engine interfaces, layers, filter lowering, turn history), tall and repeated figures cut and flowcharts dropped (#2097, #2141, #2151); the waves part has one Dependencies between waves graph (#2232); the cheaper-decisions article is in (#2239); the pipeline lane list takes seat branch prefixes chunk/, xe/ and bug/ into the cr lane (#2241) |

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
[analytics](analytics.md) (`docs/hld/spec/analytics.json`), never typed. So are the
M1 counts (the four committed lists, counted when the site builds) and the issue
counts (bugs, stories, a milestone's issues, read from GitHub).

## Keeping it current

The chart and the table are generated from [`roadmap.json`](roadmap.json) by
[`tools/site/roadmap.py`](../tools/site/roadmap.py). The JSON is the plan: names,
start and end estimates, gates, each row's `done_when` and the judgement text of its
measure. Nothing in it is edited to keep up with merges:

- **Counts** come from a row's `from`, a template over named sources
  ([`tools/site/roadmap_sources.py`](../tools/site/roadmap_sources.py)), e.g.
  `{m1.compiled:,} of {m1.cards:,} compile`. A count typed into a row that is not done
  fails `roadmap.py --check`, unless the row names where it was counted by hand in
  `measure_source`; the table shows that source beside it.
- **State and judgement text** move with merged pull requests that name the row: a
  label `roadmap:<ROW-ID>` (the row is in work) or `roadmap:<ROW-ID>:done`, or a line
  `Roadmap: <ROW-ID> done` (or `active`, `planned`) in the body, with an optional
  `: <text>` that replaces the row's text. Only pull requests merged after the row last
  changed in the JSON count.
- **Links**: a row names what proves it in `links` (issue or pull request numbers, a
  milestone, a label, or a branch or title pattern with the number of pull requests
  `expect`ed). A row is done when every linked issue is closed and every linked pull
  request merged, in work while a linked pull request is open or merged or an open
  linked issue is `in-progress`, and its measure leads with the counts. A row with no
  links keeps its state and shows "not linked" on the site.
- **We are here** is main's newest commit.

The published site does all of this each time it builds
([`tools/site/roadmap_live.py`](../tools/site/roadmap_live.py), the pages workflow:
on every push to main and hourly) and publishes the result beside the page as
`roadmap-live.json`, with the commit it was built at. The committed chart and table
draw the JSON as written, with counts from the committed analytics row only; a change
to the plan is an edit to the JSON, a run of the tool, and a commit of all three.
