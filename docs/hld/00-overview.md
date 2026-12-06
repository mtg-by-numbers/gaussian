# Overview and module map

gaussian is a rules-first Magic engine suite in Rust. A game is an immutable
**program**, a flat **store** and a **control stack** inside the store. Every
mutation is an **event** with a static write-set.

Every derived fact is a **view** in the `derived` buffer with a read-set,
refreshed when read while dirty. This doc fixes the crates, the module map (the
only legal values for a rule's home) and the step loop. Terms:
[glossary](../glossary.md); where a topic disagrees, the [lead
decisions](00-decisions.md) win.

## The suite

```mermaid
flowchart LR
  subgraph build[Build time]
    front[gx-front] --> ir[gx-ir] --> compile[gx-compile] --> prog[("gx-prog<br/>program")]:::store
  end
  subgraph core["Core: no_std, no alloc"]
    state["gx-state<br/>store, events, journal"]:::key --> view["gx-view<br/>derive, views"]:::key
    view --> corec["gx-core<br/>exec, frames, act"]:::key
    state --> corec
  end
  prog --> view & corec
```

The edge crates build on the core; only they may allocate, and only under a signed-off scope.

```mermaid
flowchart LR
  state["gx-state"]:::key
  view["gx-view"]:::key
  corec["gx-core"]:::key
  subgraph edge[Edge: signed-off allocation only]
    blob[gx-blob] --> oracle[gx-oracle]
    enc[gx-encode] --> policy[gx-policy]
    log[gx-log]
    scen[gx-scenario] --> oracle
    bench[gx-bench]
    infer[gx-infer] --> search[gx-search]
    simd[gx-simd] --> infer
    simd --> search
    infer --> train[gx-train]
    simd --> train
    log --> train
    server[gx-server] --> client[gx-client]
    server --> web[gx-web]
    scen --> web
    log --> server
    policy --> server
    policy --> bench
    bench --> server
    bench --> web
  end
  state --> blob
  view --> enc
  corec --> log & scen & bench & infer & search & server & policy
  galloc[gx-alloc] -.-> edge
```

Arrows point from a crate to the crates that use it. The three core crates form
no cycle ([D3](00-decisions.md)): `gx-state` holds the layouts, event kinds and
`emit`; `gx-view` derives views from it; `gx-core` runs frames and calls both.
Bazel builds everything; `Cargo.toml` lists dependencies for `crate_universe`
and rust-analyzer.

## Module map

A rule's **home** is one row of this table plus a **mechanism**. A module
not listed here does not exist.

<!-- main-table -->
<details>
<summary>Full numbers: module map, 108 rows</summary>

| Crate | Module | Owns | Mechanisms |
|---|---|---|---|
| `gx-front` | `ogram` | Oracle text to IR through oracle-grammar | `front` |
| | `readings` | the selection file and the refusal list | `front` |
| `gx-ir` | `card`, `ability`, `effect`, `filter`, `cost`, `keyword`, `value`, `statics`, `arith`, `casting`, `cda`, `change`, `continuous`, `costred`, `discard`, `dmgtrig`, `enter`, `flow`, `library`, `mana`, `modal`, `pay`, `play`, `players`, `rule`, `scoped`, `tokens` | the typed IR | `front` |
| `gx-compile` | `filter` | filter to signature clauses + residual; read-sets | `compile` |
| | `routine` | effects, costs, conditions to routines | `compile` |
| | `mech` | the parameterised keywords of a face expanded into its row: protection, landwalk, enchant, equip, fortify, devoid | `compile` |
| | `keyword` | empty module; keywords are expanded in `mech` and `layout` | `compile` |
| | `layout` | card definition layout, face tables | `compile` |
| | `class` | Class enchantment level ranges and level-up bars (CR 717.2a, 717.3) | `compile` |
| | `casting` | ways to cast a spell other than the printed one (CR 601.2b, 601.2f, 118.9, 702.34a) as the face's casting rows | `compile` |
| | `cda` | type, colour, size and ability changes (CR 604.3, 613.1d, 613.1e, 613.1f, 613.4a, 613.4b) as layer parts | `compile` |
| | `cmdr` | a commander's colour identity in program rows (CR 903.4, 903.4f) | `compile` |
| | `costred` | static abilities that change what spells cost (CR 601.2f, 118.7) as the face's cost modifier rows (`gx_prog::costmod::CostMod`) | `compile` |
| | `count` | the `arg` of a counted P/T part (CR 604.3, 613.4a, 613.4c, 107.1a): the card types, relation, zone bits and subtype a counted size or pump reads | `compile` |
| | `cycling` | abilities that work from a zone other than the battlefield (CR 702.29) as the face's ability rows | `compile` |
| | `discard` | discarding as a trigger event (CR 701.9, 603.2) as the face's trigger rows | `compile` |
| | `dmgtrig` | damage as a trigger event (CR 603.2, 120.1, 510.2) as the face's trigger rows | `compile` |
| | `effects` | continuous effects a spell or an ability makes (CR 611.2) to layer parts and an `ADD_EFFECT` | `compile` |
| | `enter` | how a permanent enters the battlefield (CR 614.1c, 614.1d, 614.12) as the face's entry rows (`gx_prog::enter::Entry`) | `compile` |
| | `family` | the census family of a compiled card, the newest pipeline family it needs | `compile` |
| | `pay` | the synthetic cost entries of payments made as an instruction resolves (CR 118.1, 608.2c) | `compile` |
| | `player_rule` | static abilities whose subject is a player (CR 402.2, 305.2, 601.3e, 702.11c) as the face's player-rule rows | `compile` |
| | `proto` | compiling a card's `Ability::Prototype` into a `Proto` inset row (CR 719.1, 719.2, 719.5) | `compile` |
| | `replace` | a face's replacement and prevention definitions (CR 614.1, 614.1a, 615.1) as `ReplDef` rows | `compile` |
| | `rule` | rule-changing static effects, such as what may attack or block (CR 613.11, 508.1), as layer parts | `compile` |
| | `statics` | static abilities (CR 604) to layer parts | `compile` |
| | `tokens` | the token faces a card's routines create (CR 111.3, 111.4) | `compile` |
| | `walk` | every effect of a body, the nested ones included | `compile` |
| | `link` | doc comment only: a table's program is linked once in `gx-bench::real_cmdr::link` (pool, deck lists, legality word, `RealBook::of`) | `compile` |
| `gx-prog` | `op` | the op set and its 8-byte encoding | `op` |
| | `card`, `table` | card definitions, deck facts, static tables (types, subtypes, counters, colours, names) | `table` |
| | `count` | **planned** (D28): the one bit table of a count's `arg` and `ext` words, shared by `gx-view` and `gx-compile` | `table` |
| | `filter` | filter records, clauses and read-sets | `filter` |
| | `format` | format rows (one per format; Free-for-All and two-player are columns), the legality word, deck checks (a known card, commander count, fit and pairing, deck and sideboard size, copies, legality and bans, colour identity; CR 100.2a, 903.3 to 903.5, 903.12) | `table`, `check` |
| | `player_rule` | a face's rules whose subject is a player (CR 402.2, 305.2, 601.3e, 702.11c): the kinds, the per-face rows `Program::player_rules` reads, and the spells a `FLASH_FOR` row covers | `filter` |
| `gx-state` | `store` | store and `derived` layouts, facets, slots, ObjRef, store records and pools | `table` |
| | `free_scan` | word-at-a-time free-bitmap scan for slot allocation | `table` |
| | `zone` | zone membership, segments and order (CR 400) | `event` |
| | `event` | event kinds, write-sets, `emit`, event batches | `event` |
| | `journal` | `NoJournal`, `Undo`, `Full`; the undo mark and mark buffer | `event` |
| | `fork` | the live-bytes fork of every store and `derived` region | `table` |
| | `facts` | the registry of the facts word and seat facts: fields, carry mask, designation ids ([01](01-store-identity-zones.md#facts-word)) | `table` |
| | `rng` | `ChanceSource`: `Rng` live, `Tape` scripted, `Search`; `Chance` events | `event`, `op` |
| | `scratch` | the per-thread `Scratch` layout (walk, solver, staging) | `table` |
| | `nest` | the `Nest` layout for subgames: one store and one `derived` per depth, the depth (CR 730, [15](15-everything-in.md)) | `table` |
| `gx-core` | `exec` | the op interpreter | `op` |
| | `act` | probe, `Replace` frame, `emit`, observe, combat check | `event` |
| | `control` | the frame byte stack: header, push, pop | `frame` |
| | `control::game` | `Game`: start, mulligan, end, departures | `frame` |
| | `control::turn`, `control::step` | `Turn`, `Step` (CR 500 to 514) | `frame` |
| | `control::priority` | `Priority`, pass counter, `apply_run` (CR 117, 733) | `frame` |
| | `control::special` | special actions: turning a face-down creature card face up (CR 116.2b, 708.7) | `frame` |
| | `control::cast`, `control::activate` | `Cast`, `Activate` (CR 601, 602, 605) | `frame` |
| | `control::resolve` | `Resolve` (CR 608) | `frame` |
| | `control::choose` | `Choose`: every player choice inside a frame | `frame`, `decision` |
| | `control::trigger` | `TriggerOrder`: putting triggers on the stack (CR 603.3) | `frame` |
| | `control::sba` | `Sba`: the state-based action loop (CR 704) | `frame`, `check` |
| | `control::ascend` | Ascend on a permanent: seat check and pre-trigger grant (CR 702.131b, 702.131d) | `check` |
| | `control::replace` | `Replace`: CR 616.1 order and choices, and the entry stage that asks "as this enters, choose ..." (CR 614.1c, 614.12) | `frame`, `decision` |
| | `control::combat` | `DeclareAttackers`, `DeclareBlockers`, `CombatDamage` (CR 506 to 511) | `frame` |
| | `control::combat::solver` | requirement maximum and extendability tests | `check` |
| | `control::player_rules` | the player rules a seat has now (CR 402.2, 305.2, 601.3e, 702.11c): one battlefield walk per read, behind the program's flag | `check` |
| | `control::subgame` | `Subgame`: a game inside a game (CR 728.6, 730, [15](15-everything-in.md)) | `frame` |
| | `control::rad` | the rad counters' inherent triggered ability and the rows it stages (CR 122.1i, 729.1) | `event` |
| | `replace` | the `repl_index` probe and replacement routines (CR 614 to 616) | `index`, `op` |
| | `chosen` | the creature type or colour an entering permanent chose, as a mark on the object (CR 614.1c, 614.12, 607.2, 205.3m, 105.1) | `event` |
| | `trigger` | observe: events to triggered abilities, delayed triggers | `index` |
| | `mana` | mana pool, payment, restrictions | `op`, `check` |
| | `cost` | cost totals and payment order (CR 601.2f to h, 118) | `op`, `check` |
| | `target` | target legality and rechecks (CR 115, 608.2b) | `check` |
| | `legal` | the legal list at a decision | `decision` |
| | `verify` | full recompute and compare (feature) | `check` |
| `gx-view` | `chars` | CR 613 characteristics and signatures | `view` |
| | `ce` | the continuous effect set, dependencies (CR 611, 613.8) | `view` |
| | `trig_index`, `repl_index` | kind-mask buckets for triggers and replacements | `index` |
| | `sba_cand` | objects and seats that may need a state-based action | `view` |
| | `mana_potential` | what each seat could pay: its `Supply`, cached per seat | `view` |
| | `cast_cand` | each seat's listing memo: its last priority casts and activations | `view` |
| | `seat_view` | what each seat may know | `view` |
| | `derive` | pull-based refresh, dependency order | `view` |
| `gx-blob` | `schema`, `codec`, `diff` | the canonical state blob | `table` |
| | `canon` | canonical order (CIx) by colour refinement | `table` |
| | `redact` | a blob to a seat blob | `view` |
| `gx-log` | `log`, `replay`, `game`, `train` | event logs, replays; `game`: the `gxgame/1` decision record, one file per run and one checked frame per game (seed, a choice index per decision, the state blob's hash at each turn boundary, the result; identity in the header), and `inspect`, the `gxgame` command's report; `train`: the `gxtrain/1` training record beside it (each searched decision's encoder rows as zigzag varints, root candidates' visits, priors and Q, root value; each game's places and result shares; the encoder's name, hash and block shapes in the header) and the `gxtrain` command's report | `event` |
| `gx-encode` | `schema`, `encoder`, `view`, `registry`, `rows`, `kit` | encoders by name and schema hash: the seat view they read and `FullView`, its clairvoyant form, the registry, the reference `rows/1`, the conformance kit ([22](22-encoders.md)) | `view`, `check` |
| | `vocab` | proposed, not built: the card vocabulary, a named and hashed table from a card key to a token (0 unknown, 1 outside the list) built from a run's Oracle ids, so a seat's statistics over cards mean the same at every table ([blog 24](../blog/24-one-interface-for-nets.md)) | `table` |
| `gx-policy` | `seed`, `draw`, `first`, `random`, `replay`, `fixed`, `heuristic`, `registry`, `mode`, `clairvoyant`, `obs` | the `Policy` trait a bot implements, the seeded draw, the baseline policies and their registry; the clairvoyant trait over `gx-encode`'s `FullView` and the view mode; generic observability sinks and trace v2 records ([26](26-policies.md)) | `decision` |
| `gx-scenario` | `dsl`, `run`, `ledger` | scenarios and the CR ledger | `check` |
| `gx-search` | `fork`, `determinise`, `tree`, `playout`, `sim`, `clair` | search; `sim` is the honest loop a seat may use: a world per simulation from `determinise`, a base-policy walk to the next searched point and one leaf score, and `playout` is the flat clairvoyant planner it replaces, which measures plumbing and cost, never strength, seats no player, and hands its rollouts the caller's printed card facts (`CardFacts`, HB8); `clair` holds the clairvoyant research settings (hands known, full peek, a played-out leaf) a harness sets through `Searcher::clairvoyant`, outside the masked contract, ceilings to measure against, never a seat | `decision` |
| | `seat` | built: the one read of the true store a search makes, cut down to what the searching seat may know (`root`; the tree and the flat search deal every world from it), and the one table of search keys (`keys`); proposed, not built: one search seat for every driver (pair arm, run file, hosted seat); the seat's five roles (`base`, `fallback`, `walk`, `settle`, `eval`); the layers that resolve the keys ([runs](../../runs/README.md#search-seat-roles-and-layers)) | `decision` |
| | `eval` | the hand-built leaf evaluator a search seat names in its `eval` role: named measurements over the searching seat's view of a world, a model of the hidden cards, the combiner and normaliser to a value per seat, the option prior ([blog 25](../blog/25-belief-signals-mixing.md)); built so far: the played leaf's seven signals read through the view (the seventh, `mana`, counts mana sources as the played leaf's `leaf_mana` does), the fixed mixer and shares (`leaf = "mix"`); `net`: a net's per-seat heads as signals (`"net:value"` and up to four, in the net slots), the net named by `[seat.eval] net`, loaded once through `gx_infer::load` and read through the searching seat's view by its own encoder, no allocation at a leaf (the search's dependency on `gx-infer` and `gx-simd`); the net's `policy` head as the tree's prior (`prior = "net"`, N2): the deciding seat's view and options encoded where a node is created, `softmax_q16` of the candidates' logits at Q16 into each edge's prior (`tree::node`), value and prior from one `eval` where the searching seat decides; the rest proposed | `decision` |
| `gx-infer` | `model`, `file`, `net`, `kit`, `tool`, `mlp`, `fixed` | the `Model` trait a net implements (one seat's encoder rows in, the named heads asked for out; `Uniform`, the model with no weights); the `gxnet/2` net file, the architecture registry `Archs` and the one loader `load`, each check refused by name; a net header's encoder resolve; `mlp`: `mlp/1`, the exact integer pooled MLP over `rows/2` (its front end of `u7` features, object layer, pools, seat-shared trunk and heads); `fixed`: the integer softmax `softmax_q16` and its `exp2` table; the model kit, which any model passes; `tool`: the `gxnet` command (`inspect`, `kit`, `uniform`) ([22](22-encoders.md), [blog 24](../blog/24-one-interface-for-nets.md)). The search's composition stays `gx_search::eval::Evaluator` | `decision`, `check` |
| `gx-simd` | `level`, `gemm`, `elem`, `scalar`, `x86`, `f32` | exact integer kernels for nets (`u8` activations at most 127 by packed `i8` weights to `i32`: `gemm`, `dot`, `pack`, `requant`, `narrow`, `pool_sum`, `pool_max`, `argmax`), the scalar reference every level equals bit for bit, and the dispatch `Level` (`detect`, `cap`, `from_env`, `GX_SIMD`) chosen once per process; `x86`: the AVX2 and AVX-512 VNNI `gemm` and `dot`, and the `f32` specification compiled once per tier, the crate's only `unsafe`; `f32`: the trainer's `f32` kernels (`dot`, `gemm`, `gemm_nn`, `gemm_tn`, `axpy`, `scale`, `sum_rows`, `clamp` and their masks, own `exp` and `ln`) in one canonical order, 16 lanes unfused, the same bits at every level ([blog 24](../blog/24-one-interface-for-nets.md)) | `check` |
| `gx-train` | `param`, `layer`, `input`, `net`, `optim`, `batch`, `quant`, `export`, `corpus`, `fit`, `init` | the trainer of `mlp/1`, `std` and floats (the only crate with float arithmetic in a net's path): `param`, the parameter store (six dense layers in one flat `f32` vector, seeded splitmix64 initialisation, a weight digest); `layer`, forward and backward of dense layers, clamped ReLU, `narrow`, group pooling, the context sum and softmax cross-entropy over `gx_simd::f32`; `input`, a sample through `gx-infer`'s `mlp/1` front end (one front end for inference and training); `net`, `mlp/1`'s float shadow forward and backward with the value and policy losses; `optim`, SGD and Adam in a fixed order; `batch`, a minibatch in fixed shards reduced in shard order, so the weights are the same bits at any thread count and `Level`; `quant`, quantisation-aware training: each layer's weights rounded to `i8` at a scale chosen from them (a `requant` factor, or `softmax_q16`'s steps a doubling for a logit), the forward pass the integer net's own, gradients straight through; `export`, the rounded net as a `gxnet/2` `mlp/1` file with the integer model's `GOLD`, loaded back through `gx_infer::load`,, and the agreement report of a float pass against it; `corpus`, `gxtrain/1` files read into dense records (each refused by name: torn, another encoder or schema hash, other seats), cached under a key of the files' digests and the encoder hash; `fit`, the split by game, the targets (visit shares; the value target `outcome`, `root` or a mix), a seeded shuffle each epoch, float epochs then quantisation-aware ones, and the held-out report, run by the `gx-train fit` binary: one commit, corpus and seed give one weight digest at any thread count and level; `init`, the warm start (W1): the float checkpoint `gxtw/1` written beside each export (the weights to the bit under a header naming `mlp/1`, `rows/2`, the seats, the shifts and the weights' digest), and `fit --init` from it or from a `gxnet/2` file dequantised, each init of another architecture, seats or shifts refused by name; `fit --corpus DIR` repeated takes a window of runs ([blog 24](../blog/24-one-interface-for-nets.md)) | `check` |
| `gx-oracle` | `gorge`, `forge`, `xmage`, `phase`, `differ` | exporters to the state blob, cross-engine runs | `check` |
| | `canon`, `trace` | the canonical decision vocabulary and the parity trace ([26](26-policies.md)) | `check` |
| | `harness` | the process protocol the four harnesses share | `check` |
| `gx-server` | `session` | four-seat sessions, seats, the whole-board combat form as multi-id answers (no shortcut proposals yet); a native bot seat (`native-<baseline>`) answered in process from the seat view through `gx_policy::answer`; a hosted search seat (`search[k=v;...]`) whose tree walks with `hbot` and the program's card facts (D26) | `decision` |
| | `posed` | the adapter to the engine's posed decision and its legal list | `decision` |
| | `view` | what one seat is sent: visibility, the seat view, events, options | `view` |
| | `wire`, `json` | the message set, the JSON writer | `table` |
| | `host`, `net` | games, seat tokens, TCP lines, bot seats | `decision` |
| | `bot` | the fixed and random policies over wire messages | `decision` |
| | `real` | the bench's real-card game as a setup | `table` |
| | `record`, `table` | the game record (pins, setup, answers, leaves; append, replay, resume); tables, seats and deck checks before a session exists | `table`, `decision` |
| `gx-client` | `wasm`, `adapter`, `term` | the browser client, the gorge client adapter and the terminal client | `decision` |
| `gx-web` | `serve`, `http`, `table`, `ask`, `board`, `frames`, `out`, `demo`, `book`, `carddb`, `decks`, `files`, `lobby`, `pool`, `reference` | the reference web client's server over `gx-server` sessions; the lobby routes, the deck store (an import answers an owner token that a delete needs), the card pool a table's program is linked from (`gx-bench`, `gx-compile`) and the card facts read at run time; `demo` serves invented cards through `gx-scenario` | `decision`, `table` |
| `gx-bench` | `transition`, `suite`, `policy_cost`, `whole_game` | instruction counts per transition, whole-game real-card runs and per-decision policy cost (differenced counts) | `check` |
| `gx-run` | `botkit`, `judge`, `pair` | runners as a library: the paired harness and the bot conformance kit (`pair::run`, `pair::main_with`: the harness over a `Policies` value; `pair::record`: `pair --record DIR` and the replay that checks a `gxgame/1` record turn by turn; `pair::train`: `pair --train-record DIR`, the first-listed arm's searched decisions as a `gxtrain/1` file through a seat encoder; `pair::census`: the behaviour census, counted by replaying a record under the `Full` journal, and `pair::census_doc` its document and table; `botkit::check`: no allocation in `choose`, index in range, alone equals series, replay equals, on four fixed real decks); `judge`: a decision's candidates scored by common-world playouts, with cross-fitted regret, a reference answer and a search arm's proposal (report-only; `leaf_screen` reads it); `judge::walk`: the `regret` tool's pass over a `gxgame/1` record, checked turn hash by turn hash, judging the sampled decisions of the selected seats, `judge::doc` its `gx-regret/1` document and `judge::reduce` the table by arm and class, `judge::signals` each judged candidate's evaluator signals per seat after a settle (R2, the rows a mixer is fitted to) | `decision` |
| `gx-alloc` | `check`, `pool` | allocation sign-off, memory pools over jemalloc | `table` |

</details>

## One transition

```mermaid
sequenceDiagram
  autonumber
  participant Seat
  participant Exec as gx-core exec
  participant Act as gx-core act
  participant Emit as gx-state emit
  participant Derive as gx-view derive
  Seat->>Exec: apply(action)
  loop until a frame needs a decision
    Exec->>Act: act(event)
    Act->>Derive: probe repl_index
    Derive-->>Act: fresh bucket
    Act-->>Exec: push Replace, maybe suspend
    Act->>Emit: final events
    Act->>Derive: observe trig_index
    Act->>Emit: TriggerPend per match
  end
  Exec->>Derive: read cast_cand
  Exec-->>Seat: decision, legal list
```

`act` is the only caller of `emit` ([D4](00-decisions.md)). A `Replace` choice
suspends the op, which restarts at its pc and reads the frame's result.
`emit` journals, writes the store, sets dirty bits and bumps generations; it
never probes or derives.

A transition never rebuilds state. Its cost is proportional to the facets the
events wrote and the view entries then read while dirty. No budget is fixed:
instruction counts per transition are measured and published on the
[Benchmarks](../bench/README.md) page.

## The incremental loop

```mermaid
flowchart LR
  subgraph write[emit: write side]
    E[event kind] -->|static write-set| W[("store facets")]
    E --> D[("dirty bits,<br/>generations")]
  end
  subgraph read[derive: pull side]
    R[read view entry] --> Q{entry dirty?}
    Q -- no --> K[cached entry]
    Q -- yes --> U["refresh: ce,<br/>chars, indexes"]
    U --> K
  end
  D -.-> Q
  W --> U
```

`emit` only marks; nothing is recomputed until something reads. A read of a
dirty entry refreshes it in dependency order: `ce`, then `chars` and signatures,
then the indexes and candidate views. Under `verify`, every view is also
recomputed from nothing and compared.

## The store

```mermaid
flowchart LR
  P[("program<br/>immutable, shared")] --> G{{a game}}
  S[("store<br/>canonical rules state<br/>blob, hash, undo")] --> G
  D[("derived<br/>views, dirty bits, generations<br/>rebuilt by verify")] --> G
  G -->|fork| F["two memcpys:<br/>store + derived"]
  X[("Scratch<br/>per thread, never forked")] -.-> G
```

A game is a shared program plus two flat, pointer-free `Copy` buffers. The
store holds only rules state; `derived` holds everything computed from it.
`Scratch` is working memory owned by the caller of `step()`, outside both
([D2](00-decisions.md)). `N` is a const seat count up to 8.
The four-seat store ceiling is 128 KB ([D17](00-decisions.md)); regions, the slot
record and the byte ledger, with every total, are in [store, identity and zones](01-store-identity-zones.md#data).

![store and derived by region, at four and eight seats](img/store-map.svg)

## Cross-engine replication

```mermaid
sequenceDiagram
  participant R as reference engine
  participant X as gx-oracle harness
  participant B as gx-blob
  participant G as gaussian
  R->>X: game at decision k
  X->>B: blob k
  B->>G: import blob k
  X->>R: actions k+1..k+m
  X->>G: the same actions
  R->>X: blob k+m
  G->>B: blob k+m
  X->>B: diff both blobs
  B-->>X: differing facets
```

The reference engines are gorge, Forge, XMage and phase.rs. A divergence at
step 4,000 replays from the step-3,999 blob alone. The blob names objects by
canonical index, not by any engine's ids, and carries only rules state; see
[state blob and cross-engine replication](12-state-blob.md).

## Allocation

```mermaid
flowchart LR
  A[allocation request] --> C{"core crate?"}
  C -- yes --> N[impossible]
  C -- no --> S{"signed-off scope id?"}
  S -- no --> F[allocator fails test]
  S -- yes --> P[("memory pool<br/>over jemalloc")]
```

The core crates are `no_std` without `alloc`. Elsewhere every allocation sits
in an `alloc_scope!` listed in `alloc/signoffs.toml`; memory pools are store
slabs, search nodes, the encoder batch arena and log rings
([speed and allocation](14-speed-alloc.md)).

## Core topics

The Design menu lists every core topic, with the rules each one designs.
