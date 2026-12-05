# What a position is worth: belief, signals and mixing

A tree search is only as good as the number it gives a position it stops at. On main that
number comes from four terms and fixed weights, and [page 17](17-search-knobs.md) ends with
the leaf as the first suspect for why no search arm beats the base policy yet. This page
designs what replaces it for four-seat Commander: which signals go in, what a belief about
hidden cards adds, what comes out, and how the parts are mixed and measured one at a time.
For how the search works, read the [primer](13-search-primer.md) first.

![A value is built in stages: what the seat knows feeds a belief and a set of signals, and a mixer turns the signals into a share per seat and a share per option.](img/25-pipeline.svg)

Solid boxes exist on main in some form. Dashed boxes are designs that are not on main.

<div class="stats"><a class="stat" href="#2-todays-leaf-is-four-signals"><span class="stat-q">Terms in today's leaf</span><span class="stat-v">4</span><span class="stat-u">life, hand, permanents, commander damage</span><span class="stat-c">read in code at cc049824d</span></a><a class="stat" href="#1-what-comes-out"><span class="stat-q">Spread between a node's edges</span><span class="stat-v">1%</span><span class="stat-u">of the pot, before rescaling</span><span class="stat-c">measured at 85481eb33a, page 17</span></a><a class="stat" href="#2-todays-leaf-is-four-signals"><span class="stat-q">Leaves scored mid-stack</span><span class="stat-v">27%</span><span class="stat-u">1,076 of 4,000 at 400 simulations</span><span class="stat-c">measured at acaf4d4fa, page 17</span></a><a class="stat" href="#2-todays-leaf-is-four-signals"><span class="stat-q">Win share, one weight changed</span><span class="stat-v">0.296</span><span class="stat-u">from 0.025, hand weight 2 to 0, forty games</span><span class="stat-c">measured at 85481eb33a, not committed</span></a></div>

Read from gaussian commit
[`cc049824d`](https://github.com/mtg-by-numbers/gaussian/tree/cc049824d) (2026-12-05), with
gorge's public tree at `28d54c578e` and mtg-kernel at `15f551ce0a` read for section 7.
Nothing was measured for this page: a number tagged with a commit is page 17's. Sections 3
to 6 are a design, and section 8 says which parts are on main.

## 1. What comes out

Everything else is designed backwards from what the search and a policy can use.

- **A value per seat.** Four integers, each a share of a pot of 65,536. The tree is max-n:
  it backs the whole vector up, and each node reads the entry of the seat that acts there.
  So an entry has to be that seat's own prospects, as far as the searching seat can tell.
- **A prior per option.** One share per candidate, adding to a fixed total. A search
  orders its six candidates by it, widens a node by it (`prior_top_k`) and weighs it in
  the edge rule; today the order is the base policy's answer, then the edge keys. A policy
  that does not search plays the top option.
- **A confidence, optional.** One number per evaluation. The decision record already has
  room for an evaluation's top two option scores and its values; nothing in the search
  reads a confidence, and nothing should until a measurement says it helps.
- **A finished game is a rule, not an estimate.** The pot goes to the winners (CR 104.2a)
  and a draw splits it among the live seats (CR 104.4a). No signal or mixer touches that.

Three properties hold for all of it: the arithmetic is integer, the result moves with the
seats' features and never with a seat number, and it is a function of what the seat may know.

**A value only matters where it differs.** Every edge of a node shares the same past, and
the tree rescales a node's values to their span before it compares them. A signal that
reads the same on every edge changes no choice. Today the spread between a node's edges is
about 1% of the pot, because life totals and hand sizes barely move inside one walk. A
useful signal responds to what one decision changes within the next few dozen decisions:
a card leaving a hand, mana spent or kept, a permanent arriving, an attack declared, who
was hit.

## 2. Today's leaf is four signals

![Today's leaf is already four signals, fixed weights and one normaliser; the first step writes it that way and changes no bit.](img/25-leaf-as-signals.svg)

The leaf scores each seat by its life, twice its cards in hand, each of its permanents at
1 plus power plus toughness, less twice the largest commander damage it has taken. An
integer softmax at temperature 16 turns the four scores into shares. Three things are
known about it, all from page 17:

- **A card in hand outscores the same card in play.** A land in hand was worth 2 and on
  the battlefield 1, so a land drop scored as a loss. Setting the hand weight to 0 moved a
  tree-100 seat from 0.025 to 0.296 win share on forty games. The `played` leaf, built
  and off, counts a permanent at 3.
- **27% of leaves were scored with a spell still on the stack:** a card gone from hand and
  nothing gained yet. `leaf_settle` answers on until the stack is empty; built and off.
- **No committed search arm reaches the 0.25 a pairing with no edge gives.**

None of the four terms knows what a card does, what an opponent could be holding, or who
is about to die. That is the gap this design fills.

## 3. What goes in: signals

A **signal** is one named measurement with one of three shapes.

| Shape | Size at four seats | Answers |
|---|---|---|
| per seat | 4 numbers | how well is this seat placed |
| seat on seat | 4 by 4 | what can this seat do to that one |
| per option | one per legal action | what is this play worth |

A signal is either a rule written by hand or a learned head, and it has a cost class:
`seat` reads the seats' counters only, `board` makes one pass over the permanents with
their derived numbers, `belief` reads the belief's tables, `model` runs a net.

<details>
<summary>Full numbers: the signal catalogue, 15 rows</summary>

| Signal | Measures | Reads | Shape | Kind | Cost | On main |
|---|---|---|---|---|---|---|
| Life | life left | seat counters | per seat | rule | seat | leaf term |
| Cards in hand | how many | seat counters | per seat | rule | seat | leaf term |
| Permanents | board size, power, toughness | permanents | per seat | rule | board | leaf term |
| Commander clock | largest commander damage taken | seat counters | per seat | rule | seat | leaf term |
| Own position | mana next turn, board, card flow, outs | own hand, own library by belief | per seat | rule or learned | board, belief | no |
| Threat | damage one seat can deal another next turn | permanents, combat, belief | seat on seat | rule or learned | board, belief | in the bot's attack and block rules only |
| Clocks | turns until a seat is dead | life, commander damage, poison, library size | seat on seat | rule | board | commander term only |
| Win proximity | pieces of a known winning set in reach | card encoding, archetype, belief | per seat | table or learned | belief | no |
| Card advantage | cards drawn and seen against cards spent | seat counters, turn history | per seat | rule | seat | hand count only |
| Tempo and mana | lands, open sources, mana used of mana available | seat counters, permanents | per seat | rule | board | in the bot's cast rules only |
| Interaction held | answers a seat could cast right now | open mana, card facts, belief | per seat, per option | rule over belief | belief | card facts only |
| Politics | who leads, who is being attacked | every seat's position, attack history | seat on seat | rule | seat | no |
| Four-way standing | each seat against the best seat | the mixed scores | per seat | normaliser | seat | today's softmax |
| Learned value | win share per seat | encoder rows | per seat | learned | model | no |
| Learned prior | promise of each option | encoder and option rows | per option | learned | model | no |

</details>

The ones that carry the design:

- **Own position.** A seat judged by itself: mana it will have next turn, what its board
  does, how fast it sees cards, and its outs, the cards still in its own library that would
  change the position. The searching seat knows its own list and what it has seen, so its
  outs are a count. This is the signal expected to carry most of the value.
- **Threat.** A table of seat on seat: how much one seat can hurt another before that seat
  acts again, from power that can attack, evasion, and what the belief says could be held.
  The default bot already computes lethal attacks and chump blocks inside its rules; as a
  signal the same arithmetic serves the leaf, the choice of whom to attack, and blocks.
- **Clocks.** Turns until a seat is dead by each route: combat damage against life, 21
  from one commander (CR 903.10a), ten poison (CR 104.3d), an empty library (CR 104.3c).
  Clocks respond to a single attack, which life totals alone do not.
- **Interaction held.** How many answers a seat could cast with the mana it has open. The
  printed card facts on main already say whether a card counters, removes or pumps; what
  is missing is the chance that the seat holds one, which is the belief.
- **Politics.** With three opponents, who is ahead matters as much as how far. A seat that
  leads draws attacks; a seat that was attacked attacks back. The first version is a rule
  over the other signals and the attack history.
- **Four-way standing is optional.** Today's softmax scores each seat against the best
  seat. Judging one position against three others is hard to get right, so the comparison
  is its own switch, measured on and off (section 5).

## 4. Belief: what an opponent could hold and could draw

On main a seat knows exactly what the rules let it know: each hidden card carries a known
mask, and the seat view lists a card it does not know as a count and nothing more. A search
world deals each opponent's hidden cards again, evenly, from that opponent's own cards. That
is the same as knowing every list and nothing about its order. As the primer says of the
redeal, a pass with open mana changes nothing.

A belief is the stage that makes it change something. It has three layers.

- **Card encoding.** What a card is, in a form every component reads. On main there is a
  table of printed facts per card: its mana value and coloured pips, its types, and
  whether its effect counters, removes or pumps. Planned: the table keyed by a
  [card vocabulary](24-one-interface-for-nets.md#3-the-contract) so it means the same at
  every table, and a learned vector beside the printed facts.
- **Archetype encoding.** What each opponent's deck is trying to do, as a small vector
  inferred from what that opponent has shown: its commander, which is public from the first
  turn, its colour identity, the cards seen and the plays made. It conditions the belief.
  Planned.
- **The belief itself.** For each opponent, what it could hold now and what it could draw
  into. Planned, in two forms.

| Form | What it is | Who reads it |
|---|---|---|
| Marginal | a chance per opponent and card: in hand now, drawn within the next few draws | signals |
| Sampled | one whole deal of the hidden cards, drawn by those chances | search worlds |

The even case needs no model. A seat holding h cards out of N hidden ones holds a given
single unseen card with chance h over N. Evidence then moves the weights: mana held up
raises instants that mana could cast, a turn with no land drop lowers lands in hand, an
archetype raises the cards its plan needs.

**A sampled belief reorders a deal; it never refuses one.** gorge's sampler rejected deals
that did not fit the evidence and starved late in games (page 17). Here a deal is drawn
card by card without replacement, by weight, so every draw yields a world.

**A leaf does not count the guess twice.** A search world has a concrete hand for every
opponent, but the leaf is scored from the searching seat's view of that world, which still
does not show those hands. Signals read the marginal belief, the same in every world; the
sampled hand only decides how the world plays out.

**The rules a belief keeps.** It is a function of the seat's view and the public history,
never of a hidden card. It is seeded from the same chain as the worlds, so a search is
still a pure function of its root, seed and settings. Its arithmetic is integer. The test
that already guards an encoder applies unchanged: shuffle the cards a seat cannot see, and
the belief's output must not move.

## 5. Mixing

Three stages, in order: the signals; a **mixer**, which gives one score per seat and one
per option; a **normaliser**, which turns scores into shares.

| Mixer | Weights come from | Use |
|---|---|---|
| Fixed | a list of integers | today's leaf; the baseline every other mixer is measured against |
| Phase-gated | a table keyed by the stage of the game | mana early, board in the middle, clocks late |
| Per archetype | a table keyed by the seat's own archetype | a fast deck weighs clocks, a slow one cards and answers |
| Learned | a small net over the signals' outputs | trained on game results; one more component with a hash |

- **A seat-on-seat signal is reduced before it is mixed.** The threat against a seat is
  the largest entry of its column, or their sum; the mixer subtracts it from that seat's
  score. What a seat threatens does not raise its own score unless a weight says so.
- **Two normalisers.** `shares` is today's softmax across the seats: every entry is
  relative to the best seat and the four add to the pot. `own` passes each seat's score
  through one fixed curve by itself, so an entry says how that seat stands and nothing
  about the others; the four need not add to the pot. Max-n works with either, because a
  node reads only its own seat's entry and the tree rescales each node's values.
- **Option scores become a prior** by largest-remainder apportionment to the fixed total.
- **One small net is one component.** A learned value is a signal; a learned combiner is a
  mixer; a learned belief is a belief. None of them is the whole evaluator, and each can
  be swapped while the others stay.

Inside a search every stage keeps the rules of [page 24](24-one-interface-for-nets.md#4-the-rules-a-model-keeps-inside-a-search):
integer outputs, no allocation, the same bits alone or in a batch. Float components are for
labelled research rows only.

## 6. Declaring a mix, and measuring one signal

A run file would name the parts, so a mix changes without a rebuild:

```toml
[seat.search]
leaf = "mix"

[seat.eval]
belief = "even"                     # even | weighted:<name>
signals = ["life", "hand", "permanents", "commander-clock"]
mixer = "fixed"                     # fixed | phase | archetype | net:<file>
weights = [1, 2, 1, -2]
normalise = "shares"                # shares | own
```

These keys are proposed. The run-file reader refuses them today, as it refuses every key
it does not build ([run files](../../runs/README.md)). A row's seat label would carry each
component's name and hash, so a resumed run never mixes rows of two mixes.

Measuring one signal is the paired harness that already exists: the candidate is a search
seat with the signal on, the field the same seat with it off, and all four rotations of a
seed share the deal. The harness compares two leaf formulas this way today:

```sh
cargo run --release -p gx-search --example pair -- \
  --candidate search-tree-100-leaf1 --field search-tree-100 --seeds 1..50 --commit SHA
```

A default moves only on a paired-game result (page 17). The bar proposed for a signal:
head to head over at least 50 seeds, the interval's lower bound above the 0.25 null, and
no worse against the default bot than the mix it replaces.

## 7. Two other designs

| | mtg-kernel | gorge | this design |
|---|---|---|---|
| Input | state, object, edge and action arrays | a dense vector, a hashed bag, card and option rows | named signals over the view and a belief |
| Value | one number for the acting seat, two seats | a win probability; optionally one per seat plus no winner | a share per seat, four seats |
| Hidden cards | worlds redealt in search; the net sees known cards only | an even redeal; a closed-list variant draws a list from a belief | one belief that worlds and signals both read |
| Mixing | a fixed formula, or the net | a fixed formula, or the net | declared per run, one part at a time |

Both are read here and neither is ported; [page 24](24-one-interface-for-nets.md) has the
detail and the licences. Their evaluators are one formula or one net. That fits two seats,
where one number and its opposite say everything. At four seats with a commander in view
from the first turn, the judgement has parts that can be right or wrong separately, so
this design keeps them separate and measures each.

## 8. What is on main and what is planned

| Part | State |
|---|---|
| The leaf's four terms, softmax and pot; the `played` and settled variants | on main |
| Printed card facts; known masks; the even redeal; the hidden-card test | on main |
| Paired harness with leaf variants as arms | on main |
| Evaluator interface | an empty module; a [roadmap](../roadmap.md) row |
| Signals as named parts, mixers, normalisers, belief, archetype, run-file keys | designed here |

**The first step proves the seam and nothing else.** Write today's leaf as four signals, a
fixed mixer with weights 1, 2, 1 and -2, and the `shares` normaliser, behind the evaluator
interface. The proof is bit equality: every leaf of the fixture searches scores as it does
now, and the cost per leaf is counted before and after. Only then does a new signal go in,
one at a time, each as its own paired run. The order proposed after that: clocks, own
position, the even marginal belief with interaction held, threat, then weighted belief and
learned parts. Net work stays held until four real decks play whole games.

## Open questions

- **Where archetype labels come from.** Clusters of deck lists by shared cards need no
  naming and no upkeep; named archetypes read better and go stale. Proposed: clusters
  first, names as labels on top where they help a reader.
- **Marginal or sampled belief first.** Proposed: marginal. It is exact arithmetic in the
  even case, it adds no noise to a leaf, and it can be scored offline against the hands
  that were really held.
- **`shares` or `own`.** Not decided here: both are built as arms and the paired harness
  says.
- **How a seat's own outs are counted** without counting cards it cannot cast.

<details>
<summary>Where it lives</summary>

- The leaf, its weights, softmax and pot: `crates/gx-search/src/sim/leaf.rs`; where the
  tree asks for it: `crates/gx-search/src/tree/select/leaf.rs`.
- Candidate order and widening: `crates/gx-search/src/sim.rs` (`prior_top_k`).
- The redeal and its seeds: `crates/gx-search/src/determinise.rs`.
- Printed card facts: `crates/gx-encode/src/facts.rs`; the seat view: `crates/gx-encode/src/view.rs`.
- The default bot's attack and block arithmetic: `crates/gx-policy/src/hbot/attack.rs`, `hbot/block.rs`.
- The evaluation record: `crates/gx-policy/src/obs/records.rs`; the empty evaluator: `crates/gx-infer/src/evaluator.rs`.
- The paired harness and its arm names: `crates/gx-search/examples/pair/`.

</details>
