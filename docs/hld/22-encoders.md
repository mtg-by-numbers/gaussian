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
| reference | `gx-encode::rows` | `rows/1`, a plain baseline |
| checks | `gx-encode::kit`, `gx-infer::net` | the conformance kit; the net header and its resolve |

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
Neither allocates.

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

A `CHOOSE` operand means what the frame that posed the decision lists, so the view reads
that frame's kind once per decision (`Pending::frame`) and decodes every action by it:

| Operand | Posed by (gx-core `control/`) | Decoded as |
|---|---|---|
| target | `Topic::Target`: `cast.rs`, `activate/targets.rs`, `trigger/targets.rs` | a seat below 16, else slot + 16: a target |
| object | `choose.rs` (hand, permanent; base 0), the legend choice in `sba.rs` (base 0), an activation's cost in `activate/costs.rs` (base 16) | slot + base: a subject |
| seat | the starting-seat choice in `game.rs` | an absolute seat, made relative |
| number | modes, X, shares; yes or no; the 903.9a offer in `commander.rs`; a replacement entry in `replace.rs` | a value |
| unknown | any other frame | names nothing listed (`Unlisted`), no value |

### Schema and hash

A schema is a name, a version, a list of blocks and one option block. A block is a
name, an element kind (`Num`, `Bits`, `Id`, `Row`), a width and a row bound (`Fixed(n)`
or `Max(n)`), so an encoder of any layout is describable. `hash()` is FNV-1a 64 over
these bytes, integers little-endian, strings as a `u32` length then UTF-8:

<details>
<summary>Full numbers: hashed bytes in order, 9 rows</summary>

| # | Field | Bytes |
|---|---|---|
| 1 | format tag `gxenc/1\0` | 8 |
| 2 | `name` | 4 + len |
| 3 | `version` | u32 |
| 4 | `hidden` | u8, 0 or 1 |
| 5 | state block count | u32 |
| 6 | per block: `name` | 4 + len |
| 7 | per block: `elem` | u8 (Num 0, Bits 1, Id 2, Row 3) |
| 8 | per block: `width`, row mode, rows | u16, u8 (0 fixed, 1 max), u16 |
| 9 | the option block, as 6 to 8 | |

</details>

Test vector (`tests/schema.rs`): name `t`, version 1, one block `a` (Num, width 2,
fixed 1), options `o` (Id, width 1, max 4), not hidden: `0xca7eac48c37129d8`. `rows/1`
is `0x2b323bbe03c33cc8`. There is no pinned-hash escape: a changed layout is a new
version and a new hash.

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
trait, each as an error. `list` is sorted by name. `Registry::builtin()` holds `rows/1`.
A downstream crate implements a trait and registers into the registry it is handed;
`tests/conformance.rs` does exactly that with `plugin/counts`.

### The reference encoder

`rows/1` is an honest baseline, not a tuned feature set: what the view gives, one column
per fact. No card names or text; a card is its program card id.

<details>
<summary>Full numbers: rows/1 blocks, 4 rows</summary>

| Block | Rows | Width | Columns |
|---|---|---|---|
| `game` | fixed 1 | 7 | turn, step, active, priority, seats, stack size, objects |
| `seats` | max 8 | 19 | relative seat, left, life, poison, rad, energy, designations, lands played, hand, library, graveyard, W, U, B, R, G, C, other mana, commander damage |
| `objects` | max 512 | 21 | place, zone seat, card, known, owner, controller, public status, damage, types, power, toughness, mana value, commander, three (kind, count) counter cells, more counters, attached-to row |
| `options` | max 1,024 | 9 | class, subject kind and value, target kind and value, ability, value, topic, decision kind |

</details>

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

`tests/conformance.rs` runs the kit at 48 sampled decisions of two four-seat Commander
games of real cards (`gx-bench::real_cmdr`'s decks), every seat, over `rows/1`, the
plug-in and the test hidden encoder.

<details>
<summary>Full numbers: one conformance run, 3 rows</summary>

| Encoder | Views | Option lists | Permutations | Cards moved | Changed |
|---|---|---|---|---|---|
| `plugin/counts` | 192 | 48 | 576 | 182,722 | 0 |
| `rows/1` | 192 | 48 | 576 | 182,722 | 0 |
| `test/omniscient` (hidden) | 192 | 48 | 576 | 182,722 | 192 |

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
hand-built stores), `tests/conformance.rs` (the kit on real games, the plug-in path,
a hidden object in a listed zone) and `gx-infer`
`tests/net_header.rs` (each header refusal).

## Glossary additions

- **schema hash**: an encoder schema's FNV-1a 64 digest; a net header carries it.
- **seat encoder**: an encoder over one seat's view; may be seated.
- **hidden encoder**: an encoder over the whole store; never resolved for a seat.
- **option row**: one legal action, encoded against a seat view.
- **conformance kit**: the checks every encoder passes, hidden information first.

## Module map additions

| Crate | Module | Owns | Mechanisms |
|---|---|---|---|
| `gx-encode` | `schema`, `encoder`, `view`, `registry`, `kit` | the schema and its hash, the contract, the seat view it reads, the registry, the conformance kit | `view`, `check` |
| `gx-infer` | `net` | the net header and its resolve | `check` |

## Open questions

1. The engine lists objects as a bare slot in some frames and slot + 16 in others; the view
   decodes each by its posing frame. One convention in gx-core would retire that table.
2. Should the bench suite take `encode_rows` (proposed as a diff for owner review)?
3. Should the encode batch take its rows from the edge's bump arena (14), or stay a caller buffer?
4. A block's element kind is per block; `objects` holds ids, bit sets and a row index
   under one kind, and the hash covers no column names. Per-column kinds and names would
   change every hash: before any net is trained on one.

## References

- [12 state blob](12-state-blob.md): redaction and the seat view agreement.
- [14 speed and allocation](14-speed-alloc.md): edge pools and the encoder batch.
- [17 wire protocol](17-wire-protocol.md): the decisions a seat is asked.
