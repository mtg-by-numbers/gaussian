# The search bot and its nets: what we have, what is open

This page is the one current account of gaussian's search bot and of the nets that plug into it.
It replaces a series of experiment articles whose results rested on small samples, on nets that
were not retrained between arms, and on seeds reused for tuning and for the verdict.

| Part | What it holds |
|---|---|
| [What we have now](#what-we-have-now) | the code on main: interfaces, knobs, how to run it, which measurements to trust |
| [What we want to test](#what-we-want-to-test-and-why) | each open hypothesis, why it is worth testing, and an honest grade of its evidence |
| [Next steps](#next-steps-to-prove-or-disprove) | the experiment that settles each hypothesis, in order of expected value |

## What we have now

Everything in this part is checked against main's code; the numbers that come from runs carry
their sample size. The key table itself lives in
[runs/README.md, "Search settings"](../runs/README.md#search-settings); this page does not repeat it.

### The pieces

<details>
<summary>Full numbers: the pieces of the search bot, 8 rows</summary>

| Piece | Where | What it is |
|---|---|---|
| Policy | `gx-policy` (`Policy`, `registry`) | one answer per decision from a seat view; six baselines (`first`, `random`, `fixed`, `fixed-commander`, `heuristic`, `hbot`); `Policies` registers more by name ([policies](policies.md)) |
| Search loop | `gx-search::sim` | a world per simulation, dealt from the seat root; the base policy walks to the next searched point; one leaf score per seat; no rollouts |
| Tree | `gx-search::tree` | PUCT over semantic edge keys, the availability rule, max-n opponent nodes, attack and block declarations as macro edges, payment-plan edges |
| Worlds | `gx-search::determinise`, `seat::root` | the redeal of every card the searching seat cannot see; the seat root is the one read of the true store |
| Leaf | `gx-search::eval`, `sim::leaf` | named signals, a mixer and a normaliser; a net's heads are signals too ([the leaf evaluator](#the-leaf-evaluator)) |
| Nets | `gx-encode`, `gx-infer`, `gx-train`, `gx-simd` | encoders `rows/1` to `rows/4`, the `gxnet/2` file, architectures `uniform/1`, `mlp/1`, `mlp/2`, `mlp/3`, `attn/1`, exact integer inference, the trainer ([nets](#nets-the-model-contract)) |
| Harness | `gx-run` (`pair`, `leaf_screen`, `regret`, `census`, `mistakes`, `replay`) | paired four-seat games with seed-block intervals; leaf screens; training records; mistake reports |
| Research only | `gx-search::clair`, `gx-search::playout` | clairvoyant ceilings (`clair-` arms) and the retired horizon planner; no seat can reach them |

</details>

A search seat is the same settings in three drivers: a `pair` arm (`search-tree-100[k=v;...]`), a
run file's `[seat.search]` and `[seat.eval]` tables (`gx-bench`'s `play`), and the hosted seat
(`gx-server`, `search[k=v;...]`). All three read one key table, `gx-search::seat::keys`, so a key
means the same everywhere; a reserved key is accepted at its default and refused otherwise.

### The default seat

The defaults below are `Config::DEFAULT` and `Settings::DEFAULT`. Two of them moved by measured
exceptions to the "no tuning before a trained leaf" rule: [D25](hld/00-decisions.md) (the played leaf,
then mana sources in the leaf) and [D26](hld/00-decisions.md) (settle the stack before scoring, walk with `hbot`).

<details>
<summary>Full numbers: the default search seat, 10 rows</summary>

| Setting | Default | Meaning |
|---|---|---|
| `strategy` | `tree` | PUCT tree; `flat` scores root candidates by their mean |
| `walk` | `hbot` | the base policy, with the run's card facts (D26) |
| `sims` | 100 | the budget, in simulations, never seconds |
| `worlds` | 0 | a fresh redeal per simulation; K in 1..=64 holds K worlds |
| `limit`, `opponent_limit` | 6, 6 | candidates kept at the seat's and at opponents' nodes |
| `cpuct`, `stop_early` | 1.25, `true` | the exploration constant; stop when the leader cannot be caught |
| `opponent_nodes`, `max_n` | `true`, `true` | opponents are tree nodes, each maximising its own value |
| `leaf`, `leaf_mana` | `played`, 3 | a permanent is worth more than the card in hand; each mana source adds 3 |
| `leaf_settle`, `settle_cap` | `stack`, 160 | answer on until the stack is empty before scoring (D26) |
| `prior`, `net` | `uniform`, `none` | no net is read unless a seat names one |

</details>

### The knobs

Every key below is built unless marked reserved. Defaults and ranges are in
[runs/README.md](../runs/README.md#search-settings); the hypotheses each one serves are in the next part.

<details>
<summary>Full numbers: the search keys by purpose, 8 rows</summary>

| Purpose | Keys |
|---|---|
| Budget | `sims`, `sims_pool` (a per-decision draw of budgets), `adapt_fast_sims` and `adapt_top1` (a short search when the net prior is confident), `stop_early` |
| Tree shape | `limit`, `prior_top_k`, `prior_quiet` and `widen_visits` (widening; `prior_quiet`, off at `0`, holds a priority point whose non-pass net priors are all under that share of 65,536 to the pass alone until its visits reach `widen_visits`), `opponent_nodes`, `opponent_limit`, `opponent_focus` (`all` or `leader`), `max_n` (`false` is paranoid), `cpuct`, `cand_order` (`key`, `rank`, `side`, or `net`: with `prior=net` and more distinct moves than `limit` (mana abilities and codes of one key are not counted), the candidates after the base answer are the network's policy score, highest first, ties by key; that one read of the net, a row per listed code, also gives the point's prior and, where the leaf reads the net there, its value, so a wide point costs no second read; without a net prior, or with no more distinct moves than the limit, it is the key order and costs no read) |
| Worlds and reuse | `worlds`, `node_cache` (resume a simulation from a held world's snapshot), `tt` (a position cache), `edge_state`, `diverge_siblings` |
| Leaf | `leaf`, `leaf_weights`, `leaf_mana`, `leaf_settle` (`none`, `stack`, `turns<N>` in arm names), `settle_cap`, `urgency` |
| Evaluator | `[seat.eval]` `signals`, `weights`, `mixer`, `normalise`, `net`, `prior`, `prior_temp`, `prior_mix`, `base_prior_own`, `base_prior_opp` |
| Walk shortcuts | `skip_pass`, `land_first`, `drop_in_force`, `payment_plans` (1 to 3) |
| Self-play | `temp` (visit-proportional draw), `noise` (root Dirichlet noise), `noise_alpha` (its concentration), `sims_pool` |
| Reserved | `rollout_random`, `dedupe_rollouts`, `tt_entries`, `name_keys`, `discount`, `belief`, `base`, `fallback`, `settle_policy` |

</details>

### The leaf evaluator

A leaf is scored by `gx-search::eval`: each signal is one number per seat read from the searching
seat's view (never the world's store, so a dealt guess is never counted as known), the mixer turns
signals into a score per seat, and the normaliser turns scores into a value per seat. Seven signals
are built: `life`, `hand`, `permanents`, `stats`, `commander`, `stack` and `mana`, at default weights
`[1, 2, 3, 1, -2, 0, 3]`. One mixer (`fixed`, a weight row) and two normalisers are built: `shares` (the integer
softmax of the pot, on net slots rounded to whole points first) and `direct`, off by default, which
takes the net slots' weighted shares unrounded and returns each live seat's part of their sum as
shares of the pot (equal shares when the sum is 0). `direct` refuses a material signal at any weight
but 0 and needs a `net:` signal of positive weight, so a net value reaches the tree with neither the
softmax's stretch nor its whole-point steps; `belief` is reserved at `even`. With the default spec, `leaf = "mix"`
scores bit for bit as `leaf = "played"`.

A net's heads join as signals: a spec names a net (`net = PATH`) and lists a head as `"net:<head>"`,
which takes one of four net slots at weight 0 unless a weight is written. `prior = "net"` reads the
policy head as the tree's prior, softened by `prior_temp` and mixed with the uniform prior by `prior_mix`.
Without a net prior (`prior = "uniform"`), `base_prior_own` (default `0.7`, D31; `0.0` is off) and `base_prior_opp` (default `0.0`, off)
give the base policy's answer (candidate 0) a fixed share of the prior at the searching seat's own points
and at opponents' points respectively, splitting the remainder evenly over the other candidates; they
have no effect while `prior = "net"` is on.

### Nets: the model contract

A net is a `gxnet/2` file: the encoder it reads (by name and schema hash), the architecture, the
weights and golden digests. `gx_infer::load` refuses a file whose encoder, architecture or digest
does not match, and a search refuses a net that is not exact, so a leaf's rows replay the same on
any machine and at any SIMD level. The rules a model keeps inside a search: integer outputs, no
allocation at a leaf, the same answer in a batch as alone, and a view that does not encode reads 0
for every seat. `gx-infer`'s model kit and `gxnet kit` check them on a file.

| Part | Built on main |
|---|---|
| Encoders | `rows/1` (reference), `rows/2` (adds keywords, colours, relations), `rows/3` (`gx-encode::rows::v3`, with `CardFacts` from the compiled program), `rows/4` (`rows/2` with stable card keys) |
| Architectures | `uniform/1`, `mlp/1`, `mlp/2` (`mlp/1`'s graph at widths the file gives, with optional hashed card tables), `mlp/3` (`gx-infer::mlp3`: adds 1-hop `EdgesV3` pooling, trunk integer LayerNorm, routed `Priority`/`Target`/`Binary` policy heads, and optional `rows/4` card tables), `attn/1` (a latent-attention set model, `gx-infer::attn`) |
| Trainer | `gx-train fit --arch mlp\|attn`, streaming `.gxtrain.zst` by default, float shadow, bit-reproducible at any thread count; exports `gxnet/2`. `--value outcome\|root\|mix:W\|td[:L[:K]]` picks the value target (`td` defaults to `0.7:8`); `--root-leaf-weight W` undoes the net leaf's softmax at weight `W` in recorded root values. `gx-train score` writes a line a sample: the game's result, the search's root value and each `--net`'s value for the deciding seat, so nets fitted to different targets are read against the same result. `--checks N` exports the best of `N` held-out checks a pass, read against the game's result; `--eval-corpus DIR` holds a whole corpus out. `--width EMB,HID` and `--card-rows N[,M]` fit `mlp/2`; the tables need a corpus recorded with `--train-encoder rows/4` ([Using and training nets](net-howto.md)) |
| Records | `pair --train-record DIR` writes zstd-compressed `gxtrain/1` (`.gxtrain.zst`) samples; `--train-encoder rows/2\|rows/4` (`rows/3` is not in the encoder registry; `attn/1` is fitted from a `rows/2` corpus), `--train-all-seats`, `--train-all-views`, `--train-capped-no-winner`, `--train-pol-min-sims N`, `--train-record-leaves N`, `--train-samples-per-seat K`; `--record DIR` writes `gxgame/1` |

`cand_random` marks its draw in the training record: when the recorded arm's label sets it, the file is `gxtrain/1.1` and each sample ends with `random`, the index in its `cands` of the candidate drawn from the moves the limit cut (`gx_log::train::Sample::random`; `None` for no draw, a gated sample, and a file of minor 0; a file with the key off is byte for byte as before). A trainer reads it in `gx-train`'s `corpus` (where `s.cands` becomes the policy mask) to tell that candidate's visits, which are the budget's and not a judgement, from the search's own; nothing there reads it yet.

### rows/3 and attn/1

`rows/3` is `rows/2` with wider seat, object and option rows: each object carries its card's
`CardFacts` bits (removal, card draw, ramp and the like, read from the compiled program, never from
card text) and the option rows name what an option does. `attn/1` pools the object rows through a
few learned latents with multi-head attention, then a trunk and the value, policy and auxiliary
heads; its sizes (`k_latents`, `d_model`, `n_heads`, `d_seat`, `h_trunk`, `d_opt`, `d_pol`) are
checked at load. The file says whether the net was trained on card facts (front end 3), without
them (5, a fit without `--cards`), or with card facts plus a frozen 64-byte `u7` per-card library
projection (6, `FRONT_CARDLIB`, loaded from `GX_CARDLIB` in `GXCL` v1 format so new cards swap in
without retraining); one trained without facts reads none in play. Neither 3 nor 5 alone has been shown to make the bot stronger; see H5 in [what we want to test](#what-we-want-to-test-and-why).

### Training from zero

A training loop needs games before it has a net worth playing with. This section says what our loop
starts from, what that costs, and which other starts exist. Whether another start is better is open (H17 below).

![Five ways to start a training loop, side by side: from zero, a nudge, one lesson, beat the teacher and side by side, with more hand-written knowledge in each.](img/search-bot-starts.svg)

The dots are our judgement of how much hand-written knowledge each start uses, not a measurement.

**What ours does.** Generation 0 is a net with random weights. It plays itself at 8 simulations, with root noise
on one seat, and the next net is fit on those games. The leaf is the net's value alone, the tree's prior is
even, and `base_prior_own` is 0: the rule bot's 0.7 share of the prior is in no game of these loops, from the
first generation to the last. They ran on a build where 0 was the default. It is 0.7 now ([D31](hld/00-decisions.md)), so a loop from zero
has to write `base_prior_own=0`.

**It is not free of hand-written knowledge.** `hbot` plays every decision between two searched points, and its
answer is always one of the six candidates. "From zero" is true of the net, not of the whole seat.

**Why the start is weak.** The first games are judged by noise, so their visit counts teach little. The result of
a game is the one true signal, and each game gives one.

**How long that lasts.** Against `hbot` a random net won 0.376 of its games in one early loop and 0.007 in another:
how bad noise plays depends on the noise. One generation later the same two loops won 0.653 and 0.583. We then
measured four loop designs, two loops each. Strength rose until about generation 5. At generation 10 no design was more
than 0.01 above its own generation 5, and three of the four were 0.03 below it on lists no net had seen. A better start
can save those first generations. Nothing here says that it would lift the level where the loops stop.

<details>
<summary>Full numbers: strength by generation against `hbot`, 8 rows</summary>

Share of games won at two seats and 100 simulations, where 0.5 is even, measured at `bb15fc544`. Each number pools two loops, 1,792 seed blocks
on the eight real lists and 1,919 or 1,920 on the 16 unseen ones. Every 95% interval is at most 0.014 wide on each
side; it holds the luck of the deals, not the spread between loops. The two loops behind a number differ by up to 0.06.
Later generations use more simulations and fewer games (8,000 games at 8 simulations first, 2,500 at 100 last).

| Design | Lists | 1 | 2 | 3 | 5 | 7 | 10 |
|---|---|---|---|---|---|---|---|
| Trained on eight lists | the same eight | 0.624 | 0.652 | 0.681 | 0.701 | 0.699 | 0.691 |
| Trained on eight lists | unseen | 0.656 | 0.672 | 0.681 | 0.696 | 0.684 | 0.662 |
| Trained on 57 lists | the eight | 0.583 | 0.639 | 0.651 | 0.673 | 0.676 | 0.666 |
| Trained on 57 lists | unseen | 0.628 | 0.655 | 0.694 | 0.719 | 0.700 | 0.689 |
| 57 lists and a gate | the eight | 0.583 | 0.623 | 0.656 | 0.678 | 0.679 | 0.683 |
| 57 lists and a gate | unseen | 0.628 | 0.643 | 0.697 | 0.721 | 0.712 | 0.691 |
| 57 lists and the net's own prior | the eight | 0.558 | 0.637 | 0.658 | 0.687 | 0.702 | 0.688 |
| 57 lists and the net's own prior | unseen | 0.626 | 0.679 | 0.704 | 0.715 | 0.733 | 0.707 |

</details>

**What an earlier engine's loop did.** It began with a search, not with a net, and made a net earn its place.
Its games, decks and simulations differ from ours, so this compares methods and not strength. Against its heuristic
bot the search without a net won 0.610, the first net that passed 0.565 and the last one 0.675. Each is 200 games,
good to about 0.07, so the first step is within luck.

<details>
<summary>Full numbers: the two loops side by side, 9 rows</summary>

| | Our loop | The earlier engine's loop |
|---|---|---|
| First games | a random net against itself | a search without a net, hand-written leaf, against the heuristic bot |
| Prior in those games | even | even |
| Simulations | 8, then 24, 50 and 100 | 50 without a net, 25 with one |
| The first "best" | the random net, so any net replaces it | the search without a net |
| When a net makes games | from generation 1 | once it scores 0.52 over 200 games: iteration 2 passed, and iteration 3 was the first that a net played |
| Policy target | visit counts | completed-Q values |
| Value target | the result of the game | half the result, half the search's value |
| Window | the last 3 generations | the last 4 iterations |
| A bad new net | makes the next games all the same | is refused, the best net goes on |

</details>

A gate of 200 games is coarse. Two bots of equal strength differ by up to about 0.07 in 200 games by luck alone,
so a net that is no better passes 0.52 often. We have tried a gate on later generations, not at the start.

**The ways to start, and their price.** A net that learns from hand-written play can also learn its blind spots.
The price column says what we give up.

| Start | What it buys | Price in independence |
|---|---|---|
| From zero: a random net, an even prior | the net's taste is its own | none in the net; the first generations are weak |
| A nudge: a random net, the 0.7 prior in self-play | sensible visits from the first game | the rule bot's answer colours every policy target |
| One lesson: the hand-written search makes generation 1 | games worth learning from at once | one generation, gone from the window after three |
| Beat the teacher: the search plays until a net beats it | few weak nets ever make games | all games are the teacher's until then, perhaps for long |
| Side by side: hand signals and a net in one leaf | never worse than its parts, if the weights are right | the leaf never lets go of the hand-written part |

<details>
<summary>Full numbers: what we have measured about the start, 6 rows</summary>

All at two seats and 100 simulations, with 95% intervals over seed blocks, where 0.5 is even. The intervals hold
the luck of the deals, not the spread between training runs.

| Question | Result | Where it comes from |
|---|---|---|
| How good is a random net? | 0.376 [0.350, 0.401] in one loop, 0.007 [0.002, 0.012] in another, against `hbot` | 448 blocks each, eight real lists, one set of random weights each, `3d6e1e9b5` |
| How good is the hand-written search against the same bot? | 0.653 [0.630, 0.677] with an even prior, 0.693 [0.669, 0.717] with the 0.7 prior | 448 blocks each, the same eight lists, `3d6e1e9b5` |
| Is the 0.7 prior worth having in play? | yes: 0.549 [0.538, 0.560] for the hand-written leaf with it against the same without it | 1,792 blocks, eight real lists, `bb15fc544` |
| Does a hand start without a loop reach the teacher? | no: 0.472 [0.458, 0.486] against the hand-written leaf, the 0.7 prior on both, equal simulations | three nets fit on 62,656 games that search had made at 8 simulations; 1,439 blocks on 16 lists no net had seen, `bb15fc544` |
| Does a gate on later generations help? | 0.529 [0.518, 0.540] on the old eight lists, 0.510 [0.499, 0.523] on 16 unseen ones, against the same loop without it (99.4% intervals) | two loops of 10 generations; by loop 0.530 and 0.528, and 0.527 and 0.494; `bb15fc544` |
| Does the net's own prior help? | 0.525 [0.514, 0.537] and 0.532 [0.519, 0.544], against an even prior (99.4% intervals) | two loops; by loop 0.525 and 0.525, and 0.540 and 0.523; `bb15fc544` |

</details>

Two loops are too few to call the last two proven; two more of each are queued.

**What is open.** Nobody has shown that a loop started by hand ends higher, or only gets there sooner. The
hand-written games leave the window after three generations, so the lead may fade. The experiment is row 17 of
[the list](#the-experiments-by-expected-value). Until a richer start wins at the last generation, the loop from
zero stays: being ahead early is not a reason to change.

### How to run it

```sh
cargo build --release -p gx-run --bin pair
# one search arm against three hbot seats, every seat in turn, seeds 1..250
pair --candidate 'search-tree-100' --field hbot --seeds 1..250 --commit "$(git rev-parse HEAD)"
# two arms head to head: the candidate in one seat, the default in the other three
pair --candidate 'search-tree-100[opponent_limit=1]' --field search-tree-100 --seeds 1..250 --commit SHA
# four arms, each in every seat of every deal
pair --seats hbot,search-tree-25,search-tree-100,'search-tree-100[worlds=8]' --seeds 1..100 --commit SHA
# a net as a leaf signal and as the prior
pair --candidate 'search-tree-100[leaf=mix;net=NET.gxn;signals=life,hand,permanents,stats,commander,stack,mana,net:value;prior=net]' --field hbot --seeds 1..250 --commit SHA
# two seats: record with --game-seats 2 --train-record DIR, fit and export at two seats, play the net there
pair --candidate 'search-tree-100[leaf=mix;net=NET2.gxn;signals=net:value;weights=64]' --field hbot --game-seats 2 --seeds 1..250 --commit SHA
# per-arm mistake and game-length counters over `pair --record` files (report only)
cargo build --release -p gx-run --bin mistakes
mistakes target/rec/*.gxgame --commit "$(git rev-parse HEAD)"
```

`mistakes` replays `gxgame/1` files, checks every turn hash and prints per-arm board-fact counters (`held_creature`,
`unspent_mana`, `missed_land`, `lethal_missed`, `missed_block`, `open_attack` per 100 own turns; `rounds_per_game`,
`capped_share`). A counter is a fact, not a judgement; the report passes or fails nothing, and `pair` pays nothing for it.

The combat counters count only the clear case; when in doubt a position does not count. Power is the card's printed
power (no pump, no damage prevention), a blocker is an untapped, phased-in creature, and a seat's life is read at the
declaration.

- `lethal_missed`: at the attack declaration an opponent has no untapped creature, the attack options aimed at it sum to
  at least its life, and no attack declared this turn was lethal to any opponent.
- `open_attack`: an opponent has no untapped creature and could be attacked, and no creature was declared as an
  attacker at all.
- `missed_block` (counted for the defender): attackers declared at it sum to at least its life, it was offered a
  block, and it declared none.

A position where the attack is lethal but a blocker stands, or where the defender took any block, does not count.

Arm names and suffixes are documented in `crates/gx-run/src/pair/search_arm.rs`; `--lists DIR
--standins true` plays other decks; `--seq` adds a sequential read (report only,
[the rule table](eval/README.md#the-rule-table)). Writing a bot of your own is [bot-howto](bot-howto.md); training, testing and plugging in a net is [net-howto](net-howto.md).

### Which measurements to trust

`pair` scores win share (a quarter is even) and place (2.5 is even) and prints a 95% interval of
`mean ± 1.96 sd / sqrt(n)` over seed blocks; a seed block is the four games of one deal, one per seat.
Past runs give the spread to plan with: about 0.16 per block for one arm's win share, and about 0.25
per block for a paired difference between two arms (the `opponent_limit = 1` confirmation read
±0.0245 at 400 seeds).

<details>
<summary>Full numbers: which kinds of number to trust, 8 rows</summary>

| Kind of number | Trust | Why |
|---|---|---|
| Instructions per decision, with a byte-identical game hash | yes | deterministic; [bench](bench/README.md), [cheaper decisions](blog/23-cheaper-decisions.md) |
| A `pair` run of 300 seeds or more, bar set before the run, fresh seeds | yes, to its interval | ±0.02 to ±0.03 on win share |
| A `pair` run of 25 to 50 seeds (100 to 200 games) | no | ±0.07 to ±0.10 for one arm, ±0.10 to ±0.14 for a difference |
| A difference between arms on different seed blocks or builds | no | the pairing is lost; the interval is wider than printed |
| The best of many arms on the same seeds | no | a maximum over noise; confirm on fresh seeds |
| A net against another net trained on other data or code | no | one training run is one draw; nothing separates the two causes |
| Offline loss, Brier or top-1 agreement on one training run | screen only | no interval, and offline order has not predicted play |
| A seed number quoted from before the #6251 re-baseline | at its own commit only | game `n` is now seeded `splitmix64(n)`, so the number names another game ([seeding](seeding.md#seeding-a-series-of-games)) |

</details>

What has held up under that bar: the played leaf and the mana signal (D25: +0.075 [+0.040, +0.110]
pooled over 200 fresh seeds against `leaf_mana = 0`), the settled leaf with the `hbot` walk (D26: 0.345
[0.319, 0.371] against 0.234 over 800 games), `opponent_limit = 1` (+0.0525 [+0.028, +0.077], 1,600
games an arm on fresh seeds, at 2.4 times the CPU; not a default), and held worlds with resume (no
loss shown over 1,200 games; 21 to 47% fewer instructions per searched decision; exact). The four were measured at `9cae8f394`, `ce54e8c07f`, `1db8b10aa` and
`3fc761daa` in turn. Every exact speed cut up to its writing is in [cheaper decisions](blog/23-cheaper-decisions.md) and its two sequels; later
cuts are #5732, #6618 and #6703.

## What we want to test, and why

Each row is a hypothesis an earlier experiment explored. The grade says what its evidence supports
at the observed variance: **supported** (interval clear of no effect, on fresh seeds),
**suggestive** (a point estimate in the right direction, interval touching or crossing no effect),
**none** (inside the noise, or confounded), **against** (an interval on the wrong side).

<!-- main-table -->
| # | Hypothesis | Why | Evidence so far | Grade |
|---|---|---|---|---|
| H1 | Fewer opponent candidates (`opponent_limit = 1`) beats the default | the tree plans against replies that never come; opponents are 65% of expansions | +0.0525 [+0.028, +0.077], 1,600 games an arm; also +0.039 to +0.058 on three 800-game blocks; a 400-seed block read +0.021 [-0.000, +0.043] | supported, at 2.4 times the CPU |
| H2 | A larger budget only where the search is unsure (`adapt_fast_sims`) beats a fixed one | most searched points have one clear move; spend the budget elsewhere | 0.54 against 0.42 at 200 simulations on 100 games, with a net prior, at about 5 times the CPU and no equal-CPU control | suggestive |
| H3 | Held worlds with resume (`worlds`, `node_cache`) play as well, for less | half the seat's time was replaying from the search root | exact by test and by hash; no loss over 1,200 games at 25 and 100 simulations; one pre-registered 100-simulation arm missed the 0.23 bar | supported for cost, non-inferiority only |
| H4 | Scoring the leaf a turn or two further out (`turns<N>`) beats more simulations | the search sees about one turn ahead whatever the budget | 2 turns: +0.048 [+0.003, +0.092] on 400 games; head to head 0.298 [0.280, 0.316] after seeds were added to an inconclusive run | suggestive |
| H5 | A net prior from `rows/3` and `attn/1` | the `rows/2` prior was card-blind and cost about 5 points | +6 points on 100 games, comparing different nets, encoders and data; ±13.5 for the difference | none |
| H6 | A net value signal (`net:value`) beats the hand-made leaf | a learned value should see more than seven counts | the best weight read -0.028 [-0.082, +0.027]; five self-play generations read 0.257 to 0.267 against the same field, all crossing 0.25; at two seats, three nets without hand-written signals read 0.472 [0.458, 0.486] against the hand-made leaf at equal simulations (even 0.5, 1,439 blocks) | against for a net fit once on hand-made games; a loop's net at equal CPU is being measured; open for a net beside the hand-made signals |
| H7 | Value targets (placement, TD(λ), a discount for fast wins) beat the final result | the result is one noisy number per game | seven targets within ±13 points of each other on 100 games, one training run each | none |
| H8 | Gating policy targets on deep searches (`--train-pol-min-sims`) and auxiliary heads improve the net | a target from a 25-simulation search is mostly the prior | +9 points from auxiliary heads on one net, -8 on another; gating compared across different corpora | none |
| H9 | More varied self-play (`--rotations`, `temp`, `noise`, `sims_pool`) improves training | mirror pods replayed four rotations identically: 1,024 games were 256 deals | the duplication is a fact; no strength effect measured | none (the fix is sound) |
| H10 | A better hand-made leaf (signals, weights, mixers, belief) | the leaf decides what the search prefers | the leaf picks the same move as the default bot: regret difference -0.0003 [-0.0028, +0.0021] on 480 points; 34 reweightings gained nothing | against, for reweighting |
| H11 | Paranoid or leader-only opponents, or an urgency bonus, beat max-n | four-seat values are hard to read; a leader is the threat | all within ±13 points on 100 games; leader-only read -12 | none |
| H12 | A position cache (`tt`) pays | the same position recurs inside a tree | hit rate 2.7 to 3.3% on ten roots, between the 2% stop and the 5% build thresholds; no strength run | none |
| H13 | Searching payment plans (`payment_plans` above 1) pays | the engine's own plan can be the wrong one | 14 of 50 casts had two or more plans; the engine's was worse in none; one game | none |
| H14 | Widening (`prior_top_k`) or fewer candidates loses nothing | most of the best moves are the first or second candidate | 21 of 30 roots agree with a 1,600-simulation reference, against 24 of 30 for the full tree | none |
| H15 | 25 to 50 simulations play as well as 100 | a 2 to 5 times cheaper seat | 0.233 for each of 50, 35 and 25 against three seats at 100 (1,200 games an arm, intervals ±0.017); none cleared the 0.23 bar | against, narrowly |
| H16 | Knowing hidden cards would help (`clair-` arms) | a ceiling for any belief model | -0.016 to +0.019 over 800 games an arm | against: belief is not where it loses |
| H17 | A loop that starts from the hand-written search ends stronger than one [from zero](#training-from-zero) | the first generations of a random net are weak | no comparison of starts has been run; a net fit once on its games stays below it (H6) | none |

## Next steps to prove or disprove

### The protocol every experiment follows

1. **Seeds.** Tune on seeds 1 to 1,000,000; every verdict is read on a fresh block named in the
   experiment's issue before the run, never reused for a later verdict.
2. **Size.** With a paired spread of about 0.25 per seed block, an effect `d` needs about
   `(0.7 / d)²` seed blocks for 80% power at 95% confidence: 196 blocks (784 games an arm) for
   0.05, 545 (2,180) for 0.03, 1,225 (4,900) for 0.02. A non-inferiority test at a 0.02 margin needs the last.
3. **Two reads.** Head to head against the current default, and against three `hbot` seats; D25's
   rule moves a default: the head-to-head lower bound above 0.25 and no worse against `hbot`.
4. **Equal cost.** An arm that costs more is also run against the default at the same CPU
   (more simulations or more worlds), so the verdict is about the idea, not the budget.
5. **Nets.** Every arm with a net is trained at least three times from the same corpus with
   different training seeds, and retrained between runs when the code or the corpus changes; the
   verdict is on the mean over the trained nets, with their spread reported beside the interval.
   Two arms compared differ in one thing only (encoder, architecture, target or corpus).
6. **Many arms.** A sweep picks on the tuning seeds and confirms its one winner on a fresh block.

### The experiments, by expected value

<details>
<summary>Full numbers: one experiment per hypothesis, 17 rows</summary>

| Order | Hypothesis | Experiment | Size | Decision rule |
|---|---|---|---|---|
| 1 | H1 | `search-tree-100[opponent_limit=1]` against the default, and against `search-tree-240` (the same CPU) | 545 blocks (expected 0.03 at equal CPU) | flip the default if both reads clear D25's rule at equal CPU; else keep it as a cheap arm |
| 2 | H3 | `search-tree-100-held4-wseed-resume256` against `search-tree-100` | 1,225 blocks, non-inferiority at 0.02 | flip if the lower bound of the difference is above -0.02: the cost cut is exact |
| 3 | H2 | `adapt_fast_sims` with the best net prior against a fixed budget of the same mean CPU | 545 blocks | adopt if the difference clears 0 at equal CPU |
| 4 | H4 | `turns1` and `turns2` against the default, and against the default at the same CPU | 545 blocks each, both read on one fresh block | adopt the cheaper arm that clears; report the cost |
| 5 | H5 | three `attn/1` nets on `rows/3` and three `mlp/1` nets on `rows/2`, one corpus of unique deals, `prior=net` against `prior=uniform` | 196 blocks per net | the encoder helps if the mean over three nets clears 0 and the spread does not cross it |
| 6 | H6 | `net:value` at weights 0, 8, 16, 32 against the leaf alone, with three nets per weight | tune on 196 blocks, confirm the best on 545 | adopt only if the confirmation clears 0 |
| 7 | H8 | gated against ungated policy targets on one corpus, three nets each; the same for auxiliary heads | 196 blocks per net | keep the change if the mean clears 0 on both nets |
| 8 | H7 | placement and result targets, three nets each, on one corpus | 196 blocks per net | as H8 |
| 9 | H9 | a corpus with one rotation and `temp`/`noise` against a corpus of the same unique-deal count without them | three nets each, 196 blocks | as H8 |
| 10 | H10 | a new signal only after `leaf_screen` shows regret below the default bot's on 480 points | screen first, then 545 blocks | play only what the screen separates |
| 11 | H15 | `search-tree-50` against `search-tree-100`, non-inferiority | 1,225 blocks | adopt 50 if above -0.02 |
| 12 | H11 | `max_n=false` and `opponent_focus=leader` against the default | 196 blocks each | drop unless one clears 0 |
| 13 | H14 | `prior_top_k=2` against the default | 1,225 blocks, non-inferiority | adopt if above -0.02 and cheaper |
| 14 | H12 | `tt=true` hit rate on 100 roots at 400 simulations, then a game run if over 5% | 196 blocks | the stop rule of the cache: build under 2% never |
| 15 | H13 | count plan disagreements over 100 games first; play `payment_plans=3` only if over 5% | 545 blocks | adopt if the difference clears 0 |
| 16 | H16 | none: the ceiling shows hidden cards are not the bottleneck | | closed |
| 17 | H17 | three starts: zero; the 0.7 prior in all self-play; that and the hand-written search in generation 1; equal self-play CPU, 10 generations | four loops each, two seats, 1,792 and 1,920 blocks a loop on two deck sets | a richer start replaces its simpler neighbour only if it wins at the last generation |

</details>

A result is written back to this page: the row's grade changes, with the fresh block, the games,
the interval and the commit. A default moves only by its own change, under D25's rule.
