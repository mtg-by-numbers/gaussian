# Encoders: seat views to rows, by name and hash

An encoder turns what one seat may know into fixed-layout rows of numbers for an
evaluator. It is a plug-in: named, described by a schema whose hash a net file
carries, and resolved by that name and hash before a net reads a single row.

![overview](img/22-overview.svg)

| Part | Where | What it is |
|---|---|---|
| schema | `gx-encode::schema` | name, version, output blocks, hidden flag; `hash()` |
| contract | `gx-encode::encoder`, `view` | `SeatEncoder` over a `SeatView`; `HiddenEncoder` over the whole `Board` |
| registry | `gx-encode::registry` | a value the edge builds; `register`, `lookup`, `list`, `resolve` |
| reference | `gx-encode::rows` | `rows/1`, a plain baseline; `rows/2`, `rows/1` then keywords, colours and relations; `rows/4`, `rows/2` with stable card keys |
| checks | `gx-encode::kit`, `gx-infer::net`, `gx-infer::file`, `gx-infer::kit` | the conformance kit; the net header and its resolve; `gx_infer::load`, the one net loader; the model kit |

## Rules designed here

None. This page homes no rule id. What a seat may know is CR 400.2 and 708.5, designed
in [12](12-state-blob.md) ("Redact") and computed by `gx-view::seat_view`; terms are in
the [glossary](../glossary.md).

## HLD

### The contract

![The contract](img/22-the-contract.svg)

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
`0x583ee65cf6c69437`; `rows/4` at version 1 is `0xc8ae553f1a3e7d91`. There is no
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

![Registry and resolve](img/22-registry-and-resolve.svg)

A `Registry` is a value, never a global: the edge that owns it (a server, a search
driver, a test) builds it and hands it on. `register_seat` and `register_hidden` refuse
an empty name, a duplicate, a malformed schema or a hidden flag that disagrees with the
trait, each as an error. `list` is sorted by name. `Registry::builtin()` holds `rows/1`, `rows/2`
and `rows/4`.
A downstream crate implements a trait and registers into the registry it is handed;
`tests/conformance.rs` does exactly that with `plugin/counts`. [Writing a bot](../bot-howto.md)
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

`rows/4` (`rows::v4`, version 1) is `rows/2` with the same blocks, widths and bounds, and the
card's **key** where `rows/2` writes the card's number in the linked program: the `objects`
column `card` (named `card_key`) and the subject of an option that names a library card. A
program numbers its cards densely over one game's decks, so a card's number differs between
pairings; its key (`gx_encode::facts::card_key`, 31 bits hashed from the Oracle id, never 0) does
not. The key is looked up from the number the view already fenced, so a card the seat does not
know has key 0, and so has a token. The keys travel with the card facts attached to the view
(`CardFacts::with_keys`); without them every key is 0. A training record takes it with
`pair --train-encoder rows/4`. (`rows/3` is a feature set over `rows/2`'s cells, not an encoder.)

### Conformance kit

![Conformance kit](img/22-conformance-kit.svg)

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

## Built today: the rows/1 layout

![What a seat sees, rows/1 and the canonical record](img/22-built-today.svg)

What `gx-encode` builds today, by the code at HEAD: the masked `SeatView` and its unmasked `FullView` (analysis only), packed into fixed-layout `i32` rows under a versioned schema hash, and how the same decision reaches a canonical record for parity runs. The design above is the contract; this section is its one built instance.

### What a seat sees

The contract, registry and conformance kit are designed above; redaction rules are in [12 state blob](12-state-blob.md). This section documents the exact `SeatView`, `Pending` and `rows/1` layout built by [`crates/gx-encode/src/view.rs`](../../crates/gx-encode/src/view.rs) and [`crates/gx-encode/src/rows.rs`](../../crates/gx-encode/src/rows.rs) today.

`SeatView::new` borrows a read-only `Board` ([`view/board.rs`](../../crates/gx-encode/src/view/board.rs)). The zone-offset table is built on the first read of a count or a position (`SeatView::offs`, a `OnceCell`), so a view dropped without one reads no zone header; it spans at most `LISTED = 4 + MAX_SEATS + 1` (`13`, [`view.rs`](../../crates/gx-encode/src/view.rs)) zones in fixed order: battlefield, stack zone, exile, command zone, every seat's graveyard (viewer first, then turn order), and the viewer's own hand. Seats are always reported relative to the viewer (`0` is the viewer, then turn order), and objects are named only by their `0`-based list position `at`, never by store slot number.

Per-seat visibility follows one rule (`gx_view::seat_view::sees`, [`crates/gx-view/src/seat_view.rs`](../../crates/gx-view/src/seat_view.rs), CR 400.2 and 708.5): a seat knows a live object's identity if and only if its bit is set in `Slot.known`.

- **Own hand and public zones:** `ZoneMove` sets `known` to all seats in public zones and to the owner in hand; `Reveal` and `LookAt` set the viewing seats' bits.
- **Opponents' hands and every library:** Never listed in `SeatView::objects()`. Each appears only as a card count in `SeatFacts` (`hand`, `library`). During a `Topic::Library` choice (search, scry, surveil), [`view/library.rs`](../../crates/gx-encode/src/view/library.rs) exposes a card only if `seat_view::sees` is true for that slot, encoded as `Named::Card { card, nth }` (program card id plus `0`-based index among known copies of that card in the library), never a slot; unknown library slots become `Named::Unlisted`. Every other action on a card of a library or another hand (a cast, a land, an activation, a pick) is named in the same way.
- **Keywords and colours:** `Object.keywords` is `chars::keywords` after layer 6 and `Object.colours` is `chars::colours` after layer 5 (CR 613.1e, 613.1f), each when the seat knows the object (or it is face down on the battlefield or the stack, below) and `chars` is current; `SeatFacts.commander_casts` is the most casts from the command zone of one of the seat's commanders (CR 903.8). `rows/1` reads none of the three: they are the seat view's, for a policy.
- **Face-down and hidden objects in listed zones:** `TurnFaceDown` narrows `known` to the controller (a card exiled face down for another player to look at: to that player, not its owner, CR 406.3). When `known` is false ([`view/object.rs`](../../crates/gx-encode/src/view/object.rs)), `card` is `seat_view::UNKNOWN_CARD` (`0`), `commander` is `false`, `chars` fields (`types`, `keywords`, `colours`, `power`, `toughness`, `mana_value`) are `0` except on a face-down permanent or spell (`seat_view::public_chars`, CR 708.2, 708.4), whose face-down characteristics as effects modify them (a plain face-down creature reads a 2/2 creature with no colour, keyword or mana value) are public, and `status` is masked with `seat_view::PUBLIC_STATUS` (`tapped`, `face_down`, `phased_out`, `token`, `copy`, `sick`, `attacking`, `blocking` — `flipped` and `transformed` are hidden).

#### Sizes and versioning

`rows/1` (`ROWS_1`, [`rows.rs`](../../crates/gx-encode/src/rows.rs)) packs every block as contiguous `i32` cells (4 bytes each) in caller-owned `Out { cells, rows }` storage, zeroing only shrunk tails via `Out::set_rows` ([`encoder.rs`](../../crates/gx-encode/src/encoder.rs)). Total state capacity is `ROWS_1.cells() = 1 * GAME_W + MAX_SEATS * SEAT_W + MAX_OBJECTS * OBJECT_W = 7 + 152 + 10,752 = 10,911` `i32` cells (`43,644` bytes) plus `3` `u16` block row counts (`6` bytes). Option capacity for `n` legal actions is `ROWS_1.option_cells(n) = n * OPTION_W = 11 * n` `i32` cells (`44 * n` bytes), capped at `gx_core::legal::LIST = 1,024` rows (`11,264` cells, `45,056` bytes).

<!-- main-table -->

| Block | Row bound (constant) | Width (constant) | Max cells (`i32`) | Max bytes | Engine source |
|---|---|---|---|---|---|
| `game` | Fixed `1` | `7` (`GAME_W`) | `7` | `28` | `TurnPlan`, `seat_fields`, stack zone length, `SeatView::object_count` |
| `seats` | Max `8` (`MAX_SEATS`) | `19` (`SEAT_W`) | `152` | `608` | `Seat` records, `seat_fields[4]`, zone lengths, `cmd_damage` |
| `objects` | Max `512` (`MAX_OBJECTS`) | `21` (`OBJECT_W`) | `10,752` | `43,008` | Listed `Slot`s, `seat_view::sees`, pulled `chars` (when supplied) |
| `options` | Max `1,024` (`legal::LIST`) | `11` (`OPTION_W`) | `11,264` | `45,056` | `Pending` (`Decision`, `codes`) decoded via `SeatView::options` |

Schema versioning is stamped by `Schema::hash()` ([`schema.rs`](../../crates/gx-encode/src/schema.rs)): FNV-1a 64 over `HASH_FORMAT = b"gxenc/3\0"`, `name`, `version` (`ROWS_1.version = 4`), `hidden`, and every block's name, column names, `Elem` kinds (`Num=0`, `Bits=1`, `Id=2`, `Row=3`), row references, and row bounds. For `rows/1` version `4`, the pinned digest is `0x8f2595e0fb2ef216` ([`tests/schema.rs`](../../crates/gx-encode/tests/schema.rs)). Every net file carries `NetHeader { format, encoder, encoder_hash }` ([`crates/gx-infer/src/net.rs`](../../crates/gx-infer/src/net.rs)), checked by `Registry::resolve` ([`registry.rs`](../../crates/gx-encode/src/registry.rs)) against the registered schema before evaluation; any mismatch returns `Unknown`, `HashMismatch`, or `HiddenForSeat`.

<details>
<summary>Full numbers: SeatView, Pending and rows/1 fields, 63 rows</summary>

| Block / struct | Col / field | Rust type | `Elem` | Source and notes |
|---|---|---|---|---|
| `game` | `turn` | `u32` | `Num` | `TurnPlan.turn_no` |
| `game` | `step` | `u8` | `Id` | `TurnPlan.cursor` (`gx_core::control::step::id`, `0..=11`) |
| `game` | `active` | `u8` | `Row` | `seat_fields[2]`, relative to viewer (`To(seats)`) |
| `game` | `priority` | `u8` | `Row` | `seat_fields[3]`, relative to viewer (`To(seats)`) |
| `game` | `seats` | `usize` | `Num` | `seat_fields[0]` (layout `N` while `0`), capped at `MAX_SEATS` |
| `game` | `stack` | `usize` | `Num` | `zone::stack(n)` length |
| `game` | `objects` | `usize` | `Num` | `SeatView::object_count()` (`offs[nz]`) |
| `seats` | `seat` | `u8` | `Row` | `SeatFacts.rel` (`0` = viewer, then turn order; `To(seats)`) |
| `seats` | `left` | `bool` | `Bits` | bit `abs & 7` of `seat_fields[4]` (left mask) |
| `seats` | `life` | `i32` | `Num` | `Seat.life` |
| `seats` | `poison` | `u16` | `Num` | `Seat.poison` |
| `seats` | `rad` | `u16` | `Num` | `Seat.rad` |
| `seats` | `energy` | `u16` | `Num` | `Seat.energy` |
| `seats` | `designations` | `u8` | `Bits` | `Seat.designations` (monarch, initiative, city's blessing, enduring story) |
| `seats` | `lands_played` | `u8` | `Num` | `Seat.lands_played` |
| `seats` | `hand` | `u16` | `Num` | `zone::hand(abs)` length |
| `seats` | `library` | `u16` | `Num` | `zone::library(abs)` length |
| `seats` | `graveyard` | `u16` | `Num` | `zone::graveyard(abs)` length |
| `seats` | `mana_w` | `u16` | `Num` | sum of white mana cells in `Seat.mana_pool` |
| `seats` | `mana_u` | `u16` | `Num` | sum of blue mana cells in `Seat.mana_pool` |
| `seats` | `mana_b` | `u16` | `Num` | sum of black mana cells in `Seat.mana_pool` |
| `seats` | `mana_r` | `u16` | `Num` | sum of red mana cells in `Seat.mana_pool` |
| `seats` | `mana_g` | `u16` | `Num` | sum of green mana cells in `Seat.mana_pool` |
| `seats` | `mana_c` | `u16` | `Num` | sum of colourless mana cells in `Seat.mana_pool` |
| `seats` | `mana_other` | `u16` | `Num` | mana cells outside the six types |
| `seats` | `commander_damage` | `u8` | `Num` | max entry in `cmd_damage[abs*2*n..(abs+1)*2*n]` (CR 903.10a) |
| `objects` | `place` | `Place` (`u8`) | `Id` | `Battlefield=1`, `Stack=2`, `Exile=3`, `Command=4`, `Graveyard=5`, `Hand=6` (`Library=7` in `FullView` only) |
| `objects` | `zone_seat` | `Option<u8>` | `Row` | relative seat for graveyard/hand/library (`To(seats)`); `-1` for shared zones |
| `objects` | `card` | `u16` | `Id` | `Slot.card` if `known`, else `UNKNOWN_CARD` (`0`) |
| `objects` | `known` | `bool` | `Bits` | `seat_view::sees(&slot, viewer, n)` (`1` or `0`) |
| `objects` | `owner` | `u8` | `Row` | `Slot.owner()`, relative to viewer (`To(seats)`) |
| `objects` | `controller` | `u8` | `Row` | `Slot.controller()`, relative to viewer (`To(seats)`) |
| `objects` | `status` | `u16` | `Bits` | `Slot.status & seat_view::PUBLIC_STATUS`, plus `seat_view::PICKED_ROUND` (bit 15) on an object the open APNAP round has picked so far (CR 101.4b): read from the top `Choose` frame's pick set, only for an object the seat lists, so a pick from a hidden zone names nothing (CR 101.4a) |
| `objects` | `damage` | `u16` | `Num` | `Slot.damage` |
| `objects` | `types` | `u16` | `Bits` | `chars::types` when `known` or `public_chars`, and `chars` pulled, else `0` |
| `objects` | `power` | `i16` | `Num` | `chars` power when `known` or `public_chars`, on battlefield, and `chars` pulled, else `0` |
| `objects` | `toughness` | `i16` | `Num` | `chars` toughness when `known` or `public_chars`, on battlefield, and `chars` pulled, else `0` |
| `objects` | `mana_value` | `u8` | `Num` | `chars` mana value when `known` or `public_chars`, and `chars` pulled, else `0` |
| `objects` | `commander` | `bool` | `Bits` | `known && (Slot.cmdr & 3 != 0)` (CR 903.3) |
| `objects` | `counter0_kind` | `u8` | `Id` | `Slot.counters_0 & 0xff` when count non-zero, else `0` |
| `objects` | `counter0_count` | `u32` | `Num` | `Slot.counters_0 >> 8` |
| `objects` | `counter1_kind` | `u8` | `Id` | `Slot.counters_1 & 0xff` when count non-zero, else `0` |
| `objects` | `counter1_count` | `u32` | `Num` | `Slot.counters_1 >> 8` |
| `objects` | `counter2_kind` | `u8` | `Id` | `Slot.counters_2 & 0xff` when count non-zero, else `0` |
| `objects` | `counter2_count` | `u32` | `Num` | `Slot.counters_2 >> 8` |
| `objects` | `more_counters` | `bool` | `Num` | `Slot.spill != zone::END` ([`view/object.rs`](../../crates/gx-encode/src/view/object.rs); `1` only when counters spilled past the three inline kinds) |
| `objects` | `attached` | `Option<u16>` | `Row` | list position `at` of resolved `Slot.attached`, else `-1` |
| `options` | `class` | `u8` | `Id` | `Act.class` (`gx_core::legal::class`) |
| `options` | `subject_kind` | `i32` | `Id` | `Named` tag: `0` none, `1` seat, `2` object, `3` unlisted, `4` card |
| `options` | `subject` | `i32` | `Row` | `-1` (none/unlisted), relative seat, object `at`, or `card \| (nth << 16)` |
| `options` | `target_kind` | `i32` | `Id` | `Named` tag for `Act.target` (same tags as `subject_kind`) |
| `options` | `target` | `i32` | `Row` | value for `Act.target` (same encoding as `subject`) |
| `options` | `ability` | `u8` | `Id` | `Act.ability` (index for `MANA` and `ACTIVATE`, else `0`) |
| `options` | `face` | `u8` | `Id` | `Act.face` (land or cast face, `0` main, `1` modal back) |
| `options` | `mode` | `u8` | `Id` | `Act.mode` (`cast_as` mode, `TURN_FACE_UP` for face-up special action, else `0`) |
| `options` | `value` | `i32` | `Num` | `Act.value` (number, trigger row, combat row, `0` for `DONE`, `1` for `Abandon`, else `-1`) |
| `options` | `topic` | `Topic` (`u8`) | `Id` | `Pending.topic` (`0..=9`) |
| `options` | `decision_kind` | `DecisionKind` (`u8`) | `Id` | `Pending.kind` (`0..=5`) |
| `Pending` | `kind` | `DecisionKind` | — | `Decision.kind` ([`control/mod.rs`](../../crates/gx-core/src/control/mod.rs)) |
| `Pending` | `topic` | `Topic` | — | `Decision.topic` ([`control/kind.rs`](../../crates/gx-core/src/control/kind.rs)) |
| `Pending` | `answerer` | `u8` | — | `Decision.answerer` (CR 724.5; must equal `SeatView::seat()`) |
| `Pending` | `frame` | `u16` | — | `Decision.frame` (control-stack offset of posing frame) |
| `Pending` | `codes` | `&[u32]` | — | legal list from `gx_core::legal::posed` / `enumerate` |

</details>

### How option codes map to positions

At every decision, `gx-core::legal` enumerates legal `u32` action codes (`class << 24 | operand`, [`crates/gx-core/src/legal.rs`](../../crates/gx-core/src/legal.rs)) in strictly ascending canonical legal order. Because `class::PASS = 0x00` is the lowest class byte, pass is always index `0` of a priority decision. A policy returns a `u16` index `i` in `0..p.codes.len()`, and `gx_policy::answer` clamps any out-of-range answer to the last legal index (`clamp`, [`crates/gx-policy/src/lib.rs`](../../crates/gx-policy/src/lib.rs)).

No encoder or fair policy decodes raw `u32` action codes to store slots. Instead, `SeatView::options(&p)` ([`view.rs`](../../crates/gx-encode/src/view.rs)) first rejects any decision whose `answerer` is not the viewer (`EncodeError::NotAnswerer`), reads the posing frame once to determine `Operand` ([`view/act.rs`](../../crates/gx-encode/src/view/act.rs)), and returns an [`Options`](../../crates/gx-encode/src/view/options.rs) handle over `p.codes`. Each `Options::get(i)` or `Options::iter()` entry decodes `p.codes[i]` to an `Act` in the exact same list order `i`, replacing every store slot with its list position `Named::Object(at)` via `SeatView::position` (a zone-table lookup and a zone scan; after four misses the view builds a slot-to-position table once and reads that), every seat with `Named::Seat(rel)`, and every known library slot with `Named::Card { card, nth }`.

`SeatView::posing_context(&p)` ([`view/extra.rs`](../../crates/gx-encode/src/view/extra.rs)) says what the decision is for, beside its source object and cursor: `min` and `max`, the picks a `Choose` pick list still needs and allows, clamped to the open candidates as the client wire's are (`gx_core::control::choose::bounds`, CR 609.3; `1`, `1` for the legend rule's keep; `0`, `0` with no pick list), and `role`, what a pick does to what it names (`gx_core::control::choose::PickRole`: `Take`, `Keep`, `Lose`, `Bottom`, `Graveyard`, `Order`, `Pile`, `Pay`, else `None`). The role comes from the posing frame's kind and stage and, for a `Choose` frame, its kind and the frame it delivers to; a library pick inside a resolution (scry, surveil, search, look, manifest dread) also reads the suspended instruction and its state word, so it needs the program attached with `SeatView::with_program` and is `None` without one. No row writes these yet (#6263). The source of a choice a replacement poses is the object that enters, for a choice of its own (CR 614.12), else the source the offered replacements share (`gx_core::control::replace::{entering, offered}`); a token, which is no object yet, and replacements of several sources give none.

`SeatView::abilities_now(at, &facts, f)` ([`view/grants_links.rs`](../../crates/gx-encode/src/view/grants_links.rs)) is the one reader of the activated abilities an object has now: those of its up face or of the face it copies, then those an effect gives it, each with the number an `ACTIVATE` action names it by (CR 712.6d, 707.2, 113.10a). `SeatView::paying` reads the crew power from it.

For `class::BLOCK`, `Act::attacker` also carries the attacking creature's list position (`Board::attacker_slot` translated through `named_slot`), while `Act::value` holds the combat row index; `rows/1` writes `value` and omits `attacker`. For `class::ORDER`, `Act::subject` carries the trigger's source (the pending row's `source` ref translated through `named_slot`, `Named::Unlisted` for a source that is no longer an object), while `Act::value` holds the pending row index.

<details>
<summary>Full numbers: choice index meaning by DecisionKind, 6 rows</summary>

| `DecisionKind` | Byte | Action classes in ascending order | What choice index `i` selects |
|---|---|---|---|
| `Priority` | `0` | `PASS` (`0x00`), `SPECIAL` (`0x10`), `MANA` (`0x20`), `CAST` (`0x30`), `ACTIVATE` (`0x40`) | `0` passes priority; higher indices play a land or turn face up (`subject`, `face`, `mode`), activate a mana ability (`subject`, `ability`), cast a spell (`subject`, `face`, `mode`), or activate an ability (`subject`, `ability`) |
| `Choose` | `1` | `MANA` (`0x20`), `CHOOSE` (`0x50`), `DONE` (`0xF0`, `value=0` pay/finish, `value=1` abandon) | Interpreted by `Operand` from `Pending::topic` and `Pending::frame`: target (`Target`), listed permanent/hand object (`Object { base: 0 \| 16 }`), known library card, or a listed card of the graveyard or own hand in a search of several zones (`Library`), relative seat (`Seat`), or plain number (`Number`: mode, X, damage, yes/no, replacement, 903.9a) |
| `TriggerOrder` | `2` | `ORDER` (`0x60`) | Pending trigger row `Act.value` to place next on the stack zone (CR 603.3b), whose trigger source is `subject` |
| `DeclareAttackers` | `3` | `ATTACK` (`0x70`), `DONE` (`0xF0`) | One creature (`subject`) attacking one defender seat or permanent (`target`), or `DONE` to finish declaring attackers (D16) |
| `DeclareBlockers` | `4` | `BLOCK` (`0x80`), `DONE` (`0xF0`) | One blocker (`subject`) blocking the attacker in combat row `value` (`Act.attacker` gives its list position), or `DONE` to finish |
| `Mulligan` | `5` | `KEEP` (`0x01`), `MULLIGAN` (`0x02`) | Keep the opening hand or take a mulligan (CR 103.5) |

</details>

### Masked versus clairvoyant views

The engine store always holds full game state and has no clairvoyant flag. Hidden-information enforcement lives at the projection type boundary in `gx-encode` and the policy trait boundary in `gx-policy`.

| Aspect | Masked (`SeatView`) | Clairvoyant (`FullView`) |
|---|---|---|
| Crate & type | `gx_encode::SeatView` ([`view.rs`](../../crates/gx-encode/src/view.rs)) | `gx_encode::FullView` ([`view/full.rs`](../../crates/gx-encode/src/view/full.rs)) |
| Listed zones | `LISTED = 13` max: 4 shared, own & opponents' graveyards, own hand | Same prefix at identical `at` positions, plus `EXTRA = 2 * MAX_SEATS - 1` (`15`): other hands (`1..seats`) and all libraries (`0..seats`, top first) |
| Unknown objects in listed zones | `known = false`, `card = 0`, `commander = false`, `chars = 0` (a face-down permanent's or spell's are public), `PUBLIC_STATUS` only | `known = true` (`reveal = true`), real `card`, `commander` and pulled `chars` filled in |
| Public numbers & options | `turn`, `step`, `active`, `priority`, `seat_facts`, `options(&p)` | Identical (delegates directly to its inner `SeatView`; still refuses non-answerer decisions) |
| Policy trait & driver call | `Policy::choose(&mut self, &SeatView, &Pending, &Ctx)` via `gx_policy::answer` | `ClairvoyantPolicy::choose(&mut self, &FullView, &Pending, &Ctx)` via `gx_policy::answer_clairvoyant` |

A cheating bot cannot hide behind the standard policy trait because the two traits take distinct view types ([`crates/gx-policy/src/lib.rs`](../../crates/gx-policy/src/lib.rs), [`crates/gx-policy/src/clairvoyant.rs`](../../crates/gx-policy/src/clairvoyant.rs)):

```rust
pub trait Policy {
    fn info(&self) -> &'static Info;
    fn reset(&mut self, seed: u64, seat: u8);
    fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, cx: &Ctx) -> u16;
}

pub trait ClairvoyantPolicy {
    fn info(&self) -> &'static Info;
    fn reset(&mut self, seed: u64, seat: u8);
    fn choose(&mut self, v: &FullView<'_>, p: &Pending<'_>, cx: &Ctx) -> u16;
}
```

View selection is a runtime mode, never a Cargo feature: `gx_policy::ViewMode` ([`crates/gx-policy/src/mode.rs`](../../crates/gx-policy/src/mode.rs)) and `gx_oracle::trace::ViewMode` ([`crates/gx-oracle/src/trace.rs`](../../crates/gx-oracle/src/trace.rs)) define `--view=masked` (the default) and `--view=clairvoyant`. The mode is stamped in every trace header (`# engine=<e> commit=<c> policy=<p> view=<masked|clairvoyant> start=<sha256> seats=<N>`, [`trace.rs`](../../crates/gx-oracle/src/trace.rs)), wired in [`crates/gx-bench/examples/xengine.rs`](../../crates/gx-bench/examples/xengine.rs), and checked in parity reports ([`tools/xengine/parity/parity.py`](../../tools/xengine/parity/parity.py)).

Three operational rules govern the two modes:

- **Parity runs are masked-only.** `parity.py` warns on any trace whose header has `view != masked` and on any comparison whose traces disagree on `view` (`_warnings`, [`parity.py`](../../tools/xengine/parity/parity.py)).
- **`gx-server` refuses clairvoyant seats at live tables.** `gx_server::table::refusal` ([`crates/gx-server/src/table.rs`](../../crates/gx-server/src/table.rs)) rejects any seat kind starting with `clairvoyant` or `native-clairvoyant`, tested in [`crates/gx-server/tests/clairvoyant_refused.rs`](../../crates/gx-server/tests/clairvoyant_refused.rs) and `a_native_clairvoyant_seat_is_refused_at_table_build` ([`crates/gx-server/tests/policy_native.rs`](../../crates/gx-server/tests/policy_native.rs)).
- **Masked and clairvoyant results are never compared as equal.** Clairvoyant runs serve only as a perfect-information upper bound, a training teacher, or a rules/redeal diagnostic.

Two layers of tests prove a masked policy cannot read a hidden card:

- **Compile-time fence:** The `compile_fail` doctests in [`crates/gx-policy/src/lib.rs`](../../crates/gx-policy/src/lib.rs) fail with `E0308` when handing `&FullView` to `Policy::choose` and with `E0616` when touching the private `SeatView.b` board field.
- **Runtime permutation tests:** `a_masked_policy_reads_no_hidden_card_and_the_full_view_differs_in_the_hidden_zones` ([`crates/gx-policy/tests/game/views.rs`](../../crates/gx-policy/tests/game/views.rs)) hashes every read of a `Policy` (`Spy`) and a `ClairvoyantPolicy` (`Seer`) across real Commander positions before and after `gx_encode::kit::permute` shuffles hidden cards and zone orders; `Spy`'s hash must stay identical while `Seer`'s changes. At the encoder layer, `every_encoder_passes_the_kit_on_real_commander_games` and `the_kit_permutes_hidden_objects_in_listed_zones` ([`crates/gx-encode/tests/conformance.rs`](../../crates/gx-encode/tests/conformance.rs)) run the same hidden-card permutation (including hidden objects in listed zones and rebuilt `chars`) over `rows/1`.

### Canonical decisions

The canonical decision a parity run compares, the `u64` action packing, the grain rules and the sync-point projection hash are not an encoder: they live in `gx-oracle::canon` and `gx-oracle::trace`, and their one home is [26 policies](26-policies.md#canonical-decisions) (the contract, the code space, the question shapes and the fixtures that pin them). This page does not restate them. The worked example below ends in one canonical record to show how a seat's decision reaches it.

### Worked example: one priority decision

This example traces one four-seat Commander turn-1 precombat-main priority decision for seat `0` (`seed = 42`) from a `StartGame` deal through `SeatView`, `rows/1`, `gx_policy::Fixed`, and `gx_oracle::canon`/`trace`. The canonical values below are the golden rows; the `rows/1` cells are the encoder's output over the matching four-seat `n4::Store` deal. The golden rows are checked by `cargo test -p gx-oracle --test tests canon_golden::` (which pins the exact canonical decision at [`tools/xengine/parity/golden/policy.tsv:6`](../../tools/xengine/parity/golden/policy.tsv#L6) and the exact sync-point projection at [`tools/xengine/parity/golden/projection.tsv:5`](../../tools/xengine/parity/golden/projection.tsv#L5)) and `cargo test -p gx-encode --test tests -- schema:: view_fixes:: face_mode:: library_pick::`. Stand-in deck names (`deck_0.txt`..`deck_3.txt`) and program card ids (`100`..`499`) are used throughout.

1. **The deal (`StartGame`):** Each seat deals `1` commander (`pos = 0`), `7` opening hand cards (`pos = 1..=7`), and `92` library cards (`pos = 8..=99`), starting at `40` life:
   ```json
   {"schema":1,"game":0,"seed":42,"first":0,"life":40,"seats":[{"deck":"deck_0.txt","commanders":[0],"hand":[1,2,3,4,5,6,7],"library":[8,9,...]},...]}
   ```
   Seat `0`'s first land is at `pos = 2` (stand-in card id `102`, store slot `3`), its second land at `pos = 5` (card id `105`, slot `6`), its commander at `pos = 0` (card id `100`, slot `1`), and a castable spell at `pos = 3` (card id `103`, slot `4`).

2. **The seat view and `rows/1` state output:** `SeatView::new(Board::new(&mut *g, None), 0)` lists `11` objects (while `FullView::new` lists all `400`, adding the `389` cards in opponents' hands and all four libraries): positions `at = 0..=3` are the four commanders in the command zone, and `at = 4..=10` are seat `0`'s seven hand cards. Seat `0`'s `pos = 2` land sits at **`at = 5`** (slot `3` never leaves the view). `Rows1::encode` writes `block_rows = [1, 4, 11]` under schema hash `0x36c6c0e08873293c`:
   ```text
   game[0]:    [1, 3, 0, 0, 4, 0, 11]
   seats[0]:   [0, 0, 40, 0, 0, 0, 0, 0, 7, 92, 0, 0, 0, 0, 0, 0, 0, 0, 0]
   objects[5]: [6, 0, 102, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, -1]
   ```
   In `objects[5]`, `place = 6` (`Hand`), `zone_seat = 0`, `card = 102`, `known = 1`, `owner = 0`, `controller = 0`, `more_counters = 0` (column 19: the slot has no spilled counters, `Slot.spill == zone::END`) and `attached = -1`.

3. **The option list and `gx_policy::Fixed` choice:** Five legal actions in ascending `u32` code order decode through `SeatView::options` and `Rows1::encode_options`:

| Index | Engine code (`u32`) | Decoded `Act` (`subject`) | `rows/1` option row (11 cells) | Canonical `u64` action |
|---|---|---|---|---|
| `0` | `0x00000000` | `PASS` (`None`) | `[0, 0, -1, 0, -1, 0, 0, 0, -1, 0, 0]` | `0000000000000000` |
| `1` | `0x10000300` | `SPECIAL` (`Object(5)`, `pos = 2`) | `[16, 2, 5, 0, -1, 0, 0, 0, -1, 0, 0]` | `1000120000000001` |
| `2` | `0x10000600` | `SPECIAL` (`Object(8)`, `pos = 5`) | `[16, 2, 8, 0, -1, 0, 0, 0, -1, 0, 0]` | `1000150000000001` |
| `3` | `0x30000100` | `CAST` (`Object(0)`, `pos = 0`) | `[48, 2, 0, 0, -1, 0, 0, 0, -1, 0, 0]` | `3000100000000001` |
| `4` | `0x30000400` | `CAST` (`Object(6)`, `pos = 3`) | `[48, 2, 6, 0, -1, 0, 0, 0, -1, 0, 0]` | `3000130000000001` |

`Fixed::plain().choose(&v, &pending, &cx)` picks index **`1`** (`0x10000300`, playing the land at `at = 5`).

4. **The canonical record and trace lines:** Seat `0`'s land at `pos = 2` maps to `dealt_ref(0, 2) = 16 + 0 * 128 + 2 = 18` (`0x0012`). Packing `(act::PLAY_LAND = 0x10, a = 0x0012, b = 0, x = 0, flags = owner_flag(Some(0)) = 0x01)` produces `0x1000120000000001`. Sorting the five actions yields the list in `policy.tsv:6`, `options_hash` is `7a6a9d35f88047fd`, `CanonFixed::pick` returns index **`1`**, and the 109-byte sync-point projection hashes to `21e1fac221f3cc21` (`projection.tsv:5`):
   ```text
   S	0	0	21e1fac221f3cc21
   D	0	0	0	0	0000000000000000	5	7a6a9d35f88047fd	1	1000120000000001
   O	0	0	0000000000000000,1000120000000001,1000150000000001,3000100000000001,3000130000000001
   ```

### The `Evaluator` interface

`gx-infer` holds the net-loading boundary between `gx-encode` and future search ([`crates/gx-infer/src/lib.rs`](../../crates/gx-infer/src/lib.rs)):

- [`crates/gx-infer/src/net.rs`](../../crates/gx-infer/src/net.rs) defines `NET_FORMAT = 2`, `NetHeader { format, encoder, encoder_hash }`, and `NetHeader::resolve_seat(&registry)`, which binds a trained model header to the exact `SeatEncoder` whose schema hash matches.
- [`crates/gx-infer/src/model.rs`](../../crates/gx-infer/src/model.rs) holds the `Model` trait a net implements: given an observation (the encoded state buffer and option rows a `SeatView` gives its resolved `SeatEncoder`), it writes the heads asked for, such as per-seat values and per-option policy logits. [`crates/gx-infer/src/file.rs`](../../crates/gx-infer/src/file.rs) is the `gxnet/2` file and its one loader, and [`crates/gx-infer/src/kit.rs`](../../crates/gx-infer/src/kit.rs) the checks a model passes before a search may load it. The search's evaluator, which reads a net's heads, lives in `gx-search` ([`crates/gx-search/src/eval.rs`](../../crates/gx-search/src/eval.rs)); the earlier `evaluator` stub is gone.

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
- [Seeding](../seeding.md): the decision-seed primitive a policy draws from.
- [26 policies](26-policies.md): the `Policy` and `ClairvoyantPolicy` traits that read `SeatView` and `FullView`, and the canonical-decision contract.
