# Analytics: the build's measures over time

What gaussian measures on every merge to main, and how each measure moved. The target is
rule coverage: the [CR ledger](hld/16-scenarios.md) leads, and card counts measure reach. The
data is [`analytics.json`](hld/spec/analytics.json), one row per commit; the design is
[analytics](hld/19-analytics.md).

Latest row: commit `88d6387`, 2026-11-30 01:47; 152 rows of history since `23ab2a7`.


<div class="stats cols3"><a class="stat" href="#rule-ledger"><span class="stat-q">Rule ids that follow</span><span class="stat-v">209</span><span class="stat-u">of 3,329 rule ids</span><span class="stat-c">unchanged since <code>b8f12d7</code></span></a><a class="stat" href="#rule-ledger"><span class="stat-q">Scenarios</span><span class="stat-v">172</span><span class="stat-u">and 176 mutants</span><span class="stat-c">unchanged since <code>b8f12d7</code>; mutants unchanged</span></a><a class="stat" href="#card-reach"><span class="stat-q">Pool cards that lower</span><span class="stat-v">5,170</span><span class="stat-u">of 31,593 pool cards</span><span class="stat-c">unchanged since <code>b8f12d7</code></span></a><a class="stat" href="#card-reach"><span class="stat-q">Pool cards that compile</span><span class="stat-v">4,791</span><span class="stat-u">of the cards that lower</span><span class="stat-c">unchanged since <code>b8f12d7</code></span></a><a class="stat" href="#bench"><span class="stat-q">Instructions per decision</span><span class="stat-v">10,428</span><span class="stat-u">four seats, bench baseline</span><span class="stat-c">unchanged since <code>b8f12d7</code></span></a><a class="stat" href="#reviews"><span class="stat-q">Review reports</span><span class="stat-v">23</span><span class="stat-u">133 blockers filed</span><span class="stat-c">unchanged since <code>b8f12d7</code>; blockers unchanged</span></a></div>

<details>
<summary>Full numbers: every measure: 9 rows</summary>

| Measure | Now | First row | Source |
|---|---|---|---|
| Rule ids that follow | 209 of 3,329 | n/a | `gx-ledger` |
| Rule ids partial, not-impl | 0, 2,571 | n/a, n/a | `gx-ledger` |
| Rule ids n/a, deferred | 218, 331 | n/a, n/a | `gx-ledger` |
| Multiplayer ids still needing a four-seat pass | 221 | n/a | `gx-ledger` |
| Scenarios, mutants | 172, 176 | 0, n/a | `scenarios/`, mutation catalogue |
| Pool cards that lower | 5,170 of 31,593 | n/a | census run |
| Pool cards that compile | 4,791 | n/a | census run |
| Instructions per decision, four seats | 10,428 | n/a | bench baseline |
| Review reports, blockers filed | 23, 133 | 0, 0 | `docs/reports/` |

</details>

## Rule ledger

A rule id follows only when a passing scenario cites it and a deliberately wrong engine fails
that scenario ([16](hld/16-scenarios.md)). The line is the history; the table splits today's
row by CR section.

![CR ledger: rule ids that follow](img/analytics-ledger.svg)

<details>
<summary>Full numbers: rule ids by CR section: 9 rows</summary>

| Section | follows | partial | not-impl | n/a | deferred |
|---|---|---|---|---|---|
| 1xx Game concepts | 42 | 0 | 411 | 34 | 43 |
| 2xx Parts of a card | 1 | 0 | 94 | 38 | 1 |
| 3xx Card types | 5 | 0 | 154 | 20 | 1 |
| 4xx Zones | 2 | 0 | 68 | 11 | 6 |
| 5xx Turn structure | 26 | 0 | 121 | 15 | 3 |
| 6xx Spells, abilities, effects | 51 | 0 | 258 | 26 | 0 |
| 7xx Additional rules | 67 | 0 | 1,408 | 63 | 39 |
| 8xx Multiplayer | 6 | 0 | 28 | 4 | 145 |
| 9xx Casual variants | 9 | 0 | 29 | 7 | 93 |

</details>

## Card reach

Every card comes from [oracle-grammar](hld/02-ir-program-filters.md), which parses Oracle text
into a tree of typed nodes; no card is written by hand. A node's type is its *kind*:
`Instruction::If` is an "if" in the rules text. A card plays only when every kind it uses
passes two steps.

| Step | Cards | Of the release | A card stops here when |
|---|---:|---:|---|
| In the card release | 31,593 | 100% | |
| Lowered by the front end | 5,170 | 16.4% | it uses a kind the front end does not lower yet |
| Compiled for the engine | 4,791 | 15.2% | it lowers, but needs something the engine lacks (the `engine:` rows below) |

**The gap is 26,802 cards (84.8% of the release).** 26,423 of them stop at the first step: the front end refuses a whole card at the
first kind it cannot lower, because a card that plays in part plays wrong without saying so.
The gap is kinds not built yet. It is not a parsing fault: the grammar already reads these cards.

How to read the tables:

- **Top refusing kinds** counts a blocked card under every kind it lacks, so the rows overlap
  and add up to more than the release. Lowering the first row frees far fewer cards than its
  count, because most of those cards lack other kinds too.
- **Cards one gap unlocks** counts the cards where that kind is the only one missing: what one
  change frees by itself.
- One change usually delivers several kinds together ("if", its comparison and "you may"),
  so cards lacking two or three related kinds are freed in one step.

![Card census: pool cards that lower and compile](img/analytics-census.svg)

<details>
<summary>Top refusing kinds, cards each refuses: 10 rows</summary>

| Kind | In rules text | Cards |
|---|---|---|
| `Instruction::If` | "if ..., do this": a conditional instruction | 3,268 |
| `Condition::Compare` | a test on a number: "3 or less", "two or more" | 2,319 |
| `Count::UpTo` | "up to N" targets or choices | 2,307 |
| `ObjectSet::Selected` | "the chosen cards": what an earlier instruction picked | 2,240 |
| `Operation::ModifyEvent` | changing an event as it happens: "enters with a counter" | 2,146 |
| `Change::Rule` | a rule a static ability changes: "can't block" | 2,100 |
| `Instruction::Optional` | "you may" | 1,993 |
| `Ability::Replacement` | "if ... would ..., instead": a replacement ability | 1,891 |
| `MovementDestination::Battlefield` | "put ... onto the battlefield" | 1,781 |
| `Operation::Keyword` |  | 1,708 |

</details>

<details>
<summary>Cards one gap unlocks (sole refusing kind): 10 rows</summary>

| Kind | Cards |
|---|---|
| `Layout::transform` | 388 |
| `Layout::saga` | 194 |
| `Instruction::Optional` | 167 |
| `Operation::Discard` | 157 |
| `Layout::adventure` | 151 |
| `Count::UpTo` | 138 |
| `ManaSymbol::Hybrid` | 137 |
| `Operation::Scry` | 130 |
| `Layout::split` | 123 |
| `Operation::CreateRegenerationShields` | 118 |

</details>

<details>
<summary>Compile and engine refusals of lowered cards: 10 rows</summary>

| Kind | Cards |
|---|---|
| `engine:mechanic Morph` | 153 |
| `engine:mechanic Kicker` | 126 |
| `engine:static filter subtype` | 118 |
| `engine:mechanic Convoke` | 109 |
| `engine:mechanic Affinity` | 80 |
| `engine:mechanic Suspend` | 70 |
| `engine:mechanic Station` | 66 |
| `engine:mechanic CumulativeUpkeep` | 64 |
| `engine:mechanic Unearth` | 59 |
| `engine:mechanic Madness` | 57 |

</details>

### Every reason a card does not compile

Each reason with the step that refuses it and what it is in rules text where that is known.
*Cards* is the cards it refuses (a card lacking several kinds is counted under each); *Only
gap* is the cards on which it is the only one missing. The list holds kind names only; the
cards themselves are in the card release, not in this repository.

<details>
<summary>Every reason, Front end: kinds it does not lower yet: 2457 rows</summary>

| Kind | In rules text | Cards | Only gap |
|---|---|---|---|
| <code>Instruction::<wbr>If</code> | "if ..., do this": a conditional instruction | 3,268 |  |
| <code>Condition::<wbr>Compare</code> | a test on a number: "3 or less", "two or more" | 2,319 | 52 |
| <code>Count::<wbr>Up<wbr>To</code> | "up to N" targets or choices | 2,307 | 138 |
| <code>Object<wbr>Set::<wbr>Selected</code> | "the chosen cards": what an earlier instruction picked | 2,240 |  |
| <code>Operation::<wbr>Modify<wbr>Event</code> | changing an event as it happens: "enters with a counter" | 2,146 |  |
| <code>Change::<wbr>Rule</code> | a rule a static ability changes: "can't block" | 2,100 |  |
| <code>Instruction::<wbr>Optional</code> | "you may" | 1,993 | 167 |
| <code>Ability::<wbr>Replacement</code> | "if ... would ..., instead": a replacement ability | 1,891 |  |
| <code>Movement<wbr>Destination::<wbr>Battlefield</code> | "put ... onto the battlefield" | 1,781 |  |
| <code>Operation::<wbr>Keyword</code> |  | 1,708 |  |
| <code>Operation::<wbr>Pay<wbr>Cost</code> |  | 1,632 |  |
| <code>Condition::<wbr>Payment<wbr>Chosen</code> |  | 1,532 |  |
| <code>Damage<wbr>Grouping::<wbr>Source<wbr>Recipient</code> |  | 1,524 |  |
| <code>Replacement<wbr>Event::<wbr>Enter</code> |  | 1,522 |  |
| <code>Entry<wbr>Controller::<wbr>Player</code> |  | 1,517 |  |
| <code>Condition::<wbr>Object<wbr>Matches</code> |  | 1,453 | 13 |
| <code>Replacement<wbr>Active::<wbr>Source<wbr>Entering</code> |  | 1,451 |  |
| <code>Operation::<wbr>Choose<wbr>Objects</code> |  | 1,419 |  |
| <code>Count::<wbr>As<wbr>Many<wbr>As<wbr>Can</code> |  | 1,371 |  |
| <code>Information::<wbr>Current<wbr>Or<wbr>Last<wbr>Known</code> |  | 1,332 |  |
| <code>Object<wbr>Set::<wbr>Transition</code> |  | 1,322 |  |
| <code>Effect<wbr>Subjects::<wbr>Players</code> |  | 1,307 |  |
| <code>Change::<wbr>Player<wbr>Rule</code> |  | 1,305 |  |
| <code>Object<wbr>Phase::<wbr>After</code> |  | 1,280 |  |
| <code>Object<wbr>Set::<wbr>In<wbr>Zone</code> |  | 1,259 |  |
| <code>Event<wbr>Spec::<wbr>Damage</code> |  | 1,239 |  |
| <code>Rule<wbr>Change::<wbr>Prohibit</code> |  | 1,238 |  |
| <code>Effect<wbr>Evaluation::<wbr>Live<wbr>Objects</code> |  | 1,209 |  |
| <code>Operation::<wbr>Shuffle</code> |  | 1,133 | 3 |
| <code>Counter<wbr>Kind::<wbr>Named</code> |  | 1,130 |  |
| <code>Object<wbr>Ref::<wbr>Event<wbr>Subject</code> |  | 1,128 | 53 |
| <code>Sequence<wbr>End::<wbr>Top</code> |  | 1,126 |  |
| <code>Ability::<wbr>Conditional</code> |  | 1,088 |  |
| <code>Ability::<wbr>Scoped</code> |  | 1,088 | 52 |
| <code>Object<wbr>Set::<wbr>Take</code> |  | 1,081 |  |
| <code>Damage<wbr>Subject::<wbr>Source</code> |  | 1,046 |  |
| <code>Damage<wbr>Recipients::<wbr>Players</code> |  | 1,043 |  |
| <code>Operation::<wbr>Search</code> |  | 1,039 |  |
| <code>Operation::<wbr>Reveal</code> |  | 1,017 | 3 |
| <code>Damage<wbr>Kind::<wbr>Combat</code> |  | 993 |  |
| <code>Expr::<wbr>Object<wbr>Property</code> |  | 991 |  |
| <code>Ability::<wbr>Casting</code> |  | 990 |  |
| <code>Object<wbr>Phase::<wbr>Before</code> |  | 955 |  |
| <code>Condition::<wbr>Not</code> |  | 944 |  |
| <code>Change::<wbr>Grant<wbr>Ability</code> |  | 937 | 110 |
| <code>Expr::<wbr>Event<wbr>History</code> |  | 924 |  |
| <code>Object<wbr>Set::<wbr>Matching</code> |  | 920 |  |
| <code>History<wbr>Window::<wbr>This<wbr>Turn</code> |  | 890 |  |
| <code>Operation::<wbr>Sacrifice</code> |  | 874 | 19 |
| <code>Object<wbr>Set::<wbr>Observed</code> |  | 870 |  |
| <code>Player<wbr>Ref::<wbr>Bound</code> |  | 853 |  |
| <code>History<wbr>Measure::<wbr>Occurrences</code> |  | 839 |  |
| <code>Event<wbr>Spec::<wbr>Any<wbr>Of</code> |  | 822 | 112 |
| <code>Damage<wbr>Subject::<wbr>Recipient</code> |  | 815 |  |
| <code>Mode<wbr>Acceptance::<wbr>Required</code> |  | 781 |  |
| <code>Mode<wbr>Target<wbr>Policy::<wbr>May<wbr>Share</code> |  | 775 |  |
| <code>Object<wbr>Filter::<wbr>State</code> |  | 771 |  |
| <code>Operation::<wbr>Discard</code> |  | 767 | 157 |
| <code>Damage<wbr>Kind::<wbr>Any</code> |  | 761 |  |
| <code>Condition::<wbr>Controls</code> |  | 760 | 54 |
| <code>Mode<wbr>Availability::<wbr>Any</code> |  | 760 |  |
| <code>Mode<wbr>Repetition::<wbr>Once<wbr>Each</code> |  | 760 |  |
| <code>Mode<wbr>Mechanism::<wbr>Announced</code> |  | 748 |  |
| <code>Mode<wbr>Chooser::<wbr>Controller</code> |  | 746 |  |
| <code>Mode<wbr>Picking::<wbr>Player<wbr>Choice</code> |  | 746 |  |
| <code>Event<wbr>Change::<wbr>Set<wbr>Tapped</code> |  | 732 |  |
| <code>Object<wbr>Kind::<wbr>Spell</code> |  | 689 | 3 |
| <code>Mana<wbr>Symbol::<wbr>Hybrid</code> |  | 676 | 137 |
| <code>Object<wbr>Ref::<wbr>Result</code> |  | 672 |  |
| <code>Player<wbr>Ref::<wbr>Event<wbr>Subject</code> |  | 665 | 42 |
| <code>Change::<wbr>Set<wbr>Base<wbr>Power<wbr>Toughness</code> |  | 612 | 16 |
| <code>Object<wbr>Ref::<wbr>Query</code> |  | 607 |  |
| <code>Count::<wbr>Any<wbr>Number</code> |  | 601 | 10 |
| <code>Object<wbr>Set::<wbr>Union</code> |  | 597 | 3 |
| <code>Cost<wbr>Part::<wbr>Move</code> |  | 584 | 45 |
| <code>Change<wbr>Mode::<wbr>Set</code> |  | 562 |  |
| <code>Object<wbr>Action::<wbr>Be<wbr>Blocked</code> |  | 559 |  |
| <code>Replacement<wbr>Event::<wbr>Damage</code> |  | 549 |  |
| <code>Operation::<wbr>Choose<wbr>Value</code> |  | 533 |  |
| <code>Event<wbr>Change::<wbr>Add<wbr>Counters</code> |  | 532 |  |
| <code>Player<wbr>Rule::<wbr>Play<wbr>Permission</code> |  | 527 |  |
| <code>Choice<wbr>Count::<wbr>Exactly</code> |  | 526 |  |
| <code>Object<wbr>Action::<wbr>Block</code> |  | 520 |  |
| <code>Expr::<wbr>Multiply</code> |  | 512 | 85 |
| <code>Operation::<wbr>Create<wbr>Delayed<wbr>Trigger</code> |  | 511 |  |
| <code>Change::<wbr>Creature<wbr>Types</code> |  | 507 |  |
| <code>Change::<wbr>Add<wbr>Card<wbr>Type</code> |  | 505 | 9 |
| <code>Operation::<wbr>Look<wbr>At</code> |  | 505 | 7 |
| <code>Object<wbr>Set::<wbr>Difference</code> |  | 500 |  |
| <code>Card<wbr>Play<wbr>Action::<wbr>Cast<wbr>Spell</code> |  | 488 |  |
| <code>Operation::<wbr>Reorder<wbr>Library</code> |  | 474 |  |
| <code>Operation::<wbr>Counter</code> |  | 473 |  |
| <code>Damage<wbr>Recipients::<wbr>Objects</code> |  | 471 |  |
| <code>Delayed<wbr>Start::<wbr>Immediately</code> |  | 463 |  |
| <code>Operation::<wbr>Create<wbr>Replacement</code> |  | 461 |  |
| <code>Replacement<wbr>Active::<wbr>Battlefield</code> |  | 461 |  |
| <code>Expr::<wbr>Event<wbr>Amount</code> |  | 454 | 8 |
| <code>Object<wbr>Filter::<wbr>Counters</code> |  | 452 | 36 |
| <code>Attack<wbr>Defenders::<wbr>Any</code> |  | 450 |  |
| <code>Duration::<wbr>Indefinite</code> |  | 442 | 22 |
| <code>Counter<wbr>Amount::<wbr>Count</code> |  | 435 |  |
| <code>Creature<wbr>Type<wbr>Set::<wbr>Listed</code> |  | 429 |  |
| <code>Static<wbr>Kind::<wbr>Characteristic<wbr>Defining</code> |  | 429 |  |
| <code>Instruction::<wbr>For<wbr>Each<wbr>Player</code> |  | 424 |  |
| <code>Event<wbr>Change::<wbr>Prevent<wbr>Damage</code> |  | 408 |  |
| <code>Operation::<wbr>Scry</code> |  | 402 | 130 |
| <code>Activation<wbr>Origin::<wbr>Cycling</code> |  | 396 |  |
| <code>Layout::<wbr>transform</code> |  | 388 | 388 |
| <code>Sequence<wbr>End::<wbr>Bottom</code> |  | 386 |  |
| <code>Object<wbr>Ref::<wbr>Affected</code> |  | 375 | 1 |
| <code>Object<wbr>Action::<wbr>Attack</code> |  | 371 |  |
| <code>Selection<wbr>Constraint::<wbr>Can<wbr>Move<wbr>To</code> |  | 362 |  |
| <code>Destination::<wbr>Exile</code> |  | 345 |  |
| <code>Expr::<wbr>Count<wbr>Counters</code> |  | 345 |  |
| <code>Cost<wbr>Part::<wbr>Remove<wbr>Counters</code> |  | 342 |  |
| <code>Event<wbr>Spec::<wbr>Batch</code> |  | 334 |  |
| <code>Change::<wbr>Colors</code> |  | 325 |  |
| <code>Condition::<wbr>Player<wbr>Is<wbr>Active</code> |  | 325 | 6 |
| <code>Player<wbr>Set::<wbr>Others<wbr>Than</code> |  | 325 | 12 |
| <code>Cost<wbr>Part::<wbr>Loyalty</code> |  | 315 | 5 |
| <code>Rule<wbr>Change::<wbr>Untap<wbr>Step</code> |  | 310 |  |
| <code>Card<wbr>Play<wbr>Action::<wbr>Either</code> |  | 306 |  |
| <code>Change<wbr>Mode::<wbr>Add</code> |  | 297 |  |
| <code>Casting<wbr>Rule::<wbr>Additional<wbr>Cost</code> |  | 296 |  |
| <code>Play<wbr>Cost::<wbr>Free</code> |  | 288 |  |
| <code>Object<wbr>Ref::<wbr>Candidate</code> |  | 286 |  |
| <code>Player<wbr>Set::<wbr>Matching</code> |  | 284 |  |
| <code>Replacement<wbr>Limit::<wbr>Until<wbr>Expired</code> |  | 278 |  |
| <code>Cost<wbr>Repetition::<wbr>Once</code> |  | 273 |  |
| <code>Entry<wbr>Controller::<wbr>Owner</code> |  | 271 |  |
| <code>Untap<wbr>Behavior::<wbr>Skip</code> |  | 271 |  |
| <code>Card<wbr>Order::<wbr>Random</code> |  | 265 |  |
| <code>Object<wbr>Ref::<wbr>Event<wbr>Destination</code> |  | 263 |  |
| <code>Expr::<wbr>Count<wbr>Distinct</code> |  | 262 |  |
| <code>Object<wbr>Filter::<wbr>Chosen</code> |  | 261 |  |
| <code>Operation::<wbr>Reflexive<wbr>Trigger</code> |  | 261 | 2 |
| <code>Mana<wbr>Production::<wbr>Repeat</code> |  | 258 |  |
| <code>Object<wbr>Filter::<wbr>Cast</code> |  | 250 | 3 |
| <code>Condition::<wbr>Exists<wbr>Player</code> |  | 248 |  |
| <code>Player<wbr>Rule::<wbr>Spell<wbr>Cost</code> |  | 247 |  |
| <code>Rule<wbr>Change::<wbr>Require<wbr>Combat</code> |  | 246 |  |
| <code>Spell<wbr>Cost<wbr>Modifier::<wbr>Reduce</code> |  | 244 |  |
| <code>Cost<wbr>Part::<wbr>Player<wbr>Action</code> |  | 241 |  |
| <code>Object<wbr>Set::<wbr>Cost<wbr>Objects</code> |  | 241 |  |
| <code>Operation::<wbr>Create<wbr>Regeneration<wbr>Shields</code> |  | 241 | 118 |
| <code>Casting<wbr>Rule::<wbr>Reduce<wbr>Cost</code> |  | 240 |  |
| <code>Token<wbr>Recipe::<wbr>Copy</code> |  | 237 | 7 |
| <code>Object<wbr>Set::<wbr>Created</code> |  | 233 | 5 |
| <code>Object<wbr>Filter::<wbr>Condition</code> |  | 229 |  |
| <code>Ability::<wbr>Deck<wbr>Rule</code> |  | 228 |  |
| <code>Event<wbr>Spec::<wbr>Attack</code> |  | 228 |  |
| <code>Object<wbr>Filter::<wbr>Exiled<wbr>With</code> |  | 227 | 2 |
| <code>Operation::<wbr>Surveil</code> |  | 227 | 63 |
| <code>Casting<wbr>Rule::<wbr>Permission</code> |  | 225 |  |
| <code>Casting<wbr>Origin::<wbr>Flashback</code> |  | 224 |  |
| <code>Ability::<wbr>Cost<wbr>Branch</code> |  | 223 | 56 |
| <code>Keyword::<wbr>Ward</code> |  | 220 | 31 |
| <code>Condition::<wbr>Player<wbr>State</code> |  | 219 |  |
| <code>Requirement<wbr>Amount::<wbr>At<wbr>Least</code> |  | 217 |  |
| <code>Card<wbr>Order::<wbr>Chosen</code> |  | 215 |  |
| <code>Expr::<wbr>Aggregate</code> |  | 214 |  |
| <code>Operation::<wbr>Play<wbr>Cards</code> |  | 210 |  |
| <code>Selection<wbr>Constraint::<wbr>Total<wbr>Property</code> |  | 210 |  |
| <code>Batch<wbr>Per::<wbr>Whole</code> |  | 208 |  |
| <code>Mana<wbr>Choice<wbr>Timing::<wbr>Once</code> |  | 206 |  |
| <code>Object<wbr>Filter::<wbr>In<wbr>Set</code> |  | 205 |  |
| <code>Object<wbr>Filter::<wbr>On<wbr>Stack</code> |  | 205 |  |
| <code>Printed<wbr>Power<wbr>Toughness::<wbr>Variable</code> |  | 205 |  |
| <code>Condition::<wbr>All<wbr>Of</code> |  | 204 |  |
| <code>Damage<wbr>Recipients::<wbr>Any</code> |  | 204 |  |
| <code>Operation::<wbr>Copy<wbr>On<wbr>Stack</code> |  | 204 |  |
| <code>Casting<wbr>Rule::<wbr>If</code> |  | 203 |  |
| <code>Expr::<wbr>Add</code> |  | 199 | 12 |
| <code>Cost<wbr>Part::<wbr>Constrained</code> |  | 197 |  |
| <code>Object<wbr>Filter::<wbr>Name</code> |  | 197 | 13 |
| <code>Player<wbr>Rule::<wbr>Play<wbr>Permission<wbr>With</code> |  | 197 |  |
| <code>Counter<wbr>Name::<wbr>Charge<wbr>Counter</code> |  | 195 |  |
| <code>Expr::<wbr>Player<wbr>Number</code> |  | 195 |  |
| <code>Damage<wbr>Grouping::<wbr>Recipient</code> |  | 194 |  |
| <code>Layout::<wbr>saga</code> |  | 194 | 194 |
| <code>Event<wbr>Spec::<wbr>Nth<wbr>Each<wbr>Turn</code> |  | 192 | 49 |
| <code>Activation<wbr>Origin::<wbr>Crew</code> |  | 184 |  |
| <code>Event<wbr>Spec::<wbr>Filtered</code> |  | 182 |  |
| <code>Mana<wbr>Use::<wbr>Cast<wbr>Spell</code> |  | 178 | 20 |
| <code>Operand::<wbr>List</code> |  | 178 |  |
| <code>Player<wbr>Ref::<wbr>Defending<wbr>Player<wbr>Of</code> |  | 177 | 15 |
| <code>Aggregation::<wbr>Maximum</code> |  | 176 |  |
| <code>Event<wbr>Spec::<wbr>Discard</code> |  | 174 |  |
| <code>New<wbr>Targets::<wbr>May</code> |  | 174 |  |
| <code>Operation::<wbr>Remove<wbr>Counters</code> |  | 169 |  |
| <code>Operation::<wbr>Create<wbr>Trigger</code> |  | 165 | 15 |
| <code>Value<wbr>Kind::<wbr>Color</code> |  | 165 |  |
| <code>Token<wbr>Name::<wbr>Explicit</code> |  | 164 | 25 |
| <code>Event<wbr>Spec::<wbr>Pair</code> |  | 163 |  |
| <code>Player<wbr>Number::<wbr>Life</code> |  | 161 |  |
| <code>Discard<wbr>Grouping::<wbr>Card</code> |  | 158 |  |
| <code>Object<wbr>State::<wbr>Commander</code> |  | 158 |  |
| <code>Play<wbr>Cost::<wbr>Normal</code> |  | 157 |  |
| <code>Attack<wbr>Defenders::<wbr>Players</code> |  | 156 |  |
| <code>Player<wbr>Event::<wbr>Attacks</code> |  | 156 | 7 |
| <code>Object<wbr>Filter::<wbr>Targets<wbr>Any</code> |  | 155 | 36 |
| <code>Player<wbr>Rule::<wbr>Prohibit</code> |  | 153 |  |
| <code>Expr::<wbr>Mana<wbr>Spent</code> |  | 151 |  |
| <code>Layout::<wbr>adventure</code> |  | 151 | 151 |
| <code>Operation::<wbr>Reveal<wbr>Until</code> |  | 150 |  |
| <code>Operand::<wbr>Term[Choosable<wbr>Color/Any<wbr>Color]</code> |  | 142 |  |
| <code>Player<wbr>Set::<wbr>Intersection</code> |  | 142 |  |
| <code>Duration::<wbr>While<wbr>On<wbr>Battlefield</code> |  | 141 | 2 |
| <code>Event<wbr>Change::<wbr>Set<wbr>Destination</code> |  | 140 |  |
| <code>Expr::<wbr>Count<wbr>Players</code> |  | 139 | 5 |
| <code>Operand::<wbr>Program</code> |  | 137 |  |
| <code>Keyword<wbr>Action::<wbr>Gain<wbr>Energy</code> |  | 135 |  |
| <code>Payment<wbr>Ref::<wbr>Activation</code> |  | 134 |  |
| <code>Operation::<wbr>Discard<wbr>Objects</code> |  | 133 |  |
| <code>Player<wbr>Ref::<wbr>Affected</code> |  | 131 |  |
| <code>Deck<wbr>Rule::<wbr>Partner</code> |  | 129 |  |
| <code>Object<wbr>Filter::<wbr>Ability<wbr>Of</code> |  | 129 |  |
| <code>Cost<wbr>Object<wbr>View::<wbr>Inputs</code> |  | 127 |  |
| <code>Keyword<wbr>Action::<wbr>Investigate</code> |  | 127 |  |
| <code>Keyword<wbr>Action::<wbr>Fight</code> |  | 126 |  |
| <code>Condition::<wbr>Window</code> |  | 124 |  |
| <code>Layout::<wbr>split</code> |  | 123 | 123 |
| <code>Object<wbr>State::<wbr>Kicked</code> |  | 123 |  |
| <code>Casting<wbr>Rule::<wbr>Alternative<wbr>Cost</code> |  | 122 |  |
| <code>Distinct<wbr>Property::<wbr>Card<wbr>Types</code> |  | 121 |  |
| <code>Expr::<wbr>Cast<wbr>X</code> |  | 121 | 5 |
| <code>Object<wbr>Event::<wbr>Turns<wbr>Face<wbr>Up</code> |  | 120 | 2 |
| <code>Player<wbr>Event::<wbr>Sacrifices</code> |  | 119 | 19 |
| <code>Value<wbr>Kind::<wbr>Creature<wbr>Type</code> |  | 119 |  |
| <code>Battlefield<wbr>State::<wbr>Attacking</code> |  | 117 | 8 |
| <code>Spent<wbr>Mana<wbr>Aggregation::<wbr>Count</code> |  | 116 |  |
| <code>Cost<wbr>Object<wbr>View::<wbr>Performed</code> |  | 115 |  |
| <code>Expr::<wbr>Performed</code> |  | 114 | 11 |
| <code>Operand::<wbr>Players</code> |  | 114 |  |
| <code>Replacement<wbr>Event::<wbr>Zone<wbr>Change</code> |  | 114 |  |
| <code>Event<wbr>Spec::<wbr>Becomes<wbr>Target</code> |  | 111 |  |
| <code>Expr::<wbr>Bound<wbr>Value</code> |  | 110 |  |
| <code>Operand::<wbr>Integer</code> |  | 110 |  |
| <code>Operation::<wbr>Keyword<wbr>Each</code> |  | 110 |  |
| <code>Operation::<wbr>Return<wbr>After</code> |  | 109 |  |
| <code>Cost<wbr>Part::<wbr>Energy</code> |  | 107 |  |
| <code>Event<wbr>Change::<wbr>Cancel</code> |  | 105 |  |
| <code>Replacement<wbr>Limit::<wbr>Total<wbr>Damage</code> |  | 103 |  |
| <code>Expr::<wbr>Distributed<wbr>Share</code> |  | 102 | 1 |
| <code>Object<wbr>Action::<wbr>Counter</code> |  | 99 |  |
| <code>Recipients::<wbr>Union</code> |  | 99 | 29 |
| <code>Layout::<wbr>modal_dfc</code> |  | 98 | 98 |
| <code>Event<wbr>Change::<wbr>Entry</code> |  | 97 |  |
| <code>Keyword::<wbr>Prowess</code> |  | 97 | 38 |
| <code>Event<wbr>Change::<wbr>Set<wbr>Amount</code> |  | 96 |  |
| <code>Object<wbr>Filter::<wbr>Attached<wbr>To</code> |  | 95 | 11 |
| <code>Payment<wbr>Ref::<wbr>Resolution</code> |  | 94 |  |
| <code>Player<wbr>Rule::<wbr>Visibility</code> |  | 94 |  |
| <code>Discard<wbr>Kind::<wbr>Any</code> |  | 93 |  |
| <code>Cost<wbr>Part::<wbr>Choice</code> |  | 92 | 5 |
| <code>Duration::<wbr>Until<wbr>End<wbr>Of<wbr>Next<wbr>Turn</code> |  | 92 |  |
| <code>Change::<wbr>Loses<wbr>Ability</code> |  | 91 |  |
| <code>Duration::<wbr>Until<wbr>Next<wbr>Turn</code> |  | 91 |  |
| <code>Keyword<wbr>Action::<wbr>Proliferate</code> |  | 91 |  |
| <code>Replacement<wbr>Event::<wbr>Player</code> |  | 91 |  |
| <code>Duration::<wbr>During<wbr>Controllers<wbr>Next<wbr>Untap<wbr>Step</code> |  | 90 |  |
| <code>Object<wbr>Event::<wbr>Becomes<wbr>Blocked</code> |  | 89 | 15 |
| <code>Operation::<wbr>Bind<wbr>Value</code> |  | 89 |  |
| <code>Counter<wbr>Name::<wbr>Stun<wbr>Counter</code> |  | 88 |  |
| <code>Event<wbr>Spec::<wbr>Counters</code> |  | 88 |  |
| <code>History<wbr>Measure::<wbr>Total<wbr>Amount</code> |  | 88 |  |
| <code>Object<wbr>Set::<wbr>Prepared</code> |  | 88 |  |
| <code>Operation::<wbr>With<wbr>Selections</code> |  | 88 |  |
| <code>Change::<wbr>Activation<wbr>Rule</code> |  | 87 |  |
| <code>Change::<wbr>Remove<wbr>All<wbr>Abilities</code> |  | 87 | 5 |
| <code>Turn<wbr>Point::<wbr>Combat<wbr>Ends</code> |  | 86 |  |
| <code>Change::<wbr>Copy<wbr>Of</code> |  | 85 | 2 |
| <code>Change::<wbr>Set<wbr>Power</code> |  | 85 | 1 |
| <code>Expr::<wbr>Divide</code> |  | 83 |  |
| <code>Object<wbr>Filter::<wbr>Shares</code> |  | 82 |  |
| <code>Targeting<wbr>Kind::<wbr>Spell<wbr>Or<wbr>Ability</code> |  | 82 |  |
| <code>Creature<wbr>Type<wbr>Set::<wbr>All</code> |  | 81 |  |
| <code>Player<wbr>Action::<wbr>Cast<wbr>Spell</code> |  | 80 |  |
| <code>Aggregation::<wbr>Sum</code> |  | 79 |  |
| <code>Keyword<wbr>Action::<wbr>Roll<wbr>Die</code> |  | 79 |  |
| <code>Condition::<wbr>Any<wbr>Of</code> |  | 78 |  |
| <code>Object<wbr>Filter::<wbr>Shares<wbr>Name<wbr>With</code> |  | 78 | 13 |
| <code>Operation::<wbr>Create<wbr>Emblem</code> |  | 78 |  |
| <code>Operation::<wbr>Play<wbr>With</code> |  | 78 |  |
| <code>Pair<wbr>Event::<wbr>Becomes<wbr>Blocked<wbr>By</code> |  | 78 |  |
| <code>Cost<wbr>Part::<wbr>Change<wbr>Tap<wbr>State</code> |  | 75 | 75 |
| <code>Operand::<wbr>Cost</code> |  | 75 |  |
| <code>Copy<wbr>Exception::<wbr>Add<wbr>Abilities</code> |  | 74 |  |
| <code>Count::<wbr>Between</code> |  | 74 | 6 |
| <code>Player<wbr>Ref::<wbr>One<wbr>Of</code> |  | 74 | 1 |
| <code>Replacement<wbr>Limit::<wbr>Next<wbr>Occurrence</code> |  | 74 |  |
| <code>Counter<wbr>Change::<wbr>Put</code> |  | 73 |  |
| <code>Discard<wbr>Kind::<wbr>Cycling</code> |  | 73 |  |
| <code>Expr::<wbr>Subtract</code> |  | 73 | 2 |
| <code>Batch<wbr>Per::<wbr>Subject</code> |  | 72 |  |
| <code>Battlefield<wbr>State::<wbr>Attached<wbr>To</code> |  | 72 |  |
| <code>Cost<wbr>Part::<wbr>Reveal</code> |  | 72 |  |
| <code>Pair<wbr>Event::<wbr>Blocks</code> |  | 72 |  |
| <code>Counter<wbr>Name::<wbr>Time<wbr>Counter</code> |  | 71 |  |
| <code>Damage<wbr>Recipients::<wbr>Objects<wbr>And<wbr>Players</code> |  | 71 |  |
| <code>Keyword::<wbr>Changeling</code> |  | 71 |  |
| <code>Expr::<wbr>Count<wbr>Mana<wbr>Symbols</code> |  | 70 | 15 |
| <code>Expr::<wbr>Count<wbr>Objects</code> |  | 70 | 70 |
| <code>Object<wbr>Ref::<wbr>Block<wbr>Pair</code> |  | 69 |  |
| <code>Visibility<wbr>Audience::<wbr>Affected<wbr>Player</code> |  | 69 |  |
| <code>Keyword<wbr>Action::<wbr>Amass</code> |  | 68 |  |
| <code>Distinct<wbr>Property::<wbr>Creature<wbr>Types</code> |  | 67 |  |
| <code>Expr::<wbr>Die<wbr>Result</code> |  | 67 |  |
| <code>Layout::<wbr>prepare</code> |  | 67 | 67 |
| <code>Value<wbr>Kind::<wbr>Player</code> |  | 67 |  |
| <code>Ability::<wbr>Counter<wbr>Stages</code> |  | 66 |  |
| <code>Casting<wbr>Rule::<wbr>Require</code> |  | 66 |  |
| <code>Object<wbr>Ref::<wbr>Attached<wbr>To</code> |  | 66 | 66 |
| <code>Object<wbr>Ref::<wbr>Damage</code> |  | 66 |  |
| <code>Operand::<wbr>Filter</code> |  | 66 |  |
| <code>Object<wbr>Filter::<wbr>Has<wbr>Keyword<wbr>Family</code> |  | 65 |  |
| <code>Damage<wbr>Grouping::<wbr>Source</code> |  | 64 |  |
| <code>Battlefield<wbr>State::<wbr>Copy<wbr>Of</code> |  | 63 |  |
| <code>Change::<wbr>Set<wbr>Card<wbr>Types</code> |  | 63 | 1 |
| <code>Damage<wbr>Recipients::<wbr>Target</code> |  | 63 |  |
| <code>Operation::<wbr>Deal<wbr>Damage<wbr>Parts</code> |  | 63 | 29 |
| <code>Selection<wbr>Chooser::<wbr>Players</code> |  | 63 |  |
| <code>Counter<wbr>Name::<wbr>Poison<wbr>Counter</code> |  | 62 |  |
| <code>Battlefield<wbr>State::<wbr>Changes</code> |  | 61 |  |
| <code>Player<wbr>Ref::<wbr>Chosen</code> |  | 61 |  |
| <code>Rule<wbr>Change::<wbr>Combat<wbr>Group</code> |  | 61 |  |
| <code>Operation::<wbr>Change<wbr>Spell</code> |  | 60 |  |
| <code>Rule<wbr>Change::<wbr>Combat<wbr>Damage</code> |  | 60 |  |
| <code>Condition::<wbr>Searched</code> |  | 59 |  |
| <code>Distinct<wbr>Property::<wbr>Basic<wbr>Land<wbr>Types</code> |  | 59 |  |
| <code>Keyword<wbr>Action::<wbr>Become<wbr>Monarch</code> |  | 59 |  |
| <code>Object<wbr>Set::<wbr>Damage<wbr>Sources</code> |  | 59 |  |
| <code>Value<wbr>Kind::<wbr>Card<wbr>Name</code> |  | 59 |  |
| <code>Instruction::<wbr>Choose<wbr>One</code> |  | 58 | 5 |
| <code>Partner<wbr>Kind::<wbr>Any</code> |  | 58 |  |
| <code>Coin<wbr>Protocol::<wbr>Called</code> |  | 57 |  |
| <code>Counter<wbr>Amount::<wbr>All</code> |  | 57 |  |
| <code>Counter<wbr>Name::<wbr>Loyalty<wbr>Counter</code> |  | 57 |  |
| <code>Operand::<wbr>Ability</code> |  | 57 |  |
| <code>Player<wbr>Ref::<wbr>Caster<wbr>Of</code> |  | 57 |  |
| <code>Card<wbr>Play<wbr>Action::<wbr>Play<wbr>Land</code> |  | 56 |  |
| <code>Attack<wbr>Defenders::<wbr>Players<wbr>And<wbr>Planeswalkers</code> |  | 55 |  |
| <code>Batch<wbr>Per::<wbr>Defender</code> |  | 55 |  |
| <code>Duration::<wbr>While<wbr>Matches</code> |  | 55 |  |
| <code>Expr::<wbr>Among<wbr>Players</code> |  | 55 |  |
| <code>Object<wbr>State::<wbr>Equipped</code> |  | 54 |  |
| <code>Player<wbr>Rule::<wbr>Hand<wbr>Size</code> |  | 54 |  |
| <code>Activation<wbr>Rule::<wbr>Cost</code> |  | 53 |  |
| <code>Rule<wbr>Change::<wbr>Attack<wbr>Exception</code> |  | 53 |  |
| <code>Mana<wbr>Choice<wbr>Timing::<wbr>Each<wbr>Unit</code> |  | 52 |  |
| <code>Object<wbr>State::<wbr>Enchanted</code> |  | 52 |  |
| <code>Partner<wbr>Kind::<wbr>With</code> |  | 52 |  |
| <code>Attack<wbr>Check::<wbr>Defender</code> |  | 51 |  |
| <code>Distinct<wbr>Property::<wbr>Colors</code> |  | 51 |  |
| <code>Object<wbr>State::<wbr>Face<wbr>Down</code> |  | 51 |  |
| <code>Operation::<wbr>Double<wbr>Counters</code> |  | 51 | 5 |
| <code>Expr::<wbr>Earlier</code> |  | 50 |  |
| <code>Object<wbr>Action::<wbr>Activate</code> |  | 50 |  |
| <code>Object<wbr>Set::<wbr>Affected</code> |  | 50 | 5 |
| <code>Operation::<wbr>Effect<wbr>On</code> |  | 50 |  |
| <code>Operation::<wbr>Flip<wbr>Coin</code> |  | 50 |  |
| <code>Cost<wbr>Part::<wbr>Draw</code> |  | 49 |  |
| <code>Object<wbr>Set::<wbr>Event<wbr>Group</code> |  | 49 |  |
| <code>Rounding::<wbr>Up</code> |  | 49 |  |
| <code>Activation<wbr>Filter::<wbr>Any</code> |  | 48 |  |
| <code>Condition::<wbr>Targets<wbr>Match</code> |  | 48 |  |
| <code>Counter<wbr>Name::<wbr>Oil<wbr>Counter</code> |  | 48 |  |
| <code>Keyword<wbr>Action::<wbr>Explore</code> |  | 48 |  |
| <code>Mana<wbr>Use::<wbr>Activate<wbr>Ability</code> |  | 48 | 1 |
| <code>Object<wbr>Ref::<wbr>Event<wbr>Stack<wbr>Object</code> |  | 48 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Flying]</code> |  | 48 |  |
| <code>Spell<wbr>Cost<wbr>Modifier::<wbr>Increase</code> |  | 48 |  |
| <code>Change::<wbr>Chosen<wbr>Type</code> |  | 47 |  |
| <code>Enchant<wbr>Hosts::<wbr>Players</code> |  | 47 |  |
| <code>Keyword<wbr>Action::<wbr>Take<wbr>Extra<wbr>Turn</code> |  | 47 |  |
| <code>Mana<wbr>Symbol::<wbr>Phyrexian</code> |  | 47 | 14 |
| <code>Object<wbr>Event::<wbr>Attacks<wbr>Alone</code> |  | 47 | 4 |
| <code>Object<wbr>Event::<wbr>Leaves<wbr>Graveyard</code> |  | 47 | 1 |
| <code>Payment<wbr>Ref::<wbr>Casting</code> |  | 47 |  |
| <code>Player<wbr>Ref::<wbr>Enchanted<wbr>By</code> |  | 47 |  |
| <code>Copy<wbr>Exception::<wbr>Set<wbr>Power<wbr>Toughness</code> |  | 46 |  |
| <code>Count::<wbr>Per<wbr>Player</code> |  | 46 |  |
| <code>Event<wbr>Spec::<wbr>Activated</code> |  | 46 |  |
| <code>Mana<wbr>Use::<wbr>Either</code> |  | 46 |  |
| <code>Object<wbr>Set::<wbr>Recorded</code> |  | 46 |  |
| <code>Operand::<wbr>Term[Mana<wbr>Symbol/Mana<wbr>Cost<wbr>Generic]</code> |  | 46 |  |
| <code>Selection<wbr>Constraint::<wbr>Common<wbr>Property</code> |  | 46 |  |
| <code>Change::<wbr>Gain<wbr>Abilities<wbr>Of</code> |  | 45 |  |
| <code>Condition::<wbr>Coin<wbr>Flip</code> |  | 45 |  |
| <code>Duration::<wbr>End<wbr>Of<wbr>Combat</code> |  | 45 |  |
| <code>Event<wbr>Change::<wbr>Redirect<wbr>Damage</code> |  | 45 |  |
| <code>Instruction::<wbr>For<wbr>Each<wbr>Object</code> |  | 45 |  |
| <code>Ability::<wbr>Trigger<wbr>Rule</code> |  | 44 |  |
| <code>Duration::<wbr>While<wbr>Exiled</code> |  | 44 |  |
| <code>Keyword<wbr>Action::<wbr>Connive</code> |  | 44 |  |
| <code>Keyword<wbr>Action::<wbr>Ring<wbr>Tempts</code> |  | 44 |  |
| <code>Object<wbr>Filter::<wbr>Modified</code> |  | 44 | 8 |
| <code>Operation::<wbr>Copy<wbr>Cards</code> |  | 44 |  |
| <code>Player<wbr>Rule::<wbr>Spell<wbr>Timing</code> |  | 44 |  |
| <code>Stack<wbr>Trait::<wbr>Spell</code> |  | 44 |  |
| <code>Block<wbr>Role::<wbr>Other</code> |  | 43 |  |
| <code>Cost<wbr>Part::<wbr>Keyword</code> |  | 43 |  |
| <code>Keyword<wbr>Action::<wbr>Tap<wbr>Or<wbr>Untap</code> |  | 43 |  |
| <code>Mana<wbr>Use::<wbr>Not</code> |  | 43 |  |
| <code>Operand::<wbr>Term[Spells<wbr>And<wbr>Abilities/Any<wbr>Spell<wbr>Or<wbr>Ability]</code> |  | 43 |  |
| <code>Stack<wbr>Trait::<wbr>Activated</code> |  | 43 |  |
| <code>Copy<wbr>Exception::<wbr>Add<wbr>Creature<wbr>Types</code> |  | 42 |  |
| <code>Cost<wbr>Part::<wbr>Mana<wbr>With<wbr>X</code> |  | 42 |  |
| <code>Distinct<wbr>Property::<wbr>Names</code> |  | 42 |  |
| <code>Event<wbr>Spec::<wbr>First<wbr>Each<wbr>Turn</code> |  | 42 | 3 |
| <code>Keyword<wbr>Action::<wbr>Additional<wbr>Phase</code> |  | 42 |  |
| <code>Object<wbr>Filter::<wbr>Blocking<wbr>Object</code> |  | 42 | 6 |
| <code>Object<wbr>Ref::<wbr>Bound</code> |  | 42 |  |
| <code>Play<wbr>Limit::<wbr>Each<wbr>Turn</code> |  | 42 |  |
| <code>Stack<wbr>Trait::<wbr>Single<wbr>Target</code> |  | 41 |  |
| <code>Coin<wbr>Outcome::<wbr>Won</code> |  | 40 |  |
| <code>Combat<wbr>Role::<wbr>Blocked<wbr>Attacker</code> |  | 40 |  |
| <code>Delayed<wbr>Start::<wbr>Next<wbr>Turn</code> |  | 40 |  |
| <code>Event<wbr>Spec::<wbr>State</code> |  | 40 |  |
| <code>Object<wbr>Set::<wbr>Copies</code> |  | 40 |  |
| <code>Operand::<wbr>Term[Cost<wbr>Reduction<wbr>Symbol/Cost<wbr>Reduce<wbr>Generic]</code> |  | 40 |  |
| <code>Operand::<wbr>Term[Spells<wbr>And<wbr>Abilities/Controlled<wbr>By<wbr>APlayer]</code> |  | 40 |  |
| <code>Player<wbr>Rule::<wbr>Grant<wbr>Keyword</code> |  | 40 |  |
| <code>Spell<wbr>Timing::<wbr>Flash</code> |  | 40 |  |
| <code>Copy<wbr>Exception::<wbr>Remove<wbr>Supertypes</code> |  | 39 |  |
| <code>Cost<wbr>Part::<wbr>Mana<wbr>Cost<wbr>Of</code> |  | 39 |  |
| <code>Mode<wbr>Mechanism::<wbr>Implied</code> |  | 39 |  |
| <code>Player<wbr>Rule::<wbr>Activation<wbr>Cost</code> |  | 39 |  |
| <code>Player<wbr>Set::<wbr>Union</code> |  | 39 | 4 |
| <code>Spell<wbr>Subject::<wbr>One</code> |  | 39 |  |
| <code>Stack<wbr>Trait::<wbr>Triggered</code> |  | 39 |  |
| <code>Counter<wbr>Name::<wbr>Quest<wbr>Counter</code> |  | 38 |  |
| <code>Duration::<wbr>While<wbr>Controlled</code> |  | 38 | 7 |
| <code>Keyword<wbr>Action::<wbr>Lose<wbr>Game</code> |  | 38 |  |
| <code>Keyword<wbr>Action::<wbr>Win<wbr>Game</code> |  | 38 |  |
| <code>Mana<wbr>Symbol::<wbr>Snow</code> |  | 38 | 15 |
| <code>Operation::<wbr>Attach</code> |  | 38 | 38 |
| <code>Operation::<wbr>Manifest</code> |  | 38 |  |
| <code>Replaced<wbr>Player<wbr>Event::<wbr>Draw</code> |  | 38 |  |
| <code>Spend<wbr>As::<wbr>Any<wbr>Color</code> |  | 38 |  |
| <code>Trigger<wbr>Rule::<wbr>Triggers<wbr>Again</code> |  | 38 |  |
| <code>Untap<wbr>Behavior::<wbr>Optional</code> |  | 38 |  |
| <code>Activated<wbr>Keyword::<wbr>Power<wbr>Up</code> |  | 37 | 11 |
| <code>Cost<wbr>Part::<wbr>Repeated</code> |  | 37 |  |
| <code>Hand<wbr>Size<wbr>Rule::<wbr>Unlimited</code> |  | 37 |  |
| <code>Keyword<wbr>Action::<wbr>Venture</code> |  | 37 |  |
| <code>Object<wbr>Filter::<wbr>Attacking<wbr>Defender</code> |  | 37 |  |
| <code>Object<wbr>Kind::<wbr>Ability</code> |  | 37 |  |
| <code>Operation::<wbr>Duplicate<wbr>Counters</code> |  | 37 |  |
| <code>Operation::<wbr>Players<wbr>Do</code> |  | 37 |  |
| <code>Player<wbr>State::<wbr>Max<wbr>Speed</code> |  | 37 |  |
| <code>Player<wbr>State::<wbr>Monarch</code> |  | 37 |  |
| <code>Copy<wbr>Exception::<wbr>Add<wbr>Card<wbr>Types</code> |  | 36 |  |
| <code>Keyword<wbr>Action::<wbr>Monstrosity</code> |  | 36 |  |
| <code>Object<wbr>Set::<wbr>Moved<wbr>By</code> |  | 36 |  |
| <code>Operation::<wbr>Retarget</code> |  | 36 |  |
| <code>Player<wbr>Event::<wbr>Taps<wbr>For<wbr>Mana</code> |  | 36 | 4 |
| <code>Rounding::<wbr>Down</code> |  | 36 |  |
| <code>Spend<wbr>As::<wbr>Any<wbr>Type</code> |  | 36 |  |
| <code>Activated<wbr>Keyword::<wbr>Exhaust</code> |  | 35 | 9 |
| <code>Added<wbr>Phases::<wbr>Combat</code> |  | 35 |  |
| <code>Keyword<wbr>Action::<wbr>Empower<wbr>Jace</code> |  | 35 |  |
| <code>Keyword<wbr>Action::<wbr>Goad</code> |  | 35 |  |
| <code>Object<wbr>Ref::<wbr>Earlier</code> |  | 35 |  |
| <code>Object<wbr>Set::<wbr>Library<wbr>Tops</code> |  | 35 |  |
| <code>Operation::<wbr>Repeat<wbr>Process</code> |  | 35 |  |
| <code>Player<wbr>Rule::<wbr>Additional<wbr>Land<wbr>Plays</code> |  | 35 |  |
| <code>Rule<wbr>Change::<wbr>Block<wbr>Capacity</code> |  | 35 |  |
| <code>Counter<wbr>Source::<wbr>On</code> |  | 34 |  |
| <code>Effect<wbr>Subject::<wbr>Objects</code> |  | 34 |  |
| <code>Expr::<wbr>Paid<wbr>Counters<wbr>Removed</code> |  | 34 |  |
| <code>Keyword::<wbr>Landwalk</code> |  | 34 | 34 |
| <code>Layout::<wbr>class</code> |  | 34 | 34 |
| <code>Layout::<wbr>mutate</code> |  | 34 | 34 |
| <code>Object<wbr>Filter::<wbr>Arrived<wbr>This<wbr>Turn</code> |  | 34 | 4 |
| <code>Object<wbr>Set::<wbr>Unselected</code> |  | 34 |  |
| <code>Player<wbr>Ref::<wbr>First<wbr>Willing</code> |  | 34 |  |
| <code>Attack<wbr>Defenders::<wbr>Defending<wbr>Players</code> |  | 33 |  |
| <code>Counter<wbr>Name::<wbr>Finality<wbr>Counter</code> |  | 33 |  |
| <code>Keyword<wbr>Action::<wbr>Discover</code> |  | 33 |  |
| <code>Keyword<wbr>Action::<wbr>Earthbend</code> |  | 33 |  |
| <code>Object<wbr>Set::<wbr>Earlier</code> |  | 33 |  |
| <code>Operation::<wbr>Set<wbr>Life<wbr>Total</code> |  | 33 | 4 |
| <code>Play<wbr>Cost::<wbr>Alternate</code> |  | 33 |  |
| <code>Spell<wbr>Event::<wbr>Copy</code> |  | 33 |  |
| <code>Spent<wbr>Mana<wbr>Aggregation::<wbr>Distinct<wbr>Colors</code> |  | 33 |  |
| <code>Turn<wbr>Window::<wbr>Combat</code> |  | 33 |  |
| <code>Damage<wbr>Kind::<wbr>Noncombat</code> |  | 32 |  |
| <code>Deck<wbr>Rule::<wbr>Can<wbr>Be<wbr>Commander</code> |  | 32 |  |
| <code>Deck<wbr>Rule::<wbr>Choose<wbr>Background</code> |  | 32 |  |
| <code>Keyword<wbr>Action::<wbr>Incubate</code> |  | 32 |  |
| <code>Object<wbr>Event::<wbr>Attacks<wbr>And<wbr>Is<wbr>Not<wbr>Blocked</code> |  | 32 | 1 |
| <code>Object<wbr>Event::<wbr>Becomes<wbr>Untapped</code> |  | 32 | 8 |
| <code>Object<wbr>Filter::<wbr>History</code> |  | 32 |  |
| <code>Operand::<wbr>Vocabulary[Card<wbr>Type/Land]</code> |  | 32 |  |
| <code>Player<wbr>Ref::<wbr>Declaring<wbr>Player</code> |  | 32 |  |
| <code>Replacement<wbr>Event::<wbr>Counters</code> |  | 32 |  |
| <code>Rule<wbr>Change::<wbr>Combat<wbr>Cost</code> |  | 32 |  |
| <code>Stack<wbr>Trait::<wbr>Keyword</code> |  | 32 |  |
| <code>Change::<wbr>Set<wbr>Land<wbr>Type</code> |  | 31 |  |
| <code>Counter<wbr>Name::<wbr>Flying<wbr>Counter</code> |  | 31 |  |
| <code>Expr::<wbr>Party<wbr>Size</code> |  | 31 | 4 |
| <code>Operation::<wbr>Move<wbr>Top<wbr>Card</code> |  | 31 |  |
| <code>Replacement<wbr>Event::<wbr>Tokens</code> |  | 31 |  |
| <code>Selection<wbr>Constraint::<wbr>At<wbr>Random</code> |  | 31 | 1 |
| <code>Vote<wbr>Option::<wbr>Word</code> |  | 31 |  |
| <code>Event<wbr>Change::<wbr>Replace<wbr>Tokens</code> |  | 30 |  |
| <code>New<wbr>Targets::<wbr>Same</code> |  | 30 |  |
| <code>Object<wbr>Filter::<wbr>Damaged<wbr>By</code> |  | 30 | 3 |
| <code>Object<wbr>Filter::<wbr>Nth<wbr>Cast</code> |  | 30 |  |
| <code>Operation::<wbr>Choose<wbr>Action</code> |  | 30 |  |
| <code>Operation::<wbr>Move<wbr>Counters</code> |  | 30 |  |
| <code>Operation::<wbr>Reveal<wbr>From<wbr>Hand</code> |  | 30 | 1 |
| <code>Token<wbr>Recipe::<wbr>Copy<wbr>Each</code> |  | 30 | 2 |
| <code>Value<wbr>Kind::<wbr>Ability</code> |  | 30 |  |
| <code>Activation<wbr>Cost<wbr>Change::<wbr>Reduce</code> |  | 29 |  |
| <code>Cast<wbr>Scope::<wbr>Turn</code> |  | 29 |  |
| <code>Change::<wbr>Chosen<wbr>Ability</code> |  | 29 |  |
| <code>Condition::<wbr>Player<wbr>Took</code> |  | 29 |  |
| <code>History<wbr>Window::<wbr>This<wbr>Game</code> |  | 29 |  |
| <code>Instruction::<wbr>Repeatable</code> |  | 29 |  |
| <code>Keyword::<wbr>Flanking</code> |  | 29 | 15 |
| <code>Keyword<wbr>Action::<wbr>Phase<wbr>Out</code> |  | 29 |  |
| <code>Library<wbr>Chooser::<wbr>Owners</code> |  | 29 | 4 |
| <code>Manifest<wbr>Source::<wbr>Top<wbr>Of<wbr>Library</code> |  | 29 |  |
| <code>Object<wbr>Ref::<wbr>Granting<wbr>Object</code> |  | 29 |  |
| <code>Object<wbr>State::<wbr>Saddled</code> |  | 29 |  |
| <code>Operand::<wbr>Objects</code> |  | 29 |  |
| <code>Operation::<wbr>Clash</code> |  | 29 | 12 |
| <code>Operation::<wbr>Vote</code> |  | 29 |  |
| <code>Requirement<wbr>Amount::<wbr>Each</code> |  | 29 |  |
| <code>Ability::<wbr>Opening<wbr>Hand</code> |  | 28 |  |
| <code>Expr::<wbr>Times<wbr>Resolved<wbr>This<wbr>Turn</code> |  | 28 |  |
| <code>Keyword<wbr>Action::<wbr>Manifest<wbr>Dread</code> |  | 28 |  |
| <code>Object<wbr>Filter::<wbr>Shares<wbr>Name<wbr>With<wbr>Any</code> |  | 28 |  |
| <code>Object<wbr>Set::<wbr>Any<wbr>Zone</code> |  | 28 |  |
| <code>Object<wbr>Window::<wbr>This<wbr>Turn</code> |  | 28 |  |
| <code>Rule<wbr>Change::<wbr>May<wbr>Exert</code> |  | 28 |  |
| <code>Ability::<wbr>Draft<wbr>Rule</code> |  | 27 |  |
| <code>Change::<wbr>Remove<wbr>Card<wbr>Type</code> |  | 27 |  |
| <code>Condition::<wbr>Player<wbr>Did</code> |  | 27 |  |
| <code>Cost<wbr>Part::<wbr>Put<wbr>Counters</code> |  | 27 | 3 |
| <code>Counter<wbr>Name::<wbr>Shield<wbr>Counter</code> |  | 27 |  |
| <code>Deck<wbr>Rule::<wbr>Doctors<wbr>Companion</code> |  | 27 |  |
| <code>Distinct<wbr>Property::<wbr>Owners</code> |  | 27 |  |
| <code>Expr::<wbr>Conditional</code> |  | 27 |  |
| <code>Operand::<wbr>Term[Cards<wbr>In<wbr>Oracle/Any<wbr>Oracle<wbr>Card]</code> |  | 27 |  |
| <code>Operation::<wbr>Deal<wbr>Damage<wbr>From<wbr>Each</code> |  | 27 |  |
| <code>Operation::<wbr>Put<wbr>Sticker</code> |  | 27 |  |
| <code>Player<wbr>State::<wbr>Citys<wbr>Blessing</code> |  | 27 |  |
| <code>Value<wbr>Kind::<wbr>Basic<wbr>Land<wbr>Type</code> |  | 27 |  |
| <code>Value<wbr>Kind::<wbr>Land<wbr>Type</code> |  | 27 |  |
| <code>Block<wbr>Capacity::<wbr>Additional</code> |  | 26 |  |
| <code>Change::<wbr>Chosen<wbr>Color</code> |  | 26 |  |
| <code>Counter<wbr>Copies::<wbr>All</code> |  | 26 |  |
| <code>Object<wbr>Action::<wbr>Be<wbr>Targeted</code> |  | 26 |  |
| <code>Operand::<wbr>Number</code> |  | 26 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Activated<wbr>Ability]</code> |  | 26 |  |
| <code>Status::<wbr>unique</code> |  | 26 | 26 |
| <code>Ability::<wbr>Backup</code> |  | 25 | 10 |
| <code>Ability::<wbr>Gift</code> |  | 25 |  |
| <code>Cost<wbr>Part::<wbr>Waterbend</code> |  | 25 | 1 |
| <code>Keyword<wbr>Action::<wbr>Exchange<wbr>Control</code> |  | 25 |  |
| <code>Layout::<wbr>leveler</code> |  | 25 | 25 |
| <code>Object<wbr>Ref::<wbr>Paired<wbr>With</code> |  | 25 |  |
| <code>Object<wbr>State::<wbr>Paired</code> |  | 25 |  |
| <code>Operand::<wbr>Text</code> |  | 25 |  |
| <code>Operation::<wbr>Pay<wbr>Any<wbr>Amount</code> |  | 25 |  |
| <code>Player<wbr>Ref::<wbr>Gifted<wbr>Player</code> |  | 25 |  |
| <code>Replacement<wbr>Event::<wbr>Object</code> |  | 25 |  |
| <code>Selection<wbr>Chooser::<wbr>Chance</code> |  | 25 |  |
| <code>Selection<wbr>Constraint::<wbr>One<wbr>For<wbr>Each</code> |  | 25 |  |
| <code>Stack<wbr>Trait::<wbr>Loyalty</code> |  | 25 |  |
| <code>Turn<wbr>Window::<wbr>Before<wbr>Attackers<wbr>Declared</code> |  | 25 |  |
| <code>Value<wbr>Kind::<wbr>Word</code> |  | 25 |  |
| <code>Visibility<wbr>Audience::<wbr>Everyone</code> |  | 25 |  |
| <code>Ballot::<wbr>Words</code> |  | 24 |  |
| <code>Change::<wbr>Set<wbr>Toughness</code> |  | 24 | 1 |
| <code>Distinct<wbr>Property::<wbr>Powers</code> |  | 24 |  |
| <code>Expr::<wbr>Times<wbr>Kicked</code> |  | 24 |  |
| <code>Keyword<wbr>Action::<wbr>Adapt</code> |  | 24 |  |
| <code>Keyword<wbr>Action::<wbr>Populate</code> |  | 24 |  |
| <code>Keyword<wbr>Action::<wbr>Skip</code> |  | 24 |  |
| <code>Object<wbr>Keyword<wbr>Action::<wbr>Goad</code> |  | 24 |  |
| <code>Play<wbr>Cost::<wbr>Additional</code> |  | 24 |  |
| <code>Player<wbr>Action::<wbr>Gain<wbr>Life</code> |  | 24 |  |
| <code>Player<wbr>State::<wbr>In<wbr>Their<wbr>Upkeep</code> |  | 24 |  |
| <code>Stack<wbr>Trait::<wbr>Mana</code> |  | 24 |  |
| <code>Targeting<wbr>Kind::<wbr>Spell</code> |  | 24 |  |
| <code>Block<wbr>Role::<wbr>Blocker</code> |  | 23 |  |
| <code>Change::<wbr>Switch<wbr>Power<wbr>Toughness</code> |  | 23 | 13 |
| <code>Copy<wbr>Exception::<wbr>Add<wbr>Current<wbr>Ability</code> |  | 23 |  |
| <code>Cost<wbr>Repetition::<wbr>Targets<wbr>Beyond</code> |  | 23 |  |
| <code>Expr::<wbr>Starting<wbr>Life</code> |  | 23 |  |
| <code>Keyword<wbr>Action::<wbr>Take<wbr>Initiative</code> |  | 23 |  |
| <code>Object<wbr>Keyword<wbr>Action::<wbr>Phase<wbr>Out</code> |  | 23 |  |
| <code>Object<wbr>Measure::<wbr>Count</code> |  | 23 |  |
| <code>Pair<wbr>Event::<wbr>Exploits</code> |  | 23 |  |
| <code>Player<wbr>Event::<wbr>Scries</code> |  | 23 | 2 |
| <code>Player<wbr>Ref::<wbr>Player<wbr>Or<wbr>Controller<wbr>Of</code> |  | 23 | 1 |
| <code>Player<wbr>Rule::<wbr>Spells<wbr>Have<wbr>Abilities</code> |  | 23 |  |
| <code>Rule<wbr>Change::<wbr>Goaded<wbr>By</code> |  | 23 |  |
| <code>Ability::<wbr>Visit</code> |  | 22 | 8 |
| <code>Casting<wbr>Rule::<wbr>Flash</code> |  | 22 |  |
| <code>Combat<wbr>Damage<wbr>Rule::<wbr>No<wbr>Assignment</code> |  | 22 |  |
| <code>Combat<wbr>Damage<wbr>Rule::<wbr>Use<wbr>Toughness</code> |  | 22 |  |
| <code>Counter<wbr>Name::<wbr>Indestructible<wbr>Counter</code> |  | 22 |  |
| <code>Counter<wbr>Name::<wbr>Lifelink<wbr>Counter</code> |  | 22 |  |
| <code>Counter<wbr>Name::<wbr>Rad<wbr>Counter</code> |  | 22 |  |
| <code>Keyword<wbr>Action::<wbr>Bolster</code> |  | 22 |  |
| <code>Mode<wbr>Availability::<wbr>Unchosen</code> |  | 22 |  |
| <code>Mode<wbr>Repetition::<wbr>May<wbr>Repeat</code> |  | 22 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Indestructible]</code> |  | 22 |  |
| <code>Selection<wbr>Constraint::<wbr>Different<wbr>Names</code> |  | 22 |  |
| <code>Ability::<wbr>Spree</code> |  | 21 | 5 |
| <code>Condition::<wbr>Was<wbr>Cast<wbr>From</code> |  | 21 |  |
| <code>Duration::<wbr>Until<wbr>Next</code> |  | 21 |  |
| <code>Event<wbr>Change::<wbr>Prevent<wbr>Some<wbr>Damage</code> |  | 21 |  |
| <code>Keyword<wbr>Action::<wbr>Learn</code> |  | 21 |  |
| <code>Keyword<wbr>Action::<wbr>Open<wbr>Attraction</code> |  | 21 |  |
| <code>Layout::<wbr>meld</code> |  | 21 | 21 |
| <code>Mana<wbr>Use::<wbr>Persists</code> |  | 21 | 4 |
| <code>Object<wbr>Filter::<wbr>Blocked<wbr>By<wbr>Object</code> |  | 21 | 3 |
| <code>Object<wbr>Measure::<wbr>Of</code> |  | 21 |  |
| <code>Object<wbr>Ref::<wbr>Discarded</code> |  | 21 |  |
| <code>Operand::<wbr>Term[Cards<wbr>In<wbr>Oracle/Is<wbr>Non<wbr>Cardtype]</code> |  | 21 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/First<wbr>Strike]</code> |  | 21 |  |
| <code>Player<wbr>Keyword::<wbr>Hexproof</code> |  | 21 |  |
| <code>Replacement<wbr>Event::<wbr>Either</code> |  | 21 |  |
| <code>Spell<wbr>Subject::<wbr>Next</code> |  | 21 |  |
| <code>Tap<wbr>Power<wbr>Cost::<wbr>Crew</code> |  | 21 |  |
| <code>Turn<wbr>Window::<wbr>Declare<wbr>Attackers</code> |  | 21 |  |
| <code>Value<wbr>Kind::<wbr>Number</code> |  | 21 |  |
| <code>Activation<wbr>Filter::<wbr>Mana</code> |  | 20 |  |
| <code>Change::<wbr>Add<wbr>Enchantment<wbr>Type</code> |  | 20 |  |
| <code>Color<wbr>Indicator</code> |  | 20 | 1 |
| <code>Combat<wbr>Role::<wbr>Attacker</code> |  | 20 |  |
| <code>Cost<wbr>Keyword::<wbr>Blight</code> |  | 20 |  |
| <code>Expr::<wbr>Game</code> |  | 20 |  |
| <code>Keyword<wbr>Action::<wbr>Get<wbr>Tickets</code> |  | 20 |  |
| <code>New<wbr>Targets::<wbr>Must</code> |  | 20 |  |
| <code>Object<wbr>Event::<wbr>Tapped<wbr>For<wbr>Mana</code> |  | 20 |  |
| <code>Object<wbr>State::<wbr>Bargained</code> |  | 20 |  |
| <code>Operand::<wbr>Term[Cards<wbr>In<wbr>Hand/Is<wbr>Creature<wbr>Type]</code> |  | 20 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Trample]</code> |  | 20 |  |
| <code>Operand::<wbr>Vocabulary[Enchantment<wbr>Type/Aura]</code> |  | 20 |  |
| <code>Operation::<wbr>Note<wbr>Objects</code> |  | 20 |  |
| <code>Player<wbr>Event::<wbr>Commits<wbr>Crime</code> |  | 20 | 5 |
| <code>Player<wbr>Number::<wbr>Permanents</code> |  | 20 |  |
| <code>Property::<wbr>Color<wbr>Count</code> |  | 20 | 20 |
| <code>Aggregation::<wbr>Minimum</code> |  | 19 |  |
| <code>Duration::<wbr>During<wbr>Next<wbr>Untap<wbr>Step</code> |  | 19 |  |
| <code>Duration::<wbr>While<wbr>Any<wbr>Exiled</code> |  | 19 |  |
| <code>Keyword::<wbr>Hexproof<wbr>From</code> |  | 19 | 1 |
| <code>Keyword::<wbr>Protection</code> |  | 19 | 19 |
| <code>Layout::<wbr>flip</code> |  | 19 | 19 |
| <code>Layout::<wbr>prototype</code> |  | 19 | 19 |
| <code>Object<wbr>Event::<wbr>Becomes<wbr>Monstrous</code> |  | 19 |  |
| <code>Object<wbr>Ref::<wbr>Aura<wbr>After<wbr>Enchanted<wbr>Left</code> |  | 19 |  |
| <code>Operation::<wbr>Begin<wbr>On<wbr>Battlefield</code> |  | 19 |  |
| <code>Player<wbr>Rule::<wbr>Keyword<wbr>Cost</code> |  | 19 |  |
| <code>Player<wbr>State::<wbr>Being<wbr>Attacked</code> |  | 19 |  |
| <code>Replaced<wbr>Player<wbr>Event::<wbr>Gain<wbr>Life</code> |  | 19 |  |
| <code>Activated<wbr>Keyword::<wbr>Boast</code> |  | 18 | 9 |
| <code>Cost<wbr>Keyword::<wbr>Collect<wbr>Evidence</code> |  | 18 |  |
| <code>Cost<wbr>Part::<wbr>Behold</code> |  | 18 |  |
| <code>Cost<wbr>Part::<wbr>Discard<wbr>Hand</code> |  | 18 | 1 |
| <code>Counter<wbr>Amount::<wbr>Among<wbr>Them</code> |  | 18 |  |
| <code>Discard<wbr>Grouping::<wbr>Player</code> |  | 18 |  |
| <code>Earlier<wbr>Objects::<wbr>Selected</code> |  | 18 |  |
| <code>Object<wbr>Keyword<wbr>Action::<wbr>Suspect</code> |  | 18 |  |
| <code>Object<wbr>State::<wbr>Cost<wbr>Paid</code> |  | 18 |  |
| <code>Object<wbr>State::<wbr>Has<wbr>X</code> |  | 18 |  |
| <code>Operand::<wbr>Term[Enter<wbr>Flag/Enters<wbr>Normally]</code> |  | 18 |  |
| <code>Player<wbr>Action::<wbr>Lose<wbr>Game</code> |  | 18 |  |
| <code>Rule<wbr>Change::<wbr>Tap<wbr>Power<wbr>Bonus</code> |  | 18 |  |
| <code>Activation<wbr>Filter::<wbr>Not</code> |  | 17 |  |
| <code>Cost<wbr>Part::<wbr>Teamwork</code> |  | 17 |  |
| <code>Counter<wbr>Name::<wbr>Storage<wbr>Counter</code> |  | 17 |  |
| <code>Earlier<wbr>Objects::<wbr>Revealed</code> |  | 17 |  |
| <code>Expr::<wbr>Counters<wbr>Removed</code> |  | 17 |  |
| <code>Keyword<wbr>Action::<wbr>Remove<wbr>From<wbr>Combat</code> |  | 17 |  |
| <code>Mana<wbr>Symbol::<wbr>Monocolored<wbr>Hybrid</code> |  | 17 | 4 |
| <code>Mana<wbr>Use::<wbr>Purpose</code> |  | 17 |  |
| <code>Moved<wbr>Counters::<wbr>One</code> |  | 17 |  |
| <code>Object<wbr>Ref::<wbr>Event<wbr>Other</code> |  | 17 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Any<wbr>Hexproof]</code> |  | 17 |  |
| <code>Operation::<wbr>Separate<wbr>Piles</code> |  | 17 |  |
| <code>Player<wbr>Action::<wbr>Activate</code> |  | 17 |  |
| <code>Player<wbr>Event::<wbr>Surveils</code> |  | 17 | 1 |
| <code>Player<wbr>Rule::<wbr>Activation<wbr>Grant</code> |  | 17 |  |
| <code>Ability<wbr>Keyword::<wbr>Equip</code> |  | 16 |  |
| <code>Coin<wbr>Outcome::<wbr>Lost</code> |  | 16 |  |
| <code>Combat<wbr>Damage<wbr>Rule::<wbr>As<wbr>Unblocked</code> |  | 16 |  |
| <code>Copy<wbr>Colors::<wbr>Listed</code> |  | 16 |  |
| <code>Copy<wbr>Exception::<wbr>Colors</code> |  | 16 |  |
| <code>Copy<wbr>Exception::<wbr>Set<wbr>Name</code> |  | 16 |  |
| <code>Cost<wbr>Part::<wbr>Exiled<wbr>To<wbr>Graveyard</code> |  | 16 |  |
| <code>Counter<wbr>Name::<wbr>Experience<wbr>Counter</code> |  | 16 |  |
| <code>Counter<wbr>Name::<wbr>Trample<wbr>Counter</code> |  | 16 |  |
| <code>Expr::<wbr>Chosen<wbr>Number</code> |  | 16 |  |
| <code>Expr::<wbr>Excess<wbr>Damage</code> |  | 16 | 4 |
| <code>Object<wbr>State::<wbr>Cast<wbr>During<wbr>Own<wbr>Main<wbr>Phase</code> |  | 16 |  |
| <code>Object<wbr>State::<wbr>Suspended</code> |  | 16 |  |
| <code>Object<wbr>State::<wbr>Warped</code> |  | 16 |  |
| <code>Operand::<wbr>Object</code> |  | 16 |  |
| <code>Operation::<wbr>Choose<wbr>At<wbr>Random</code> |  | 16 |  |
| <code>Operation::<wbr>Exchange</code> |  | 16 |  |
| <code>Player<wbr>Event::<wbr>Fully<wbr>Unlocks<wbr>Room</code> |  | 16 |  |
| <code>Player<wbr>Event::<wbr>Plays<wbr>Land</code> |  | 16 | 2 |
| <code>Player<wbr>Number::<wbr>Cards<wbr>In<wbr>Hand</code> |  | 16 |  |
| <code>Player<wbr>Ref::<wbr>Acting</code> |  | 16 |  |
| <code>Player<wbr>Rule::<wbr>Skip</code> |  | 16 |  |
| <code>Value<wbr>Kind::<wbr>Card<wbr>Type</code> |  | 16 |  |
| <code>Change::<wbr>Add<wbr>Supertype</code> |  | 15 | 3 |
| <code>Change::<wbr>Spell<wbr>Cost</code> |  | 15 |  |
| <code>Condition::<wbr>Same<wbr>Team</code> |  | 15 |  |
| <code>Counter<wbr>Name::<wbr>Age<wbr>Counter</code> |  | 15 |  |
| <code>Counter<wbr>Name::<wbr>Deathtouch<wbr>Counter</code> |  | 15 |  |
| <code>Distinct<wbr>Property::<wbr>Mana<wbr>Values</code> |  | 15 |  |
| <code>Expr::<wbr>Votes</code> |  | 15 |  |
| <code>Keyword<wbr>Action::<wbr>Awaken</code> |  | 15 |  |
| <code>Object<wbr>Action::<wbr>Regenerate</code> |  | 15 |  |
| <code>Object<wbr>Filter::<wbr>Has<wbr>Activated<wbr>Ability</code> |  | 15 |  |
| <code>Object<wbr>Keyword<wbr>Action::<wbr>Cipher</code> |  | 15 |  |
| <code>Object<wbr>State::<wbr>Escaped</code> |  | 15 |  |
| <code>Operand::<wbr>Comparison</code> |  | 15 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Double<wbr>Strike]</code> |  | 15 |  |
| <code>Operand::<wbr>Term[Counter<wbr>Type/PTCounter]</code> |  | 15 |  |
| <code>Operation::<wbr>Change<wbr>Combat</code> |  | 15 |  |
| <code>Operation::<wbr>Game<wbr>Effect</code> |  | 15 |  |
| <code>Operation::<wbr>Reveal<wbr>Choices</code> |  | 15 |  |
| <code>Play<wbr>Limit::<wbr>Total</code> |  | 15 |  |
| <code>Player<wbr>Rule::<wbr>Limit<wbr>Per<wbr>Turn</code> |  | 15 |  |
| <code>Player<wbr>State::<wbr>Completed<wbr>Dungeon</code> |  | 15 |  |
| <code>Ability::<wbr>Protection<wbr>Except</code> |  | 14 |  |
| <code>Change::<wbr>Add<wbr>Land<wbr>Type</code> |  | 14 | 3 |
| <code>Condition::<wbr>Chosen<wbr>Word</code> |  | 14 |  |
| <code>Condition::<wbr>Outcome</code> |  | 14 |  |
| <code>Counter<wbr>Name::<wbr>Vigilance<wbr>Counter</code> |  | 14 |  |
| <code>Event<wbr>Spec::<wbr>Caused</code> |  | 14 |  |
| <code>Mana<wbr>Production::<wbr>Could<wbr>Produce</code> |  | 14 | 7 |
| <code>Mana<wbr>Production::<wbr>Same<wbr>Type<wbr>As<wbr>Produced</code> |  | 14 |  |
| <code>Operation::<wbr>Attach<wbr>Chosen</code> |  | 14 |  |
| <code>Operation::<wbr>Together</code> |  | 14 |  |
| <code>Player<wbr>Action::<wbr>Play<wbr>Land</code> |  | 14 |  |
| <code>Player<wbr>Keyword::<wbr>Protection</code> |  | 14 |  |
| <code>Player<wbr>Ref::<wbr>Active</code> |  | 14 |  |
| <code>Player<wbr>Ref::<wbr>Prior</code> |  | 14 |  |
| <code>Replaced<wbr>Object<wbr>Event::<wbr>Leaves<wbr>Battlefield</code> |  | 14 |  |
| <code>Spell<wbr>Cost<wbr>Modifier::<wbr>Alternate</code> |  | 14 |  |
| <code>Tap<wbr>Power<wbr>Cost::<wbr>Saddle</code> |  | 14 |  |
| <code>Ability::<wbr>Modified</code> |  | 13 |  |
| <code>Change::<wbr>Replace<wbr>Word</code> |  | 13 |  |
| <code>Counter<wbr>Name::<wbr>First<wbr>Strike<wbr>Counter</code> |  | 13 |  |
| <code>Counter<wbr>Name::<wbr>Menace<wbr>Counter</code> |  | 13 |  |
| <code>Counter<wbr>Name::<wbr>Spore<wbr>Counter</code> |  | 13 |  |
| <code>Counter<wbr>Name::<wbr>Verse<wbr>Counter</code> |  | 13 |  |
| <code>Expr::<wbr>Dice</code> |  | 13 |  |
| <code>Layout::<wbr>case</code> |  | 13 | 13 |
| <code>Object<wbr>Filter::<wbr>Kicked<wbr>With</code> |  | 13 |  |
| <code>Object<wbr>Set::<wbr>Damage</code> |  | 13 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Deathtouch]</code> |  | 13 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Defender]</code> |  | 13 |  |
| <code>Operand::<wbr>Term[Exiled<wbr>Card<wbr>Effect/Add<wbr>Ability]</code> |  | 13 |  |
| <code>Operand::<wbr>Term[Protectable/From<wbr>Color]</code> |  | 13 |  |
| <code>Operand::<wbr>Vocabulary[Draft<wbr>Action/Draft<wbr>Face<wbr>Up]</code> |  | 13 |  |
| <code>Operand::<wbr>Vocabulary[Land<wbr>Type/Island]</code> |  | 13 |  |
| <code>Pair<wbr>Event::<wbr>Crews</code> |  | 13 |  |
| <code>Turn<wbr>Section::<wbr>Draw</code> |  | 13 |  |
| <code>Casting<wbr>Rule::<wbr>Reduce<wbr>For<wbr>Each<wbr>Paid</code> |  | 12 |  |
| <code>Combat<wbr>Role::<wbr>Blocker</code> |  | 12 |  |
| <code>Copy<wbr>Exception::<wbr>Set<wbr>Types</code> |  | 12 |  |
| <code>Counter<wbr>Name::<wbr>Depletion<wbr>Counter</code> |  | 12 |  |
| <code>Duration::<wbr>Until<wbr>Paid</code> |  | 12 |  |
| <code>Earlier<wbr>Objects::<wbr>It</code> |  | 12 |  |
| <code>Expr::<wbr>Stickers</code> |  | 12 |  |
| <code>Object<wbr>Filter::<wbr>Mana<wbr>Spent<wbr>From</code> |  | 12 |  |
| <code>Object<wbr>Filter::<wbr>Shares<wbr>With<wbr>Any</code> |  | 12 |  |
| <code>Object<wbr>Ref::<wbr>Recorded</code> |  | 12 |  |
| <code>Object<wbr>Set::<wbr>Outside<wbr>The<wbr>Game</code> |  | 12 |  |
| <code>Object<wbr>State::<wbr>Unblocked</code> |  | 12 |  |
| <code>Operand::<wbr>Player</code> |  | 12 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Lifelink]</code> |  | 12 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/This<wbr>Ability]</code> |  | 12 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Vigilance]</code> |  | 12 |  |
| <code>Operand::<wbr>Vocabulary[Card<wbr>Type/Creature]</code> |  | 12 |  |
| <code>Operation::<wbr>Toward<wbr>Player</code> |  | 12 |  |
| <code>Player<wbr>Event::<wbr>Expends</code> |  | 12 |  |
| <code>Untap<wbr>Behavior::<wbr>Additional</code> |  | 12 |  |
| <code>Ability::<wbr>Commander<wbr>Deck<wbr>Rule</code> |  | 11 |  |
| <code>Activated<wbr>Keyword::<wbr>Forecast</code> |  | 11 |  |
| <code>Activation<wbr>Filter::<wbr>Of</code> |  | 11 |  |
| <code>Condition::<wbr>Voted<wbr>For</code> |  | 11 |  |
| <code>Count::<wbr>At<wbr>Least</code> |  | 11 |  |
| <code>Counter<wbr>Change::<wbr>Removed</code> |  | 11 |  |
| <code>Counter<wbr>Name::<wbr>Lore<wbr>Counter</code> |  | 11 |  |
| <code>Counter<wbr>Name::<wbr>Reach<wbr>Counter</code> |  | 11 |  |
| <code>Deck<wbr>Rule::<wbr>Any<wbr>Number<wbr>Of<wbr>Copies</code> |  | 11 |  |
| <code>Earlier<wbr>Objects::<wbr>Exiled</code> |  | 11 |  |
| <code>Event<wbr>Spec::<wbr>Nth<wbr>Counter</code> |  | 11 |  |
| <code>Expr::<wbr>Count<wbr>Coin<wbr>Outcomes</code> |  | 11 |  |
| <code>Expr::<wbr>Maximum</code> |  | 11 | 1 |
| <code>Mana<wbr>Production::<wbr>Colors<wbr>Among</code> |  | 11 | 2 |
| <code>Mode<wbr>History::<wbr>This<wbr>Game</code> |  | 11 |  |
| <code>Mode<wbr>History::<wbr>This<wbr>Turn</code> |  | 11 |  |
| <code>Number<wbr>Test::<wbr>Any<wbr>Of</code> |  | 11 |  |
| <code>Object<wbr>State::<wbr>Has<wbr>Adventure</code> |  | 11 |  |
| <code>Object<wbr>State::<wbr>Tribute<wbr>Not<wbr>Paid</code> |  | 11 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Reach]</code> |  | 11 |  |
| <code>Operand::<wbr>Vocabulary[Draft<wbr>Action/Reveal<wbr>This<wbr>Drafted<wbr>Card]</code> |  | 11 |  |
| <code>Operation::<wbr>Attach<wbr>Each</code> |  | 11 |  |
| <code>Operation::<wbr>Choose<wbr>Pile</code> |  | 11 |  |
| <code>Player<wbr>State::<wbr>Full<wbr>Party</code> |  | 11 |  |
| <code>Replacement<wbr>Event::<wbr>Produce<wbr>Mana</code> |  | 11 |  |
| <code>Rule<wbr>Change::<wbr>Unique</code> |  | 11 |  |
| <code>Selection<wbr>Constraint::<wbr>Different<wbr>Controllers</code> |  | 11 | 1 |
| <code>Token<wbr>Recipe::<wbr>Named</code> |  | 11 |  |
| <code>Turn<wbr>Point::<wbr>Cleanup<wbr>Step<wbr>Begins</code> |  | 11 |  |
| <code>Ability::<wbr>Companion</code> |  | 10 |  |
| <code>Activation<wbr>Cost<wbr>Change::<wbr>Increase</code> |  | 10 |  |
| <code>Attack<wbr>Defenders::<wbr>Objects</code> |  | 10 |  |
| <code>Change::<wbr>Add<wbr>Artifact<wbr>Type</code> |  | 10 |  |
| <code>Change::<wbr>Enters<wbr>With<wbr>Counters</code> |  | 10 |  |
| <code>Condition::<wbr>Its<wbr>Neither<wbr>Day<wbr>Nor<wbr>Night</code> |  | 10 |  |
| <code>Condition::<wbr>Most<wbr>Votes</code> |  | 10 |  |
| <code>Counter<wbr>Name::<wbr>Fade<wbr>Counter</code> |  | 10 |  |
| <code>Damage<wbr>Grouping::<wbr>Batch</code> |  | 10 |  |
| <code>Duration::<wbr>During<wbr>Next<wbr>Turn</code> |  | 10 |  |
| <code>Exile<wbr>State::<wbr>Exile<wbr>Pile</code> |  | 10 |  |
| <code>Expr::<wbr>Largest<wbr>Shared<wbr>Group</code> |  | 10 |  |
| <code>Keyword<wbr>Action::<wbr>Become<wbr>Day</code> |  | 10 |  |
| <code>Keyword<wbr>Action::<wbr>Endure</code> |  | 10 |  |
| <code>Mana<wbr>Use::<wbr>When<wbr>Spent</code> |  | 10 |  |
| <code>Object<wbr>State::<wbr>Blocked</code> |  | 10 |  |
| <code>Object<wbr>State::<wbr>Suspected</code> |  | 10 |  |
| <code>Object<wbr>Window::<wbr>This<wbr>Combat</code> |  | 10 |  |
| <code>Object<wbr>Window::<wbr>This<wbr>Game</code> |  | 10 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Haste]</code> |  | 10 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Menace]</code> |  | 10 |  |
| <code>Operand::<wbr>Term[Choosable<wbr>Color/Other]</code> |  | 10 |  |
| <code>Operand::<wbr>Term[Game<wbr>Effect/Damage<wbr>Cant<wbr>Be<wbr>Prevented]</code> |  | 10 |  |
| <code>Operand::<wbr>Term[Mana<wbr>Symbol/Mana<wbr>Cost<wbr>U]</code> |  | 10 |  |
| <code>Operand::<wbr>Vocabulary[Cost<wbr>Reduction<wbr>Symbol<wbr>X/Cost<wbr>Reduce<wbr>X]</code> |  | 10 |  |
| <code>Paid<wbr>Resource::<wbr>Mana</code> |  | 10 |  |
| <code>Player<wbr>Action::<wbr>Win<wbr>Game</code> |  | 10 |  |
| <code>Player<wbr>Event::<wbr>Day<wbr>Night<wbr>Changes</code> |  | 10 |  |
| <code>Player<wbr>Event::<wbr>Rolls<wbr>ADie</code> |  | 10 |  |
| <code>Player<wbr>Rule::<wbr>Special<wbr>Action</code> |  | 10 |  |
| <code>Player<wbr>State::<wbr>Descended</code> |  | 10 |  |
| <code>Rule<wbr>Change::<wbr>Legend<wbr>Rule<wbr>Exempt</code> |  | 10 |  |
| <code>Skipped<wbr>Part::<wbr>Turn</code> |  | 10 |  |
| <code>Ability::<wbr>As<wbr>Event</code> |  | 9 |  |
| <code>Added<wbr>Phases::<wbr>Combat<wbr>And<wbr>Main</code> |  | 9 |  |
| <code>Battlefield<wbr>State::<wbr>Counters<wbr>Of<wbr>Choice</code> |  | 9 |  |
| <code>Battlefield<wbr>State::<wbr>When</code> |  | 9 |  |
| <code>Block<wbr>Capacity::<wbr>Unlimited</code> |  | 9 |  |
| <code>Casting<wbr>Rule::<wbr>Flash<wbr>With<wbr>Rider</code> |  | 9 |  |
| <code>Condition::<wbr>Player<wbr>Attacks</code> |  | 9 |  |
| <code>Condition::<wbr>Player<wbr>In</code> |  | 9 |  |
| <code>Copy<wbr>Exception::<wbr>Add<wbr>Supertypes</code> |  | 9 |  |
| <code>Counter<wbr>Name::<wbr>Plan<wbr>Counter</code> |  | 9 |  |
| <code>Discard<wbr>Kind::<wbr>Caused<wbr>By</code> |  | 9 |  |
| <code>Earlier<wbr>Objects::<wbr>Spell<wbr>Became</code> |  | 9 |  |
| <code>Hand<wbr>Size<wbr>Rule::<wbr>Adjust</code> |  | 9 |  |
| <code>History<wbr>Window::<wbr>This<wbr>Combat</code> |  | 9 |  |
| <code>Keyword<wbr>Action::<wbr>Recruit</code> |  | 9 |  |
| <code>Keyword<wbr>Action::<wbr>Turn<wbr>Face<wbr>Up</code> |  | 9 |  |
| <code>Keyword<wbr>Cost<wbr>Change::<wbr>Alternate</code> |  | 9 |  |
| <code>Keyword<wbr>Cost<wbr>Change::<wbr>Reduce</code> |  | 9 |  |
| <code>Keyword<wbr>Family::<wbr>Toxic</code> |  | 9 |  |
| <code>Manifest<wbr>Source::<wbr>Cards</code> |  | 9 |  |
| <code>New<wbr>Targets::<wbr>To</code> |  | 9 |  |
| <code>Object<wbr>Filter::<wbr>Draft<wbr>Noted</code> |  | 9 |  |
| <code>Object<wbr>Filter::<wbr>Has<wbr>Attached</code> |  | 9 | 1 |
| <code>Object<wbr>Ref::<wbr>Sole<wbr>Target<wbr>Of</code> |  | 9 |  |
| <code>Object<wbr>Set::<wbr>Transition<wbr>Where</code> |  | 9 |  |
| <code>Object<wbr>State::<wbr>Monstrous</code> |  | 9 |  |
| <code>Object<wbr>State::<wbr>Power<wbr>Below<wbr>Toughness</code> |  | 9 |  |
| <code>Operand::<wbr>Term[Cards<wbr>In<wbr>Oracle/Is<wbr>Cardtype]</code> |  | 9 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Landwalk]</code> |  | 9 |  |
| <code>Operand::<wbr>Vocabulary[Color<wbr>Word/The<wbr>First<wbr>Chosen<wbr>Color<wbr>Word]</code> |  | 9 |  |
| <code>Operand::<wbr>Vocabulary[Color<wbr>Word/The<wbr>Second<wbr>Chosen<wbr>Color<wbr>Word]</code> |  | 9 |  |
| <code>Operand::<wbr>Vocabulary[Counter<wbr>Type/Plan<wbr>Counter]</code> |  | 9 |  |
| <code>Operation::<wbr>Deal<wbr>Damage<wbr>With</code> |  | 9 |  |
| <code>Operation::<wbr>Flip<wbr>Coin<wbr>Series</code> |  | 9 |  |
| <code>Operation::<wbr>Piles</code> |  | 9 |  |
| <code>Paid<wbr>Resource::<wbr>Energy</code> |  | 9 |  |
| <code>Player<wbr>Event::<wbr>Creates<wbr>Token</code> |  | 9 | 1 |
| <code>Player<wbr>Event::<wbr>Faces<wbr>Dilemma</code> |  | 9 | 4 |
| <code>Player<wbr>Ref::<wbr>Event<wbr>Other<wbr>Player</code> |  | 9 |  |
| <code>Player<wbr>Rule::<wbr>Decides</code> |  | 9 |  |
| <code>Player<wbr>Rule::<wbr>Spend<wbr>Mana<wbr>As</code> |  | 9 |  |
| <code>Player<wbr>Set::<wbr>Opponents<wbr>Attacked<wbr>By</code> |  | 9 |  |
| <code>Player<wbr>State::<wbr>Enduring<wbr>Story</code> |  | 9 |  |
| <code>Replacement<wbr>Active::<wbr>Everywhere</code> |  | 9 |  |
| <code>Rule<wbr>Change::<wbr>Blocked<wbr>As<wbr>Though<wbr>Lacking</code> |  | 9 |  |
| <code>Turn<wbr>Window::<wbr>Declare<wbr>Blockers</code> |  | 9 |  |
| <code>Value<wbr>Kind::<wbr>Color<wbr>Word</code> |  | 9 |  |
| <code>Ability::<wbr>Damage<wbr>Cant<wbr>Be<wbr>Prevented</code> |  | 8 | 1 |
| <code>Activation<wbr>Filter::<wbr>Cycling</code> |  | 8 |  |
| <code>Activation<wbr>Rule::<wbr>Only<wbr>By</code> |  | 8 |  |
| <code>Block<wbr>Role::<wbr>Attacker</code> |  | 8 |  |
| <code>Change::<wbr>Set<wbr>Artifact<wbr>Type</code> |  | 8 |  |
| <code>Coin<wbr>Count<wbr>Source::<wbr>Latest</code> |  | 8 |  |
| <code>Cost<wbr>Part::<wbr>Exert</code> |  | 8 | 4 |
| <code>Cost<wbr>Part::<wbr>Life<wbr>Equal<wbr>To<wbr>Own<wbr>Mana<wbr>Value</code> |  | 8 |  |
| <code>Cost<wbr>Part::<wbr>Mill</code> |  | 8 | 3 |
| <code>Duration::<wbr>Until<wbr>Cast</code> |  | 8 |  |
| <code>Expr::<wbr>Chosen<wbr>Parity</code> |  | 8 |  |
| <code>Hand<wbr>Size<wbr>Rule::<wbr>Set</code> |  | 8 |  |
| <code>Instruction::<wbr>Repeatable<wbr>With<wbr>Limit</code> |  | 8 |  |
| <code>Keyword<wbr>Action::<wbr>Airbend</code> |  | 8 |  |
| <code>Keyword<wbr>Action::<wbr>Detain</code> |  | 8 |  |
| <code>Keyword<wbr>Action::<wbr>End<wbr>The<wbr>Turn</code> |  | 8 |  |
| <code>Keyword<wbr>Action::<wbr>Planeswalk</code> |  | 8 |  |
| <code>Keyword<wbr>Family::<wbr>Flashback</code> |  | 8 |  |
| <code>Mana<wbr>Payment::<wbr>Abilities</code> |  | 8 |  |
| <code>Mana<wbr>Payment::<wbr>Spells</code> |  | 8 |  |
| <code>Mana<wbr>Use::<wbr>Spent<wbr>Gives</code> |  | 8 |  |
| <code>Object<wbr>Action::<wbr>Receive<wbr>Counters</code> |  | 8 |  |
| <code>Object<wbr>Filter::<wbr>Entered<wbr>From</code> |  | 8 |  |
| <code>Object<wbr>Filter::<wbr>Extreme</code> |  | 8 | 2 |
| <code>Object<wbr>State::<wbr>Controlled<wbr>Since<wbr>Turn<wbr>Began</code> |  | 8 |  |
| <code>Object<wbr>State::<wbr>Goaded</code> |  | 8 |  |
| <code>Object<wbr>Window::<wbr>Last<wbr>Turn<wbr>Of</code> |  | 8 |  |
| <code>Operand::<wbr>Term[Cards<wbr>In<wbr>Oracle/And]</code> |  | 8 |  |
| <code>Operand::<wbr>Term[Mana<wbr>Symbol/Mana<wbr>Cost<wbr>G]</code> |  | 8 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Cant<wbr>Be<wbr>Countered]</code> |  | 8 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Enters<wbr>With<wbr>ACounter]</code> |  | 8 |  |
| <code>Operand::<wbr>Vocabulary[Card<wbr>Type/Artifact]</code> |  | 8 |  |
| <code>Operation::<wbr>Add<wbr>Phases</code> |  | 8 |  |
| <code>Operation::<wbr>Put<wbr>Stickers</code> |  | 8 |  |
| <code>Operation::<wbr>With<wbr>Reflexive</code> |  | 8 |  |
| <code>Player<wbr>Action::<wbr>Sacrifice</code> |  | 8 |  |
| <code>Player<wbr>Event::<wbr>Ring<wbr>Tempts</code> |  | 8 |  |
| <code>Player<wbr>History::<wbr>Attacked<wbr>With<wbr>Total<wbr>Power</code> |  | 8 |  |
| <code>Player<wbr>Pair<wbr>Action::<wbr>Control<wbr>Next<wbr>Turn</code> |  | 8 |  |
| <code>Player<wbr>Ref::<wbr>Seat</code> |  | 8 |  |
| <code>Player<wbr>Rule::<wbr>Untap<wbr>Limit</code> |  | 8 |  |
| <code>Protection::<wbr>Players</code> |  | 8 | 1 |
| <code>Recipients::<wbr>Attacked<wbr>By</code> |  | 8 | 1 |
| <code>Replacement<wbr>Event::<wbr>Measured</code> |  | 8 |  |
| <code>Replacement<wbr>Limit::<wbr>Damage<wbr>To<wbr>Each</code> |  | 8 |  |
| <code>Selection<wbr>Constraint::<wbr>Different<wbr>Property</code> |  | 8 |  |
| <code>Trigger<wbr>Rule::<wbr>Doesnt<wbr>Trigger</code> |  | 8 |  |
| <code>Turn<wbr>Window::<wbr>First<wbr>Combat</code> |  | 8 |  |
| <code>Value<wbr>Kind::<wbr>Parity</code> |  | 8 |  |
| <code>Ability::<wbr>Tiered</code> |  | 7 | 3 |
| <code>Ability<wbr>Keyword::<wbr>Exhaust</code> |  | 7 |  |
| <code>Activation<wbr>Rule::<wbr>XIs</code> |  | 7 |  |
| <code>As<wbr>Cast<wbr>Action::<wbr>Revealed</code> |  | 7 |  |
| <code>Battlefield<wbr>State::<wbr>Attached<wbr>To<wbr>Chosen</code> |  | 7 |  |
| <code>Change::<wbr>Land<wbr>Types</code> |  | 7 |  |
| <code>Choice<wbr>Count::<wbr>Any<wbr>Number</code> |  | 7 |  |
| <code>Coin<wbr>Protocol::<wbr>Uncalled</code> |  | 7 |  |
| <code>Condition::<wbr>As<wbr>Cast</code> |  | 7 |  |
| <code>Condition::<wbr>Subset<wbr>Meets</code> |  | 7 |  |
| <code>Copy<wbr>Exception::<wbr>Set<wbr>Card<wbr>Types</code> |  | 7 |  |
| <code>Cost<wbr>Part::<wbr>Mana<wbr>Any<wbr>Number<wbr>Of<wbr>Times</code> |  | 7 |  |
| <code>Cost<wbr>Part::<wbr>Unattach</code> |  | 7 |  |
| <code>Counter<wbr>Name::<wbr>Divinity<wbr>Counter</code> |  | 7 |  |
| <code>Effect<wbr>Subject::<wbr>Players</code> |  | 7 |  |
| <code>Event<wbr>Spec::<wbr>First<wbr>For<wbr>Object<wbr>Each<wbr>Turn</code> |  | 7 |  |
| <code>Expr::<wbr>As<wbr>Of</code> |  | 7 |  |
| <code>Expr::<wbr>Mana<wbr>Spent<wbr>From</code> |  | 7 | 2 |
| <code>Game<wbr>Loss<wbr>Reason::<wbr>Nonpositive<wbr>Life</code> |  | 7 |  |
| <code>Keyword<wbr>Action::<wbr>Assimilate</code> |  | 7 |  |
| <code>Keyword<wbr>Action::<wbr>Blight</code> |  | 7 |  |
| <code>Keyword<wbr>Action::<wbr>Turn<wbr>Face<wbr>Down</code> |  | 7 |  |
| <code>Mode<wbr>Target<wbr>Policy::<wbr>Distinct</code> |  | 7 |  |
| <code>New<wbr>Targets::<wbr>Each</code> |  | 7 |  |
| <code>Object<wbr>Action::<wbr>Sacrifice</code> |  | 7 |  |
| <code>Object<wbr>Ref::<wbr>Recipient<wbr>Object</code> |  | 7 |  |
| <code>Object<wbr>State::<wbr>Attacking<wbr>Alone</code> |  | 7 |  |
| <code>Object<wbr>State::<wbr>Haunted<wbr>By<wbr>Source</code> |  | 7 |  |
| <code>Operand::<wbr>Term[Enter<wbr>Flag/Enters<wbr>With<wbr>ACounter]</code> |  | 7 |  |
| <code>Operand::<wbr>Term[Mana<wbr>Symbol/Mana<wbr>Cost<wbr>B]</code> |  | 7 |  |
| <code>Operand::<wbr>Term[Mana<wbr>Symbol/Mana<wbr>Cost<wbr>R]</code> |  | 7 |  |
| <code>Operand::<wbr>Vocabulary[Color/Black]</code> |  | 7 |  |
| <code>Operand::<wbr>Vocabulary[Counter<wbr>Type/Finality<wbr>Counter]</code> |  | 7 |  |
| <code>Operand::<wbr>Vocabulary[Land<wbr>Type/Swamp]</code> |  | 7 |  |
| <code>Operation::<wbr>Draw<wbr>Up<wbr>To</code> |  | 7 |  |
| <code>Operation::<wbr>Give<wbr>Control</code> |  | 7 | 1 |
| <code>Operation::<wbr>Pay<wbr>Repeatedly</code> |  | 7 |  |
| <code>Operation::<wbr>Sacrifice<wbr>All<wbr>But</code> |  | 7 |  |
| <code>Operation::<wbr>Wish</code> |  | 7 |  |
| <code>Pair<wbr>Event::<wbr>Becomes<wbr>Attached<wbr>To</code> |  | 7 |  |
| <code>Pair<wbr>Event::<wbr>Saddles</code> |  | 7 |  |
| <code>Partner<wbr>Kind::<wbr>Friends<wbr>Forever</code> |  | 7 |  |
| <code>Player<wbr>Event::<wbr>Becomes<wbr>Target</code> |  | 7 |  |
| <code>Player<wbr>Event::<wbr>Rolls<wbr>Dice</code> |  | 7 | 2 |
| <code>Player<wbr>Rule::<wbr>Retain<wbr>Mana</code> |  | 7 |  |
| <code>Player<wbr>State::<wbr>Committed<wbr>Crime</code> |  | 7 |  |
| <code>Player<wbr>State::<wbr>Initiative</code> |  | 7 |  |
| <code>Prior<wbr>Player::<wbr>That</code> |  | 7 |  |
| <code>Replaced<wbr>Object<wbr>Event::<wbr>Destroyed</code> |  | 7 |  |
| <code>Selection<wbr>Constraint::<wbr>Different<wbr>Owners</code> |  | 7 |  |
| <code>Turn<wbr>Point::<wbr>Main<wbr>Phase<wbr>Begins</code> |  | 7 |  |
| <code>Value<wbr>Kind::<wbr>Object</code> |  | 7 |  |
| <code>Ability::<wbr>Flash<wbr>If</code> |  | 6 |  |
| <code>Ability::<wbr>Offering</code> |  | 6 | 2 |
| <code>Activation<wbr>Filter::<wbr>All</code> |  | 6 |  |
| <code>Activation<wbr>Rule::<wbr>Max<wbr>Per<wbr>Turn</code> |  | 6 |  |
| <code>Activation<wbr>Rule::<wbr>XNot<wbr>Zero</code> |  | 6 |  |
| <code>As<wbr>Cast<wbr>Action::<wbr>Controlled</code> |  | 6 |  |
| <code>Casting<wbr>Rule::<wbr>Restrict<wbr>Mana</code> |  | 6 |  |
| <code>Change::<wbr>Set<wbr>Name</code> |  | 6 |  |
| <code>Counter<wbr>Name::<wbr>Bounty<wbr>Counter</code> |  | 6 |  |
| <code>Counter<wbr>Name::<wbr>Double<wbr>Strike<wbr>Counter</code> |  | 6 |  |
| <code>Counter<wbr>Name::<wbr>Flood<wbr>Counter</code> |  | 6 |  |
| <code>Counter<wbr>Name::<wbr>Hexproof<wbr>Counter</code> |  | 6 |  |
| <code>Counter<wbr>Name::<wbr>Ki<wbr>Counter</code> |  | 6 |  |
| <code>Counter<wbr>Name::<wbr>Page<wbr>Counter</code> |  | 6 |  |
| <code>Counter<wbr>Name::<wbr>Soul<wbr>Counter</code> |  | 6 |  |
| <code>Destination::<wbr>Owners<wbr>Hand</code> |  | 6 |  |
| <code>Destination::<wbr>Owners<wbr>Library<wbr>Shuffled</code> |  | 6 |  |
| <code>Earlier<wbr>Objects::<wbr>Evidence</code> |  | 6 |  |
| <code>Earlier<wbr>Objects::<wbr>Put<wbr>In<wbr>Graveyard</code> |  | 6 |  |
| <code>Earlier<wbr>Objects::<wbr>Sacrificed</code> |  | 6 |  |
| <code>Event<wbr>Change::<wbr>Set<wbr>Controller</code> |  | 6 |  |
| <code>Event<wbr>Spec::<wbr>Zone<wbr>Change<wbr>From<wbr>Elsewhere</code> |  | 6 |  |
| <code>Expr::<wbr>Chosen<wbr>Power<wbr>Toughness</code> |  | 6 |  |
| <code>History<wbr>Window::<wbr>Last<wbr>Turn</code> |  | 6 |  |
| <code>Keyword<wbr>Action::<wbr>Chaos<wbr>Ensues</code> |  | 6 |  |
| <code>Keyword<wbr>Action::<wbr>Collect<wbr>Evidence</code> |  | 6 |  |
| <code>Keyword<wbr>Action::<wbr>Time<wbr>Travel</code> |  | 6 |  |
| <code>Keyword<wbr>Action::<wbr>Transform</code> |  | 6 |  |
| <code>Keyword<wbr>Family::<wbr>Hexproof</code> |  | 6 |  |
| <code>Keyword<wbr>Family::<wbr>Suspend</code> |  | 6 |  |
| <code>Mana<wbr>Cost<wbr>Portion::<wbr>X</code> |  | 6 |  |
| <code>Mana<wbr>Production::<wbr>Commander<wbr>Identity</code> |  | 6 | 3 |
| <code>Moved<wbr>Counters::<wbr>Any<wbr>Number</code> |  | 6 |  |
| <code>Object<wbr>Filter::<wbr>Attached<wbr>To<wbr>Player</code> |  | 6 |  |
| <code>Object<wbr>Filter::<wbr>Could<wbr>Enchant</code> |  | 6 |  |
| <code>Object<wbr>Filter::<wbr>Shares<wbr>Color<wbr>With</code> |  | 6 | 1 |
| <code>Object<wbr>History::<wbr>Convoked</code> |  | 6 |  |
| <code>Object<wbr>Keyword<wbr>Action::<wbr>Turn<wbr>Face<wbr>Up</code> |  | 6 |  |
| <code>Object<wbr>State::<wbr>Blocked<wbr>This<wbr>Turn</code> |  | 6 |  |
| <code>Object<wbr>State::<wbr>Has<wbr>Sticker</code> |  | 6 |  |
| <code>Object<wbr>State::<wbr>Renowned</code> |  | 6 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Any<wbr>Protection]</code> |  | 6 |  |
| <code>Operand::<wbr>Term[Deck<wbr>Construction/Can<wbr>Have<wbr>Any<wbr>Basic<wbr>Land<wbr>Cards]</code> |  | 6 |  |
| <code>Operand::<wbr>Term[Deck<wbr>Construction/Can<wbr>Have<wbr>Any<wbr>Cards]</code> |  | 6 |  |
| <code>Operand::<wbr>Term[Mana<wbr>Symbol/Mana<wbr>Cost<wbr>W]</code> |  | 6 |  |
| <code>Operand::<wbr>Term[Protectable<wbr>Color/The<wbr>Chosen<wbr>Color]</code> |  | 6 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Cascade]</code> |  | 6 |  |
| <code>Operand::<wbr>Vocabulary[Color/Red]</code> |  | 6 |  |
| <code>Operand::<wbr>Vocabulary[Creature<wbr>Type/Dragon]</code> |  | 6 |  |
| <code>Operand::<wbr>Vocabulary[Creature<wbr>Type/Goblin]</code> |  | 6 |  |
| <code>Operand::<wbr>Vocabulary[Land<wbr>Type/Forest]</code> |  | 6 |  |
| <code>Operand::<wbr>Vocabulary[Land<wbr>Type<wbr>Word/The<wbr>First<wbr>Chosen<wbr>Land<wbr>Type]</code> |  | 6 |  |
| <code>Operand::<wbr>Vocabulary[Land<wbr>Type<wbr>Word/The<wbr>Second<wbr>Chosen<wbr>Land<wbr>Type]</code> |  | 6 |  |
| <code>Operation::<wbr>Choose<wbr>Power<wbr>Toughness</code> |  | 6 |  |
| <code>Operation::<wbr>Distribute<wbr>Counters</code> |  | 6 |  |
| <code>Operation::<wbr>Join<wbr>Results</code> |  | 6 |  |
| <code>Paid<wbr>Resource::<wbr>Life</code> |  | 6 |  |
| <code>Partner<wbr>Kind::<wbr>Character<wbr>Select</code> |  | 6 |  |
| <code>Player<wbr>Action::<wbr>Attack<wbr>Into</code> |  | 6 |  |
| <code>Player<wbr>Event::<wbr>Exerts</code> |  | 6 |  |
| <code>Player<wbr>Event::<wbr>Loses<wbr>Game</code> |  | 6 |  |
| <code>Player<wbr>Event::<wbr>Mills<wbr>Card</code> |  | 6 |  |
| <code>Player<wbr>Event::<wbr>Wins<wbr>Coin<wbr>Flip</code> |  | 6 |  |
| <code>Player<wbr>Ref::<wbr>Attacking<wbr>Player</code> |  | 6 |  |
| <code>Player<wbr>Rule::<wbr>Damage<wbr>Life<wbr>Floor</code> |  | 6 |  |
| <code>Player<wbr>Rule::<wbr>Reveal<wbr>Draws</code> |  | 6 |  |
| <code>Player<wbr>State::<wbr>In<wbr>Their<wbr>Main<wbr>Phase</code> |  | 6 |  |
| <code>Rule<wbr>Change::<wbr>Cant<wbr>Gain<wbr>Ability</code> |  | 6 |  |
| <code>Token<wbr>Recipe::<wbr>Copy<wbr>One</code> |  | 6 |  |
| <code>Turn<wbr>Window::<wbr>Upkeep</code> |  | 6 |  |
| <code>Ability::<wbr>Attack<wbr>Cap</code> |  | 5 | 1 |
| <code>Ability::<wbr>Cant<wbr>Enter</code> |  | 5 |  |
| <code>Ability<wbr>Keyword::<wbr>Power<wbr>Up</code> |  | 5 |  |
| <code>Activation<wbr>Filter::<wbr>Is</code> |  | 5 |  |
| <code>Change::<wbr>Cant<wbr>Be<wbr>Countered</code> |  | 5 |  |
| <code>Change::<wbr>Copiable</code> |  | 5 |  |
| <code>Coin<wbr>Outcome::<wbr>Heads</code> |  | 5 |  |
| <code>Coin<wbr>Repetition::<wbr>Until</code> |  | 5 |  |
| <code>Coin<wbr>Stop::<wbr>Lose</code> |  | 5 |  |
| <code>Combat<wbr>Change::<wbr>Reselect</code> |  | 5 |  |
| <code>Condition::<wbr>Had<wbr>Extreme</code> |  | 5 |  |
| <code>Condition::<wbr>Most<wbr>Common<wbr>Color</code> |  | 5 |  |
| <code>Cost<wbr>Part::<wbr>Behold<wbr>And<wbr>Exile</code> |  | 5 |  |
| <code>Counter<wbr>Copies::<wbr>One</code> |  | 5 |  |
| <code>Counter<wbr>Name::<wbr>Brick<wbr>Counter</code> |  | 5 |  |
| <code>Counter<wbr>Name::<wbr>Fuse<wbr>Counter</code> |  | 5 |  |
| <code>Counter<wbr>Name::<wbr>Growth<wbr>Counter</code> |  | 5 |  |
| <code>Counter<wbr>Name::<wbr>Ice<wbr>Counter</code> |  | 5 |  |
| <code>Damage<wbr>Recipients::<wbr>Targets</code> |  | 5 |  |
| <code>Damage<wbr>Rider::<wbr>Excess<wbr>To</code> |  | 5 |  |
| <code>Delayed<wbr>Start::<wbr>Extra<wbr>Turn</code> |  | 5 |  |
| <code>Dice<wbr>Measure::<wbr>Matching</code> |  | 5 |  |
| <code>Duration::<wbr>Either</code> |  | 5 |  |
| <code>Earlier<wbr>Objects::<wbr>Copied<wbr>Spell</code> |  | 5 |  |
| <code>Earlier<wbr>Objects::<wbr>Devoured</code> |  | 5 |  |
| <code>Earlier<wbr>Objects::<wbr>Milled</code> |  | 5 |  |
| <code>Effect<wbr>Subject::<wbr>Next<wbr>Spell</code> |  | 5 |  |
| <code>Event<wbr>Spec::<wbr>Spell<wbr>Targeting</code> |  | 5 |  |
| <code>Exchange<wbr>Kind::<wbr>Control</code> |  | 5 |  |
| <code>Expr::<wbr>Die<wbr>Result<wbr>At</code> |  | 5 |  |
| <code>Expr::<wbr>Draft<wbr>Noted</code> |  | 5 |  |
| <code>Keyword<wbr>Action::<wbr>Ascend</code> |  | 5 |  |
| <code>Keyword<wbr>Action::<wbr>Epic</code> |  | 5 |  |
| <code>Keyword<wbr>Action::<wbr>Paradigm</code> |  | 5 |  |
| <code>Keyword<wbr>Action::<wbr>Roll<wbr>Two<wbr>In<wbr>Order</code> |  | 5 |  |
| <code>Keyword<wbr>Action::<wbr>Unattach</code> |  | 5 |  |
| <code>Land<wbr>Type<wbr>Scope::<wbr>Basic</code> |  | 5 |  |
| <code>Mana<wbr>Payment::<wbr>Anything</code> |  | 5 |  |
| <code>Moved<wbr>Counters::<wbr>All</code> |  | 5 |  |
| <code>Object<wbr>Action::<wbr>Cast</code> |  | 5 |  |
| <code>Object<wbr>Event::<wbr>Leaves<wbr>Without<wbr>Dying</code> |  | 5 | 1 |
| <code>Object<wbr>Filter::<wbr>Alternate<wbr>Cost<wbr>Paid</code> |  | 5 |  |
| <code>Object<wbr>Filter::<wbr>Chosen<wbr>Filter</code> |  | 5 |  |
| <code>Object<wbr>Filter::<wbr>In<wbr>Pile</code> |  | 5 |  |
| <code>Object<wbr>Filter::<wbr>Mana<wbr>Spent</code> |  | 5 |  |
| <code>Object<wbr>Filter::<wbr>Was<wbr>Attached<wbr>To</code> |  | 5 |  |
| <code>Object<wbr>History::<wbr>Attacked</code> |  | 5 |  |
| <code>Object<wbr>Keyword<wbr>Action::<wbr>Unsuspect</code> |  | 5 |  |
| <code>Object<wbr>Measure::<wbr>Total</code> |  | 5 |  |
| <code>Object<wbr>Set::<wbr>Unpaid</code> |  | 5 |  |
| <code>Object<wbr>State::<wbr>No<wbr>Abilities</code> |  | 5 |  |
| <code>Object<wbr>State::<wbr>Sticker</code> |  | 5 |  |
| <code>Operand::<wbr>Term[Activate<wbr>Modifier/XCant<wbr>Be<wbr>Zero]</code> |  | 5 |  |
| <code>Operand::<wbr>Term[Cast<wbr>Modifier/Reduce<wbr>Cost<wbr>X]</code> |  | 5 |  |
| <code>Operand::<wbr>Term[Protectable<wbr>Color/Colors]</code> |  | 5 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/As<wbr>Resolves]</code> |  | 5 |  |
| <code>Operand::<wbr>Vocabulary[Color/Blue]</code> |  | 5 |  |
| <code>Operand::<wbr>Vocabulary[Color/Green]</code> |  | 5 |  |
| <code>Operand::<wbr>Vocabulary[Color/White]</code> |  | 5 |  |
| <code>Operand::<wbr>Vocabulary[Creature<wbr>Type/Elemental]</code> |  | 5 |  |
| <code>Operand::<wbr>Vocabulary[Creature<wbr>Type/Elf]</code> |  | 5 |  |
| <code>Operand::<wbr>Vocabulary[Creature<wbr>Type/Merfolk]</code> |  | 5 |  |
| <code>Operand::<wbr>Vocabulary[Creature<wbr>Type/Wall]</code> |  | 5 |  |
| <code>Operand::<wbr>Vocabulary[Land<wbr>Type/Plains]</code> |  | 5 |  |
| <code>Operand::<wbr>Vocabulary[Super<wbr>Type/Basic]</code> |  | 5 |  |
| <code>Operation::<wbr>Flip<wbr>Coins</code> |  | 5 |  |
| <code>Operation::<wbr>Note</code> |  | 5 |  |
| <code>Operation::<wbr>Repeat</code> |  | 5 |  |
| <code>Player<wbr>Action::<wbr>Draw</code> |  | 5 |  |
| <code>Player<wbr>Event::<wbr>Draws<wbr>Card</code> |  | 5 |  |
| <code>Player<wbr>Event::<wbr>Loses<wbr>Control</code> |  | 5 |  |
| <code>Player<wbr>Event::<wbr>Reveals<wbr>First<wbr>Card<wbr>Drawn</code> |  | 5 |  |
| <code>Player<wbr>Event::<wbr>Searches<wbr>Library</code> |  | 5 | 1 |
| <code>Player<wbr>History::<wbr>Attacked<wbr>By</code> |  | 5 |  |
| <code>Player<wbr>Number::<wbr>Chosen<wbr>Number</code> |  | 5 |  |
| <code>Player<wbr>Number::<wbr>Speed</code> |  | 5 |  |
| <code>Player<wbr>Ref::<wbr>Extreme</code> |  | 5 |  |
| <code>Player<wbr>Ref::<wbr>In<wbr>Chosen<wbr>Direction</code> |  | 5 |  |
| <code>Player<wbr>Rule::<wbr>Cant<wbr>Be<wbr>Caused</code> |  | 5 |  |
| <code>Player<wbr>Rule::<wbr>Life<wbr>Total<wbr>Locked</code> |  | 5 |  |
| <code>Player<wbr>Rule::<wbr>Must<wbr>Attack</code> |  | 5 |  |
| <code>Player<wbr>Rule::<wbr>Unique</code> |  | 5 |  |
| <code>Player<wbr>Rule::<wbr>Unspent<wbr>Mana<wbr>Becomes</code> |  | 5 |  |
| <code>Player<wbr>Set::<wbr>Damaged<wbr>By</code> |  | 5 |  |
| <code>Replaced<wbr>Player<wbr>Event::<wbr>Draw<wbr>Except<wbr>First<wbr>In<wbr>Draw<wbr>Step</code> |  | 5 |  |
| <code>Replacement<wbr>Event::<wbr>Discard</code> |  | 5 |  |
| <code>Replacement<wbr>Event::<wbr>First<wbr>Each<wbr>Turn</code> |  | 5 |  |
| <code>Selection<wbr>Constraint::<wbr>Different<wbr>From<wbr>Target</code> |  | 5 |  |
| <code>Selection<wbr>Constraint::<wbr>One<wbr>For<wbr>Each<wbr>Card<wbr>Type</code> |  | 5 |  |
| <code>Skipped<wbr>Part::<wbr>Untap<wbr>Step</code> |  | 5 |  |
| <code>Spell<wbr>Cost<wbr>Modifier::<wbr>Pay<wbr>To<wbr>Reduce</code> |  | 5 |  |
| <code>Stack<wbr>Trait::<wbr>Tap<wbr>Symbol<wbr>In<wbr>Cost</code> |  | 5 |  |
| <code>Sticker<wbr>Measure::<wbr>Unique<wbr>Vowels</code> |  | 5 |  |
| <code>Targeting<wbr>Kind::<wbr>Ability</code> |  | 5 |  |
| <code>Turn<wbr>Window::<wbr>After<wbr>Blockers<wbr>Declared</code> |  | 5 |  |
| <code>Turn<wbr>Window::<wbr>Before<wbr>Blockers<wbr>Declared</code> |  | 5 |  |
| <code>Value<wbr>Kind::<wbr>Direction</code> |  | 5 |  |
| <code>Activation<wbr>Grant::<wbr>As<wbr>Though<wbr>Haste</code> |  | 4 |  |
| <code>Activation<wbr>Grant::<wbr>Instant<wbr>Speed<wbr>During</code> |  | 4 |  |
| <code>Activation<wbr>Rule::<wbr>Restrict<wbr>Mana</code> |  | 4 |  |
| <code>Battlefield<wbr>State::<wbr>Attached<wbr>To<wbr>Player</code> |  | 4 |  |
| <code>Battlefield<wbr>State::<wbr>Blocking</code> |  | 4 |  |
| <code>Battlefield<wbr>State::<wbr>Face<wbr>Down</code> |  | 4 |  |
| <code>Battlefield<wbr>State::<wbr>Face<wbr>Down<wbr>As</code> |  | 4 |  |
| <code>Cast<wbr>Cost::<wbr>Prowl</code> |  | 4 |  |
| <code>Cast<wbr>Cost::<wbr>Sneak</code> |  | 4 |  |
| <code>Change::<wbr>Remove<wbr>Supertype</code> |  | 4 | 1 |
| <code>Condition::<wbr>Chose<wbr>Extreme</code> |  | 4 |  |
| <code>Condition::<wbr>Its<wbr>Night</code> |  | 4 |  |
| <code>Condition::<wbr>Ring<wbr>Bearer<wbr>Chosen</code> |  | 4 |  |
| <code>Cost<wbr>Keyword::<wbr>Forage</code> |  | 4 |  |
| <code>Cost<wbr>Part::<wbr>Mana<wbr>Cost<wbr>Reduced</code> |  | 4 |  |
| <code>Cost<wbr>Part::<wbr>Object<wbr>Action</code> |  | 4 |  |
| <code>Cost<wbr>Part::<wbr>Reveal<wbr>Choice</code> |  | 4 |  |
| <code>Counter<wbr>Change::<wbr>Last<wbr>Removed</code> |  | 4 |  |
| <code>Counter<wbr>Copies::<wbr>One<wbr>Of<wbr>Each<wbr>Kind</code> |  | 4 |  |
| <code>Counter<wbr>Name::<wbr>Blood<wbr>Counter</code> |  | 4 |  |
| <code>Damage<wbr>Kind::<wbr>Excess</code> |  | 4 |  |
| <code>Destination::<wbr>Owners<wbr>Battlefield</code> |  | 4 |  |
| <code>Destination::<wbr>Owners<wbr>Library<wbr>Bottom</code> |  | 4 |  |
| <code>Distinct<wbr>Property::<wbr>Counter<wbr>Types</code> |  | 4 |  |
| <code>Draft<wbr>Note<wbr>Kind::<wbr>Number</code> |  | 4 |  |
| <code>Duration::<wbr>Until<wbr>Event</code> |  | 4 |  |
| <code>Earlier<wbr>Objects::<wbr>Discarded</code> |  | 4 |  |
| <code>Effect<wbr>Subject::<wbr>Each<wbr>Spell</code> |  | 4 |  |
| <code>Event<wbr>Change::<wbr>Replace<wbr>Mana</code> |  | 4 |  |
| <code>Event<wbr>Change::<wbr>Roll<wbr>Extra<wbr>Die</code> |  | 4 |  |
| <code>Event<wbr>Spec::<wbr>Spell<wbr>Or<wbr>Activation</code> |  | 4 |  |
| <code>Expr::<wbr>Event<wbr>Activation<wbr>X</code> |  | 4 |  |
| <code>Expr::<wbr>Minimum</code> |  | 4 |  |
| <code>Expr::<wbr>Noted</code> |  | 4 |  |
| <code>Expr::<wbr>Performed<wbr>Total</code> |  | 4 |  |
| <code>Expr::<wbr>Times<wbr>Activated<wbr>This<wbr>Turn</code> |  | 4 |  |
| <code>Game<wbr>Decision::<wbr>Which<wbr>Creatures<wbr>Block</code> |  | 4 |  |
| <code>Game<wbr>Value::<wbr>Life<wbr>Paid</code> |  | 4 |  |
| <code>Keyword<wbr>Action::<wbr>Forage</code> |  | 4 |  |
| <code>Keyword<wbr>Family::<wbr>Morph</code> |  | 4 |  |
| <code>Library<wbr>Chooser::<wbr>Players</code> |  | 4 | 1 |
| <code>Mana<wbr>Cost<wbr>Portion::<wbr>All</code> |  | 4 |  |
| <code>Mana<wbr>Purpose::<wbr>Turn<wbr>Face<wbr>Up</code> |  | 4 |  |
| <code>Mana<wbr>Purpose::<wbr>XCost</code> |  | 4 |  |
| <code>Mana<wbr>Use::<wbr>All</code> |  | 4 |  |
| <code>Mana<wbr>Use::<wbr>Spent<wbr>On</code> |  | 4 | 2 |
| <code>Mode<wbr>Picking::<wbr>Random</code> |  | 4 |  |
| <code>Object<wbr>Event::<wbr>Countered</code> |  | 4 |  |
| <code>Object<wbr>Event::<wbr>Crewed</code> |  | 4 |  |
| <code>Object<wbr>Event::<wbr>Explores</code> |  | 4 | 2 |
| <code>Object<wbr>Event::<wbr>Phases<wbr>In</code> |  | 4 |  |
| <code>Object<wbr>Filter::<wbr>Created<wbr>With</code> |  | 4 |  |
| <code>Object<wbr>Filter::<wbr>Exiled<wbr>By</code> |  | 4 |  |
| <code>Object<wbr>Filter::<wbr>Made<wbr>By</code> |  | 4 |  |
| <code>Object<wbr>Filter::<wbr>Protected<wbr>By</code> |  | 4 |  |
| <code>Object<wbr>Filter::<wbr>Shares<wbr>Color<wbr>With<wbr>Any</code> |  | 4 | 1 |
| <code>Object<wbr>Filter::<wbr>Shares<wbr>Name<wbr>With<wbr>Another</code> |  | 4 |  |
| <code>Object<wbr>Keyword<wbr>Action::<wbr>Detain</code> |  | 4 |  |
| <code>Object<wbr>Ref::<wbr>Ring<wbr>Bearer</code> |  | 4 |  |
| <code>Object<wbr>Set::<wbr>From<wbr>History</code> |  | 4 |  |
| <code>Operand::<wbr>Term[Cards<wbr>In<wbr>Oracle/Is<wbr>Supertype]</code> |  | 4 |  |
| <code>Operand::<wbr>Term[Cards<wbr>In<wbr>Oracle/Not]</code> |  | 4 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Any<wbr>Landwalk]</code> |  | 4 |  |
| <code>Operand::<wbr>Term[Exiled<wbr>Card<wbr>Effect/Is<wbr>Plotted]</code> |  | 4 |  |
| <code>Operand::<wbr>Term[Group<wbr>Filter/Total<wbr>Mana<wbr>Value<wbr>Is]</code> |  | 4 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Decrease<wbr>Mana<wbr>Cost<wbr>X]</code> |  | 4 |  |
| <code>Operand::<wbr>Vocabulary[Creature<wbr>Type/Kithkin]</code> |  | 4 |  |
| <code>Operand::<wbr>Vocabulary[Draft<wbr>Action/Note<wbr>Number<wbr>Of<wbr>Cards<wbr>Drafted<wbr>This<wbr>Round]</code> |  | 4 |  |
| <code>Operand::<wbr>Vocabulary[Land<wbr>Type/Mountain]</code> |  | 4 |  |
| <code>Operation::<wbr>Choose<wbr>And<wbr>Pay</code> |  | 4 |  |
| <code>Operation::<wbr>Delayed<wbr>Unless<wbr>Paid</code> |  | 4 |  |
| <code>Operation::<wbr>Guess</code> |  | 4 |  |
| <code>Operation::<wbr>Pick<wbr>From<wbr>Hand</code> |  | 4 |  |
| <code>Operation::<wbr>Put<wbr>Chosen<wbr>Counters</code> |  | 4 |  |
| <code>Operation::<wbr>Put<wbr>Counters<wbr>Each</code> |  | 4 |  |
| <code>Operation::<wbr>Take<wbr>Spell</code> |  | 4 |  |
| <code>Partner<wbr>Kind::<wbr>Survivors</code> |  | 4 |  |
| <code>Play<wbr>Cost::<wbr>Using</code> |  | 4 |  |
| <code>Player<wbr>Action::<wbr>Attack<wbr>With</code> |  | 4 |  |
| <code>Player<wbr>Action::<wbr>Receive<wbr>Counters</code> |  | 4 |  |
| <code>Player<wbr>Event::<wbr>Becomes<wbr>Monarch</code> |  | 4 |  |
| <code>Player<wbr>Event::<wbr>Completes<wbr>Dungeon</code> |  | 4 |  |
| <code>Player<wbr>Event::<wbr>Gets<wbr>Energy</code> |  | 4 | 1 |
| <code>Player<wbr>Event::<wbr>Plays<wbr>Card</code> |  | 4 |  |
| <code>Player<wbr>Event::<wbr>Proliferates</code> |  | 4 | 1 |
| <code>Player<wbr>Event::<wbr>Puts<wbr>Onto<wbr>Battlefield</code> |  | 4 |  |
| <code>Player<wbr>Event::<wbr>Shuffles</code> |  | 4 |  |
| <code>Player<wbr>Event::<wbr>Taps<wbr>Permanent</code> |  | 4 |  |
| <code>Player<wbr>Keyword::<wbr>Shroud</code> |  | 4 |  |
| <code>Player<wbr>Number::<wbr>Turns<wbr>Begun</code> |  | 4 |  |
| <code>Player<wbr>Pair<wbr>Action::<wbr>Exchange<wbr>Life</code> |  | 4 |  |
| <code>Player<wbr>Ref::<wbr>Holder</code> |  | 4 |  |
| <code>Player<wbr>Rule::<wbr>Additional<wbr>Vote</code> |  | 4 |  |
| <code>Player<wbr>Rule::<wbr>Spend<wbr>Color<wbr>As</code> |  | 4 |  |
| <code>Player<wbr>Set::<wbr>Scoped</code> |  | 4 |  |
| <code>Player<wbr>State::<wbr>Poisoned</code> |  | 4 |  |
| <code>Prior<wbr>Outcome::<wbr>Guessed<wbr>Wrong</code> |  | 4 |  |
| <code>Replaced<wbr>Player<wbr>Event::<wbr>Begin<wbr>Extra<wbr>Turn</code> |  | 4 |  |
| <code>Replaced<wbr>Player<wbr>Event::<wbr>Lose<wbr>Game</code> |  | 4 |  |
| <code>Rule<wbr>Change::<wbr>Blocks<wbr>Despite</code> |  | 4 |  |
| <code>Rule<wbr>Change::<wbr>Cant<wbr>Attack<wbr>Defender<wbr>If</code> |  | 4 |  |
| <code>Rule<wbr>Change::<wbr>Targetable<wbr>Despite</code> |  | 4 |  |
| <code>Targeting<wbr>Keyword::<wbr>Hexproof</code> |  | 4 |  |
| <code>Value<wbr>Kind::<wbr>Filter</code> |  | 4 |  |
| <code>Ability::<wbr>Cost<wbr>Options</code> |  | 3 |  |
| <code>Ability::<wbr>Pay<wbr>To<wbr>Ignore</code> |  | 3 |  |
| <code>Activation<wbr>Cost<wbr>Change::<wbr>Additional</code> |  | 3 |  |
| <code>Activation<wbr>Grant::<wbr>Instant<wbr>Speed</code> |  | 3 |  |
| <code>Added<wbr>Phases::<wbr>Upkeep</code> |  | 3 |  |
| <code>As<wbr>Event::<wbr>Enters<wbr>Or<wbr>Turns<wbr>Face<wbr>Up</code> |  | 3 |  |
| <code>As<wbr>Event::<wbr>Turns<wbr>Face<wbr>Up</code> |  | 3 |  |
| <code>Battlefield<wbr>State::<wbr>Changes<wbr>Until</code> |  | 3 |  |
| <code>Battlefield<wbr>State::<wbr>Choose<wbr>Changes</code> |  | 3 |  |
| <code>Card<wbr>Type<wbr>Domain::<wbr>All</code> |  | 3 |  |
| <code>Cast<wbr>Cost::<wbr>Surge</code> |  | 3 |  |
| <code>Change::<wbr>Continuing</code> |  | 3 |  |
| <code>Change::<wbr>Remove<wbr>All<wbr>Land<wbr>Types</code> |  | 3 |  |
| <code>Coin<wbr>Count<wbr>Source::<wbr>Receipt</code> |  | 3 |  |
| <code>Coin<wbr>Outcome::<wbr>Tails</code> |  | 3 |  |
| <code>Combat<wbr>Change::<wbr>Assign<wbr>Attack</code> |  | 3 |  |
| <code>Combat<wbr>Change::<wbr>Only<wbr>Attackers</code> |  | 3 |  |
| <code>Condition::<wbr>Coin<wbr>Came<wbr>Up</code> |  | 3 |  |
| <code>Condition::<wbr>First<wbr>Draw<wbr>In<wbr>Own<wbr>Draw<wbr>Step</code> |  | 3 |  |
| <code>Condition::<wbr>Gift<wbr>Promised</code> |  | 3 |  |
| <code>Condition::<wbr>Voted<wbr>As</code> |  | 3 |  |
| <code>Copy<wbr>Exception::<wbr>Add<wbr>Artifact<wbr>Types</code> |  | 3 |  |
| <code>Copy<wbr>Exception::<wbr>If<wbr>Permanent<wbr>Spell</code> |  | 3 |  |
| <code>Cost<wbr>Part::<wbr>Mana<wbr>XBounded</code> |  | 3 |  |
| <code>Costed<wbr>Keyword::<wbr>Blitz</code> |  | 3 |  |
| <code>Costed<wbr>Keyword::<wbr>Cycling</code> |  | 3 |  |
| <code>Costed<wbr>Keyword::<wbr>Equip</code> |  | 3 |  |
| <code>Counter<wbr>Name::<wbr>Coin<wbr>Counter</code> |  | 3 |  |
| <code>Counter<wbr>Name::<wbr>Corpse<wbr>Counter</code> |  | 3 |  |
| <code>Counter<wbr>Name::<wbr>Doom<wbr>Counter</code> |  | 3 |  |
| <code>Counter<wbr>Name::<wbr>Feather<wbr>Counter</code> |  | 3 |  |
| <code>Counter<wbr>Name::<wbr>Haste<wbr>Counter</code> |  | 3 |  |
| <code>Counter<wbr>Name::<wbr>Hit<wbr>Counter</code> |  | 3 |  |
| <code>Counter<wbr>Name::<wbr>Infection<wbr>Counter</code> |  | 3 |  |
| <code>Counter<wbr>Name::<wbr>Level<wbr>Counter</code> |  | 3 |  |
| <code>Counter<wbr>Name::<wbr>Luck<wbr>Counter</code> |  | 3 |  |
| <code>Counter<wbr>Name::<wbr>Plague<wbr>Counter</code> |  | 3 |  |
| <code>Counter<wbr>Name::<wbr>Pressure<wbr>Counter</code> |  | 3 |  |
| <code>Counter<wbr>Name::<wbr>Slime<wbr>Counter</code> |  | 3 |  |
| <code>Counter<wbr>Name::<wbr>Stash<wbr>Counter</code> |  | 3 |  |
| <code>Counter<wbr>Name::<wbr>Study<wbr>Counter</code> |  | 3 |  |
| <code>Counter<wbr>Name::<wbr>Tide<wbr>Counter</code> |  | 3 |  |
| <code>Counter<wbr>Name::<wbr>Wish<wbr>Counter</code> |  | 3 |  |
| <code>Counter<wbr>Source::<wbr>Event<wbr>Put</code> |  | 3 |  |
| <code>Counter<wbr>Step::<wbr>Put<wbr>That<wbr>Kind</code> |  | 3 |  |
| <code>Delayed<wbr>Start::<wbr>Players<wbr>Next<wbr>Turn</code> |  | 3 |  |
| <code>Designation::<wbr>Monarch</code> |  | 3 |  |
| <code>Destination::<wbr>Owners<wbr>Graveyard</code> |  | 3 |  |
| <code>Destination::<wbr>Owners<wbr>Library<wbr>Top</code> |  | 3 |  |
| <code>Dice<wbr>Measure::<wbr>Result</code> |  | 3 |  |
| <code>Distinct<wbr>Property::<wbr>Controllers</code> |  | 3 |  |
| <code>Distinct<wbr>Property::<wbr>Land<wbr>Types</code> |  | 3 |  |
| <code>Distinct<wbr>Property::<wbr>Permanent<wbr>Types</code> |  | 3 |  |
| <code>Draft<wbr>Note<wbr>Kind::<wbr>Exiled</code> |  | 3 |  |
| <code>Draft<wbr>Note<wbr>Kind::<wbr>Name</code> |  | 3 |  |
| <code>Duration::<wbr>Until<wbr>Another<wbr>Exiled</code> |  | 3 |  |
| <code>Earlier<wbr>Objects::<wbr>Unattached</code> |  | 3 |  |
| <code>Event<wbr>Change::<wbr>Add<wbr>Mana</code> |  | 3 |  |
| <code>Event<wbr>Change::<wbr>Prevent<wbr>All<wbr>But<wbr>Damage</code> |  | 3 |  |
| <code>Event<wbr>Spec::<wbr>Attacks<wbr>With</code> |  | 3 |  |
| <code>Event<wbr>Spec::<wbr>Causes<wbr>Trigger</code> |  | 3 |  |
| <code>Event<wbr>Spec::<wbr>Tapped<wbr>For<wbr>Mana<wbr>Of</code> |  | 3 |  |
| <code>Exchange<wbr>Kind::<wbr>Zones</code> |  | 3 |  |
| <code>Game<wbr>Value::<wbr>Most<wbr>Discarded<wbr>This<wbr>Way</code> |  | 3 |  |
| <code>Game<wbr>Value::<wbr>Winning<wbr>Bid</code> |  | 3 |  |
| <code>History<wbr>Measure::<wbr>Distinct<wbr>Sources</code> |  | 3 |  |
| <code>Keyword<wbr>Action::<wbr>Become<wbr>Blocked</code> |  | 3 |  |
| <code>Keyword<wbr>Action::<wbr>Become<wbr>Night</code> |  | 3 |  |
| <code>Keyword<wbr>Action::<wbr>Choose<wbr>Protection</code> |  | 3 |  |
| <code>Keyword<wbr>Action::<wbr>Lose<wbr>Unspent<wbr>Mana</code> |  | 3 |  |
| <code>Keyword<wbr>Action::<wbr>Prepare</code> |  | 3 |  |
| <code>Keyword<wbr>Action::<wbr>Saddle</code> |  | 3 |  |
| <code>Keyword<wbr>Family::<wbr>Convoke</code> |  | 3 |  |
| <code>Keyword<wbr>Family::<wbr>Disturb</code> |  | 3 |  |
| <code>Mana<wbr>Payment<wbr>Filter::<wbr>Colors</code> |  | 3 |  |
| <code>Mana<wbr>Purpose::<wbr>Ability<wbr>Keyword</code> |  | 3 |  |
| <code>Mode<wbr>Chooser::<wbr>One<wbr>Of</code> |  | 3 |  |
| <code>Moment::<wbr>Turn<wbr>Began</code> |  | 3 |  |
| <code>Number<wbr>Test::<wbr>Any<wbr>Property</code> |  | 3 |  |
| <code>Object<wbr>Action::<wbr>Be<wbr>Attached<wbr>By</code> |  | 3 |  |
| <code>Object<wbr>Action::<wbr>Copy</code> |  | 3 |  |
| <code>Object<wbr>Action::<wbr>Crew</code> |  | 3 |  |
| <code>Object<wbr>Action::<wbr>Untap</code> |  | 3 |  |
| <code>Object<wbr>Event::<wbr>Connives</code> |  | 3 | 1 |
| <code>Object<wbr>Event::<wbr>Destroyed</code> |  | 3 |  |
| <code>Object<wbr>Event::<wbr>Fights</code> |  | 3 |  |
| <code>Object<wbr>Event::<wbr>Mutates</code> |  | 3 | 2 |
| <code>Object<wbr>Event::<wbr>Phases<wbr>Out</code> |  | 3 |  |
| <code>Object<wbr>Filter::<wbr>Banded<wbr>With</code> |  | 3 |  |
| <code>Object<wbr>Filter::<wbr>Nth<wbr>Chosen</code> |  | 3 |  |
| <code>Object<wbr>Filter::<wbr>Shares<wbr>Most<wbr>Common<wbr>Color</code> |  | 3 |  |
| <code>Object<wbr>Filter::<wbr>Targetable<wbr>By</code> |  | 3 |  |
| <code>Object<wbr>History::<wbr>Milled</code> |  | 3 |  |
| <code>Object<wbr>Keyword<wbr>Action::<wbr>Airbend</code> |  | 3 |  |
| <code>Object<wbr>Keyword<wbr>Action::<wbr>Transform</code> |  | 3 |  |
| <code>Object<wbr>Ref::<wbr>Chosen</code> |  | 3 |  |
| <code>Object<wbr>Ref::<wbr>Haunted<wbr>By</code> |  | 3 |  |
| <code>Object<wbr>Ref::<wbr>Scoped</code> |  | 3 |  |
| <code>Object<wbr>Ref::<wbr>Source<wbr>Of</code> |  | 3 |  |
| <code>Object<wbr>State::<wbr>Foretold</code> |  | 3 |  |
| <code>Object<wbr>State::<wbr>Most<wbr>Votes</code> |  | 3 |  |
| <code>Object<wbr>State::<wbr>Power<wbr>Above<wbr>Base</code> |  | 3 |  |
| <code>Object<wbr>State::<wbr>Power<wbr>Equals<wbr>Toughness</code> |  | 3 |  |
| <code>Object<wbr>State::<wbr>Transformed</code> |  | 3 |  |
| <code>Operand::<wbr>Duration</code> |  | 3 |  |
| <code>Operand::<wbr>Recipients</code> |  | 3 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Fear]</code> |  | 3 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Shroud]</code> |  | 3 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Triggered<wbr>Ability]</code> |  | 3 |  |
| <code>Operand::<wbr>Term[Companion/All<wbr>Cards<wbr>Pass<wbr>Filter]</code> |  | 3 |  |
| <code>Operand::<wbr>Term[Companion/Each<wbr>Card<wbr>Passes<wbr>Filter]</code> |  | 3 |  |
| <code>Operand::<wbr>Term[Deck<wbr>Building<wbr>Action/Choose<wbr>AColor]</code> |  | 3 |  |
| <code>Operand::<wbr>Term[Enter<wbr>Flag/Enters<wbr>With<wbr>Number<wbr>Counters]</code> |  | 3 |  |
| <code>Operand::<wbr>Term[Pregame<wbr>Action/May<wbr>Actions]</code> |  | 3 |  |
| <code>Operand::<wbr>Term[Pregame<wbr>Action/Reveal<wbr>Card<wbr>From<wbr>Deck]</code> |  | 3 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Add<wbr>Ability]</code> |  | 3 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Casualty]</code> |  | 3 |  |
| <code>Operand::<wbr>Vocabulary[Card<wbr>Type/Enchantment]</code> |  | 3 |  |
| <code>Operation::<wbr>Bid</code> |  | 3 |  |
| <code>Operation::<wbr>Copy<wbr>Each</code> |  | 3 |  |
| <code>Operation::<wbr>Discard<wbr>All<wbr>But</code> |  | 3 | 1 |
| <code>Operation::<wbr>Each<wbr>Counter<wbr>Kind</code> |  | 3 |  |
| <code>Operation::<wbr>Each<wbr>Player</code> |  | 3 |  |
| <code>Operation::<wbr>Exile<wbr>Library<wbr>Until</code> |  | 3 |  |
| <code>Pair<wbr>Event::<wbr>Becomes<wbr>Unattached<wbr>From</code> |  | 3 |  |
| <code>Player<wbr>Action::<wbr>Pay<wbr>Life</code> |  | 3 |  |
| <code>Player<wbr>Action::<wbr>Search<wbr>Libraries</code> |  | 3 |  |
| <code>Player<wbr>Event::<wbr>Finish<wbr>Voting</code> |  | 3 |  |
| <code>Player<wbr>Event::<wbr>Plays<wbr>Land<wbr>From<wbr>Exile</code> |  | 3 |  |
| <code>Player<wbr>Event::<wbr>Visits<wbr>Attraction</code> |  | 3 |  |
| <code>Player<wbr>Number::<wbr>Attractions<wbr>Visited<wbr>This<wbr>Turn</code> |  | 3 |  |
| <code>Player<wbr>Number::<wbr>Unspent<wbr>Mana</code> |  | 3 |  |
| <code>Player<wbr>Ref::<wbr>Defending<wbr>Player</code> |  | 3 |  |
| <code>Player<wbr>Ref::<wbr>Named</code> |  | 3 |  |
| <code>Player<wbr>Ref::<wbr>Performer</code> |  | 3 |  |
| <code>Player<wbr>Rule::<wbr>Attack<wbr>Only</code> |  | 3 |  |
| <code>Player<wbr>Rule::<wbr>Dice<wbr>Change</code> |  | 3 |  |
| <code>Player<wbr>Rule::<wbr>Targets<wbr>Must<wbr>Include</code> |  | 3 |  |
| <code>Player<wbr>State::<wbr>Possible<wbr>Defender</code> |  | 3 |  |
| <code>Prior<wbr>Player::<wbr>Winning<wbr>Bidder</code> |  | 3 |  |
| <code>Recipients::<wbr>Chosen</code> |  | 3 |  |
| <code>Reflexive<wbr>When::<wbr>Regenerates</code> |  | 3 |  |
| <code>Reflexive<wbr>When::<wbr>You<wbr>Do</code> |  | 3 |  |
| <code>Replaced<wbr>Player<wbr>Event::<wbr>Roll<wbr>Dice</code> |  | 3 |  |
| <code>Rule<wbr>Change::<wbr>Attach<wbr>Only<wbr>To</code> |  | 3 |  |
| <code>Rule<wbr>Change::<wbr>Attack<wbr>Drags</code> |  | 3 |  |
| <code>Rule<wbr>Change::<wbr>Blocks<wbr>Only<wbr>If</code> |  | 3 |  |
| <code>Rule<wbr>Change::<wbr>Tap<wbr>Cost<wbr>Uses<wbr>Toughness</code> |  | 3 |  |
| <code>Seat<wbr>Side::<wbr>Next</code> |  | 3 |  |
| <code>Seat<wbr>Side::<wbr>Right</code> |  | 3 |  |
| <code>Selection<wbr>Constraint::<wbr>Named<wbr>After<wbr>One<wbr>Each</code> |  | 3 |  |
| <code>Skipped<wbr>Part::<wbr>Combat<wbr>Phase</code> |  | 3 |  |
| <code>Skipped<wbr>Part::<wbr>Draw<wbr>Step</code> |  | 3 |  |
| <code>Spell<wbr>Timing::<wbr>Own<wbr>Turn<wbr>Only</code> |  | 3 |  |
| <code>Stack<wbr>Trait::<wbr>XIn<wbr>Cost</code> |  | 3 |  |
| <code>Sticker<wbr>Kind::<wbr>Name</code> |  | 3 |  |
| <code>Turn<wbr>Window::<wbr>End<wbr>Step</code> |  | 3 |  |
| <code>Turn<wbr>Window::<wbr>Main<wbr>Phase</code> |  | 3 |  |
| <code>Value<wbr>Kind::<wbr>Recipient</code> |  | 3 |  |
| <code>Ability::<wbr>Counts<wbr>As<wbr>Named</code> |  | 2 |  |
| <code>Ability<wbr>Keyword::<wbr>Ninjutsu</code> |  | 2 |  |
| <code>Activation<wbr>Grant::<wbr>Additional<wbr>Times</code> |  | 2 |  |
| <code>Activation<wbr>Grant::<wbr>At<wbr>Least<wbr>Each<wbr>Turn</code> |  | 2 |  |
| <code>Activation<wbr>Rule::<wbr>Any<wbr>Time<wbr>Of<wbr>Instant</code> |  | 2 |  |
| <code>Added<wbr>Phases::<wbr>Beginning</code> |  | 2 |  |
| <code>As<wbr>Event::<wbr>Becomes<wbr>Attached<wbr>To</code> |  | 2 |  |
| <code>Attack<wbr>Check::<wbr>Summoning<wbr>Sickness</code> |  | 2 |  |
| <code>Ballot::<wbr>Objects</code> |  | 2 |  |
| <code>Ballot::<wbr>Players</code> |  | 2 |  |
| <code>Battlefield<wbr>State::<wbr>Counters<wbr>Of</code> |  | 2 |  |
| <code>Block<wbr>Evasion::<wbr>Shadow</code> |  | 2 |  |
| <code>Cast<wbr>Cost::<wbr>Spectacle</code> |  | 2 |  |
| <code>Cast<wbr>Cost::<wbr>Web<wbr>Slinging</code> |  | 2 |  |
| <code>Casting<wbr>Rule::<wbr>Prohibit<wbr>Targets</code> |  | 2 |  |
| <code>Change::<wbr>Remove<wbr>Subtype</code> |  | 2 |  |
| <code>Coin<wbr>Repetition::<wbr>Count</code> |  | 2 |  |
| <code>Combat<wbr>Change::<wbr>Block</code> |  | 2 |  |
| <code>Condition::<wbr>Noted<wbr>For<wbr>Draft</code> |  | 2 |  |
| <code>Condition::<wbr>Value<wbr>Chosen</code> |  | 2 |  |
| <code>Condition::<wbr>Value<wbr>Chosen<wbr>Is</code> |  | 2 |  |
| <code>Copy<wbr>Exception::<wbr>Set<wbr>Artifact<wbr>Types</code> |  | 2 |  |
| <code>Cost<wbr>Part::<wbr>Each<wbr>Player<wbr>Action</code> |  | 2 |  |
| <code>Cost<wbr>Part::<wbr>Energy<wbr>One<wbr>Or<wbr>More</code> |  | 2 |  |
| <code>Cost<wbr>Part::<wbr>Mana<wbr>Reduced<wbr>For<wbr>Each</code> |  | 2 |  |
| <code>Cost<wbr>Part::<wbr>Unattach<wbr>From</code> |  | 2 |  |
| <code>Costed<wbr>Keyword::<wbr>Foretell</code> |  | 2 |  |
| <code>Costed<wbr>Keyword::<wbr>Plot</code> |  | 2 |  |
| <code>Counter<wbr>Name::<wbr>Aim<wbr>Counter</code> |  | 2 |  |
| <code>Counter<wbr>Name::<wbr>Blaze<wbr>Counter</code> |  | 2 |  |
| <code>Counter<wbr>Name::<wbr>Blight<wbr>Counter</code> |  | 2 |  |
| <code>Counter<wbr>Name::<wbr>Collection<wbr>Counter</code> |  | 2 |  |
| <code>Counter<wbr>Name::<wbr>Defense<wbr>Counter</code> |  | 2 |  |
| <code>Counter<wbr>Name::<wbr>Delay<wbr>Counter</code> |  | 2 |  |
| <code>Counter<wbr>Name::<wbr>Devotion<wbr>Counter</code> |  | 2 |  |
| <code>Counter<wbr>Name::<wbr>Dream<wbr>Counter</code> |  | 2 |  |
| <code>Counter<wbr>Name::<wbr>Egg<wbr>Counter</code> |  | 2 |  |
| <code>Counter<wbr>Name::<wbr>Eon<wbr>Counter</code> |  | 2 |  |
| <code>Counter<wbr>Name::<wbr>Fate<wbr>Counter</code> |  | 2 |  |
| <code>Counter<wbr>Name::<wbr>Fetch<wbr>Counter</code> |  | 2 |  |
| <code>Counter<wbr>Name::<wbr>Fire<wbr>Counter</code> |  | 2 |  |
| <code>Counter<wbr>Name::<wbr>Fungus<wbr>Counter</code> |  | 2 |  |
| <code>Counter<wbr>Name::<wbr>Gold<wbr>Counter</code> |  | 2 |  |
| <code>Counter<wbr>Name::<wbr>Healing<wbr>Counter</code> |  | 2 |  |
| <code>Counter<wbr>Name::<wbr>Hone<wbr>Counter</code> |  | 2 |  |
| <code>Counter<wbr>Name::<wbr>Hour<wbr>Counter</code> |  | 2 |  |
| <code>Counter<wbr>Name::<wbr>Ingenuity<wbr>Counter</code> |  | 2 |  |
| <code>Counter<wbr>Name::<wbr>Memory<wbr>Counter</code> |  | 2 |  |
| <code>Counter<wbr>Name::<wbr>Point<wbr>Counter</code> |  | 2 |  |
| <code>Counter<wbr>Name::<wbr>Shadow<wbr>Counter</code> |  | 2 |  |
| <code>Counter<wbr>Name::<wbr>Void<wbr>Counter</code> |  | 2 |  |
| <code>Counter<wbr>Step::<wbr>Remove<wbr>That<wbr>Kind</code> |  | 2 |  |
| <code>Damage<wbr>Kind::<wbr>Excess<wbr>Noncombat</code> |  | 2 |  |
| <code>Damage<wbr>Rider::<wbr>Prevented</code> |  | 2 |  |
| <code>Deck<wbr>Rule::<wbr>Up<wbr>To<wbr>Copies</code> |  | 2 |  |
| <code>Dice<wbr>Ignore::<wbr>Chosen<wbr>By</code> |  | 2 |  |
| <code>Dice<wbr>Ignore::<wbr>Lowest</code> |  | 2 |  |
| <code>Dice<wbr>Measure::<wbr>Most<wbr>Equal</code> |  | 2 |  |
| <code>Dice<wbr>Measure::<wbr>Total</code> |  | 2 |  |
| <code>Distinct<wbr>Property::<wbr>Color<wbr>Pairs</code> |  | 2 |  |
| <code>Draft<wbr>Note<wbr>Kind::<wbr>Color</code> |  | 2 |  |
| <code>Draft<wbr>Note<wbr>Kind::<wbr>Removed</code> |  | 2 |  |
| <code>Duration::<wbr>Extra<wbr>Turn</code> |  | 2 |  |
| <code>Duration::<wbr>Through<wbr>Next<wbr>Turn</code> |  | 2 |  |
| <code>Earlier<wbr>Objects::<wbr>Found</code> |  | 2 |  |
| <code>Earlier<wbr>Objects::<wbr>Returned</code> |  | 2 |  |
| <code>Enchant<wbr>Hosts::<wbr>Graveyard<wbr>Cards</code> |  | 2 |  |
| <code>Event<wbr>Change::<wbr>Replace<wbr>Colored<wbr>Mana</code> |  | 2 |  |
| <code>Event<wbr>Spec::<wbr>Attack<wbr>Unblocked</code> |  | 2 |  |
| <code>Event<wbr>Spec::<wbr>Attacks<wbr>As<wbr>Group</code> |  | 2 |  |
| <code>Event<wbr>Spec::<wbr>Control<wbr>Changes</code> |  | 2 | 1 |
| <code>Event<wbr>Spec::<wbr>Object<wbr>Becomes</code> |  | 2 |  |
| <code>Event<wbr>Spec::<wbr>Pays<wbr>To<wbr>Activate</code> |  | 2 |  |
| <code>Exchange<wbr>Kind::<wbr>Life<wbr>Totals</code> |  | 2 |  |
| <code>Exchange<wbr>Kind::<wbr>Life<wbr>With<wbr>Toughness</code> |  | 2 |  |
| <code>Exchange<wbr>Kind::<wbr>Text<wbr>Boxes</code> |  | 2 |  |
| <code>Exile<wbr>Library<wbr>Stop::<wbr>Matching</code> |  | 2 |  |
| <code>Expr::<wbr>Chosen<wbr>Colors<wbr>Of</code> |  | 2 |  |
| <code>Expr::<wbr>Clamped<wbr>Damage</code> |  | 2 |  |
| <code>Expr::<wbr>Exponentiate</code> |  | 2 | 1 |
| <code>Expr::<wbr>Mana<wbr>Of</code> |  | 2 |  |
| <code>Game<wbr>Decision::<wbr>How<wbr>Creatures<wbr>Block</code> |  | 2 |  |
| <code>Game<wbr>Value::<wbr>Mana<wbr>Lost<wbr>This<wbr>Way</code> |  | 2 |  |
| <code>Game<wbr>Value::<wbr>Players<wbr>Who<wbr>Lost</code> |  | 2 |  |
| <code>Game<wbr>Value::<wbr>Resolutions<wbr>This<wbr>Turn</code> |  | 2 |  |
| <code>Hand<wbr>Pick::<wbr>Cast<wbr>Free</code> |  | 2 |  |
| <code>History<wbr>Measure::<wbr>Distinct</code> |  | 2 |  |
| <code>History<wbr>Measure::<wbr>Most<wbr>From<wbr>One<wbr>Source</code> |  | 2 |  |
| <code>History<wbr>Measure::<wbr>Property</code> |  | 2 |  |
| <code>Keyword<wbr>Action::<wbr>End<wbr>Combat</code> |  | 2 |  |
| <code>Keyword<wbr>Action::<wbr>Fateseal</code> |  | 2 |  |
| <code>Keyword<wbr>Action::<wbr>Harness</code> |  | 2 |  |
| <code>Keyword<wbr>Action::<wbr>Lock<wbr>Or<wbr>Unlock<wbr>Door</code> |  | 2 |  |
| <code>Keyword<wbr>Action::<wbr>Remaining<wbr>To<wbr>Bottom<wbr>At<wbr>Random</code> |  | 2 |  |
| <code>Keyword<wbr>Action::<wbr>Remove<wbr>From<wbr>Combat<wbr>Unblocking</code> |  | 2 |  |
| <code>Keyword<wbr>Action::<wbr>Roll<wbr>Keep<wbr>Highest</code> |  | 2 |  |
| <code>Keyword<wbr>Action::<wbr>Unprepare</code> |  | 2 |  |
| <code>Keyword<wbr>Action::<wbr>Visit<wbr>Attractions</code> |  | 2 |  |
| <code>Keyword<wbr>Cost<wbr>Change::<wbr>Increase</code> |  | 2 |  |
| <code>Keyword<wbr>Family::<wbr>Cascade</code> |  | 2 |  |
| <code>Keyword<wbr>Family::<wbr>Decayed</code> |  | 2 |  |
| <code>Keyword<wbr>Family::<wbr>Foretell</code> |  | 2 |  |
| <code>Keyword<wbr>Family::<wbr>Freerunning</code> |  | 2 |  |
| <code>Keyword<wbr>Family::<wbr>Kicker</code> |  | 2 |  |
| <code>Mana<wbr>Payment<wbr>Filter::<wbr>Produced<wbr>By</code> |  | 2 |  |
| <code>Mana<wbr>Purpose::<wbr>Cumulative<wbr>Upkeep</code> |  | 2 |  |
| <code>Moment::<wbr>Cast</code> |  | 2 |  |
| <code>Moment::<wbr>This<wbr>Spell<wbr>Cast</code> |  | 2 |  |
| <code>Movement<wbr>Destination::<wbr>Command<wbr>Zone</code> |  | 2 |  |
| <code>New<wbr>Targets::<wbr>Each<wbr>Legal</code> |  | 2 |  |
| <code>New<wbr>Targets::<wbr>Random</code> |  | 2 |  |
| <code>New<wbr>Targets::<wbr>To<wbr>Players</code> |  | 2 |  |
| <code>Note<wbr>Kind::<wbr>Player</code> |  | 2 |  |
| <code>Object<wbr>Action::<wbr>Phase<wbr>Out</code> |  | 2 |  |
| <code>Object<wbr>Action::<wbr>Transform</code> |  | 2 |  |
| <code>Object<wbr>Action::<wbr>Turn<wbr>Face<wbr>Up</code> |  | 2 |  |
| <code>Object<wbr>Event::<wbr>Becomes<wbr>Renowned</code> |  | 2 |  |
| <code>Object<wbr>Event::<wbr>Evolves</code> |  | 2 |  |
| <code>Object<wbr>Event::<wbr>Final<wbr>Chapter<wbr>Resolves</code> |  | 2 |  |
| <code>Object<wbr>Event::<wbr>Plotted</code> |  | 2 |  |
| <code>Object<wbr>Filter::<wbr>Chosen<wbr>By</code> |  | 2 |  |
| <code>Object<wbr>Filter::<wbr>Could<wbr>Produce</code> |  | 2 |  |
| <code>Object<wbr>Filter::<wbr>Name<wbr>First<wbr>Printed<wbr>In</code> |  | 2 |  |
| <code>Object<wbr>Filter::<wbr>Paired<wbr>With</code> |  | 2 |  |
| <code>Object<wbr>Filter::<wbr>Shares<wbr>Color<wbr>With<wbr>Mana</code> |  | 2 |  |
| <code>Object<wbr>History::<wbr>Died<wbr>Or<wbr>Put<wbr>From<wbr>Battlefield</code> |  | 2 |  |
| <code>Object<wbr>History::<wbr>Put<wbr>Into<wbr>Graveyard</code> |  | 2 |  |
| <code>Object<wbr>Keyword<wbr>Action::<wbr>Become<wbr>Blocked</code> |  | 2 |  |
| <code>Object<wbr>Keyword<wbr>Action::<wbr>Connive</code> |  | 2 |  |
| <code>Object<wbr>Keyword<wbr>Action::<wbr>Turn<wbr>Face<wbr>Down</code> |  | 2 |  |
| <code>Object<wbr>Keyword<wbr>Action::<wbr>Unattach</code> |  | 2 |  |
| <code>Object<wbr>Ref::<wbr>At<wbr>End</code> |  | 2 |  |
| <code>Object<wbr>Ref::<wbr>Chosen<wbr>By</code> |  | 2 |  |
| <code>Object<wbr>Set::<wbr>Exile<wbr>Until<wbr>Matches</code> |  | 2 |  |
| <code>Object<wbr>Set::<wbr>Targets<wbr>Of</code> |  | 2 |  |
| <code>Object<wbr>State::<wbr>Double<wbr>Faced</code> |  | 2 |  |
| <code>Object<wbr>State::<wbr>Harnessed</code> |  | 2 |  |
| <code>Object<wbr>State::<wbr>Mana<wbr>Spent<wbr>Below<wbr>Mana<wbr>Value</code> |  | 2 |  |
| <code>Object<wbr>State::<wbr>Ring<wbr>Bearer</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Attack<wbr>Assignment/Player]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Cards<wbr>In<wbr>Hand/And]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Cards<wbr>In<wbr>Hand/Is<wbr>Cardtype]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Cast<wbr>Modifier/XCant<wbr>Be<wbr>Zero]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Any<wbr>Bands<wbr>With<wbr>Others]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Loyalty<wbr>Ability]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Non<wbr>Mana<wbr>Ability]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/The<wbr>Chosen<wbr>Ability]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Companion/Each<wbr>Card<wbr>Passes<wbr>Group<wbr>Filter]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Cost<wbr>Player<wbr>Action/Gain<wbr>Life]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Creature<wbr>Type<wbr>Variable/The<wbr>Chosen<wbr>Creature<wbr>Type]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Enter<wbr>Flag/Enters<wbr>Tapped]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Exiled<wbr>Card<wbr>Effect/Add<wbr>Ability<wbr>If<wbr>It<wbr>Doesnt<wbr>Have<wbr>It]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Face<wbr>Up<wbr>Action/Put<wbr>Counters]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Face<wbr>Up<wbr>Action<wbr>Put<wbr>Counters/Number<wbr>Counters<wbr>Of<wbr>Type<wbr>On<wbr>Permanent]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Future<wbr>Player<wbr>Effect/May<wbr>Cast<wbr>Their<wbr>Next<wbr>Spell<wbr>This<wbr>Turn<wbr>As<wbr>Though<wbr>It<wbr>Had<wbr>Flash]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Future<wbr>Trigger/At<wbr>The<wbr>Beginning<wbr>Of<wbr>Players<wbr>Next<wbr>Draw<wbr>Step]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Future<wbr>Trigger/At<wbr>The<wbr>Beginning<wbr>Of<wbr>Players<wbr>Next<wbr>Upkeep]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Group<wbr>Filter/Total<wbr>Power<wbr>Is]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Land<wbr>Type<wbr>Variable/The<wbr>Second<wbr>Chosen<wbr>Land<wbr>Type]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Letter/Single<wbr>Letter]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Mana<wbr>Produce/Mana<wbr>Of<wbr>The<wbr>Chosen<wbr>Color]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Mana<wbr>Produce/Mana<wbr>Produce<wbr>C]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Pregame<wbr>Action/Exile<wbr>ADrafted<wbr>Card<wbr>Not<wbr>In<wbr>Deck]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Resolve<wbr>Action/Exile<wbr>Resolving<wbr>Spell]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Add<wbr>Ability<wbr>Until]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Convoke]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Replicate]</code> |  | 2 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Or<wbr>Permanent<wbr>Effect/Set<wbr>Color]</code> |  | 2 |  |
| <code>Operand::<wbr>Vocabulary[Card<wbr>Type/Instant]</code> |  | 2 |  |
| <code>Operand::<wbr>Vocabulary[Card<wbr>Type/Sorcery]</code> |  | 2 |  |
| <code>Operand::<wbr>Vocabulary[Creature<wbr>Type/Faerie]</code> |  | 2 |  |
| <code>Operand::<wbr>Vocabulary[Creature<wbr>Type/Giant]</code> |  | 2 |  |
| <code>Operand::<wbr>Vocabulary[Creature<wbr>Type/Treefolk]</code> |  | 2 |  |
| <code>Operand::<wbr>Vocabulary[Draft<wbr>Action/Player<wbr>To<wbr>Right<wbr>Chooses<wbr>AColor_You<wbr>Choose<wbr>AColor_Player<wbr>To<wbr>Left<wbr>Chooses<wbr>AColor]</code> |  | 2 |  |
| <code>Operand::<wbr>Vocabulary[Mana<wbr>Produce<wbr>Symbol/Mana<wbr>Produce<wbr>C]</code> |  | 2 |  |
| <code>Operand::<wbr>Vocabulary[Permanent<wbr>Rule/Attacks<wbr>Each<wbr>Combat<wbr>If<wbr>Able]</code> |  | 2 |  |
| <code>Operation::<wbr>Draw<wbr>Then<wbr>Discard</code> |  | 2 | 2 |
| <code>Operation::<wbr>In<wbr>Order</code> |  | 2 |  |
| <code>Operation::<wbr>Limit<wbr>X</code> |  | 2 |  |
| <code>Operation::<wbr>Remove<wbr>Marked<wbr>Damage</code> |  | 2 |  |
| <code>Operation::<wbr>Reveal<wbr>Until<wbr>Group</code> |  | 2 |  |
| <code>Operation::<wbr>Set<wbr>X</code> |  | 2 |  |
| <code>Pair<wbr>Event::<wbr>Transforms<wbr>Into</code> |  | 2 |  |
| <code>Partner<wbr>Kind::<wbr>Father<wbr>And<wbr>Son</code> |  | 2 |  |
| <code>Play<wbr>Limit::<wbr>One<wbr>Per<wbr>Card<wbr>Type</code> |  | 2 |  |
| <code>Player<wbr>Action::<wbr>Cast<wbr>Outside</code> |  | 2 |  |
| <code>Player<wbr>Action::<wbr>Lose<wbr>Life</code> |  | 2 |  |
| <code>Player<wbr>Event::<wbr>Clashes</code> |  | 2 |  |
| <code>Player<wbr>Event::<wbr>Collects<wbr>Evidence</code> |  | 2 |  |
| <code>Player<wbr>Event::<wbr>Plays<wbr>Card<wbr>From<wbr>Exile</code> |  | 2 |  |
| <code>Player<wbr>Event::<wbr>Puts<wbr>Sticker</code> |  | 2 |  |
| <code>Player<wbr>Event::<wbr>Rolls<wbr>To<wbr>Visit</code> |  | 2 |  |
| <code>Player<wbr>Event::<wbr>Turns<wbr>Face<wbr>Up</code> |  | 2 |  |
| <code>Player<wbr>Event::<wbr>Wins<wbr>Clash</code> |  | 2 |  |
| <code>Player<wbr>History::<wbr>Attacked<wbr>Player</code> |  | 2 |  |
| <code>Player<wbr>History::<wbr>Cycled</code> |  | 2 |  |
| <code>Player<wbr>Number::<wbr>Ring<wbr>Temptations</code> |  | 2 |  |
| <code>Player<wbr>Ref::<wbr>Clash<wbr>Opponent</code> |  | 2 |  |
| <code>Player<wbr>Ref::<wbr>Mode<wbr>Chooser</code> |  | 2 |  |
| <code>Player<wbr>Rule::<wbr>Keyword<wbr>Access</code> |  | 2 |  |
| <code>Player<wbr>Rule::<wbr>Targetable<wbr>Despite</code> |  | 2 |  |
| <code>Player<wbr>State::<wbr>Received<wbr>AVote</code> |  | 2 |  |
| <code>Prior<wbr>Outcome::<wbr>Cost<wbr>Paid</code> |  | 2 |  |
| <code>Prior<wbr>Outcome::<wbr>Tapped<wbr>For<wbr>Attacking</code> |  | 2 |  |
| <code>Prior<wbr>Outcome::<wbr>Won<wbr>Clash</code> |  | 2 |  |
| <code>Prior<wbr>Player::<wbr>Granted<wbr>By</code> |  | 2 |  |
| <code>Prior<wbr>Player::<wbr>Remembered</code> |  | 2 |  |
| <code>Reflexive<wbr>When::<wbr>Excess<wbr>Damage</code> |  | 2 |  |
| <code>Replaced<wbr>Player<wbr>Event::<wbr>Draw<wbr>Cards</code> |  | 2 |  |
| <code>Replaced<wbr>Player<wbr>Event::<wbr>Get<wbr>Energy</code> |  | 2 |  |
| <code>Replaced<wbr>Player<wbr>Event::<wbr>Lose<wbr>Life</code> |  | 2 |  |
| <code>Replaced<wbr>Player<wbr>Event::<wbr>Mill</code> |  | 2 |  |
| <code>Replaced<wbr>Player<wbr>Event::<wbr>Scry</code> |  | 2 |  |
| <code>Replacement<wbr>Event::<wbr>Caused</code> |  | 2 |  |
| <code>Rule<wbr>Change::<wbr>Assign<wbr>Damage<wbr>To</code> |  | 2 |  |
| <code>Rule<wbr>Change::<wbr>Blocked<wbr>By<wbr>Defender</code> |  | 2 |  |
| <code>Seat<wbr>Side::<wbr>Left</code> |  | 2 |  |
| <code>Selection<wbr>Constraint::<wbr>All<wbr>Same<wbr>Property</code> |  | 2 |  |
| <code>Selection<wbr>Constraint::<wbr>Distinct<wbr>Count</code> |  | 2 |  |
| <code>Selection<wbr>Constraint::<wbr>No<wbr>Common<wbr>Property</code> |  | 2 |  |
| <code>Selection<wbr>Constraint::<wbr>Shares<wbr>Limit<wbr>With</code> |  | 2 |  |
| <code>Selection<wbr>Constraint::<wbr>Unpicked</code> |  | 2 |  |
| <code>Skipped<wbr>Part::<wbr>All<wbr>Combat<wbr>Phases<wbr>Next<wbr>Turn</code> |  | 2 |  |
| <code>Spell<wbr>Cost<wbr>Modifier::<wbr>Alternate<wbr>During</code> |  | 2 |  |
| <code>Spell<wbr>Cost<wbr>Modifier::<wbr>Scaled</code> |  | 2 |  |
| <code>Spell<wbr>Timing::<wbr>Sorcery<wbr>Only</code> |  | 2 |  |
| <code>Spent<wbr>Mana<wbr>Aggregation::<wbr>Maximum<wbr>Per<wbr>Color</code> |  | 2 |  |
| <code>Stack<wbr>Trait::<wbr>Dungeon<wbr>Room</code> |  | 2 |  |
| <code>Stack<wbr>Trait::<wbr>This<wbr>Ability</code> |  | 2 |  |
| <code>Sticker<wbr>Kind::<wbr>Art</code> |  | 2 |  |
| <code>Sticker<wbr>Measure::<wbr>Letter</code> |  | 2 |  |
| <code>Sticker<wbr>Measure::<wbr>Names<wbr>Of<wbr>Length</code> |  | 2 |  |
| <code>Tap<wbr>Power<wbr>Cost::<wbr>Station</code> |  | 2 |  |
| <code>Turn<wbr>Point::<wbr>Declare<wbr>Attackers<wbr>Step<wbr>Begins</code> |  | 2 |  |
| <code>Turn<wbr>Section::<wbr>Upkeep</code> |  | 2 |  |
| <code>Turn<wbr>Window::<wbr>After<wbr>Combat</code> |  | 2 |  |
| <code>Turn<wbr>Window::<wbr>Before<wbr>Combat</code> |  | 2 |  |
| <code>Turn<wbr>Window::<wbr>Before<wbr>Combat<wbr>Damage</code> |  | 2 |  |
| <code>Turn<wbr>Window::<wbr>Draw<wbr>Step</code> |  | 2 |  |
| <code>Unique<wbr>Object<wbr>Rule::<wbr>Counters<wbr>Follow<wbr>Between<wbr>Zones</code> |  | 2 |  |
| <code>Value<wbr>Kind::<wbr>Color<wbr>Or<wbr>Colorless</code> |  | 2 |  |
| <code>Value<wbr>Kind::<wbr>Planeswalker<wbr>Type</code> |  | 2 |  |
| <code>Vote<wbr>Option::<wbr>Player</code> |  | 2 |  |
| <code>Ability::<wbr>Before<wbr>Game</code> |  | 1 |  |
| <code>Ability::<wbr>Exiles<wbr>Searched<wbr>Cards</code> |  | 1 |  |
| <code>Ability::<wbr>Kicked<wbr>Has</code> |  | 1 |  |
| <code>Ability::<wbr>Triggers</code> |  | 1 |  |
| <code>Ability::<wbr>Unique</code> |  | 1 |  |
| <code>Ability::<wbr>Villainous<wbr>Choice<wbr>Twice</code> |  | 1 |  |
| <code>Ability<wbr>Keyword::<wbr>Boast</code> |  | 1 |  |
| <code>Ability<wbr>Keyword::<wbr>Craft</code> |  | 1 |  |
| <code>Ability<wbr>Keyword::<wbr>Embalm</code> |  | 1 |  |
| <code>Ability<wbr>Keyword::<wbr>Eternalize</code> |  | 1 |  |
| <code>Ability<wbr>Keyword::<wbr>Modular</code> |  | 1 |  |
| <code>Ability<wbr>Keyword::<wbr>Outlast</code> |  | 1 |  |
| <code>Ability<wbr>Pattern::<wbr>Keyword<wbr>Family</code> |  | 1 |  |
| <code>Ability<wbr>Pattern::<wbr>Mechanic</code> |  | 1 |  |
| <code>Activation<wbr>Cost<wbr>Change::<wbr>Reduce<wbr>X</code> |  | 1 |  |
| <code>Activation<wbr>Grant::<wbr>Additional<wbr>Lifetime<wbr>Uses</code> |  | 1 |  |
| <code>Activation<wbr>Grant::<wbr>As<wbr>Though<wbr>Not<wbr>Activated</code> |  | 1 |  |
| <code>Activation<wbr>Payment::<wbr>Life</code> |  | 1 |  |
| <code>Activation<wbr>Payment::<wbr>Sacrifice</code> |  | 1 |  |
| <code>Activation<wbr>Rule::<wbr>Cant<wbr>Be<wbr>Copied</code> |  | 1 |  |
| <code>Activation<wbr>Rule::<wbr>Mana<wbr>Instead</code> |  | 1 |  |
| <code>Added<wbr>Phases::<wbr>End</code> |  | 1 |  |
| <code>As<wbr>Cast<wbr>Action::<wbr>Chose</code> |  | 1 |  |
| <code>As<wbr>Event::<wbr>Escapes</code> |  | 1 |  |
| <code>Ballot::<wbr>Graveyard<wbr>Cards</code> |  | 1 |  |
| <code>Battlefield<wbr>State::<wbr>Face<wbr>Down<wbr>Land</code> |  | 1 |  |
| <code>Battlefield<wbr>State::<wbr>Face<wbr>Down<wbr>With</code> |  | 1 |  |
| <code>Battlefield<wbr>State::<wbr>Link<wbr>Exiled<wbr>Cards</code> |  | 1 |  |
| <code>Battlefield<wbr>State::<wbr>Optional</code> |  | 1 |  |
| <code>Before<wbr>Game<wbr>Moment::<wbr>Game<wbr>Begins</code> |  | 1 |  |
| <code>Block<wbr>Evasion::<wbr>Flying</code> |  | 1 |  |
| <code>Block<wbr>Evasion::<wbr>Landwalk</code> |  | 1 |  |
| <code>Card<wbr>Type<wbr>Domain::<wbr>Among<wbr>Casts</code> |  | 1 |  |
| <code>Card<wbr>Type<wbr>Domain::<wbr>Permanent</code> |  | 1 |  |
| <code>Cast<wbr>Cost::<wbr>Additional</code> |  | 1 |  |
| <code>Cast<wbr>Cost::<wbr>Emerge</code> |  | 1 |  |
| <code>Cast<wbr>Cost::<wbr>Madness</code> |  | 1 |  |
| <code>Cast<wbr>Cost::<wbr>Teamwork</code> |  | 1 |  |
| <code>Cast<wbr>Scope::<wbr>Game</code> |  | 1 |  |
| <code>Casting<wbr>Origin::<wbr>Beam<wbr>Me<wbr>Up</code> |  | 1 |  |
| <code>Casting<wbr>Rule::<wbr>Alternative<wbr>Cost<wbr>With<wbr>Flash</code> |  | 1 |  |
| <code>Casting<wbr>Rule::<wbr>Tax<wbr>Paid<wbr>As<wbr>Life</code> |  | 1 |  |
| <code>Change::<wbr>Add<wbr>Names</code> |  | 1 | 1 |
| <code>Change::<wbr>Color<wbr>Of<wbr>Mana</code> |  | 1 |  |
| <code>Change::<wbr>Colorless<wbr>Damage<wbr>Source</code> |  | 1 |  |
| <code>Change::<wbr>Creature<wbr>Types<wbr>Of</code> |  | 1 |  |
| <code>Coin<wbr>Extent::<wbr>Count</code> |  | 1 |  |
| <code>Coin<wbr>Repetition::<wbr>Each<wbr>Object</code> |  | 1 |  |
| <code>Coin<wbr>Repetition::<wbr>Up<wbr>To</code> |  | 1 |  |
| <code>Coin<wbr>Stop::<wbr>Lose<wbr>Or<wbr>Player<wbr>Stops</code> |  | 1 |  |
| <code>Combat<wbr>Change::<wbr>Only<wbr>Blockers</code> |  | 1 |  |
| <code>Combat<wbr>Change::<wbr>Swap<wbr>Blocks</code> |  | 1 |  |
| <code>Condition::<wbr>All<wbr>Voted<wbr>For</code> |  | 1 |  |
| <code>Condition::<wbr>Completed<wbr>Dungeon</code> |  | 1 |  |
| <code>Condition::<wbr>Is<wbr>Prime</code> |  | 1 |  |
| <code>Condition::<wbr>Moved<wbr>To<wbr>Owners<wbr>Library</code> |  | 1 |  |
| <code>Condition::<wbr>Target<wbr>Count</code> |  | 1 |  |
| <code>Condition::<wbr>Voted</code> |  | 1 |  |
| <code>Copy<wbr>Exception::<wbr>Add<wbr>Ability<wbr>If<wbr>Absent</code> |  | 1 |  |
| <code>Copy<wbr>Exception::<wbr>Add<wbr>Land<wbr>Types</code> |  | 1 |  |
| <code>Copy<wbr>Exception::<wbr>Remove<wbr>Abilities</code> |  | 1 |  |
| <code>Copy<wbr>Exception::<wbr>Remove<wbr>Mana<wbr>Cost</code> |  | 1 |  |
| <code>Copy<wbr>Exception::<wbr>Set<wbr>Loyalty</code> |  | 1 |  |
| <code>Cost<wbr>Keyword::<wbr>Suspend</code> |  | 1 |  |
| <code>Cost<wbr>Object<wbr>Action::<wbr>Attach<wbr>To<wbr>Player</code> |  | 1 |  |
| <code>Cost<wbr>Object<wbr>Action::<wbr>Gain<wbr>Control</code> |  | 1 |  |
| <code>Cost<wbr>Object<wbr>Action::<wbr>Pay<wbr>Mana<wbr>Cost</code> |  | 1 |  |
| <code>Cost<wbr>Object<wbr>Action::<wbr>Suspect</code> |  | 1 |  |
| <code>Cost<wbr>Part::<wbr>Mana<wbr>From<wbr>Treasure</code> |  | 1 |  |
| <code>Cost<wbr>Part::<wbr>Move<wbr>Counters</code> |  | 1 |  |
| <code>Cost<wbr>Part::<wbr>Play<wbr>From<wbr>Top</code> |  | 1 |  |
| <code>Cost<wbr>Part::<wbr>Reveal<wbr>Top</code> |  | 1 |  |
| <code>Cost<wbr>Part::<wbr>Single<wbr>Players<wbr>Cards</code> |  | 1 |  |
| <code>Cost<wbr>Part::<wbr>Waterbend<wbr>X</code> |  | 1 |  |
| <code>Cost<wbr>Scale::<wbr>Each<wbr>Target</code> |  | 1 |  |
| <code>Cost<wbr>Scale::<wbr>Times</code> |  | 1 |  |
| <code>Costed<wbr>Keyword::<wbr>Bestow</code> |  | 1 |  |
| <code>Costed<wbr>Keyword::<wbr>Boast</code> |  | 1 |  |
| <code>Costed<wbr>Keyword::<wbr>Buyback</code> |  | 1 |  |
| <code>Costed<wbr>Keyword::<wbr>Crew</code> |  | 1 |  |
| <code>Costed<wbr>Keyword::<wbr>Dash</code> |  | 1 |  |
| <code>Costed<wbr>Keyword::<wbr>Echo</code> |  | 1 |  |
| <code>Costed<wbr>Keyword::<wbr>Flashback</code> |  | 1 |  |
| <code>Costed<wbr>Keyword::<wbr>Morph</code> |  | 1 |  |
| <code>Costed<wbr>Keyword::<wbr>Power<wbr>Up</code> |  | 1 |  |
| <code>Costed<wbr>Keyword::<wbr>Unlock</code> |  | 1 |  |
| <code>Costed<wbr>Keyword::<wbr>Warp</code> |  | 1 |  |
| <code>Counter<wbr>Choice::<wbr>One<wbr>Of</code> |  | 1 |  |
| <code>Counter<wbr>Choice::<wbr>One<wbr>Per<wbr>Color</code> |  | 1 |  |
| <code>Counter<wbr>Choice::<wbr>Per<wbr>Ability</code> |  | 1 |  |
| <code>Counter<wbr>Choice::<wbr>Random<wbr>Missing</code> |  | 1 |  |
| <code>Counter<wbr>Copies::<wbr>One<wbr>Missing</code> |  | 1 |  |
| <code>Counter<wbr>Copies::<wbr>One<wbr>Of<wbr>Each<wbr>Kind<wbr>Distributed</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Acorn<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Aegis<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Arrow<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Arrowhead<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Awakening<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Bait<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Blessing<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Bloodstain<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Book<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Brain<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Bribery<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Burden<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Cage<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Cell<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Chorus<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Component<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Conqueror<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Contested<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Contract<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Corruption<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Credit<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Croak<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Crystal<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Cube<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Currency<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Death<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Decayed<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Descent<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Despair<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Discovery<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Duty<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Echo<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Elixir<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Enlightened<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Everything<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Exalted<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Eyeball<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Feeding<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Fellowship<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Filibuster<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Film<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Foreshadow<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Fury<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Gem<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Ghostform<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Glyph<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Harmony<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Hatchling<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Hoofprint<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Hope<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Hourglass<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Hunger<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Impostor<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Incarnation<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Incubation<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Influence<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Ingredient<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Invasion<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Isolation<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Javelin<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Kick<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Knowledge<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Loot<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Magnet<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Manifestation<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Mannequin<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Matrix<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Midway<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Mine<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Mining<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Muster<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Nest<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Net<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Night<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Odor<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Omen<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Ore<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Pain<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Palliation<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Peace<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Petal<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Petrification<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Phylactery<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Phyresis<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Plot<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Polyp<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Possession<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Prey<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Promotion<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Pupa<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Rally<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Rejection<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Reprieve<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Rev<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Revival<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Ribbon<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Rope<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Rust<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Samurai<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Saurian<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Scream<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Shell<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Shred<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Silver<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Skewer<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Sleep<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Sleight<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Slumber<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Spite<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Story<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Supply<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Suspect<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Takeover<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Task<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Theft<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Tower<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Trap<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Unity<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Unlock<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Valor<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Velocity<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Vitality<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Vortex<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Vow<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Name::<wbr>Winch<wbr>Counter</code> |  | 1 |  |
| <code>Counter<wbr>Step::<wbr>Put</code> |  | 1 |  |
| <code>Damage<wbr>Grouping::<wbr>Source<wbr>Controller</code> |  | 1 |  |
| <code>Damage<wbr>Kind::<wbr>Prevented</code> |  | 1 |  |
| <code>Damage<wbr>Rider::<wbr>Divided<wbr>By</code> |  | 1 |  |
| <code>Damage<wbr>Rider::<wbr>Divided<wbr>Evenly</code> |  | 1 |  |
| <code>Designation::<wbr>Initiative</code> |  | 1 |  |
| <code>Dice<wbr>Measure::<wbr>Different</code> |  | 1 |  |
| <code>Dice<wbr>Measure::<wbr>Nth</code> |  | 1 |  |
| <code>Distinct<wbr>Property::<wbr>Mana<wbr>Costs</code> |  | 1 |  |
| <code>Distinct<wbr>Property::<wbr>Planeswalker<wbr>Types</code> |  | 1 |  |
| <code>Distinct<wbr>Property::<wbr>Toughness</code> |  | 1 |  |
| <code>Draft<wbr>Note<wbr>Kind::<wbr>Creature<wbr>Type</code> |  | 1 |  |
| <code>Draft<wbr>Note<wbr>Kind::<wbr>Guessed</code> |  | 1 |  |
| <code>Draft<wbr>Note<wbr>Kind::<wbr>Player</code> |  | 1 |  |
| <code>Duration::<wbr>End<wbr>Of<wbr>Combat<wbr>On<wbr>Next<wbr>Turn</code> |  | 1 |  |
| <code>Duration::<wbr>Extra<wbr>Combat</code> |  | 1 |  |
| <code>Duration::<wbr>Until<wbr>Library<wbr>Top<wbr>Changes</code> |  | 1 |  |
| <code>Duration::<wbr>While</code> |  | 1 |  |
| <code>Duration::<wbr>While<wbr>It<wbr>Matches</code> |  | 1 |  |
| <code>Duration::<wbr>While<wbr>Player<wbr>Has<wbr>Counter</code> |  | 1 |  |
| <code>Earlier<wbr>Objects::<wbr>Entered</code> |  | 1 |  |
| <code>Earlier<wbr>Objects::<wbr>Gained<wbr>Control</code> |  | 1 |  |
| <code>Earlier<wbr>Objects::<wbr>Last<wbr>Cast</code> |  | 1 |  |
| <code>Earlier<wbr>Objects::<wbr>Last<wbr>Drawn</code> |  | 1 |  |
| <code>Earlier<wbr>Objects::<wbr>Last<wbr>Exiled</code> |  | 1 |  |
| <code>Earlier<wbr>Objects::<wbr>Left<wbr>Graveyard</code> |  | 1 |  |
| <code>Earlier<wbr>Objects::<wbr>Manifested</code> |  | 1 |  |
| <code>Earlier<wbr>Objects::<wbr>Shuffled</code> |  | 1 |  |
| <code>Earlier<wbr>Objects::<wbr>Tapped</code> |  | 1 |  |
| <code>Earlier<wbr>Objects::<wbr>Targeted</code> |  | 1 |  |
| <code>Earlier<wbr>Objects::<wbr>Webslung</code> |  | 1 |  |
| <code>Event<wbr>Change::<wbr>Add<wbr>Copy</code> |  | 1 |  |
| <code>Event<wbr>Change::<wbr>Damage<wbr>As<wbr>Infect</code> |  | 1 |  |
| <code>Event<wbr>Change::<wbr>Exchange<wbr>Die<wbr>Result</code> |  | 1 |  |
| <code>Event<wbr>Change::<wbr>Flip<wbr>Extra<wbr>Coin</code> |  | 1 |  |
| <code>Event<wbr>Change::<wbr>Ignore<wbr>Counters</code> |  | 1 |  |
| <code>Event<wbr>Change::<wbr>Leave<wbr>Loyalty</code> |  | 1 |  |
| <code>Event<wbr>Change::<wbr>Replace<wbr>Mana<wbr>Choices</code> |  | 1 |  |
| <code>Event<wbr>Change::<wbr>Search<wbr>Top</code> |  | 1 |  |
| <code>Event<wbr>Spec::<wbr>All<wbr>Attack</code> |  | 1 | 1 |
| <code>Event<wbr>Spec::<wbr>Counters<wbr>On<wbr>Player</code> |  | 1 |  |
| <code>Event<wbr>Spec::<wbr>Explores<wbr>Card</code> |  | 1 |  |
| <code>Event<wbr>Spec::<wbr>Mana<wbr>Added</code> |  | 1 |  |
| <code>Event<wbr>Spec::<wbr>Onto<wbr>Stack</code> |  | 1 |  |
| <code>Event<wbr>Spec::<wbr>Resolves</code> |  | 1 |  |
| <code>Event<wbr>Spec::<wbr>State<wbr>With<wbr>Player</code> |  | 1 |  |
| <code>Event<wbr>Spec::<wbr>Targets<wbr>Chosen</code> |  | 1 |  |
| <code>Event<wbr>Spec::<wbr>While<wbr>Activating</code> |  | 1 |  |
| <code>Event<wbr>Spec::<wbr>With<wbr>Other<wbr>Object</code> |  | 1 |  |
| <code>Exchange<wbr>Kind::<wbr>Life<wbr>With<wbr>Power</code> |  | 1 |  |
| <code>Exchange<wbr>Kind::<wbr>Power</code> |  | 1 |  |
| <code>Exile<wbr>Library<wbr>Stop::<wbr>Cumulative<wbr>At<wbr>Least</code> |  | 1 |  |
| <code>Exile<wbr>State::<wbr>Changes</code> |  | 1 |  |
| <code>Exile<wbr>State::<wbr>Exiled<wbr>For</code> |  | 1 |  |
| <code>Exile<wbr>State::<wbr>Exiled<wbr>For<wbr>With</code> |  | 1 |  |
| <code>Expr::<wbr>Abilities<wbr>Among</code> |  | 1 |  |
| <code>Expr::<wbr>Activation<wbr>Cost<wbr>Symbols</code> |  | 1 |  |
| <code>Expr::<wbr>Additional<wbr>Cost<wbr>Paid</code> |  | 1 |  |
| <code>Expr::<wbr>Counters<wbr>Placed</code> |  | 1 |  |
| <code>Expr::<wbr>Damage<wbr>By</code> |  | 1 |  |
| <code>Expr::<wbr>Difference</code> |  | 1 |  |
| <code>Expr::<wbr>Event<wbr>Activation<wbr>Counters<wbr>Removed</code> |  | 1 |  |
| <code>Expr::<wbr>Modes<wbr>Chosen</code> |  | 1 |  |
| <code>Expr::<wbr>Repeated<wbr>Costs<wbr>Unpaid</code> |  | 1 |  |
| <code>Expr::<wbr>Requested<wbr>Draw<wbr>Count</code> |  | 1 |  |
| <code>Expr::<wbr>Shared<wbr>Values</code> |  | 1 |  |
| <code>Expr::<wbr>Surveil<wbr>Kept<wbr>On<wbr>Top</code> |  | 1 |  |
| <code>First<wbr>Printing::<wbr>Antiquities</code> |  | 1 |  |
| <code>First<wbr>Printing::<wbr>Homelands</code> |  | 1 |  |
| <code>Game<wbr>Decision::<wbr>Combat<wbr>Damage<wbr>Of</code> |  | 1 |  |
| <code>Game<wbr>Decision::<wbr>How<wbr>Players<wbr>Vote</code> |  | 1 |  |
| <code>Game<wbr>Decision::<wbr>Searches<wbr>Of</code> |  | 1 |  |
| <code>Game<wbr>Decision::<wbr>Which<wbr>Creatures<wbr>Attack</code> |  | 1 |  |
| <code>Game<wbr>Value::<wbr>Excess<wbr>Damage<wbr>This<wbr>Way</code> |  | 1 |  |
| <code>Game<wbr>Value::<wbr>Life<wbr>Lost<wbr>This<wbr>Way</code> |  | 1 |  |
| <code>Game<wbr>Value::<wbr>Mana<wbr>Paid<wbr>This<wbr>Way</code> |  | 1 |  |
| <code>Game<wbr>Value::<wbr>Stake</code> |  | 1 |  |
| <code>Hand<wbr>Pick::<wbr>Discard</code> |  | 1 |  |
| <code>Hand<wbr>Pick::<wbr>Top<wbr>Of<wbr>Library</code> |  | 1 |  |
| <code>History<wbr>Measure::<wbr>Distinct<wbr>Causes</code> |  | 1 |  |
| <code>History<wbr>Window::<wbr>Last<wbr>Turn<wbr>Of</code> |  | 1 |  |
| <code>Keyword<wbr>Action::<wbr>Choose<wbr>Damage<wbr>Number</code> |  | 1 |  |
| <code>Keyword<wbr>Action::<wbr>Choose<wbr>Sector</code> |  | 1 |  |
| <code>Keyword<wbr>Action::<wbr>Claim<wbr>Prize</code> |  | 1 |  |
| <code>Keyword<wbr>Action::<wbr>Double<wbr>Stake</code> |  | 1 |  |
| <code>Keyword<wbr>Action::<wbr>Double<wbr>Unspent<wbr>Mana</code> |  | 1 |  |
| <code>Keyword<wbr>Action::<wbr>Draw<wbr>Game</code> |  | 1 |  |
| <code>Keyword<wbr>Action::<wbr>Phase<wbr>In</code> |  | 1 |  |
| <code>Keyword<wbr>Action::<wbr>Remove<wbr>All<wbr>Damage</code> |  | 1 |  |
| <code>Keyword<wbr>Action::<wbr>Reorder<wbr>Graveyard</code> |  | 1 |  |
| <code>Keyword<wbr>Action::<wbr>Reroll<wbr>Stored<wbr>Dice</code> |  | 1 |  |
| <code>Keyword<wbr>Action::<wbr>Reverse<wbr>Turn<wbr>Order</code> |  | 1 |  |
| <code>Keyword<wbr>Action::<wbr>Roll<wbr>And<wbr>Store<wbr>D6</code> |  | 1 |  |
| <code>Keyword<wbr>Action::<wbr>Roll<wbr>Planar<wbr>Die</code> |  | 1 |  |
| <code>Keyword<wbr>Action::<wbr>Set<wbr>Repeatable<wbr>Players</code> |  | 1 |  |
| <code>Keyword<wbr>Action::<wbr>Set<wbr>Stake</code> |  | 1 |  |
| <code>Keyword<wbr>Action::<wbr>Shuffle<wbr>Graveyard</code> |  | 1 |  |
| <code>Keyword<wbr>Action::<wbr>Shuffle<wbr>If<wbr>Searched</code> |  | 1 |  |
| <code>Keyword<wbr>Action::<wbr>Take<wbr>Extra<wbr>Turn<wbr>After<wbr>Next</code> |  | 1 |  |
| <code>Keyword<wbr>Action::<wbr>Take<wbr>Extra<wbr>Turn<wbr>Skipping<wbr>Untap</code> |  | 1 |  |
| <code>Keyword<wbr>Action::<wbr>Turn<wbr>Pile<wbr>Face<wbr>Up</code> |  | 1 |  |
| <code>Keyword<wbr>Action::<wbr>Unlock<wbr>Door</code> |  | 1 |  |
| <code>Keyword<wbr>Family::<wbr>Awaken</code> |  | 1 |  |
| <code>Keyword<wbr>Family::<wbr>Cumulative<wbr>Upkeep</code> |  | 1 |  |
| <code>Keyword<wbr>Family::<wbr>Disguise</code> |  | 1 |  |
| <code>Keyword<wbr>Family::<wbr>Doctors<wbr>Companion</code> |  | 1 |  |
| <code>Keyword<wbr>Family::<wbr>Embalm</code> |  | 1 |  |
| <code>Keyword<wbr>Family::<wbr>Eternalize</code> |  | 1 |  |
| <code>Keyword<wbr>Family::<wbr>Fading</code> |  | 1 |  |
| <code>Keyword<wbr>Family::<wbr>Landwalk</code> |  | 1 |  |
| <code>Keyword<wbr>Family::<wbr>Level<wbr>Up</code> |  | 1 |  |
| <code>Keyword<wbr>Family::<wbr>Madness</code> |  | 1 |  |
| <code>Keyword<wbr>Family::<wbr>Modular</code> |  | 1 |  |
| <code>Keyword<wbr>Family::<wbr>Mutate</code> |  | 1 |  |
| <code>Keyword<wbr>Family::<wbr>Partner</code> |  | 1 |  |
| <code>Keyword<wbr>Family::<wbr>Phasing</code> |  | 1 |  |
| <code>Keyword<wbr>Family::<wbr>Protection</code> |  | 1 |  |
| <code>Keyword<wbr>Family::<wbr>Rampage</code> |  | 1 |  |
| <code>Keyword<wbr>Family::<wbr>Soulbond</code> |  | 1 |  |
| <code>Keyword<wbr>Family::<wbr>Unearth</code> |  | 1 |  |
| <code>Keyword<wbr>Family::<wbr>Vanishing</code> |  | 1 |  |
| <code>Keyword<wbr>Family::<wbr>Ward</code> |  | 1 |  |
| <code>Keyword<wbr>Family::<wbr>Warp</code> |  | 1 |  |
| <code>Land<wbr>Type<wbr>Scope::<wbr>All</code> |  | 1 |  |
| <code>Land<wbr>Type<wbr>Scope::<wbr>Nonbasic</code> |  | 1 |  |
| <code>Mana<wbr>Occurrence::<wbr>Produced<wbr>By<wbr>Event</code> |  | 1 |  |
| <code>Mana<wbr>Occurrence::<wbr>Spent<wbr>On<wbr>Activation</code> |  | 1 |  |
| <code>Mana<wbr>Occurrence::<wbr>Spent<wbr>On<wbr>Event<wbr>Cost</code> |  | 1 |  |
| <code>Mana<wbr>Occurrence::<wbr>Spent<wbr>On<wbr>X</code> |  | 1 |  |
| <code>Mana<wbr>Payment<wbr>Component::<wbr>Mana<wbr>Cost</code> |  | 1 |  |
| <code>Mana<wbr>Payment<wbr>Filter::<wbr>None</code> |  | 1 |  |
| <code>Mana<wbr>Production::<wbr>Different<wbr>Colors</code> |  | 1 |  |
| <code>Mana<wbr>Production::<wbr>Draft<wbr>Noted<wbr>Color</code> |  | 1 |  |
| <code>Mana<wbr>Production::<wbr>Last<wbr>Noted</code> |  | 1 |  |
| <code>Mana<wbr>Production::<wbr>Mana<wbr>Cost<wbr>Of</code> |  | 1 | 1 |
| <code>Mana<wbr>Production::<wbr>Other<wbr>Color</code> |  | 1 |  |
| <code>Mana<wbr>Production::<wbr>Symbols<wbr>Of</code> |  | 1 |  |
| <code>Mana<wbr>Purpose::<wbr>Cost<wbr>Containing</code> |  | 1 |  |
| <code>Mana<wbr>Purpose::<wbr>Disturb<wbr>Cost</code> |  | 1 |  |
| <code>Mana<wbr>Purpose::<wbr>Foretell</code> |  | 1 |  |
| <code>Mana<wbr>Purpose::<wbr>Generic<wbr>Cost</code> |  | 1 |  |
| <code>Mana<wbr>Purpose::<wbr>Morph<wbr>Cost</code> |  | 1 |  |
| <code>Mana<wbr>Purpose::<wbr>Unlock<wbr>Door</code> |  | 1 |  |
| <code>Mode<wbr>Acceptance::<wbr>May<wbr>Decline</code> |  | 1 |  |
| <code>Mode<wbr>Mechanism::<wbr>Announced<wbr>Shared</code> |  | 1 |  |
| <code>Moment::<wbr>Last<wbr>Event</code> |  | 1 |  |
| <code>Moved<wbr>Counters::<wbr>At<wbr>Least</code> |  | 1 |  |
| <code>Moved<wbr>Counters::<wbr>Exactly</code> |  | 1 |  |
| <code>Moved<wbr>Counters::<wbr>One<wbr>Of<wbr>Each<wbr>Kind<wbr>Missing</code> |  | 1 |  |
| <code>Movement<wbr>Destination::<wbr>Owners<wbr>Planar<wbr>Deck</code> |  | 1 |  |
| <code>New<wbr>Targets::<wbr>Each<wbr>Player</code> |  | 1 |  |
| <code>Note<wbr>Kind::<wbr>Life<wbr>Total</code> |  | 1 |  |
| <code>Note<wbr>Kind::<wbr>Mana<wbr>Spent</code> |  | 1 |  |
| <code>Note<wbr>Kind::<wbr>Numbered</code> |  | 1 |  |
| <code>Noted<wbr>Measure::<wbr>Creature<wbr>Types</code> |  | 1 |  |
| <code>Noted<wbr>Measure::<wbr>Highest</code> |  | 1 |  |
| <code>Noted<wbr>Measure::<wbr>Life<wbr>Total</code> |  | 1 |  |
| <code>Noted<wbr>Measure::<wbr>Number</code> |  | 1 |  |
| <code>Object<wbr>Action::<wbr>Be<wbr>Attacked</code> |  | 1 |  |
| <code>Object<wbr>Action::<wbr>Be<wbr>Beamed<wbr>Up</code> |  | 1 |  |
| <code>Object<wbr>Action::<wbr>Be<wbr>Played</code> |  | 1 |  |
| <code>Object<wbr>Action::<wbr>Become<wbr>Suspected</code> |  | 1 |  |
| <code>Object<wbr>Action::<wbr>Lose<wbr>Counters</code> |  | 1 |  |
| <code>Object<wbr>Action::<wbr>Phase<wbr>In</code> |  | 1 |  |
| <code>Object<wbr>Event::<wbr>Becomes<wbr>Saddled</code> |  | 1 |  |
| <code>Object<wbr>Event::<wbr>Cumulative<wbr>Upkeep<wbr>Paid</code> |  | 1 |  |
| <code>Object<wbr>Event::<wbr>Echo<wbr>Paid</code> |  | 1 |  |
| <code>Object<wbr>Event::<wbr>Final<wbr>Chapter<wbr>Triggers</code> |  | 1 |  |
| <code>Object<wbr>Event::<wbr>Sacrificed</code> |  | 1 |  |
| <code>Object<wbr>Event::<wbr>Tapped<wbr>For<wbr>Teamwork</code> |  | 1 | 1 |
| <code>Object<wbr>Event::<wbr>Trains</code> |  | 1 |  |
| <code>Object<wbr>Event::<wbr>Transforms</code> |  | 1 |  |
| <code>Object<wbr>Filter::<wbr>Attached<wbr>Count</code> |  | 1 |  |
| <code>Object<wbr>Filter::<wbr>Attacking<wbr>Same</code> |  | 1 |  |
| <code>Object<wbr>Filter::<wbr>Blocked<wbr>By<wbr>Any</code> |  | 1 |  |
| <code>Object<wbr>Filter::<wbr>Blocking<wbr>Any</code> |  | 1 |  |
| <code>Object<wbr>Filter::<wbr>Can<wbr>Target<wbr>Only</code> |  | 1 |  |
| <code>Object<wbr>Filter::<wbr>Color<wbr>Outside<wbr>Commander<wbr>Identity</code> |  | 1 |  |
| <code>Object<wbr>Filter::<wbr>Could<wbr>Be<wbr>Enchanted<wbr>By</code> |  | 1 |  |
| <code>Object<wbr>Filter::<wbr>Could<wbr>Produce<wbr>Mana<wbr>Of</code> |  | 1 |  |
| <code>Object<wbr>Filter::<wbr>Dealt<wbr>Excess<wbr>By</code> |  | 1 |  |
| <code>Object<wbr>Filter::<wbr>In<wbr>Sector</code> |  | 1 |  |
| <code>Object<wbr>Filter::<wbr>Noted</code> |  | 1 |  |
| <code>Object<wbr>Filter::<wbr>Shares<wbr>Type<wbr>From</code> |  | 1 |  |
| <code>Object<wbr>Filter::<wbr>Target<wbr>Count</code> |  | 1 |  |
| <code>Object<wbr>Filter::<wbr>Targeted<wbr>By</code> |  | 1 |  |
| <code>Object<wbr>Filter::<wbr>Would<wbr>Destroy</code> |  | 1 |  |
| <code>Object<wbr>History::<wbr>Ability<wbr>Activated</code> |  | 1 |  |
| <code>Object<wbr>History::<wbr>Attacked<wbr>Defender</code> |  | 1 |  |
| <code>Object<wbr>History::<wbr>Blocked</code> |  | 1 |  |
| <code>Object<wbr>History::<wbr>Cycled</code> |  | 1 |  |
| <code>Object<wbr>History::<wbr>Cycled<wbr>Or<wbr>Discarded</code> |  | 1 |  |
| <code>Object<wbr>History::<wbr>Damaged<wbr>By</code> |  | 1 |  |
| <code>Object<wbr>History::<wbr>Discarded</code> |  | 1 |  |
| <code>Object<wbr>History::<wbr>Drawn</code> |  | 1 |  |
| <code>Object<wbr>History::<wbr>Enlisted</code> |  | 1 |  |
| <code>Object<wbr>History::<wbr>Entered</code> |  | 1 |  |
| <code>Object<wbr>History::<wbr>Exiled</code> |  | 1 |  |
| <code>Object<wbr>History::<wbr>Exploited</code> |  | 1 |  |
| <code>Object<wbr>History::<wbr>Phased<wbr>Out<wbr>With</code> |  | 1 |  |
| <code>Object<wbr>History::<wbr>Surveilled</code> |  | 1 |  |
| <code>Object<wbr>History::<wbr>Tapped<wbr>To<wbr>Pay<wbr>For</code> |  | 1 |  |
| <code>Object<wbr>Keyword<wbr>Action::<wbr>Activate<wbr>Mana<wbr>Ability</code> |  | 1 |  |
| <code>Object<wbr>Keyword<wbr>Action::<wbr>Explore</code> |  | 1 |  |
| <code>Object<wbr>Keyword<wbr>Action::<wbr>Phase<wbr>In</code> |  | 1 |  |
| <code>Object<wbr>Keyword<wbr>Action::<wbr>Prepare</code> |  | 1 |  |
| <code>Object<wbr>Keyword<wbr>Action::<wbr>Remove<wbr>From<wbr>Combat</code> |  | 1 |  |
| <code>Object<wbr>Keyword<wbr>Action::<wbr>Ungoad</code> |  | 1 |  |
| <code>Object<wbr>Keyword<wbr>Action::<wbr>Unlock<wbr>Door</code> |  | 1 |  |
| <code>Object<wbr>Measure::<wbr>Greatest</code> |  | 1 |  |
| <code>Object<wbr>Ref::<wbr>Ability<wbr>Holder</code> |  | 1 |  |
| <code>Object<wbr>Ref::<wbr>Made<wbr>Here</code> |  | 1 |  |
| <code>Object<wbr>Ref::<wbr>The<wbr>Other</code> |  | 1 |  |
| <code>Object<wbr>Set::<wbr>Chosen<wbr>Mode<wbr>Targets</code> |  | 1 |  |
| <code>Object<wbr>Set::<wbr>Creation<wbr>Linked<wbr>Cards</code> |  | 1 |  |
| <code>Object<wbr>Set::<wbr>Event<wbr>Departure<wbr>Auras</code> |  | 1 |  |
| <code>Object<wbr>Set::<wbr>Fight<wbr>Participants</code> |  | 1 |  |
| <code>Object<wbr>Set::<wbr>Scoped</code> |  | 1 |  |
| <code>Object<wbr>Set::<wbr>Spliced<wbr>Onto</code> |  | 1 |  |
| <code>Object<wbr>Set::<wbr>Targets<wbr>For</code> |  | 1 |  |
| <code>Object<wbr>State::<wbr>Blocking<wbr>Alone</code> |  | 1 |  |
| <code>Object<wbr>State::<wbr>Controlled<wbr>Since<wbr>Before<wbr>Combat</code> |  | 1 |  |
| <code>Object<wbr>State::<wbr>Controlled<wbr>Since<wbr>Most<wbr>Recent<wbr>Turn</code> |  | 1 |  |
| <code>Object<wbr>State::<wbr>Cost<wbr>Paid<wbr>This<wbr>Turn</code> |  | 1 |  |
| <code>Object<wbr>State::<wbr>Couldnt<wbr>Attack</code> |  | 1 |  |
| <code>Object<wbr>State::<wbr>Devoured<wbr>ACreature</code> |  | 1 |  |
| <code>Object<wbr>State::<wbr>Embalmed</code> |  | 1 |  |
| <code>Object<wbr>State::<wbr>Had<wbr>To<wbr>Attack</code> |  | 1 |  |
| <code>Object<wbr>State::<wbr>Kicked<wbr>Twice</code> |  | 1 |  |
| <code>Object<wbr>State::<wbr>Manifested</code> |  | 1 |  |
| <code>Object<wbr>State::<wbr>Modal</code> |  | 1 |  |
| <code>Object<wbr>State::<wbr>Nameless</code> |  | 1 |  |
| <code>Object<wbr>State::<wbr>Non<wbr>Basic<wbr>Land<wbr>Type</code> |  | 1 |  |
| <code>Object<wbr>State::<wbr>Phyrexian<wbr>In<wbr>Cost</code> |  | 1 |  |
| <code>Object<wbr>State::<wbr>Power<wbr>Differs<wbr>From<wbr>Base</code> |  | 1 |  |
| <code>Object<wbr>State::<wbr>Prepared</code> |  | 1 |  |
| <code>Object<wbr>State::<wbr>Received<wbr>AVote</code> |  | 1 |  |
| <code>Object<wbr>State::<wbr>Repeated<wbr>Mana<wbr>Symbol</code> |  | 1 |  |
| <code>Object<wbr>State::<wbr>Snow<wbr>Mana<wbr>Of<wbr>Own<wbr>Color<wbr>Spent</code> |  | 1 |  |
| <code>Object<wbr>State::<wbr>Unlocked<wbr>Door</code> |  | 1 |  |
| <code>Object<wbr>Window::<wbr>Last<wbr>Combat<wbr>Of</code> |  | 1 |  |
| <code>Object<wbr>Window::<wbr>Since<wbr>Last<wbr>Turn<wbr>Of</code> |  | 1 |  |
| <code>Object<wbr>Window::<wbr>Since<wbr>Last<wbr>Upkeep<wbr>Of</code> |  | 1 |  |
| <code>Operand::<wbr>Condition</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Abilities/Ability<wbr>Of<wbr>APermanent]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Abilities/Activated<wbr>Ability]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Abilities/Backup<wbr>Ability]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Abilities/Targets<wbr>Only<wbr>Single<wbr>Permanent]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Activated<wbr>Abilities/Ability<wbr>Of<wbr>Permanent]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Activated<wbr>Abilities/And]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Activated<wbr>Abilities/Non<wbr>Loyalty<wbr>Ability]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Attach<wbr>Action/Choose<wbr>ACard<wbr>Name]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Attach<wbr>Action/Choose<wbr>AColor]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Attach<wbr>Action/Choose<wbr>ACreature<wbr>Type]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Cards<wbr>In<wbr>Hand/Is<wbr>Creature<wbr>Type<wbr>Variable]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Cards<wbr>In<wbr>Oracle/Is<wbr>Named]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Cards<wbr>In<wbr>Oracle/Is<wbr>Non<wbr>Supertype]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Cards<wbr>In<wbr>Oracle/Or]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Cast<wbr>Modifier/Spend<wbr>Only<wbr>Colored<wbr>Mana<wbr>On<wbr>XAnd<wbr>At<wbr>Most<wbr>One<wbr>Mana<wbr>Of<wbr>Each<wbr>Color]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Ability<wbr>Sticker<wbr>Ability]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/And]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Any<wbr>Protection<wbr>From<wbr>Color]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Any<wbr>Ward]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Banding]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Enchant]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Flanking]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Infect]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Other<wbr>Than<wbr>This<wbr>Ability]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Protection<wbr>From<wbr>Color]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Shadow]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Skulk]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Check<wbr>Hasable/Sticker<wbr>Ability]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Choosable<wbr>Color/Color<wbr>Amoung<wbr>Permanents]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Choosable<wbr>Color/Color<wbr>List]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Choosable<wbr>Color/Colors<wbr>Of<wbr>Cards<wbr>In<wbr>Players<wbr>Graveyard]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Choosable<wbr>Creature<wbr>Type/Creature<wbr>Types<wbr>Of<wbr>Spell]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Color<wbr>And<wbr>Creature<wbr>Type/Color<wbr>And<wbr>Creature<wbr>Type]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Companion/Increase<wbr>Starting<wbr>Deck<wbr>Size]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Companion/No<wbr>Card<wbr>Passes<wbr>Filter]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Copy<wbr>Effect/Add<wbr>Ability]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Copy<wbr>Effects/Copy<wbr>Effects]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Deck<wbr>Construction/Can<wbr>Have<wbr>Any<wbr>Cards<wbr>With<wbr>One<wbr>Single<wbr>Additional<wbr>Color]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Deck<wbr>Construction/Has<wbr>No<wbr>Maximum<wbr>Deck<wbr>Size]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Enter<wbr>Or<wbr>Face<wbr>Up<wbr>Action/Enter<wbr>As<wbr>ACopy<wbr>Of<wbr>APermanent<wbr>Until]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Enter<wbr>Or<wbr>Face<wbr>Up<wbr>Action/Enters<wbr>With<wbr>Number<wbr>Counters]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Enter<wbr>Or<wbr>Face<wbr>Up<wbr>Action/Enters<wbr>With<wbr>PTOf<wbr>Choice]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Enter<wbr>Or<wbr>Face<wbr>Up<wbr>Action/May<wbr>Actions]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Exiled<wbr>Card<wbr>Effect/Is<wbr>Foretold<wbr>For<wbr>Cost]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Exiled<wbr>Card<wbr>Effect/Is<wbr>Foretold]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Face<wbr>Up<wbr>Action/Attach<wbr>Permanent<wbr>To<wbr>APermanent]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Face<wbr>Up<wbr>Action/May<wbr>Actions]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Face<wbr>Up<wbr>Draft<wbr>Effect/After<wbr>Draft<wbr>May<wbr>Offer<wbr>ATrade<wbr>With<wbr>Other<wbr>Players]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Face<wbr>Up<wbr>Draft<wbr>Effect/As<wbr>Draft<wbr>ACard<wbr>May<wbr>Draft<wbr>An<wbr>Additional<wbr>Card<wbr>From<wbr>Pack_Put<wbr>This<wbr>Draft<wbr>Card<wbr>Into<wbr>That<wbr>Booster]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Face<wbr>Up<wbr>Draft<wbr>Effect/As<wbr>Draft<wbr>ACard<wbr>May<wbr>Draft<wbr>An<wbr>Additional<wbr>Card<wbr>From<wbr>Pack_Turn<wbr>This<wbr>Draft<wbr>Card<wbr>Card<wbr>Face<wbr>Down_Pass<wbr>Next<wbr>Booster<wbr>Without<wbr>Drafting]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Face<wbr>Up<wbr>Draft<wbr>Effect/As<wbr>Draft<wbr>ACard<wbr>Of<wbr>Type_May<wbr>Reveal<wbr>It_Note<wbr>Its<wbr>Creature<wbr>Types_Turn<wbr>This<wbr>Draft<wbr>Card<wbr>Face<wbr>Down]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Face<wbr>Up<wbr>Draft<wbr>Effect/As<wbr>Draft<wbr>ACard<wbr>Of<wbr>Type_May<wbr>Reveal<wbr>It_Note<wbr>Its<wbr>Name_Turn<wbr>This<wbr>Draft<wbr>Card<wbr>Face<wbr>Down]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Face<wbr>Up<wbr>Draft<wbr>Effect/As<wbr>Draft<wbr>ACard_May<wbr>Reveal<wbr>It_Note<wbr>Its<wbr>Name_Turn<wbr>This<wbr>Draft<wbr>Card<wbr>Face<wbr>Down]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Face<wbr>Up<wbr>Draft<wbr>Effect/Draft<wbr>Cards<wbr>At<wbr>Random<wbr>Until<wbr>Number<wbr>Cards<wbr>Have<wbr>Been<wbr>Drafted_Turn<wbr>This<wbr>Draft<wbr>Card<wbr>Face<wbr>Down]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Face<wbr>Up<wbr>Draft<wbr>Effect/Last<wbr>Card<wbr>In<wbr>Each<wbr>Booster<wbr>Goes<wbr>To<wbr>This<wbr>Player]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Face<wbr>Up<wbr>Draft<wbr>Effect/May<wbr>Remove<wbr>Cards<wbr>From<wbr>Draft<wbr>Face<wbr>Down]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Face<wbr>Up<wbr>Draft<wbr>Effect/May<wbr>Remove<wbr>Cards<wbr>From<wbr>Draft<wbr>Face<wbr>Up]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Face<wbr>Up<wbr>Draft<wbr>Effect/May<wbr>Turn<wbr>This<wbr>Draft<wbr>Card<wbr>Face<wbr>Down_Draft<wbr>Each<wbr>Card<wbr>In<wbr>Current<wbr>Booster<wbr>Pack<wbr>Instead<wbr>Of<wbr>Drafting<wbr>Cards<wbr>This<wbr>Round]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Face<wbr>Up<wbr>Draft<wbr>Effect/May<wbr>Turn<wbr>This<wbr>Draft<wbr>Card<wbr>Face<wbr>Down_Look<wbr>At<wbr>An<wbr>Unopened<wbr>Booster<wbr>Pack<wbr>Or<wbr>ABooster<wbr>Pack<wbr>Not<wbr>Being<wbr>Looked<wbr>At]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Face<wbr>Up<wbr>Draft<wbr>Effect/May<wbr>Turn<wbr>This<wbr>Draft<wbr>Card<wbr>Face<wbr>Down_Look<wbr>At<wbr>Next<wbr>Card<wbr>Drafted<wbr>By<wbr>Player<wbr>Of<wbr>Choice]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Future<wbr>Player<wbr>Effect/Can<wbr>Cast<wbr>Only<wbr>One<wbr>More<wbr>Spell<wbr>This<wbr>Turn]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Future<wbr>Player<wbr>Effect/May<wbr>Cast<wbr>Their<wbr>Next<wbr>Spell<wbr>This<wbr>Turn<wbr>As<wbr>Though<wbr>It<wbr>Had<wbr>Flash<wbr>With<wbr>Effects]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Future<wbr>Player<wbr>Effect/May<wbr>Cast<wbr>Their<wbr>Next<wbr>Spell<wbr>This<wbr>Turn<wbr>For<wbr>Alternate<wbr>Cost]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Future<wbr>Player<wbr>Effect/Next<wbr>Card<wbr>Played<wbr>This<wbr>Can<wbr>Can<wbr>Be<wbr>Played<wbr>As<wbr>Though<wbr>It<wbr>Had<wbr>Flash]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Game<wbr>Effect/Defending<wbr>Players<wbr>Choose<wbr>Creatures<wbr>To<wbr>Defend<wbr>Attackers<wbr>At<wbr>Random]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Game<wbr>Effect/Permanent<wbr>Cant<wbr>Phase<wbr>In]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Game<wbr>Effect/Permanents<wbr>Cant<wbr>Phase<wbr>In]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Game<wbr>Effect/Permanents<wbr>Tapped<wbr>By<wbr>Player<wbr>For<wbr>Mana<wbr>Produce<wbr>Colorless<wbr>Instead]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Game<wbr>Effect/Spells<wbr>And<wbr>Abilities<wbr>Cant<wbr>Target<wbr>Permanents]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Group<wbr>Exiled<wbr>Effect/One<wbr>May<wbr>Be<wbr>Played<wbr>By]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Group<wbr>Filter/Different<wbr>Names]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Group<wbr>Filter/Share<wbr>ACard<wbr>Type]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Letter/The<wbr>Chosen<wbr>Letter]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Mana<wbr>Symbol/Mana<wbr>Cost<wbr>C]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Mana<wbr>Use<wbr>Modifier/Can<wbr>Only<wbr>Spend<wbr>On<wbr>Spells]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Name<wbr>Filter/Named<wbr>Card]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[PT/PT]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Permanent<wbr>Rule/Abilities<wbr>Cant<wbr>Be<wbr>Activated]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Permanent<wbr>Rule/Cant<wbr>Attack]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Permanent<wbr>Rule/Cant<wbr>Block]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Player<wbr>Effect/Cant<wbr>Cast<wbr>Spells]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Player<wbr>Effect/Cant<wbr>Play<wbr>Lands]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Player<wbr>Effect/Cant<wbr>Search<wbr>Libraries]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Players<wbr>And<wbr>Permanents/APlayer<wbr>Or<wbr>APermanent]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Pregame<wbr>Action/Exile<wbr>Number<wbr>Drafted<wbr>Cards<wbr>Not<wbr>In<wbr>Deck]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Protectable/From<wbr>Types]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Protectable<wbr>Color/Any<wbr>Color]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Protectable<wbr>Color/Colors<wbr>Of<wbr>Permanents]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Replacement<wbr>Action<wbr>Would<wbr>Enter/Enters<wbr>With<wbr>Number<wbr>Counters]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Replacement<wbr>Action<wbr>Would<wbr>Enter/Reflexive<wbr>Enters]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Resolve<wbr>Action/Exile<wbr>Resolving<wbr>Spell<wbr>And<wbr>Plot<wbr>It]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Resolve<wbr>Action/Exile<wbr>Resolving<wbr>Spell<wbr>With<wbr>Number<wbr>Counters<wbr>Of<wbr>Type<wbr>And<wbr>Effects]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Settable<wbr>Color/Simple<wbr>Color<wbr>List]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Settable<wbr>Color/The<wbr>Chosen<wbr>Color]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Affinity]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Assist]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Blitz]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Cant<wbr>Be<wbr>Countered<wbr>By<wbr>Spells]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Conspire]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Decrease<wbr>Mana<wbr>Cost]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Delve]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Enters<wbr>Tapped]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Evoke]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/If]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Increase<wbr>Mana<wbr>Cost]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/May<wbr>Cast<wbr>As<wbr>Though<wbr>It<wbr>Had<wbr>Flash]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Offspring]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Resolves<wbr>Into<wbr>Exile<wbr>Instead<wbr>Of<wbr>Graveyard<wbr>With<wbr>ACounter]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Resolves<wbr>Into<wbr>Exile<wbr>Instead<wbr>Of<wbr>Graveyard]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Resolves<wbr>Into<wbr>Hand<wbr>Instead<wbr>Of<wbr>Graveyard]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Riot]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Ripple]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Undaunted]</code> |  | 1 |  |
| <code>Operand::<wbr>Term[Spell<wbr>Effect/Wither]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Card<wbr>Type/Planeswalker]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Color/Any<wbr>Color]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Color/The<wbr>Chosen<wbr>Color]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Counter<wbr>Type/Dream<wbr>Counter]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Counter<wbr>Type/Hour<wbr>Counter]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Counter<wbr>Type/Luck<wbr>Counter]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Counter<wbr>Type/Time<wbr>Counter]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Creature<wbr>Type/Camarid]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Creature<wbr>Type/Citizen]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Creature<wbr>Type/Gamma]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Creature<wbr>Type/Hero]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Creature<wbr>Type/Human]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Creature<wbr>Type/Saproling]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Creature<wbr>Type/Thrull]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Creature<wbr>Type/Vampire]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Creature<wbr>Type<wbr>Word/The<wbr>First<wbr>Chosen<wbr>Creature<wbr>Type]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Creature<wbr>Type<wbr>Word/The<wbr>Second<wbr>Chosen<wbr>Creature<wbr>Type]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Draft<wbr>Action/Guess<wbr>Name<wbr>Of<wbr>Next<wbr>Card<wbr>APlayer<wbr>Drafts<wbr>From<wbr>This<wbr>Pack<wbr>And<wbr>They<wbr>Reveal<wbr>That<wbr>Card]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Draft<wbr>Action/May<wbr>Add<wbr>Booster<wbr>Back<wbr>To<wbr>Draft]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Draft<wbr>Action/May<wbr>Look<wbr>At<wbr>Next<wbr>Craft<wbr>Drafted<wbr>From<wbr>This<wbr>Pack]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Draft<wbr>Action/Note<wbr>Player<wbr>Who<wbr>Passed<wbr>Pack<wbr>To<wbr>You]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Draft<wbr>Action/Reveal<wbr>And<wbr>Note<wbr>Name<wbr>Of<wbr>Next<wbr>Drafted<wbr>Card]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Phased<wbr>Out<wbr>Effect/Tap<wbr>As<wbr>Phases<wbr>In]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Player<wbr>Effect/Cant<wbr>Cast<wbr>Spells]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Simple<wbr>Color/White]</code> |  | 1 |  |
| <code>Operand::<wbr>Vocabulary[Unspent<wbr>Mana/Any<wbr>Unspent<wbr>Mana]</code> |  | 1 |  |
| <code>Operation::<wbr>Choose<wbr>Defender</code> |  | 1 |  |
| <code>Operation::<wbr>Create<wbr>Trigger<wbr>Rule</code> |  | 1 |  |
| <code>Operation::<wbr>Each<wbr>Object</code> |  | 1 |  |
| <code>Operation::<wbr>Fight<wbr>Each</code> |  | 1 |  |
| <code>Operation::<wbr>Players<wbr>Pay<wbr>Repeatedly</code> |  | 1 |  |
| <code>Operation::<wbr>Populate</code> |  | 1 |  |
| <code>Operation::<wbr>Redistribute<wbr>Life</code> |  | 1 | 1 |
| <code>Operation::<wbr>Reduce<wbr>Speed</code> |  | 1 |  |
| <code>Operation::<wbr>Restart<wbr>Game</code> |  | 1 |  |
| <code>Operation::<wbr>Retarget<wbr>Each</code> |  | 1 |  |
| <code>Operation::<wbr>Turn<wbr>Face<wbr>Down<wbr>As</code> |  | 1 | 1 |
| <code>Pair<wbr>Event::<wbr>Championed<wbr>With</code> |  | 1 |  |
| <code>Pair<wbr>Event::<wbr>Enlists</code> |  | 1 |  |
| <code>Pair<wbr>Event::<wbr>Enters<wbr>Attached<wbr>To</code> |  | 1 |  |
| <code>Pair<wbr>Event::<wbr>Mentors</code> |  | 1 |  |
| <code>Pile<wbr>Visibility::<wbr>Face<wbr>Down</code> |  | 1 |  |
| <code>Pile<wbr>Visibility::<wbr>Face<wbr>Up</code> |  | 1 |  |
| <code>Play<wbr>Cost::<wbr>Reduced</code> |  | 1 |  |
| <code>Player<wbr>Action::<wbr>Be<wbr>Targeted</code> |  | 1 |  |
| <code>Player<wbr>Action::<wbr>Become<wbr>Monarch</code> |  | 1 |  |
| <code>Player<wbr>Action::<wbr>Block<wbr>With</code> |  | 1 |  |
| <code>Player<wbr>Action::<wbr>Discard<wbr>Cards</code> |  | 1 |  |
| <code>Player<wbr>Action::<wbr>Exile<wbr>Objects</code> |  | 1 |  |
| <code>Player<wbr>Action::<wbr>Play<wbr>Card</code> |  | 1 |  |
| <code>Player<wbr>Action::<wbr>Venture<wbr>Into<wbr>Dungeon</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Bottoms<wbr>While<wbr>Scrying</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Chooses<wbr>Ring<wbr>Bearer</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Claims<wbr>Prize</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Declines<wbr>Cumulative<wbr>Upkeep</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Discards<wbr>At<wbr>Random</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Discovers</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Draws<wbr>Revealed<wbr>Card</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Enters<wbr>Unplayed</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Flips<wbr>Coins</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Forages</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Foretells</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Gives<wbr>Gift</code> |  | 1 | 1 |
| <code>Player<wbr>Event::<wbr>Groups<wbr>Into<wbr>Piles</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Guesses</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Investigates</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Loses<wbr>Coin<wbr>Flip</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Manifests<wbr>Dread</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Mills</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Opens<wbr>Attraction</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Pays<wbr>Cumulative<wbr>Upkeep</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Pays<wbr>Life</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Places<wbr>Sticker</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Plays<wbr>Land<wbr>Not<wbr>From<wbr>Hand</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Puts<wbr>Ability<wbr>Sticker</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Puts<wbr>Art<wbr>Sticker</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Puts<wbr>Name<wbr>Sticker</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Rolls<wbr>Highest<wbr>Natural</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Rolls<wbr>Natural20</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Sacrifices<wbr>For<wbr>Emerge</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Selects<wbr>Mode<wbr>At<wbr>Random</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Selects<wbr>Targets<wbr>At<wbr>Random</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Solves<wbr>Case</code> |  | 1 |  |
| <code>Player<wbr>Event::<wbr>Untaps<wbr>During<wbr>Untap<wbr>Step</code> |  | 1 |  |
| <code>Player<wbr>History::<wbr>Activated<wbr>Exhaust</code> |  | 1 |  |
| <code>Player<wbr>History::<wbr>Activated<wbr>Graveyard<wbr>Ability</code> |  | 1 |  |
| <code>Player<wbr>History::<wbr>Attacked<wbr>With</code> |  | 1 |  |
| <code>Player<wbr>History::<wbr>Cast<wbr>Spell</code> |  | 1 |  |
| <code>Player<wbr>History::<wbr>Paid<wbr>Or<wbr>Lost<wbr>Energy</code> |  | 1 |  |
| <code>Player<wbr>History::<wbr>Permanent<wbr>Entered</code> |  | 1 |  |
| <code>Player<wbr>History::<wbr>Played<wbr>From<wbr>Exile</code> |  | 1 |  |
| <code>Player<wbr>History::<wbr>Played<wbr>Land<wbr>Not<wbr>From<wbr>Hand</code> |  | 1 |  |
| <code>Player<wbr>History::<wbr>Rolled<wbr>Die</code> |  | 1 |  |
| <code>Player<wbr>History::<wbr>Was<wbr>Monarch</code> |  | 1 |  |
| <code>Player<wbr>Keyword::<wbr>Hexproof<wbr>From</code> |  | 1 |  |
| <code>Player<wbr>Number::<wbr>Cards<wbr>Cycled<wbr>Or<wbr>Discarded<wbr>This<wbr>Turn</code> |  | 1 |  |
| <code>Player<wbr>Number::<wbr>Cards<wbr>Drawn<wbr>This<wbr>Turn</code> |  | 1 |  |
| <code>Player<wbr>Number::<wbr>Commander<wbr>Color<wbr>Identity</code> |  | 1 |  |
| <code>Player<wbr>Number::<wbr>Descents<wbr>This<wbr>Turn</code> |  | 1 |  |
| <code>Player<wbr>Number::<wbr>Dungeons<wbr>Completed</code> |  | 1 |  |
| <code>Player<wbr>Number::<wbr>Energy</code> |  | 1 |  |
| <code>Player<wbr>Number::<wbr>Energy<wbr>Paid<wbr>Or<wbr>Lost<wbr>This<wbr>Turn</code> |  | 1 |  |
| <code>Player<wbr>Number::<wbr>Starting<wbr>Deck<wbr>Size</code> |  | 1 |  |
| <code>Player<wbr>Number::<wbr>Unspent<wbr>Mana<wbr>Of</code> |  | 1 |  |
| <code>Player<wbr>Pair<wbr>Action::<wbr>Control<wbr>Next<wbr>Combat</code> |  | 1 |  |
| <code>Player<wbr>Ref::<wbr>As<wbr>Of</code> |  | 1 |  |
| <code>Player<wbr>Ref::<wbr>Noted<wbr>For</code> |  | 1 |  |
| <code>Player<wbr>Ref::<wbr>Other<wbr>Chosen</code> |  | 1 |  |
| <code>Player<wbr>Ref::<wbr>Sole<wbr>Target<wbr>Of</code> |  | 1 |  |
| <code>Player<wbr>Ref::<wbr>Ward<wbr>Payer</code> |  | 1 |  |
| <code>Player<wbr>Rule::<wbr>Activation<wbr>Timing</code> |  | 1 |  |
| <code>Player<wbr>Rule::<wbr>As<wbr>Mana<wbr>Empties</code> |  | 1 |  |
| <code>Player<wbr>Rule::<wbr>Attack<wbr>Without<wbr>Tapping</code> |  | 1 |  |
| <code>Player<wbr>Rule::<wbr>Blocker<wbr>Limit</code> |  | 1 |  |
| <code>Player<wbr>Rule::<wbr>Cascade<wbr>Put</code> |  | 1 |  |
| <code>Player<wbr>Rule::<wbr>Damage<wbr>Does<wbr>Not<wbr>Cause<wbr>Life<wbr>Loss</code> |  | 1 |  |
| <code>Player<wbr>Rule::<wbr>Devotion<wbr>Bonus</code> |  | 1 |  |
| <code>Player<wbr>Rule::<wbr>Draws<wbr>During<wbr>Draw<wbr>Step<wbr>Of</code> |  | 1 |  |
| <code>Player<wbr>Rule::<wbr>Spend<wbr>Mana<wbr>As<wbr>Limited</code> |  | 1 |  |
| <code>Player<wbr>Rule::<wbr>Surveil<wbr>Bonus</code> |  | 1 |  |
| <code>Player<wbr>Rule::<wbr>Tap<wbr>Others<wbr>For<wbr>Mana</code> |  | 1 |  |
| <code>Player<wbr>Rule::<wbr>Untap<wbr>Only<wbr>One<wbr>Of<wbr>Types</code> |  | 1 |  |
| <code>Player<wbr>Rule::<wbr>Untaps<wbr>During<wbr>Untap<wbr>Step<wbr>Of</code> |  | 1 |  |
| <code>Player<wbr>Set::<wbr>Damage<wbr>Recipients</code> |  | 1 |  |
| <code>Player<wbr>State::<wbr>Can<wbr>Draw</code> |  | 1 |  |
| <code>Player<wbr>State::<wbr>Could<wbr>Mulligan</code> |  | 1 |  |
| <code>Player<wbr>State::<wbr>Rolled<wbr>Highest</code> |  | 1 |  |
| <code>Player<wbr>State::<wbr>Shuffled<wbr>This<wbr>Way</code> |  | 1 |  |
| <code>Player<wbr>State::<wbr>Starting<wbr>Player</code> |  | 1 |  |
| <code>Prior<wbr>Outcome::<wbr>Art<wbr>Sticker</code> |  | 1 |  |
| <code>Prior<wbr>Outcome::<wbr>Freerunning<wbr>Paid</code> |  | 1 |  |
| <code>Prior<wbr>Outcome::<wbr>Mayhem<wbr>Paid</code> |  | 1 |  |
| <code>Prior<wbr>Outcome::<wbr>No<wbr>Life<wbr>Paid</code> |  | 1 |  |
| <code>Prior<wbr>Outcome::<wbr>No<wbr>Spell<wbr>Cast</code> |  | 1 |  |
| <code>Property::<wbr>Total<wbr>Power<wbr>And<wbr>Toughness</code> |  | 1 | 1 |
| <code>Recipients::<wbr>Damaged<wbr>By<wbr>Event</code> |  | 1 |  |
| <code>Replaced<wbr>Object<wbr>Event::<wbr>Adapts</code> |  | 1 |  |
| <code>Replaced<wbr>Object<wbr>Event::<wbr>Connives</code> |  | 1 |  |
| <code>Replaced<wbr>Object<wbr>Event::<wbr>Explores</code> |  | 1 |  |
| <code>Replaced<wbr>Object<wbr>Event::<wbr>Untaps<wbr>In<wbr>Untap<wbr>Step</code> |  | 1 |  |
| <code>Replaced<wbr>Player<wbr>Event::<wbr>Begin<wbr>Draw<wbr>Step</code> |  | 1 |  |
| <code>Replaced<wbr>Player<wbr>Event::<wbr>Flip<wbr>Coin</code> |  | 1 |  |
| <code>Replaced<wbr>Player<wbr>Event::<wbr>Gain<wbr>Life<wbr>By<wbr>Effect</code> |  | 1 |  |
| <code>Replaced<wbr>Player<wbr>Event::<wbr>Learn</code> |  | 1 |  |
| <code>Replaced<wbr>Player<wbr>Event::<wbr>Pay<wbr>Life</code> |  | 1 |  |
| <code>Replaced<wbr>Player<wbr>Event::<wbr>Planeswalk</code> |  | 1 |  |
| <code>Replaced<wbr>Player<wbr>Event::<wbr>Proliferate</code> |  | 1 |  |
| <code>Replaced<wbr>Player<wbr>Event::<wbr>Roll<wbr>D6</code> |  | 1 |  |
| <code>Replaced<wbr>Player<wbr>Event::<wbr>Roll<wbr>Planar<wbr>Die</code> |  | 1 |  |
| <code>Replaced<wbr>Player<wbr>Event::<wbr>Search<wbr>Library</code> |  | 1 |  |
| <code>Replaced<wbr>Player<wbr>Event::<wbr>Untap<wbr>Permanents</code> |  | 1 |  |
| <code>Replacement<wbr>Event::<wbr>Copy<wbr>Spell</code> |  | 1 |  |
| <code>Replacement<wbr>Event::<wbr>Countered</code> |  | 1 |  |
| <code>Replacement<wbr>Event::<wbr>Draw<wbr>Caused<wbr>By</code> |  | 1 |  |
| <code>Replacement<wbr>Event::<wbr>Each<wbr>Point</code> |  | 1 |  |
| <code>Replacement<wbr>Event::<wbr>Produce<wbr>Color</code> |  | 1 |  |
| <code>Rule<wbr>Change::<wbr>Attacks<wbr>When<wbr>Attacking</code> |  | 1 |  |
| <code>Rule<wbr>Change::<wbr>Block<wbr>While<wbr>Tapped</code> |  | 1 |  |
| <code>Rule<wbr>Change::<wbr>Damage<wbr>Stays<wbr>Marked</code> |  | 1 |  |
| <code>Rule<wbr>Change::<wbr>Own<wbr>Activation<wbr>Cost</code> |  | 1 |  |
| <code>Rule<wbr>Change::<wbr>Tap<wbr>Power<wbr>Multiplier</code> |  | 1 |  |
| <code>Selection<wbr>Constraint::<wbr>Total<wbr>Mana<wbr>Symbols</code> |  | 1 |  |
| <code>Skipped<wbr>Part::<wbr>Combat<wbr>Phase<wbr>This<wbr>Turn</code> |  | 1 |  |
| <code>Spell<wbr>Cost<wbr>Modifier::<wbr>Minimum</code> |  | 1 |  |
| <code>Spell<wbr>Cost<wbr>Modifier::<wbr>Optional<wbr>Additional</code> |  | 1 |  |
| <code>Spend<wbr>As::<wbr>Color<wbr>As<wbr>Any<wbr>Color</code> |  | 1 |  |
| <code>Spend<wbr>As::<wbr>Colorless<wbr>As<wbr>Any<wbr>Color</code> |  | 1 |  |
| <code>Spend<wbr>As::<wbr>Snow<wbr>As<wbr>Any<wbr>Color</code> |  | 1 |  |
| <code>Stack<wbr>Trait::<wbr>Of<wbr>Emblem</code> |  | 1 |  |
| <code>Sticker<wbr>Kind::<wbr>Ability</code> |  | 1 |  |
| <code>Sticker<wbr>Kind::<wbr>Power<wbr>Toughness</code> |  | 1 |  |
| <code>Sticker<wbr>Measure::<wbr>Names</code> |  | 1 |  |
| <code>Sticker<wbr>Measure::<wbr>Names<wbr>Beginning<wbr>With</code> |  | 1 |  |
| <code>Sticker<wbr>Measure::<wbr>Total<wbr>Power</code> |  | 1 |  |
| <code>Sticker<wbr>Measure::<wbr>Total<wbr>Toughness</code> |  | 1 |  |
| <code>Turn<wbr>Point::<wbr>Extra<wbr>Turn<wbr>Begins</code> |  | 1 |  |
| <code>Turn<wbr>Section::<wbr>Combat</code> |  | 1 |  |
| <code>Turn<wbr>Section::<wbr>Main</code> |  | 1 |  |
| <code>Turn<wbr>Section::<wbr>Untap</code> |  | 1 |  |
| <code>Turn<wbr>Window::<wbr>Before<wbr>End<wbr>Of<wbr>Combat<wbr>Step</code> |  | 1 |  |
| <code>Turn<wbr>Window::<wbr>Before<wbr>End<wbr>Step</code> |  | 1 |  |
| <code>Turn<wbr>Window::<wbr>Before<wbr>First<wbr>Combat</code> |  | 1 |  |
| <code>Turn<wbr>Window::<wbr>End<wbr>Of<wbr>Combat<wbr>Step</code> |  | 1 |  |
| <code>Turn<wbr>Window::<wbr>Extra<wbr>Turn</code> |  | 1 |  |
| <code>Turn<wbr>Window::<wbr>First<wbr>End<wbr>Step</code> |  | 1 |  |
| <code>Turn<wbr>Window::<wbr>Untap<wbr>Step</code> |  | 1 |  |
| <code>Type<wbr>Class::<wbr>Nonland</code> |  | 1 |  |
| <code>Type<wbr>Class::<wbr>Permanent</code> |  | 1 |  |
| <code>Unique<wbr>Ability::<wbr>All<wbr>Damage<wbr>Withers</code> |  | 1 |  |
| <code>Unique<wbr>Object<wbr>Rule::<wbr>Assigns<wbr>As<wbr>Though<wbr>Power<wbr>Positive</code> |  | 1 |  |
| <code>Unique<wbr>Object<wbr>Rule::<wbr>Blocked<wbr>By<wbr>Exactly<wbr>One</code> |  | 1 |  |
| <code>Unique<wbr>Object<wbr>Rule::<wbr>Blocked<wbr>Only<wbr>By<wbr>All</code> |  | 1 |  |
| <code>Unique<wbr>Object<wbr>Rule::<wbr>Cast<wbr>While<wbr>Searched</code> |  | 1 |  |
| <code>Unique<wbr>Object<wbr>Rule::<wbr>Colorless<wbr>Source<wbr>Of<wbr>Damage</code> |  | 1 |  |
| <code>Unique<wbr>Object<wbr>Rule::<wbr>Damage<wbr>To<wbr>It<wbr>Unpreventable</code> |  | 1 |  |
| <code>Unique<wbr>Object<wbr>Rule::<wbr>Destroyed<wbr>Only<wbr>By<wbr>Single<wbr>Source</code> |  | 1 |  |
| <code>Unique<wbr>Object<wbr>Rule::<wbr>Lethal<wbr>Damage<wbr>Uses<wbr>Power</code> |  | 1 |  |
| <code>Unique<wbr>Object<wbr>Rule::<wbr>Survives<wbr>Zero<wbr>Loyalty</code> |  | 1 |  |
| <code>Unique<wbr>Player<wbr>Rule::<wbr>Discard<wbr>This<wbr>At<wbr>Instant<wbr>Speed</code> |  | 1 |  |
| <code>Unique<wbr>Player<wbr>Rule::<wbr>Draws<wbr>From<wbr>Bottom<wbr>Of<wbr>Library</code> |  | 1 |  |
| <code>Unique<wbr>Player<wbr>Rule::<wbr>First<wbr>Two<wbr>Coin<wbr>Flips<wbr>Win</code> |  | 1 |  |
| <code>Unique<wbr>Player<wbr>Rule::<wbr>Note<wbr>Exiled<wbr>Mana<wbr>Value</code> |  | 1 |  |
| <code>Unique<wbr>Player<wbr>Rule::<wbr>Radiation<wbr>Gains<wbr>Life</code> |  | 1 |  |
| <code>Value<wbr>Kind::<wbr>Color<wbr>And<wbr>Creature<wbr>Type</code> |  | 1 |  |
| <code>Value<wbr>Kind::<wbr>Letter</code> |  | 1 |  |
| <code>Value<wbr>Kind::<wbr>Nonbasic<wbr>Land<wbr>Type</code> |  | 1 |  |
| <code>Value<wbr>Kind::<wbr>Permanent<wbr>Type</code> |  | 1 |  |
| <code>Vote<wbr>Option::<wbr>Object</code> |  | 1 |  |

</details>

<details>
<summary>Every reason, Engine: what lowered cards still need: 173 rows</summary>

| Kind | In rules text | Cards | Only gap |
|---|---|---|---|
| <code>engine:mechanic Morph</code> | the keyword morph | 153 | 47 |
| <code>engine:mechanic Kicker</code> | the keyword kicker | 126 |  |
| <code>engine:static filter subtype</code> | static filter subtype | 118 |  |
| <code>engine:mechanic Convoke</code> | the keyword convoke | 109 | 45 |
| <code>engine:mechanic Affinity</code> | the keyword affinity | 80 | 39 |
| <code>engine:mechanic Suspend</code> | the keyword suspend | 70 | 21 |
| <code>engine:mechanic Station</code> | the keyword station | 66 |  |
| <code>engine:mechanic Cumulative<wbr>Upkeep</code> | the keyword cumulative upkeep | 64 | 10 |
| <code>engine:mechanic Unearth</code> | the keyword unearth | 59 | 27 |
| <code>engine:mechanic Madness</code> | the keyword madness | 57 | 27 |
| <code>engine:mechanic Toxic</code> | the keyword toxic | 54 | 9 |
| <code>engine:mechanic Foretell</code> | the keyword foretell | 52 | 16 |
| <code>engine:mechanic Cascade</code> | the keyword cascade | 47 | 18 |
| <code>engine:mechanic Echo</code> | the keyword echo | 46 | 32 |
| <code>engine:mechanic Disguise</code> | the keyword disguise | 43 | 6 |
| <code>engine:mechanic Bestow</code> | the keyword bestow | 42 | 22 |
| <code>engine:activate once each turn</code> | activate once each turn | 41 |  |
| <code>engine:mechanic Start<wbr>Your<wbr>Engines</code> | the keyword start your engines | 41 |  |
| <code>engine:mechanic Exalted</code> | the keyword exalted | 39 | 21 |
| <code>engine:mechanic Escape</code> | the keyword escape | 37 |  |
| <code>engine:mechanic Rebound</code> | the keyword rebound | 37 | 11 |
| <code>engine:mechanic Bushido</code> | the keyword bushido | 36 | 19 |
| <code>engine:mechanic Ninjutsu</code> | the keyword ninjutsu | 36 | 6 |
| <code>engine:mechanic Evoke</code> | the keyword evoke | 35 | 15 |
| <code>engine:mechanic Storm</code> | the keyword storm | 35 | 12 |
| <code>engine:mechanic Plot</code> | the keyword plot | 34 | 8 |
| <code>engine:mechanic Myriad</code> | the keyword myriad | 33 | 7 |
| <code>engine:mechanic Firebending</code> | the keyword firebending | 32 | 4 |
| <code>engine:mechanic Warp</code> | the keyword warp | 32 | 8 |
| <code>engine:mechanic Banding</code> | the keyword banding | 31 | 12 |
| <code>engine:mechanic Megamorph</code> | the keyword megamorph | 31 | 9 |
| <code>engine:mechanic Persist</code> | the keyword persist | 31 | 4 |
| <code>engine:mechanic Saddle</code> | the keyword saddle | 31 |  |
| <code>engine:mechanic Splice<wbr>Onto</code> | the keyword splice onto | 30 | 15 |
| <code>engine:mechanic Encore</code> | the keyword encore | 29 | 12 |
| <code>engine:mechanic Buyback</code> | the keyword buyback | 28 | 11 |
| <code>engine:mechanic Delve</code> | the keyword delve | 28 | 13 |
| <code>engine:mechanic Sneak</code> | the keyword sneak | 27 | 6 |
| <code>engine:mechanic Soulshift</code> | the keyword soulshift | 27 | 20 |
| <code>engine:protection quality</code> | protection quality | 27 | 27 |
| <code>engine:mechanic Improvise</code> | the keyword improvise | 26 | 11 |
| <code>engine:mechanic Undying</code> | the keyword undying | 26 | 10 |
| <code>engine:mechanic Soulbond</code> | the keyword soulbond | 25 |  |
| <code>engine:mechanic Devour</code> | the keyword devour | 24 | 8 |
| <code>engine:mechanic Exploit</code> | the keyword exploit | 24 |  |
| <code>engine:mechanic Split<wbr>Second</code> | the keyword split second | 24 | 9 |
| <code>engine:mechanic Evolve</code> | the keyword evolve | 23 | 7 |
| <code>engine:mechanic Modular</code> | the keyword modular | 23 | 12 |
| <code>engine:mechanic Ascend</code> | the keyword ascend | 22 |  |
| <code>engine:mechanic Bloodthirst</code> | the keyword bloodthirst | 22 | 12 |
| <code>engine:mechanic Dash</code> | the keyword dash | 22 | 11 |
| <code>engine:token count</code> | token count | 22 |  |
| <code>engine:mechanic Renown</code> | the keyword renown | 21 | 10 |
| <code>engine:activated X</code> | activated X | 20 |  |
| <code>engine:mechanic Bargain</code> | the keyword bargain | 20 |  |
| <code>engine:mechanic Living<wbr>Weapon</code> | the keyword living weapon | 20 | 13 |
| <code>engine:mechanic Mentor</code> | the keyword mentor | 20 | 8 |
| <code>engine:mechanic Miracle</code> | the keyword miracle | 20 | 7 |
| <code>engine:mechanic Offspring</code> | the keyword offspring | 20 | 8 |
| <code>engine:mechanic Replicate</code> | the keyword replicate | 20 | 7 |
| <code>engine:mechanic Retrace</code> | the keyword retrace | 20 | 6 |
| <code>engine:mechanic Job<wbr>Select</code> | the keyword job select | 19 |  |
| <code>engine:mechanic Multikicker</code> | the keyword multikicker | 19 |  |
| <code>engine:mechanic Vanishing<wbr>Enters</code> | the keyword vanishing enters | 19 | 4 |
| <code>engine:filter same object</code> | filter same object | 18 |  |
| <code>engine:mechanic Decayed</code> | the keyword decayed | 18 | 4 |
| <code>engine:mechanic Umbra<wbr>Armor</code> | the keyword umbra armor | 18 | 9 |
| <code>engine:mechanic Annihilator</code> | the keyword annihilator | 17 |  |
| <code>engine:mechanic Blitz</code> | the keyword blitz | 17 | 6 |
| <code>engine:mechanic Reconfigure</code> | the keyword reconfigure | 17 | 5 |
| <code>engine:mechanic Sunburst</code> | the keyword sunburst | 17 | 2 |
| <code>engine:mechanic Assist</code> | the keyword assist | 16 | 11 |
| <code>engine:mechanic Embalm</code> | the keyword embalm | 16 | 7 |
| <code>engine:mechanic Extort</code> | the keyword extort | 16 | 8 |
| <code>engine:mechanic Fabricate</code> | the keyword fabricate | 16 | 12 |
| <code>engine:mechanic Melee</code> | the keyword melee | 16 | 4 |
| <code>engine:mechanic Scavenge</code> | the keyword scavenge | 16 | 9 |
| <code>engine:mechanic Squad</code> | the keyword squad | 16 | 3 |
| <code>engine:static filter colour</code> | static filter colour | 16 |  |
| <code>engine:mechanic Battle<wbr>Cry</code> | the keyword battle cry | 15 | 5 |
| <code>engine:mechanic Dredge</code> | the keyword dredge | 15 | 7 |
| <code>engine:mechanic Fading</code> | the keyword fading | 15 | 5 |
| <code>engine:mechanic Hideaway</code> | the keyword hideaway | 15 |  |
| <code>engine:mechanic Mayhem</code> | the keyword mayhem | 15 | 7 |
| <code>engine:mechanic Phasing</code> | the keyword phasing | 15 | 5 |
| <code>engine:mechanic Riot</code> | the keyword riot | 15 | 5 |
| <code>engine:filter number</code> | filter number | 14 |  |
| <code>engine:mechanic Basic<wbr>Suspend</code> | the keyword basic suspend | 14 |  |
| <code>engine:mechanic Casualty</code> | the keyword casualty | 14 | 3 |
| <code>engine:mechanic Emerge</code> | the keyword emerge | 14 |  |
| <code>engine:mechanic Jump<wbr>Start</code> | the keyword jump start | 14 | 6 |
| <code>engine:mechanic Mobilize</code> | the keyword mobilize | 14 | 6 |
| <code>engine:mechanic Transmute</code> | the keyword transmute | 14 | 3 |
| <code>engine:mechanic Unleash</code> | the keyword unleash | 14 | 8 |
| <code>engine:static filter keyword</code> | static filter keyword | 14 |  |
| <code>engine:mechanic Afflict</code> | the keyword afflict | 13 | 3 |
| <code>engine:mechanic Conspire</code> | the keyword conspire | 13 | 4 |
| <code>engine:mechanic For<wbr>Mirrodin</code> | the keyword for mirrodin | 13 | 7 |
| <code>engine:mechanic Graft</code> | the keyword graft | 13 | 1 |
| <code>engine:mechanic Training</code> | the keyword training | 13 | 4 |
| <code>engine:mechanic Afterlife</code> | the keyword afterlife | 12 | 7 |
| <code>engine:mechanic Champion</code> | the keyword champion | 12 | 4 |
| <code>engine:mechanic Enlist</code> | the keyword enlist | 12 | 6 |
| <code>engine:mechanic Eternalize</code> | the keyword eternalize | 12 | 5 |
| <code>engine:mechanic Freerunning</code> | the keyword freerunning | 12 | 5 |
| <code>engine:mechanic Harmonize</code> | the keyword harmonize | 12 | 5 |
| <code>engine:mechanic Ravenous</code> | the keyword ravenous | 12 |  |
| <code>engine:static filter any of</code> | static filter any of | 12 |  |
| <code>engine:enchant filter</code> | enchant filter | 11 | 5 |
| <code>engine:mechanic Prowl</code> | the keyword prowl | 11 |  |
| <code>engine:mechanic Reinforce</code> | the keyword reinforce | 11 | 6 |
| <code>engine:mechanic Spectacle</code> | the keyword spectacle | 11 | 4 |
| <code>engine:mechanic Tribute</code> | the keyword tribute | 11 |  |
| <code>engine:mechanic Beam<wbr>Me<wbr>Up</code> | the keyword beam me up | 10 | 5 |
| <code>engine:mechanic Dethrone</code> | the keyword dethrone | 10 | 4 |
| <code>engine:mechanic Haunt</code> | the keyword haunt | 10 |  |
| <code>engine:mechanic Surge</code> | the keyword surge | 10 | 4 |
| <code>engine:mechanic Web<wbr>Slinging</code> | the keyword web slinging | 10 | 4 |
| <code>engine:set of another player's zone</code> | set of another player's zone | 10 |  |
| <code>engine:static filter attacking</code> | static filter attacking | 10 |  |
| <code>engine:static filter two types</code> | static filter two types | 10 |  |
| <code>engine:cost discard at random</code> | cost discard at random | 9 |  |
| <code>engine:mechanic Amplify</code> | the keyword amplify | 9 | 3 |
| <code>engine:mechanic Demonstrate</code> | the keyword demonstrate | 9 | 1 |
| <code>engine:mechanic Increment</code> | the keyword increment | 9 | 2 |
| <code>engine:mechanic Ingest</code> | the keyword ingest | 9 |  |
| <code>engine:mechanic Storied</code> | the keyword storied | 9 |  |
| <code>engine:equip variant</code> | equip variant | 8 | 8 |
| <code>engine:mechanic Rampage</code> | the keyword rampage | 8 | 6 |
| <code>engine:token several</code> | token several | 8 | 8 |
| <code>engine:triggered mana ability</code> | triggered mana ability | 8 |  |
| <code>engine:mechanic Provoke</code> | the keyword provoke | 7 | 4 |
| <code>engine:mechanic Recover</code> | the keyword recover | 7 | 5 |
| <code>engine:mechanic Bands<wbr>With<wbr>Others</code> | the keyword bands with others | 6 |  |
| <code>engine:mechanic Compleated</code> | the keyword compleated | 6 |  |
| <code>engine:mechanic Flashback</code> | the keyword flashback | 6 |  |
| <code>engine:mechanic Undaunted</code> | the keyword undaunted | 6 | 3 |
| <code>engine:mechanic Impending</code> | the keyword impending | 5 |  |
| <code>engine:mechanic Ripple</code> | the keyword ripple | 5 | 4 |
| <code>engine:static filter not</code> | static filter not | 5 |  |
| <code>engine:static filter token</code> | static filter token | 5 |  |
| <code>engine:token tapped</code> | token tapped | 5 | 5 |
| <code>engine:cost untap</code> | cost untap | 4 |  |
| <code>engine:landwalk variant</code> | landwalk variant | 4 | 4 |
| <code>engine:mana choice outside an ability</code> | mana choice outside an ability | 4 |  |
| <code>engine:static filter supertype</code> | static filter supertype | 4 |  |
| <code>engine:token controller</code> | token controller | 4 | 4 |
| <code>engine:token makes tokens</code> | token makes tokens | 4 |  |
| <code>engine:token pt</code> | token pt | 4 | 4 |
| <code>engine:mechanic Gravestorm</code> | the keyword gravestorm | 3 | 1 |
| <code>engine:mechanic Vanishing</code> | the keyword vanishing | 3 |  |
| <code>engine:mechanic Bloodthirst<wbr>X</code> | the keyword bloodthirst x | 2 |  |
| <code>engine:mechanic Poisonous</code> | the keyword poisonous | 2 |  |
| <code>engine:static filter tapped</code> | static filter tapped | 2 |  |
| <code>engine:mechanic Absorb</code> | the keyword absorb | 1 |  |
| <code>engine:mechanic Annihilator<wbr>X</code> | the keyword annihilator x | 1 |  |
| <code>engine:mechanic Aura<wbr>Swamp</code> | the keyword aura swamp | 1 | 1 |
| <code>engine:mechanic Basic<wbr>Mayhem</code> | the keyword basic mayhem | 1 |  |
| <code>engine:mechanic Bestow<wbr>X</code> | the keyword bestow x | 1 |  |
| <code>engine:mechanic Casualty<wbr>X</code> | the keyword casualty x | 1 |  |
| <code>engine:mechanic Commander<wbr>Ninjutsu</code> | the keyword commander ninjutsu | 1 |  |
| <code>engine:mechanic Emerge<wbr>From<wbr>Artifact</code> | the keyword emerge from artifact | 1 |  |
| <code>engine:mechanic Equip</code> | the keyword equip | 1 |  |
| <code>engine:mechanic Foretell<wbr>X</code> | the keyword foretell x | 1 |  |
| <code>engine:mechanic Freerunning<wbr>X</code> | the keyword freerunning x | 1 |  |
| <code>engine:mechanic Frenzy</code> | the keyword frenzy | 1 |  |
| <code>engine:mechanic Read<wbr>Ahead</code> | the keyword read ahead | 1 |  |
| <code>engine:mechanic Space<wbr>Sculptor</code> | the keyword space sculptor | 1 |  |
| <code>engine:mechanic Sticker<wbr>Kicker</code> | the keyword sticker kicker | 1 |  |
| <code>engine:mechanic Surge<wbr>X</code> | the keyword surge x | 1 |  |
| <code>engine:mechanic Trample<wbr>Over<wbr>Planeswalkers</code> | the keyword trample over planeswalkers | 1 |  |
| <code>engine:mechanic Transfigure</code> | the keyword transfigure | 1 | 1 |
| <code>engine:mechanic Warp<wbr>X</code> | the keyword warp x | 1 |  |

</details>

<details>
<summary>Every reason, Compiler: shapes it refuses: 4 rows</summary>

| Kind | In rules text | Cards | Only gap |
|---|---|---|---|
| <code>compile:target register</code> |  | 12 |  |
| <code>compile:filter clauses</code> |  | 9 |  |
| <code>compile:filter atoms</code> |  | 1 |  |
| <code>compile:registers</code> |  | 1 |  |

</details>

## Bench

Instructions per unit from the committed baseline (commit `b8f12d7`, callgrind); the [methods](bench/methods.md) page names each unit.

<details>
<summary>Full numbers: instructions per unit: 6 rows</summary>

| Bench | Four seats | Eight seats | Four seats, first row |
|---|---|---|---|
| transition | 10,428 | 8,468 | n/a |
| cast_resolve | 311,942 | 567,363 | n/a |
| fork | 74,205 | 195,805 | n/a |
| search_mark | 23,463 | 27,317 | n/a |
| legal | 2,684 | 2,663 | n/a |
| real_game | 14,937 | n/a | n/a |

</details>

## Reviews

Findings filed in every [report](reports/README.md), by severity, and the latest review of main.

| Severity | Findings filed |
|---|---:|
| blocker | 133 |
| fix-soon | 210 |
| later | 89 |
| nit | 37 |
| perf | 55 |

Latest review of main: [review-main-870b6c6](reports/review-main-870b6c6.md), filed 2026-11-29 17:06 UTC: 21 blockers, 17 fix-soon.

## Merges per day

| Day | Pull requests merged |
|---|---:|
| 2026-11-28 | 1 |
| 2026-11-29 | 107 |
| 2026-11-30 | 2 |

## Keeping it current

```sh
python3 -I tools/analytics/analytics.py snapshot          # measure the tree, add its row, write this page
python3 -I tools/analytics/analytics.py backfill --git-log  # a row per merge on main, from git (read only)
python3 -I tools/analytics/analytics.py --check            # the gate: this page matches the data
```

---

*Provenance.* Measured at `88d6387741` on 2026-11-30 01:47. Counters and tools: counts from gx-ledger, the card census test and the review reports at that commit; instruction counts copied from the bench baseline measured at `b8f12d7605`. Every number on this page with its source file, row and counter: [`bench-manifest.json`](hld/spec/bench-manifest.json). Re-make it: `python3 -I tools/analytics/analytics.py snapshot`.
