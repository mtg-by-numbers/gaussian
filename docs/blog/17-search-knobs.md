# What makes the search fast: the knobs and why they are set

`gx-search` has about a dozen settings that decide how much work one searched decision
does and where that work goes. This page lists each one, the value main runs with, the
measurement behind it (or the lack of one), what is built but off, what is only
designed, and what was looked at and dropped. For how the search works, read the
[primer](13-search-primer.md) first; for the memory and payment plans, [page 15](15-search-memory-and-payment.md).

![The search loop, with every knob placed where it acts](img/17-knob-loop.svg)

Filled dots are what a default search runs. Hollow dots are built and off. Dotted dots
are designs that are not on main.

<div class="stats cols3"><a class="stat" href="#1-the-budget-fewer-simulations-for-the-same-answer"><span class="stat-q">Default budget</span><span class="stat-v">100</span><span class="stat-u">simulations per searched decision</span><span class="stat-c">read in code at 4a4f0f51b</span></a><a class="stat" href="#1-the-budget-fewer-simulations-for-the-same-answer"><span class="stat-q">Simulations the gap stop skips</span><span class="stat-v">41%</span><span class="stat-u">at 100 simulations, same choice</span><span class="stat-c">measured at acaf4d4fa</span></a><a class="stat" href="#2-the-cost-of-a-world-redeal-held-worlds-and-the-derive"><span class="stat-q">First derive after a redeal</span><span class="stat-v">30%</span><span class="stat-u">of a searched decision, the largest single cost</span><span class="stat-c">measured at acaf4d4fa</span></a><a class="stat" href="#4-a-position-cache-that-is-built-and-off"><span class="stat-q">Position-cache hit rate</span><span class="stat-v">3.3%</span><span class="stat-u">mean of ten roots at 400 simulations</span><span class="stat-c">measured at 4a4f0f51b</span></a><a class="stat" href="#6-payment-plans-counted-not-built"><span class="stat-q">Casts with 2+ payment plans</span><span class="stat-v">28%</span><span class="stat-u">of 50; the engine's plan was never the worse one</span><span class="stat-c">measured at 4a4f0f51b</span></a><a class="stat" href="#7-does-any-of-it-win"><span class="stat-q">Win share, tree at 100</span><span class="stat-v">0.019</span><span class="stat-u">against three heuristic seats; null 0.25</span><span class="stat-c">measured at 4a4f0f51b</span></a></div>

Read from gaussian commit
[`4a4f0f51b`](https://github.com/mtg-by-numbers/gaussian/tree/4a4f0f51bccd7e548f390485b21bca4210956cf0)
(2026-12-04); a number tagged with another commit was measured there and is not
re-measured. Numbers marked "measured at 4a4f0f51b" were run for this page from release
builds (`cargo build --release -p gx-search --example ...`). Where a design note and the
code disagree, the code is what is described and the difference is said.

## 1. The budget: fewer simulations for the same answer

The budget is counted in simulations, never seconds: a run is a pure function of the
root, the decision seed and the `Config`. A hosted seat could add a wall cap through the
`Stop` hook, but on main the hosted seat passes none; the server caps simulations
instead (64 per decision, 200,000 per game).

![Where one searched decision spends its instructions](img/17-where-it-goes.svg)

- **`sims = 100`.** gorge's default budget, taken over unchanged; gorge's four-seat pod
  bot runs 64, and the server's cap is 64. One simulation cost about 1.4 M instructions
  (140 M a decision, measured at `acaf4d4fa`, before the changes below). No strength
  sweep chose 100: at four seats 100 and 400 are both below the heuristic (section 7).
- **`stop_early = true`, the exact gap stop.** After each simulation the tree asks
  whether the most-visited root edge leads the runner-up by more visits than remain. If
  so no later simulation can change the choice, so it stops. The choice is exactly the
  full budget's. On the ten fixture roots it skipped 410 of 1,000 simulations at 100
  (41%) and 1,676 of 4,000 at 400 (42%) (measured at `acaf4d4fa`). The idea is gorge's `GapStop`.
- **Shallow pruning was rejected for the same job.** At simulation 20 of 400 no root
  edge was more than 5% of the pot below the best, because the leaf's differences are
  small, so a fixed gap would never fire. The exact gap is the safe form.

The same search arm and seeds (tree at 100, seeds 11 to 50, 48-decision walk) averaged
47.9 nodes and 133.7 decisions walked per search at `6934a32a+filter`, and 29.8 nodes
and 70.7 at `4a4f0f51b`. The gap stop landed between them, among other changes, so the
drop is not all its doing.

## 2. The cost of a world: redeal, held worlds and the derive

Every simulation plays in a world: a fork of the root with each hidden card redealt. At
`worlds = 0` (the default) that is a fresh world per simulation, the same as gorge's
default; a world cost 563 k instructions, 40% of a search (measured at `acaf4d4fa`). Most of that
is not the shuffle: re-deriving the roughly 360 hidden slots after it is 30%, and the
fork copy of the 229 KB store is 5%.

- **`worlds = K` holds K worlds** (up to 64): each is dealt once and copied after. At
  `worlds = 8` the same ten searches fell from 1,382 M to 949.5 M instructions (-31%)
  with byte-identical outcomes (measured at `acaf4d4fa`, scratch cache; the built version is #2046).
  It is off by default because a few fixed worlds is also a statistical choice, and no
  four-seat strength run has picked one yet. gorge's evidence is mixed, with a network:
  two worlds gained 3.2 points at equal time and eight lost ([page 14](14-search-lessons-and-direction.md)).
- **A held world is never replayed.** The flat strategy once repeated the pair
  (candidate, world) every `lcm(n, K)` simulations, a copy counted as evidence. It now
  rotates to fresh worlds ([page 15](15-search-memory-and-payment.md#duplicate-simulations)).
  A cached repeat was rejected: it is still a sample with no information.
- **The 4 KB zeroing is gone.** Zeroing the legal-list buffer on every walked decision
  was 7.2% of a search in instructions (101.5 M, measured at `acaf4d4fa`); one buffer is reused now.
  Callgrind counts the zeroing per byte, so on hardware it was far smaller.
- **Planned, not built: the derive.** A study (D-SRCH-DERIVE-2, unsigned) recommends
  moving each hidden card's committed row with the card when the redeal moves it. On the
  ten roots a world's first pull went from 477 k to 43.7 k instructions (measured at `a91318ae86`, by the study, not on main) with every view
  byte-equal in 100 of 100 worlds. Two other options were weighed and not
  recommended, because they drop the rule that `derived` is complete after a pull.

## 3. Shaping the tree: candidates, macro edges and PUCT

- **`candidates = 6`.** The base policy's own answer first, then the rest ascending by
  edge key, at most six. The node slab is sized for six edges a node and `sims + 2`
  nodes. The cut keeps the lowest keys, not the likeliest actions: 4,258 codes were
  cut over 5,222 points (measured at `acaf4d4fa`), so the cap trims inside the tree, rarely at the root.
- **Macro edges for attack and block.** The first decision of a declaration offers three
  edges, not one per creature: the base policy's declaration, none, and (attackers
  only) everything at the weakest live opponent. gaussian poses one decision per
  creature, so a per-creature tree would multiply depth. Target points are about 4% of
  expansions, so macro edges for targets and modes were not built.
- **Mana is never a candidate.** A priority mana ability keeps priority, so an edge for
  one spends a simulation without reaching an opponent. Before it was removed 37,318
  searches had passed to a mana ability instead of passing (measured at `85481eb33a`).
- **`cpuct = 1.25`, on rescaled values.** gorge uses 1.5. Each node's values are
  rescaled to their own span before PUCT, because the leaf's differences between actions
  are about 1% of the pot and visits stayed near uniform: the mean top-edge share on
  the ten roots was 0.428 against a uniform 0.420 before, 0.838 after (measured at `85481eb33a`).
  The value 1.25 came with the tree's first commit and has no sweep on record. The
  lesson from gorge: a constant's effect belongs to one search, not to "search".
- **`max-n` backup, opponents as nodes.** A scalar would turn three opponents into one
  team. It also made gorge's simulations about three times cheaper at four seats, since
  walks stop at the next opponent window ([page 14](14-search-lessons-and-direction.md)).
  Paranoid backup is not built.
- **`diverge_siblings = true`.** An opponent's point can exist in one world and not
  another. The simulation then counted a visit its edge never learned from: 216 of 1,000
  at 100 simulations (21.6%) and 1,474 of 4,000 at 400 (36.9%) (measured at `acaf4d4fa`). The
  world now adds a sibling child under that edge, so its value reaches the edge's Q.
- **`edge_state = true`.** Two same-card permanents whose public state differs (a
  counter, tapped, an attachment) are two edges. It is a correctness fix, so it is on.

### Progressive widening: built, off

![Candidates a node offers, by its visits](img/17-widening.svg)

With `prior_top_k = k` a node offers its first k candidates and admits each later one
once its visits reach `widen_visits << (i - k)`. The default `k = 0` offers all six. The
evidence for the idea, on thirty root-seeds against a 1,600-simulation reference: the
best edge at the searching seat's own nodes is candidate 1 in 63 to 64% of cases,
candidate 2 in 27 to 29%, and a later one in 7 to 11% (measured at `acaf4d4fa`). A hard cut to two
candidates deepened the tree from 10.2 to 15.5 at 100 simulations but agreed with the
reference on 21 of 30 roots against the full tree's 24. Widening keeps the tail
reachable. No paired-game run has set `k`, so it stays 0.

## 4. A position cache that is built and off

`Config::tt` links a new node to an existing one when the seat-masked position matches,
so two orders share statistics. The key is a redacted copy of the world and its
fingerprint, and its cost is charged: about 100 k instructions for the copy and 76 k to
135 k for the fingerprint, against roughly 1.4 M for a simulation. It is off.

<details>
<summary>Full numbers: position-cache calibration on the ten fixture roots, measured at 4a4f0f51b</summary>

| Budget | Mean hit rate | Mean depth, off | Mean depth, on | Choice changed |
|---|---:|---:|---:|---:|
| 100 simulations | 2.73% | 8.90 | 9.70 | 0 of 10 |
| 400 simulations | 3.27% | 16.10 | 18.70 | 1 of 10 |

Measured at `4a4f0f51b`: one root reached 15.6% at 400 (57 hits in 365 probes); five roots were under 2%. The
`tt_rate` example reports these counters per root; the instruction cost is a Callgrind
difference taken separately and was not re-run for this page.

</details>

The design's own gate (measured at `4a4f0f51b`, 3.3% mean) asks for at least 5% at 400 simulations plus a strength win at
equal instructions to build the cheaper key, and a hit rate under 2% to stop. A mean of
3.3% is between the two, and no strength arm has run, so the question is open. The
write-up is [page 15](15-search-memory-and-payment.md#the-position-cache-an-experiment-first).

## 5. The walk and the leaf

- **The base policy plays on.** After a tree edge the walk answers every decision
  with the base policy until the next searched point, `walk_cap = 256` decisions at
  most. A walk that reaches the cap is scored where it stops and counted. The strength
  arms use 48. None of the ten fixture roots hit 256, so on those roots the cap spends
  nothing. The base policy declares that it needs automatic payment, so a search world
  pays by the engine's own rule.
- **One leaf score, no rollouts.** The score for a seat is its life, twice its hand, and
  each of its permanents at 1 plus power plus toughness, less twice the largest
  commander damage; an integer softmax at temperature 16 turns the four scores into
  shares of a pot of 65,536. The code says it plainly: no tuning before a trained leaf
  exists. Random rollouts were left out because they add variance, not information.
- **`leaf_settle = none`, with `stack` and `turn` built.** A cast hands its caster
  priority again with the spell on the stack, so 1,076 of 4,000 leaves at 400
  simulations (27%) were scored with a non-empty stack, a card gone from hand and
  nothing gained (measured at `acaf4d4fa`). Settling answers on until the stack is empty, or the
  turn ends. The default is today's behaviour bit for bit, and no paired run has chosen.
- **The leaf is the bottleneck.** Setting the leaf's hand weight to 0 moved a tree-100
  seat from 0.025 to 0.296 win share on forty games (measured at `85481eb33a`, not committed, interval
  0.133 to 0.458). A land drop scored as a loss: a land in hand was worth 2, on the
  battlefield 1.

## 6. Payment plans: counted, not built

The owner decided on 12-04 that mana payment should be a search option: a cast with a
chosen payment plan would be one macro edge. The gate in the design was to count first:
at least 10% of casts with two or more distinct plans, and the engine's plan ranked
below an alternative in at least 3% of them. `pay_plans` counted, on the fixed
four-seat game (seed 3, 50 casts, `4a4f0f51b`):

| Measure | Value |
|---|---:|
| Casts with 2 or more distinct plans | 14 of 50 (28%) |
| Engine's plan ranked below an alternative | 0 of 50 (0%) |
| Plans per cast, mean | 1.32 |
| Enumerator nodes, mean (max) | 63.3 (1,023) |

The first gate passes and the second does not, so the design's rule is to stop at the
count. This is one game and every total is the printed cost, so it is a calibration,
not a verdict. The `payment_plans` key is reserved (default 1); the edge is not built.

## 7. Does any of it win?

![Win share against three heuristic seats](img/17-strength.svg)

Not yet. Every committed arm sits below the null of 0.25, the share a pairing with no
edge gives. The tree at 100 won 0.019 of 160 games and placed 2.84 (null 2.5); the tree at
400 won 0.050 of 40 and placed 2.65, spanning the null. Per search the tree at 100 now
averages 29.8 nodes; at 400, 110.9 (`4a4f0f51b`). So the knobs above make a search cheaper
and its statistics more honest; they have not made it play better than the base policy,
and the leaf is the first suspect. A knob's default moves only on a paired-game result.

## 8. Considered and dropped

- **Rollouts and the true-store playout.** Dropped from the loop; gorge's rollout seat
  bought +3.3 points early at ten times the cost.
- **Caching a duplicate simulation's result.** Rotate worlds instead.
- **A wall-clock budget.** A partial tree makes the answer depend on load.
- **A hard cut to two candidates.** Widening instead.
- **Paranoid backup, and opponents played by the base policy.** The tree is always max-n
  with opponents as nodes; neither alternative is built as an arm, though the signed
  design asked for both to be kept for measurement.
- **A behaviour-consistent sampler for hidden hands.** Uniform worlds from the known
  masks; gorge's rejection sampler starved late in games.
- **Skipping the policy ask at forced decisions.** 98% of walked decisions have one
  legal action, but skipping the ask saved 1.8%, below the bar.
- **Opponent narrowing and `skip_pass`.** Opponents are 65% of expansions and 24% of
  expanded points are priority windows where the base policy passes. Turning the
  opponents off agreed with the full tree's choice on 16 of 30 roots, where the full tree
  agrees with itself on 24. `skip_pass` is signed as a
  default-off arm, not built.

<details>
<summary>Full numbers: the knob card, value on main and why</summary>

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
| `edge_state` | on | correctness fix; config field, not yet a run-file key |
| `prior_top_k`, `widen_visits` | 0, 8 | off; hard cut agreed on 21 of 30, full 24 of 30 |
| `tt` | off | 3.3% mean hits at 400; no strength run; config field only |
| `leaf_settle` | none | 27% of leaves had a stack; strength unmeasured |
| leaf softmax | T = 16, pot 65,536 | untuned until a trained leaf exists |
| `payment_plans` | 1 (reserved) | 28% multi-plan, 0% base worse; stop at the count |
| `skip_pass`, derive | not built | signed arm; planned study |

</details>

<details>
<summary>Where it lives</summary>

- Config and defaults: `crates/gx-search/src/sim.rs`. Server caps: `crates/gx-server/src/search_settings.rs`.
- Tree, PUCT and the gap stop: `crates/gx-search/src/tree/select.rs`, `tree/node.rs`; widening in `tree/select/widen.rs`.
- Macro edges and edge keys: `tree/macros.rs`, `tree/key.rs`. Position cache: `tree/tt.rs`.
- Walk, world and leaf: `sim/walk.rs`, `sim/world.rs`, `sim/leaf.rs`; the redeal: `determinise.rs`.
- Measurements: `examples/tt_rate.rs`, `examples/pay_plans/main.rs`, `examples/pair/`; the A/B report is `docs/reports/policy-ab.md`; run-file keys are in `runs/README.md`.

</details>
