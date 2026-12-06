# Encoders: seat views to rows, by name and hash

An encoder turns what one seat may know into fixed-layout rows of numbers for an
evaluator. It is a plug-in: named, described by a schema whose hash a net file
carries, and resolved by that name and hash before a net reads a single row.

```mermaid
flowchart LR
  G[("store at a decision")]:::store --> V["seat view"]
  V --> E["encoder"]:::key
  R[("registry")]:::data -.->|by name| E
  E --> B[("blocks:<br/>rows of i32")]:::data
  B --> EV["evaluator"]
  H[("net header:<br/>name, hash")]:::data --> C{"resolve"}
  R -.-> C
  C -->|ok| EV
  C -->|refused| X["net not loaded"]
```

| Part | Where | What it is |
|---|---|---|
| schema | `gx-encode::schema` | name, version, output blocks, hidden flag; `hash()` |
| contract | `gx-encode::encoder`, `view` | `SeatEncoder` over a `SeatView`; `HiddenEncoder` over the whole `Board` |
| registry | `gx-encode::registry` | a value the edge builds; `register`, `lookup`, `list`, `resolve` |
| reference | `gx-encode::rows` | `rows/1`, a plain baseline; `rows/2`, `rows/1` then keywords, colours and relations |
| checks | `gx-encode::kit`, `gx-infer::net`, `gx-infer::file`, `gx-infer::kit` | the conformance kit; the net header and its resolve; `gx_infer::load`, the one net loader; the model kit |

## Rules designed here

None. This page homes no rule id. What a seat may know is CR 400.2 and 708.5, designed
in [12](12-state-blob.md) ("Redact") and computed by `gx-view::seat_view`; terms are in
the [glossary](../glossary.md).

## HLD

### The contract

```mermaid
flowchart TB
  subgraph seat[What a seat may read]
    SV["SeatView"] --> SE["SeatEncoder"]:::key
  end
  subgraph all[Analysis only]
    BD["Board"] --> HE["HiddenEncoder"]
  end
  BD -->|projected| SV
  SE --> O[("Out: cells, row counts")]:::data
  SE --> OP[("option rows")]:::data
  HE --> O
```

| Call | Writes | Refuses |
|---|---|---|
| `encode(view, out)` | each block's row count, and the counted rows' cells | `CellsTooSmall`, `RowsTooSmall`, `Capacity` |
| `encode_options(view, pending, out)` | one option row per legal action, in list order; returns the count | `CellsTooSmall`, `Capacity`, `NotAnswerer` |

Both write into storage the caller owns, sized from the schema: `Schema::cells()` for
the state (every block at its maximum rows), `Schema::option_cells(n)` for `n` actions.
Neither allocates. A batch driver owns one typed buffer for a whole batch, allocated once under
scope `encode.batch` and reused ([14](14-speed-alloc.md)); the encoders never take rows from an arena.

**The bytes are a function of the view alone.** After `encode`, every cell past a
block's count is 0, whatever the buffer held: a fresh buffer is all zero, and a reused
one holds the last encode's output, whose row counts say how far it reached.
`Out::set_rows` sets a count and zeroes only the rows between the new count and the
old one (an unknown count, past the bound, reads as the bound), so the cost is the
shrink alone. An option encode writes exactly the rows it returns; a reader reads that
many.

**No hashed inputs.** A seat encoder writes facts the view gives, each as a number, a bit
set, an id or a row reference: never a hash or digest of the state, of an action or of any
part of either. A hash is an input no reader can take apart, a net leans on it the most
because it separates positions best, and it can carry what the seat may not know (a digest
over a hidden card's identity distinguishes cards the redaction made equal). The kit's
permutation catches a hash over hidden cards only when the permuted cards change it; the
rule bans the whole kind.

**A seat encodes only its own decision.** `SeatView::options(pending)` refuses a
decision another seat answers (`NotAnswerer`, no row written): its legal list is that
seat's, and says how many of its hidden cards are castable. It is the only way an
encoder reads actions, so no encoder decodes a code itself.

### The seat view an encoder reads

`gx-view::seat_view` is a per-slot query, not a projected type, so `gx-encode::view`
holds the narrow read-only interface. A `SeatView` keeps its `Board` private and answers
only what its seat may know.

| Read | A seat gets |
|---|---|
| per seat | life, poison, rad, energy, designations, lands played, hand, library and graveyard sizes, mana by type, commander damage taken |
| objects | battlefield, stack, exile, command, each graveyard, its own hand, in that order |
| an object it does not know | card 0, owner, controller, public status, counters, damage, attachment |
| a decision it answers | each action decoded; any object it names becomes a list position |
| never | a slot number, another seat's decision, another hand or any library beyond its size |

A slot number is a store address. A hidden card's address can say which card it is,
so objects are named only by their position in the seat's list. Seats are relative:
0 is the viewer, then turn order.

A seat view also reads, through `attacks`, `blocks`, `stack_targets` and `stack_index`, each
attacker and what it attacks (a seat, a planeswalker or battle, or nothing once that left
combat, CR 506.4c, 508.1b), each block (509.1a), each stack object's targets in order
(601.2c) and an object's stack index (0 the top, 405.2).

A block option also names the attacker it blocks, as a list position in `Act::attacker`;
`rows/1`'s option row does not carry it, `rows/2`'s does (`attacker`). The relations are public
(declared or announced to every seat) and read the store through the view's naming only;
`tests/relations.rs` checks them against the store on real games and under the kit's
permutation. One store fact they cannot split: the targets pool holds a target of seat 0 and
an optional target left unchosen as the same word (`ObjRef::NONE`), so both read as seat 0.

A `CHOOSE` operand means what the frame that posed the decision lists, so the view reads
that frame's kind once per decision (`Pending::frame`) and decodes every action by it.
Every object operand uses one convention — slot + 16 (`gx_core::legal::operand::OBJECT_BASE`,
resolved through `gx_core::legal::operand::object_base`, shared with `gx-server`):

<details>
<summary>Full numbers: the CHOOSE operands, 7 rows</summary>

| Operand | Posed by (gx-core `control/`) | Decoded as |
|---|---|---|
| target | `Topic::Target`: `cast.rs`, `activate/targets.rs`, `trigger/targets.rs` | a seat below 16, else slot + 16: a target |
| object | `choose.rs` (hand, permanent), the legend choice in `sba.rs`, an activation's cost in `activate/costs.rs` | slot + 16 (`gx_core::legal::operand::OBJECT_BASE` via `object_base`): a subject |
| library | `choose/library.rs` (`Topic::Library`): a search's finds, a scry's or surveil's cards | the card the seat knows (its `LookAt` mark) as its card id and its place among its known copies, never a slot; `Unlisted` if unknown |
| seat | the starting-seat choice in `game.rs`, `Topic::Plain` in `resolve`, and battle-protector choices in `sba.rs` | an absolute seat, made relative |
| number | modes, X, shares; combat damage amounts (`Choose` kind `DAMAGE` in `combat/assign.rs`); yes or no; the 903.9a offer in `commander.rs`; a replacement entry in `replace.rs` | a value |
| name | `choose/name.rs` (`Choose` kind `NAME`, CR 201.4, 709.4a, 710.5, 712.16, 716.5) | for `n < S`, the `u32` card-name id at index `n` of `Pending::names` (`Program::choosable_names`) as `value`; when `Pending::name_count` (`U = Program::name_count`) is non-zero, `Options` emits the `S` shortlist rows followed by one `Named::NameRange { first: S, count: U }` row (`subject_kind = NAME_RANGE (5)`, `subject = S`, `value = U`), and a pick of name id `1 <= id <= U` submits `CHOOSE \| (S + id - 1)` |
| unknown | any other frame | names nothing listed (`Unlisted`), no value |

</details>

### Schema and hash

A schema is a name, a version, a list of blocks and one option block. A block is a
name, a list of columns (each a name and an element kind: `Num`, `Bits`, `Id` or
`Row`; the column count is the row width) and a row bound (`Fixed(n)` or `Max(n)`),
so an encoder of any layout is describable. A `Row` column carries a row reference
(`RowRef`) naming the state block its cells index, so blocks are node types and row
references their edges:

| Row reference | A cell is | `check()` refuses |
|---|---|---|
| `To(block)` | -1 or a counted row of `block` | a block that is not a state block |
| `By { by, arms }` | when the `Id` column `by` of the same row holds an arm's value, -1 or a counted row of that arm's block; any other value of `by`, no row | a `by` that is not an `Id` column of the block; no arms; a value twice |
| `None` | not a row (every kind but `Row`) | a `Row` column with `None`; a reference on any other kind |

`hash()` is FNV-1a 64 over these bytes, integers little-endian, strings as a `u32`
length then UTF-8:

<details>
<summary>Full numbers: hashed bytes in order, 11 rows</summary>

| # | Field | Bytes |
|---|---|---|
| 1 | format tag `gxenc/3\0` | 8 |
| 2 | `name` | 4 + len |
| 3 | `version` | u32 |
| 4 | `hidden` | u8, 0 or 1 |
| 5 | state block count | u32 |
| 6 | per block: `name` | 4 + len |
| 7 | per block: column count | u16 |
| 8 | per column: `name`, `elem` | 4 + len, u8 (Num 0, Bits 1, Id 2, Row 3) |
| 9 | per column: row reference | u8 tag; 0 none; 1 `To`: block name; 2 `By`: `by` name, u16 arm count, per arm i32 value and block name |
| 10 | per block: row mode, rows | u8 (0 fixed, 1 max), u16 |
| 11 | the option block, as 6 to 10 | |

</details>

Test vector (`tests/schema.rs`): name `t`, version 1, one block `a` (columns `x` Num,
`y` Bits; fixed 1), options `o` (column `c` Id; max 4), not hidden:
`0x4bfc49487f05cb54`. `rows/1` at version 4 is `0x8f2595e0fb2ef216`; `rows/2` at version 1 is
`0x583ee65cf6c69437`. There is no
pinned-hash escape: a changed layout, column name, column kind, row reference or column
order is a new version and a new hash. The one move without a version: `gxenc/3`
added the row reference (under `gxenc/2`, `rows/1` was `0x36c6c0e08873293c` and the
vector `0xe34c75f96729b585`), so every encoder hash moved once, before any net was
trained, with no output cell changed; a net written against a `gxenc/2` hash is
refused (`HashMismatch`). Version 4 then typed `rows/1`'s relative seats as row
references, a column kind change and so a new version under the same `gxenc/3` bytes
(version 3 was `0x9567b81ca9dcaef7`; a net written against it is refused the same way).
`tests/row_refs.rs` hand-writes the bytes of both reference forms.

### Registry and resolve

```mermaid
flowchart LR
  H[("name, hash,<br/>for a seat?")]:::data --> K{"name known?"}
  K -->|no| U["Unknown"]
  K -->|yes| M{"hash equal?"}
  M -->|no| X["HashMismatch"]
  M -->|yes| S{"hidden and<br/>for a seat?"}
  S -->|yes| D["HiddenForSeat"]
  S -->|no| OK["the encoder"]:::key
```

A `Registry` is a value, never a global: the edge that owns it (a server, a search
driver, a test) builds it and hands it on. `register_seat` and `register_hidden` refuse
an empty name, a duplicate, a malformed schema or a hidden flag that disagrees with the
trait, each as an error. `list` is sorted by name. `Registry::builtin()` holds `rows/1` and `rows/2`.
A downstream crate implements a trait and registers into the registry it is handed;
`tests/conformance.rs` does exactly that with `plugin/counts`. [Writing a bot](../bot-authors.md)
walks an outside author through it.

### The reference encoder

`rows/1` is an honest baseline, not a tuned feature set: what the view gives, one column
per fact. No card names or text; a card is its program card id. Version 2 adds the
`face` and `mode` columns to each option row (a land's or spell's face, a cast's
cast-as mode; 0 when the action has none), so two actions that differ only in face or
mode are two different rows. Version 3 names every column and assigns each its own
element kind under `gxenc/2`. Under `gxenc/3` its three `Row` columns name their
blocks: `attached` is `To(objects)`; the option `subject` and `target` are `By` their
kind column, `seats` for kind 1 (a relative seat) and `objects` for kind 2 (a listed
object); kinds 4 (a library card and its copy number) and 5 (a name range) are no
row. Version 4 types every relative seat as `To(seats)`, no cell changed: `active` and
`priority` in `game`, `seat` in `seats` (its own row), `zone_seat` (-1 for a shared
zone), `owner` and `controller` in `objects`. A relative seat is always a `seats` row:
the view reduces a seat mod the game's seat count (at most 8, the widest layout) and
`seats` writes one row per seat, a seat that has left the game included (its `left`
cell set), so no sentinel reaches these columns.

<details>
<summary>Full numbers: rows/1 blocks, 4 rows</summary>

| Block | Rows | Width | Columns |
|---|---|---|---|
| `game` | fixed 1 | 7 | turn, step, active, priority, seats, stack size, objects |
| `seats` | max 8 | 19 | relative seat, left, life, poison, rad, energy, designations, lands played, hand, library, graveyard, W, U, B, R, G, C, other mana, commander damage |
| `objects` | max 512 | 21 | place, zone seat, card, known, owner, controller, public status (and, in bit 15, "picked this round": the object an open APNAP round has picked, CR 101.4b), damage, types, power, toughness, mana value, commander, three (kind, count) counter cells, more counters, attached-to row |
| `options` | max 1,024 | 11 | class, subject kind and value, target kind and value, ability, face, mode, value, topic, decision kind |

</details>

`rows/2` (`rows::v2`, version 1, `0x583ee65cf6c69437`) is `rows/1`'s columns, each block's in its
order and with its bound, then what `rows/1` leaves out: an object's colours and keywords,
which decide combat, and the public relations, each written both ways. As a row reference, so
a graph or attention model can follow it; and as a count on the row it points at, so a pooled
model, which sums rows and cannot follow a reference, still sees it. `rows/1` stays registered,
unchanged. Keywords are two `Bits` columns over the 02-signature keyword list (48 bits, bit
order of `gx_view::chars::kw::NAMES`); `tests/rows2.rs` pins a digest of those names, so a
changed list fails there and becomes a new version. Stack targets are an edge block, not a
fixed number of target columns: a stack object has any number of targets (a run holds up to
32), and a seat is as often a target as an object, so one row per (object, target) with a
`By` reference holds every case and costs nothing when the stack is empty; its bound is the
widest layout's whole targets pool (640), so it never overflows. Left out on purpose: "can
block this attacker" counts (evasion is a rules question, not a view read), turn-local
history, and card identity beyond `card`.

<details>
<summary>Full numbers: what rows/2 adds, 5 rows</summary>

| Block | Rows | Width | Added columns |
|---|---|---|---|
| `seats` | max 8 | 21 | `attackers` (creatures attacking this seat itself), `targeted` (stack-target entries naming it) |
| `objects` | max 512 | 30 | `colours` (bits W U B R G, colourless, multicoloured), `keywords` and `keywords_hi` (keyword bits 0 to 31 and 32 to 47), `attack_kind` (0 not attacking, 1 a seat, 2 a listed permanent, 3 what it attacked left combat) and `attacks` (`By` it), `blocking` (`To(objects)`: the first attacker it blocks in block order, -1 none), `blockers` (creatures blocking it), `stack_index` (0 the top, -1 off the stack), `targeted` (stack-target entries naming it) |
| `targets` (new) | max 640 | 4 | `source` (`To(objects)`: the stack object), `index` (its target order), `kind` and `target` (`By` kind: 1 a seat, 2 a listed object, 3 an object that left or that the seat does not list) |
| `options` | max 1,024 | 12 | `attacker` (`To(objects)`: the creature a block option blocks; -1 for every other action) |

</details>

The option audit, for options that name more than their row carries: a block names its
blocker and its attacker (now both); an attack its attacker and target; a convoke or improvise
payment its permanent and pip; an order its trigger's source. Two decisions carry their second
object in the decision, not in any one option, and neither row writes it: a combat damage
amount (the blocker the amount goes to, in the `CombatDamage` frame) and a target choice (the
spell or ability choosing, on the stack). Both are a future column of the decision, not of an
option. A choice of several objects is posed one pick at a time (a `Choose` frame's `picked`);
the picks so far reach a row only in an open APNAP round (`status` bit 15).

### Conformance kit

```mermaid
flowchart LR
  P[("real position")]:::store --> A["encode seat s"]
  P --> PM["permute others'<br/>hidden cards"]
  PM --> B["encode seat s"]
  A --> Q{"same bytes?"}:::key
  B --> Q
  Q -->|no| F["fail: a leak"]
  PM --> RS["restore store"]
```

`gx_encode::kit` is public test support. It first checks that the test binary installed
the checking allocator (one allocation must be counted). Then, for every seat of a
position: one whole buffer whatever it held (a fresh encode, two into garbage, one into
a buffer carried from the previous seat), bounds (counts within each block's bound,
every cell past a count 0, nothing past the schema, row references in their blocks),
the too-small errors, the refusal
for every seat that does not answer, one option row per legal action, the decode (each
object an action names resolves back, through the kit's own walk of the listed zones,
to the slot its code names; an object choice names a listed object), no allocation
(armed), and hidden information.

The hidden-information check permutes every card the viewer does not know: per owner,
the identities of all its hidden cards, in any zone (other hands, every library, a
face-down object in a listed zone), shuffled among their slots, as a shuffle does
([D20](00-decisions.md)), and the hidden order of each hand and library. Given
`kit::Chars`, it rebuilds `chars` for the permuted store, so a leak through `chars`
shows too. A seat encoder's state and option bytes must not change. A hidden encoder is
the negative control: the same permutations must change its output.

`tests/conformance.rs` runs the kit at 24 sampled decisions per four-seat Commander
game of real cards (`gx-bench::real_cmdr`'s decks), every seat, over `rows/1`, `rows/2`, the
plug-in and the test hidden encoder. It plays seeds from 11, in order, until every
required kind of position has been seen (the four topics `Plain`, `Target`, `Announce`
and `StateBased`, a stack, an activation, a non-priority decision, a board of eight
permanents), and fails naming every kind still unseen if sixteen games do not show them.
A second test plays one game past its first departure (seed 54 loses a seat on turn 45)
and runs the kit over `rows/1` at eight positions after it; `tests/rows2.rs` does the same for
`rows/2` and checks every cell `rows/2` adds against the view on real games.

<details>
<summary>Full numbers: one conformance run of one game, 3 rows</summary>

| Encoder | Views | Option lists | Permutations | Cards moved | Changed |
|---|---|---|---|---|---|
| `plugin/counts` | 96 | 24 | 288 | 90,742 | 0 |
| `rows/1` | 96 | 24 | 288 | 90,742 | 0 |
| `test/omniscient` (hidden) | 96 | 24 | 288 | 90,742 | 96 |

</details>

Each seat encoder also got 144 refusals and decoded 105 actions back to their codes. The
test policy activates abilities; these decks pose no activation cost choice in the
sampled games, so `tests/view_fixes.rs` runs the kit over one on a hand-built frame.
`the_kit_permutes_hidden_objects_in_listed_zones` narrows a graveyard card's known mask
to its owner: a view that shows that card's id, or reads its `chars`, fails there.

### Net header

`gx-infer::net::NetHeader { format, encoder, encoder_hash }` is the header contract,
types only. `resolve(&registry, for_seat)` refuses another header format and the three
registry refusals; `resolve_seat` returns the `SeatEncoder` a seated net encodes with. `NET_FORMAT` is 2: the
`gxnet/2` file (`gx-infer::file`) carries the header in its `ENC ` section, and
`gx_infer::load(bytes, &registry, &archs)` resolves it for a seat; the hash is never optional.

### Model kit

`gx_infer::kit::check(&model, &schema, &more)` is to a model what the conformance kit is
to an encoder: public test support a downstream crate runs over its own model or net
file. It evaluates the kit's two fixed observations (`kit::fixed`) and the caller's
(real games' rows), asking for every head, and fails with a named `kit::Check`.

<details>
<summary>The kit's checks: 7 rows</summary>

| Check | What the kit does | Fails as |
|---|---|---|
| schema | the model's encoder name and hash equal the schema's; each observation passes `Obs::check` (one count per block, within its bound or equal to a fixed one; state cells every block at its maximum; `n` within the option bound; whole option rows, at least `n`) | `Schema`, `Obs` |
| no allocation, clock or panic | the checking allocator is installed; every `eval` and `eval_batch` runs armed with unwinding caught; a valid observation is never refused; a clock shows as two calls that differ | `Allocator`, `Alloc`, `Panic`, `Refused` |
| nothing past a row count | each observation again with every cell past a block's count, every option row past `n`, the output and the scratch holding garbage (two patterns): the heads' own cells (a per-seat or fixed head's all, an option head's first `n`) unchanged | `PastRows` |
| shares sum to the pot | each `Shares` head's own cells sum to 65,536 | `Pot` |
| seats rotate | cell `r` of a per-seat head belongs to row `r` of the `seats` block (`rows/1`: relative seat `r`, the viewer first, then turn order); for each `k` in `1..m` (`m` the block's count, at most the head's length) row `r` takes row `(r + k) mod m` whole, the `seat` column included and no other block changed, and cell `r` must equal the original's cell `(r + k) mod m`, within 1 for a `Shares` head (its remainder goes by row) | `Rotation` |
| batch invariance | `eval_batch` of the garbage observations, in order and reversed: each row equals its observation alone | `Batch` |
| golden digests | a net whose `GOLD` section is present: the fixed observations' outputs (every head's own cells, FNV-1a 64 over their little-endian bytes) have its two digests; `Report::gold` says whether one was checked | `Gold` |

</details>

The fixed observations are a format, so another language reproduces them: a fixed block
holds its count, a bounded one `bound.div_ceil(2)` rows for observation 0 and
`bound.div_ceil(4)` for 1 (options likewise); cells, block by block then the option rows,
come from the LCG `x = x * 6364136223846793005 + 1442695040888963407` (wrapping, seeded
`0x9E3779B97F4A7C15 * (k + 1)`, stepped before each cell) as `((x >> 33) % 17) - 1`, and
cells past a count are 0. `GOLD` is an optional `gxnet/2` section (count `u16` 2, then two
`u64`), read into `ModelInfo::gold` and checked by the kit, never at load; a file without
it still loads, and `kit::gold(&model, &schema)` computes the digests a writer stores. The
kit passes `Uniform` and a model registered from a test crate (`tests/kit.rs`), and fails
planted faults by name: a read past the row counts, a batch row unlike its observation
alone, shares one short of the pot, and a share moved to the viewer's row.

### Net tools

Two commands read the net track's formats for a person or a trainer outside the tree, each
refusal printed by its Rust name. `cargo run -p gx-infer --example gxnet --` (`gx_infer::tool`):
`inspect FILE` prints the fixed part, the section table, the header, the heads, the layers and
`GOLD`, then whether `load` builds it (`Format(..)`, `Digest`, `Encoder(..)`, `Arch`, `Head`,
`Shape`); `kit FILE` runs the model kit and prints each fixed observation's row counts and the
FNV-1a 64 digests of its state cells, option cells and outputs (a failure as `kit: failed
<Check>`), the numbers another language's reader reproduces; `uniform SEATS FILE [ENCODER]`
writes a `Uniform` net with its `GOLD` section. `tool::run` takes the encoder and
architecture registries, so a crate with its own wraps the same command.
`cargo run -p gx-log --example gxgame -- inspect FILE` (`gx_log::game::inspect`) prints a
`gxgame/1` record's identity (commit, cards, source, cap, each seat's arm and deck digest), its
games by end, decisions, turn hashes, bytes a game and a torn tail (`Format`, `Major`,
`Header`, `Frame(n)`).

## LLD

| Measure | Value |
|---|---|
| read-set | slots, zone order and headers, seat records, the seat header, turn plan, commander damage; `chars` when pulled |
| write-set | the caller's buffers only; nothing in the store |
| cost, state and options | `rows/1`: 11,292 instructions per unit, 33 objects, turn 16 (one-off, Callgrind, release; 11,619 before the zone offset table). `rows/2`: 21,922 per unit at 40 objects and 5 options, turn 16 of seed 11, the view built each unit (one-off, Callgrind, release, 200 units less none), where `rows/1` is 18,901 (+16%; measured at `f450dd3dc`, the rows/2 chunk before its rebase onto `side/nets`) |
| cost, the proposed `encode_rows` row | 13,402 before these fixes; re-measured when the row lands |
| allocations | none: armed in the kit and the bench |

`SeatView::new` sums the listed zones' lengths once into a table of zone offsets: the
object count is its last entry, and an object an attachment or an action names is its
zone's offset plus its index in that one zone, not a walk of every listed zone.

## How the reference engines do it

gorge, prior art: an agent is (policy, encoder, net). Its encoder carries a schema of
five fixed widths and a hidden flag with an FNV-1a hash
([`schema.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/encoder/schema.go#L13)),
a global registry that panics on a duplicate
([`registry.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/encoder/registry.go#L18)),
and a determinism kit over hand-built views
([`encodertest.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/encoder/encodertest/encodertest.go#L1)).
Verdict: partial. Its option encoding is tied to one net layout, nothing outside the
built-ins registers, and no test permutes hidden cards.

<details>
<summary>Full numbers: gaussian against gorge, 6 rows</summary>

| Point | gorge | gaussian |
|---|---|---|
| shape | five fixed widths | named blocks with kinds and row bounds |
| old nets | a pinned hash per built-in | none: no old nets, no escape hatch |
| registry | global, panics | a value, typed errors |
| hidden input | a flag and an optional diagnostic argument | a separate trait over the whole board |
| options | one layout's option record | rows of the schema's option block |
| hidden-information test | none | permutation on real games, with a negative control |

</details>

Forge, XMage and phase.rs: absent; none defines a pluggable encoder contract.

## Scenarios

None: no rule is designed here. The tests are `gx-encode` `tests/schema.rs` (the
byte order and test vector), `tests/registry.rs` (refusals, order, resolve),
`tests/view_fixes.rs` (a reused buffer, another seat's decision, operands by frame, on
hand-built stores), `tests/choose_name.rs` (`Choose` kind `NAME`, one option row per
name with its name id as `value`), `tests/conformance.rs` (the kit on real games, the plug-in path,
a hidden object in a listed zone), `tests/relations.rs` (the view's relations against the
store and under the permutation), `tests/rows2.rs` (`rows/2`'s pins and cells) and `gx-infer`
`tests/net_header.rs` (each header refusal).

## References

- [12 state blob](12-state-blob.md): redaction and the seat view agreement.
- [14 speed and allocation](14-speed-alloc.md): edge pools and the encoder batch.
- [17 wire protocol](17-wire-protocol.md): the decisions a seat is asked.
- [State encoding](../state-encoding.md): exact `SeatView`, `FullView` and `rows/1` field tables and worked encoding example.
- [26 policies](26-policies.md): the `Policy` and `ClairvoyantPolicy` traits that read `SeatView` and `FullView`.
