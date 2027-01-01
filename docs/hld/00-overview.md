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

![Build-time crates feed gx-prog; the core crates gx-state, gx-view and gx-core consume it.](img/00-build-core-crates.svg)

The edge crates build on the core; only they may allocate, and only under a signed-off scope.

![The core crates feed the edge crates, which may allocate only under a signed-off scope; gx-alloc backs them.](img/00-edge-crates.svg)

Arrows point from a crate to the crates that use it. The three core crates form
no cycle ([D3](00-decisions.md)): `gx-state` holds the layouts, event kinds and
`emit`; `gx-view` derives views from it; `gx-core` runs frames and calls both.
Bazel builds everything; `Cargo.toml` lists dependencies for `crate_universe`
and rust-analyzer.

## Build time and run time

Crates fall in three tiers: build time makes the program, a core that never
allocates runs it, and edge crates use the core. Each tier uses only the tiers
before it.

<details>
<summary>Full numbers: build time and run time, 6 rows</summary>

| | Build time | Run time |
|---|---|---|
| Crates | `gx-front`, `gx-ir`, `gx-compile` | `gx-state`, `gx-view`, `gx-core` |
| Input | Oracle text, through [**`oracle-grammar`**](https://github.com/vishvananda/oracle-grammar) | a linked program and a seat's action |
| Output | a program: bytes | events, a decision and its legal list |
| Allocation | signed-off scopes (`front.parse`, `compile.card`, ...) | none: `no_std`, no `alloc` |
| Runs | once per Oracle update, once per card, once per game (link) | once per transition |
| Changes when | a card's text or the IR changes | never: the program is read-only |

</details>

## Module map

A rule's **home** is one row of this table plus a **mechanism**. The table lists the
modules that have a design section. Smaller modules of the tree are not in it, and each one's
doc comment names its page.

<!-- main-table -->
<details>
<summary>Full numbers: module map</summary>

| Crate | Module | Owns | Mechanisms |
|---|---|---|---|
| `gx-front` | `ogram` | Oracle text to IR through [**`oracle-grammar`**](https://github.com/vishvananda/oracle-grammar) | `front` |
| | `readings` | the selection file and the refusal list | `front` |
| | `fields` | every present field of a lowered face read or listed with a reason | `front` |
| | `lower::results` | effect index of an earlier body instruction when a body lowers (CR 608.2c) | `front` |
| `gx-ir` | `card`, `ability`, `again`, `effect`, `filter`, `cost`, `keyword`, `value`, `statics`, `arith`, `casting`, `cda`, `change`, `continuous`, `costred`, `discard`, `dmgtrig`, `each`, `enter`, `flow`, `library`, `mana`, `modal`, `pay`, `play`, `players`, `rule`, `scoped`, `shield`, `tokens`, `version` | the typed IR | `front` |
| `gx-compile` | `filter` | filter to signature clauses + residual; read-sets | `compile` |
| | `routine` | effects, costs, conditions to routines | `compile` |
| | `mech` | the parameterised keywords of a face expanded into its row: protection, landwalk, enchant, equip, fortify, devoid | `compile` |
| | `granted_protection` | a layer-6 grant of protection from a quality: the filter's id in the part (CR 702.16a, 613.1f) | `compile` |
| | `keyword` | empty module; keywords are expanded in `mech` and `layout` | `compile` |
| | `layout` | card definition layout, face tables | `compile` |
| | `class` | Class enchantment level ranges and level-up bars (CR 717.2a, 717.3) | `compile` |
| | `casting` | ways to cast a spell other than the printed one (CR 601.2b, 601.2f, 118.9, 702.34a) as the face's casting rows | `compile` |
| | `cda` | type, colour, size and ability changes (CR 604.3, 613.1d, 613.1e, 613.1f, 613.4a, 613.4b) as layer parts | `compile` |
| | `cmdr` | a commander's colour identity in program rows (CR 903.4, 903.4f) | `compile` |
| | `costred` | static abilities that change what spells and activated abilities cost (CR 601.2f, 602.2b, 118.7) as the face's cost modifier rows (`gx_prog::costmod::CostMod`) | `compile` |
| | `count` | the `arg` of a counted P/T part (CR 604.3, 613.4a, 613.4c, 107.1a): the card types, relation, zone bits and subtype a counted size or pump reads | `compile` |
| | `cycling` | abilities that work from a zone other than the battlefield (CR 702.29) as the face's ability rows | `compile` |
| | `discard` | discarding as a trigger event (CR 701.9, 603.2) as the face's trigger rows | `compile` |
| | `dmgtrig` | damage as a trigger event (CR 603.2, 120.1, 510.2) as the face's trigger rows | `compile` |
| | `effects` | continuous effects a spell or an ability makes (CR 611.2) to layer parts and an `ADD_EFFECT` | `compile` |
| | `enter` | how a permanent enters the battlefield (CR 614.1c, 614.1d, 614.12) as the face's entry rows (`gx_prog::enter::Entry`) | `compile` |
| | `family` | the census family of a compiled card, the newest pipeline family it needs | `compile` |
| | `pay` | the synthetic cost entries of payments made as an instruction resolves (CR 118.1, 608.2c) | `compile` |
| | `player_rule` | static abilities whose subject is a player (CR 402.2, 305.2, 601.3, 601.3e, 702.11c) as the face's player-rule rows | `compile` |
| | `proto` | compiling a card's `Ability::Prototype` into a `Proto` inset row (CR 719.1, 719.2, 719.5) | `compile` |
| | `replace` | a face's replacement and prevention definitions (CR 614.1, 614.1a, 615.1) as `ReplDef` rows | `compile` |
| | `rule` | rule-changing static effects, such as what may attack or block (CR 613.11, 508.1), as layer parts | `compile` |
| | `statics` | static abilities (CR 604) to layer parts | `compile` |
| | `tokens` | the token faces a card's routines create (CR 111.3, 111.4) | `compile` |
| | `walk` | every effect of a body, the nested ones included | `compile` |
| | `link` | doc comment only: a table's program is linked once in `gx-bench::real_cmdr::link` (pool, deck lists, legality word, `RealBook::of`) | `compile` |
| `gx-prog` | `op` | the op set and its 8-byte encoding | `op` |
| | `cant_have` | the keywords an effect can stop an object from having or gaining (CR 113.11) and their one-byte code | `table` |
| | `copy` | compiled copy-exception templates (`CopyExcept`, `CREATE_TOKEN_COPY_EXCEPT` operand packing; CR 707.9b) | `table` |
| | `card`, `table` | card definitions, deck facts, static tables (types, subtypes, counters, colours, names) | `table` |
| | `chosen` | the one table of the values an object keeps because they were chosen (CR 607.2, 614.12): link id, question and candidates, which values are a choice; shared by `gx-view` and `gx-core` | `table` |
| | `count` | **planned** (D28): the one bit table of a count's `arg` and `ext` words, shared by `gx-view` and `gx-compile` | `table` |
| | `filter` | filter records, clauses and read-sets | `filter` |
| | `format` | format rows (one per format; Free-for-All and two-player are columns), the legality word, deck checks (a known card, commander count, fit and pairing, deck and sideboard size, copies, legality and bans, colour identity; CR 100.2a, 903.3 to 903.5, 903.12) | `table`, `check` |
| | `mana_only` | the program's table of what restricted mana may be spent on (CR 106.6): a filter of spells, a filter of sources of abilities, other costs; class `64 + k` is row `k` ([05](05-cast-resolve.md)) | `table` |
| | `part` | what each kind of cost part is: one line per kind, which makes its number and its entry ([05](05-cast-resolve.md#cost-parts)) | `table` |
| | `player_rule` | a face's rules whose subject is a player (CR 402.2, 305.2, 601.3e, 702.11c), or spells and permanents that a rule of the game passes over (CR 701.6a, 704.5j): the kinds, whom a rule binds (`whom`: its controller, each player or each opponent), the per-face rows `Program::player_rules` reads, and the spells a `FLASH_FOR` or `CANT_CAST` row covers | `filter` |
| | `repl` | the one code table of replacement and prevention entries (CR 614.1, 615.1, 616.1): `class`, `flags`, `qual`, `filter`, `program`, `routine` and their sub-codes, shared by `gx-view` and `gx-compile` | `table` |
| | `static_cond` | the one table of static ability condition codes (`gate`; CR 611.3a): facets and zones read, wake bits, build vs layer-walk timing, index packing, negation, and combat tap reads, shared by `gx-compile`, `gx-view` and `gx-core` | `table` |
| | `touch` | what a condition, a filter or a count looks at and what a step of a payment changes, in the same words (store facets and zones), read off the row of each kind ([05](05-cast-resolve.md#the-judge); CR 601.2g, 611.3a) | `static_cond`, `filter`, `spell` |
| | `cond_tree` | one tree of "and", "or", "not" and "some player" over conditions the caller knows by number (CR 608.2c, 611.3a), of a fixed size and depth; names no condition code. Static conditions hang on it (`static_cond::COMPOUND`); see [06-layers.md](06-layers.md) "Static conditions" | `table` |
| `gx-state` | `store` | store and `derived` layouts, facets, slots, ObjRef, store records and pools | `table` |
| | `free_scan` | word-at-a-time free-bitmap scan for slot allocation | `table` |
| | `zone` | zone membership, segments and order (CR 400) | `event` |
| | `event` | event kinds, write-sets, `emit`, event batches | `event` |
| | `journal` | `NoJournal`, `Undo`, `Full`; the undo mark and mark buffer | `event` |
| | `fork` | the live-bytes fork of every store and `derived` region | `table` |
| | `play` | the play layout, the one layout the crates outside the core name (`n4`, or `n2` under the Cargo feature `two-seat`, D30): `play::store`, `play::fork`, `play::scratch`, `play::N` | `table` |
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
| | `control::cause` | the spell or ability that causes what happens now, read of the control stack ([08](08-triggers.md#what-causes-an-event)) | `check` |
| | `control::choose` | `Choose`: every player choice inside a frame | `frame`, `decision` |
| | `control::trigger` | `TriggerOrder`: putting triggers on the stack (CR 603.3) | `frame` |
| | `control::sba` | `Sba`: the state-based action loop (CR 704) | `frame`, `check` |
| | `control::ascend` | Ascend on a permanent: seat check and pre-trigger grant (CR 702.131b, 702.131d) | `check` |
| | `control::links` | The link of an exiled card to what exiled it ends: its row is freed (CR 607.2a, 400.7) | `check` |
| | `control::pairs` | A pair of creatures ends: its link row is freed (CR 702.95e, 702.26f) | `check` |
| | `control::last_attacks` | As a turn ends, marks each creature with the players in whose last turn it attacked (CR 508.1, 500.1) | `keep` |
| | `control::replace` | `Replace`: CR 616.1 order and choices, and the entry stage that asks "as this enters, choose ..." (CR 614.1c, 614.12) | `frame`, `decision` |
| | `control::combat` | `DeclareAttackers`, `DeclareBlockers`, `CombatDamage` (CR 506 to 511) | `frame` |
| | `control::combat::solver` | requirement maximum and extendability tests | `check` |
| | `control::combat::map` | proposed, not built: the attack and block maps with their facts, and the reason a pair or `DONE` is withheld ([27](27-decision-api.md)) | `check`, `decision` |
| | `control::player_rules` | the player rules a seat has now (CR 402.2, 305.2, 601.3e, 702.11c): one battlefield walk per read, behind the program's flag; other players' permanents only in a program with a rule that binds more than its controller (`rare::WIDE_RULE`) | `check` |
| | `control::monitor` | the rules monitors: what every reachable position must satisfy, checked by one hook after every `step` and `apply` of an armed thread; test builds only ([00-invariants](00-invariants.md#rules-monitors)) | `check` |
| | `control::subgame` | `Subgame`: a game inside a game (CR 728.6, 730, [15](15-everything-in.md)) | `frame` |
| | `control::rad` | the rad counters' inherent triggered ability and the rows it stages (CR 122.1i, 729.1) | `event` |
| | `control::question` | reads the payment a frame stands in, at its mana window, into a question for `judge` ([05](05-cast-resolve.md#the-judge)) | `check` |
| | `control::question::gain`, `control::activate::question::comes` | whether that payment can be finished with the life its mana abilities give, and how much each gives ([05](05-cast-resolve.md#the-judge)) | `check` |
| | `control::activate::question`, `control::cast::question` | the parts of that question that come from a seat's mana abilities and an activation's own cost, and from a cast's own cost and what helps to pay it ([05](05-cast-resolve.md#the-judge)) | `check` |
| | `control::activate::costs::event` | the one event that pays a cost part with an object, for asking and for paying ([05](05-cast-resolve.md#cost-parts)) | `event` |
| | `control::real` | real steps of a payment, made on the game inside a listing and taken back ([05](05-cast-resolve.md#real-steps-inside-a-listing)) | `frame` |
| | `control::activate::rows` | builds the packed rows of a seat's mana abilities, and says which steps they hold ([05](05-cast-resolve.md#packed-rows)) | `check` |
| | `payment::table`, `payment::step` | those rows and a position in a payment as flat records, and what a step does to them ([05](05-cast-resolve.md#packed-rows)) | `check` |
| | `payment::search`, `payment::board` | whether a play can be paid from those records, and the steps that pay it; the records of one question ([05](05-cast-resolve.md#packed-rows)) | `check` |
| | `control::question::packed` | a payment of a game as such a question, and the real steps that the records do not hold ([05](05-cast-resolve.md#packed-rows)) | `check` |
| | `control::question::offered` | whether a play that is not begun can be paid for, and so is in the list of plays ([05](05-cast-resolve.md#packed-rows)) | `check` |
| | `control::question::packed::window`, `control::pay::finish` | whether a payment under way can still be finished after an answer, with the mana abilities announced in it; and the window's list, made from that ([05](05-cast-resolve.md)) | `check` |
| | `control::question::packed::loss` | what using a mana ability takes from its player besides taps and mana, and which of it a plan of automatic payment may take ([05](05-cast-resolve.md)) | `check` |
| | `control::pay::auto` | automatic payment: the pool, the rule for sources that only tap, or the plan of the search carried out to its end ([05](05-cast-resolve.md)) | `frame` |
| | `control::activate::unit_pick` | which colours the question for one unit of a mana ability lists while a cost is paid: `judge`'s caller today ([05](05-cast-resolve.md#the-judge)) | `check` |
| | `marks` | the registry of the engine's own link ids and inherent routine ids ([01](01-store-identity-zones.md#facts-word)) | `table` |
| | `replace` | the `repl_index` probe and replacement routines (CR 614 to 616) | `index`, `op` |
| | `chosen` | the creature type or colour an entering permanent chose, as a mark on the object (CR 614.1c, 614.12, 607.2, 205.3m, 105.1) | `event` |
| | `trigger` | observe: events to triggered abilities, delayed triggers | `index` |
| | `mana` | mana pool, payment, restrictions | `op`, `check` |
| | `cost` | cost totals and payment order (CR 601.2f to h, 118) | `op`, `check` |
| | `judge` | whether a total can still be paid when an object has two uses, and a plan that pays it: a pure function over a question ([05](05-cast-resolve.md#the-judge)) | `check` |
| | `target` | target legality and rechecks (CR 115, 608.2b) | `check` |
| | `legal` | the legal list at a decision | `decision` |
| | `verify` | full recompute and compare (planned feature; not built) | `check` |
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
| `gx-log` | `log`, `replay`, `game`, `train` | event logs, replays; `gxgame/1`, a run's games as seeds and choices, and `gxtrain/1` (minor 2 records the search sight for `clair-` arms), the training record beside it | `event` |
| `gx-encode` | `schema`, `encoder`, `view`, `registry`, `rows`, `facts`, `templates`, `kit`, `kit_library` | encoders by name and schema hash: the seat view they read and `FullView`, its clairvoyant form, the registry, the reference `rows/1` and `rows/2` and `rows/3` (with `facts`, the card facts, and `templates`, static per-face ability templates read from the compiled program), the conformance kit ([22](22-encoders.md)) | `view`, `check` |
| | `vocab` | proposed, not built: the card vocabulary, a named and hashed table from a card key to a token (0 unknown, 1 outside the list) built from a run's Oracle ids, so a seat's statistics over cards mean the same at every table ([search bot](../search-bot.md#nets-the-model-contract)) | `table` |
| `gx-policy` | `seed`, `draw`, `first`, `random`, `replay`, `fixed`, `heuristic`, `registry`, `mode`, `clairvoyant`, `obs`, `hbot`, `repeat`, `watch`, `with_facts` | the `Policy` trait a bot implements, the seeded draw, the baseline policies and their registry, per-turn priority repeat detection (`repeat`); the counts of undone and repeated actions over a watched game (`watch`); the clairvoyant trait over `gx-encode`'s `FullView` and the view mode; generic observability sinks and trace v2 records ([26](26-policies.md)) | `decision` |
| `gx-scenario` | `dsl`, `run`, `ledger`, `template` | scenarios and the CR ledger | `check` |
| | `run::trials` | every decision of a run listed again with real steps tried and taken back inside the list, and from warm, emptied and zeroed `derived` ([16](16-scenarios.md#real-steps-inside-a-listing)) | `check` |
| | `known` | the runner for scenarios with known results from another source: a JSON case as a scenario, one verdict each (`passed`, `different`, `not-compiled`, `not-expressible`); the `gx-known` binary ([compliance](../compliance.md#known-results)) | `check` |
| | `vizier` | the engine side of the compliance-corpus adapter: a corpus case as an all-`oracle` scenario, its actions driven to the profile's resting points, the game read whole (`run::engine::snapshot`) into the observation; the `gx-vizier` binary ([compliance](../compliance.md)) | `check` |
| `gx-search` | `fork`, `determinise`, `tree`, `playout`, `sim`, `clair` | search; `sim` is the honest loop a seat may use: a world per simulation from `determinise`, a base-policy walk to the next searched point and one leaf score, and `playout` is the flat clairvoyant planner it replaces, which measures plumbing and cost, never strength, seats no player, and hands its rollouts the caller's printed card facts (`CardFacts`, HB8); `clair` holds the clairvoyant research settings (hands known, full peek, a played-out leaf) a harness sets through `Searcher::clairvoyant`, outside the masked contract, ceilings to measure against, never a seat | `decision` |
| | `seat` | built: the one read of the true store a search makes, cut down to what the searching seat may know (`root`; the tree and the flat search deal every world from it), and the one table of search keys (`keys`); proposed, not built: one search seat for every driver (pair arm, run file, hosted seat); the seat's five roles (`base`, `fallback`, `walk`, `settle`, `eval`); the layers that resolve the keys ([runs](../../runs/README.md#search-seat-roles-and-layers)) | `decision` |
| | `eval` | the hand-built leaf evaluator a search seat names in its `eval` role: named measurements over the searching seat's view of a world, a model of the hidden cards, the combiner and normaliser to a value per seat, the option prior ([search bot](../search-bot.md#the-leaf-evaluator)); built so far: the played leaf's seven signals read through the view (the seventh, `mana`, counts mana sources as the played leaf's `leaf_mana` does), the fixed mixer and shares (`leaf = "mix"`); the rest proposed | `decision` |
| | `batched` | coroutine leaf-batched N-seat IS-MCTS with virtual loss and belief pins | `decision` |
| | `pvs` | perfect-information Monte Carlo principal variation search (PIMC-PVS) with iterative deepening, tactical quiescence, transposition table and selective-deepening trigger | `decision` |
| `gx-infer` | `model`, `fixed`, `net`, `file`, `kit`, `tool`, `mlp`, `mlp3`, `attn`, `batch` | the `Model` trait a net implements and its integer softmax; the `gxnet/2` net file, its header's encoder resolve and the one loader; the model kit a net passes before a search loads it; `mlp/1`, the exact integer model over `rows/2` ([22](22-encoders.md)); `mlp/3`, whose per-object embeddings are kept in a direct-mapped cache in `Scratch` that equals the uncached result bit for bit and is cleared when the net's digest changes; framework-agnostic binary UDS framing and async coalescing batcher ([28](28-rl-interface-spec.md)) | `decision`, `check` |
| `gx-simd` | `level`, `scalar`, `elem`, `gemm`, `f32`, `x86` | integer and f32 kernels under a detected dispatch level; each kernel has a scalar twin it equals bit for bit, and `x86` (AVX2, AVX-512 VNNI) is the one module allowed `unsafe` | `check` |
| `gx-train` | `layer`, `param`, `quant`, `input`, `net`, `optim`, `batch`, `export`, `init`, `corpus`, `fit`, `attn`, `cards`, `mlp3`, `score`, `eval_corpus` | the native trainer: `mlp/1`'s float twin, its optimiser and batch step, export to a `gxnet/2` file the model kit accepts, and fit from a `gxtrain/1` corpus; `mlp/2`'s card tables; `mlp/3`'s parameters, quantization-aware training and export, with batched forward and backward passes that equal the per-sample ones bit for bit and one worker pool kept across batches; `score` (what nets said about recorded positions) and `eval-corpus` (the exact CPU evaluation a GPU exporter is checked against) | `check` |
| `gx-oracle` | `canon`, `trace` | the canonical decision vocabulary and the parity trace that every cross-engine run compares ([12](12-state-blob.md#cross-engine-parity), [26](26-policies.md)) | `check` |
| | `vizier` | the compliance corpus's adapter protocol, version 2: reading a language-5 case, the batch frames, the version-1 observation, refusals by kind; no engine ([compliance](../compliance.md)) | `check` |
| `gx-server` | `session` | sessions of two to four seats, any of them people (two only under the two-seat build, D30: the layout is built, no build turns it on), seats, the whole-board combat form as multi-id answers (no shortcut proposals yet); a native bot seat (`native-<baseline>`) answered in process from the seat view through `gx_policy::answer`; advice for any seat at its own decision that changes nothing (`Session::advise`); a hosted search seat (`search[k=v;...]`) whose tree walks with `hbot` and the program's card facts (D26) | `decision` |
| | `posed` | the adapter to the engine's posed decision and its legal list | `decision` |
| | `form` | proposed, not built: the codec from a decision contract answer to core steps under one undo mark, with refusal reasons ([27](27-decision-api.md)) | `decision` |
| | `view` | what one seat is sent: visibility, the seat view, events, options | `view` |
| | `wire`, `json` | the message set, the JSON writer | `table` |
| | `host`, `net` | games, seat tokens, TCP lines, bot seats | `decision` |
| | `bot` | the fixed and random policies over wire messages | `decision` |
| | `real` | the bench's real-card game as a setup | `table` |
| | `record`, `table` | the game record (pins, setup, answers, leaves; append, replay, resume); tables, seats and deck checks before a session exists | `table`, `decision` |
| | `spellbench` | clean-room SpellBench v2 two-seat (`n2`) session, redacted state projection with CR 400.7 per-viewer handles, and 21-row decision codec ([28](28-rl-interface-spec.md), [27](27-decision-api.md)) | `decision`, `view` |
| | `sbagent` | SpellBench v2 Agent Role (`gx-sbagent`): wire types, canonical JSON, NDJSON driver and built-in policies ([28](28-rl-interface-spec.md)) | `decision` |
| | `shadow` | SpellBench v2 shadow agent over `n4::Store`: per-`choose` observation stager (what the wire states past the program's card staged as until-end-of-turn effects, `observed`; `fidelity`, a field-by-field check that the staged state reads back as the observation), bidirectional candidate mapper, shadow policy and search decider; a per-game belief (`belief`) that feeds the hidden-zone redeal (`redeal`); `multidet`, a search over several redeals of one decision; a bridge for mana abilities the environment does not pay itself ([28](28-rl-interface-spec.md#4-spellbench-support)) | `decision`, `view` |
| `gx-client` | `wasm`, `adapter`, `term` | the browser client, the gorge client adapter and the terminal client | `decision` |
| `gx-web` | `serve`, `http`, `table`, `ask`, `board`, `frames`, `out`, `demo`, `book`, `carddb`, `decks`, `files`, `lobby`, `pool`, `reference` | the reference web client's server over `gx-server` sessions; the lobby routes, the deck store (an import answers an owner token that a delete needs), the card pool a table's program is linked from (`gx-bench`, `gx-compile`) and the card facts read at run time; `demo` serves invented cards through `gx-scenario` | `decision`, `table` |
| `gx-bench` | `transition`, `suite`, `policy_cost`, `whole_game`, `cmdr_set` | instruction counts per transition, whole-game real-card runs (`play`), whole-game offer dead-end checks (`offers`), the Commander table set and per-decision policy cost (differenced counts) | `check` |
| `gx-run` | `botkit`, `faults`, `inspect`, `judge`, `live_http`, `live_query`, `mistakes`, `pair`, `watched` | runners as a library: the paired harness (including `pair::pool` 4-top round-robin and random deck-pool scheduling with deterministic train/eval splits) and the bot conformance kit (`pair::run`, `pair::main_with`: the harness over a `Policies` value, with `--batch` and parallel `--record --jobs`; `botkit::check`: no allocation in `choose`, index in range, alone equals series, replay equals, on four fixed real decks); `decisions` (random-game empty-list and exec-error check); `live_query` and `live_http` (`live` query and read-only HTTP server over `<out>.live.json`); `judge`: a decision's candidates scored by common-world playouts, with cross-fitted regret, a reference answer and a search arm's proposal (report-only; `leaf_screen` reads it); `mistakes`: per-arm visible mistake and game-length counters over recorded `gxgame/1` games (report-only; `mistakes` bin); `inspect`: a recorded `gxgame/1` game opened at a decision (state, options, step, turn-hash check; `inspect` bin); `watched`: a game under `gx_policy::watch`, each finding with its board, decision and answers | `decision` |
| `gx-alloc` | `check`, `pool` | allocation sign-off, memory pools over jemalloc | `table` |

</details>

## One transition

![Sequence of one apply call from the seat through exec, act, emit and derive until a decision is posed.](img/00-apply-sequence.svg)

`act` is the only caller of `emit` ([D4](00-decisions.md)). A `Replace` choice
suspends the op, which restarts at its pc and reads the frame's result.
`emit` journals, writes the store, sets dirty bits and bumps generations; it
never probes or derives.

A transition never rebuilds state. Its cost is proportional to the facets the
events wrote and the view entries then read while dirty. No budget is fixed:
instruction counts per transition are measured and published on the
[Benchmarks](../bench/README.md) page.

## The incremental loop

![Write side: emit writes store facets and dirty bits. Read side: derive refreshes a dirty entry before returning the cached one.](img/00-emit-derive.svg)

`emit` only marks; nothing is recomputed until something reads. A read of a
dirty entry refreshes it in dependency order: `ce`, then `chars` and signatures,
then the indexes and candidate views. Under `verify`, every view is also
recomputed from nothing and compared.

## The store

![A game is the program, the store and the derived views; forking copies store and derived, never Scratch.](img/00-game-parts.svg)

A game is a shared program plus two flat, pointer-free `Copy` buffers. The
store holds only rules state; `derived` holds everything computed from it.
`Scratch` is working memory owned by the caller of `step()`, outside both
([D2](00-decisions.md)). `N` is a const seat count, 2, 4 or 8, one layout each; the two-seat build plays the two-seat layout ([D30](00-decisions.md)).
The four-seat store ceiling is 128 KB ([D17](00-decisions.md)); regions, the slot
record and the byte ledger, with every total, are in [store, identity and zones](01-store-identity-zones.md#data).

![store and derived by region, at four and eight seats](img/store-map.svg)

## Cross-engine replication

![Sequence of the reference-engine check: import a blob, replay the same actions in both engines, diff the two blobs.](img/00-oracle-diff.svg)

The reference engines are gorge, Forge, XMage and phase.rs. A divergence at
step 4,000 replays from the step-3,999 blob alone. The blob names objects by
canonical index, not by any engine's ids, and carries only rules state; see
[state blob and cross-engine replication](12-state-blob.md).

## Allocation

![Decision chart for an allocation request: impossible in a core crate, a test failure without a signed-off scope id, else the pool.](img/00-alloc-decision.svg)

The core crates are `no_std` without `alloc`. Elsewhere every allocation sits
in an `alloc_scope!` listed in `alloc/signoffs.toml`; memory pools are store
slabs, search nodes, the encoder batch arena and log rings
([speed and allocation](14-speed-alloc.md)).

## Core topics

The Design menu lists every core topic, with the rules each one designs.
