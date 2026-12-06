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
| reference | `gx-encode::rows` | `rows/1`, a plain baseline |
| checks | `gx-encode::kit`, `gx-infer::net` | the conformance kit; the net header and its resolve |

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

A block option also names the attacker it blocks, as a list position in the view's `Act::attacker` field only; the encoded option rows do not carry it.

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
so an encoder of any layout is describable. `hash()` is FNV-1a 64 over these bytes,
integers little-endian, strings as a `u32` length then UTF-8:

<details>
<summary>Full numbers: hashed bytes in order, 10 rows</summary>

| # | Field | Bytes |
|---|---|---|
| 1 | format tag `gxenc/2\0` | 8 |
| 2 | `name` | 4 + len |
| 3 | `version` | u32 |
| 4 | `hidden` | u8, 0 or 1 |
| 5 | state block count | u32 |
| 6 | per block: `name` | 4 + len |
| 7 | per block: column count | u16 |
| 8 | per column: `name`, `elem` | 4 + len, u8 (Num 0, Bits 1, Id 2, Row 3) |
| 9 | per block: row mode, rows | u8 (0 fixed, 1 max), u16 |
| 10 | the option block, as 6 to 9 | |

</details>

Test vector (`tests/schema.rs`): name `t`, version 1, one block `a` (columns `x` Num,
`y` Bits; fixed 1), options `o` (column `c` Id; max 4), not hidden:
`0xe34c75f96729b585`. `rows/1` at version 3 is `0x36c6c0e08873293c`. There is no
pinned-hash escape: a changed layout, column name, column kind or column order is a
new version and a new hash.

### Registry and resolve

![Registry and resolve](img/22-registry-and-resolve.svg)

A `Registry` is a value, never a global: the edge that owns it (a server, a search
driver, a test) builds it and hands it on. `register_seat` and `register_hidden` refuse
an empty name, a duplicate, a malformed schema or a hidden flag that disagrees with the
trait, each as an error. `list` is sorted by name. `Registry::builtin()` holds `rows/1`.
A downstream crate implements a trait and registers into the registry it is handed;
`tests/conformance.rs` does exactly that with `plugin/counts`. [Writing a bot](../bot-howto.md)
walks an outside author through it.

### The reference encoder

`rows/1` is an honest baseline, not a tuned feature set: what the view gives, one column
per fact. No card names or text; a card is its program card id. Version 2 adds the
`face` and `mode` columns to each option row (a land's or spell's face, a cast's
cast-as mode; 0 when the action has none), so two actions that differ only in face or
mode are two different rows. Version 3 names every column and assigns each its own
element kind under `gxenc/2`.

<details>
<summary>Full numbers: rows/1 blocks, 4 rows</summary>

| Block | Rows | Width | Columns |
|---|---|---|---|
| `game` | fixed 1 | 7 | turn, step, active, priority, seats, stack size, objects |
| `seats` | max 8 | 19 | relative seat, left, life, poison, rad, energy, designations, lands played, hand, library, graveyard, W, U, B, R, G, C, other mana, commander damage |
| `objects` | max 512 | 21 | place, zone seat, card, known, owner, controller, public status (and, in bit 15, "picked this round": the object an open APNAP round has picked, CR 101.4b), damage, types, power, toughness, mana value, commander, three (kind, count) counter cells, more counters, attached-to row |
| `options` | max 1,024 | 11 | class, subject kind and value, target kind and value, ability, face, mode, value, topic, decision kind |

</details>

### Conformance kit

![Conformance kit](img/22-conformance-kit.svg)

`gx_encode::kit` is public test support. It first checks that the test binary installed
the checking allocator (one allocation must be counted). Then, for every seat of a
position: one whole buffer whatever it held (a fresh encode, two into garbage, one into
a buffer carried from the previous seat), bounds (counts within each block's bound,
every cell past a count 0, nothing past the schema), the too-small errors, the refusal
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
game of real cards (`gx-bench::real_cmdr`'s decks), every seat, over `rows/1`, the
plug-in and the test hidden encoder. It plays seeds from 11, in order, until every
required kind of position has been seen (the four topics `Plain`, `Target`, `Announce`
and `StateBased`, a stack, an activation, a non-priority decision, a board of eight
permanents), and fails naming every kind still unseen if sixteen games do not show them.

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
registry refusals; `resolve_seat` returns the `SeatEncoder` a seated net encodes with.

## LLD

| Measure | Value |
|---|---|
| read-set | slots, zone order and headers, seat records, the seat header, turn plan, commander damage; `chars` when pulled |
| write-set | the caller's buffers only; nothing in the store |
| cost, `rows/1` state and options | 11,292 instructions per unit, 33 objects, turn 16 (one-off, Callgrind, release; 11,619 before the zone offset table) |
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
- **Opponents' hands and every library:** Never listed in `SeatView::objects()`. Each appears only as a card count in `SeatFacts` (`hand`, `library`). During a `Topic::Library` choice (search, scry, surveil), [`view/library.rs`](../../crates/gx-encode/src/view/library.rs) exposes a card only if `seat_view::sees` is true for that slot, encoded as `Named::Card { card, nth }` (program card id plus `0`-based index among known copies of that card in the library), never a slot; unknown library slots become `Named::Unlisted`.
- **Keywords and colours:** `Object.keywords` is `chars::keywords` after layer 6 and `Object.colours` is `chars::colours` after layer 5 (CR 613.1e, 613.1f), each when the seat knows the object (or it is face down on the battlefield or the stack, below) and `chars` is current; `SeatFacts.commander_casts` is the most casts from the command zone of one of the seat's commanders (CR 903.8). `rows/1` reads none of the three: they are the seat view's, for a policy.
- **Face-down and hidden objects in listed zones:** `TurnFaceDown` narrows `known` to the controller. When `known` is false ([`view/object.rs`](../../crates/gx-encode/src/view/object.rs)), `card` is `seat_view::UNKNOWN_CARD` (`0`), `commander` is `false`, `chars` fields (`types`, `keywords`, `colours`, `power`, `toughness`, `mana_value`) are `0` except on a face-down permanent or spell (`seat_view::public_chars`, CR 708.2, 708.4), whose face-down characteristics as effects modify them (a plain face-down creature reads a 2/2 creature with no colour, keyword or mana value) are public, and `status` is masked with `seat_view::PUBLIC_STATUS` (`tapped`, `face_down`, `phased_out`, `token`, `copy`, `sick`, `attacking`, `blocking` — `flipped` and `transformed` are hidden).

#### Sizes and versioning

`rows/1` (`ROWS_1`, [`rows.rs`](../../crates/gx-encode/src/rows.rs)) packs every block as contiguous `i32` cells (4 bytes each) in caller-owned `Out { cells, rows }` storage, zeroing only shrunk tails via `Out::set_rows` ([`encoder.rs`](../../crates/gx-encode/src/encoder.rs)). Total state capacity is `ROWS_1.cells() = 1 * GAME_W + MAX_SEATS * SEAT_W + MAX_OBJECTS * OBJECT_W = 7 + 152 + 10,752 = 10,911` `i32` cells (`43,644` bytes) plus `3` `u16` block row counts (`6` bytes). Option capacity for `n` legal actions is `ROWS_1.option_cells(n) = n * OPTION_W = 11 * n` `i32` cells (`44 * n` bytes), capped at `gx_core::legal::LIST = 1,024` rows (`11,264` cells, `45,056` bytes).

<!-- main-table -->

| Block | Row bound (constant) | Width (constant) | Max cells (`i32`) | Max bytes | Engine source |
|---|---|---|---|---|---|
| `game` | Fixed `1` | `7` (`GAME_W`) | `7` | `28` | `TurnPlan`, `seat_fields`, stack zone length, `SeatView::object_count` |
| `seats` | Max `8` (`MAX_SEATS`) | `19` (`SEAT_W`) | `152` | `608` | `Seat` records, `seat_fields[4]`, zone lengths, `cmd_damage` |
| `objects` | Max `512` (`MAX_OBJECTS`) | `21` (`OBJECT_W`) | `10,752` | `43,008` | Listed `Slot`s, `seat_view::sees`, pulled `chars` (when supplied) |
| `options` | Max `1,024` (`legal::LIST`) | `11` (`OPTION_W`) | `11,264` | `45,056` | `Pending` (`Decision`, `codes`) decoded via `SeatView::options` |

Schema versioning is stamped by `Schema::hash()` ([`schema.rs`](../../crates/gx-encode/src/schema.rs)): FNV-1a 64 over `HASH_FORMAT = b"gxenc/2\0"`, `name`, `version` (`ROWS_1.version = 3`), `hidden`, and every block's name, column names, `Elem` kinds (`Num=0`, `Bits=1`, `Id=2`, `Row=3`), and row bounds. For `rows/1` version `3`, the pinned digest is `0x36c6c0e08873293c` ([`tests/schema.rs`](../../crates/gx-encode/tests/schema.rs)). Every net file carries `NetHeader { format, encoder, encoder_hash }` ([`crates/gx-infer/src/net.rs`](../../crates/gx-infer/src/net.rs)), checked by `Registry::resolve` ([`registry.rs`](../../crates/gx-encode/src/registry.rs)) against the registered schema before evaluation; any mismatch returns `Unknown`, `HashMismatch`, or `HiddenForSeat`.

<details>
<summary>Full numbers: SeatView, Pending and rows/1 fields, 63 rows</summary>

| Block / struct | Col / field | Rust type | `Elem` | Source and notes |
|---|---|---|---|---|
| `game` | `turn` | `u32` | `Num` | `TurnPlan.turn_no` |
| `game` | `step` | `u8` | `Id` | `TurnPlan.cursor` (`gx_core::control::step::id`, `0..=11`) |
| `game` | `active` | `u8` | `Id` | `seat_fields[2]`, relative to viewer |
| `game` | `priority` | `u8` | `Id` | `seat_fields[3]`, relative to viewer |
| `game` | `seats` | `usize` | `Num` | `seat_fields[0]` (layout `N` while `0`), capped at `MAX_SEATS` |
| `game` | `stack` | `usize` | `Num` | `zone::stack(n)` length |
| `game` | `objects` | `usize` | `Num` | `SeatView::object_count()` (`offs[nz]`) |
| `seats` | `seat` | `u8` | `Id` | `SeatFacts.rel` (`0` = viewer, then turn order) |
| `seats` | `left` | `bool` | `Bits` | bit `abs & 7` of `seat_fields[4]` (left mask) |
| `seats` | `life` | `i32` | `Num` | `Seat.life` |
| `seats` | `poison` | `u16` | `Num` | `Seat.poison` |
| `seats` | `rad` | `u16` | `Num` | `Seat.rad` |
| `seats` | `energy` | `u16` | `Num` | `Seat.energy` |
| `seats` | `designations` | `u8` | `Bits` | `Seat.designations` (monarch, initiative, city's blessing) |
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
| `objects` | `zone_seat` | `Option<u8>` | `Id` | relative seat for graveyard/hand/library; `-1` for shared zones |
| `objects` | `card` | `u16` | `Id` | `Slot.card` if `known`, else `UNKNOWN_CARD` (`0`) |
| `objects` | `known` | `bool` | `Bits` | `seat_view::sees(&slot, viewer, n)` (`1` or `0`) |
| `objects` | `owner` | `u8` | `Id` | `Slot.owner()`, relative to viewer |
| `objects` | `controller` | `u8` | `Id` | `Slot.controller()`, relative to viewer |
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

No encoder or fair policy decodes raw `u32` action codes to store slots. Instead, `SeatView::options(&p)` ([`view.rs`](../../crates/gx-encode/src/view.rs)) first rejects any decision whose `answerer` is not the viewer (`EncodeError::NotAnswerer`), reads the posing frame once to determine `Operand` ([`view/act.rs`](../../crates/gx-encode/src/view/act.rs)), and returns an [`Options`](../../crates/gx-encode/src/view/options.rs) handle over `p.codes`. Each `Options::get(i)` or `Options::iter()` entry decodes `p.codes[i]` to an `Act` in the exact same list order `i`, replacing every store slot with its list position `Named::Object(at)` via `SeatView::position` (one zone-table lookup plus one zone scan), every seat with `Named::Seat(rel)`, and every known library slot with `Named::Card { card, nth }`.

For `class::BLOCK`, `Act::attacker` also carries the attacking creature's list position (`Board::attacker_slot` translated through `named_slot`), while `Act::value` holds the combat row index; `rows/1` writes `value` and omits `attacker`. For `class::ORDER`, `Act::subject` carries the trigger's source (the pending row's `source` ref translated through `named_slot`, `Named::Unlisted` for a source that is no longer an object), while `Act::value` holds the pending row index.

<details>
<summary>Full numbers: choice index meaning by DecisionKind, 6 rows</summary>

| `DecisionKind` | Byte | Action classes in ascending order | What choice index `i` selects |
|---|---|---|---|
| `Priority` | `0` | `PASS` (`0x00`), `SPECIAL` (`0x10`), `MANA` (`0x20`), `CAST` (`0x30`), `ACTIVATE` (`0x40`) | `0` passes priority; higher indices play a land or turn face up (`subject`, `face`, `mode`), activate a mana ability (`subject`, `ability`), cast a spell (`subject`, `face`, `mode`), or activate an ability (`subject`, `ability`) |
| `Choose` | `1` | `MANA` (`0x20`), `CHOOSE` (`0x50`), `DONE` (`0xF0`, `value=0` pay/finish, `value=1` abandon) | Interpreted by `Operand` from `Pending::topic` and `Pending::frame`: target (`Target`), listed permanent/hand object (`Object { base: 0 \| 16 }`), known library card (`Library`), relative seat (`Seat`), or plain number (`Number`: mode, X, damage, yes/no, replacement, 903.9a) |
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

This example traces one four-seat Commander turn-1 precombat-main priority decision for seat `0` (`seed = 42`) from a `StartGame` deal through `SeatView`, `rows/1`, `gx_policy::Fixed`, and `gx_oracle::canon`/`trace`. The canonical values below are the golden rows; the `rows/1` cells are the encoder's output over the matching four-seat `n4::Store` deal. The golden rows are checked by `cargo test -p gx-oracle --test canon_golden` (which pins the exact canonical decision at [`tools/xengine/parity/golden/policy.tsv:6`](../../tools/xengine/parity/golden/policy.tsv#L6) and the exact sync-point projection at [`tools/xengine/parity/golden/projection.tsv:5`](../../tools/xengine/parity/golden/projection.tsv#L5)) and `cargo test -p gx-encode --test schema --test view_fixes --test face_mode --test library_pick`. Stand-in deck names (`deck_0.txt`..`deck_3.txt`) and program card ids (`100`..`499`) are used throughout.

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

- [`crates/gx-infer/src/net.rs`](../../crates/gx-infer/src/net.rs) defines `NET_FORMAT = 1`, `NetHeader { format, encoder, encoder_hash }`, and `NetHeader::resolve_seat(&registry)`, which binds a trained model header to the exact `SeatEncoder` whose schema hash matches.
- [`crates/gx-infer/src/evaluator.rs`](../../crates/gx-infer/src/evaluator.rs) is a three-line module stub reserved for the `Evaluator` trait that `gx-search` will call. On paper, an evaluator takes the encoded state buffer (`Out { cells, rows }`) and option rows (`encode_options`) built from a `SeatView` by its resolved `SeatEncoder` and returns leaf seat values and action priors over `0..n` options.

No neural network, no inference runtime, and no SIMD evaluation path exists yet (deferred by the owner).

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
a hidden object in a listed zone) and `gx-infer`
`tests/net_header.rs` (each header refusal).

## References

- [12 state blob](12-state-blob.md): redaction and the seat view agreement.
- [14 speed and allocation](14-speed-alloc.md): edge pools and the encoder batch.
- [17 wire protocol](17-wire-protocol.md): the decisions a seat is asked.
- [Seeding](../seeding.md): the decision-seed primitive a policy draws from.
- [26 policies](26-policies.md): the `Policy` and `ClairvoyantPolicy` traits that read `SeatView` and `FullView`, and the canonical-decision contract.
