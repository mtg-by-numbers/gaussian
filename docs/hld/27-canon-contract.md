# Canon contract: the cross-engine canonical decision

Two engines play the same deal in lockstep only if they pose every decision in the same words. This page is that wording: the codes every adapter writes, the order of options, what a parity run compares, and how a difference between two engines is classified before anyone writes code. Conformance fixtures pin it, and both adapters must pass them.

```mermaid
flowchart LR
  D{"engines differ"} -->|"same choice, other wording"| Q["question shape"]
  D -->|"one cannot reach it"| C["capability gap"]
  D -->|"one is wrong"| R["rules disagreement"]
  Q --> A["fix both adapters"]:::key
  C --> V["fix that driver"]
  R --> E["fix wrong engine"]
  F[("decisions.tsv")]:::data -.->|pins| A
```

Terms: [glossary](../glossary.md). The byte-level reference is the module docs of [`gx_oracle::canon`](../../crates/gx-oracle/src/canon.rs) and [`gx_oracle::trace`](../../crates/gx-oracle/src/trace.rs); this page says what those codes mean between engines and how they change. gaussian leads a lockstep run; gorge follows it decision by decision ([26 policies](26-policies.md#canonical-decisions), [State encoding](../state-encoding.md#the-canonical-decision-encoding)).

## Rules designed here

None. This page homes no rule id. It cites the rules an adapter must keep: CR 601.2 (the order of a cast's choices), CR 118.12 (unless costs), CR 701.24a (shuffle), CR 510.1c and 601.2d (division).

## Classify every difference first

Every difference a parity run finds gets exactly one of three classes before any change is made. The class decides where the fix goes.

<!-- main-table -->
| Class | What it is | Where the fix goes | Never |
|---|---|---|---|
| **question shape** | Both engines offer the same legal choices but ask in different words: one poses a "you may pay" as YES / NO, the other as two modes; one lists "up to N targets" with a stop action, the other with none. | Both adapters normalise to one canonical form, written here and pinned by a fixture row. | Change an engine to match another engine's wording. |
| **capability gap** | One engine, or its driver, cannot reach a legal action in the mode tested: the gorge follower's planner never offers a kicked cast, so the leader's kicked cast has no counterpart. | The driver that lacks the action gains it. Until then the run gates the action off for both sides and counts it. | Hide the action in an adapter (answering the question for the policy, dropping an option), except as a named, gated stopgap listed under "Named gaps". |
| **rules disagreement** | The engines offer different legal choices for the same state. | The wrong engine, with the CR rule and corroborating Forge, XMage or ruling evidence in the commit. | Fix the engine that leads only because it leads, or revert a cited fix because the other engine diverges. |

A difference is a question shape only when the decode back to the engine's own answer is a bijection: every canonical option answers exactly one native option, and no option is invented or dropped. Anything that adds, drops or answers an option is a capability gap or a rules disagreement.

<details>
<summary>Full numbers: how the classes landed in the 12-05 and 12-06 runs, 11 rows</summary>

| Finding | Class | Fix |
|---|---|---|
| "Up to N" targets: the stop action had no code on the gaussian side | question shape | `DONE` in the target decision (#2560) |
| Choose a colour; a modal trigger's mode; an activated ability's X | question shape | `MODE 0..4` W U B R G; `MODE` per mode; `NUMBER` per amount (#2560) |
| A post-deal library shuffle | question shape (side data) | the leader writes `R`; the follower replays it (#2566) |
| "You may pay" in a resolving spell: YES / NO against two modes | question shape | `MODE 0` pays, `MODE 1` declines (#2568) |
| A kicked cast: gaussian asks after the cast, gorge lists it as a cast | question shape | `CAST` with `FLAG_KICKED` beside the plain `CAST` (#2583) |
| The gorge follower never offers a kicked cast | capability gap | the follower plans the kicked cast; gated off until then (gap G4) |
| An additional cost with an unaffordable branch; a target-dependent cost reduction | rules disagreement (open) | per card, CR 601.2b, 601.2f; corroborate before either engine changes (#2567) |
| A land or rock that adds one mana of the colour it chose: gaussian's canonical plan never took it, so it paid with a higher-keyed source | capability gap | the gaussian adapter reads the chosen colour into the candidate (`canon_mana_chosen.rs`, CR 607.2, 106.1) |
| A `{T}`, sacrifice-this source: the follower took it before a creature that pays alone | capability gap | the follower's plan admits such a source only in a second pass, as grain rule 2 says (`paymin.go`, CR 605.1a, 601.2g) |
| A land that adds one of two colours, floated for a shape or flash-for-a-surcharge cast: the follower's probe saw no mana (gorge asks the colour after the activation), so it skipped the land | capability gap | the follower probes each colour of that ask and answers it with the planned colour, unposed (`canon_floatpick.go`, grain rule 1) |
| Several attackers dividing combat damage: the follower posed them in gorge's queue order | capability gap | the follower looks ahead on a clone and poses the divisions in ascending attacker ref, as canon.rs says (`canon_divorder.go`, CR 510.1) |

</details>

## The code space

A decision is one record: the seat that answers, a **kind**, a **purpose**, and its options as sorted `u64` canonical actions. The policy answers with the index of its pick in that sorted list.

```text
action:  63..56   55..40   39..24   23..8    7..4         3..0
         act:8  | a:16   | b:16   | x:16   | bits:4     | owner:4
```

| Field | Meaning |
|---|---|
| ref (`a`, `b`) | `0..=7` a seat; `16 + seat*128 + pos` a dealt card (commanders, hand, library top first, as the start file lists them); `0x4000 + n` the n-th object created in play; `0xFFFF` none |
| `x` | an ordinal: a face or alternative cost (`CAST`), an ability (`ACTIVATE`), an occurrence (`ORDER`), a mode, a number |
| owner (flags bits 0..3) | `seat + 1` of the object in `a` (in `b` for `TARGET`, `ATTACK`, `ASSIGN`); `0` when that operand is a seat or absent, and always `0` for `NO_ATTACK` |
| flags bit 4 | `FLAG_KICKED` (`0x10`) on a `CAST` that pays its one kicker (#2583); no other act carries it |
| purpose | `pack(CAST or ACTIVATE, object, 0, 0, owner)` while a cast or activation is announced; `pack(ORDER, source, 0, 0, owner)` for a trigger's targets and modes; `0` otherwise (canon.rs grain rule 10) |

<details>
<summary>Full numbers: canonical actions, 25 rows</summary>

| Act | Byte | Operands | Posed in |
|---|---|---|---|
| `PASS` | `0x00` | none | `PRIORITY` |
| `KEEP` | `0x01` | none | `MULLIGAN` |
| `MULLIGAN` | `0x02` | none | `MULLIGAN` |
| `PLAY_LAND` | `0x10` | `a` card | `PRIORITY` |
| `CAST` | `0x30` | `a` card, `x` face or alternative cost; flags bit 4 kicked | `PRIORITY` |
| `ACTIVATE` | `0x40` | `a` source, `x` printed ability ordinal, never a mana ability | `PRIORITY` |
| `ORDER` | `0x60` | `a` trigger source, `x` occurrence among the options offered | `ORDER` |
| `ATTACK` | `0x70` | `a` creature, `b` defender (owner of `b` when it is a permanent) | `ATTACK` |
| `NO_ATTACK` | `0x71` | `a` creature, owner always `0` | `ATTACK` |
| `BLOCK` | `0x80` | `a` blocker, `b` attacker | `BLOCK` |
| `NO_BLOCK` | `0x81` | `a` blocker | `BLOCK` |
| `TARGET` | `0x90` | `b` target | `CHOOSE` |
| `MODE` | `0x91` | `x` mode ordinal | `CHOOSE` |
| `NUMBER` | `0x92` | `x` the number | `CHOOSE` |
| `YES` | `0xA0` | none | `CHOOSE` |
| `NO` | `0xA1` | none | `CHOOSE` |
| `PICK` | `0xB0` | `a` card | `CHOOSE` |
| `TOP` | `0xC0` | `a` card stays on top | `ARRANGE` phase one |
| `BOTTOM` | `0xC1` | `a` card to its library's bottom | `ARRANGE` phase one |
| `GRAVEYARD` | `0xC2` | `a` card to its graveyard | `ARRANGE` phase one |
| `NEXT_ON_TOP` | `0xC3` | `a` next card of the kept order | `ARRANGE` phase two |
| `ASSIGN` | `0xC4` | `b` recipient of one point | `DIVISION` |
| `PAY` | `0xC5` | none | `UNLESS` |
| `DECLINE` | `0xC6` | none | `UNLESS` |
| `DONE` | `0xF0` | none: stop picking | `CHOOSE` |

</details>

The kinds, by byte: `PRIORITY` 0, `MULLIGAN` 1, `ATTACK` 2 and `BLOCK` 3 (one creature per decision, ascending ref, grain rule 4), `CHOOSE` 4 (one pick; `DONE` once the minimum is met), `ORDER` 5 (one trigger placement), `ARRANGE` 6, `DIVISION` 7 (one point of damage) and `UNLESS` 8.

## Question shapes

Each row is one normalisation: the native question each engine asks, and the one canonical form both adapters write. A row here has a fixture row in `decisions.tsv` (its id in the last column).

<details>
<summary>Full numbers: question shapes and their canonical forms, 21 rows</summary>

| Question | gaussian asks | gorge asks | Canonical form | Fixture |
|---|---|---|---|---|
| up to N targets | targets plus the stop action | a target pick list with `Min` 0 | `TARGET` per target plus `DONE` | `target-up-to` |
| choose a colour | `CHOOSE` 0..4 | `color` options | `MODE 0..4`, W U B R G | `choose-colour` |
| choose a creature type (CR 205.3m, 614.1c, 608.2d) | a `TYPE` choose over every creature type of the program | `type` options, game-state order | `MODE` x = place in `creature_types.tsv` (G1) | `choose-creature-type` |
| a modal trigger's mode (CR 603.3c, 700.2a) | an announce of the mode | a `modes` ask | `MODE` per mode index | `trigger-mode` |
| a mode already chosen or without a legal target is withheld (CR 700.2, 700.2a) | the printed mode index | a `modes` ask numbered over the eligible modes | `MODE` with the printed index; gorge maps through the ask's eligible list | `trigger-mode-not-chosen-yet` |
| an activated ability's or a spell's X (CR 107.3a) | an announce of the amount | `x` options | `NUMBER` per amount | `activation-x`, `cast-x` |
| "you may" in a trigger | YES / NO | a `trigger_optional` ask | `YES` / `NO` | `you-may-trigger` |
| an ability's "you may pay" | a `PAY` choose | `trigger_cost_pay` / `trigger_cost_decline` | `YES` / `NO` | `trigger-cost-pay` |
| a resolving spell's "you may pay" | a `PAY` choose, no `UNLESS` bit | an `unless_pay` modes ask | `MODE 0` pays, `MODE 1` declines | `spell-pay-as-mode` |
| "unless you pay" (CR 118.12) | a `PAY` choose with the `UNLESS` bit | `unless` / `ordinary` | `UNLESS`: `PAY` / `DECLINE`, purpose 0 | `unless` |
| ward (CR 702.21a) | a `PAY` choose with the `UNLESS` bit | an `unless_pay` modes ask with no source | `UNLESS`: `PAY` / `DECLINE`, purpose 0 | `ward-unless` |
| an ability's "unless they pay" (CR 118.12), e.g. "loses 5 life unless they discard a card" | a `PAY` choose with the `UNLESS` bit | an `unless_pay` modes ask naming its source, its ability not switched (no `UnlessSwitched$`) | `UNLESS`: `PAY` / `DECLINE`, purpose 0; a switched ask ("you may pay; if you do") stays the `MODE 0` / `1` pair | `unless-ordinary-ability` |
| a cast from another zone by permission (CR 601.3, 702.34a) | a cast whose mode is flashback, a graveyard, exile or library-top permission | a cast with no alternative cost | `CAST` with `x` = face, never the permission | `priority-permission-casts` |
| commander to the command zone (CR 903.9a) | a state-based or replacement YES / NO | `command_zone` / `leave` | `YES` / `NO` | `commander-zone` |
| choose cards (discard, search, sacrifice) | object picks | a pick list | `PICK` per card, `DONE` once the minimum is met | `discard-pick`, `search-up-to` |
| scry, surveil | one arrange ask | one arrange ask with piles | `ARRANGE`: destinations, then the kept order | `arrange-*` |
| divide damage | an amount per recipient | one option per split | `DIVISION`: one `ASSIGN` per point above the floor | `division-*` |
| a cast as though it had flash for an extra cost (CR 702.8a, 601.2f) | the plain cast, listed at instant timing at the raised cost | a cast option of mode `mayflash`, which only the potential-cast walk prices | the plain `CAST` (`x` = face); off sorcery timing it is the only cast of the card, in a main phase the plain cast covers it | `priority-mayflash-cast` |
| choose cards from a hidden or public zone by an effect (a return from the graveyard, a hidden-origin pick) | object picks | a `hidden_pick` list | `PICK` per card, `DONE` once the minimum is met | `hidden-pick` |
| kicker (CR 601.2b, 702.33a) | YES / NO after the spell is chosen | a second cast option | a second `CAST` with `FLAG_KICKED` | `priority-kicked-cast` |
| hybrid or Phyrexian split (CR 107.4e, 107.4f) | an announce | settled by the payment | not posed: the payment settles it (gap G2) | none |

</details>

## Option ordering

The options of one decision are sorted ascending as `u64`; the policy's answer is an index into that list. Two consequences follow, and both adapters enforce them.

- **No two options share a code.** An adapter that would write the same code twice stops the game `X unencodable`; the duplicate is a question shape to resolve here (a new operand), never a tie to break.
- **A one-option decision is elided** (grain rule 3) and counted in `E`. A fixture row always has two or more options.
- **So is a pick every candidate of which must be taken** (grain rule 3): "each player sacrifices thirteen creatures" with two on the battlefield has one outcome. gorge's engine asks nothing there; gaussian's asks one pick at a time, and its adapter answers each pick whose remaining minimum covers every candidate itself (no `DONE` listed), counted in `E`. No fixture row: there is no canonical decision.

Within one decision, the order therefore follows the code: act first, then `a`, then `b`, then `x`. Codes that list several values of one question (`MODE`, `NUMBER`, `ORDER` occurrences) must use the same ordinal space on both sides, which is why a value list whose order depends on game state (a creature type) is mapped to a fixed list first (G1).

## What a run compares

```mermaid
flowchart LR
  L["gaussian leads"] -->|"D, S, B, E, X"| T[("leader trace")]:::data
  L -->|"M, R side data"| T
  T -->|"answers, payments, shuffles"| F["gorge follows"]
  F --> U[("follower trace")]:::data
  T --> P{"parity.py"}:::key
  U --> P
```

A parity run compares the **pair stream** of each game: its `D`, `S`, `B`, `E` and `X` records in file order. Everything else is **side data**: read by game and record index, never part of the stream, never in the rolling digest (`D`, `S` and `E` only). The record grammar is [`trace.rs`](../../crates/gx-oracle/src/trace.rs); the classes are [`parity.py`](../../tools/xengine/parity/parity.py)'s.

| Record | Role | Stream |
|---|---|---|
| `D` decision, `S` projection hash, `E` game end | the decisions and the state at each sync point | compared, digested |
| `B` bot view hash, `X` exception | the bot's input; a stop and its class | compared |
| `M` payment, `R` shuffle | what the leader did that the follower replays | side data |
| `O` options, `P` projection bytes, `U` view bytes | verbose detail that names a difference | side data |

An `R` record (`R g k seat len perm [refs [b]]`) is one library shuffle the leader made after the deal: `perm[k]` is the old position of the card now at `k` (CR 701.24a), and `refs[j]`, when present, is the ref of the card the leader held at old position `j`. An engine may leave a searched card in place or set it aside before the shuffle (CR 701.23a moves nothing), so the follower applies `perm` to the leader's order, found by ref, and not to its own. It relabels its refs by library position, because gaussian's refs follow slots and a shuffle moves cards between slots ([`canon_chance.rs`](../../crates/gx-bench/examples/xengine/canon_chance.rs), [`canon_chance.go`](../../tools/xengine/gorge-side/files/cmd/enginebench/canon_chance.go)). A trailing `b` marks a library effect that puts cards on the bottom in a random order (CR 401.4) instead: `refs` are its cards in the order the effect began with (top first) and `perm[j]` is the place there of the card now `j`th; the follower answers gorge's Fisher-Yates draws for that effect with the places that reach the order, and declines every other draw.

<details>
<summary>Full numbers: exclusion reasons, 7 rows</summary>

A game is excluded (never a pass) when one of these sits at or before its first difference on either side.

| Exclusion | Meaning |
|---|---|
| `chance` | a random result after the deal other than a shared shuffle (gap G3) |
| `stall` | the turn limit was reached |
| `unencodable` | a decision has no canonical form yet: a question shape this page does not cover |
| `refused` | a deck holds a card one engine refuses |
| `error` | the driver failed |
| `panic` | a recovered driver panic, counted apart so a crash never reads as a gap |
| `missing` | one engine has no trace for the game |

A game-over sync point (a seat lost and at most one is left) compares turn, step, the active and priority seats (priority is the active seat: nobody holds it once the game is over, CR 104.2a) and the seats, not the object lists: one engine stops at the loss, the other applies the leaver's departure first (CR 800.4a), and no player decides either. `canon.rs` "Projection" states it.

Otherwise the first difference has one class: `start`, `sequence`, `options`, `policy`, `projection`, `botview`, `payment`, `follow` or `terminal` (their meaning: the `parity.py` module docs).

</details>

## Named gaps

A gap is a known difference this contract does not settle yet. Each has a name, a class and the change that closes it; closing one is a contract change (next section).

<details>
<summary>Full numbers: named gaps, 7 rows</summary>

| Gap | Class | Today | Closes when |
|---|---|---|---|
| **G1** creature-type order | question shape | closed (#2986): a creature type is `MODE` over its place in one fixed list, `tools/xengine/parity/golden/creature_types.tsv` (the program's creature names in byte order on one tab-separated line, CR 205.3m); gaussian reads the printed name off its program, which numbers every creature type (`Program::subtype_name`), and the follower maps its option label to the same place and withholds a word the list lacks (20 words gorge's vocabulary adds); both adapters check their copy against the file | the fixture row `choose-creature-type` |
| **G2** hybrid and Phyrexian announce | question shape | not posed: the leader takes the first split, writes the locked cost in `M`, and the follower takes the first split that fits it, else `X follow cost` (CR 107.4e, 107.4f) | a split the two engines can reach differently gets a canonical form, or this page states the payment rule as the form |
| **G3** non-shuffle chance | capability gap | any random result after the deal other than a shuffle (coin, die, random discard) excludes the game as `chance` | the leader shares that result as side data, as `R` does for shuffles, and the follower forces it |
| **G4** kicked casts in the follower planner | capability gap | the gorge follower plans only plain, may-play, flashback and alternate-face casts, so it never lists a kicked cast; gaussian's kicked `CAST` is gated off (`XENGINE_KICKED_CASTS`) and, before #2583, the adapter answered the kicker "no" itself (#2568) | the follower plans the kicked cast as a payment action of its own; then the gate turns on and the stopgap retires |
| **G6** hybrid pip ask in the follower | capability gap | closed: the leader answers the pip ask with or without `--pay-trace`, and the follower answers its choose ask (`pay_G`, `pay_W`, ...) with its first option, both unposed, so the two sequences carry no record for it (`canon_flexpip.go`). Before it, the leader stopped `unsupported cast announce` and the follower `choose decision of kind "pay_G"` at the same decision, excluding the game (12-06 FDN runs) | closed |
| **G5** casts the follower planner declines for their cost's shape | capability gap | gorge's one-click planner declines an either-or additional cost and a target-dependent reduction (CR 601.2b, 601.2f), and its announce check asks the same planner; the follower lists such a cast from the potential-cast walk and begins it by floating the canonical-minimum set for the priced cost, then taking the board's cast (`canon_shape.go`), so its lands are tapped before targets are chosen where the leader taps them at CR 601.2g. The follower cannot defer the tapping by itself: both of gorge's routes into the CR 601.2g window, `Intent.Announce` (`ValidateCastAnnounce`) and `Intent.Payment` (`ValidateCastPayment`), re-plan the cast through the same one-click planner and refuse it, and the board lists the plain cast only once the pool pays it (2 heuristic bot-view games in the 12-06 runs) | gorge's announce check accepts a cast its potential-cast walk prices, so the follower can announce such a cast and pay it in the CR 601.2g window |
| **G7** a trigger's targets and its placement | question shape | when one seat places several triggers, gaussian asks each trigger's targets as that trigger is placed (CR 603.3d: the choices are made as it is put on the stack); gorge asks every placement first and the targets after; same choices, a different decision sequence (1 four-seat game per fixed and heuristic run, 12-06) | closed: place-then-target is the form (row `trigger-target-as-placed`); the follower plans each placement on a clone, poses that trigger's target and mode asks there before the next placement, and answers gorge's later asks from the plan, unposed (`canon_trigplan.go`) |

</details>

<details>
<summary>Full numbers: written drift to clean up, 3 rows</summary>

| Where | Drift | Contract |
|---|---|---|
| grain rule 2 in `xcanon.go`'s package docs | still the older "W, U, B, R, G then generic, lowest ref" payment rule | canon.rs grain rule 2: fewest creatures, fewest sources, ascending keys; 2a for a follower |
| canon.rs "Canonical action": owner of the object in `a` | read literally it gives `NO_ATTACK` an owner | both adapters write `0` for `NO_ATTACK`; this page and the fixtures say so |
| the `R` tag | `gx_policy::obs` uses `R` for a rollout record (`R g k sim actions`) and the parity trace uses it for a shuffle; both have five fields | a parity trace never carries obs records today; a trace version that mixes them renames one tag |

</details>

## Conformance fixtures

[`tools/xengine/parity/golden/decisions.tsv`](../../tools/xengine/parity/golden/decisions.tsv) holds one row per decision situation: the kind, the purpose, the options written symbolically, their packed and sorted bytes, the options hash a `D` record carries, and, where a hand-built input reaches the adapter, the native question each engine's adapter test poses. Three tests read it.

| Test | Checks | Run |
|---|---|---|
| [`canon_conformance.rs`](../../crates/gx-oracle/tests/canon_conformance.rs) | every row packs to its bytes and hash; owners only on objects; every act and kind has a row | `cargo test -p gx-oracle --test canon_conformance` |
| [`canon_conformance_tests.rs`](../../crates/gx-bench/examples/xengine/canon_conformance_tests.rs) | the gaussian adapter's encoders give each row's options, one native position each | `cargo test -p gx-bench --bin xengine conformance` |
| [`canon_conformance_test.go`](../../tools/xengine/gorge-side/files/cmd/enginebench/canon_conformance_test.go) | the gorge adapter poses each row's options, of its kind | in a gorge tree with the overlay, `GX_GOLDEN_DIR` set |

The rows were seeded from the golden options vectors and the cases #2560, #2566, #2568 and #2583 added. Rows whose encoding needs a live store or game (a priority listing, a division, the kept order of an arrange) are pinned at the byte level only and carry `-` in an adapter column; the adapters' session tests cover them.

## Versioning

The contract changes in one pull request that carries all of it, or not at all.

```mermaid
flowchart LR
  S["spec row"] --> X[("decisions.tsv")]:::data
  X --> G["gaussian adapter"]
  X --> O["gorge adapter"]
  G --> P["one pull request"]:::key
  O --> P
```


1. **This page**: the code, the question-shape row, or the gap it closes.
2. **The fixtures**: a row in `decisions.tsv` for every new code or form, and new golden vectors when a hash, projection or policy byte moves.
3. **Both adapters**: the gaussian adapter (`crates/gx-bench/examples/xengine/`, `gx_oracle::canon`) and the gorge adapter (`tools/xengine/gorge-side/files/`, `internal/xcanon`), each passing the fixture test.
4. **The trace version** (`trace=` in the header) moves when a record's fields change; a new code inside `D` does not move it.

Codes are append-only: a new act takes an unused byte, a new flags bit an unused bit, and no byte changes meaning. A change that would alter what an existing trace means is a new trace version. A fixture row that changes is an owner-visible contract change, like a golden vector.
