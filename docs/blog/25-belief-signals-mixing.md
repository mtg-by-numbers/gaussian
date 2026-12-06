# What a position is worth: belief, signals and mixing

A tree search is only as good as the number it gives a position it stops at. On main that
number comes from four terms and fixed weights, and [page 17](17-search-knobs.md) ends with
the leaf as the first suspect for why no search arm beats the base policy yet. This page
does three things in order: it shows what today's leaf gets wrong, it lays out a ladder of
small stages with a way to tell at each one whether the search is getting better or worse,
and only then it designs what goes into a richer evaluation for four-seat Commander. For how
the search works, read the [primer](13-search-primer.md) first.

![A value is built in stages: what the seat knows feeds a belief and a set of signals, and a mixer turns the signals into a share per seat and a share per option.](img/25-pipeline.svg)

Solid boxes exist on main in some form. Dashed boxes are designs that are not on main.

<div class="stats"><a class="stat" href="#2-todays-leaf-and-what-it-gets-wrong"><span class="stat-q">A land drop, plain leaf</span><span class="stat-v">-1</span><span class="stat-u">to its own seat; +1 under the played leaf, the default since 4dfa2de72</span><span class="stat-c">read in code at 822e0b664</span></a><a class="stat" href="#2-todays-leaf-and-what-it-gets-wrong"><span class="stat-q">Land drops the tree passed on</span><span class="stat-v">3,880</span><span class="stat-u">of 50,061 searches: the base policy played a land and the tree passed</span><span class="stat-c">measured at 6934a32a+filter, A/B report</span></a><a class="stat" href="#2-todays-leaf-and-what-it-gets-wrong"><span class="stat-q">Leaves scored mid-stack</span><span class="stat-v">27%</span><span class="stat-u">1,076 of 4,000 at 400 simulations</span><span class="stat-c">measured at acaf4d4fa, page 17</span></a><a class="stat" href="#4-measuring-a-screen-then-a-gate"><span class="stat-q">Win share needed at 50 seeds</span><span class="stat-v">0.29</span><span class="stat-u">to 0.32, for an even chance of clearing 0.25</span><span class="stat-c">from two reported intervals, section 4</span></a></div>

Read from gaussian commit
[`822e0b664`](https://github.com/mtg-by-numbers/gaussian/tree/822e0b664) (2026-12-05), with
gorge's public tree at `28d54c578e` and mtg-kernel at `15f551ce0a` read for section 10.
No game was played for this page: a number tagged with a commit is page 17's, the
[A/B report](../reports/policy-ab.md)'s or decision [D25](../hld/00-decisions.md)'s, and section 4's arithmetic says which intervals it
starts from. Sections 6 to 9 are a design; section 11 says which parts are on main.

## 1. What comes out

Everything else is designed backwards from what the search and a policy can use.

- **A value per seat.** Four integers, each a share of a pot of 65,536. The tree is max-n:
  it backs the whole vector up, and each node reads the entry of the seat that acts there.
  So an entry has to be that seat's own prospects, as far as the searching seat can tell.
- **A prior per option.** One share per candidate, adding to a fixed total. A search
  orders its six candidates by it and weighs it in the edge rule. It also drives widening
  (`prior_top_k`: a node starts with its first k candidates and admits the rest as its
  visits grow; [page 17](17-search-knobs.md#progressive-widening-built-off)). Today the
  order is the base policy's answer, then the edge keys. A policy that does not search
  plays the top option.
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
about 1% of the pot (measured at `85481eb33a`, page 17), because life totals and hand sizes
barely move inside one walk. A useful signal responds to what one decision changes within
the next few dozen decisions: a card leaving a hand, mana spent or kept, a permanent
arriving, an attack declared, who was hit.

## 2. Today's leaf, and what it gets wrong

![The leaf is already four signals, fixed weights and one normaliser.](img/25-leaf-as-signals.svg)

The leaf scores each seat by its life, twice its cards in hand, each of its permanents at
3 plus power plus toughness, less twice the largest commander damage it has taken. An
integer softmax at temperature 16 turns the four scores into shares. Until 2026-12-05 a
permanent counted 1, not 3: that is the **plain** leaf, and the one every number on page 17
was measured with.

![Under the plain leaf, playing a land or casting a spell that leaves no permanent lowered the seat's own score; the played leaf, now the default, fixes the land and not the spell.](img/25-card-count.svg)

**The plain leaf charged a seat for playing its cards.** A card in hand is worth 2. A land
on the battlefield was worth 1, so a land drop cost its seat a point. A spell that leaves
no permanent costs 2, and its effect has to pay that back inside the walk: removal by
lowering an opponent's score, a draw spell by the cards drawn. The search acted on exactly
this:

- **It passed instead of playing a land.** In 3,880 of 50,061 searches the base policy
  played a land and the tree passed; in another 1,029 it cast a spell and the tree passed
  (measured at `6934a32a+filter`, [A/B report](../reports/policy-ab.md)).
- **It won far less than an equal seat would.** The tree at 100 simulations won 0.019 of
  160 games (page 17), against 0.25 for a seat no better or worse than the field. The seat
  is the base policy plus the search's overrides, so a share that far below 0.25 means the
  overrides hurt: the leaf was steering the search the wrong way, not merely failing to help.
- **One weight moved it a long way.** With the hand weight at 0, the same seat won 0.296
  of forty games, interval 0.133 to 0.458 (measured at `85481eb33a`, not committed).

**The default is now the played leaf** (decision [D25](../hld/00-decisions.md), a measured
exception). A permanent counts 3, so a land drop gains a point. Head to head against three
seats of the plain leaf it won 0.4967, interval 0.4302 to 0.5631 (measured at `008ebbf73`).
Against the default bot over 50 seeds it won 0.1600, interval 0.1100 to 0.2100, where the
plain leaf won 0.1000, interval 0.0580 to 0.1420 (measured at `aac936f80`). That is better,
and still below the 0.25 of an equal seat.

What that change did not touch:

- **A spell that leaves no permanent still costs its seat 2** until its effect shows, and a
  spell on the stack counts for nothing.
- **27% of leaves were scored with a spell still on the stack** (1,076 of 4,000, measured at
  `acaf4d4fa` under the plain leaf): the card is gone from hand and nothing has been gained
  yet. `leaf_settle` lets the base policy answer on until the stack is empty, or until the
  turn ends, before the leaf is read. It is built and off, and was not part of the change.

These are cheaper than any new signal, so they come first.

## 3. The plan: a ladder, one rung at a time

![Eight stages in order; each is screened offline, confirmed in paired games, then flipped by the rule or rolled back.](img/25-ladder.svg)

Each stage is small, has one switch, and ends with a measurement that either moves the
default or takes the stage out again.

<details>
<summary>Full numbers: the ladder, 8 stages</summary>

| Stage | Built | Data in or out | Tuned by | Exit | Rolled back by |
|---|---|---|---|---|---|
| a. Same leaf as signals | five named signals, a weight row, the same normaliser | none | nothing | every leaf equal bit for bit; cost per leaf within noise | not merging it |
| b. Offline screen | a tool that scores a leaf against who won | out: positions and outcomes, replayed from seeds | nothing | the screen runs in minutes and repeats byte for byte | none needed: report only |
| c. Card counting | a stack term; weight rows as arms | in: the screen's positions | the screen picks two rows of five | a row that beats the default head to head by the rule | the default row stays |
| d. Settled leaves | nothing new: `leaf_settle` | in: the screen's positions | nothing | mid-stack leaves at zero, and the rule met | the key back to `none` |
| e. Statistics | the paired harness states what it can detect and can stop early | none | nothing | the same run reported both ways | none needed |
| f. Signals, one at a time | clocks, own position, even belief, threat | in: the screen's positions | a weight search on the screen | better on the screen, then the rule met | its weight back to 0 |
| g. Learned mixer | a small fitted combiner over the signals | in: a labelled set built by the screen, split by seed | a fit; held-out seeds never used to choose | held-out loss falls with the training loss; the rule met | the fixed mixer |
| h. A net | a model as one signal | in: the same set, larger | training | as g, after the hold on net work lifts | the mix without it |

</details>

- **Data.** A game is a pure function of its decks, seed and policies, so a position is
  rebuilt by playing its game again; no position log is kept. Position sets, playouts and
  trained weights are written under `target/` or outside the tree, never committed. The
  repository holds the tools and the generated panel of section 5.
- **Rollout.** Every stage sits behind a run-file key or an arm name first. A default
  moves in its own one-line change, only by the measured rule of section 4.
- **Rollback.** Every stage is a value of a key, so taking it out is setting the key back.
  A stage that fails its exit stays in the tree as an arm, off.

## 4. Measuring: a screen, then a gate

![At the 50 seeds the rule asks for, a candidate needs to win about 0.29 to 0.32 of its games for an even chance of clearing 0.25; a smaller gain needs more seeds or a test that stops when it is sure.](img/25-stats.svg)

Paired games are the only measure of a leaf today, and they are expensive and blunt. Two
layers replace one.

**The screen is offline and takes minutes.** Replay games from their seeds, stop at sampled
positions, and score each candidate leaf against what happened.

| Measure | What it asks | How |
|---|---|---|
| Calibration | are the shares right about who wins | Brier score and log loss of the share vector against the winner; equal shares score 0.75 and ln 4 |
| Discrimination | are sibling edges ranked the way their outcomes are | for each candidate at a searched point, the leaf's value against the mean result of games played out from that edge: top-1 agreement, regret, rank correlation |

Calibration says whether a share means anything. Discrimination is what the tree needs: a
leaf can be well calibrated on average and still rank a land drop below a pass. The set of
positions with outcomes is also what a learned part will be fitted and tested on.

**The gate is paired games, and it should say what it can detect.** The harness already
groups games by seed: a block is one seed, the mean of the candidate's four games on the
same deal, and the interval is the mean plus or minus 1.96 standard errors over the blocks.
Reported runs give the spread of a block: 0.26 for the hand-weight run (0.2958, interval
0.1333 to 0.4583, ten seeds, `85481eb33a`), 0.14 for a ten-seed run of two policies
(0.2250, interval 0.1370 to 0.3130, `7d3dc69f2`), and 0.15 and 0.18 for the two fifty-seed
runs against the default bot quoted in section 2 (`aac936f80`). From the widest and the
narrowest:

- **At 50 seeds, a candidate must win 0.29 to 0.32** for an even chance that its lower
  bound clears 0.25, and about 0.31 to 0.35 to clear it four times in five.
- **A gain of 0.05 needs roughly 60 to 220 seeds** to be found four times in five,
  depending on the spread.
- **With ten blocks, 1.96 is too small.** The factor for ten blocks is 2.26; the interval
  on a forty-game run is wider than it prints.

Four changes are proposed, and none of them is in force:

- **State the minimum effect.** A run names the smallest gain it is built to find; 0.05 of
  win share is the proposal.
- **Stop when sure.** After each seed, compare "no gain" with "the minimum gain" by a
  sequential likelihood ratio, and stop at 5% error either way, as engine testing in chess
  does. A clear gain or a clear loss ends early; a marginal one runs to a cap.
- **Count the arms.** Fifteen signals, four mixers and their settings are many comparisons,
  and some will pass by luck. The screen cuts a stage to at most three arms; the bound
  tightens with the number tried; and a flip is confirmed on seeds never used to choose.
- **Use the right factor** for the number of blocks.

The rule a default moves by today is the owner's: at least 50 seeds, the lower bound above
0.25 head to head with the default, and no worse against the default bot. It stands until it
is changed, and every stage reports against it as written.

## 5. Converging or diverging

![The panel a stage is read from: five measures, one point per stage, each with its good direction. It is generated from runs and holds no number until one is made.](img/25-panel.svg)

The same five measures are taken at every stage and drawn as a trend, so a reader sees at a
glance whether a, then b, then c is going anywhere.

| Measure | Converging | Diverging |
|---|---|---|
| Calibration: loss against the winner | falls by more than its noise band | rises |
| Discrimination: sibling ranking | agreement up, regret down | the leaf's best edge is the worse one more often |
| Win share and place, against the default bot and against the last champion | head to head above the band | head to head below the band |
| Edge spread, as a share of the pot | widens: the leaf tells siblings apart | narrows towards 1% |
| Mid-stack leaves | falls to zero at stage d and stays | returns |

A learned stage adds its training loss and its loss on held-out seeds. Converging is both
falling together; the gap between them widening while the held-out loss stops falling is
overfitting.

- **A stage converges** when its screen measures move the right way beyond their band and
  its head to head against the previous champion is positive. It becomes the champion.
- **A stage is flat** when nothing leaves the band. It stays as an arm, off, and the next
  stage starts from the same champion.
- **A stage diverges** when calibration worsens, or the held-out gap widens, or the head to
  head falls below the band. Stop, set its key back, and split the stage in two to find
  which half did it. Nothing is built on top of a diverging stage.

The panel is a generated page: a report job plays the current stage, a tool turns its
output into tiles and trends when the site is built, and a page with no run says so. No
number on it is typed by hand. The tool, the job and the page are not built.

## 6. What goes in: signals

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

The ones that carry the design, each defined once:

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
- **Tempo** is mana used out of mana available over the last turns, and land drops made.
  **Card advantage** is cards seen less cards spent. **Win proximity** is how many pieces
  of a known game-winning set a seat has in play or within reach; it needs a table of such
  sets per archetype, which does not exist.
- **Interaction held.** How many answers a seat could cast with the mana it has open. The
  printed card facts on main already say whether a card counters, removes or pumps; what
  is missing is the chance that the seat holds one, which is the belief.
- **Politics.** With three opponents, who is ahead matters as much as how far. A seat that
  leads draws attacks; a seat that was attacked attacks back. The first version is a rule
  over the other signals and the attack history.
- **Four-way standing is optional.** Today's softmax scores each seat against the best
  seat. Judging one position against three others is hard to get right, so the comparison
  is its own switch, measured on and off (section 8).

## 7. Belief: what an opponent could hold and could draw

<figure class="strip"><ol>
<li><b>Card encoding</b><span>what a card is</span></li>
<li class="off"><b>Archetype</b><span>what each deck is doing</span></li>
<li class="off"><b>Belief</b><span>could hold, could draw</span></li>
<li class="off"><b>Marginal</b><span>a chance per card; signals read it</span></li>
<li class="off"><b>Sampled</b><span>one whole deal; search worlds read it</span></li>
</ol><figcaption>A belief turns what has been shown into chances for what has not; printed card facts are on main (solid), the rest is designed (dashed).</figcaption></figure>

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
  into. Planned, in two forms: a marginal chance per card, and a sampled whole deal.

**The even case needs no model, and its chances are not independent.** A seat holding h
cards out of N hidden ones holds a given single unseen card with chance h over N. But the
hand holds exactly h cards, so the chances for two cards are tied together. The chance of
holding at least one of k named cards is one minus the chance that all h cards come from
the other N minus k, and never a product of single-card chances. Signals that ask about a
set, as "interaction held" does, use that count.

**Evidence is a separate arm.** Raising instants because mana was held up, or lowering lands
after a turn with no land drop, is a model of how an opponent plays. It can be wrong and it
can be bluffed. The even belief is one arm and each kind of evidence is another, measured
against it like any other stage.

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

## 8. Mixing

<figure class="strip"><ol>
<li><b>Signals</b><span>per seat, seat on seat, per option</span></li>
<li class="hi"><b>Mixer</b><span>one score per seat and per option</span></li>
<li class="hi"><b>Normaliser</b><span>scores to shares</span></li>
<li><b>Value and prior</b><span>what the tree backs up</span></li>
</ol><figcaption>Mixing is two small stages after the signals: a mixer that weighs them, and a normaliser that decides whether a seat is judged against the others or by itself.</figcaption></figure>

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
- **`shares` makes the game zero-sum, and Commander is not played that way.** When the
  four must add to the pot, whatever hurts the leader helps every other seat equally, so a
  seat that cannot win is indifferent about who does. `own` lets a seat prefer its own
  survival to another's loss. That bears on kingmaking and on the politics signal, which
  is why both normalisers are arms and neither is assumed.
- **Option scores become a prior** by largest-remainder apportionment to the fixed total.
- **One small net is one component.** A learned value is a signal; a learned combiner is a
  mixer; a learned belief is a belief. None of them is the whole evaluator, and each can
  be swapped while the others stay.

A single network trained end to end could learn all of these at once, a belief included.
This page is the hand-built version of that, part by part, so that each part can be read,
tested and blamed. The learned mixer is the bridge between the two: the same signals, with
the weights fitted.

Inside a search every stage keeps the rules of [page 24](24-one-interface-for-nets.md#4-the-rules-a-model-keeps-inside-a-search):
integer outputs, no allocation, the same bits alone or in a batch. Float components are for
labelled research rows only.

## 9. Declaring a mix

A run file would name the parts, so a mix changes without a rebuild:

```toml
[seat.search]
leaf = "mix"
leaf_settle = "stack"

[seat.eval]
belief = "even"                     # even | weighted:<name>
signals = ["life", "hand", "permanents", "commander-clock"]
mixer = "fixed"                     # fixed | phase | archetype | net:<file>
weights = [1, 2, 1, -2]
normalise = "shares"                # shares | own
```

`leaf_settle` is built. The `[seat.eval]` keys and `leaf = "mix"` are proposed: the run-file
reader refuses them today, as it refuses every key it does not build
([run files](../../runs/README.md)). A row's seat label would carry each component's name
and hash, so a resumed run never mixes rows of two mixes.

The paired harness compares two search settings today, here a settled leaf against the
default, with the candidate in each seat in turn on the same deal:

```sh
cargo run --release -p gx-run --bin pair -- \
  --candidate search-tree-100-settle --field search-tree-100 --seeds 1..50 --commit SHA
```

## 10. Two other designs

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

## 11. What is on main and what is planned

| Part | State |
|---|---|
| The leaf's four terms, softmax and pot, with the played leaf as the default; `leaf_settle`, off | on main |
| Printed card facts, known masks, the even redeal, the hidden-card test; the paired harness with leaf variants as arms | on main |
| Stages a to e of the ladder; the panel | briefed, not built |
| Evaluator interface | an empty module; a [roadmap](../roadmap.md) row |
| Signals as named parts, mixers, normalisers, belief, archetype, `[seat.eval]` keys | designed here |

The order is the ladder's: the same leaf as signals, the screen, card counting, settled
leaves, the statistics, and only then a new signal, one at a time: clocks, own position,
the even belief with interaction held, threat. Learned parts follow. Net work stays held
until four real decks play whole games.

## Open questions

- **The rule a default moves by.** Whether to add a minimum effect, a sequential test and a
  confirmation run to the 50-seed rule (section 4). It is the owner's rule and is not
  changed here.
- **Where archetype labels come from.** Clusters of deck lists by shared cards need no
  naming and no upkeep; named archetypes read better and go stale. Proposed: clusters
  first, names as labels on top where they help a reader.
- **Marginal or sampled belief first.** Proposed: marginal. It is exact arithmetic in the
  even case, it adds no noise to a leaf, and it can be scored offline against the hands
  that were really held.
- **`shares` or `own`.** Not decided here: both are built as arms and the paired harness
  says.
- **What a spell that leaves no permanent is worth** before its effect shows. The stack
  term of stage c is the first answer; the screen says whether it is enough.

<details>
<summary>Where it lives</summary>

- The leaf, its weights, softmax and pot: `crates/gx-search/src/sim/leaf.rs`; where the
  tree asks for it and settles first: `crates/gx-search/src/tree/select/leaf.rs`.
- Candidate order, widening and `leaf_settle`: `crates/gx-search/src/sim.rs`.
- The redeal and its seeds: `crates/gx-search/src/determinise.rs`.
- Printed card facts: `crates/gx-encode/src/facts.rs`; the seat view: `crates/gx-encode/src/view.rs`.
- The default bot's attack and block arithmetic: `crates/gx-policy/src/hbot/attack.rs`, `hbot/block.rs`.
- Decision and evaluation records (summaries, not positions): `crates/gx-policy/src/obs/records.rs`;
  the net model trait (since renamed `Model`): `crates/gx-infer/src/model.rs`.
- The paired harness, its arm names and its intervals: `crates/gx-search/examples/pair/`
  (`search_arm.rs`, `stats.rs`); results so far: `docs/reports/policy-ab.md`.

</details>
