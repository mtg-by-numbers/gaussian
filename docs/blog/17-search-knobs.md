# What makes the search fast

*Building a bot · part 5 of 13*

A search bot thinks by playing the game forward in its head, many times, before it moves.
`gx-search` has about a dozen settings, its knobs, that decide how much of that imagined
play one decision buys and where the work goes. This post walks through them in the order
a single imagined game meets them, says which ones run by default and why, and ends with
the uncomfortable part: none of them has yet made the bot win more.

> **The short version**
>
> - The search stops early once more thinking cannot change its mind. That alone skips
>   about 40% of the work, with exactly the same choice.
> - The biggest single cost is not the tree or the game rules: it is rebuilding the
>   engine's cached views after the hidden cards are reshuffled, about 30% of a decision.
> - Several clever ideas (a position cache, trying fewer moves first, choosing how to pay
>   for a spell) are built and measured but left off: the measurements did not justify
>   turning them on.
> - Every committed search setting still loses to the plain heuristic bot it is built
>   on. The scoring at the end of each imagined game, not the search, is the first suspect.

*Previously in this series: [What a search remembers, and how it pays](15-search-memory-and-payment.md),
on recognising a position reached twice and choosing how a spell is paid.*

![The five steps of one simulation (budget, world, select, walk, leaf) with every knob that shapes each, coloured by status: on by default, built but off, designed only, or dropped.](img/17-knob-map.svg)

One imagined game is a **simulation**. Each one runs five steps: check the budget, deal a
guess at the hidden cards, pick a move to try, play on to a stopping point, and score the
result. The map above puts every knob on the step it shapes; green ones run by default,
blue ones are built and switched off, dashed ones are only designed, and red ones were
considered and dropped. For how the search works in general, the
[primer](13-search-primer.md) comes first.

<div class="stats cols3"><a class="stat" href="#1-the-budget-stop-when-more-thinking-cannot-help"><span class="stat-q">Default budget</span><span class="stat-v">100</span><span class="stat-u">simulations per searched decision</span><span class="stat-c">read in code at 4a4f0f51b</span></a><a class="stat" href="#1-the-budget-stop-when-more-thinking-cannot-help"><span class="stat-q">Simulations the gap stop skips</span><span class="stat-v">41%</span><span class="stat-u">at 100 simulations, same choice</span><span class="stat-c">measured at acaf4d4fa</span></a><a class="stat" href="#2-the-cost-of-a-world"><span class="stat-q">First derive after a redeal</span><span class="stat-v">30%</span><span class="stat-u">of a searched decision, the largest single cost</span><span class="stat-c">measured at acaf4d4fa</span></a><a class="stat" href="#4-a-position-cache-built-and-off"><span class="stat-q">Position-cache hit rate</span><span class="stat-v">3.3%</span><span class="stat-u">mean of ten roots at 400 simulations</span><span class="stat-c">measured at 4a4f0f51b</span></a><a class="stat" href="#6-choosing-how-to-pay-counted-built-off"><span class="stat-q">Casts with 2+ payment plans</span><span class="stat-v">28%</span><span class="stat-u">of 50; the engine's plan was never the worse one</span><span class="stat-c">measured at 4a4f0f51b</span></a><a class="stat" href="#7-does-any-of-it-win"><span class="stat-q">Win share, tree at 100</span><span class="stat-v">0.019</span><span class="stat-u">against three heuristic seats; null 0.25</span><span class="stat-c">measured at 4a4f0f51b</span></a></div>

Everything here was read from gaussian at commit `4a4f0f51b` (2026-12-04); a number tagged
with another commit was measured there.

<details>
<summary>Engineering notes: where the numbers come from</summary>

Read from gaussian commit
[`4a4f0f51b`](https://github.com/mtg-by-numbers/gaussian/tree/4a4f0f51bccd7e548f390485b21bca4210956cf0)
(2026-12-04); a number tagged with another commit was measured there and is not
re-measured. Numbers marked "measured at 4a4f0f51b" were run for this page from release
builds (`cargo build --release -p gx-search --example ...`). Where a design note and the
code disagree, the code is what is described and the difference is said.

The figures are drawn from this page's own sources. The knob map is the knob card at the
end of this page. The cost breakdown is the Callgrind table of the search-inefficiency audit
on the ten fixture roots at 100 simulations (measured at `acaf4d4fa`): the first derive
29.8%, the fork 5.2%, the rest of the world build 5.6% (the world build's 40.6% less those
two), the walk and apply 47.4%, the zeroing 7.2%, the base policy's answers 3.1%, and the
remaining 1.7% is the leaf, PUCT, keys and backup (the audit's "under 3%"). The
strength figure's dark-mode interval strokes were fixed; its numbers are unchanged.

</details>

## 1. The budget: stop when more thinking cannot help

The budget is counted in simulations, never seconds. That is deliberate: if the search
stopped on a clock, the same position could get a different answer on a busy machine. Counted
in simulations, a search is a pure function of the position, a seed and its settings, so any
game can be replayed exactly.

The default is **100 simulations** a decision. Nobody swept for that number; it is the
default our older engine, gorge, used. At four seats, 100 and 400 both lose to the plain
heuristic bot (section 7), so there was no signal to tune it against.

![The exact gap stop: the search quits once the most-visited root edge leads the runner-up by more visits than remain. On average it skips 41% of simulations at 100 and 42% at 400 with the same choice.](img/17-gap-stop.svg)

What does pay is stopping early. The search counts how often it has tried each move at the
root. Once the favourite leads the runner-up by more visits than there are simulations left,
the runner-up cannot catch up, and the rest of the budget cannot change the choice. This
**gap stop** is exact, it was gorge's idea, and it skips about two simulations in five at
both 100 and 400.

A looser version, stopping when the runner-up's *value* falls a fixed margin behind, was
rejected: early in a search no move was more than 5% of the pot behind, so it would never
have fired.

<details>
<summary>Engineering notes: the budget, the caps and the gap stop</summary>

- A run is a pure function of the root, the decision seed and the `Config`. A hosted seat
  could add a wall cap through the `Stop` hook, but on main the hosted seat passes none; the
  server caps simulations instead (64 per decision, 200,000 per game).
- **`sims = 100`.** gorge's default; its pod bot runs 64, and the server caps at 64. A
  simulation cost about 1.4 M instructions (measured at `acaf4d4fa`). No sweep chose 100: at
  four seats 100 and 400 both lose to the heuristic (section 7).
- **`stop_early = true`, the exact gap stop.** Stop once the most-visited root edge leads the
  runner-up by more visits than remain: the choice is the full budget's. It skipped 41% of
  simulations at 100 and 42% at 400 (measured at `acaf4d4fa`). The idea is gorge's.
- **Shallow pruning was rejected.** At simulation 20 of 400 no root edge was more than 5% of
  the pot behind, so a fixed gap would never fire (measured at `acaf4d4fa`).
- The same search arm and seeds (tree at 100, seeds 11 to 50, 48-decision walk) averaged 47.9
  nodes and 133.7 decisions walked per search at `6934a32a+filter`, and 29.8 nodes and 70.7 at
  `4a4f0f51b`. The gap stop landed between them, among other changes, so the drop is not all
  its doing.

</details>

## 2. The cost of a world

A player cannot see the other hands or the order of the libraries, so each simulation first
deals a **world**: a copy of the game with every hidden card replaced by a plausible guess.
By default every simulation gets a fresh world, as in gorge. That turned out to be far more
expensive than expected.

![Where one 100-simulation searched decision spends its instructions: re-deriving after the redeal 30%, the rest of building a world 11%, the walk and apply 47%, zeroing 7%, the base policy's answers 3%, the leaf and tree bookkeeping 2% (measured at acaf4d4fa); beside each, the knob or change that addresses it.](img/17-where-it-goes.svg)

Building a world costs about 40% of a search. The shuffle itself is cheap. The cost is what
comes after it: the engine keeps cached views of every card (what it is, what it can do), and
after a reshuffle roughly 360 hidden cards need theirs rebuilt. That rebuild, the **derive**,
is 30% of the whole decision on its own, more than any other single piece. Copying the game
state, about 229 KB, is another 5%.

Three fixes, at three stages:

- **Held worlds (built, off).** Deal a handful of worlds once and copy them after. With eight
  held worlds the same ten searches got 31% cheaper with identical answers. It stays off
  because no four-seat strength run has picked a number, and gorge's evidence was mixed.
- **A wasted buffer (removed).** Each step of play cleared a 4 KB scratch buffer, which came
  to 7% of the count. One reused buffer replaced it.
- **A cheaper derive (designed).** A study proposes moving each hidden card's cached view
  with the card instead of rebuilding it, about ten times cheaper per world, with the views
  identical in every test.

<details>
<summary>Engineering notes: worlds, the redeal and the derive</summary>

- At `worlds = 0` (the default) each simulation plays in a fresh fork of the root with each
  hidden card redealt, the same as gorge's default. A world cost 563 k instructions, 40% of a
  search (measured at `acaf4d4fa`). Most of that is not the shuffle: re-deriving the roughly
  360 hidden slots after it is 30%, and the fork copy of the 229 KB store is 5%.
- **`worlds = K` holds K worlds** (up to 64), each dealt once and copied after. At `worlds = 8`
  the same ten searches fell 1,382 M to 949.5 M instructions (-31%), with identical outcomes
  (measured at `acaf4d4fa`; built as #2046). Off by default: no four-seat strength run has
  picked K, and gorge's evidence is mixed ([part 3](14-search-lessons-and-direction.md)).
- **A held world is never replayed.** The flat strategy rotates to fresh worlds once every
  (candidate, world) pair has played ([part 4](15-search-memory-and-payment.md#duplicate-simulations)).
  Caching a repeat's result was rejected: it is a sample with no information.
- **The 4 KB zeroing is gone.** It was 7.2% of a search in instructions (measured at
  `acaf4d4fa`); one buffer is reused. Far less on hardware, since Callgrind counts per byte.
- **Planned, not built: the derive.** A study (D-SRCH-DERIVE-2, unsigned) moves each hidden
  card's committed row with the card: 477 k to 43.7 k instructions a world, views byte-equal in
  100 of 100 (measured at `a91318ae86`, by the study). Two other options drop the rule that
  `derived` is complete after a pull.

</details>

## 3. Shaping the tree

The search grows a tree of moves. Each point where someone must choose is a node; each move
it considers there is an **edge**. A handful of knobs decide which edges exist and which one
gets tried next.

### Candidates and edges

- **At most six moves per node.** The heuristic bot's own pick comes first, then five more
  in a fixed order. The cut is crude, the first few by number rather than the most likely,
  and most of its cuts fall inside the tree rather than at the root.
- **Attacks and blocks are three edges, not dozens.** Declaring attackers offers the
  heuristic's attack, no attack, and everything at the weakest opponent, rather than one
  edge per creature. Choosing targets gets no such treatment; it is only about 4% of the
  tree's growth.
- **Mana is never a move to search.** Tapping a land for mana keeps priority, so an edge for
  it spends a simulation without the opponents ever acting. The heuristic bot pays instead.
- **Look-alike cards stay apart.** Two copies of the same card in different states (say, one
  tapped) are two edges. That is a correctness fix, so it is on.

### PUCT and the opponents

To pick the next edge the tree uses **PUCT**, a rule that balances an edge's average score
against how little it has been tried. Three choices matter:

- **Scores are rescaled before PUCT sees them.** The leaf's differences between moves are
  about 1% of the pot, which left the tree spreading its visits almost evenly. Rescaling each
  node's scores to their own spread roughly doubled how sharply it focuses on its best edge.
  The PUCT constant, 1.25, has never been swept.
- **Each opponent is its own player.** The tree backs up a separate score for every seat
  (max-n), so three opponents are not treated as one team. In gorge this also made
  simulations about three times cheaper.
- **Worlds can disagree.** A choice an opponent has in one world may not exist in another (a
  card that is in hand in one deal and in the library in the next). The tree keeps both as
  siblings, which happens in a fifth to a third of simulations.

<details>
<summary>Engineering notes: candidates, edges and PUCT</summary>

- **`candidates = 6`.** The base policy's answer first, then the rest ascending by edge key.
  The cut keeps the lowest keys, not the likeliest: 4,258 codes cut over 5,222 points
  (measured at `acaf4d4fa`), mostly inside the tree.
- **Macro edges for attack and block.** A declaration offers three edges, not one per
  creature: the base policy's, none, and (attackers) all at the weakest opponent. Targets are
  about 4% of expansions, so they get none.
- **Mana is never a candidate.** An edge for a mana ability spends a simulation without
  reaching an opponent; 37,318 searches had passed to one (measured at `85481eb33a`).
- **`edge_state = true`.** Same-card permanents with different public state are two edges. It
  is a correctness fix, so it is on.
- **`cpuct = 1.25`, on rescaled values.** gorge uses 1.5. Each node's values are rescaled to
  their span, since the leaf's differences are about 1% of the pot: top-edge share 0.428
  before, 0.838 after (measured at `85481eb33a`). 1.25 has no sweep on record.
- **`max-n` backup, opponents as nodes.** A scalar would make three opponents one team; nodes
  also made gorge's simulations about three times cheaper
  ([part 3](14-search-lessons-and-direction.md)). Paranoid backup is not built.
- **`diverge_siblings = true`.** An opponent's point can exist in one world and not another:
  21.6% of simulations at 100 and 36.9% at 400 (measured at `acaf4d4fa`). The world adds a
  sibling child, so its value reaches the edge's Q.

</details>

### Progressive widening: built, off

![With widening on, a node starts with two candidates and admits one more each time its visits double from 8.](img/17-widening.svg)

If the heuristic bot's first pick is usually right, why spread effort over six moves at a
node that has barely been visited? **Progressive widening** starts a node with its top few
moves and lets the next one in each time the node's visits double.

The evidence for it is real. Against a long reference search, the best move at the bot's
own nodes was the heuristic's first pick nearly two times in three, its second about one in
four, and a later one only about one in ten. But the tail matters: cutting hard to two moves
made the tree half again as deep and *less* accurate, agreeing with the reference on 21 of
30 positions against the full tree's 24. Widening keeps the tail reachable, but no game
results have yet chosen how narrow to start, so it ships off.

<details>
<summary>Engineering notes: widening</summary>

With `prior_top_k = k` a node offers its first k candidates and admits each later one once
its visits reach `widen_visits << (i - k)`. The default `k = 0` offers all six. The evidence
for the idea, on thirty root-seeds against a 1,600-simulation reference: the best edge at the
searching seat's own nodes is candidate 1 in 63 to 64% of cases, candidate 2 in 27 to 29%,
and a later one in 7 to 11% (measured at `acaf4d4fa`). A hard cut to two candidates deepened
the tree from 10.2 to 15.5 at 100 simulations but agreed with the reference on 21 of 30 roots
against the full tree's 24. Widening keeps the tail reachable. No paired-game run has set
`k`, so it stays 0.

</details>

## 4. A position cache, built and off

Two different orders of moves can reach the same position. A **position cache** (a
transposition table) spots that and lets both share what they learned. Ours is built: it
fingerprints what the searching seat can see and links matching nodes.

It is also off, because it barely ever hits. Across ten test positions at 400 simulations,
only about 3% of lookups found a match, while copying and fingerprinting a position costs about a sixth
of a simulation each time. The design set its own bar: at least 5% hits plus a measured
strength gain to keep going, under 2% to stop. At 3.3% it sits in between, and no strength
run has been made, so the question stays open. [Part 4](15-search-memory-and-payment.md#the-position-cache-an-experiment-first)
has the full write-up.

<details>
<summary>Engineering notes: position-cache calibration on the ten fixture roots, measured at 4a4f0f51b</summary>

`Config::tt` links a new node to an existing one when the seat-masked position matches, so
two orders share statistics. The key is a redacted copy of the world and its fingerprint, and
its cost is charged: about 100 k instructions for the copy and 76 k to 135 k for the
fingerprint, against roughly 1.4 M for a simulation. It is off.

| Budget | Mean hit rate | Mean depth, off | Mean depth, on | Choice changed |
|---|---:|---:|---:|---:|
| 100 simulations | 2.73% | 8.90 | 9.70 | 0 of 10 |
| 400 simulations | 3.27% | 16.10 | 18.70 | 1 of 10 |

Measured at `4a4f0f51b`: one root reached 15.6% at 400 (57 hits in 365 probes); five roots
were under 2%. The `tt_rate` example reports these counters per root; the instruction cost is
a Callgrind difference taken separately and was not re-run for this page.

The design's own gate (measured at `4a4f0f51b`, 3.3% mean) asks for at least 5% at 400
simulations plus a strength win at equal instructions to build the cheaper key, and a hit
rate under 2% to stop. A mean of 3.3% is between the two, and no strength arm has run, so the
question is open.

</details>

## 5. The walk and the leaf

After the tree picks its edges, the simulation still has to reach a position worth scoring.
It does that with the **walk**: the heuristic bot (the **base policy**) plays every seat's
decisions until the next point the tree owns, up to a cap. Random play was left out on
purpose; it adds noise, not information.

Then the **leaf** scores the position for each seat: life, plus two per card in hand, plus
each permanent at one plus its power and toughness, less twice the largest commander damage
taken. A softmax turns the four scores into shares of a pot. The code itself says these
weights are untuned, and should stay so until a trained leaf exists.

![The old leaf counted a card in hand as 2 points and a land on the battlefield as 1, so playing a land scored as a loss of a point. Setting the hand weight to 0 moved the search seat's win share from 0.025 to 0.296 on forty games.](img/17-land-drop.svg)

That leaf turned out to be the bottleneck, and a single game moment shows why. A land in
hand is worth two points; the same land on the battlefield is worth one. So to the leaf,
playing a land loses a point, and the search passed instead. Setting the hand
weight to zero lifted the search seat's win share from about 0.03 to about 0.30 in a
forty-game experiment. What replaces the leaf is the subject of the next post.

One more leaf knob is built and off. When a spell is cast its caster gets priority again
with the spell still on the stack, so about a quarter of leaves were scored mid-cast, with
the card gone from hand and nothing yet gained. **Leaf settling** plays on until the stack
is empty (or the turn ends) before scoring. No game run has chosen it yet.

<details>
<summary>Engineering notes: the walk and the leaf</summary>

- **The base policy plays on.** After a tree edge the walk answers every decision with the
  base policy until the next searched point, `walk_cap = 256` decisions at most. A walk that
  reaches the cap is scored where it stops and counted. The strength arms use 48. None of the
  ten fixture roots hit 256, so on those roots the cap spends nothing. The base policy
  declares that it needs automatic payment, so a search world pays by the engine's own rule.
- **One leaf score, no rollouts.** The score for a seat is its life, twice its hand, and each
  of its permanents at 1 plus power plus toughness, less twice the largest commander damage;
  an integer softmax at temperature 16 turns the four scores into shares of a pot of 65,536.
  The code says it plainly: no tuning before a trained leaf exists. Random rollouts were left
  out because they add variance, not information.
- **`leaf_settle = none`, with `stack` and `turn` built.** A cast hands its caster priority
  again with the spell on the stack, so 1,076 of 4,000 leaves at 400 simulations (27%) were
  scored with a non-empty stack, a card gone from hand and nothing gained (measured at
  `acaf4d4fa`). Settling answers on until the stack is empty, or the turn ends. The default is
  today's behaviour bit for bit, and no paired run has chosen.
- **The leaf is the bottleneck.** Setting the leaf's hand weight to 0 moved a tree-100 seat
  from 0.025 to 0.296 win share on forty games (measured at `85481eb33a`, not committed,
  interval 0.133 to 0.458). A land drop scored as a loss: a land in hand was worth 2, on the
  battlefield 1. What replaces the leaf is designed on [part 6](25-belief-signals-mixing.md).

</details>

## 6. Choosing how to pay: counted, built, off

A spell can often be paid for in more than one way, and the choice can matter later in the
turn: which lands stay untapped for a two-mana instant that counters a spell, say. The
project's owner asked for payment to become a search option, with each cast-and-payment
pair as one edge. The design's rule was to count first: switch it on only if at least 10% of
casts have two or more distinct ways to pay, and the engine's own choice is the worse one in
at least 3%.

Over one four-seat game, 28% of casts had more than one plan, which passes the first bar.
But the engine's own plan was never the worse one, not once in fifty, so the second bar
fails. The edge is built and stays off. One game is a calibration, not a verdict.

<details>
<summary>Engineering notes: the payment-plan count</summary>

The owner decided on 12-04 that mana payment should be a search option: a cast with a chosen
payment plan would be one macro edge. The gate in the design was to count first: at least 10%
of casts with two or more distinct plans, and the engine's plan ranked below an alternative
in at least 3% of them. `pay_plans` counted, on the fixed four-seat game (seed 3, 50 casts,
`4a4f0f51b`):

| Measure | Value |
|---|---:|
| Casts with 2 or more distinct plans | 14 of 50 (28%) |
| Engine's plan ranked below an alternative | 0 of 50 (0%) |
| Plans per cast, mean | 1.32 |
| Enumerator nodes, mean (max) | 63.3 (1,023) |

The first gate passes and the second does not, so the design's rule is to stop at the count.
This is one game and every total is the printed cost, so it is a calibration, not a verdict.
The edge is built behind `payment_plans` (default 1, the engine's plan only; 2 or 3 add up to
two more plans as macro edges, in a run file; a hosted seat refuses more than 1).

</details>

## 7. Does any of it win?

![Every committed search arm wins less often than the 0.25 null; only the uncommitted experiment's interval reaches it.](img/17-strength.svg)

Not yet. In a four-seat game a seat no better or worse than the field wins a quarter of the
time; that 0.25 is the **null**. Every committed search setting sits below it. The tree at
100 simulations won about 2% of 160 games against three heuristic bots; at 400 it won 5% of
40. Only the uncommitted leaf experiment from section 5 reaches the null.

So the knobs have done what knobs can do: each search is cheaper, and its statistics more
honest. None of that makes up for a leaf that scores a land drop as a loss. A default moves
only when a paired-game result says so.

<details>
<summary>Engineering notes: the strength numbers</summary>

Every committed arm sits below the null of 0.25, the share a pairing with no edge gives. The
tree at 100 won 0.019 of 160 games and placed 2.84 (null 2.5); the tree at 400 won 0.050 of 40
and placed 2.65, spanning the null. Per search the tree at 100 now averages 29.8 nodes; at
400, 110.9 (`4a4f0f51b`). So the knobs above make a search cheaper and its statistics more
honest; they have not made it play better than the base policy, and the leaf is the first
suspect. A knob's default moves only on a paired-game result. The A/B report is
`docs/reports/policy-ab.md`.

</details>

## 8. Considered and dropped

Some ideas never made it past the drawing board, and the reasons are worth keeping:

- **Random rollouts, and playing out on the real game state.** gorge's rollout seat bought a
  few points early at ten times the cost.
- **Remembering a repeated simulation's result.** A repeat carries no new information;
  rotating to a fresh world is better.
- **A wall-clock budget.** It would make the answer depend on machine load.
- **A hard cut to two candidates.** Widening keeps the tail instead.
- **Alternatives to max-n.** Treating the opponents as one team, or letting the heuristic
  play them, was designed for measurement but never built.
- **A smarter guess at hidden hands.** gorge's sampler, which tried to match what opponents
  had done, starved late in games; uniform guesses from what is known are used instead.
- **Skipping the heuristic at forced moves.** Almost every walked decision has one legal
  action, but skipping the ask saved under 2%.
- **Not searching the opponents' choices.** Opponents are most of the tree, but turning them
  off agreed with the full tree's choice far less often. Skipping just the moments where the
  heuristic would pass anyway is designed as an option, off by default, and not built.

<details>
<summary>Engineering notes: the dropped list in full</summary>

- **Rollouts and the true-store playout.** Dropped from the loop; gorge's rollout seat bought
  +3.3 points early at ten times the cost.
- **Caching a duplicate simulation's result.** Rotate worlds instead.
- **A wall-clock budget.** A partial tree makes the answer depend on load.
- **A hard cut to two candidates.** Widening instead.
- **Paranoid backup, and opponents played by the base policy.** The tree is always max-n with
  opponents as nodes; neither alternative is built as an arm, though the signed design asked
  for both to be kept for measurement.
- **A behaviour-consistent sampler for hidden hands.** Uniform worlds from the known masks;
  gorge's rejection sampler starved late in games.
- **Skipping the policy ask at forced decisions.** 98% of walked decisions have one legal
  action, but skipping the ask saved 1.8%, below the bar.
- **Opponent narrowing and `skip_pass`.** Opponents are 65% of expansions and 24% of expanded
  points are priority windows where the base policy passes. Turning the opponents off agreed
  with the full tree's choice on 16 of 30 roots, where the full tree agrees with itself on 24.
  `skip_pass` is signed as a default-off arm, not built.

</details>

## What it means, and what's next

The search is now cheaper and more honest than when it was first built: it stops when it
can, it spends less building worlds, and its tree no longer wastes edges on mana or merges
seats into a team. But speed was never the reason it lost. The leaf decides what the search
thinks a good position is, and while the leaf scores a land drop as a loss, more or faster
search only finds the wrong answer more confidently.

So the next step is not another knob. It is a better way to say what a position is worth.

*Next in this series: [What a position is worth: belief, signals and mixing](25-belief-signals-mixing.md),
on replacing the hand-written leaf one measured step at a time.*

## Engineering notes

<details>
<summary>Full numbers: the knob card, every knob, its value on main and why</summary>

| Knob | On main | Why this value |
|---|---|---|
| `sims` | 100 | gorge's default; server cap 64 a decision, 200,000 a game |
| `stop_early` | on | exact; skips 41% and 42% of simulations at 100 and 400 |
| `worlds` | 0 (fresh each) | gorge's default; held worlds -31% at 8, strength unmeasured |
| `walk_cap` | 256 | arms use 48; no fixture root capped |
| `candidates` | 6 | gorge's cap; node slab sized for 6 edges |
| macro variants | 3 | per-creature edges would multiply depth |
| `cpuct` | 1.25 | no sweep; values rescaled to span first (top share 0.43 to 0.84) |
| `diverge_siblings` | on | 21.6% and 36.9% of simulations diverged |
| `edge_state` | on | correctness fix; a run-file and server key |
| `prior_top_k`, `widen_visits` | 0, 8 | off; hard cut agreed on 21 of 30, full 24 of 30 |
| `tt` | off | 3.3% mean hits at 400; no strength run; a run-file and server key |
| `leaf_settle` | none | 27% of leaves had a stack; strength unmeasured |
| leaf softmax | T = 16, pot 65,536 | untuned until a trained leaf exists |
| `payment_plans` | 1 | 28% multi-plan, 0% base worse; the edge is built and off by default |
| `skip_pass`, derive | not built | signed arm; planned study |

</details>

<details>
<summary>Engineering notes: where it lives</summary>

- Config and defaults: `crates/gx-search/src/sim.rs`. Server caps: `crates/gx-server/src/search_settings.rs`.
- Tree, PUCT and the gap stop: `crates/gx-search/src/tree/select.rs`, `tree/node.rs`; widening in `tree/select/widen.rs`.
- Macro edges and edge keys: `tree/macros.rs`, `tree/key.rs`. Position cache: `tree/tt.rs`.
- Walk, world and leaf: `sim/walk.rs`, `sim/world.rs`, `sim/leaf.rs`; the redeal: `determinise.rs`.
- Measurements: `examples/tt_rate.rs`, `examples/pay_plans/main.rs`, `examples/pair/`; the A/B report is `docs/reports/policy-ab.md`; run-file keys are in `runs/README.md`.

</details>
