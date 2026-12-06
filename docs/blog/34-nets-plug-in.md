# Nets that plug in: the interface, what goes in, and how it is mixed

[One interface for many nets](24-one-interface-for-nets.md) set out a contract: an encoder
turns one seat's view into rows of integers, and a model turns the rows into scores.
[What a position is worth](25-belief-signals-mixing.md) set out how the search's leaf is built
from named signals, a mixer and a normaliser. This page shows what is built on both: the
interface from the engine's state to the search, the signals that go in, how a position is
written as rows and as a training sample, and how the signals are mixed and normalised into a
leaf value, with one real observation and one real leaf worked through by hand.

![From the engine's state to the search: the seat's view, the rows/2 encoder, the mlp/1 model, and its value and policy entering the search. The dashed box, the net as the tree's prior, is planned.](img/34-interface.svg)

The coloured stripe on each box names the crate that owns it. Solid boxes are built, the net
as a leaf signal included (N1); the dashed one, the net as the tree's prior (N2), was planned
when the figure was drawn and is now built.

<div class="stats cols3"><a class="stat" href="#3-how-a-position-is-written"><span class="stat-q">A training sample</span><span class="stat-v">3,242 bytes</span><span class="stat-u">93% of it object rows; 55 bytes under zstd</span><span class="stat-c">measured at e4fbbc904</span></a><a class="stat" href="#5-what-it-costs"><span class="stat-q">A value leaf's kernels, AVX-512 against scalar</span><span class="stat-v">39x</span><span class="stat-u">3,075 cycles against 120,875; the same bits</span><span class="stat-c">measured at a64f6aaaa</span></a><a class="stat" href="#5-what-it-costs"><span class="stat-q">A whole mlp/1 leaf at AVX-512</span><span class="stat-v">about 52 k</span><span class="stat-u">instructions, front end included</span><span class="stat-c">measured on side/nets</span></a><a class="stat" href="#2-what-goes-in"><span class="stat-q">The mana signal at weight 3</span><span class="stat-v">+0.075</span><span class="stat-u">win share on 200 fresh seeds, paired (+0.040 to +0.110)</span><span class="stat-c">measured at 9cae8f394 and on side/nets</span></a><a class="stat" href="#4-how-the-signals-are-mixed-and-normalised"><span class="stat-q">The worked leaf against the search's own</span><span class="stat-v">560 of 560</span><span class="stat-u">candidate values remixed by hand, bit for bit</span><span class="stat-c">measured at e4fbbc904</span></a><a class="stat" href="#6-what-is-built-and-what-is-next"><span class="stat-q">Trained nets measured in play</span><span class="stat-v">0</span><span class="stat-u">a first fit on 17,928 samples; the strength run is going</span><span class="stat-c">side/nets feb22541b</span></a></div>

Read from gaussian's net branch `side/nets` at
[`feb22541b`](https://github.com/mtg-by-numbers/gaussian/tree/feb22541bfaa703f701c416f03cdf66e8eb7b0df)
(2026-12-06), which sits on main and holds the mana signal (#3000). The net track is built on
that branch and lands on main only when the owner says it is ready. It is native Rust end to
end: the kernels, the trainer and the tools; there is no Python in it. The real observation
and the real leaf below come from one run at `e4fbbc904`, two chunks earlier, whose encoder,
search and evaluator are the same: `pair --candidate search-tree-25
--field hbot --seeds 1..10 --record --train-record`, 40 games, then `regret --signals true` over
its game record. A number tagged with another commit was measured there.

## 1. The interface, end to end

**Engine state to seat view.** The search plays inside one world, a guess at the hidden cards.
Everything a net or a signal reads goes through the answering seat's `SeatView`
(`gx-encode`): a card the seat does not know reads as card 0, so a dealt guess is never read
as known. The encoder kit proves it for any encoder: it permutes every card the seat cannot
see and demands the same bytes.

**Seat view to rows.** `rows/2` (`gx-encode`) writes the view as five blocks of `i32` cells:
one game row, a row per seat, a row per listed object, a row per stack target and a row per
legal option (section 3). Its schema has a name and a hash over every block's shape and
column names.

**Rows to scores.** A model implements `gx_infer::Model`:

```text
pub trait Model {
    fn info(&self) -> &ModelInfo;
    fn eval(&self, x: &Obs<'_>, want: Heads, s: &mut Scratch, out: &mut Out<'_>)
        -> Result<(), EvalError>;
    fn eval_batch(&self, xs: &[Obs<'_>], want: Heads, s: &mut Scratch, outs: &mut [Out<'_>])
        -> Result<(), EvalError>;   // default: eval each
}
```

A model is `&self` with scratch the caller owns, so one loaded net serves every seat and
thread. `want` names the heads asked for. `mlp/1` (`gx-infer`, on `gx-simd`'s kernels) answers
two: `value`, a share of 65,536 per seat, and `policy`, a logit per option. The model kit
(`gx_infer::kit::check`) proves the contract for any model: no allocation, a batch row equal to
its observation alone, the seat rows turned turning the outputs, and golden digests of fixed
observations.

**The net file pins the encoder.** A net is a `gxnet/2` file. One loader, `gx_infer::load`,
refuses each mismatch by name: the format, the encoder (unknown, another hash, a hidden-card
encoder), the vocabulary, the architecture and its major, the layer shapes, the front end
(`mlp/1`'s front end 1 reads `rows/2` at its pinned schema hash and nothing else), a head, a
float net where only exact ones are taken, and the digest of the bytes. `gx-train` writes these
files (section 6).

**Scores into the search.** The search's leaf is `gx_search::eval::Evaluator`: signals, a
mixer and a normaliser (sections 2 and 4). The net's value enters as one more signal,
`net:value`, at weight 0 unless a seat writes one; its policy becomes the tree's prior
(`prior = "net"`). Both are built: the first in N1, the second in N2, which reads the policy
where the world that creates a node stands, over the deciding seat's options, and turns the
candidates' logits into PUCT's prior with `softmax_q16` at Q16.

## 2. What goes in

![The signals a leaf is mixed from: what each counts, how it reads the view, and its weight in the default row.](img/34-signals.svg)

Every entry of `Signal::ALL` (`gx-search`'s `eval::signals`) is one number per seat, read
through the answering seat's view and written by seat relative to it: 0 is the answering seat,
then turn order. Each reads one way. `Read::Seat` reads a seat's public numbers (life, cards in
hand, commander damage). `Read::Board` sums the battlefield and stack objects into the seat that
controls them (permanents, power and toughness, spell cards on the stack). `Read::Printed` reads
the board and the card's printed data (mana sources). A read that asks for the world's store
does not compile, so no signal sees a hidden card.

The default row is the played leaf's: life 1, hand 2, permanents 3, stats 1, commander damage
-2, stack 0, mana 3. A signal registered after the first six is folded into the evaluator's hash
only when a seat lists it, so a seat that lists only those six keeps the hash it had before.

**Mana (C38a, #3000).** A mana source is a land after layer 4, or a face-up permanent with a
mana ability printed on its card, counted tapped or not, one each, at most 10 a seat. Counting
only untapped sources would score tapping to cast as a loss, the fault the material-only leaf
already had. It is on main as the evaluator's `mana` signal and the played leaf's `leaf_mana` key, both at
weight 3 by default since #3045.

![Lands on curve rise and land skips fall as the mana term's weight grows.](img/34-landskip.svg)

The term exists because the search skipped land drops: on seeds 1 to 20 it played no land on
9% of the turns it could, where the default bot and the heuristic seat skip none. A land's mana
is worth nothing to a material-only leaf until it is spent, and spending it on anything but a
permanent reads as a loss. With the term the skips fall from 6.44% to 1.05% at weight 3 and
every curve difference has its interval above zero.

![Win share of the search with the mana term, as a paired difference from the same search without it.](img/34-mana-win.svg)

On seeds 1 to 100 neither weight clears zero. On fresh seeds it wins +0.088 at weight 3, and a
confirmation on 100 more fresh seeds gives +0.063 (+0.013 to +0.113). The owner agreed
`leaf_mana = 3` as the default once that confirmation held, and it is the default since #3045.
It costs searches: 23% more in 400 games, since there are more casts and activations to decide.

**The net's value (N1).** A seat names a net (`net = PATH`) and lists a head as
`"net:value"` in `signals`. Each listed head takes one of four net slots, after the registered
signals, at weight 0 unless written; no default lists one. At a leaf the net encodes the same
view through the encoder its file pins and writes its head per relative seat, so it reads
exactly what the hand-written signals read. A view that does not encode, or a head the model
refuses, reads 0 for every seat, so it favours none.

Listed at weight 0 beside the seven default
signals, the seeded test net gives the default search's outcome at every test root while it runs
at every leaf; weighed 64 it moves the search's outcome, the same at every SIMD level. With that
test net a leaf costs about 108 k more instructions at AVX2 and 535 k scalar (measured at
`7a5895dbf`, N1's commit before it was rebased onto the branch).

## 3. How a position is written

![rows/2's five blocks and every column, coloured by what the cell holds.](img/34-rows2.svg)

`rows/2` is `rows/1`'s columns, block by block, then what `rows/1` left out: colours, 48
keyword bits, and the public relations, each written twice. As a row reference, so an
attention or graph model can follow it: what an attacker attacks, the first attacker a blocker
blocks, what an option blocks, and the `targets` edge block, one row per target of a stack
object. And as a count on the row it points at, so a pooled model sees it without following
anything: attackers on a seat, blockers on an attacker, stack targets naming a seat or an
object. Every seat column (`active`, `priority`, `seat`, `zone_seat`, `owner`, `controller`) is
a reference to a seat row, not a number (S1b); 4,032 kit snapshots stayed cell-identical through
that change (measured at `608781947`, on the branch as `9412e5662`). Encoding costs 16% more than
`rows/1`: 21,922 instructions against 18,901, measured at `f450dd3dc`, the chunk before its rebase
onto the branch (`1346a3035` to `e593494f1`).

The blocks are bounded: 1 game row, 8 seat rows, 512 object rows, 640 target rows (the widest
layout's whole targets pool, so it never overflows) and 1,024 option rows. Over 17,928 recorded
decisions a sample averages 4.0 seat rows, 95.9 object rows, 0.1 target rows and 6.6 options.

![One observation from a recorded game: the game row, four seat rows, 30 object rows by zone, one targets edge, and four options with the search's visits and Q.](img/34-observation.svg)

This is one decision as `gxtrain/1` stored it: seed 9, turn 8, the search seat choosing a seat
for a spell on the stack. The spell (object row 14) targets a land (row 7) through the edge
block, and the land's `targeted` cell counts it. The search gave the four options 5, 9, 3 and 5
visits and chose the one with 9; another had the higher Q, by 74 of 65,536.

![The 20 features of each seat row, as mlp/1's front end computes them from the cells.](img/34-front-end.svg)

**From cells to int8.** A net never reads an `i32` cell directly. `mlp/1`'s front end
(`gx-infer`'s `mlp::front`, the one code both inference and the trainer call) turns each row
into `u7` features, 0 to 127, each a fixed rule over one row: a flag reads 127, a count is
scaled by a fixed factor and clamped. A seat row gives 20 features, an object row 48, the game
row 8 and an option row 16. The card number is never a feature, since it changes with the
decks; nor are the counter kinds, the high keyword bits, or an option's ability, face, mode and
topic. Past the front end every activation is a `u8` in 0..127, every weight an `i8`, every sum
an `i32`, and `requant` brings a layer's sums back to 0..127 with a multiplier and a shift
stored in the net. In training, a layer's weights share one scale chosen from the weights
alone, so the same float weights round to the same file on any machine.

![A gxtrain/1 sample's fields in order, and where its bytes go.](img/34-gxtrain.svg)

**The training record.** `pair --train-record DIR` writes one `gxtrain/1` file beside the run's
`gxgame/1` game record. The header holds the identity once: commit, card release, the recorded
seat's settings label, the digest of the paired game record, the encoder's name and schema
hash, and each block's width and bound. A sample is one searched decision: the deciding seat's
own rows, its option rows, each root candidate's option, visits, prior and Q, the choice and
the root value per seat. A game's frame ends with each seat's place, result share (the value
target) and the turn it left. Cells are zigzag varints, so a flag, a count or a row reference
takes one byte, and only counted rows are written. Seeds 1 to 10 give 17,928 samples, 58.1 MB:
3,242 bytes a sample, of which object rows are 3,022. `zstd -3` takes it to 55 bytes a sample;
a dense layout for training is a cache, never this file.

## 4. How the signals are mixed and normalised

The evaluator reads `x[signal][seat]`, mixes it into a score per seat and normalises the
scores into a value per seat:

- **Mixer, `fixed`**: `score[s] = sum over k of w[k] * x[k][s]`, integers, one weight per
  signal (an unlisted signal is 0).
- **Normaliser, `shares`** (`sim::leaf::shares`): an integer base-2 softmax at temperature 16
  over the seats still in. For each such seat, `d` is the best score less its own, and its
  weight is `TABLE[d mod 16] >> (d div 16)`, where `TABLE[r]` is `65,536 * 2^(-r / 16)` rounded:
  half the weight every 16 points, and 0 once `d` reaches 256. Its value is
  `floor(65,536 * weight / sum of weights)`; a seat that left gets 0. The floors can leave the
  values a unit or two short of 65,536 (the worked leaf below sums to 65,534).
- **A finished game is a rule, not a signal**: the pot is split among the winners (CR 104.2a),
  among the seats still in on a draw (CR 104.4a), and a seat that left scores nothing (CR
  800.4a). No weight changes it.

![One real leaf mixed by hand: each candidate's signals per seat, the scores under the default row and with mana at 3, and the shares of 65,536.](img/34-mix.svg)

The worked leaf is one point of the regret judge over the run above (`gx-run`'s
`judge::signals`): each candidate is applied to a copy of the position, the default bot answers
until the stack is empty, and every signal is read through the answering seat's view and written
per absolute seat. Remixing all 560 judged candidates of the run under the default row by hand
gives the evaluator's own value bit for bit. Under the default row the cast leads; with mana at
3 the land leads. Every seat holds one source, so the term adds 3 to each score and moves no
share, except where the land makes it two. The score difference of one point between the
candidates costs a seat about 4.2% of its weight at temperature 16.

![mlp/1: the board stage, then the same seat layer, context, trunk and value layer for every seat, and the policy path for each option.](img/34-mlp.svg)

**The net's own value path.** `mlp/1` embeds each listed object (48 features to 32) and sums
the embeddings into 27 pools, one for each controller (8 seats or none) and place (battlefield,
hand, anywhere else). Each seat row's input is 224 values: its 20 features, 4 zeros, its own
three pools, the game's 8 features and the three board pools. One set of weights runs every
seat row: the seat layer (224 to 64), a context summed over the seat rows, the trunk (its own
64 and the context's 64, 128 to 64) and the value layer (64 to one logit). The logits go
through `softmax_q16`, an exact integer softmax whose shares are rounded by largest remainder
so they sum to 65,536. Turning the seat rows turns the outputs: the kit checks it. The policy
path reads each option row's 16 features, the embeddings of the objects it names (subject,
target, attacker) and the trunk outputs of the seat it names and of the viewer: 240 values, to
64, to one logit.

**How the net joins the mixer.** The net's value per seat, already a share of 65,536, becomes
`x[net:value][seat]`, one more row of the same table. The mixer adds it at its weight, and the
`shares` normaliser runs once over the sum. Its unit is a share, not a count, so a weight that
balances it against life and cards is far smaller than the hand-written ones; that weight is
fitted, not chosen (the regret judge's per-candidate signals are the rows it is fitted to).

So a net slot's weight has its own unit, material points per whole pot: the slots' `w * share`
sums are divided by 65,536 and rounded down before they join the hand-written score
(`eval::NET_UNIT`, integers throughout, weight 0 adding nothing). Without it the smallest weight,
1, made a 10% share gap worth 6,554 points, 410 temperatures, so every net arm's leaf was a hard
argmax over the net's favourite seat; in the first measurement (M1) weights 1, 2 and
16 were the same leaf in effect. In the new unit weight 64 makes that gap about 6.4 points, the spread life and
permanents show between seats, and a weight row can sweep from 1 to 999 in steps a mixer can
feel. A per-slot scale key was the other choice; one fixed unit keeps a weight row one row of
integers, as the hand-written weights are, and the hash and the label need nothing new. A
net alone is `signals = ["net:value"]`; a net beside the hand-written signals is the same
mixer with one more entry.

## 5. What it costs

![Cycles a call for gx-simd's kernels at three levels, on a log scale, and the whole mlp/1 leaf in instructions.](img/34-kernels.svg)

`gx-simd` has three levels: a scalar specification, AVX2 and AVX-512 VNNI, chosen once a
process. Every level gives the scalar level's bits: activations are at most 127, so AVX2's
16-bit step never saturates; the loader bounds every bias, so no `i32` sum overflows; and
integer addition without overflow is associative, so any lane split gives the one sum. A value
leaf's kernels take 120,875 cycles scalar, 5,133 at AVX2 and 3,075 at AVX-512. On batched
shapes AVX-512 sustains 104 to 121 multiply-adds a cycle against a measured peak of 128, and
AVX2 85 to 93% of its 32. The box was loaded throughout, so cycle counts are firm and times
vary about 15% (measured at `a64f6aaaa`).

The whole `mlp/1` leaf, front end included, is 441 k instructions scalar, 69 k at AVX2 and
about 52 k at AVX-512. The front end dominates: the kernels of a value leaf are about 7 k of the
52 k. That is about five times the evaluator's own leaf, 9,570 instructions (arithmetic over
two measurements, not a measured search). The leaf was measured at `cf78749b0`, the NS3 chunk
before its rebase onto the branch as `5a5889ce3` with its code unchanged; the evaluator's 9,570 is
C21's Callgrind run (#2725).

## 6. What is built, and what is next

All on `side/nets`; every chunk kept to one pull request's size, every default byte-identical.

<details>
<summary>Full list: the chunks on the branch and what each proved, 12 rows</summary>

| Chunk | What | Measured |
|---|---|---|
| NS1r, NS1k, T1 | `Model`, `gxnet/2`, the one loader, the model kit; `gxnet` and `gxgame` commands | each refusal by name |
| G1, G2 | `gxgame/1` and `pair --record`; the behaviour census by replay | replay equals live |
| S1, S1b, rows2 | a row column names the block it points into; seat columns as seat rows; `rows/2` | 4,032 snapshots identical; +16% to encode |
| NS2 | `gx-simd`: scalar, AVX2 and AVX-512 VNNI | 2,000-case property tests, 24 goldens |
| NS3 | `mlp/1`: front end, object layer and pools, trunk and heads | the kit on 32 real observations at every level |
| G5a, G5b | `gxtrain/1`; `pair --train-record` | 3,242 bytes a sample; a second run writes the same bytes |
| TR1a, TR1b | `f32` kernels in one order; `gx-train`'s layers, losses, SGD and Adam | the same weights at 1, 3 and 8 threads and every level |
| TR2 | quantisation-aware training; export with the integer model's goldens | the integer pass agrees with the loaded net on 66 of 66 policy picks, shares within 38.5 of 65,536 |
| TR3 | the corpus with its cache; `gx-train fit`: a split by game, a seeded shuffle, float then quantised epochs, export and a held-out report | the same weights cold and cached, at 1, 3 and 16 threads and every level |
| N1 | `net = PATH` and `"net:value"`: four net slots after the registered signals, weight 0 unless written | at weight 0 the default search's outcome; about 108 k instructions a leaf at AVX2 with the test net |
| N2 | `prior = "net"`: the policy head over the deciding seat's options as PUCT's prior, read where a node is created; value and prior from one `eval` where the searching seat decides | the default byte-identical; the same outcomes at every level; no allocation per node; about 134 k instructions an expanded node at AVX2 and 787 k scalar with the test net |
| W1 | `gx-train fit --init` (a float checkpoint `gxtw/1` written beside each export, or a `gxnet/2` file dequantised) and `--corpus DIR` repeated | the checkpoint round trips to the bit; a warm fit gives one digest at 1, 3 and 8 threads and every level |

</details>

**The first fit.** `gx-train fit` over the 17,928 samples of the run above (40 games, a tenth
held out by game, 8 epochs, the last 4 quantised) shows the outcome target overfits: training
value loss falls from 0.91 to 0.02 while held-out value loss rises from 0.92 to 2.27. The
blended target `mix:0.5`, half the game's result and half the search's root value, is the only
one whose held-out value loss falls, from 1.03 to 0.88. The exported nets load through the one
loader and pass the kit with their goldens; on 1,000 held-out observations the trainer's
integer pass picks the loaded net's policy choice every time (the float pass 954 times). These are 40 games; they say the corpus must grow,
not how strong a net is (measured at `e0488575b`).

Next: the first strength measurement, a trained value as a signal against today's leaf in paired
games, on a corpus of 2,000 search games (seeds 2001 to 2500) being recorded now. The net as the
tree's prior (N2) and the trainer's warm start (W1) are built; a net seat and a plug-in library
come after.

## 7. Open questions

1. What is the first value target: the game's result share, the search's root value, or a
   blend of the two?
2. Is the weight of `net:value` fitted by the regret judge, or measured arm by arm in paired
   games?
3. When does card identity move from printed facts to a vocabulary: at what deck-pool size?
4. Should the behaviour census block a default flip when a timing measure regresses past its
   band?
