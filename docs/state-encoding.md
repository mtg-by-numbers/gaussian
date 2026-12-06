# State encoding and canonical decisions

Every bot in gaussian reads a decision through one seat's projection of the store, never through raw store slots or hidden zones. `gx-encode` builds that masked view (and, for analysis only, its unmasked counterpart `FullView`) and packs it into fixed-layout `i32` rows under a versioned schema hash. For cross-engine parity runs, `gx-oracle::canon` maps the same decision into sorted `u64` canonical actions over deal-order refs and writes a deterministic TSV trace.

```mermaid
flowchart LR
  ST[("store and derived")]:::store --> SV["seat view<br/>masked"]:::key
  SV --> EN["encoder<br/>rows/1"]
  SV --> OP["decoded options"]
  EN --> BF[("state rows")]:::data
  OP --> OB[("option rows")]:::data
  SV --> PO["policy choose"]
  OP --> PO
  PO -->|"choice index"| AP["apply action"]
  PO -->|"parity adapter"| CN[("canonical record<br/>u64")]:::data
```

## What a seat sees

The encoder contract, registry and conformance kit are designed in [22 encoders](hld/22-encoders.md); redaction rules are in [12 state blob](hld/12-state-blob.md). This section documents the exact `SeatView`, `Pending` and `rows/1` layout built by [`crates/gx-encode/src/view.rs`](../crates/gx-encode/src/view.rs) and [`crates/gx-encode/src/rows.rs`](../crates/gx-encode/src/rows.rs) today.

`SeatView::new` borrows a read-only `Board` ([`view/board.rs`](../crates/gx-encode/src/view/board.rs)). The zone-offset table is built on the first read of a count or a position (`SeatView::offs`, a `OnceCell`), so a view dropped without one reads no zone header; it spans at most `LISTED = 4 + MAX_SEATS + 1` (`13`, [`view.rs:57-61`](../crates/gx-encode/src/view.rs#L57-L61)) zones in fixed order: battlefield, stack zone, exile, command zone, every seat's graveyard (viewer first, then turn order), and the viewer's own hand. Seats are always reported relative to the viewer (`0` is the viewer, then turn order), and objects are named only by their `0`-based list position `at`, never by store slot number.

Per-seat visibility follows one rule (`gx_view::seat_view::sees`, [`crates/gx-view/src/seat_view.rs:60-62`](../crates/gx-view/src/seat_view.rs#L60-L62), CR 400.2 and 708.5): a seat knows a live object's identity if and only if its bit is set in `Slot.known`.

- **Own hand and public zones:** `ZoneMove` sets `known` to all seats in public zones and to the owner in hand; `Reveal` and `LookAt` set the viewing seats' bits.
- **Opponents' hands and every library:** Never listed in `SeatView::objects()`. Each appears only as a card count in `SeatFacts` (`hand`, `library`). During a `Topic::Library` choice (search, scry, surveil), [`view/library.rs`](../crates/gx-encode/src/view/library.rs) exposes a card only if `seat_view::sees` is true for that slot, encoded as `Named::Card { card, nth }` (program card id plus `0`-based index among known copies of that card in the library), never a slot; unknown library slots become `Named::Unlisted`.
- **Keywords and colours:** `Object.keywords` is `chars::keywords` after layer 6 and `Object.colours` is `chars::colours` after layer 5 (CR 613.1e, 613.1f), each when the seat knows the object (or it is face down on the battlefield or the stack, below) and `chars` is current; `SeatFacts.commander_casts` is the most casts from the command zone of one of the seat's commanders (CR 903.8). `rows/1` reads none of the three; `rows/2` writes keywords and colours (below).
- **Face-down and hidden objects in listed zones:** `TurnFaceDown` narrows `known` to the controller. When `known` is false ([`view/object.rs:25-63`](../crates/gx-encode/src/view/object.rs#L25-L63)), `card` is `seat_view::UNKNOWN_CARD` (`0`), `commander` is `false`, `chars` fields (`types`, `keywords`, `colours`, `power`, `toughness`, `mana_value`) are `0` except on a face-down permanent or spell (`seat_view::public_chars`, CR 708.2, 708.4), whose face-down characteristics as effects modify them (a plain face-down creature reads a 2/2 creature with no colour, keyword or mana value) are public, and `status` is masked with `seat_view::PUBLIC_STATUS` (`tapped`, `face_down`, `phased_out`, `token`, `copy`, `sick`, `attacking`, `blocking` — `flipped` and `transformed` are hidden).

### Sizes and versioning

`rows/1` (`ROWS_1`, [`rows.rs:149-159`](../crates/gx-encode/src/rows.rs#L149-L159)) packs every block as contiguous `i32` cells (4 bytes each) in caller-owned `Out { cells, rows }` storage, zeroing only shrunk tails via `Out::set_rows` ([`encoder.rs:91-117`](../crates/gx-encode/src/encoder.rs#L91-L117)). Total state capacity is `ROWS_1.cells() = 1 * GAME_W + MAX_SEATS * SEAT_W + MAX_OBJECTS * OBJECT_W = 7 + 152 + 10,752 = 10,911` `i32` cells (`43,644` bytes) plus `3` `u16` block row counts (`6` bytes). Option capacity for `n` legal actions is `ROWS_1.option_cells(n) = n * OPTION_W = 11 * n` `i32` cells (`44 * n` bytes), capped at `gx_core::legal::LIST = 1,024` rows (`11,264` cells, `45,056` bytes).

`rows/2` (`ROWS_2`, [`rows/v2.rs`](../crates/gx-encode/src/rows/v2.rs)) is `rows/1`'s columns then its own ([22](hld/22-encoders.md), "The reference encoder"): `seats` 21 wide, `objects` 30, and a fourth block, `targets`, 4 wide and at most `MAX_TARGETS = 640` rows (the eight-seat targets pool). State capacity `7 + 8 * 21 + 512 * 30 + 640 * 4 = 18,095` `i32` cells (`72,380` bytes) plus `4` row counts; options `12 * n` cells, at most `12,288`. Its pinned digest at version `1` is `0x583ee65cf6c69437`.

<!-- main-table -->

| Block | Row bound (constant) | Width (constant) | Max cells (`i32`) | Max bytes | Engine source |
|---|---|---|---|---|---|
| `game` | Fixed `1` | `7` (`GAME_W`) | `7` | `28` | `TurnPlan`, `seat_fields`, stack zone length, `SeatView::object_count` |
| `seats` | Max `8` (`MAX_SEATS`) | `19` (`SEAT_W`) | `152` | `608` | `Seat` records, `seat_fields[4]`, zone lengths, `cmd_damage` |
| `objects` | Max `512` (`MAX_OBJECTS`) | `21` (`OBJECT_W`) | `10,752` | `43,008` | Listed `Slot`s, `seat_view::sees`, pulled `chars` (when supplied) |
| `options` | Max `1,024` (`legal::LIST`) | `11` (`OPTION_W`) | `11,264` | `45,056` | `Pending` (`Decision`, `codes`) decoded via `SeatView::options` |

Schema versioning is stamped by `Schema::hash()` ([`schema.rs:227-263`](../crates/gx-encode/src/schema.rs#L227-L263)): FNV-1a 64 over `HASH_FORMAT = b"gxenc/3\0"`, `name`, `version` (`ROWS_1.version = 4`), `hidden`, and every block's name, column names, `Elem` kinds (`Num=0`, `Bits=1`, `Id=2`, `Row=3`), each column's row reference (the block a `Row` column indexes), and row bounds. For `rows/1` version `4`, the pinned digest is `0x8f2595e0fb2ef216` (version `3`, its relative seats typed `Id`: `0x9567b81ca9dcaef7`; version `3` under `gxenc/2`: `0x36c6c0e08873293c`) ([`tests/schema.rs:65-76`](../crates/gx-encode/tests/schema.rs#L65-L76)). Every net file carries `NetHeader { format, encoder, encoder_hash }` ([`crates/gx-infer/src/net.rs:21-28`](../crates/gx-infer/src/net.rs#L21-L28)), checked by `Registry::resolve` ([`registry.rs:149-165`](../crates/gx-encode/src/registry.rs#L149-L165)) against the registered schema before evaluation; any mismatch returns `Unknown`, `HashMismatch`, or `HiddenForSeat`.

<details>
<summary>Full numbers: SeatView, Pending and rows/1 fields, 63 rows</summary>

| Block / struct | Col / field | Rust type | `Elem` | Source and notes |
|---|---|---|---|---|
| `game` | `turn` | `u32` | `Num` | `TurnPlan.turn_no` |
| `game` | `step` | `u8` | `Id` | `TurnPlan.cursor` (`gx_core::control::step::id`, `0..=11`) |
| `game` | `active` | `u8` | `Row` | `seat_fields[2]`, relative to viewer: a `seats` row |
| `game` | `priority` | `u8` | `Row` | `seat_fields[3]`, relative to viewer: a `seats` row |
| `game` | `seats` | `usize` | `Num` | `seat_fields[0]` (layout `N` while `0`), capped at `MAX_SEATS` |
| `game` | `stack` | `usize` | `Num` | `zone::stack(n)` length |
| `game` | `objects` | `usize` | `Num` | `SeatView::object_count()` (`offs[nz]`) |
| `seats` | `seat` | `u8` | `Row` | `SeatFacts.rel` (`0` = viewer, then turn order): its own `seats` row |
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
| `objects` | `zone_seat` | `Option<u8>` | `Row` | relative seat (a `seats` row) for graveyard/hand/library; `-1` for shared zones |
| `objects` | `card` | `u16` | `Id` | `Slot.card` if `known`, else `UNKNOWN_CARD` (`0`) |
| `objects` | `known` | `bool` | `Bits` | `seat_view::sees(&slot, viewer, n)` (`1` or `0`) |
| `objects` | `owner` | `u8` | `Row` | `Slot.owner()`, relative to viewer: a `seats` row |
| `objects` | `controller` | `u8` | `Row` | `Slot.controller()`, relative to viewer: a `seats` row |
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
| `objects` | `more_counters` | `bool` | `Num` | `Slot.spill != 0` ([`view/object.rs:54`](../crates/gx-encode/src/view/object.rs#L54); note `zone::FREE_SLOT` sets `spill = zone::END = 0xFFFF`, so live slots currently read `1`) |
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
| `Pending` | `kind` | `DecisionKind` | — | `Decision.kind` ([`control/mod.rs:173-186`](../crates/gx-core/src/control/mod.rs#L173-L186)) |
| `Pending` | `topic` | `Topic` | — | `Decision.topic` ([`control/kind.rs:102-125`](../crates/gx-core/src/control/kind.rs#L102-L125)) |
| `Pending` | `answerer` | `u8` | — | `Decision.answerer` (CR 724.5; must equal `SeatView::seat()`) |
| `Pending` | `frame` | `u16` | — | `Decision.frame` (control-stack offset of posing frame) |
| `Pending` | `codes` | `&[u32]` | — | legal list from `gx_core::legal::posed` / `enumerate` |

</details>

## How option codes map to positions

At every decision, `gx-core::legal` enumerates legal `u32` action codes (`class << 24 | operand`, [`crates/gx-core/src/legal.rs:27-54,216-228`](../crates/gx-core/src/legal.rs#L27-L54)) in strictly ascending canonical legal order. Because `class::PASS = 0x00` is the lowest class byte, pass is always index `0` of a priority decision. A policy returns a `u16` index `i` in `0..p.codes.len()`, and `gx_policy::answer` clamps any out-of-range answer to the last legal index (`clamp`, [`crates/gx-policy/src/lib.rs:156-159`](../crates/gx-policy/src/lib.rs#L156-L159)).

No encoder or fair policy decodes raw `u32` action codes to store slots. Instead, `SeatView::options(&p)` ([`view.rs:579-593`](../crates/gx-encode/src/view.rs#L579-L593)) first rejects any decision whose `answerer` is not the viewer (`EncodeError::NotAnswerer`), reads the posing frame once to determine `Operand` ([`view.rs:596-639`](../crates/gx-encode/src/view.rs#L596-L639)), and returns an [`Options`](../crates/gx-encode/src/view/options.rs) handle over `p.codes`. Each `Options::get(i)` or `Options::iter()` entry decodes `p.codes[i]` to an `Act` in the exact same list order `i`, replacing every store slot with its list position `Named::Object(at)` via `SeatView::position` (one zone-table lookup plus one zone scan), every seat with `Named::Seat(rel)`, and every known library slot with `Named::Card { card, nth }`.

For `class::BLOCK`, `Act::attacker` also carries the attacking creature's list position (`Board::attacker_slot` translated through `named_slot`), while `Act::value` holds the combat row index; `rows/1` writes `value` and omits `attacker`, and `rows/2` also writes `attacker` as an `objects` row (-1 when not listed). For `class::ORDER`, `Act::subject` carries the trigger's source (the pending row's `source` ref translated through `named_slot`, `Named::Unlisted` for a source that is no longer an object), while `Act::value` holds the pending row index.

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

## Masked versus clairvoyant views

The engine store always holds full game state and has no clairvoyant flag. Hidden-information enforcement lives at the projection type boundary in `gx-encode` and the policy trait boundary in `gx-policy`.

| Aspect | Masked (`SeatView`) | Clairvoyant (`FullView`) |
|---|---|---|
| Crate & type | `gx_encode::SeatView` ([`view.rs:359`](../crates/gx-encode/src/view.rs#L359)) | `gx_encode::FullView` ([`view/full.rs:35`](../crates/gx-encode/src/view/full.rs#L35)) |
| Listed zones | `LISTED = 13` max: 4 shared, own & opponents' graveyards, own hand | Same prefix at identical `at` positions, plus `EXTRA = 2 * MAX_SEATS - 1` (`15`): other hands (`1..seats`) and all libraries (`0..seats`, top first) |
| Unknown objects in listed zones | `known = false`, `card = 0`, `commander = false`, `chars = 0` (a face-down permanent's or spell's are public), `PUBLIC_STATUS` only | `known = true` (`reveal = true`), real `card`, `commander` and pulled `chars` filled in |
| Public numbers & options | `turn`, `step`, `active`, `priority`, `seat_facts`, `options(&p)` | Identical (delegates directly to its inner `SeatView`; still refuses non-answerer decisions) |
| Policy trait & driver call | `Policy::choose(&mut self, &SeatView, &Pending, &Ctx)` via `gx_policy::answer` | `ClairvoyantPolicy::choose(&mut self, &FullView, &Pending, &Ctx)` via `gx_policy::answer_clairvoyant` |

A cheating bot cannot hide behind the standard policy trait because the two traits take distinct view types ([`crates/gx-policy/src/lib.rs:126-134`](../crates/gx-policy/src/lib.rs#L126-L134), [`crates/gx-policy/src/clairvoyant.rs:22-29`](../crates/gx-policy/src/clairvoyant.rs#L22-L29)):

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

View selection is a runtime mode, never a Cargo feature: `gx_policy::ViewMode` ([`crates/gx-policy/src/mode.rs:9-35`](../crates/gx-policy/src/mode.rs#L9-L35)) and `gx_oracle::trace::ViewMode` ([`crates/gx-oracle/src/trace.rs:32-58`](../crates/gx-oracle/src/trace.rs#L32-L58)) define `--view=masked` (the default) and `--view=clairvoyant`. The mode is stamped in every trace header (`# engine=<e> commit=<c> policy=<p> view=<masked|clairvoyant> start=<sha256> seats=<N>`, [`trace.rs:217-228`](../crates/gx-oracle/src/trace.rs#L217-L228)), wired in [`crates/gx-bench/examples/xengine.rs`](../crates/gx-bench/examples/xengine.rs), and checked in parity reports ([`tools/xengine/parity/parity.py:458-467`](../tools/xengine/parity/parity.py#L458-L467)).

Three operational rules govern the two modes:

- **Parity runs are masked-only.** `parity.py` warns on any trace whose header has `view != masked` and on any comparison whose traces disagree on `view` (`_warnings`, [`parity.py:458-467`](../tools/xengine/parity/parity.py#L458-L467)).
- **`gx-server` refuses clairvoyant seats at live tables.** `gx_server::table::refusal` ([`crates/gx-server/src/table.rs:146-150`](../crates/gx-server/src/table.rs#L146-L150)) rejects any seat kind starting with `clairvoyant` or `native-clairvoyant`, tested in [`crates/gx-server/tests/clairvoyant_refused.rs`](../crates/gx-server/tests/clairvoyant_refused.rs) and `a_native_clairvoyant_seat_is_refused_at_table_build` ([`crates/gx-server/tests/policy_native.rs:380`](../crates/gx-server/tests/policy_native.rs#L380)).
- **Masked and clairvoyant results are never compared as equal.** Clairvoyant runs serve only as a perfect-information upper bound, a training teacher, or a rules/redeal diagnostic.

Two layers of tests prove a masked policy cannot read a hidden card:

- **Compile-time fence:** The `compile_fail` doctests in [`crates/gx-policy/src/lib.rs:25-38`](../crates/gx-policy/src/lib.rs#L25-L38) fail with `E0308` when handing `&FullView` to `Policy::choose` and with `E0616` when touching the private `SeatView.b` board field.
- **Runtime permutation tests:** `a_masked_policy_reads_no_hidden_card_and_the_full_view_differs_in_the_hidden_zones` ([`crates/gx-policy/tests/game/views.rs:189-249`](../crates/gx-policy/tests/game/views.rs#L189-L249)) hashes every read of a `Policy` (`Spy`) and a `ClairvoyantPolicy` (`Seer`) across real Commander positions before and after `gx_encode::kit::permute` shuffles hidden cards and zone orders; `Spy`'s hash must stay identical while `Seer`'s changes. At the encoder layer, `every_encoder_passes_the_kit_on_real_commander_games` and `the_kit_permutes_hidden_objects_in_listed_zones` ([`crates/gx-encode/tests/conformance.rs:565,677`](../crates/gx-encode/tests/conformance.rs#L565)) run the same hidden-card permutation (including hidden objects in listed zones and rebuilt `chars`) over `rows/1`.

## The canonical decision encoding

`crates/gx-oracle/src/canon.rs` and `crates/gx-oracle/src/trace.rs` define the dependency-free (`core`-only) parity vocabulary shared across engines. Every object is named by a `u16` **object ref** derived from the shared JSON Lines start file ([`canon/start.rs`](../crates/gx-oracle/src/canon/start.rs)), never by a store slot or card name: `0..=7` for seats (`seat_ref`), `DEALT_BASE + seat * DEALT_STRIDE + pos` (`16 + seat * 128 + pos`, `dealt_ref`, [`canon.rs:100-121`](../crates/gx-oracle/src/canon.rs#L100-L121)) for dealt cards in `commanders ++ hand ++ library` order, `CREATED_BASE + n` (`0x4000 + n`, `created_ref`) for objects created during play, and `REF_NONE = 0xFFFF` for none.

Each legal action packs into one big-endian-sorted `u64` ([`canon.rs:216-233`](../crates/gx-oracle/src/canon.rs#L216-L233)):

```text
bits:  63..56    55..40    39..24    23..8     7..0
       act:8  |  a:16   |  b:16   |  x:16   |  flags:8
```

`flags` bits `0..=3` store `owner_seat + 1` of the object in `a` (or `b` for `TARGET` and `ATTACK`), or `0` when not an object (`owner_flag`, [`canon.rs:236-247`](../crates/gx-oracle/src/canon.rs#L236-L247)). Options of a decision are sorted ascending in place (`sort_options`), hashed with FNV-1a 64 over their little-endian bytes (`options_hash`, [`canon.rs:276-284`](../crates/gx-oracle/src/canon.rs#L276-L284)), and answered by the `0`-based index into that sorted list (`CanonPolicy::pick`, [`canon/policy.rs:20-25`](../crates/gx-oracle/src/canon/policy.rs#L20-L25)).

Adapters enforce six **grain rules** ([`canon.rs:51-62`](../crates/gx-oracle/src/canon.rs#L51-L62)): mana abilities are never listed; payment uses engine auto-pay or the canonical payment rule (fewest creature sources, then fewest sources, then ascending keys); single-option decisions undergo decision elision and are counted in `E`; attackers and blockers are asked one creature at a time in ascending ref; cast choices follow CR 601.2 order (modes, X, targets, division); trigger order is one placement per decision.

Three decision kinds are a **sequence of small decisions**, never one large option list (the module docs of [`canon.rs`](../crates/gx-oracle/src/canon.rs) are the contract; `cargo test -p gx-oracle --test canon_kinds` pins the bytes):

- **`ARRANGE`** (CR 701.22 scry, CR 701.25 surveil) is a destination decision per arranged card in ascending canonical ref order -- `TOP` (`0xC0`, stays on top for the next phase), `BOTTOM` (`0xC1`) or `GRAVEYARD` (`0xC2`), a destination the ask's bounds force being the only option and elided -- and then a `NEXT_ON_TOP` (`0xC3`) decision per position of the cards kept on top, the first position naming the next card drawn and the last elided.
- **`DIVISION`** (CR 601.2d, CR 510.1c) is one `ASSIGN` (`0xC4`) decision per point of damage, the recipient in `b` (a target's ref, or a seat ref for a player) and its owner in `flags`, the options ascending so the recipients come in canonical ref order. Combat damage has no floor, so its sequence is one pick per point; a total divided among targets gives each target one point first, so its sequence places only the points above that floor.
- **`UNLESS`** (CR 118.12) is the two-option election `PAY` (`0xC5`) or `DECLINE` (`0xC6`); the payment a `PAY` leads to is the ordinary payment decisions.

At each sync point, `Projection::hash` ([`canon.rs:348-511`](../crates/gx-oracle/src/canon.rs#L348-L511)) hashes little-endian bytes of turn, canonical step (`0..=12`, CR 500–514), active seat, priority seat, per-seat `SeatProjection` (`life`, `lost`, `poison`, `hand_count`, `library_count`, `commander_tax`, `commander_damage` list), sorted `graveyard`, `exile`, and `command` ref lists, sorted `BattlefieldEntry` records (`BattlefieldEntry::BYTE_LEN = 14` bytes each), and top-down `stack` refs with FNV-1a 64. Trace lines (`#`, `D`, `S`, `E`, `X`, `O`, `P`, [`trace.rs:14-25,215-314`](../crates/gx-oracle/src/trace.rs#L14-L25)) use lowercase 16-hex-digit `u64` fields; perf mode folds every `D`, `S`, and `E` line (plus `\n`) into one FNV-1a 64 `rolling` digest ([`canon.rs:287-294`](../crates/gx-oracle/src/canon.rs#L287-L294)). What the codes mean between engines, how a difference is classified and how the contract changes: [27 canon contract](hld/27-canon-contract.md), with its conformance fixtures in `decisions.tsv`. Golden vectors live in [`tools/xengine/parity/golden/`](../tools/xengine/parity/golden/policy.tsv) and are pinned by `cargo test -p gx-oracle --test canon_golden`.

<details>
<summary>Full numbers: canonical decision, 39 rows</summary>

| Category | Name / tag | Code / range | Layout / meaning | Source |
|---|---|---|---|---|
| Ref (`u16`) | seat | `0..=7` | `seat_ref(s)` | [`canon.rs:109`](../crates/gx-oracle/src/canon.rs#L109) |
| Ref (`u16`) | dealt card | `16 + seat*128 + pos` | `DEALT_BASE = 16`, `DEALT_STRIDE = 128`; `pos` = commanders, hand, library top first | [`canon.rs:100-121`](../crates/gx-oracle/src/canon.rs#L100-L121) |
| Ref (`u16`) | created object | `0x4000 + n` | `CREATED_BASE = 0x4000`; simultaneous creations by source ref, then effect order | [`canon.rs:104,147`](../crates/gx-oracle/src/canon.rs#L104) |
| Ref (`u16`) | none | `0xFFFF` | `REF_NONE` (unattached / absent) | [`canon.rs:106`](../crates/gx-oracle/src/canon.rs#L106) |
| Action `act` | `PASS` | `0x00` | no operands | [`canon.rs:158`](../crates/gx-oracle/src/canon.rs#L158) |
| Action `act` | `KEEP` | `0x01` | no operands | [`canon.rs:159`](../crates/gx-oracle/src/canon.rs#L159) |
| Action `act` | `MULLIGAN` | `0x02` | no operands | [`canon.rs:160`](../crates/gx-oracle/src/canon.rs#L160) |
| Action `act` | `PLAY_LAND` | `0x10` | `a` = card ref | [`canon.rs:161`](../crates/gx-oracle/src/canon.rs#L161) |
| Action `act` | `CAST` | `0x30` | `a` = card ref, `x` = face or alternative-cost ordinal | [`canon.rs:162`](../crates/gx-oracle/src/canon.rs#L162) |
| Action `act` | `ACTIVATE` | `0x40` | `a` = source ref, `x` = printed ability ordinal (never mana) | [`canon.rs:163`](../crates/gx-oracle/src/canon.rs#L163) |
| Action `act` | `ORDER` | `0x60` | `a` = source ref, `x` = occurrence | [`canon.rs:164`](../crates/gx-oracle/src/canon.rs#L164) |
| Action `act` | `ATTACK` | `0x70` | `a` = creature ref, `b` = defender ref | [`canon.rs:165`](../crates/gx-oracle/src/canon.rs#L165) |
| Action `act` | `NO_ATTACK` | `0x71` | `a` = creature ref | [`canon.rs:166`](../crates/gx-oracle/src/canon.rs#L166) |
| Action `act` | `BLOCK` | `0x80` | `a` = blocker ref, `b` = attacker ref | [`canon.rs:167`](../crates/gx-oracle/src/canon.rs#L167) |
| Action `act` | `NO_BLOCK` | `0x81` | `a` = blocker ref | [`canon.rs:168`](../crates/gx-oracle/src/canon.rs#L168) |
| Action `act` | `TARGET` | `0x90` | `b` = target ref | [`canon.rs:169`](../crates/gx-oracle/src/canon.rs#L169) |
| Action `act` | `MODE` | `0x91` | `x` = mode ordinal | [`canon.rs:170`](../crates/gx-oracle/src/canon.rs#L170) |
| Action `act` | `NUMBER` | `0x92` | `x` = chosen number | [`canon.rs:171`](../crates/gx-oracle/src/canon.rs#L171) |
| Action `act` | `YES` | `0xA0` | no operands | [`canon.rs:172`](../crates/gx-oracle/src/canon.rs#L172) |
| Action `act` | `NO` | `0xA1` | no operands | [`canon.rs:173`](../crates/gx-oracle/src/canon.rs#L173) |
| Action `act` | `PICK` | `0xB0` | `a` = card ref | [`canon.rs:174`](../crates/gx-oracle/src/canon.rs#L174) |
| Action `act` | `TOP` | `0xC0` | `a` = card ref; the `ARRANGE` card stays on top | [`canon.rs:276-288`](../crates/gx-oracle/src/canon.rs#L276-L288) |
| Action `act` | `BOTTOM` | `0xC1` | `a` = card ref; the bottom of its owner's library | [`canon.rs:276-288`](../crates/gx-oracle/src/canon.rs#L276-L288) |
| Action `act` | `GRAVEYARD` | `0xC2` | `a` = card ref; its owner's graveyard | [`canon.rs:276-288`](../crates/gx-oracle/src/canon.rs#L276-L288) |
| Action `act` | `NEXT_ON_TOP` | `0xC3` | `a` = card ref; the next card of the kept cards' order | [`canon.rs:276-288`](../crates/gx-oracle/src/canon.rs#L276-L288) |
| Action `act` | `ASSIGN` | `0xC4` | `b` = recipient ref, `flags` its owner; one point of damage | [`canon.rs:276-288`](../crates/gx-oracle/src/canon.rs#L276-L288) |
| Action `act` | `PAY` | `0xC5` | no operands; an `UNLESS` election to pay | [`canon.rs:276-288`](../crates/gx-oracle/src/canon.rs#L276-L288) |
| Action `act` | `DECLINE` | `0xC6` | no operands; an `UNLESS` election to decline | [`canon.rs:276-288`](../crates/gx-oracle/src/canon.rs#L276-L288) |
| Action `act` | `DONE` | `0xF0` | no operands | [`canon.rs:175`](../crates/gx-oracle/src/canon.rs#L175) |
| Decision `kind` | `ARRANGE` | `6` | `TOP` / `BOTTOM` / `GRAVEYARD` per card in ref order, then `NEXT_ON_TOP` per kept position | [`canon.rs:292-303`](../crates/gx-oracle/src/canon.rs#L292-L303) |
| Decision `kind` | `DIVISION` | `7` | one `ASSIGN` per point of damage, recipients ascending by ref | [`canon.rs:292-303`](../crates/gx-oracle/src/canon.rs#L292-L303) |
| Decision `kind` | `UNLESS` | `8` | `PAY` or `DECLINE` | [`canon.rs:292-303`](../crates/gx-oracle/src/canon.rs#L292-L303) |
| Trace line | `#` | header | `# engine=<e> commit=<c> policy=<p> view=<masked\|clairvoyant> start=<sha256> seats=<N>` | [`trace.rs:217-228`](../crates/gx-oracle/src/trace.rs#L217-L228) |
| Trace line | `D` | decision | TSV: `D`, `g`, `k`, `seat`, `kind`, `purpose`, `n`, `options-hash`, `chosen`, `action` (in rolling digest) | [`trace.rs:233-247`](../crates/gx-oracle/src/trace.rs#L233-L247) |
| Trace line | `S` | sync point | TSV: `S`, `g`, `k`, `projection-hash` (in rolling digest) | [`trace.rs:252-258`](../crates/gx-oracle/src/trace.rs#L252-L258) |
| Trace line | `E` | game end | TSV: `E`, `g`, `winner`, `turns`, `canonical-decisions`, `native-decisions`, `elided` (in rolling digest) | [`trace.rs:263-274`](../crates/gx-oracle/src/trace.rs#L263-L274) |
| Trace line | `X` | exception | TSV: `X`, `g`, `k`, `class`, `detail` (`chance`, `stall`, `unencodable`, `error`) | [`trace.rs:279-288`](../crates/gx-oracle/src/trace.rs#L279-L288) |
| Trace line | `O` | verbose options | TSV: `O`, `g`, `k`, `action,action,...` (sorted `u64` hex list) | [`trace.rs:293-302`](../crates/gx-oracle/src/trace.rs#L293-L302) |
| Trace line | `P` | verbose bytes | TSV: `P`, `g`, `k`, `projection-bytes-hex` | [`trace.rs:307-313`](../crates/gx-oracle/src/trace.rs#L307-L313) |

</details>

## Worked example

This example traces one four-seat Commander turn-1 precombat-main priority decision for seat `0` (`seed = 42`) from a `StartGame` deal through `SeatView`, `rows/1`, `gx_policy::Fixed`, and `gx_oracle::canon`/`trace`. All values below were produced by running the compiled workspace crates (`gx-state`, `gx-core`, `gx-encode`, `gx-policy`, `gx-oracle`) over the matching four-seat `n4::Store` deal and cross-checked with `cargo test -p gx-oracle --test canon_golden` (which pins the exact canonical decision at [`tools/xengine/parity/golden/policy.tsv:6`](../tools/xengine/parity/golden/policy.tsv#L6) and the exact sync-point projection at [`tools/xengine/parity/golden/projection.tsv:5`](../tools/xengine/parity/golden/projection.tsv#L5)) and `cargo test -p gx-encode --test schema --test view_fixes --test face_mode --test library_pick`. Stand-in deck names (`deck_0.txt`..`deck_3.txt`) and program card ids (`100`..`499`) are used throughout.

1. **The deal (`StartGame`):** Each seat deals `1` commander (`pos = 0`), `7` opening hand cards (`pos = 1..=7`), and `92` library cards (`pos = 8..=99`), starting at `40` life:
   ```json
   {"schema":1,"game":0,"seed":42,"first":0,"life":40,"seats":[{"deck":"deck_0.txt","commanders":[0],"hand":[1,2,3,4,5,6,7],"library":[8,9,...]},...]}
   ```
   Seat `0`'s first land is at `pos = 2` (stand-in card id `102`, store slot `3`), its second land at `pos = 5` (card id `105`, slot `6`), its commander at `pos = 0` (card id `100`, slot `1`), and a castable spell at `pos = 3` (card id `103`, slot `4`).

2. **The seat view and `rows/1` state output:** `SeatView::new(Board::new(&mut *g, None), 0)` lists `11` objects (while `FullView::new` lists all `400`, adding the `389` cards in opponents' hands and all four libraries): positions `at = 0..=3` are the four commanders in the command zone, and `at = 4..=10` are seat `0`'s seven hand cards. Seat `0`'s `pos = 2` land sits at **`at = 5`** (slot `3` never leaves the view). `Rows1::encode` writes `block_rows = [1, 4, 11]` under schema hash `0x8f2595e0fb2ef216` (the cells are the same under the earlier `0x9567b81ca9dcaef7` and `0x36c6c0e08873293c`):
   ```text
   game[0]:    [1, 3, 0, 0, 4, 0, 11]
   seats[0]:   [0, 0, 40, 0, 0, 0, 0, 0, 7, 92, 0, 0, 0, 0, 0, 0, 0, 0, 0]
   objects[5]: [6, 0, 102, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, -1]
   ```
   In `objects[5]`, `place = 6` (`Hand`), `zone_seat = 0`, `card = 102`, `known = 1`, `owner = 0`, `controller = 0`, `attached = -1` (and column 19 `more_counters = 1` because `view/object.rs:54` currently tests `s.spill != 0` against `zone::FREE_SLOT`'s `0xFFFF`).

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

## The `Evaluator` interface

`gx-infer` holds the net-loading boundary between `gx-encode` and future search ([`crates/gx-infer/src/lib.rs`](../crates/gx-infer/src/lib.rs)):

- [`crates/gx-infer/src/net.rs`](../crates/gx-infer/src/net.rs) defines `NET_FORMAT = 2` (the `gxnet/2` major), `NetHeader { format, encoder, encoder_hash }`, and `NetHeader::resolve_seat(&registry)`, which binds a trained model header to the exact `SeatEncoder` whose schema hash matches.
- [`crates/gx-infer/src/model.rs`](../crates/gx-infer/src/model.rs) holds the `Model` trait a net implements: it reads one seat's encoder output (`Obs`: state cells, row counts, option rows, `n`) and writes the heads asked for (`Heads`) into the caller's buffer, `&self` with caller scratch and no allocation; `Uniform` gives equal shares of the 65,536 pot and logit 0 per option. [`crates/gx-infer/src/file.rs`](../crates/gx-infer/src/file.rs) is the `gxnet/2` file and the one loader, `load(bytes, &Registry, &Archs)`, refusing each failed check by name. The search's composition of signals stays `gx_search::eval::Evaluator`.

No neural network, no inference runtime, and no SIMD evaluation path exists yet (deferred by the owner).

## What this page does not cover

- **State blob format and redaction agreement:** See [12 state blob](hld/12-state-blob.md) for L0/L1 blobs, canonical order (`CIx`), and `gx-blob::redact`.
- **Encoder registry internals, conformance kit, and reference-engine comparison:** See [22 encoders](hld/22-encoders.md).
- **Deterministic seeding:** See [seeding](seeding.md) for the SplitMix64 decision-seed primitive, domain-separation tags, and golden vectors.
- **Wire protocol messages:** See [17 wire protocol](hld/17-wire-protocol.md) for the JSON `Ask` and `Answer` messages sent to human and wire-bot seats.
- **Bot baseline rules, driver boundary and parity runs:** See [Bots and policies](policies.md) and [26 policies](hld/26-policies.md).
