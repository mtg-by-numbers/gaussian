# Run files: batched play

`cargo run --release -p gx-bench --bin play -- RUNFILE.toml [--workers N] [--resume]`

plays every (seat order, seed) pair of a run file on `N` worker threads (default: the
available cores minus two) and writes one JSON row per game. `play --check FILE...`
parses and validates files and plays nothing.

Build profiles: `release` (fat LTO, one codegen unit) is for published runs, the bench gate and any
number you compare with another. `fast` (`cargo build --profile fast`, binary under `target/fast/`: no
LTO, 16 codegen units, incremental) is for runs that only need the games played: `tools/repro`
(`seed.sh`, `flake.sh`), the heap, policy-cost and game profilers, `search_sim`, the cross-engine
correctness runs and coverage. It runs slower (issue #2682 measured 5 to 28% more cycles on the hot
paths against fat LTO), so never quote its timings or counts as a result.

Card data is loaded once per process. Each worker links each order's table once and
reuses its program for every seed of that order. Work items go out by an atomic
counter; one writer puts the rows in (order, seed) order, so the output file is
byte-identical at any worker count. Rows carry no wall time (the summary does) and
record the commit they were played at.

## Run-file keys

```toml
[run]
name = "m1-soak"
decks = ["001", "002", "004", "005"]   # four deck stems
lists = "ids"                          # ids | names
standins = true                        # stand in for cards that do not compile
orders = "cyclic"                      # cyclic | all | ["0123", "1032"]
seeds = [1, 2000]                      # inclusive; or pairs = K, see "Match keys"
cap = 20000                            # decisions per game; past it the game is a loop
out = "out/m1-soak.jsonl"              # relative to the run file unless absolute
metrics = false                        # true: per-seat metrics tables on stderr (actions, attack and target matrices,
                                       # life lost by turn, library out, turns, starts, wins, eliminations)
peaks = false                          # true: one table of pool peaks on stderr (store pools, LKI spill, trigger and replacement
                                       # index entries, chars spill, ce, cast candidates, control depth and bytes): size, peak,
                                       # percent, and the order, seed and decision of the peak; read after each answered decision

[game]                                 # optional: the engine's game options
autopay = false                        # see "Search settings"

[[seat]]                               # one entry = all four seats; otherwise exactly four
policy = "commander"                   # see below

[seat.search]                          # optional, policy = "search" only: see "Search settings"
sims = 100

[expect]                               # the run exits 1 if any line is false
loops = 0                              # games that hit the decision cap, exactly
panics = 0
errors = 0
same_at_workers = [1, 4]               # replay the first 40 games at these counts; rows byte-identical

[[expect.seat]]                        # optional: the seat position's whole 95 % interval inside the bounds
seat = 0
win_share_min = 0.15
win_share_max = 0.35
```

Every table is strict: an unknown key, a duplicate key or a wrong type is refused with
`file:line`. Orders name the deck each seat takes: `"1230"` seats deck 1 first.
`lists = "ids"` reads `crates/gx-bench/tests/m1/<stem>.ids.tsv` (or `GX_DECKS_DIR`);
`"names"` reads `GX_DECKS_DIR/precons/<stem>.txt`.

A `[[seat]]` names its policy, one per seat. Four seats may name four different policies.

- `commander` is the policy `gx-bench --decks --play` plays, and `uniform` is uniform over the
  posed list (each answer drawn from the decision seed, so a game is a function of its seed).
  The bench world plays one of the two, so the seats that name them agree (`commander` and
  `uniform` together are refused, exit 2).
- Any name of the registry (`gx_policy::Policies`; `gx_policy::names()` lists the baselines:
  `first`, `random`, `fixed`, `fixed-commander`, `heuristic`, `hbot`) seats that bot
  (`crates/gx-bench/examples/play/policy_seat.rs`). The seat answers through
  `gx_policy::answer_with_facts`, as the paired harness does, with `Ctx::seed =
  decision_seed(game seed, seat, ordinal)`, and runs under the allocation check: a policy that
  allocates in `choose` fails its game (`error`). The seat answers from a copy of the position
  (the bench world lends its store shared), so a bot seat costs a copy of the store and
  `derived` per decision. A bot whose `Info::needs_autopay` is set (most baselines) needs
  `[game] autopay = true`, or the file is refused with the line of its `[[seat]]`.
- An unknown name is refused with `file:line` and the list of valid names. A row's seat label
  is the registry name, so `--resume` refuses the rows of a run that seated another name.
- `search` is a seat that runs `gx-search` (below, "Search settings"); its unsearched decisions
  are the bench world's policy.

Continuous mode plays `commander`, `uniform` and the registry bots (a table's `seats`), and reads
`[game] autopay` (a bot that needs it is refused without it; `[game] seats` stays 4); a search
seat is refused. A bad game's `repro.toml` carries the four seats and the `[game]` table. A runner of your own passes its own `Policies` to `RunFile::read` and
`execute`; the `play` command seats `Policies::builtin()`.

## Match keys

The match vocabulary other engines' play drivers share, as `[run]` keys. They map onto
the keys above and add no setting of their own; a combination that would name one thing
twice is refused with `file:line`. Parser and tests: `examples/play/spec.rs`.

| Key | Meaning |
|---|---|
| `pairs = K` | `seeds = [first, first + K - 1]`; `first_seed` (default 0) names `first`. Refused with `seeds`; `first_seed` is refused without `pairs`. |
| `seat_swap = true` | `[game] seats = 2` only: each seed is one deal (the same seed, each deck at its seat), played twice: order `0123`, then order `0123s` with the policies of seat positions 0 and 1 exchanged. `false` plays `0123` alone. Refused with `orders`. |
| `a`, `b` | policy specs for seat 0 and seat 1 of a two-seat run (`[game] seats = 2`); seats 2 and 3 take `b`'s and are never dealt. Both or neither; refused with `[[seat]]`. |
| `max_decisions = N` | the decision cap, exactly `cap`. Refused with `cap`. |
| `max_turns = N` | the turn cap of every game: a game still running when its turn count passes `N` ends as `turncap` (its row's `turns` is `N + 1`). Default 240, the cap before the key was read. `0` is refused. |

The match keys are not read in continuous mode.

A swapped game (`0123s`) is the same deal as its plain game: only the policies move. Its row's
`seats` label lists the policy at each seat position, so the two rows of a pair differ there. `winners`
stays the seat positions; `[[expect.seat]]` and the summary's `policies` and `seats` shares count a win
for the policy of that seat in the plain game, wherever the swapped game seated it.

### Policy specs

| Spec | Plays |
|---|---|
| `random` | the `uniform` policy |
| `pimc:sims=N:depth=D:closedlist` | a search seat with `strategy = "flat"`, `sims = N`, `max_steps = D`; every other setting at its default. The parts after `pimc:` may come in any order, each once. |

`closedlist` is the only world: every `gx-search` world is dealt from what the searching
seat may know. `truelist` and `peek` (worlds that reveal hidden cards) are refused by name,
as is any other word, and any other spec. `depth` is the search's walk cap in steps; it is
the knob the flat search has for how far a simulation plays, not a count of turns.
Determinism: see "The search determinism contract" in `docs/seeding.md`.

## Search settings

The knobs search and payment experiments turn. `[game]` holds the engine's game options;
`[seat.search]` belongs to the `[[seat]]` entry above it, is read only for
`policy = "search"`, and fills every key it leaves out from the defaults below
(`gx_search::sim::Config::DEFAULT`). Every key is a row of `gx_search::seat::keys` (its type,
range, default, setter and label part); the run file reads through it in
`crates/gx-bench/examples/play/search.rs`.

A search seat (`examples/play/seat.rs`) runs the search at every searched point of its own
(`gx_search::sim::walk::searched`) from the live position and plays its choice; the search's
simulations walk with `hbot` and the run's card facts, like a pair arm `search-tree` (the `walk` key, SRCH-FLIP2, D26; `walk = "heuristic"` opts out, and the flat strategy always walks with `heuristic`). Its other decisions, and a declaration whose chosen macro
is the base one, are played by the other seats' policy (`commander` when every seat
searches). Its seed is the decision seed over the seat's own decisions (`docs/seeding.md`), so
rows stay the same at any worker count. Its steps are outside the allocation check.

A key is either **built** (any value in its range plays) or **reserved**: the key is read,
its default is accepted, and any other value is refused with `file:line` and "not built
yet", never ignored. The change that builds a feature turns its key to built in `search.rs`
and in this table. Names follow gorge's search options (`bots/azmcts/options.go`) where the
meaning is the same, in snake case; a gaussian-only concept gets its own name.

| Key | gorge | Meaning | Default | Built |
|---|---|---|---|---|
| `[game] autopay` | `AutoPayment`, enginebench `-autopay` | The engine pays a cast's mana by its one rule (05 "Automatic payment") instead of posing the mana window. A game option kept in the store, so every search world inherits it; gorge's is a search option instead | `false` | built |
| `strategy` | none (one tree) | `"tree"`: `gx_search::tree`, PUCT with max-n opponent nodes. `"flat"`: `gx_search::sim::flat`, candidates scored by their mean | `"tree"` | built |
| `walk` | none | The policy the tree's simulations walk with: `"hbot"` (its card facts attached) or `"heuristic"`, the walk before SRCH-FLIP2. A row's `seats` label names `walk=heuristic` only; the flat strategy ignores the key. Also a key of a hosted search seat, with the same default (D26); there `"hbot"` also attaches the card facts to the seat's base answers, and `"heuristic"` is the hosted seat before D26 reached the server | `"hbot"` (SRCH-FLIP2, D26) | built |
| `sims` | `Sims` | Simulations per searched decision | `100` | built |
| `sims_pool` | none | Up to 8 per-decision budgets separated by `/` (for example `"50/100/200"`); each searched decision takes one by its seed instead of `sims` (`Config::sims_pool`); `""` is off | `""` | built |
| `worlds` | `CachedWorlds` differs | Simulation `j` plays world `j % worlds`; each held world is dealt once per search and copied after; writing `worlds` above 0 also turns world seeds on, which arms the `node_cache` (about 56 MB a thread); `0` is a fresh deal per simulation. gorge's `CachedWorlds` K walks K fixed deals with K trees and merges the roots | `0` | built |
| `max_steps` | `MaxSteps` | Decisions one simulation's walks answer before the leaf is scored where it stopped (`Config::walk_cap`) | `256` | built |
| `limit` | `Limit` | Candidates per searched point, the base policy's answer first (`Config::candidates`), 1 to 6 | `6` | built |
| `cpuct` | `CPUCT` | PUCT's exploration constant, applied after each node's values are rescaled to their span; stored in Q16; the flat strategy ignores it | `1.25` | built |
| `stop_early` | `StopEarly` | The exact gap stop: the tree ends once the most-visited root edge leads the runner-up by more visits than remain, so no simulation left could change the choice (`Config::stop_early`); the flat strategy ignores it | `true` | built |
| `diverge_siblings` | none (gorge keeps one child per key path) | A world that reaches a point whose `(seat, kind)` differs from an edge's child adds a sibling child under that edge, so its value reaches the edge's Q instead of counting a visit the edge never sees (`Config::diverge_siblings`); `false` is the single-child rule; the flat strategy ignores it | `true` | built |
| `max_n` | `MaxN` | Each opponent's node maximises its own entry of the value vector (`true`, max-n); `false` makes each opponent's node minimise the searching seat's entry instead (paranoid; `Config::max_n`) | `true` | built |
| `leaf_settle` | none | Where a leaf's stack has to be before the leaf is scored: `"none"` scores it where the walk stopped, `"stack"` answers the base policy until a decision is posed with an empty stack, `"turn"` until the turn number changes, `"turns:N"` (N 1 to 8, the turn horizon, article 26) until N turn boundaries are crossed, under `settle_cap` instead of the walk cap (`Config::leaf_settle`); the base policy answers every decision, so it costs decisions per simulation (+30% walked for `"stack"`, measured at ce54e8c07f; about 2.0x the `"stack"` control's cost at `"turns:1"` and 3.1x at `"turns:2"`, article 26, measured at c50287226). A pair tree arm writes `-turns<N>` in `-settle`'s place; also a key of a hosted search seat, `"turns:N"` capped at 2 (`SearchCaps::settle_turns_max`) | `"stack"` (SRCH-FLIP2, D26) | built |
| `settle_cap` | none | Decisions a `"turns:N"` settle answers per boundary, so N times this in all, before the leaf is scored where it stopped (`Config::settle_cap`); every other `leaf_settle` mode spends what the walk cap left, and ignores it | `160` | built |
| `leaf_weights` | none | The leaf's weight row, five integers in -99..=99: life, cards in hand, permanents, their power plus toughness, commander damage, and an optional sixth, a spell on the stack (`gx_search::sim::leaf::Weights`, `Config::leaf`). `[1, 2, 3, 1, -2]` with `leaf_mana = 3` is the played leaf (the default), `[1, 2, 1, 1, -2]` with `leaf_mana = 0` the plain one; any other row is an experiment arm. A row written here keeps `leaf_mana`, so a row written alone weighs mana sources 3 (write `leaf_mana = 0` for the row as it was measured before the leaf-mana flip). A pair arm's `-w` row (`search-tree-100-w1.2.1.1.2`) is a whole row and weighs mana sources 0 | `[1, 2, 3, 1, -2]` | built |
| `leaf_mana` | none | The leaf row's weight, -99..=99, on each seat's mana sources (C38a): the battlefield objects it controls that are lands after layer 4, or face up with a mana ability printed on the card's main face (CR 305.6, 605.1a, 708.2), tapped or not, counted to at most 10 (`gx_search::sim::leaf::{mana_source, MANA_CAP}`). A land played is then worth `3 + leaf_mana` against `2` in hand. The default since the leaf-mana flip (owner 12-06; `search-tree-25` against three `hbot` seats, 400 games an arm, paired over seed blocks: +0.088 [+0.037, +0.138] win share on seeds 1,001,201..1,001,300 and +0.063 [+0.013, +0.113] on 1,001,301..1,001,400 over `leaf_mana = 0`, at +23% searches a game); `0` is the leaf before it. Not `"mix"`'s: there `signals` lists `"mana"` and `weights` weighs it, and only the default is accepted. Off its default the label part is the row's, `leaf_weights=1.2.3.1.-2.0.<mana>` | `3` | built |
| `opponent_nodes` | `OpponentNodes` | Opponents' searched points are tree nodes (max-n). `false` lets the base policy answer the opponents, so every expansion is the searching seat's (`Config::opponent_nodes`); the flat strategy ignores it | `true` | built |
| `opponent_limit` | none | Candidates an opponent's node keeps, 1 to 6, the base answer first (`Config::opponent_limit`); `1` makes an opponent's point a single-candidate point the walk plays without a node | `6` | built |
| `opponent_focus` | none | Which opponents get tree nodes when `opponent_nodes` is `true`: `"all"` every opponent, `"leader"` only the leading live opponent by root value share, the others answered by the base policy (`Config::opponent_focus`); the flat strategy ignores it | `"all"` | built |
| `cand_order` | none | The order of a target decision's candidates after the base answer, whose cap keeps the first five: `"key"` the lowest edge keys (card numbers), `"rank"` the base answer's side first, the weakest live opposing seat next when the base answer is opposing, then objects by size (`max(power,0) + max(toughness,0) + mana value`) highest first, then seats, then objects the seat does not see; `"side"` is `"rank"` and leaves out the other side when the base answer's side has two candidates or more (`Config::cand_order`, `tree::rank`). The base answer is never removed. `prior_top_k` widens in this order; the flat strategy and every other decision ignore it | `"key"` | built |
| `cand_random` | none | At a root decision with more distinct moves than `limit` (not a declaration, and with `payment_plans` 1), the last candidate slot holds one move drawn at random from those the cut left out, by key. One draw per decision, seeded from the decision seed, so every simulation and world searches the same candidates; the base answer and the other kept candidates stay, and a root that fits in `limit` is unchanged. `Outcome::root_random` names the slot. Meant for self-play, so a net sees moves the cut would never try (`Config::cand_random`, `tree::random`); `limit` still sizes the tree's arrays | `false` | built |
| `attack_focus` | none | An attack declaration also searches the base policy's attackers at each live opponent in turn, as `At1` to `At3` (the opponent 1, 2 or 3 seats after the answering seat), so the tree can choose who is attacked; a creature whose attack at that seat is not listed keeps the base's (`Config::attack_focus`, `tree::macros`); the flat strategy ignores it | `false` | built |
| `skip_pass` | `SkipPass` | A priority point outside a main phase with an empty stack where the base policy passes is not searched: the walk plays the pass, in the tree and the flat strategy alike (`Config::skip_pass`, `sim::walk::skippable`); the root is never skipped | `false` | built |
| `land_first` | none | A priority point where the base policy plays a land is not searched: the land is played, at the root and below it (`Config::land_first`, `sim::walk::land_first`); the flat strategy ignores it | `false` | built |
| `drop_in_force` | none | An activation whose whole effect already stands on its source, or waits on the stack, is no candidate after the base answer, at the root and at a tree point (`Config::drop_in_force`, `tree::in_force`); the base answer stays, and the flat strategy ignores it | `false` | built |
| `fpu` | `FPU` | First-play reduction: an edge with no scored child reads its node's mean less `fpu`, 0.0 to 1.0 of the pot and never below 0 (`Config::fpu`, Q16), before the node's values are rescaled; the recorded root Q never includes it; the flat strategy ignores it; `0.0` is off | `0.0` | built |
| `payment_plans` | `PaymentPlans` | Payment plans per cast searched as their own macro edges (owner 12-04, `Config::payment_plans`), 1 to 3: the engine's plan is the cast's own edge, and `2` or `3` add one or two alternative plans beside it; `0` and `1` leave mana to the base policy | `1` | built |
| `rollout_random` | none | The walk's policies draw from their per-simulation seed. Today `Fixed` and `Heuristic` ignore the seed `reset` passes, so two simulations of one world walk the same line | `false` | reserved |
| `dedupe_rollouts` | none | A simulation whose world and line repeat an earlier one is counted once | `false` | reserved |
| `node_cache` | `NodeCache` | Snapshot slots of a search: a simulation in a held world resumes from the deepest state an earlier one saved on its path instead of replaying from the root; 256 slots a search (1,024 when the budget is over 5,000 simulations and the key is not written or written as 256; at most 4,096, only when written), shared over the held worlds (`ceil(N / worlds)` each), a full world replacing its least-visited childless snapshot; cost only, never the choice; armed only with `world_seeds` and `worlds` in 1 to 64; writing `worlds` above 0 turns `world_seeds` on, so `worlds=4` alone arms it and carries the label of `worlds=4;node_cache=256` (`Config::node_cache`; memory a thread with the cache on: about 56 MB at 256 slots, 225 MB at 1,024, 900 MB at 4,096; the slots are allocated whether used or not; inert at `worlds = 0`); `0` is off | `256` | built |
| `tt` | none (`NodeCache` is a different cache) | A transposition table at tree nodes: one entry per position, however it was reached (`Config::tt`); also a key of a hosted search seat | `Config::DEFAULT.tt` (`false`) | built |
| `tt_entries` | none | The table's entries, with `tt` | `4096` | reserved |
| `edge_state` | none | A public-state digest in edge keys (`Config::edge_state`); the default is `Config::DEFAULT`'s, and `false` is a different arm, named in the row's label; also a key of a hosted search seat | `Config::DEFAULT.edge_state` (`true`) | built |
| `name_keys` | `NameKeys` | An object the root did not show is keyed by its card, never its slot (`tree/key.rs`) | `false` | reserved |
| `noise` | `Noise` (+ `DirichletEps`) | The fraction, 0.0 to 1.0, of seeded Dirichlet noise mixed into the root prior (self-play generation; `Config::noise`, Q16); `0.0` is off | `0.0` | built |
| `noise_alpha` | `DirichletAlpha` | The concentration, 0.1 to 100.0, of `noise`: below 1.0 it falls on few candidates, above it is spread evenly (`Config::noise_alpha`, Q16); no effect while `noise` is `0.0` | `1.0` | built |
| `temp` | `Temp` | The move is drawn, by the decision's seed, in proportion to visits^(1/`temp`) instead of the most visited, 0.0 to 10.0 (`Config::temp`, Q16); `0.0` is greedy | `0.0` | built |
| `prior_top_k` | `PriorTopK` | Progressive widening in candidate order: a node starts with its first `prior_top_k` candidates and admits each later one as its visits grow, never a hard cut (`Config::prior_top_k`, `sim::width`); `0` offers every candidate at once. gorge ranks by a network; here the order is the base answer and the lowest keys, also under `prior = "net"` (the net weighs the candidates, it does not reorder them) | `0` | built |
| `prior_quiet` | none | A net-prior share of 65,536 (`655` is 1%) under which a priority point is quiet: when the node's list holds a pass and another move, every candidate has a seeded prior (`prior = "net"`) and the largest non-pass prior is below it, the node offers the pass alone and admits the others in descending prior order as its visits reach `widen_visits` (the `prior_top_k = 1` rule), never a hard cut; a point with one legal action, no pass, no prior or a refused read is untouched. With `prior_top_k` set the narrower width applies, and `limit` still caps the list first (`Config::prior_quiet`, `tree::select::widen`). The cost row counts the node visits held (`quiet`) | `0` | built |
| `widen_visits` | none | Visits the `prior_top_k + 1`-th candidate waits for; each later candidate waits twice as long (`Config::widen_visits`). With `prior_top_k = 2` and `widen_visits = 8`, the third candidate is admitted at 8 visits, the fourth at 16, the fifth at 32, the sixth at 64: the tail stays reachable | `8` | built |
| `discount` | `Discount` | Backup discount gamma; `0` and `1` are off | `0.0` | reserved |
| `urgency` | none | A bonus, 0.0 to 0.5 of the pot, on terminal wins and opponent eliminations, smaller the more turns from the root; normal leaf values are not compressed (`Config::urgency`, Q16); `0.0` is off | `0.0` | built |
| `adapt_fast_sims` | none | With a net prior, an empty stack and a root prior whose top share reaches `adapt_top1`, the decision searches `min(adapt_fast_sims, its budget)` simulations instead of the full budget (`Config::adapt_fast_sims`); `0` is off | `0` | built |
| `adapt_top1` | none | The top-share threshold for `adapt_fast_sims`, 0.0 to 1.0 (`Config::adapt_top1`, Q16); `0.0` reads as `0.85` | `0.0` | built |

Not taken over from gorge: `Seed` (a search's seed is the decision seed, `docs/seeding.md`),
`ChoiceSalt`, `Sample`, `Second`, `Explore`/`ExploreTurns` (self-play generation, added with
it), `RootPerWorld` (every world is a redeal of the root whose list is checked against the
root's), `HoldUpkeep`, `ForcedK` and the mulligan budget. `gx_search::playout`'s
`Cfg` is not exposed: it reads the true store, so no seat plays it (`gx_search::sim`'s module
doc). A row's `seats` names each search seat with the settings that differ from the defaults
(`search[sims=16;limit=4]`) and ends in `;autopay` under automatic payment, so `--resume`
never mixes rows of different settings.

### Search seat roles and layers

**Read, mostly not built.** Every key below is a row of one table,
`gx_search::seat::keys`, which the run file's parser reads `[[seat]]`, `[seat.search]`,
`[seat.eval]` and `[seat_defaults]` through, as the pair grammar and the hosted seat read theirs. The roles, the evaluator and the layers above the
seat are reserved (the default accepted, anything else refused with `file:line` and "not built
yet"); `preset`, `lists = "exact"` and the evaluator's `leaf`, `signals`, `weights`, `mixer` and
`normalise` are built. The rest is built one change at a time, each
key with today's behaviour as its default, so no row moves when a key lands.

| Key | Table | Values | Default | Built |
|---|---|---|---|---|
| `base` | `[[seat]]` | `"engine"`: the bench world's policy | `"engine"` | reserved |
| `fallback` | `[[seat]]` | `"walk"`: the tree's own walk policy | `"walk"` | reserved |
| `settle_policy` | `[[seat]]` | `"walk"`: the walk policies | `"walk"` | reserved |
| `preset` | `[[seat]]` | `"fast"`: `sims = 25`; `[seat.search]` keys override it | none | built |
| `lists` | `[[seat]]` | what the seat knows of each opponent's list: `"exact"` (today's worlds, a precon-style game) or `"inferred"` | `"exact"` | built (`"exact"` only) |
| `leaf` | `[seat.eval]` | `"played"`: the weight-row leaf of `leaf_weights`; `"mix"`: the evaluator the other `[seat.eval]` keys write (`gx_search::eval`), its signals read through the searching seat's view of the world. With every `[seat.eval]` key at its default, `"mix"` is `"played"` bit for bit. `"mix"` refuses a `leaf_weights` row other than the default, and the other `[seat.eval]` keys are refused off their defaults unless `leaf = "mix"`. The label part is `leaf=mix`, then `eval=` and the evaluator's 16-digit hash when its spec is not the default | `"played"` | built |
| `signals` | `[seat.eval]` | the signals `"mix"` reads, each once: `"life"`, `"hand"`, `"permanents"`, `"stats"` (power plus toughness), `"commander"` (commander damage), `"stack"` (spell cards on the stack), `"mana"` (mana sources, as `leaf_mana` counts them; read only when listed); `"net:<head>"`, a per-seat head of the seat's `net` (`"net:value"`: the net's shares of the pot, by seat), at most four, each read through the searching seat's view by the net's own encoder, weight 0 unless written; a list of names, or one string of names joined by commas. Since D31 every evaluator hash folds `base_prior_own`, so no hash from before it is reused (a spec that lists the first six signals reads `25c49f920915434e` at the default share); a listed head folds its name and the net's digest into it | all seven, in that order | built |
| `weights` | `[seat.eval]` | one integer in -999..=999 per listed signal, in the order of `signals`; left out, each signal's own weight (`1, 2, 3, 1, -2, 0, 3` in the order above, 0 for a net head). A net head's weight is material points per whole pot: its shares of 65,536 per seat, summed over the net heads at their weights, are divided by 65,536 and rounded down before they join the other signals (`eval::NET_UNIT`), so `64` makes a seat 10% of the pot ahead worth about 6.4 points, near the spread the hand-written signals have; 0 adds nothing | `[1, 2, 3, 1, -2, 0, 3]` | built |
| `mixer` | `[seat.eval]` | `"fixed"`: one weight row | `"fixed"` | built (`"fixed"` only) |
| `normalise` | `[seat.eval]` | `"shares"`: shares of the pot; `"direct"`: the net slots' weighted shares over their sum across live seats, unrounded (net signals of positive weight only, every material weight 0) | `"shares"` | built |
| `belief` | `[seat.eval]` | `"even"`: today's even redeal | `"even"` | reserved |
| `prior` | `[seat.eval]` | The tree's PUCT prior `P` (N2, `gx_search::eval::net`, `tree::node`): `"uniform"`, `65,536 / A` over a node's `A` available candidates; or `"net"`, the policy head of the seat's `net`: where the world that creates a node stands, the deciding seat's view and its legal list (one option row per code, the name shortlist attached as the training record writes it) are encoded by the net's own encoder, the policy logits of the candidates' first codes go through `softmax_q16` at Q16 (`Unit::Logit`, `LOGIT_SHIFT` = `POLICY_SHIFT` = 16), candidates sharing a code (payment plans) split its share, and `P` is each available edge's prior over their sum (an edge first listed by a later world reads the uniform share). Read under any `leaf`; tree only (the flat strategy is refused). Value and prior come from one `eval` where the searching seat decides and the leaf is read where the node stands (`leaf = "mix"` listing `"net:value"`, `leaf_settle` none or an empty stack). Refused by name: no `net`, a net without a per-option `policy` head; at a node (counted in `Outcome::prior_refused`, the node keeping the uniform prior): a legal list past the head's option bound, option rows not one per code, a candidate code past the rows. The label part is `prior=net`; under `leaf = "mix"` the evaluator hash folds it. No allocation at a node | `"uniform"` | built |
| `prior_temp` | `[seat.eval]` | Temperature `T` in `0.1..=100.0` applied to `prior = "net"` policy logits before `softmax_q16` (`logit / T`, stored in Q16; `1.0` leaves logits unchanged). Values above `1.0` soften sharp policy priors so low-sim PUCT explores alternatives. Off its default the label part is `prior_temp_q16=<u32>` | `1.0` | built |
| `base_prior_own` | `[seat.eval]` | Prior share in `0.0..=1.0` given to the base policy's answer (candidate 0) at the searching seat's own points, with the remainder split evenly over the other candidates (each at least 1 of 65,536, stored in Q16; `0.0` is off, uniform). No effect while `prior = "net"` is on. Always folds into the evaluator hash; off its default (0.7, D31) the label part is `base_prior_own_q16=<u32>` | `0.7` | built |
| `base_prior_opp` | `[seat.eval]` | Prior share in `0.0..=1.0` given to the base policy's answer (candidate 0) at opponents' points, with the remainder split evenly over the other candidates (each at least 1 of 65,536, stored in Q16; `0.0` is off, uniform). No effect while `prior = "net"` is on. Folds into the evaluator hash when set; off its default the label part is `base_prior_opp_q16=<u32>` | `0.0` | built |
| `prior_mix` | `[seat.eval]` | Uniform-prior mixing fraction `eps` in `0.0..=1.0` blended into `prior = "net"` shares after `softmax_q16` (`(1 - eps) * p_net + eps * (1 / M)`, stored in Q16; `0.0` is pure net prior). Provides a deterministic exploration floor for PUCT and self-play. Off its default the label part is `prior_mix_q16=<u32>` | `0.0` | built |
| `net` | `[seat.eval]` | `"none"`, or the path of a `gxnet/2` net file whose heads `signals` lists as `"net:<head>"` and whose `policy` head `prior = "net"` reads (N1, N2, `gx_search::eval::net`): loaded once a process for each file (the one loader, `gx_infer::load`, every refusal by name), exact nets only, its kernels at the process's level (`GX_SIMD` caps it; the level never changes a value). A listed head the net lacks, or one that is not per seat, is refused by name; a listed head without a net is refused. The label part is `net=` and the file's 16-digit digest, never the path | `"none"` | built |

`[seat_defaults]` takes the `[[seat]]` keys, `[seat_defaults.search]` the `[seat.search]` keys
and `[seat_defaults.eval]` the `[seat.eval]` keys; while the layer is reserved, a key there that
moves a setting off its default is refused. A seat that is not `policy = "search"` takes none.

A search seat has five roles, each one setting:

| Role | Answers | Key | Default today |
|---|---|---|---|
| `base` | every decision the search does not search, and a declaration's later steps when its macro is the base one | `base` | run file `"engine"` (the bench world's policy, above); pair arm its walk policy; hosted seat its baseline |
| `fallback` | the root's first candidate, and the answer when the search is refused or stops | `fallback` | the tree's own template policy |
| `walk` | every decision inside a simulation, by seat relative to the searching one | `walk`, `walk.self`, `walk.opponents`, `walk.rel1` to `walk.rel3` | `"hbot"` (run file and pair, D26); `"heuristic"` (hosted) |
| `settle` | the decisions a leaf settle answers (`leaf_settle`) | `settle_policy` | the walk policies |
| `eval` | the leaf value, and the option prior (`prior`) | `[seat.eval]`, `leaf = "mix"`, `prior` | the played leaf (`leaf_weights`), the uniform prior |

Settings resolve in layers, lowest first; a later layer overrides an earlier one, and a role
left unset takes the layer above it, so each driver's behaviour today is one setting:

```text
built-in   Config::DEFAULT and the driver's own defaults
file       [seat_defaults], [seat_defaults.search], [seat_defaults.eval]
table      a [[table]]'s seat_defaults (continuous mode)
seat       [[seat]] policy, base, ...; [seat.search]; [seat.eval]
role       base, fallback, walk, settle_policy (each defaults to the seat's base or walk)
opponent   walk.rel1 to walk.rel3 (default walk.opponents, whose default is walk)
```

- The file layer is `[seat_defaults]`, not `[table]`: continuous mode's `[[table]]` array holds
  that name, and TOML refuses a plain table and an array of tables under one key.
- Strict at every layer: an unknown key, a wrong type or a reserved value is refused with
  `file:line`, as `[seat.search]` is today.
- A row's `seats` label records each seat's resolved settings, so `--resume` compares resolved
  values: a key written once in `[seat_defaults]` and the same key written in every `[[seat]]`
  give one label. A file that writes none of these keys resolves to today's settings and label.
- `preset = "fast"` resolves to `sims = 25` for screening and paired measurement (the play
  default stays 100); the label records `sims=25`, never the preset's name.
- The pair harness reads the same keys (the `[seat.search]` keys, the seat's `preset` and
  `lists`, and the `[seat.eval]` keys): a block `search-...[k=v;...]` on one arm, after
  `--defaults "k=v;..."`, which go first in every search arm's block; `search-fast` is
  `search-tree-25`. The keys are checked together as a run file's are, and a `[seat.eval]` list
  is one word joined by commas, a row integers joined by dots
  (`search-tree-25[leaf=mix;net=PATH;signals=life,hand,permanents,stats,commander,stack,mana,net:value;weights=1.2.3.1.-2.0.3.64]`).
  A block that writes a `[seat.eval]` key labels its arm by the block's other parts as written
  and then the evaluator's label parts (`leaf=mix;eval=<hash>;net=<digest>`), so a result
  names a net by its digest, never its path; any other arm is labelled by its name as written. A hosted seat reads its
  `search[k=v;...]` through the table too (its subset of keys, `lists`, and the evaluator's `base_prior_own` and `base_prior_opp`, with the library's defaults; never `net`, `signals`, `prior` or another key that holds a path: a net for a hosted seat is an operator setting, not a table's); a table's default
  string under it is not built yet.

## Rows, summary and exit codes

A row holds the commit, order, seed, seat policies, outcome (`ended`, `deccap`,
`turncap`, `panic`, `error`), winning seat positions, turns, decisions, the decision
hash, casts, commander casts and capacity stalls. A panic in one game is caught and
recorded with its message; the run goes on. `--resume` skips the pairs already in
`out` (a row of another commit or seats is refused) and leaves the file as a fresh
run would.

The last stdout line is one JSON summary: wall time, outcome counts, `stalled` (games with a capacity stall), mean turns, wins and
win share with a 95 % interval (ten seed blocks, mean +- 1.96 standard errors) per seat
position and per policy, and each `[expect]` line held or failed.

Exit codes: 0 every expectation held, 1 an expectation failed, 2 the run file or output
file is bad, 3 the card data is missing (never a silent pass).

## Suites

| Suite | Tables and seeds | Expectations | When it runs |
|---|---|---|---|
| `smoke.toml` | id lists, cyclic orders, seeds 1..16 | no loops, no panics, same at 1 and 4 workers | played by `tests/play_suites.rs` |
| `search-smoke.toml` | one tree search seat at 8 simulations against three `commander` seats, two orders, seeds 1..2 | no loops, panics or errors, same at 1 and 2 workers | one game played by `tests/play_suites.rs` |
| `pairs-smoke.toml` | a flat search seat (`pimc`) against `random`, two decks in both seat positions, `pairs = 2` | no loops, panics or errors, same at 1 and 2 workers | played by `tests/play_suites.rs` |
| `policy-smoke.toml` | one `hbot` seat against three `heuristic` seats, `autopay`, cyclic orders, seeds 1..2 | no loops, panics or errors, same at 1 and 2 workers | played by `tests/play_policy_seats.rs` |
| `continuous.toml` | three tables, 2000 seeds per table, order and cycle, forever | no loops, panics, errors or replay mismatches | a local service (see "Continuous soak" in `docs/bench/methods.md`) |
| `m1-soak.toml` | id lists, cyclic orders, seeds 1..2000 | no loops, panics or errors | by hand |
| `m1-soak-names.toml` | name lists, all 24 orders, seeds 1..300 | the same | by hand |

None is wired into CI. Output lands in `runs/out/` (ignored by git).

## Continuous mode

`[run] mode = "continuous"` plays forever from a cursor instead of one seed range. It takes
`batch`, `cursor`, `evidence`, `evidence_max_mb`, `rebase_seeds`, `replay_every` and
`[[table]]` entries (each: `name`, `decks`, `lists`, `standins`, `orders`, `seats`) in place of
`decks`, `seeds` and `[[seat]]`. Every path is relative to `GX_SOAK_DIR` (or `--soak-dir DIR`), and the runner
refuses to start without one. `[expect]` adds `replay_mismatches`. See `continuous.toml`.
