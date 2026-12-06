# Cheaper decisions, same games

When this series of changes began, a decision in a two-seat game cost about 20,500
instructions. Issue [#2184](https://github.com/mtg-by-numbers/gaussian/issues/2184) asks for
about half. This page explains each change made so far and, above all, why the engine still
plays every game exactly as before. It ends with the options still open and what was decided
for each.

![Rounds 1 and 2, measured at a0b96366d, took a decision on the R/G mirror from 20,473 to 14,884 instructions; the open options are estimated at 11,500 to 12,600, and the target is about 10,600.](img/23-progress.svg)

<div class="stats cols3"><a class="stat" href="#how-the-numbers-were-taken"><span class="stat-q">Start of the series</span><span class="stat-v">20,473</span><span class="stat-u">instructions per decision, R/G mirror</span><span class="stat-c">main 2cb590aaa, perf stat</span></a><a class="stat" href="#5-round-2-change-by-change"><span class="stat-q">After rounds 1 and 2</span><span class="stat-v">14,884</span><span class="stat-u">27% fewer; FDN pair A 21,689 to 17,179</span><span class="stat-c">measured at a0b96366d, perf stat</span></a><a class="stat" href="#6-the-options-still-open"><span class="stat-q">Target</span><span class="stat-v">10,600</span><span class="stat-u">about half the start</span><span class="stat-c">issue #2184</span></a><a class="stat" href="#3-how-safety-is-checked"><span class="stat-q">Games changed</span><span class="stat-v">0</span><span class="stat-u">row hashes equal, 1,600 games a run</span><span class="stat-c">every kept change</span></a><a class="stat" href="#4-round-1-change-by-change"><span class="stat-q">Changes kept</span><span class="stat-v">39</span><span class="stat-u">measured, in seven pull requests</span><span class="stat-c">each commit states its proof</span></a><a class="stat" href="#why-the-bench-decks-are-not-enough"><span class="stat-q">Changes dropped</span><span class="stat-v">1</span><span class="stat-u">same bench games, one rules scenario failed</span><span class="stat-c">scenarios/601</span></a></div>

### How the numbers were taken

Every count is `perf stat` user-mode instructions on the two-seat `play` runner of
[#2160](https://github.com/mtg-by-numbers/gaussian/pull/2160): 200 seeds times 4 seat
orders per deck pair, uniform random seats, and `record = false`, so the game runs with no
journal. A 5-seed run is subtracted to remove startup, and the run is pinned to one core. The
two deck pairs are a 40-card R/G mirror and FDN pair A. Two machines took the numbers, and
each before and after pair comes from one machine. Round 2 was measured on a third, quieter one,
the same way. Cycles are left out: they were noisy under
load, while instruction counts held to a few instructions.

Code is read at `f44d59f4d` (2026-12-05). Terms are the [glossary](../glossary.md)'s.

## 1. What "the same game" means

Only `emit` writes the store, and every write is an event ([One door](05-one-door.md)). The
views in `derived` are computed from the store and refreshed when pulled. Each must equal a
rebuild from zero ([invariant 8](../hld/00-invariants.md)). A decision's legal list is read
from the store and the views. So "the same game" is a claim about bytes:

- the store holds the same bytes after every event, and the log the same rows when a journal is kept;
- every view holds the same contents at every pull;
- so every decision has the same legal list, and a seat that reads it answers the same.

A change that alters only the work done to get there is **exact**. Every commit in this series
says why its change is exact and cites the code that makes it true. A change without that proof
is not kept, however small the difference looks.

![Each change sits at one stage of a transition, so its proof only has to cover what that stage reads and writes.](img/23-stages.svg)

The engine's structure keeps such proofs short. A fold writes only its event kind's write-set
([invariant 3](../hld/00-invariants.md)). A view's refresh reads only the facets in its read-set, and the
fresh mask records which views are already current. So a proof covers one stage's inputs and
outputs, not the whole engine.

## 2. Six kinds of exact change

Every change so far is one of six kinds, and each kind has its own proof. No kind may change a
store byte, a log row or a view's contents. Two kinds may leave different bookkeeping in
`derived`, and the commit or the owner's decision says exactly which.

![No kind of change may alter a store byte, a log row or a view's contents; two may leave different bookkeeping in derived; all do less work.](img/23-what-moves.svg)

<!-- main-table -->
| Kind | Exact when | Check in the code | The trap |
|---|---|---|---|
| Skip work whose inputs did not move | every input is named, and nothing between the two computations writes one | the read-set, and every writer of it | an input nobody listed: a counter, the point where a stall is met |
| Reorder side-effect-free tests | neither test writes, neither reads what the other computes, and both fail the same way | both bodies, and their error paths | one test that depends on the other, as `{X}` pricing does |
| Compare encoded bytes first | the encoding gives each value exactly one byte string | the codec's offsets and widths | padding, or a field the encoding drops |
| Raise a capacity | the overflow path writes the same bytes as the fast path | the overflow path | an overflow that is a counted stall: then the capacity is behaviour |
| Inline, or change a layout | the same fold runs, or a fast path equals the slow path under a stated condition | the condition, and that every other case takes the slow path | a fast path that skips the journal while a mark is open |
| Relax counters, not contents | only counters in `derived` differ, no reader uses one as a value, and the owner signs off | every reader of the counter | a reader that compares a counter's value, not whether it moved |

### Skip work whose inputs did not move

A computation is a function of its inputs. Name every input, show that nothing between two
computations writes one, and the second returns the first's answer. The fresh mask is this idea
built into the engine: a pull whose read-set has not been written does no work.

- **A test hoisted out of a loop.** `seed_walk` asked "can any chosen size be live, and does the
  program have entries?" for every slot. Both read only the links free mask and the program,
  and nothing in a walk writes either. So it now asks once per walk.
- **A walk moved earlier.** The cast listing now walks the cells-only mana potential before its
  first target search. Nothing in a listing writes the store, so the potential is the same
  whenever it is walked. The walk runs only while `sba_cand`, `ce` and `chars` are fresh, so
  its pulls return at once. The counter `env.mana_approx` moves only in the full walk, and the
  full walk still runs where it did.
- **A dirty bit no reader reads.** A `Draw` marked every library card with a seat-only facet,
  which kept about 48 slots in the dirty summary for the rest of the game. Every reader of a
  slot mask intersects it with the slot facets first, so the bit never changed a result. This
  skip does change bytes in `derived`: dirty masks and summary bits, never a view's contents.
  The commit says so, and `incremental_oracle` checks that the summary still covers every slot
  a view must refresh.

The trap is an input nobody listed. The potential walk shows two. A counter that only the full
walk moves had to stay put. And the first full fill of the potential had to stay at the same
card, so a capacity stall during the fill is met at the same card as before.

### Reorder side-effect-free tests

`A && B` and `B && A` give the same answer when neither test writes anything, neither reads
what the other computes, and an error from either one has the same result. The reorder changes
only how often the costly test runs.

The cast listing asked "can a target be found?" before "can the seat pay?", and the target
search walks a zone for every target. Now the pay test goes first on the plain path. It reads
only the potential, the card and the face, never a target. The target search reads no pay state.
The listing turns an error from either test into "not listed". So the listed answer is the same
conjunction, and an unpayable card skips its target search.

The trap is a hidden dependency. An `{X}` spell's cost is priced inside its target search
(the least X its targets allow), so for it the pay test depends on the search. Such a spell
keeps the old order. So do cost modifiers, flexible mana and a commander cast from the command
zone: the plain path leaves them out.

### Compare encoded bytes first

Suppose an encoding gives each value exactly one byte string, so no two values share one.
Then comparing the encoded candidate with the stored bytes answers "did it change?" without
decoding. The proof is about the codec, not the caller.

- **`chars` commit.** A refresh decoded each slot's stored 48-byte entry before comparing it,
  though most entries do not change. The codec writes each of the 48 bytes from exactly one
  field at a fixed offset (16 + 4 + 4 + 2 + 2 + 2 + 2 + 8 + 2 + 6). So equal bytes mean an
  equal entry, and the decode now runs only when the entry changed.
- **The event-kind table.** A 256-entry table is filled at compile time by the decoding function
  it replaces, so it gives that function's answer for every byte.
- **The empty match list.** A row's zone byte is now stored XOR the "no zone" value. XOR with a
  constant undoes itself, so reads return what was written. The empty list is then all zero
  bytes: a memset instead of copying a 7.7 KB constant at every observed event batch.

### Raise a capacity

A list with an overflow path changes only cost when it grows, if the overflow path writes the
same bytes. `chars` patches the status bits of up to eight slots without a layer walk, and walks
any further slot in full. The list now holds 24, because an untap step over a full board
overflowed 8. The walk and the patch commit the same bytes, so the size was only a capacity.

The trap: if overflow is a counted capacity stall
([invariant 12](../hld/00-invariants.md)), the capacity is behaviour. A game that stalled before
would now play on.

### Inline, or change a layout

Inlining and moving data change the machine code, not the answer, when the same fold runs on
the same bytes. The care goes into the fast paths these changes add. A fast path is exact only
under a stated condition, and every case outside it must take the slow path.

- **Narrow views of the store.** A control event built a view of about forty store regions on
  the stack before folding a write that reads a few of them
  ([#2183](https://github.com/mtg-by-numbers/gaussian/pull/2183)). The folds are now inlined,
  and the compiler keeps only the fields each one reads. The same folds run.
- **A `FrameSet` folded at the call.** With no undo mark or savepoint open, the slow path saves
  no prior bytes. So the fold is the operand test and the copy, and the fast path does exactly
  that. It was then widened to writes above the newest mark's line, because the slow path saves
  nothing there either. Every other case takes the unchanged slow path.
- **Two bytes at a time.** A frame body is packed and copied in 2-byte steps.
  `pack_matches_bytewise` checks the result against the old byte loop.

`emit_control_equals_emit` holds these together. It runs each of the six control kinds,
accepted and refused, with no mark, under an undo mark and under the `Full` journal. It requires
the store, `derived` and the log to be byte-equal to the general `emit`.

### Relax counters, not contents

This kind is new: the owner approved it for the lazy trigger pull, which landed in
[#2253](https://github.com/mtg-by-numbers/gaussian/pull/2253) ([section 5](#5-round-2-change-by-change)).

After every event batch the engine pulls `trig_index` to find the triggers the event batch
matched (CR 603.2). This step was 13.4% of all instructions at `977914509`. The existing
no-listener test skips the pull when no row writes a facet the index's refresh reads. But
`chars` reads the tapped bit, so every tap fails that test. Single-row taps were about half of all such calls. In round 1 (measured at `2cb590aaa`), 495,772
of 528,660 calls refreshed views and matched nothing.

The lazy pull asks the stale index first. `may_hear` returns a superset of the event kinds a
refreshed index could show, without pulling, or "unknown" when only a refresh can tell. If no
row's kind is in that superset, no trigger can match, so the pull and the match are skipped.
The next reader of the index pays the refresh. The approval also covered the replacement index
at the start of each event batch. That half was built and proven exact, then measured slower,
so it was not kept ([section 6](#a-lazy-replacement-index-pull)).

![An event batch no trigger can hear skips the pull; the next reader sees the same view, and only its generation count is lower.](img/23-lazy.svg)

The matches are the same, because the skip happens only when no match is possible. Every view
holds the same contents at every pull. What differs is bookkeeping in `derived`:

- **Generations.** View generations, the `chars` output generation and the seen words can end
  lower: two changes to one slot, refreshed once, count +1 instead of +2.
- **Dirty bits.** Dirty bits and owed sets stay set until the next pull.

`derived` is never exported, hashed or journalled, so no game record can see this. The approval
rests on one condition: no reader uses a view counter as a value, only to ask whether it moved
since its last look. Counters only go up, and every refresh bumps the ones it changes. So
"moved" still means "changed".

What stays forbidden is a delay. Moving the match itself to the next reader would match against
a later state, and CR 603.2 checks triggers against the state right after the event. A throwaway
build pulled whenever the test skipped and asserted that nothing matched, over every test that
plays games. Keeping that check in the `verify` build is a TODO.

## 3. How safety is checked

No single check is enough, so a change passes four. Each one sees ground the one before it
cannot reach.

![The dropped change kept every bench game the same and failed one rules scenario; each check sees what the one above it cannot.](img/23-checks.svg)

- **The row hash over every game.** At every decision the runner folds the seat, the decision
  kind, its topic, the number of legal options and the frame into a running hash. At the end it
  adds the winners and life totals. A random seat draws its answer from the option count with
  a seeded generator. So a different legal list changes what is played from that decision on,
  and the hash with it. The measuring script compares the hash of all 800 games of each deck
  pair with the base's, and prints "same games" or stops.
- **The rules corpus.** 1,299 scenario files under `scenarios/` at `f44d59f4d`. Each sets up a
  state, plays actions and checks facts for the CR ids it cites. A scenario that lands with a
  rule change is red-first: it fails on the engine before the change
  ([proving](../proving.md)). The mutation shards also show each claim fails on a deliberately
  wrong engine ([invariant 9](../hld/00-invariants.md)). A cost change claims no rule change, so
  it adds no scenario of its own. Instead every existing scenario must still pass, run with
  `gx-scenario`, `gx-bench` and `gx-search`, the crates that play games.
- **The debug oracles.** The `verify` build recomputes `derived` from nothing after every
  transition and fails on any difference. `incremental_oracle` and `rollback_oracle` check that
  the incrementally pulled views equal a full rebuild. They run after each event of a long
  seeded sequence and each rollback, at four and eight seats, on both sides of every
  quiet-refresh test. They catch a stale view before it changes any decision.
- **Fast-path equality tests.** `emit_control_equals_emit`, `pack_matches_bytewise`, and on the
  runner's branch `record_off_plays_the_same_rows`. Each pins a new fast path to the slow path
  it stands in for, byte for byte.

### Why the bench decks are not enough

The bench games are two 40-card decks played by random seats. Most decisions are passes (64%
on the R/G run), a seat casts about 12 spells a game, and games end by decking. Whole areas of
the rules never come up.

Round 1 met this. The listing lane handed the cast listing the cells-only potential that the
mana listing had just walked, saving 0.6%. Every bench game stayed the same. But
`scenarios/601/reduction-per-counter-on-the-source.scn` failed. That scenario tests a static
cost reduction that grows with +1/+1 counters on its source (CR 601.2f, 118.7). It covers wrong
counter kinds, phased-out and departed sources, and an opponent's source. No card in either
bench deck does that, so no bench game reached the case.

The change was dropped, not patched. A proof of exactness that a scenario disproves was a wrong
proof, and the scenario only showed where.

## 4. Round 1, change by change

Round 1 ran three lanes at once on one base, `2cb590aaa` (R/G 20,473, FDN pair A 21,689). Each
lane owned one part of the engine and could not edit outside it. Each change was one commit
with its proof and its before and after counts, and each pull request merged as one commit.
Pull request #2183 came just before the round and was measured on its own base.

| Pull request | What it cut | R/G mirror | FDN pair A |
|---|---|---|---|
| [#2183](https://github.com/mtg-by-numbers/gaussian/pull/2183), merged `15f2dd213` | control events fold over narrow store views | 22,344 to 21,020 | 23,541 to 22,234 |
| [#2216](https://github.com/mtg-by-numbers/gaussian/pull/2216), merged `e5dcebae8` | the cast listing: pay before targets | 20,473 to 19,334 | 21,689 to 21,512 |
| [#2217](https://github.com/mtg-by-numbers/gaussian/pull/2217), merged `a7ba2cc4b` | events, their folds and the step loop | 20,473 to 19,281 | 21,689 to 20,530 |
| [#2220](https://github.com/mtg-by-numbers/gaussian/pull/2220), merged `9b70f8bd8` | view refreshes | 20,473 to 18,920 | 21,689 to 20,352 |
| #2217 and #2220 together, at `977914509` | on main with #2216 | 19,764 to 16,937 | 22,142 to 19,548 |

Pull request #2183 was measured over 1,000 seeds times 4 orders against `98db39617`, the
runner's branch and the base issue #2184 was measured at. The last row measures the stack:
main at `e5dcebae8` plus the runner, with and without #2217 and #2220. Main moved between
`2cb590aaa` and `e5dcebae8`. By difference, the rule changes that landed in between added
about 430 instructions a decision on the R/G mirror and left every game the same.

The runner itself ([#2160](https://github.com/mtg-by-numbers/gaussian/pull/2160)) made the
measurement possible. An unrecorded game used to run under the `Full` journal anyway, and the
control events alone were 12.7% of its self time. It now runs under `NoJournal`.
`record_off_plays_the_same_rows` checks that the rows are byte-identical either way.

<details>
<summary>Full numbers: round 1, every measured commit, 15 rows</summary>

Branch commits of each pull request. "Machine" says which of the two machines took the pair; its
base was 20,482 and 21,709 on machine 1, and 20,473 and 21,689 on machine 2.

| Commit | Change | Kind | R/G mirror | FDN pair A | Machine |
|---|---|---|---|---|---|
| `dedb65f838` (#2183) | control-event folds inlined over narrow views | inline | 22,344 to 21,020 | 23,541 to 22,234 | own run |
| `b7f47b672e` (#2216) | pay test before the target search | reorder | 20,482 to 20,217 | 21,709 to 21,509 | 1 |
| `722cf62fa2` (#2216) | cells-only potential walked before the first target search | skip | 20,217 to 19,342 | 21,509 to 21,532 | 1 |
| `c60ca32f50` (#2217) | kind byte compare, constant write-set, no head read for one-record folds | inline | 20,482 to 20,186 | 21,709 to 21,416 | 1 |
| `ed12df664d` (#2217) | frame body packed and copied two bytes at a time | layout | 20,186 to 19,907 | 21,416 to 21,154 | 1 |
| `c44817a5c5` (#2217) | hot event kinds fold over their own narrow views | inline | 19,907 to 19,721 | 21,154 to 20,970 | 1 |
| `ba8feeda47` (#2217) | event kind decoded by a table read | bijection | 19,721 to 19,577 | 20,970 to 20,827 | 1 |
| `3783d139ef` (#2217) | empty match list is all zero bytes | bijection | 19,577 to 19,501 | 20,827 to 20,746 | 1 |
| `54779ff45f` (#2217) | frame read inlined, game-over test without a bit count | inline | 19,501 to 19,462 | 20,746 to 20,712 | 1 |
| `329d614ece` (#2217) | `FrameSet` with no mark open folded at the call | inline | 19,454 to 19,302 | 20,692 to 20,548 | 2 |
| `24c3cbdff4` (#2217) | the same for a write above the open mark's line | inline | 19,302 to 19,281 | 20,548 to 20,530 | 2 |
| `b3ced51139` (#2220) | `chars` commit compares bytes before decoding | bijection | 20,482 to 20,081 | 21,709 to 21,535 | 1 |
| `ba7ffe9798` (#2220) | seat-only facets kept out of slot masks and the summary | skip | 20,081 to 19,104 | 21,535 to 20,503 | 1 |
| `95b3598d93` (#2220) | chosen-size test asked once per walk | skip | 19,104 to 18,988 | 20,503 to 20,475 | 1 |
| `e8a40ec9cf` (#2220) | status-only patch list holds 24 slots | capacity | 18,979 to 18,920 | 20,454 to 20,352 | 2 |

`0baea5f5c3` (#2216) carries no number: it sends an `{X}` spell back to the old order, the
carve-out in [section 2](#reorder-side-effect-free-tests). FDN pair A has flexible mana, so the
cells-only walk returns at once there, and the check costs 23 instructions a decision.

</details>

<details>
<summary>Full numbers: tried and not kept, 7 rows</summary>

| Lane | Tried | Result |
|---|---|---|
| listing | mana listing hands its cells-only potential to the cast listing | 0.6% less, same bench games; failed the 601 scenario, dropped |
| listing | full potential walk before targets, for flexible-mana programs | more instructions |
| listing | the cast listing's 370-byte `Supply` handed to the activation listing by value | the copies cost more than the walks saved |
| listing | cells-only potential handed to the activation listing | R/G 17 fewer, pair A 63 more |
| views | three 128-bit XORs in place of the 48-byte compare | no gain |
| events | three more folds always inlined | 11 more |
| events | an inline `PriorityTo` path; a header-save shortcut | 2 fewer and none |

</details>

## 5. Round 2, change by change

Round 2 ran three lanes on `977914509` (R/G 16,937, FDN pair A 19,548). They kept round 1's
rules, with one exception the owner approved: the lazy trigger pull, which relaxes counters
([section 2](#relax-counters-not-contents)). Every other change leaves `derived` with the same
bytes at every pull. Each pull request was rebased onto main before it merged.

| Pull request | What it cut | R/G mirror | FDN pair A |
|---|---|---|---|
| [#2250](https://github.com/mtg-by-numbers/gaussian/pull/2250), merged `1942fefd9` | the activation listing | 16,937 to 16,085 | 19,548 to 17,855 |
| [#2253](https://github.com/mtg-by-numbers/gaussian/pull/2253), merged `cecb415a1` | the commit path, and the lazy trigger pull | 16,927 to 16,252 | 19,548 to 19,098 |
| [#2283](https://github.com/mtg-by-numbers/gaussian/pull/2283), merged `a0b96366d` | the cast listing and target search | 15,688 to 14,882 | 18,893 to 17,179 |
| main at `a0b96366d` | rounds 1 and 2 | **14,884** | **17,179** |

The first two were measured on `977914509`; the commit lane's own run of that base read 16,927.
The cast lane was measured again on main at `1958b659f`, which already held #2250, #2253 and
the rule changes merged since. One of those changes moved the row hashes of both bench runs
(R/G `535173b3` to `9f52c193`) while every game kept its number of decisions. Each before and
after pair in this section comes from one base, so each comparison holds. The last row is
measured on main after all three: round 2 took both runs about 12% lower, the rule changes
merged in between included.

**The activation listing** decoded every copy of a land's mana ability from the program, once
per copy, at every listing. A *plain* mana ability has `{T}` and nothing else in its cost, no
target and instant timing, works from the battlefield, and has no Class or Case gate. It is now
decoded once per listing, keyed by card, face and ability index. Each further copy runs only its
own `{T}` test: untapped, not summoning sick, not prohibited. The program never changes, so every
other test of such an ability is a function of that key, and none of them writes anything. The
memo lives on the stack for one walk. This is "skip work whose inputs did not move" with every
input named: the key, and the per-object test that still runs. The same memo serves the two potential walks and
the tap-pay listing. Two tests moved ahead of the target search (zone, `{T}`, and a costed
ability's potential from the cells-only walk): the pure-test reorder of round 1, with no `{X}`
on these paths.

**The cast listing and target search** gained a cheap first test. A candidate whose `chars`
signature cannot pass a filter is rejected before the full test. Both tests are pure, and the
cheap one fails only where the full one fails. Facts a listing reads many times are read once
per listing: the sorcery-timing window, the program's cast flags, and this turn's cast
permissions. Walks that were built and copied out are filled in place: the same bytes with no
copy.

**The commit path**'s duration watch tested every `ce` record row against the free mask at
each step end, cleanup and end of combat, though most rows are free. It now walks the used rows
straight from the mask: the same rows, in the same order, so the watch writes the same records. A match list writes its
full arrays only when it has matches. Two hot calls are inlined.

**The lazy trigger pull** landed there as well (`64a85a0b2`). After an event batch, the pull of
`trig_index` is skipped when all of these hold:

- the index is fresh from the batch's earlier pull;
- nothing but the batch's rows was written since;
- no row writes a facet the index reads, other than the tapped, combat, control and stack bits;
- `ce` holds no status-scoped static;
- the index holds none of the rows' kinds.

A throwaway build pulled the index at every skipped batch anyway, ran the match and asserted it
found nothing. The 2,370 tests of gx-core, gx-scenario, gx-bench and gx-search passed under it.
The check is not kept in the tree (see [the options still open](#6-the-options-still-open)).
Phase-4 matches fell from 0.48 to 0.16 a decision. The gain is smaller than that suggests:
`sba::check` pulls the same views each decision, so most skipped refreshes are paid there.

<details>
<summary>Full numbers: round 2, every measured commit, 24 rows</summary>

Branch commits, as rebased onto main. The activation and cast commits were measured on
`977914509` (R/G 16,937 and FDN pair A 19,548), and the commit lane's on its own run of it
(16,927 and 19,548).

| Commit | Change | Kind | R/G mirror | FDN pair A |
|---|---|---|---|---|
| `c6d3ca0a9` (#2250) | a plain mana ability decoded once per listing | skip | 16,937 to 16,827 | 19,548 to 19,482 |
| `e7d4f2b0e` (#2250) | cells-only potential keeps a plain source's word per walk | skip | 16,827 to 16,780 | 19,482 to 19,482 |
| `0011d780d` (#2250) | the same in the full potential walk | skip | 16,780 to 16,746 | 19,482 to 19,482 |
| `fb39e1808` (#2250) | zone and `{T}` tests before the target search | reorder | 16,746 to 16,630 | 19,482 to 19,462 |
| `5c06844fe` (#2250) | a costed ability's potential before its target search | reorder | 16,630 to 16,465 | 19,462 to 19,467 |
| `1ef8908ad` (#2250) | no pool snapshot when no mana trigger exists | skip | 16,465 to 16,377 | 19,467 to 19,384 |
| `df48d42b7` (#2250) | the first copy of a plain source takes the plain path | skip | 16,377 to 16,144 | 19,384 to 19,308 |
| `bb30c8a05` (#2250) | the tap-pay listing uses the memo | skip | 16,144 to 16,120 | 19,308 to 19,276 |
| `08541adce` (#2250) | a one-ability plain source skips the flexible-source scan | skip | 16,120 to 16,120 | 19,276 to 17,955 |
| `3b274f511` (#2250) | the potential walks reuse the masked walk's mask | skip | 16,120 to 16,085 | 17,955 to 17,855 |
| `c655404c2` (#2253) | the `ce` duration watch steps over used records only | skip | 16,927 to 16,650 | 19,548 to 19,495 |
| `619bd8dd2` (#2253) | a match list writes its full arrays only when needed | skip | 16,650 to 16,557 | 19,495 to 19,397 |
| `39844a2cd` (#2253) | `PriorityTo` folds inline in its wrapper | inline | 16,557 to 16,460 | 19,397 to 19,298 |
| `64a85a0b2` (#2253) | the lazy trigger pull | counters | 16,460 to 16,380 | 19,298 to 19,223 |
| `5452a111c` (#2253) | `Ctx::emit_with` inlined at its callers | inline | 16,380 to 16,252 | 19,223 to 19,098 |
| `ea81da0dc` (#2283) | a candidate rejected on its `chars` signature first | reorder | 16,937 to 16,302 | 19,548 to 18,823 |
| `a8545f4f4` (#2283) | the scan's first test prepared once per scan | skip | 16,302 to 16,041 | 18,823 to 18,512 |
| `8047303f3` (#2283) | the hand walk filled in place | layout | 16,041 to 16,007 | 18,512 to 18,468 |
| `aa4bbbe55` (#2283) | the sorcery-timing window read once per listing | skip | 16,007 to 15,914 | 18,468 to 18,361 |
| `5f5de0ca0` (#2283) | a card's spell read in place | layout | 15,914 to 15,849 | 18,361 to 18,296 |
| `7c7e81da2` (#2283) | this turn's cast permissions found by a word loop | layout | 15,849 to 15,849 | 18,296 to 18,025 |
| `52650f594` (#2283) | the graveyard walk reads its program flags once | skip | 15,849 to 15,849 | 18,025 to 17,991 |
| `f3edb7626` (#2283) | a face's turn bound read after the timing test | reorder | 15,849 to 15,855 | 17,991 to 17,687 |
| `acd8bf447` (#2283) | the other-zone walks filled in place | layout | 15,855 to 15,855 | 17,687 to 17,648 |

`f3edb7626` adds 6 on the R/G mirror: that program has no casting records, so the changed path
never runs there, and the 6 is code placement.

</details>

<details>
<summary>Full numbers: tried in round 2 and not kept, 5 rows</summary>

| Lane | Tried | Result |
|---|---|---|
| activation listing | the program's Class and Case flags kept in the memo | 13 more on R/G, 12 more on pair A |
| cast listing | the target search ahead of the full potential walk | 180 more on R/G, 72 more on pair A |
| cast listing | a tighter first-test loop | 17 and 18 more |
| commit path | the decision tag read moved in `decision()` | 5 fewer, reverted as noise |
| replacement gate | phase 1's index pull made lazy, as the trigger pull is | exact, but 507 and 519 more: see [section 6](#a-lazy-replacement-index-pull) |

</details>

## 6. The options still open

Main now stands at 14,884 on the R/G mirror, measured at `a0b96366d`. The target is about 10,600. The levers below
are what is left. Their shares were read from profiles, not measured, except where the table
says measured. On today's main, 1% of a decision is about 150 instructions.

| Lever | What it would skip | Estimated share | Status |
|---|---|---|---|
| [An incremental listing](#an-incremental-listing) | re-testing priority-list entries no change could affect | 12 to 17% | TODO: design merged ([#2240](https://github.com/mtg-by-numbers/gaussian/pull/2240)), build not started |
| [Profile-guided builds](#profile-guided-builds) | nothing: the compiler lays the same code out for the paths games take | measured at `1958b659f`: 19% fewer instructions, 23 to 32% more games a second | TODO: an opt-in build script |
| [Narrower `ce` record walks](#narrower-ce-record-walks) | re-walking every slot when one effect record changes | 2 to 3% | TODO: explained, not scheduled |
| [A pass without its savepoint](#a-pass-without-its-savepoint) | journalling a priority pass that cannot fail | 1 to 2% | TODO: explained, not scheduled |
| [Smaller items](#smaller-items) | per-listing repeats the lanes left | under 2% each | TODO |

Two levers of the first plan are settled. The [lazy trigger pull](#relax-counters-not-contents)
landed in #2253, about 0.5% measured. The
[lazy replacement-index pull](#a-lazy-replacement-index-pull) was built and proven exact, then
measured 3% slower, so it was not kept.

The first, third and fourth together would take the R/G mirror to about 11,500 to 12,600, an
estimate. A profile-guided build of that engine would reach about 9,400 to 10,300, below the
target; that estimate assumes the build's measured 19% holds on a leaner engine.

### An incremental listing

The priority listing (casts and activations) is about a quarter of a decision. The first plan
was a cache: reuse a seat's whole list only while nothing it reads had changed. The owner turned
it down. Something almost always changes between two of a seat's decisions, and most changes
touch only a few entries. So each seat's priority list is kept, and each change updates only the
entries it can affect. Drawing a land adds "play this land"; playing it may then add more
actions, but not before.

Which change touches which entry is not written by hand. Both halves already exist:

- **Write sets.** Every event kind declares which facets it writes, on which object or seat
  (`WRITES`, `docs/hld/spec/events.toml`).
- **Read sets.** Every list entry reads three things. Its pay test reads the caster's mana
  sources: the tapped bit of their lands, and the pool. Its timing reads the step, phase, stack,
  active seat and land drops. Its target specs read what their filters declare
  (`Filter::with_reads`).

A change marks an entry only when its writes meet the entry's reads, on an object or seat that
entry cares about. That is the same per-slot, per-facet marking the views already use.

![Each change touches only the entries its writes can affect: a land drop re-tests pay, an opponent's tap touches nothing, and only rare global changes rebuild the list.](img/23-delta.svg)

- **A land drawn and played.** Drawing it adds one entry. Playing it removes that entry, and
  only the pay tests run again, because mana moved; a spell that just became affordable appears.
- **An opponent's tap.** It meets nothing in your Shock entry: the pay test reads only your
  sources, and the target filter does not read the tapped bit.
- **A creature entering.** Targets are re-checked only for entries whose specs can name a creature.
- **A step change.** Sorcery-speed entries turn on or off as a group.
- **Rare global changes.** A cost modifier, a "can't cast" static or a control change rebuilds
  the whole list.

This is "skip work whose inputs did not move" at the grain of one entry, and its trap is the
same: an input nobody listed. So in tests and debug builds every updated list is compared with a
full rebuild, the way the views are. A missing read is caught there instead of quietly changing
games. One was known: the `COMMANDER` and `ATTACKING_SEAT` filter atoms reported no reads
([#2235](https://github.com/mtg-by-numbers/gaussian/issues/2235), fixed in
[#2285](https://github.com/mtg-by-numbers/gaussian/pull/2285)). That is why read sets must be
complete before the list relies on them. Reproducing it found a rules gap of its own: a static
over "creatures attacking you" never applies
([#2286](https://github.com/mtg-by-numbers/gaussian/issues/2286)).

The design is in HLD 05 ([#2240](https://github.com/mtg-by-numbers/gaussian/pull/2240)): the
entries and their four answers, six kinds of change record, which event leaves which, a read
audit of every fact the listing reads, and the checks. Its gain is estimated at 12 to 17% of a
decision. The build is TODO, in the design's order: the records and a census of what they would
re-test, with the listing still fresh, to turn that estimate into a number; then the entries;
then the check at every listing and the mutants it must catch.

### Narrower `ce` record walks

When an effect record is added or ended, `ce` marks the change wide, and `chars` re-walks
every used slot, about 74 in these games. That was 78% of `seed_walk`'s per-slot work in round 1.
The option: a record whose scope names its objects (a locked set, one object, a host, its own
source) takes the narrow path statics already take, and only those objects are walked. A member
that leaves is already dirty from its own move; the others' inputs did not change.

It would retire a decision in the [layers design](../hld/06-layers.md) that every record change
is wide. A record that reaches beyond its named objects, such as one that grants a static
ability, must stay wide. Left as a TODO: explained here, not scheduled.

### A pass without its savepoint

An answer runs inside a guard: a savepoint around the choice and the posing frame's resume
([control stack](../hld/04-control-stack.md)). If the resume fails, the decision stays pending
and the store is as it was, so a server can refuse a bad answer without harming the game. The
cost is that every write in the resume is saved, and then cleared on success.

Casts and activations already skip the guard, because every check runs before the first write.
A priority pass is one `FrameSet` and one `PriorityTo`, and neither can fail once the frame is
valid. Passes are 64% of decisions. On the success path the bytes are the same with or without
the guard, so the skip is exact there. The question is only failure atomicity. Left as a TODO:
explained here, not scheduled.

### Profile-guided builds

A profile-guided build is compiled twice. The first build counts which branches and calls the
games take, and the second lays the code out for those paths. The engine's source does not
change, so neither do the games. The measurement below checked that every game played the same
under each build.

Measured on main at `1958b659f`, one pinned core of a desktop machine, with wall time from CPU
time per game. The profile was trained on other seeds than the ones measured, on both 1v1
pairs and on four-seat Commander games under both policies.

| Run | Plain build, games a core-second | Profile-guided |
|---|--:|--:|
| R/G mirror, two seats | 751 | 925 to 971 |
| FDN pair A, two seats | 734 | 967 |
| Commander, four seats, commander policy | 148.5 | 190.7 |
| Commander, four seats, uniform seats | 39.9 | 51.5 |

Instructions a decision fell by 19% and 20% on the two-seat runs and by 11% and 12% on the
four-seat runs, measured at `1958b659f`.

Training needs little play. Eight games a pair gave half the gain, 40 gave most of the
two-seat gain, and the four-seat gain needed about 100 games a policy. That is seconds of play.
The cost is the second release build. A profile trained on two-seat games alone made four-seat
games 3% slower, so the profile must include every kind of game it will run.

<details>
<summary>Full numbers: training size against games a core-second, 4 rows</summary>

| Training | R/G mirror | FDN pair A | Commander, commander policy | Commander, uniform |
|---|--:|--:|--:|--:|
| 8 games a pair, 4 a policy | 860 | 864 | 153 | 44.1 |
| 40 a pair, 8 a policy | 900 | 879 | 182 | 48.3 |
| 200 a pair, 36 a policy | 971 | 940 | 166 | 47.4 |
| 600 a pair, 100 a policy | 925 | 967 | 191 | 51.5 |

Wall-time figures on a shared machine move by about 5% from run to run; the instruction counts
do not.

</details>

The TODO: an opt-in build script that trains on a fixed set of seeds at build time. The
profile is never committed, because it goes stale with every change. Built with
`-C target-cpu=native` as well, the profile-guided build ran about 3% fewer instructions and
no fewer cycles.

### A lazy replacement-index pull

The owner's approval of the lazy trigger pull covered the replacement index too: phase 1 of
every event batch pulls `repl_index` unless the batch writes nothing. A round-3 lane built that
skip and proved it exact. A throwaway build pulled the index at every skipped batch anyway and
asserted the batch was clear: about 2.9 million skips across gx-core, gx-scenario, gx-bench and
gx-search, and the assertion never fired. Two suspected gaps turned out to be covered on main:

- **A granted replacement.** The engine cannot grant a replacement ability (the only granting
  effect grants a trigger), so the index never holds one, stale or fresh.
- **A static whose condition flips.** A copy static applies only through effect records, which
  the index's test watches. A static that removes abilities can only remove entries, so the old
  kind list stays a superset.

It was not kept: the R/G mirror went 15,679 to 16,186 and pair A 18,893 to 19,412. Most of the
pull's cost is refreshing `ce` and `chars`, which the trigger index needs moments later anyway.
Skipping it moved that work to `sba::check` and the listing. And the test's walk over dirty
slots grew as they piled up between refreshes. A gain needs `repl_index` to stop sharing that
refresh: its own narrow input stamp, so a pull never refreshes `chars` for a tap. That changes
when views refresh, a design decision. TODO.

### Smaller items

Each of these was left by a lane, with its reason. Shares are from profiles.

- **The activation target search** (2.0% on R/G, 1.4% on pair A), mostly one "target creature"
  ability. It needs an exact key per listing, and the answer depends on the source: "another",
  protection and hexproof from its qualities.
- **The first copy of each source, and every non-mana ability, still decoded** (about 1.9%). A
  per-card "plain" bit would avoid it, but it changes `derived` bytes or the program's
  protected facts.
- **The spell decode in the cast listing** (about 2%). The decode is in the program code, which
  is protected.
- **The graveyard walk's per-card cast-record test** (1.1%). It needs a per-card program fact.
- **`activate::prepare` runs twice per activation** (about 1%), once from the answer and once
  from the resume.
- **Building the `Regions` view for out-of-line folds** (about 0.8%).
- **The lazy trigger pull's check as a permanent debug check.** Its exactness check ran in a
  throwaway build. Kept in the `verify` build, it would hold the skip rule against later
  changes.
- **A smaller store.** Copying and zeroing state are about 4% of a decision. A half-size
  four-seat layout did not run as it stood (a frame error), so this is real work.

<details>
<summary>Where it lives</summary>

All paths at `f44d59f4d`, under `crates/`.

- `gx-state/src/event/emit/control/emit_fast.rs`: the control-event fast path; `gx-state/tests/emit_control_path.rs` holds `emit_control_equals_emit`.
- `gx-state/src/event/emit/fold_hot.rs`: the hot event kinds over their own narrow views.
- `gx-state/src/event/emit/derived.rs` and `derived/reads.rs`: slot markings and `SEAT_ONLY_READS`.
- `gx-view/src/chars/commit.rs`, `seed.rs`, `patch.rs`: the byte compare, the hoisted test, the status patch list.
- `gx-core/src/control/cast/list_help.rs`: `cells_first` and `pay_first`.
- `gx-core/src/act/listen.rs`, `gx-core/src/trigger.rs`, `gx-view/src/trig_index/hear.rs`: the no-listener test and `may_hear`, where the lazy pull lands.
- `gx-view/src/ce/delta.rs`: the wide and narrow `ce` diff.
- `gx-core/src/control/answer.rs`: the answer guard.
- `gx-view/tests/incremental_oracle.rs`, `rollback_oracle.rs`; `gx-core/src/verify.rs`: the oracles.

</details>

## References

- Design: [events and journal](../hld/03-events-journal.md) (one door, dirty bits, the no-listener
  test), [control stack](../hld/04-control-stack.md) (the answer guard),
  [cast and resolve](../hld/05-cast-resolve.md) (the listing memo and its oracle),
  [layers](../hld/06-layers.md) (`ce` and `chars` refreshes), [speed](../hld/14-speed-alloc.md)
  (the fresh mask, `verify`).
- [Invariants](../hld/00-invariants.md) 3, 8, 9 and 12, and [how a rule is proven](../proving.md).
- Earlier in this series: [One door](05-one-door.md), [Frames, not call stacks](06-frames.md),
  [Proving the rules](07-proving-the-rules.md), and [Copy, undo or play it out](09-search-copy-undo-playout.md)
  for why a decision's cost sets the speed of self-play.
- The target: issue [#2184](https://github.com/mtg-by-numbers/gaussian/issues/2184).

Continued in [part 2](27-cheaper-decisions-2.md): every pass since `a0b96366d`, with its measure and
the conditions behind its number.
