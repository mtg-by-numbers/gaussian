# Cheaper decisions, same games, part 3

*Building a bot · part 13 of 14 · Cheaper decisions, same games, part 3 of 3*

A bot that searches plays the same game thousands of times in its head before it moves, so
every instruction the engine spends on a decision is paid again and again. This series is
about making those decisions cheaper without changing a single game. Since part 2, four more
such cuts have merged: two make the search seat 7 to 8% cheaper each, and two make an
ordinary decision about 2% and 6% cheaper (measured at `064db006a`, `fd337ac47`,
`7bcc9a9b5` and `b91383edc`, each cut's own base). Not one game came out differently.

> **The short version**
>
> - **Four exact cuts merged.** An exact cut skips work while every game stays move for move
>   what it was, checked by hashing whole games before and after.
> - **The biggest wins came from not asking questions with one answer** and from not
>   re-reading parts of the board that nothing could have changed.
> - **On the same two seeds, the two search-seat cuts together took 23.5% off** the search's
>   instructions (measured at `064db006a` and `fd337ac47`).
> - **The cuts are never added into one running total:** each is measured against its own
>   base, and between bases other merges can change the games themselves.
> - **One tempting cut was left out,** because nobody could show it keeps the games the same.

*Previously in this series: [part 2](27-cheaper-decisions-2.md) ended with the search seat
5.68% and then 6.97% cheaper (measured at `81a3d865b` and `06ddde5af`), and two local
prototypes that pointed further.*

![Each exact cut on its own measure and base: the search seat 5.68% and 6.97% lower in part 2, then 8.44% with #2592 and 7.43% with #2620; a decision of the R/G mirror 1.78% lower with #2630 and 6.08% with #2643.](img/30-cuts.svg)

Each bar is one cut, read on the measure it was taken with and against its own base. The bars
are not added: the bases and seeds differ, and between bases the games can differ too
([section 5](#5-two-cuts-in-sequence-and-no-running-total)).

<div class="stats"><a class="stat" href="#2-play-permits-by-reference-and-one-code-points-2592"><span class="stat-q">The search seat, #2592</span><span class="stat-v">&minus;8.44%</span><span class="stat-u">89.130 G to 81.603 G instructions, seeds 331 and 332</span><span class="stat-c">Callgrind, measured at 064db006a</span></a><a class="stat" href="#3-a-removal-of-all-abilities-walks-what-it-reaches-2620"><span class="stat-q">The search seat, #2620</span><span class="stat-v">&minus;7.43%</span><span class="stat-u">183.796 G to 170.142 G instructions, seeds 331 to 334</span><span class="stat-c">Callgrind, measured at fd337ac47</span></a><a class="stat" href="#4-two-cuts-on-a-decision-of-the-rg-mirror-2630-2643"><span class="stat-q">A decision, R/G mirror, #2643</span><span class="stat-v">&minus;6.08%</span><span class="stat-u">15,030.5 to 14,116.3 instructions a decision</span><span class="stat-c">perf stat, 1,600 games, measured at b91383edc</span></a><a class="stat" href="#how-the-numbers-were-taken"><span class="stat-q">Games any cut changed</span><span class="stat-v">0</span><span class="stat-u">32 of 32 search games per cut, 1,600 of 1,600 mirror games</span><span class="stat-c">per-game hashes and row hashes equal</span></a></div>

### How the numbers were taken

Two workloads carry every number on this page. The **search seat** is the tree-search bot
playing four-seat games against three copies of a simple scripted bot, `hbot`; its cost is
the instructions spent inside the search, counted exactly with Callgrind. **A decision** is
part 1's measure: a two-seat mirror match of red-green decks with random play, counted with
`perf stat` and divided by the number of decisions. "The same game" means what
[part 1](23-cheaper-decisions.md) defined: every decision posed and answered, the winner and
the final board all identical, which a hash over each game checks.

Nothing was measured again for this page: every number comes from a pull request body or the
search-seat notes, with its measure, workload and base commit.

<details>
<summary>Engineering notes: workloads, hashes and bases</summary>

Every number is taken from a pull request body or from the logs and notes of the search-seat
work, with its measure, workload and base commit. Nothing was measured again for this page.
"The same game" and the kinds of exact change are part 1's
([sections 1 to 3](23-cheaper-decisions.md#1-what-the-same-game-means)); the measures are part 2's
([section 1](27-cheaper-decisions-2.md#1-three-measures-not-one)). Main is read at `65c4237bb`.

- **The search seat:** the pair harness (`gx-run`'s `pair` example), the default tree arm
  `search-tree-100-settle-hbot` against three `hbot` seats, on the four m1 lists with stand-ins.
  Callgrind, one process a seed, instructions inside `SearchArm::answer` inclusive. A seed is four
  games, the search seat in each chair once.
- **Same search games:** a local probe, not on main, hashes each game twice: once over every
  decision posed and answered, the winners and a fingerprint of the final store; once over every
  search's outcome. Both cuts on the search seat were checked on 32 games, seeds 331 to 334 and
  301 to 304, and every hash matched.
- **A decision:** part 1's measure, `perf stat` user instructions a decision on the `play`
  runner, two seats, the R/G mirror, uniform policy, no journal: 400 seeds by 4 seat orders, less
  a 5-seed run for start-up, as #2630 and #2643 ran it, measured at `7bcc9a9b5` and `b91383edc`.
  Part 1 ran 200 seeds, so its numbers do not compare with these.
- **Same mirror games:** a hash over all 1,600 result rows, the `commit` field removed. Each row
  holds its game's own hash.

</details>

## 1. What merged since part 2

Four pull requests, in order: two on the search seat (#2592 and #2620) and two on an ordinary
decision of the mirror match (#2630 and #2643). Each one leaves every game as it was.

A fifth search change merged in the same days, resume inside held worlds (#2645). It is exact
only against the same search with held worlds switched on, and holding worlds itself changes
how the seat plays, so it does not make today's default any cheaper.
[Held worlds](28-held-worlds.md) tells that story.

<details>
<summary>Engineering notes: the four pull requests, their merge commits and bases</summary>

| Pull request | Merged as | What it skips | Measure | Change |
|---|---|---|---|--:|
| [#2592](https://github.com/mtg-by-numbers/gaussian/pull/2592) | `fd337ac47` | a copied array of filter rules; the probe ask at a point with one code | search seat | &minus;8.44% |
| [#2620](https://github.com/mtg-by-numbers/gaussian/pull/2620) | `7098fbb8b` | walking slots no ability-removing entry can reach | search seat | &minus;7.43% |
| [#2630](https://github.com/mtg-by-numbers/gaussian/pull/2630) | `8452ea56d` | reading a sorcery-timed spell in a shut window | a mirror decision | &minus;1.78% |
| [#2643](https://github.com/mtg-by-numbers/gaussian/pull/2643) | `df5db48c1` | walking every slot when an effect record comes or goes | a mirror decision | &minus;6.08% |

The bases are `064db006a`, `fd337ac47`, `7bcc9a9b5` and `b91383edc`, in that order. The fifth
change is [#2645](https://github.com/mtg-by-numbers/gaussian/pull/2645). It is exact against
the same search with held worlds, but holding worlds itself changes play, so it does not make
today's default cheaper. [Held worlds](28-held-worlds.md#4-what-it-costs) gives its cost and
[why it is exact](28-held-worlds.md#why-it-is-exact).

</details>

## 2. Play permits by reference, and one-code points (#2592)

Part 2 tried two ideas as local prototypes. #2592 brings both to main, and together they cut
the search seat's instructions by 8.44% (seeds 331 and 332, Callgrind, measured at
`064db006a`).

**Stop copying a rule the program already holds.** Some decks have a *play permit*: a rule
that lets a player play a card from somewhere other than their hand, say the top of their
library. Each time the engine listed what a player could do, it zeroed and filled a whole
array of filter rules for such a deck, and later copied rules out of it. Now it keeps a small
note (which card, which face, which rule) and reads the rule from the card program, which never changes during a game.
Same input, same answer, much less copying. This is about 3.7 points of the 8.44.

**Don't ask a question with only one possible answer.** At each point in its tree, the search
normally makes a scratch copy of the game and asks its rollout policy what to do there. But
when the list of options holds just one real choice, besides mana abilities, the answer is
already fixed. The new code skips the copy and the ask, and keeps the one side effect the ask
used to have. This is about 4.7 points.

<figure class="strip"><ol>
<li><b>A point in the tree</b><span>not a declaration</span></li>
<li class="hi"><b>One option left?</b><span>one code, setting aside mana abilities</span></li>
<li class="off"><b>Copy and ask: skipped</b><span>no answer could change the choice</span></li>
<li><b>Characteristics still read</b><span>the ask's one side effect is kept</span></li>
</ol></figure>

With #2592, the questions the search sent to its policy fell by more than half: from
452,069 to 188,365 over the two runs (Callgrind call counts, measured at `064db006a`).

<details>
<summary>Engineering notes: #2592 in detail</summary>

Part 2 measured both as local prototypes
([section 5](27-cheaper-decisions-2.md#5-how-far-exact-changes-go)). #2592 ports them to main.

- **Play permits, what it cut.** A permit source held a whole player rule, so every listing
  zeroed an array of filter rules when a deck had a play permit, and later copied rules out of
  it. A source now keeps the card, the face and the rule's index, and reads the rule from the
  program's own list. A rule the program lacks grants nothing.
- **Kind.** Skip work whose inputs did not move: the program does not change during a game, so
  a reference into it reads what the copy held.
- **One-code points, what it cut.** At a tree point that is not a declaration, a list with one
  code besides priority mana abilities has one candidate (`key::sole`). The probe copy and the
  policy ask are skipped; the `chars` pull the ask would have made still runs. It is off when
  `payment_plans` is over 1 or `skip_pass` is set. It does not overlap #2571, which skips asks
  only where the walk and the settle have one legal action.
- **Kind.** Part 2's new kind: skip a call whose answer is already fixed, and keep its one side
  effect. With one candidate, no answer of the probe can change the choice.
- **Measured.** Callgrind, seeds 331 and 332, measured at `064db006a`: 89.130 G to 81.603 G
  instructions, &minus;8.44% (seed 331 &minus;8.34%, seed 332 &minus;8.59%). Permits are about
  3.7 points of it and one-code points about 4.7.
- **Asks.** `hbot` asks over the two runs fell from 463,493 to 199,789, and the asks the search
  made from 452,069 to 188,365; the other 11,424 are the three `hbot` seats' own, the same in
  both (Callgrind call counts, measured at `064db006a`). The pull request gives 463,555 for the
  first count; the Callgrind files give 463,493.
- **Same games.** Per-game hashes equal on all 32 games. Two new tests: a permit reads its rule
  from the program, and a one-code point asks nothing; the second fails with the change forced
  off (14 asks).

</details>

### The cut that was left out

The same idea seems to apply one level up. Most searches, 2,759 of 3,753 (measured at
`81a3d865b`), have only one option at the very top, the root. Yet each still deals a guessed
world for the hidden cards and asks there, about 0.77% of the search seat's instructions
(measured at `81a3d865b`).

Skipping that would mean asking on the real board instead of a redealt one, and nobody showed
the answer is always the same. A cut that cannot be shown exact does not go in.

<details>
<summary>Engineering notes: the one-candidate root</summary>

**Left out: a one-candidate root without a world.** At `81a3d865b`, 2,759 of 3,753 searches had
one candidate at the root, and together they cost about 0.77% of the search seat's instructions,
measured at `81a3d865b`. Each still builds world 0 and asks there. Skipping the world means
asking on the real board instead of a redealt one, and that was not shown to give the same
answer, so it is not in #2592.

</details>

## 3. A removal of all abilities walks what it reaches (#2620)

Some effects strip every ability from a creature: think of an enchantment that turns a
creature into a vanilla body. When such an effect is live, the engine must recompute
characteristics carefully, because whether another static ability applies at all depends on
whether its source still has abilities (CR 613.6).

The engine's answer was blunt. While any such effect lasted, every refresh of the
characteristics view, the engine's cached answer to "what is each object right now", walked
every slot in the object table: every card in every hand, library and graveyard, on every
refresh, not only when the effect came or went.

![A schematic of the refresh while an effect that removes all abilities is live: before #2620 every slot in every zone is walked; with #2620 only the battlefield, each effect's source, attached objects and locked or named objects are.](img/30-reach.svg)

Pull request #2620 gives the refresh a precise reach. It walks the battlefield, plus every object an active
effect actually touches: each effect's source wherever it is, what that source is attached to,
and the objects a resolved effect locked in or named. Everything else is skipped.

**Why that is safe.** A static ability that filters what it affects only ever reaches objects
on the battlefield (CR 611.3a), and the compiler refuses one that reaches any other zone. So a
card in a library that no effect names cannot have changed, and what the view already holds
for it is what a full walk would compute. A check of every card in the pinned card data backs
it up: of the 37 compiled cards that remove all abilities, none reaches off the battlefield.

**How big.** 7.43% off the search seat over seeds 331 to 334 (Callgrind, measured at
`fd337ac47`), but the gain lands only where the games play such an effect: seed 331 dropped
19.5% and seed 332 12.5%, while seeds 333 and 334 barely moved.

<details>
<summary>Engineering notes: #2620 in detail</summary>

While any effect that removes all abilities was live, every `chars` refresh walked every slot
below the high-water mark: the header bit for such a removal sat in the set that widens a
refresh to every slot. That held on every refresh while the effect lasted, not only when it came
or went. The walk exists because whether a static is present at a layer depends on its source's
walked abilities (CR 613.6), and a source left unwalked would read its committed entry.

- **What it cut.** A new reach, `Reach::Reached` (`chars/seed/reached.rs`). While a removal is
  live, the refresh walks the battlefield segment; every entry's source, in any zone (CR 604.3,
  113.6); the object that source is attached to (CR 301.5f, 303.4m); and each locked set's
  members and named object (CR 611.2c). Every other reason to walk every slot is unchanged:
  dependency bits, control, a dirty source whose controller or abilities may have moved, a wide
  `ce` diff, a rebuild.
- **Why it is exact.** A filtered static scope passes only battlefield objects (CR 611.3a), and
  the compiler refuses a static scope in any other zone. So a slot outside the reach is off the
  battlefield, not dirty, and no entry's source, host, locked member or named object: no entry
  applies to it in a full walk, and its committed entry is what a full walk would give it.
- **The rules check.** In the pinned release at the time, 37 compiled cards remove all abilities:
  20 are statics on the attached object, 2 are battlefield-filter statics, and 15 are resolved
  effects on battlefield objects or on their own source on the battlefield. None reaches off the
  battlefield. The one card whose static removes abilities from cards in graveyards is refused.
  The reach is keyed by the entries, not by "battlefield only", so a removal that reaches a hand
  or graveyard object through a locked set or a named object is still walked.
- **Kind.** Skip work whose inputs did not move, with every input named.
- **Measured.** Callgrind, seeds 331 to 334, measured at `fd337ac47` (#2592 included): 183.796 G
  to 170.142 G instructions, &minus;7.43%. The gain is where the games play such an effect:
  seed 331 &minus;19.5%, 332 &minus;12.5%, 333 and 334 under 0.03%. The characteristics refresh
  closure fell from 62.45 G to 48.62 G; the number of searches, 6,680, did not move.
- **Same games.** Per-game hashes equal on all 32 games, and on the 16 Callgrind games. A new
  test, `remove_all_reach`, plays 24 games of 40 steps with a removal live from a battlefield
  static, an Aura and resolved effects, beside a lord, a static that works from the graveyard, a
  characteristic-defining ability that works in every zone and a self layer-4 static. After
  every step the incremental `chars` equals a rebuild from zero, and a library slot nothing
  reaches is never walked. Turning `Reached` off fails `ce_widen_sets`.
- **The figure** is a schematic: slot counts per zone are drawn for illustration, not taken
  from a game.

</details>

<details>
<summary>Full numbers: #2620 by seed, 5 rows</summary>

Callgrind, instructions inside `SearchArm::answer`, base and change each with the hash probe,
measured at `fd337ac47`.

| Seed | Before | After | Change |
|---|--:|--:|--:|
| 331 | 48.461 G | 39.003 G | &minus;19.5% |
| 332 | 33.331 G | 29.158 G | &minus;12.5% |
| 333 | 63.950 G | 63.933 G | &minus;0.03% |
| 334 | 38.055 G | 38.048 G | &minus;0.02% |
| All | 183.796 G | 170.142 G | &minus;7.43% |

The whole process, the three `hbot` seats and card loading included, fell from 426.3 G to
412.5 G instructions, &minus;3.2%, measured at `fd337ac47`.

</details>

## 4. Two cuts on a decision of the R/G mirror (#2630, #2643)

The other two cuts target an ordinary decision rather than the search, measured on the
two-seat red-green mirror. Both belong to the long-running effort to make a decision cheaper
(issue #2184).

### A shut window refuses a sorcery-speed spell first (#2630)

Most of the time a player cannot cast a sorcery: it is someone else's turn, or the stack is
not empty. The engine already knew that, but it found out late, after reading the spell and
running several other checks. Now each card face carries one precomputed flag, "this is a
sorcery-speed spell with no flash", and when the window is shut the face is turned away before
any of that reading happens. A small extra saving: the real-game chooser now reuses one list
buffer instead of zeroing a 2 KB array at every decision.

The result is modest, 1.78% fewer instructions a decision (measured at `7bcc9a9b5`), and the
synthetic benchmarks that have no such cards pay about 15 instructions a listing for the
earlier check.

### A narrow refresh for continuous-effect records (#2643)

While measuring, #2630 also counted the mirror's refreshes and found a lopsided split.

![Two bars: about 5% of refreshes are wide but they walk about 91% of all slots walked; a record that comes or goes makes a refresh wide.](img/30-wide.svg)

A *wide* refresh walks every slot; a narrow one walks only what moved. Wide refreshes are
rare, about one in twenty, but they do about nine tenths of the walking. And what makes one
wide on this mirror is mundane: a continuous effect that starts or stops, like a creature
pumped "until end of turn" and the pump wearing off at cleanup.

Pull request #2643 is that lever. When an effect record is added or removed, the refresh now visits only
the objects that record could reach: the members of a locked set, the one object it names, or
whatever its static ability covers. Anything riskier still goes wide: a removed record with a
locked set, or one that changes control, removes abilities, copies an object or counts things.

The result: 6.08% fewer instructions a decision (measured at `b91383edc`), and 7.78% on the
commander-game benchmark (measured at `dbf7fefe5`). The plain real-game benchmark did not
move, as its game makes no such record. Every one of the 1,600 mirror games was unchanged.

<details>
<summary>Engineering notes: #2630 and #2643 in detail</summary>

Both are part of issue [#2184](https://github.com/mtg-by-numbers/gaussian/issues/2184) and use
part 1's measure.

**#2630, a shut window refuses a sorcery-timed face first.**

- **What it cut.** A face now carries `sorcery_timed`: its spell has sorcery timing and the face
  has no printed flash (CR 307.5, 117.1a, 702.8a). The real-card book sets it once per row; every
  other program leaves it false. A listing without casting records refuses such a face before it
  reads the spell, when the window is shut, the program has no player rules, and the face is not
  a legendary instant or sorcery. Separately, the real-game chooser keeps one list buffer instead
  of zeroing a 2 KB stack array at every decision.
- **Why it is exact.** Every check the old path made before its timing test answers no for such
  a face, and a fused swap changes only the cost, so the answer is the same and only the read and
  the work before the test are skipped. A legendary instant or sorcery keeps the old path, since
  its CR 205.4e test comes first.
- **Measured.** `perf stat`, measured at `7bcc9a9b5`: 15,267.7 to 14,996.2 instructions a
  decision, &minus;1.78%. Callgrind rows against main, measured at `7bcc9a9b5`: `real_game@4`
  &minus;2.04%, `real_cmdr_game@4` &minus;1.33%; the synthetic rows pay about 15 instructions a
  listing for the earlier face read, `legal@8` +0.75%.
- **Same games.** The 1,600 rows hash the same, `539581e42e82e7e7`, before and after.

**#2643, a narrow refresh for continuous-effect records.** #2630's body counted the refreshes
of the mirror: a refresh that goes wide is about 5% of refreshes and about 91% of the slots
walked, and a record that comes or goes, an "until end of turn" effect and its end at cleanup,
makes it wide. #2643 is that lever.

- **What it cut.** Each record entry carries a hash of its record, so a record changed in place
  shows as one entry gone and one come. An added or removed record now puts only its reach into
  the refresh: a locked set's members (CR 611.2c), the object an object scope names, or else the
  static rule's reach. A removed record with a locked set, and any part that changes control,
  removes abilities, copies or counts, still goes wide.
- **Why it is exact.** The header checksum now covers what the hashes and the dirty bits do not.
  While any layer-dependency bit, a control reach, a removal of abilities or a copy is live, it
  covers every record and locked set, as before; so `chars` walks every slot whenever a record
  could reach past its own scope (CR 613.8a, 613.1f). Every write to a locked set already
  dirties each slot whose bit it moves.
- **Measured.** `perf stat`, measured at `b91383edc` (#2630 included): 15,030.5 to 14,116.3
  instructions a decision, &minus;6.08%. Callgrind, measured at `dbf7fefe5` (#2630's head):
  `real_cmdr_game@4` 19,655.7 to 18,126.7, &minus;7.78%; `real_game@4` flat, as its game makes
  no such record; `derive_full@4` +0.44%, a rebuild that now hashes each record once.
- **Same games.** The 1,600 rows hash the same, `247dd59eaa92d20e`, on main, on #2630's head and
  on the change; every run plays 2,081,548 decisions. A new test brings a record, a second, ends
  the first and ends the second after its object left; each step is narrow, and `chars` equals a
  rebuild from zero.

No search-seat run was made for #2630 or #2643, so their effect on the search seat is not known.

</details>

## 5. Two cuts in sequence, and no running total

It is tempting to multiply all these percentages into one grand figure. We don't, because
each cut's before and after share one base commit and one set of games, and between bases
other merges can change how the games play. They did: seed 331's games at `81a3d865b` are not
the same games as at `064db006a`.

There is one place where two cuts can honestly be chained. The 16 games of seeds 331 to 334
hash the same at #2592's base and at #2620's base, so nothing in between changed those games.
On seeds 331 and 332, then, the two cuts read in sequence:

![A waterfall on seeds 331 and 332: 89.130 G before #2592, minus 7.527 G for #2592, plus 0.189 G from other merges, minus 13.631 G for #2620, ending at 68.161 G: minus 23.5% over both cuts.](img/30-sequence.svg)

From 89.130 G instructions before #2592 (measured at `064db006a`) to 68.161 G with #2620
(measured at `fd337ac47`): 23.5% less. The other merges in between added a sliver, 0.189 G,
and that sliver is already inside the 23.5%.

<details>
<summary>Engineering notes: reading the two cuts in sequence</summary>

Each cut's two counts share one base and one set of games. Between bases, other merges can
change play, and did: the per-game hashes of seed 331 at `81a3d865b` are not the ones at
`064db006a`. So part 2's cuts and these are not multiplied into one figure.

Pull request #2592 and #2620 can be read in sequence on seeds 331 and 332. The 16 games of seeds 331 to 334
hash the same on `064db006a` and on `fd337ac47`, so the merges between those commits changed no
game there. On those two seeds the search seat went from 89.130 G instructions before #2592,
measured at `064db006a`, to 68.161 G with #2620, measured at `fd337ac47`: &minus;23.5%. The
merges in between added 0.189 G (81.603 G with #2592 at `064db006a`, 81.792 G at `fd337ac47`),
which is inside that figure.

The waterfall's steps are differences of these totals: #2592 takes 89.130 &minus; 81.603 =
7.527 G, the merges add 81.792 &minus; 81.603 = 0.189 G, and #2620 takes 81.792 &minus; 68.161
= 13.631 G. 81.792 G and 68.161 G are also the sums of seeds 331 and 332 in the #2620 table
(48.461 + 33.331 and 39.003 + 29.158).

</details>

## What it means, and what's next

Three lessons run through these four cuts.

- **Skip what cannot change, and name every input.** Three of the four are the same move:
  find work whose inputs did not move, list every input, and prove the list is complete. The
  proofs lean on the rules themselves, like "a filtered static only reaches the battlefield".
- **A fixed answer needs no question,** as long as the question's side effects are kept.
- **Measure where the work goes before cutting.** #2643 exists because #2630 counted
  refreshes and found one in twenty doing nine tenths of the walking.

What is still open: neither mirror cut was run on the search seat, so their effect there is
not known, and the one-option root stays unskipped until someone can show it is exact.

*Next in this series: [Nets that plug in](34-nets-plug-in.md), the interface a learned
evaluator uses to score positions for the search.*

## Engineering notes

<details>
<summary>Engineering notes: where it lives</summary>

Paths at `65c4237bb`, under `crates/` unless said.

- `gx-core/src/control/cast/origin/top_permit.rs`: play permits by reference;
  `gx-search/src/tree/key.rs` (`sole`) and `gx-search/src/tree/select/sim.rs`: one-code points
  (#2592).
- `gx-view/src/chars/seed/reached.rs`: the reach of a live removal;
  `gx-view/tests/remove_all_reach.rs`: its random walk; `docs/hld/06-layers.md`: the reach rule
  (#2620).
- `gx-core/src/control/cast/castable.rs` and `gx-bench/src/real/mech.rs`: the shut-window
  refusal (#2630).
- `gx-view/src/ce/delta.rs` and `gx-view/src/ce/sum.rs`: narrow record diffs and the checksum
  (#2643).

</details>

## References

- [Part 1](23-cheaper-decisions.md) and [part 2](27-cheaper-decisions-2.md): "the same game", the
  kinds of exact change, the measures, and the prototypes #2592 came from.
- [Held worlds](28-held-worlds.md): resume inside held worlds, #2645.
