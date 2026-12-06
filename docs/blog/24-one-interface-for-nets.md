*Building a bot*

# One interface for many nets

Could a neural net trained somewhere else, or one nobody has published, play on gaussian
without the engine learning anything about it? We read three learned players from two other
engines side by side to find out. The trained weights cannot come across, but the shape of
the nets can, and that shape is simple enough for one interface to hold all of them.

> **The short version**
>
> - Every learned player has the same three parts: an **encoder** that turns what one seat may know into numbers, a **model** that scores the options, and a **policy** or **search** that uses the scores.
> - No trained net could be carried over. The ones we read are tied to their own engine's card list, their own hashed records and two seats.
> - The architectures can be. All three nets read one family of inputs: rows for the game, the seats, the cards on the table and the options.
> - So gaussian defines the meeting point, rows of integers, and a net file that names the encoder it was trained under. Loading refuses anything else.
> - A private model plugs in as a file or as a separate crate, never as a binary library or a remote call inside the search.

*Previously in this series:* [What a position is worth](25-belief-signals-mixing.md), which
designs the evaluation a net becomes one part of. *Next:* [One turn ahead](26-one-turn-ahead.md).

![An encoder and a model meet at rows of integers. A net file loads only when its header names the encoder and the vocabulary it was trained under.](img/24-contract.svg)

<div class="stats"><a class="stat" href="#what-is-built-and-what-is-planned"><span class="stat-q">Contract parts on main</span><span class="stat-v">2 of 4</span><span class="stat-u">encoder and net header; model and evaluator are designed</span><span class="stat-c">gaussian 87be8a863</span></a><a class="stat" href="#what-can-be-carried-over"><span class="stat-q">Card table, mtg-kernel's current net</span><span class="stat-v">1.8%</span><span class="stat-u">8,224 of 460,346 parameters; its older graph net's was 85% (1,048,592 of 1,230,994)</span><span class="stat-c">read at a0b22ba0c; the older net's snapshot manifest, 15f551ce0a</span></a><a class="stat" href="#what-can-be-carried-over"><span class="stat-q">Inputs that are a hash</span><span class="stat-v">192</span><span class="stat-u">of 414 state and action inputs of that kernel's encoder</span><span class="stat-c">its Python encoder</span></a><a class="stat" href="#licences"><span class="stat-q">Trained nets in the two trees</span><span class="stat-v">0</span><span class="stat-u">one random test fixture, two untrained snapshots</span><span class="stat-c">gorge 28d54c578e, mtg-kernel 15f551ce0a</span></a></div>

This is a reading and a design, not a measurement: nothing from the other two engines was
built or run, and nothing here says how fast or how strong any net is.

<details>
<summary>Engineering notes: what was read, and when</summary>

Read from gaussian `origin/main` at `87be8a863` (2026-12-05), gorge's public tree at
`28d54c578e` and mtg-kernel at `15f551ce0a`, all read-only. Nothing from the other two was
built or run, and this page makes no claim about how fast or how strong any net is. The
interface in the contract, rules, plug-in and portability sections is a design: "What is built
and what is planned" says which parts exist.

Correction, 2026-12-06: this page first gave mtg-kernel's card table as 85% of "its net". That
figure (1,048,592 of 1,230,994 parameters, a sparse table of 65,537 rows by 16, from
`data/common_model_snapshot_v1/manifest.json` at `15f551ce0a`) belongs to the kernel's older
one-round graph net, the one this page reads. A later study of the kernel's inputs, read at its
`origin/main` `a0b22ba0c` (2026-12-05; every cited file but `features_v12.py` unchanged from
`15f551c`), found that its current model is a small transformer of 460,346 parameters (width 96,
3 blocks, 4 heads), whose card table of 257 rows by 32 is 8,224 parameters, 1.8% of it. The
study is the botdev log's entry 21 and its `kernelnet/study.md`.

</details>

## What a learned player is made of

A learned player has three parts. An **encoder** turns a **seat view**, what one seat may know
with hidden cards removed, into fixed rows of numbers. A **model** turns the numbers into a
score for each legal option and a value for the position. A **policy**, the part that answers
a decision, or a **search** uses those. gorge states it as "a bot is (policy, encoder, net)".

The question for gaussian is where to draw the line between those parts so that the engine
owns the first and a net, any net, can be the second.

## Three nets, read side by side

We read gorge's two nets, a pooled MLP and a graph net, and the graph net of mtg-kernel, a
two-seat Rust kernel built for training.

![The three nets read one family of blocks. gorge's two differ only in what the model does with the object rows; the third adds explicit relations and a different card vocabulary.](img/24-blocks.svg)

**gorge's two nets share one input.** The state is a short vector of numbers, a bag of hashed
facts, and one row per visible card. An option is a set of slots, a few hashed ids, a few
numbers and up to two references to card rows. The MLP sums and maxes the card rows per group
(the battlefield, the hand and so on). The graph net arranges the same rows as a tree of root,
players, zones and cards, and attends over it. Neither needs a list of relations: the tree is
fixed by each card's group.

**mtg-kernel's net has explicit relations.** Its encoder writes 13 arrays: a state vector,
object rows with a card token and a group each, an edge list ("this creature blocks that one",
"this spell targets that permanent"), option rows, and reference rows that tie an option to the
objects it names. The model runs one round of message passing: each edge's output is added
into both its ends, each object is updated, objects are summed per group, and a scorer reads
the state with each option.

The difference that matters is small: all three read game, seat, object and option rows. Only
the relations and the card vocabulary, the table from a card to the number a net embeds,
differ.

<details>
<summary>Full numbers: the three nets, 11 rows</summary>

| | gorge MLP | gorge graph net | mtg-kernel graph net |
|---|---|---|---|
| State | 92 or 159 numbers, hashed bag | the same | 219 numbers |
| Objects | 100 numbers a card, 4 groups | the same | 98 numbers, 20 groups |
| Relations | none; pooled by group | a fixed tree | edge list, 41 numbers, 14 roles |
| Card identity | hashed name, 16,384 rows | the same | registry index, 65,537 rows |
| Option | 128 slots, 3 ids, 28 numbers, 2 card references | the same | 195 numbers, reference rows of 25 |
| Policy head | one logit per option | one logit per option | one logit per option |
| Value head | win probability; optional head per seat | the same | one number for the acting seat |
| Seats | 2, or 4 with the pod encoding | 2 or 4 | 2 |
| Net file | header names encoder and hash | the same | digests of the feature contract |
| Hidden layers | set by the file's header | set by the file's header | 64 wide, card embedding 16 |
| Inference | in-process, 32-bit floats | in-process, batched | CPU reference, browser module |

</details>

<details>
<summary>Engineering notes: the inputs in detail, and sources</summary>

gorge's state is a vector of 92 numbers (159 for a four-seat pod), a bag of hashed rows in one
table of 16,384, and one row of 100 numbers per visible card. An option is 128 one-hot slots,
three hashed ids, 28 numbers and up to two references to card rows. The MLP pools the card rows
per group, by sum and by maximum.

mtg-kernel's 13 arrays: a state vector, object rows with a card token and a group each, an edge
list with features, action rows, and reference rows that tie an action to the objects it names.
The net read here is the kernel's older one-round graph net; its current model, a small
transformer, reads the same encoder (see the correction above).

Sources: gorge's
[`bots/encoder/schema.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/encoder/schema.go#L1),
[`bots/policynet/policynet.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/policynet/policynet.go#L63),
[`bots/policynet/pod.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/policynet/pod.go#L11),
[`bots/gonet/gonet.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/gonet/gonet.go#L21) and
[`bots/gonet/gnn.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/gonet/gnn.go#L11);
mtg-kernel's `python/mtg_kernel_rl/model.py`, `python/mtg_kernel_rl/features.py` and
`data/common_model_snapshot_v1/manifest.json`.

</details>

## What can be carried over

**Trained weights: no.** Neither tree holds a trained net. gorge's one net file is a test
fixture whose header says its weights are random. mtg-kernel's two parameter files are
untrained starting points; its trained file is published elsewhere and pinned by hash. Even
with that file in hand, it could not run on another engine:

- In the graph net we read, the card table alone is 85% of the parameters, and it is indexed
  by that kernel's own card registry.
- 96 of its 219 state inputs and 96 of its 195 action inputs are a hash of that kernel's
  observation record, which another engine cannot reproduce.
- Every input is shaped for two seats, one block for "self" and one for "opponent".
- Part of the state describes that kernel's internal stages while a spell is being cast.
- Its loader compares digests of the feature contract and refuses a net that differs.

![Two strips of a net's parameters. In the kernel's older graph net a sparse card table is 85% of them; in its current transformer a dense one is 1.8%.](img/24-params.svg)

**A correction on that 85%.** It belongs to the kernel's older graph net, whose card table has
a row for every id its registry could hold. The kernel's current model is a small transformer
of about 460,000 parameters, and with a dense card index its card table is under 2% of them.
Identity is cheap in parameters once the vocabulary is dense; what still cannot be carried over
is the registry it indexes.

**The encoding: not worth porting.** It is thousands of lines bound to one engine's records.
A port would shape gaussian around another engine and still load no net.

**The shape of the net: yes.** Set the card table and the hash inputs aside and the kernel's
graph net is eight small two-layer networks with about 182,000 parameters. It needs object
rows, an edge list and option rows. gorge's nets need object rows with a group, and option
rows. All three are architectures over one family of inputs, which is why one interface can
hold them.

**Two habits worth copying.** Both projects bind a net to the encoder it was trained under: a
hash in gorge's file header, digests in mtg-kernel's. And mtg-kernel keeps floating-point
results out of its search, so a search replays exactly on any machine.

<details>
<summary>Engineering notes: the numbers behind this section</summary>

- Card table, older graph net: 1,048,592 of 1,230,994 parameters (85%), a 65,537 x 16
  embedding, from its snapshot manifest at `15f551ce0a`.
- The rest of that net: 182,402 parameters in eight small two-layer networks.
- Current transformer, read at `a0b22ba0c`: 460,346 parameters; card table 257 x 32 = 8,224
  (1.8%), attention blocks 335,520 (73%), input layers 88,376, heads 28,034 (the study's sum from
  the shapes, equal to the kernel's stated total). Those four parts add to 460,154; the figure
  draws the 192 left over as "other". The figure's 19% and 6% are 88,376 and 28,034 over
  460,346, rounded.
- Hash inputs: 96 of 219 state inputs and 96 of 195 action inputs, 192 of 414, from its Python
  encoder. The later study found the observation hash was the input the kernel's nets leaned on
  most, and that it could tell apart which of two same-named cards was revealed: one more reason
  gaussian's encoders write no hash.
- mtg-kernel's float discipline: a search-only forward pass with a bit-defined activation, a
  prior turned into integers by largest-remainder apportionment, and a value put through a
  fixed quantisation.

</details>

<a id="3-the-contract"></a>

## The contract

The contract has four parts. The encoder and the net header are on main
([Encoders](../hld/22-encoders.md)); the vocabulary, the model and the evaluator are designed
here.

| Part | What it is | Checked by |
|---|---|---|
| Encoder | reads a seat view, writes rows into the caller's buffer | schema hash; the conformance kit |
| Vocabulary | maps a card to a token a net can embed | its hash, in the net header |
| Model | reads rows, writes a logit per option and a share per seat | a model kit |
| Evaluator | encoders, models and other [signals](25-belief-signals-mixing.md), mixed | what a policy and a search hold |

**The encoder writes blocks of rows.** A schema is a name, a version and a list of blocks, and
a block is a list of named columns. A column is a number, a bit set, an id or a reference to a
row. Two small additions make the same format describe a graph: a row reference names the block
it points into, and a block whose first two columns are row references is a list of relations.
A flat model skips the relations; a graph model reads them.

Encoders write integer facts only. Scaling, logarithms and turning an id into an embedding row
belong to the model and are recorded in the net file. Written that way, an encoder gives the
same bytes in Rust and in Go.

- **The vocabulary gives each card a stable number.** Today's reference encoder names a card
  by its place in the linked program, which changes with the decks at the table. A net needs an
  identity that does not change. A vocabulary is a named, hashed table from a card to a token:
  the reference one is a sorted list of the cards' Oracle ids, with one token for "a card this
  seat does not know" and one for "a card outside the list". gorge's hashed names are another
  vocabulary. The net header names both the vocabulary and the encoder.
- **The model reads a batch of rows and answers in integers**: a score per option and a share
  of the pot per seat.
- **The evaluator is what a policy or a search holds.** It takes a position, and optionally the
  decision, and returns a value per seat and a prior per option. The first evaluator has no net
  at all: it is today's hand-written leaf score behind the same interface, so a search can be
  shown to play exactly as before with the seam in place. A net is then one part of it, a
  learned value beside a belief about hidden cards and a mixer that combines them;
  [page 25](25-belief-signals-mixing.md) designs those.

<details>
<summary>Engineering notes: the model and evaluator, in prose</summary>

A schema's blocks are the node types and its row references the edges. A block also has a row
bound. The vocabulary's token 0 is a card the seat does not know and token 1 a card outside the
list; the net header carries the vocabulary's name and hash beside the encoder's.

```text
Model
  info   -> name, architecture, encoder and vocabulary it expects,
            value kind, numeric class, scratch size
  eval(batch, scratch, out)
     batch = n positions, exactly as the encoder wrote them
     out   = one fixed-point logit per option row
             one share of the pot per relative seat, summing to the pot
```

An evaluator: a policy or a search pushes a view, and optionally its decision, then flushes and
reads a value per seat and a prior per candidate. Pushing one and flushing is a plain call. An
evaluator is a composition, not one model.

</details>

<a id="4-the-rules-a-model-keeps-inside-a-search"></a>

## The rules a model keeps inside a search

A search calls its leaf evaluation many times for one decision, so these rules are part of the
contract, not advice.

- **Integer outputs.** A search's leaf value is already a vector of integer shares of one pot,
  one per seat. A model answers in the same unit, so a net and the hand-written leaf are
  interchangeable.
- **A numeric class.** An *exact* model uses integer arithmetic and gives the same bits on
  every machine. A *reference* model uses floats. Anything compared, gated or replayed takes
  exact models only; float models are for labelled research runs.
- **No allocation.** The encoder writes into the caller's buffer, and the model takes its
  scratch from the caller, sized once.
- **Batch invariance.** A position evaluated alone or in any batch gives the same bits. How
  many leaves a search collects before one evaluation is a setting of the run, so a game
  depends on its seed and settings and never on timing.
- **A kit that proves it.** The encoder kit already proves, on real four-seat games, that an
  encoder reads nothing hidden. A model kit adds the rules above, plus: nothing read past a
  block's row count, shares that sum to the pot, and a value that rotates when the seats do.

<details>
<summary>Engineering notes: the leaf's unit and the split into shares</summary>

The leaf's value vector is in
[`sim/leaf.rs`](../../crates/gx-search/src/sim/leaf.rs). A value head with one output per seat
is turned into shares by largest-remainder apportionment. The model's scratch is sized from the
model's own description; the batch count is a setting of the run.

</details>

## Where a private model plugs in

The public repository holds the interface and a reference implementation. A private net, its
training data and its trainer stay outside. We weighed four ways to connect them.

![A dashed line splits the public repository from the private side. A net file and an out-of-tree crate cross it; a dynamic library does not, and an inference server is for research runs only.](img/24-plugin.svg)

The common case needs no code: a net file of a public architecture, named in a run file. A
private encoder, model or policy goes in a separate crate that depends on gaussian, never the
other way around. It registers itself into a registry that is handed to it as a value, not a
global, so nothing in the public tree names what registers. The encoder half of this works
today: the conformance test registers an encoder the built-in registry has never heard of.
[Writing a bot](../bot-authors.md) is the how-to.

A binary library loaded at run time is out: it needs unsafe code and a stable binary
interface. An inference server is a call per leaf outside the engine's checks, so it is for
research runs only.

<details>
<summary>Engineering notes: the four ways, and the proposed run-file keys</summary>

| Way | What crosses the line | Verdict |
|---|---|---|
| Weights as a file | a net file of a public architecture, named in a run file | yes: the common case, no code at all |
| Out-of-tree crate | a crate that implements the public traits and registers itself | yes: for a private encoder, model or policy |
| Dynamic library | a library loaded at run time | no: needs unsafe code and a stable binary interface |
| Inference server | rows out, logits in, over a wire | research rows only: a call per leaf, outside the engine's checks |

An out-of-tree crate depends on gaussian at a pinned commit. A run file picks a net by its
file. The file names its architecture, encoder and vocabulary, and loading checks all three:

```toml
[[seat]]
policy = "net"
[seat.net]
model = "nets/first.gxn"
mode = "argmax"            # or "sample", drawn from the decision seed

[[seat]]
policy = "search"
[seat.search]
leaf = "net"               # plain | played | net
prior = "net"              # order | net
model = "nets/first.gxn"
```

These keys are proposed; the run-file reader refuses them today, as it refuses every key it
does not build ([run files](../../runs/README.md)).

</details>

## Running on more than one engine

A Rust trait does not cross into an engine written in another language. A schema and a set of
golden vectors, expected outputs both sides must match, do. So whether a net travels depends on
the encoder it was trained under:

| Encoder kind | Reads | A net trained under it plays on |
|---|---|---|
| Native | gaussian's seat view | gaussian |
| Portable | the canonical bot view every adapter builds | each engine with a bot view |
| Compatibility | gaussian's seat view, written in another engine's layout | gaussian, with that engine's net files |

The portable kind follows a pattern already on main: the [portable
heuristic](../hld/26-policies.md) has one Rust copy and one Go copy, held together by shared
golden files. An encoder over the same bot view gets the same treatment, and then one exact
net file gives the same scores at the same decision on each engine. The compatibility kind is
how a gorge-format net would load on gaussian; it is the only kind that needs card names when
a table is linked.

## What is built and what is planned

When this page was written, two of the four parts were on main:

| Part | State |
|---|---|
| Encoder trait, schema hash, registry, conformance kit, reference encoder `rows/1` | on main |
| Net header: encoder name and hash, checked at load | on main, types only |
| Evaluator | an empty module; "Evaluator interface with a heuristic body" on the [roadmap](../roadmap.md) |
| Model trait, vocabulary, model kit, net policy, run-file keys | designed here |
| Exact integer inference, vector kernels, batch driver | roadmap row, briefs held |

The order proposed: the evaluator with the hand-written body first, because it changes no
game; then the model trait with a small pooled MLP as the public reference; then a record of
each decision's rows and outcome, written by the `play` runner, that any trainer can read with
the schema alone; then exact integer inference; then the net as a search leaf and prior. A
graph architecture and the portable encoder follow. Net work was held until four real decks
played whole games, so at the time this was a plan.

**Since then.** Much of that order has been built on the net branch, ahead of main: a richer
encoder, a first exact integer model, a net file format, a training record and a reproducible
trainer, and the net's value as one signal in the search's leaf. No trained net has yet been
measured in play. [Nets that plug in](34-nets-plug-in.md) tells that part of the story.

## Licences

This is an engineering reading of the licence files, not legal advice.

- **gorge** is Apache-2.0, as gaussian is. Its encoder, feature and inference packages may be
  ported; a port keeps the attribution in `NOTICE` and says in each file that it is a modified
  port.
- **mtg-kernel** is under the MIT licence. MIT text may be adapted into an Apache-2.0 project
  if the copyright and permission notice go with it. The plan here copies no source text: an
  architecture and a list of feature ideas are reimplemented, and `NOTICE` records where the
  shape came from.
- **Weights** are not covered by either reading. No trained net of either project is in its
  tree, and none is copied into gaussian.

<details>
<summary>Engineering notes: the licence files</summary>

mtg-kernel's licence file carries the copyright line of the project it was extracted from, and
its README states the same licence applies to the extraction. The encoder and net sources
carry no licence header of their own.

</details>

## Open questions

- Whether the gorge compatibility encoder is worth building, or every net is trained under a
  gaussian schema from the start.
- How a value head with a "no winner" outcome is split into shares; the hand-written leaf
  splits a draw among the live seats.
- How many leaves a search may collect before one evaluation without changing its strength;
  to be measured, not assumed.

## What it means

Nothing trained elsewhere can be dropped into gaussian, and nothing needs to be. What the
three nets have in common is the form of their inputs, rows for the game, seats, cards and
options, and that is what gaussian makes its contract: a hashed schema on one side, any model
that keeps the search's rules on the other, and a net file that says which encoder it belongs
to. The next page goes back to the search itself and asks what it sees one turn ahead:
[One turn ahead](26-one-turn-ahead.md).

<details>
<summary>Engineering notes: where it lives</summary>

- `crates/gx-encode/src/encoder.rs`, `schema.rs`, `registry.rs`, `kit.rs` (the encoder
  contract and its kit), `rows.rs` (`rows/1`)
- `crates/gx-infer/src/net.rs` (the net header), `evaluator.rs` (empty today)
- `crates/gx-policy/src/lib.rs` (`Policy`), `crates/gx-search/src/sim/leaf.rs` (the leaf's
  value vector), `crates/gx-search/src/sim.rs` (`prior_top_k`)
- `docs/hld/22-encoders.md`, `docs/hld/26-policies.md`, `runs/README.md`

</details>
