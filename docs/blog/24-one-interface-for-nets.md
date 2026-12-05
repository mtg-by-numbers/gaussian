# One interface for many nets

Three learned players were read side by side: gorge's MLP, gorge's graph net and the graph net
of a two-seat Rust kernel built for training (mtg-kernel). The question was whether one of
them, or a model nobody has published, could play on gaussian without the engine learning
anything about it. This page covers what each net reads, what can be carried over, and the
interface that lets all of them, and a private model, plug in the same way.

![An encoder and a model meet at rows of integers. A net file loads only when its header names the encoder and the vocabulary it was trained under.](img/24-contract.svg)

<div class="stats"><a class="stat" href="#7-what-is-on-main-and-what-is-planned"><span class="stat-q">Contract parts on main</span><span class="stat-v">2 of 4</span><span class="stat-u">encoder and net header; model and evaluator are designed</span><span class="stat-c">gaussian 87be8a863</span></a><a class="stat" href="#1-three-nets-read-side-by-side"><span class="stat-q">Card table, mtg-kernel net</span><span class="stat-v">85%</span><span class="stat-u">1,048,592 of 1,230,994 parameters are one card embedding</span><span class="stat-c">its snapshot manifest, 15f551ce0a</span></a><a class="stat" href="#2-what-can-be-carried-over"><span class="stat-q">Inputs that are a hash</span><span class="stat-v">192</span><span class="stat-u">of 414 state and action inputs of that net</span><span class="stat-c">its Python encoder</span></a><a class="stat" href="#8-licences"><span class="stat-q">Trained nets in the two trees</span><span class="stat-v">0</span><span class="stat-u">one random test fixture, two untrained snapshots</span><span class="stat-c">gorge 28d54c578e, mtg-kernel 15f551ce0a</span></a></div>

Read from gaussian `origin/main` at `87be8a863` (2026-12-05), gorge's public tree at
`28d54c578e` and mtg-kernel at `15f551ce0a`, all read-only. Nothing from the other two was
built or run, and this page makes no claim about how fast or how strong any net is. The
interface in sections 3 to 6 is a design: section 7 says which parts exist.

## 1. Three nets, read side by side

A learned player has three parts. An **encoder** turns what one seat may know into numbers. A
**model** turns the numbers into a score for each legal option and a value for the position. A
**policy** or a **search** uses those. gorge states it as "a bot is (policy, encoder, net)".

![The three nets read one family of blocks. gorge's two differ only in what the model does with the object rows; the third adds explicit relations and a different card vocabulary.](img/24-blocks.svg)

**gorge's MLP and graph net share one input.** The state is a vector of 92 numbers (159 for a
four-seat pod), a bag of hashed rows in one table of 16,384, and one row of 100 numbers per
visible card. An option is 128 one-hot slots, three hashed ids, 28 numbers and up to two
references to card rows. The MLP pools the card rows per group, by sum and by maximum. The
graph net arranges the same rows as a tree of root, players, zones and cards, and attends over
it. Neither needs an edge list: the tree is fixed by each card's group.

**mtg-kernel's net is a graph net with explicit edges.** Its encoder writes 13 arrays: a state
vector, object rows with a card token and a group each, an edge list with features, action
rows, and reference rows that tie an action to the objects it names. The model runs one round
of message passing: an edge's output is added into both of its endpoints, each object is
updated, objects are summed per group, and a scorer reads the state with each action.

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

Sources: gorge's
[`bots/encoder/schema.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/encoder/schema.go#L1),
[`bots/policynet/policynet.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/policynet/policynet.go#L63),
[`bots/policynet/pod.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/policynet/pod.go#L11),
[`bots/gonet/gonet.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/gonet/gonet.go#L21) and
[`bots/gonet/gnn.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/gonet/gnn.go#L11);
mtg-kernel's `python/mtg_kernel_rl/model.py`, `python/mtg_kernel_rl/features.py` and
`data/common_model_snapshot_v1/manifest.json`.

## 2. What can be carried over

**Trained weights: no.** Neither tree holds a trained net. gorge's one net file is a test
fixture whose header says its weights are random. mtg-kernel's two parameter files are
untrained starting points; its trained file is published elsewhere and pinned by hash. Even
with that file in hand, it could not run on another engine:

- its card embedding, 85% of its parameters, is indexed by that kernel's own card registry;
- 96 of its 219 state inputs and 96 of its 195 action inputs are a hash of that kernel's
  observation record, which another engine cannot reproduce;
- every input is shaped for two seats, with one block for "self" and one for "opponent";
- part of the state describes that kernel's internal stages while a spell is being cast;
- its loader compares digests of the feature contract and refuses a net that differs.

**The encoding: not worth porting.** It is thousands of lines bound to one engine's records.
A port would shape gaussian around another engine and still load no net.

**The shape of the net: yes.** Set the embedding table and the hash inputs aside and the
mtg-kernel model is eight small two-layer networks with 182,402 parameters. It needs object
rows, an edge list and option rows. gorge's nets need object rows with a group and option
rows. All three are architectures over one family of inputs, which is the reason one interface
can hold them.

**Two habits worth copying.** Both projects bind a net to the encoder it was trained under: a
hash in gorge's file header, digests in mtg-kernel's. And mtg-kernel keeps floating-point
results out of its search: a search-only forward pass with a bit-defined activation, a prior
turned into integers by largest-remainder apportionment, and a value put through a fixed
quantisation.

## 3. The contract

Four parts. The encoder and the net header are on main ([Encoders](../hld/22-encoders.md));
the vocabulary, the model and the evaluator are designed here.

| Part | What it is | Checked by |
|---|---|---|
| Encoder | reads a seat view, writes rows into the caller's buffer | schema hash; the conformance kit |
| Vocabulary | maps a card to a token a net can embed | its hash, in the net header |
| Model | reads rows, writes a logit per option and a share per seat | a model kit |
| Evaluator | encoders, models and other [signals](25-belief-signals-mixing.md), mixed | what a policy and a search hold |

**Encoder.** A schema is a name, a version and a list of blocks; a block is a list of named
columns and a row bound. A column is a number, a bit set, an id or a row reference. That is
already enough for a flat input. Two small additions make it enough for a graph: a row
reference names the block it points into, and a block whose first two columns are row
references is an edge list. Blocks are then the node types and row references the edges. A
flat model skips the relation block; a graph model reads it.

Encoders write integer facts only. Scaling, logarithms and the step from an id to an
embedding row belong to the model's input layer and are recorded in the net file. An encoder
written this way gives the same bytes in Rust and in Go.

**Vocabulary.** Today's reference encoder names a card by its number in the linked program,
which changes with the decks at the table. A net needs an identity that does not. A vocabulary
is a named, hashed table from a card key to a token: the reference one is a sorted list of
Oracle ids, with token 0 for a card the seat does not know and token 1 for a card outside the
list. gorge's hashed names are another vocabulary. The net header carries the vocabulary's
name and hash beside the encoder's.

**Model.** In prose:

```text
Model
  info   -> name, architecture, encoder and vocabulary it expects,
            value kind, numeric class, scratch size
  eval(batch, scratch, out)
     batch = n positions, exactly as the encoder wrote them
     out   = one fixed-point logit per option row
             one share of the pot per relative seat, summing to the pot
```

**Evaluator.** A policy or a search pushes a view, and optionally its decision, then flushes
and reads a value per seat and a prior per candidate. Pushing one and flushing is a plain
call. The first evaluator has no net at all: it is today's hand-written leaf score behind the
same interface, so a search can be shown to play exactly as before with the seam in place.

An evaluator is a composition, not one model. A net is one part of it: a learned value is
one signal among several, beside a belief about hidden cards and a mixer that combines them.
[Page 25](25-belief-signals-mixing.md) designs those parts.

## 4. The rules a model keeps inside a search

A search calls its leaf evaluation many times for one decision, so these rules are part of the
contract and not advice.

- **Integer outputs.** A leaf's value is already a vector of integer shares of one pot, one
  per seat ([`sim/leaf.rs`](../../crates/gx-search/src/sim/leaf.rs)).
  A model answers in the same unit, so a net leaf and the hand-written leaf are
  interchangeable. A value head with one output per seat is turned into shares by
  largest-remainder apportionment.
- **A numeric class.** An *exact* model uses integer arithmetic and gives the same bits on
  every machine. A *reference* model uses floats. Rows that are compared, gated or replayed
  take exact models only; float models are for labelled research rows.
- **No allocation.** The encoder writes into the caller's buffer, and the model takes its
  scratch from the caller, sized once from the model's own description.
- **Batch invariance.** A position evaluated alone and in any batch gives the same bits. If a
  search collects several leaves before one evaluation, that count is a setting of the run,
  so a game is a function of its seed and settings and never of timing.
- **A kit.** The encoder kit already proves on real four-seat games that a seat encoder reads
  nothing hidden. A model kit adds: no allocation, batch invariance, nothing read past a
  block's row count, shares that sum to the pot, and a value vector that rotates when the
  seats' rows rotate.

## 5. Where a private model plugs in

The public repository holds the interface and a reference implementation. A private net, its
training data and its trainer stay outside it. Four ways to connect them were weighed:

| Way | What crosses the line | Verdict |
|---|---|---|
| Weights as a file | a net file of a public architecture, named in a run file | yes: the common case, no code at all |
| Out-of-tree crate | a crate that implements the public traits and registers itself | yes: for a private encoder, model or policy |
| Dynamic library | a library loaded at run time | no: needs unsafe code and a stable binary interface |
| Inference server | rows out, logits in, over a wire | research rows only: a call per leaf, outside the engine's checks |

An out-of-tree crate depends on gaussian at a pinned commit and never the other way around.
The registry is a value handed to it, not a global, so nothing in the public tree names what
registers. The encoder half of this works today: the conformance test registers an encoder
the built-in registry has never heard of. [Writing a bot](../bot-authors.md) is the how-to.

A run file picks a net by its file. The file names its architecture, encoder and vocabulary,
and loading checks all three:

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

## 6. Running on more than one engine

A Rust trait does not cross into an engine written in another language. A schema and a set of
golden vectors do. So portability is a property of the encoder a net was trained under:

| Encoder kind | Reads | A net trained under it plays on |
|---|---|---|
| Native | gaussian's seat view | gaussian |
| Portable | the canonical bot view every adapter builds | each engine with a bot view |
| Compatibility | gaussian's seat view, written in another engine's layout | gaussian, with that engine's net files |

The portable kind follows a pattern already on main: the [portable
heuristic](../hld/26-policies.md) has one Rust copy and one Go copy, held together by shared
golden files. An encoder over the same bot view gets the same treatment, and then one net file
of the exact class gives the same logits at the same decision on each engine. The compatibility
kind is how a gorge-format net would load on gaussian; it is the only kind that needs card names
when a table is linked.

## 7. What is on main and what is planned

| Part | State |
|---|---|
| Encoder trait, schema hash, registry, conformance kit, reference encoder `rows/1` | on main |
| Net header: encoder name and hash, checked at load | on main, types only |
| Evaluator | an empty module; "Evaluator interface with a heuristic body" on the [roadmap](../roadmap.md) |
| Model trait, vocabulary, model kit, net policy, run-file keys | designed here |
| Exact integer inference, vector kernels, batch driver | roadmap row, briefs held |

The order proposed: the evaluator with the hand-written body first, because it changes no
game; then the model trait with a small pooled MLP as the public reference; then a record of
each decision's rows and outcome written by the `play` runner, which any trainer can read with
the schema alone; then exact integer inference; then the net as a search leaf and prior. A
graph architecture and the portable encoder follow. Net work is held until four real decks
play whole games, so today this is a plan.

## 8. Licences

This is an engineering reading of the licence files, not legal advice.

- **gorge** is Apache-2.0, as gaussian is. Its encoder, feature and inference packages may be
  ported; a port keeps the attribution in `NOTICE` and says in each file that it is a modified
  port.
- **mtg-kernel** is distributed under the MIT licence. Its licence file carries the copyright
  line of the project it was extracted from, and its README states the same licence applies to
  the extraction. The encoder and net sources carry no licence header of their own. MIT text
  may be copied or adapted into an Apache-2.0 project if the copyright and permission notice
  go with it. The plan here copies no source text: an architecture and a list of feature ideas
  are reimplemented, and `NOTICE` records where the shape came from.
- **Weights** are not covered by either reading. No trained net of either project is in its
  tree, and none is copied into gaussian.

## Open questions

- Whether the gorge compatibility encoder is worth building, or every net is trained under a
  gaussian schema from the start.
- How a value head with a "no winner" outcome is split into shares; the hand-written leaf
  splits a draw among the live seats.
- How many leaves a search may collect before one evaluation without changing its strength;
  to be measured, not assumed.

<details>
<summary>Where it lives</summary>

- `crates/gx-encode/src/encoder.rs`, `schema.rs`, `registry.rs`, `kit.rs` (the encoder
  contract and its kit), `rows.rs` (`rows/1`)
- `crates/gx-infer/src/net.rs` (the net header), `evaluator.rs` (empty today)
- `crates/gx-policy/src/lib.rs` (`Policy`), `crates/gx-search/src/sim/leaf.rs` (the leaf's
  value vector), `crates/gx-search/src/sim.rs` (`prior_top_k`)
- `docs/hld/22-encoders.md`, `docs/hld/26-policies.md`, `runs/README.md`

</details>
