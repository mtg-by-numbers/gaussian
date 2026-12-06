# What a position is worth: belief, signals and mixing

*Building a bot, part 6. Previously in this series: [What makes the search fast](17-search-knobs.md). Next: [One interface for many nets](24-one-interface-for-nets.md).*

A search that looks ahead has to stop somewhere and ask one question: how good is this
position, for each player? Our bot's answer was quietly telling the search that playing a land
made things worse, and the search believed it. This article shows what that answer got wrong,
the ladder of small measured steps that will replace it, and the design of a richer judgement
for four-player Commander, built from parts that can each be tested and blamed.

> **The short version**
>
> - The **leaf** is where a search stops looking ahead, and the score it gives that position
>   decides whether the search helps or hurts. Ours hurt: it charged a player for playing a land, so the search often
>   passed instead ([section 2](#2-todays-leaf-and-what-it-gets-wrong)).
> - Counting a permanent as worth more than the card it came from fixed the land and lifted
>   the bot's win share, but it still wins less often than an even player would.
> - Every further change is one rung of a ladder: one switch, screened offline in minutes,
>   confirmed in paired games, then kept or rolled back.
> - Paired games are blunt. At the 50 seeds the rule asks for, a change has to win about
>   three games in ten, not one in four, before it reliably shows ([section 4](#4-measuring-a-screen-then-a-gate)).
> - The richer judgement has four replaceable parts: a **belief** about hidden cards, named
>   **signals**, a **mixer** that weighs them, and a **normaliser** that turns scores into a
>   value per player.

![A value is built in stages: what the seat knows feeds a belief and a set of signals, and a mixer turns the signals into a share per seat and a share per option.](img/25-pipeline.svg)

The whole design on one page. Solid boxes exist on main in some form; dashed boxes are designs
that are not on main yet. For how the search itself works, read the [primer](13-search-primer.md)
first.

<div class="stats"><a class="stat" href="#2-todays-leaf-and-what-it-gets-wrong"><span class="stat-q">A land drop, plain leaf</span><span class="stat-v">-1</span><span class="stat-u">to its own seat; +1 under the played leaf, the default since 4dfa2de72</span><span class="stat-c">read in code at 822e0b664</span></a><a class="stat" href="#2-todays-leaf-and-what-it-gets-wrong"><span class="stat-q">Land drops the tree passed on</span><span class="stat-v">3,880</span><span class="stat-u">of 50,061 searches: the base policy played a land and the tree passed</span><span class="stat-c">measured at 6934a32a+filter, A/B report</span></a><a class="stat" href="#2-todays-leaf-and-what-it-gets-wrong"><span class="stat-q">Leaves scored mid-stack</span><span class="stat-v">27%</span><span class="stat-u">1,076 of 4,000 at 400 simulations</span><span class="stat-c">measured at acaf4d4fa, page 17</span></a><a class="stat" href="#4-measuring-a-screen-then-a-gate"><span class="stat-q">Win share needed at 50 seeds</span><span class="stat-v">0.29</span><span class="stat-u">to 0.32, for an even chance of clearing 0.25</span><span class="stat-c">from two reported intervals, section 4</span></a></div>

<details>
<summary>Engineering notes: what this page was read from</summary>

Read from gaussian commit
[`822e0b664`](https://github.com/mtg-by-numbers/gaussian/tree/822e0b664) (2026-12-05), with
gorge's public tree at `28d54c578e` and mtg-kernel at `15f551ce0a` read for section 10.
No game was played for this page: a number tagged with a commit is page 17's, the
[A/B report](../reports/policy-ab.md)'s or decision [D25](../hld/00-decisions.md)'s, and section 4's arithmetic says which intervals it
starts from. Sections 6 to 9 are a design; section 11 says which parts are on main.
[Page 17](17-search-knobs.md) ends with the leaf as the first suspect for why no search arm
beats the base policy yet; on main the leaf is four terms and fixed weights.

</details>

## 1. What the search needs back

Start from the other end: what does the search actually consume? The design is worked
backwards from that.

- **A value per seat.** A **seat** is one player's place at the table. The leaf hands back
  four integers, each a share of a fixed pot. The tree is **max-n**: every seat, at its own
  turn in the tree, picks what is best for itself. So each entry has to be that seat's own
  prospects, as far as the searching seat can tell.
- **A prior per option.** A **prior** is a share for each legal play, saying how promising it
  looks before any search. The search orders its candidates by it, weighs it when choosing
  which branch to explore, and uses it to decide which candidates a node opens first. A bot
  that does not search simply plays the top option.
- **A confidence, optional.** One number per evaluation. Nothing reads one today, and nothing
  should until a measurement says it helps.
- **A finished game is a rule, not an estimate.** The pot goes to the winners, and a draw
  splits it among the players still in. No signal touches that.

Three properties hold throughout: the arithmetic is integer, the result depends on what the
seats have and never on which seat number they sit in, and it uses only what the searching
seat may know.

**A value only matters where it differs.** All the branches below one decision share the same
past, and the tree compares them only relative to each other. A signal that reads the same on
every branch changes no choice. Today the spread between sibling branches is about 1% of the
pot (measured at `85481eb33a`, page 17), because life totals and hand sizes barely move inside
one short look-ahead. A useful signal is one that responds to what a single decision changes in
the next few dozen decisions: a card leaving a hand, mana spent or kept, a permanent arriving,
an attack declared, who was hit.

<details>
<summary>Engineering notes: the outputs</summary>

- The pot is 65,536. Max-n backs the whole value vector up the tree, and each node reads the
  entry of the seat that acts there.
- The prior is one share per candidate, adding to a fixed total. A search orders its six
  candidates by it and weighs it in the edge rule. It also drives widening (`prior_top_k`: a
  node starts with its first k candidates and admits the rest as its visits grow;
  [page 17](17-search-knobs.md#progressive-widening-built-off)). Today the order is the base
  policy's answer, then the edge keys.
- The decision record already has room for an evaluation's top two option scores and its
  values; nothing in the search reads a confidence.
- A finished game: the pot goes to the winners (CR 104.2a) and a draw splits it among the live
  seats (CR 104.4a). No signal or mixer touches that.
- "Compared only relative to each other": the tree rescales a node's values to their span
  before it compares them.

</details>

## 2. Today's leaf, and what it gets wrong

![The leaf is already four signals, fixed weights and one normaliser.](img/25-leaf-as-signals.svg)

Today's leaf is simple. Each seat gets a score: its life, plus two points per card in hand,
plus points for each of its permanents (a base value plus the creature's power and
toughness), minus two points per point of the largest commander damage it has taken. A
softmax across the four seats then turns the scores into shares of the pot. Until
2026-12-05 the base value of a permanent was 1; that version is the **plain** leaf, and every
number on page 17 was measured with it.

![Under the plain leaf, playing a land or casting a spell that leaves no permanent lowered the seat's own score; the played leaf, now the default, fixes the land and not the spell.](img/25-card-count.svg)

**The plain leaf charged a player for playing cards.** A card in hand was worth 2. The same
card as a land on the battlefield was worth 1, so playing a land cost a point. A spell that
leaves nothing behind, say a two-mana instant that destroys a creature, costs 2 the moment it
leaves the hand, and its effect has to earn that back before the search stops looking. The
search took the leaf at its word:

- **It passed instead of playing a land.** The **base policy** is the fast bot that answers
  every decision the search does not own. In about 3,900 of 50,000 searches it played a land and the tree passed; in another thousand it cast a spell and the tree passed
  (measured at `6934a32a+filter`, [A/B report](../reports/policy-ab.md)).
- **It won far less than an even player.** The tree won about 2% of its games against three
  default bots (measured at `4a4f0f51b`, page 17), where a player no better or worse than the
  field wins 25%. Since the seat is the base policy plus the search's overrides, a share that
  low means the overrides hurt: the leaf was steering the search the wrong way, not merely
  failing to help.
- **One weight moved it a long way.** With the hand weight set to 0, the same seat won about
  30% of forty games, though with a wide interval (measured at `85481eb33a`, not committed).

![Win share with intervals: the plain leaf's tree far below an even player's 0.25, the hand weight at 0 around 0.30, the played leaf at 0.16 against the default bot and 0.50 head to head against the plain leaf.](img/25-evidence.svg)

**The fix is now the default: the played leaf.** A permanent's base value is 3, one more than
the card in hand it came from, so a land drop gains a point. Head to head against three
players using the plain leaf, it won about half its games (measured at `008ebbf73`). Against
the default bot over 50 seeds it won 16% where the plain leaf won 10% (measured at
`aac936f80`). Better, and still below the 25% of an even player.

What that change left alone:

- **A spell that leaves no permanent still costs its seat 2** until its effect shows, and a
  spell waiting on the stack counts for nothing.
- **About a quarter of leaves are scored mid-spell.** Casting a spell gives its caster
  priority back with the spell still on the stack, so the search often stops right there: the
  card is gone from hand and nothing has been gained yet (27%, measured at `acaf4d4fa` under
  the plain leaf). A built switch, off by default, lets the base policy keep answering until
  the stack is empty before the leaf is read.

Both are cheaper to fix than any new signal, so they come first.

<details>
<summary>Engineering notes: the leaf, exactly</summary>

- The score: life, twice the cards in hand, each permanent at 3 plus power plus toughness,
  less twice the largest commander damage taken. An integer softmax at temperature 16 turns
  the four scores into shares. Under the plain leaf a permanent counted 1, not 3. A land drop
  is -1 to its own seat under the plain leaf, +1 under the played leaf, the default since
  `4dfa2de72` (read in code at `822e0b664`).
- Land drops passed on: 3,880 of 50,061 searches; spells passed on: 1,029 (measured at
  `6934a32a+filter`, [A/B report](../reports/policy-ab.md)).
- The tree at 100 simulations won 0.019 of 160 games (page 17, measured at `4a4f0f51b`),
  against 0.25 for an equal seat.
- Hand weight 0: 0.296 of forty games, interval 0.133 to 0.458 (measured at `85481eb33a`, not
  committed).
- The played leaf is decision [D25](../hld/00-decisions.md), a measured exception. Head to
  head against three seats of the plain leaf: 0.4967, interval 0.4302 to 0.5631 (measured at
  `008ebbf73`). Against the default bot over 50 seeds: 0.1600, interval 0.1100 to 0.2100; the
  plain leaf 0.1000, interval 0.0580 to 0.1420 (measured at `aac936f80`).
- Mid-stack leaves: 1,076 of 4,000 at 400 simulations (measured at `acaf4d4fa` under the
  plain leaf). The switch is `leaf_settle`: it lets the base policy answer on until the stack
  is empty, or until the turn ends. It is built and off, and was not part of the D25 change.
- The win-share figure plots exactly these numbers; the 0.019 run printed no interval.

</details>

## 3. The plan: a ladder, one rung at a time

![Eight stages in order; each is screened offline, confirmed in paired games, then flipped by the rule or rolled back.](img/25-ladder.svg)

The temptation is to design the perfect evaluation and switch it on. The plan is the
opposite: eight small stages, each with one switch, each ending in a measurement that either
moves the default or takes the stage out again.

- **a. Same leaf, as signals.** Rewrite today's leaf as five named signals and a weight row,
  bit for bit the same. No behaviour change; it only makes the next steps possible.
- **b. An offline screen.** A tool that scores a leaf against who actually won.
- **c. Card counting.** A term for spells on the stack, and weight rows tried as options.
- **d. Settled leaves.** Turn on the existing switch so no leaf is read mid-spell.
- **e. Statistics.** Make the paired-game harness say what it can detect, and stop early.
- **f. New signals, one at a time.** Clocks, own position, belief, threat.
- **g. A learned mixer.** A small fitted combiner over the signals.
- **h. A net.** A model as one more signal, once the hold on net work lifts.

Three rules keep it honest. **No position log:** a game is a pure function of its decks, seed
and policies, so any position is rebuilt by replaying its game. **One switch per stage:**
every stage is a setting first, and a default moves only by the measured rule of section 4.
**Rollback is a setting:** a stage that fails stays in the code as an option, off.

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

<details>
<summary>Engineering notes: data, rollout and rollback</summary>

- **Data.** Position sets, playouts and trained weights are written under `target/` or outside
  the tree, never committed. The repository holds the tools and the generated panel of
  section 5.
- **Rollout.** Every stage sits behind a run-file key or an arm name first. A default moves in
  its own one-line change, only by the measured rule of section 4.
- **Rollback.** Every stage is a value of a key, so taking it out is setting the key back. A
  stage that fails its exit stays in the tree as an arm, off.

</details>

## 4. Measuring: a screen, then a gate

Today the only way to judge a leaf is to play whole games, and that is both expensive and
blunt. The plan uses two layers instead.

**The screen is offline and takes minutes.** Replay games from their seeds, stop at sampled
positions, and score each candidate leaf against what really happened. It asks two questions:

| Measure | What it asks | How |
|---|---|---|
| Calibration | are the shares right about who wins | Brier score and log loss of the share vector against the winner; equal shares score 0.75 and ln 4 |
| Discrimination | are sibling edges ranked the way their outcomes are | for each candidate at a searched point, the leaf's value against the mean result of games played out from that edge: top-1 agreement, regret, rank correlation |

Calibration says whether a share means anything at all. Discrimination is what the tree really
needs: a leaf can be right about who wins on average and still rank a land drop below a pass.
The same set of positions, with outcomes, is what any learned part will later be trained and
tested on.

**The gate is paired games, and it should say what it can detect.** The harness already plays
the candidate in each seat in turn on the same deal, so luck of the deal cancels out. From the
spread of runs reported so far:

![At the 50 seeds the rule asks for, a candidate needs to win about 0.29 to 0.32 of its games for an even chance of clearing 0.25; a smaller gain needs more seeds or a test that stops when it is sure.](img/25-stats.svg)

- **At 50 seeds, a candidate must win about 0.29 to 0.32** for an even chance of showing it
  beats 0.25, and about 0.31 to 0.35 to show it four times in five.
- **A gain of 0.05 needs roughly 60 to 220 seeds** to be found four times in five.
- **With only ten seeds, the printed interval is too narrow:** a short run is less sure than
  it looks.

Four changes are proposed, and none of them is in force:

- **State the minimum effect.** A run names the smallest gain it is built to find; 0.05 of
  win share is the proposal.
- **Stop when sure.** After each seed, weigh "no gain" against "the minimum gain" and stop at
  5% error either way, as chess engine testing does. A clear gain or loss ends early; a
  marginal one runs to a cap.
- **Count the arms.** Fifteen signals, four mixers and their settings are many comparisons,
  and some will pass by luck. The screen cuts each stage to at most three arms, the bar rises
  with the number tried, and a winner is confirmed on seeds never used to choose it.
- **Use the right factor** for the number of seeds.

The rule a default moves by today is the owner's: at least 50 seeds, the lower bound above
0.25 head to head with the default, and no worse against the default bot. It stands until it
is changed, and every stage reports against it as written.

<details>
<summary>Engineering notes: where 0.29 to 0.32 comes from</summary>

- A block is one seed: the mean of the candidate's four games on the same deal. The interval
  is the mean plus or minus 1.96 standard errors over the blocks.
- The block spread s is read back from a reported interval as half-width times the square root
  of the number of blocks, over 1.96. Reported runs give 0.26 for the hand-weight run (0.2958,
  interval 0.1333 to 0.4583, ten seeds, `85481eb33a`), 0.14 for a ten-seed run of two policies
  (0.2250, interval 0.1370 to 0.3130, `7d3dc69f2`), and 0.15 and 0.18 for the two fifty-seed
  runs against the default bot quoted in section 2 (`aac936f80`).
- From the widest and the narrowest spread: an even chance of the lower bound clearing 0.25
  needs a mean of 0.25 + 1.96 s / sqrt(n); four times in five needs 0.25 + (1.96 + 0.84) s /
  sqrt(n). At n = 50 that is 0.289 to 0.323, and about 0.31 to 0.35. Seeds to find a gain of
  0.05 four times in five: n = ((1.96 + 0.84) s / 0.05)^2, about 60 to 220. The figure plots
  the first formula for both spreads (0.270 and 0.286 at 200 seeds).
- The t factor for ten blocks is 2.26, not 1.96; the interval on a forty-game run is wider
  than it prints.
- "Stop when sure" is a sequential likelihood ratio test between the two hypotheses.

</details>

## 5. Converging or diverging

![The panel a stage is read from: five measures, one point per stage, each with its good direction. It is generated from runs and holds no number until one is made.](img/25-panel.svg)

A ladder only helps if you can tell, at each rung, whether you are climbing. So the same five
measures are taken at every stage and drawn as trends, one point per stage:

| Measure | Converging | Diverging |
|---|---|---|
| Calibration: loss against the winner | falls by more than its noise band | rises |
| Discrimination: sibling ranking | agreement up, regret down | the leaf's best edge is the worse one more often |
| Win share and place, against the default bot and against the last champion | head to head above the band | head to head below the band |
| Edge spread, as a share of the pot | widens: the leaf tells siblings apart | narrows towards 1% |
| Mid-stack leaves | falls to zero at stage d and stays | returns |

A learned stage adds its training loss and its loss on held-out seeds. Both falling together
is good; the gap between them widening while the held-out loss stalls is **overfitting**, a
model learning its training games rather than the game.

- **A stage converges** when its screen measures move the right way beyond their noise and it
  beats the previous champion head to head. It becomes the new champion.
- **A stage is flat** when nothing leaves the noise. It stays as an option, off, and the next
  stage starts from the same champion.
- **A stage diverges** when calibration worsens, the held-out gap widens, or it loses head to
  head. Stop, switch it back off, and split it in two to find which half did it. Nothing is
  built on top of a diverging stage.

The panel is meant to be a generated page: a report job plays the current stage, and a tool
draws the tiles and trends when the site is built. No number on it is typed by hand. None of
the three, the tool, the job or the page, is built yet.

## 6. What goes in: signals

Now the design itself. A **signal** is one named measurement of a position. It comes in one
of three shapes:

| Shape | Size at four seats | Answers |
|---|---|---|
| per seat | 4 numbers | how well is this seat placed |
| seat on seat | 4 by 4 | what can this seat do to that one |
| per option | one per legal action | what is this play worth |

A signal is either a rule written by hand or a learned head, and each has a cost class, from
cheap counters to running a net. The four terms of today's leaf are simply the first four
signals. The ones that carry the design:

- **Own position.** A seat judged by itself: the mana it will have next turn, what its board
  does, how fast it sees cards, and its **outs**, the cards still in its library that would
  change the game. The searching seat knows its own list, so its outs are a count. This is the
  signal expected to carry most of the value.
- **Threat.** A seat-on-seat table: how much one player can hurt another before that player
  acts again, from creatures that can attack, evasion, and what might be held in hand. The
  default bot already does this arithmetic inside its attack and block rules; as a signal it
  serves the leaf, the choice of whom to attack, and blocks.
- **Clocks.** Turns until a player is dead, by each route the rules allow: combat damage, a
  commander's damage, poison, or an empty library. A single attack moves a clock where it
  barely moves a life total.
- **Tempo and card advantage.** Mana used out of mana available over the last turns, land
  drops made, and cards seen against cards spent.
- **Win proximity.** How many pieces of a known game-winning combination a player has in reach.
  It needs a table of such combinations per deck style, which does not exist yet.
- **Interaction held.** How many answers a player could cast right now, say a two-mana instant
  that counters a spell, with the mana they have open. The card facts already say what each
  card does; what is missing is the chance that the player holds one. That is the belief.
- **Politics.** With three opponents, who is ahead matters as much as by how much. A leader
  draws attacks; a player who was attacked attacks back. The first version is a rule over the
  other signals and the attack history.
- **Four-way standing is optional.** Today's softmax scores each seat against the best seat.
  Judging one position against three others is hard to get right, so that comparison is its
  own switch, measured on and off (section 8).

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

<details>
<summary>Engineering notes: cost classes and clock rules</summary>

- Cost classes: `seat` reads the seats' counters only, `board` makes one pass over the
  permanents with their derived numbers, `belief` reads the belief's tables, `model` runs a
  net.
- Clocks by route: combat damage against life, 21 from one commander (CR 903.10a), ten poison
  (CR 104.3d), an empty library (CR 104.3c).
- Interaction held: the printed card facts on main already say whether a card counters,
  removes or pumps.
- Win proximity needs a table of game-winning sets per archetype.

</details>

## 7. Belief: what an opponent could hold and could draw

<figure class="strip"><ol>
<li><b>Card encoding</b><span>what a card is</span></li>
<li class="off"><b>Archetype</b><span>what each deck is doing</span></li>
<li class="off"><b>Belief</b><span>could hold, could draw</span></li>
<li class="off"><b>Marginal</b><span>a chance per card; signals read it</span></li>
<li class="off"><b>Sampled</b><span>one whole deal; search worlds read it</span></li>
</ol><figcaption>A belief turns what has been shown into chances for what has not; printed card facts are on main (solid), the rest is designed (dashed).</figcaption></figure>

Today a seat knows exactly what the rules let it know, and no more: a card it has not seen is
just a count. When the search imagines a **world**, one full guess at the hidden cards, it
deals each opponent's unseen cards again, evenly, from that opponent's own cards. That is
equivalent to knowing every deck list and nothing about the order. As the
[primer](13-search-primer.md) says, under that redeal an opponent passing with mana open
changes nothing.

A **belief** is what makes it change something. It has three layers:

- **Card encoding:** what a card is, in a form every part can read. Today that is a table of
  printed facts per card: its cost, colours, types, and whether it counters, removes or
  pumps. Planned: a shared [card vocabulary](24-one-interface-for-nets.md#3-the-contract) so
  the table means the same everywhere, and a learned vector beside the printed facts.
- **Archetype:** what each opponent's deck is trying to do, inferred from what that opponent
  has shown: its commander, public from the first turn, its colours, the cards seen and the
  plays made. Planned.
- **The belief itself:** for each opponent, what it could hold now and what it could draw.
  Planned, in two forms: a chance per card, and a sampled whole hand.

**Even guessing has a subtlety.** If an opponent holds 7 cards out of 60 unseen, each single
card is in hand with chance 7 in 60. But the chances for two cards are tied together, because
the hand holds exactly 7. So "does this player hold at least one of these three answers?" is
one minus the chance that all seven come from the other cards, never a product of single-card
chances. Signals that ask about a set of cards use that count.

**Reading tells is a separate option.** Raising the odds of an instant because mana was held
up, or lowering the odds of lands after a turn with no land drop, is a model of how people
play. It can be wrong and it can be bluffed. The even belief is one option and each kind of
evidence is another, measured against it like any other stage.

**A sampled belief reweights a deal; it never refuses one.** A sampler in another engine threw
away deals that did not fit the evidence and starved late in games. Here a hand is drawn card
by card, by weight, so every draw yields a world.

**A leaf does not count the guess twice.** A world gives every opponent a concrete hand, but
the leaf is scored from the searching seat's view of that world, which still does not show
those hands. Signals read the per-card chances, the same in every world; the sampled hand only
decides how the world plays out.

<details>
<summary>Engineering notes: the belief's rules</summary>

- On main each hidden card carries a known mask, and the seat view lists a card it does not
  know as a count and nothing more. A search world redeals each opponent's hidden cards evenly
  from that opponent's own cards.
- Printed facts on main: mana value and coloured pips, types, and whether the effect counters,
  removes or pumps. Planned: the table keyed by the card vocabulary of page 24.
- The archetype is a small vector, and it conditions the belief.
- The even case: a seat holding h cards out of N hidden ones holds a given single unseen card
  with chance h over N. The chance of holding at least one of k named cards is one minus the
  chance that all h cards come from the other N minus k. The 7, 60 and three in the prose are
  an illustration.
- The starving sampler was gorge's: it rejected deals that did not fit the evidence (page 17).
  Here a deal is drawn card by card without replacement, by weight.
- The rules a belief keeps. It is a function of the seat's view and the public history, never
  of a hidden card. It is seeded from the same chain as the worlds, so a search is still a
  pure function of its root, seed and settings. Its arithmetic is integer. The test that
  already guards an encoder applies unchanged: shuffle the cards a seat cannot see, and the
  belief's output must not move.

</details>

## 8. Mixing: weighing the signals, then judging the table

<figure class="strip"><ol>
<li><b>Signals</b><span>per seat, seat on seat, per option</span></li>
<li class="hi"><b>Mixer</b><span>one score per seat and per option</span></li>
<li class="hi"><b>Normaliser</b><span>scores to shares</span></li>
<li><b>Value and prior</b><span>what the tree backs up</span></li>
</ol><figcaption>Mixing is two small stages after the signals: a mixer that weighs them, and a normaliser that decides whether a seat is judged against the others or by itself.</figcaption></figure>

Signals alone are just numbers. Two small stages turn them into what the search needs.

**The mixer weighs the signals.** Today's is a fixed list of weights; three more kinds are
designed, each measured against it:

| Mixer | Weights come from | Use |
|---|---|---|
| Fixed | a list of integers | today's leaf; the baseline every other mixer is measured against |
| Phase-gated | a table keyed by the stage of the game | mana early, board in the middle, clocks late |
| Per archetype | a table keyed by the seat's own archetype | a fast deck weighs clocks, a slow one cards and answers |
| Learned | a small net over the signals' outputs | trained on game results; one more component with a hash |

A seat-on-seat signal is boiled down before mixing: the threat against a seat is subtracted
from that seat's score. What a seat threatens does not raise its own score unless a weight
says so.

**The normaliser decides what a value means.** This is the most interesting choice in the
design, because Commander is not a two-player game.

![Two normalisers. Under shares, an 8-point hit on the leader lowers its share and raises every other seat's; under own, only the leader's entry moves.](img/25-normalisers.svg)

- **`shares`, today's normaliser,** is a softmax across the seats: the four values add up to
  the pot, and each is relative to the others.
- **`own`, designed,** passes each seat's score through one fixed curve by itself, so a value
  says how that seat stands and nothing about the others.

**`shares` makes the game zero-sum, and Commander is not played that way.** When the four must
add to the pot, anything that hurts the leader helps everyone else, so a player who cannot win
has no reason to care who does. `own` lets a player prefer its own survival to someone else's
loss. That matters for kingmaking and for the politics signal, which is why both normalisers
are options and neither is assumed.

**One small net is one part.** A learned value is a signal; a learned combiner is a mixer; a
learned belief is a belief. None of them is the whole evaluator, and each can be swapped while
the others stay. A single network trained end to end could learn all of this at once, belief
included. This design is the hand-built version, part by part, so each part can be read,
tested and blamed; the learned mixer is the bridge between the two.

<details>
<summary>Engineering notes: mixing</summary>

- The threat reduction is the largest entry of its column, or their sum.
- `own` values need not add to the pot. Max-n works with either normaliser, because a node
  reads only its own seat's entry and the tree rescales each node's values.
- Option scores become a prior by largest-remainder apportionment to the fixed total.
- Inside a search every stage keeps the rules of
  [page 24](24-one-interface-for-nets.md#4-the-rules-a-model-keeps-inside-a-search): integer
  outputs, no allocation, the same bits alone or in a batch. Float components are for labelled
  research rows only.
- The normaliser figure is an illustration, computed here: four scores 60, 48, 44 and 40, then
  52 after an 8-point hit on the leader, through the leaf's own integer softmax (base 2,
  temperature 16, pot 65,536). Shares go from 26,057, 15,493, 13,028, 10,955 to 20,854,
  17,536, 14,746, 12,399. The `own` bar heights are drawn by hand: no curve is chosen.

</details>

## 9. Declaring a mix

The whole mix is meant to be named in a run file, the plain-text settings a match is played
from, so a new combination needs no rebuild. The settle switch exists today; the rest of the
keys are proposed, and the run-file reader refuses them until they are built. A row's seat
label would carry each part's name and hash, so a resumed run never mixes rows of two mixes.

<details>
<summary>Engineering notes: the proposed keys and the harness</summary>

A run file would name the parts:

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
([run files](../../runs/README.md)).

The paired harness compares two search settings today, here a settled leaf against the
default, with the candidate in each seat in turn on the same deal:

```sh
cargo run --release -p gx-run --bin pair -- \
  --candidate search-tree-100-settle --field search-tree-100 --seeds 1..50 --commit SHA
```

</details>

## 10. Two other designs

We read two other engines' evaluators, and ported neither ([page 24](24-one-interface-for-nets.md)
has the detail and the licences). Both judge a position with one formula or one net. That fits
two players, where one number and its opposite say everything. At four players, with each
commander in view from the first turn, the judgement has parts that can be right or wrong
separately, so this design keeps them separate and measures each.

<details>
<summary>Engineering notes: the three designs side by side</summary>

| | mtg-kernel | gorge | this design |
|---|---|---|---|
| Input | state, object, edge and action arrays | a dense vector, a hashed bag, card and option rows | named signals over the view and a belief |
| Value | one number for the acting seat, two seats | a win probability; optionally one per seat plus no winner | a share per seat, four seats |
| Hidden cards | worlds redealt in search; the net sees known cards only | an even redeal; a closed-list variant draws a list from a belief | one belief that worlds and signals both read |
| Mixing | a fixed formula, or the net | a fixed formula, or the net | declared per run, one part at a time |

</details>

## 11. What is built and what is planned

| Part | State |
|---|---|
| The leaf's four terms, softmax and pot, with the played leaf as the default; `leaf_settle`, off | on main |
| Printed card facts, known masks, the even redeal, the hidden-card test; the paired harness with leaf variants as arms | on main |
| Stages a to e of the ladder; the panel | briefed, not built |
| Evaluator interface | an empty module; a [roadmap](../roadmap.md) row |
| Signals as named parts, mixers, normalisers, belief, archetype, `[seat.eval]` keys | designed here |

## What it means, and what's next

The search was never the main problem: the number it was chasing was. The first fix, counting
what a player has put on the battlefield, is in. The next ones are deliberately boring: the
same leaf as named signals, an offline screen, card counting, settled leaves, and honest
statistics. Only then come new signals, one at a time: clocks, own position, the even belief
with interaction held, and threat. Learned parts follow, and net work stays on hold until four
real decks play whole games.

Questions still open:

- **The rule a default moves by.** Whether to add a minimum effect, a sequential test and a
  confirmation run to the 50-seed rule (section 4). It is the owner's rule and is not changed
  here.
- **Where deck styles come from.** Clusters of deck lists by shared cards need no naming and no
  upkeep; named archetypes read better and go stale. Proposed: clusters first, names on top
  where they help a reader.
- **Per-card chances or sampled hands first.** Proposed: per-card chances. They are exact in
  the even case, add no noise to a leaf, and can be scored offline against the hands that were
  really held.
- **`shares` or `own`.** Not decided here: both are built as options and paired games decide.
- **What a spell that leaves no permanent is worth** before its effect shows. The stack term of
  stage c is the first answer; the screen says whether it is enough.

*Next in this series: [One interface for many nets](24-one-interface-for-nets.md), the contract
every learned part of this design plugs into.*

## Engineering notes

<details>
<summary>Engineering notes: where it lives</summary>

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
- The two new figures (`img/25-evidence.svg`, `img/25-normalisers.svg`) are drawn by a local
  script from the numbers quoted on this page; the other six are unchanged.

</details>
