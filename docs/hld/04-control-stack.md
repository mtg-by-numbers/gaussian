# Turn, priority and the control stack

The engine's position in the rules procedure is the **control stack**: a byte
stack inside the store holding variable-size **frames**, each opened by an
8-byte **frame header** (kind, size, pc). A large frame carries its payload
inline, so one buffer of `6 x S` bytes ([Data](#data) gives the bytes) holds
every suspended procedure. `step()` runs the top frame until it needs a
**decision**; `apply(action)` hands the answer to the frame that posed it and
calls `step()` again.

Because every suspended procedure is bytes in the store, an L1 state blob
([12](12-state-blob.md)) taken at any decision, including one halfway through a
cast, resumes with no Rust call stack to rebuild. Terms:
[glossary](../glossary.md); lead decisions [D7, D17](00-decisions.md).

## Rules designed here

<details>
<summary>Full numbers: rules designed here, 8 rows</summary>

| CR | What this topic fixes | Rules doc |
|---|---|---|
| 116 | special actions are legal actions of the `Priority` frame that run a routine without the stack | [116, 117](../rules/116-117-special-actions-priority.md) |
| 117 | the `Priority` frame, the pass counter, CR 117.5's loop before priority | [116, 117](../rules/116-117-special-actions-priority.md) |
| 500 to 505, 512 to 514 | `Turn` and `Step` frames, the turn plan, turn-based actions per step | [500 to 505](../rules/500-505-turn-beginning-main.md), [512 to 514](../rules/512-514-ending-phase.md) |
| 506 to 511 | the combat frames sit on this stack; [10](10-combat.md) owns their payloads | [10](10-combat.md) |
| 601.2, 602.2, 608 | the `Cast`, `Activate` and `Resolve` frames' stages ([05](05-cast-resolve.md)) | [05](05-cast-resolve.md) |
| 724 | a decision's answering seat can differ from the seat it is for | [724 to 730](../rules/724-730-control-designations-subgames.md) |
| 725 | ending the turn or the combat phase unwinds frames | [724 to 730](../rules/724-730-control-designations-subgames.md) |
| 733, 734 | shortcuts as action runs; loop detection; rollback of an illegal action to an undo mark | [733, 734](../rules/733-734-shortcuts-illegal-actions.md) |

</details>

## HLD

### Context

![How apply reaches control, exec, legal, emit, the journal, the store and the views.](img/04-control-map.svg)

`control` writes frames only through `emit` with 03's frame events; no
replacement applies to them, so it skips `act` ([D4](00-decisions.md)).
`legal` reads two views and writes the current decision's action list into the
caller's `Scratch` ([D2](00-decisions.md)).

### The frame state machine

![Frame state machine from Game through Turn, Step, PreP, Priority, Cast, Activate and Resolve.](img/04-frame-states.svg)

A game starts with mulligans (CR 103) and walks the turn plan (500.1); untap
and most cleanup steps have no priority (500.3, 502.4, 514.3). CR 117.5's
loop is `Sba` then `TriggerOrder` until neither acts (704.3); a committed cast
or activation returns priority to the caster (117.3c), a resolution to the
active player (117.3b), and all passes with an empty stack end the step (500.2).

`Choose`, `Replace` and the combat frames are pushed above whichever frame
needs them and popped when done; the picture leaves them out. `Priority`,
`Choose`, `TriggerOrder`, `DeclareAttackers` and `DeclareBlockers` pose
decisions; the others run to completion or push one of these.

### Flow

![apply(i): reuse or re-enumerate the legal list, resume the posing frame, dispatch until a decision is needed.](img/04-apply-flow.svg)

`step()` is the loop from `dispatch` to `return`. At each decision `legal`
enumerates once, because the decision's count is needed anyway, and keeps the
list in `Scratch` tagged with the store key and the decision tag. The
**store key** is the store's address folded with a digest of the header's
generator state and next timestamp, so a state of another game, or of a branch
that drew or stamped differently, copied into the same buffer carries another
key and misses.
The **decision tag** is the `CONTROL` facet generation in `derived`, read right
after `SetDecision`; every frame event and every rollback bumps it, so an old tag
is refused. `apply(tag, i)` then reads entry `i` directly; a fork, an import or
another game on the same `Scratch` misses the tag and falls back to `nth`. One
case the key cannot see: two sibling branches of one state that reach the same
generation, frame, seat, kind and count without a draw or a timestamp; a caller
that copies such a sibling into a store in place clears the tag
(`legal::clear_tag`), as the session's restore does.

<a id="posed-decisions"></a>**What a posed decision tells its caller.** The
`Decision` that `step` returns carries a `topic` beside its kind: `Plain` when the
kind says it all (priority, declarations, mulligans, trigger order), else which
`Choose` it is: `Mana` (a cast's mana window, 601.2g), `Target` (601.2c),
`Announce` (a mode, X or a divided share, 601.2b, 601.2d), `Hand`, `Permanent` or
`YesNo` (a `Choose` frame's kind), `Replacement` (616.1) or `StateBased` (the legend
rule, a commander's return). It is read from the posing frame's kind, stage and
choice byte when the decision is read, so the store holds nothing new.
`legal::posed(scratch, store, decision)` lends the caller the list `step` already
filled, as a slice of its own `Scratch`, while the tag holds; it is `None` when the
list did not fit or belongs to another store or decision, and the caller then
lists with `enumerate` or `nth`. A policy, a search and the scenario engine read
the codes there instead of listing them again (no copy, no allocation; cost: one
frame lookup per `Choose` decision read, nothing for the other kinds).

<a id="rollback-and-the-decision-tag"></a>**Rollback and the decision tag.**
Rollback restores the decision record with the control header and bumps
`CONTROL` (generations never go down, [D11](00-decisions.md)), so the tag a
searcher held before the mark is refused. The decision itself is still posed:
re-reading it (`Ctx::decision`) gives the same seat, kind, frame and count under
the new tag, and `apply` through that tag is valid. A search loop re-reads after
each rollback and never `step`s to re-pose (pinned by gx-bench
`tests/rollback_repose.rs`). The re-read tag misses the `Scratch` list, because
the probe's `apply` cleared it and the probe's next decision overwrote it, so
the next `apply` takes `nth`: one enumeration up to `i`, against `step`'s pulls
plus a full enumeration. Keying the tag so a rolled-back state matches is
rejected: a store-side decision serial is restored by rollback, so two sibling
branches would pose equal tags and a list kept from the abandoned one would be
read as the other's, a wrong action rather than a miss. *Planned* (not built:
it adds a `Scratch` region): a parked list. A search mark opened at a pending
decision copies the list and its tag into a second `Scratch` slot; rollback to
that mark restores it, re-keyed to the new `CONTROL` generation, only when its
tag equals the mark's opening tag (the store is then the one the list was
enumerated from). The cost is a copy of `count` codes per mark; it touches the
`Scratch` layout, `legal`'s tag functions and a `control` wrapper over
`open_mark`/`rollback`.

### Decisions

<details>
<summary>Full numbers: decisions, 15 rows</summary>

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Where suspended procedures live | frames in the store | the host language's call stack (Forge, XMage), engine fields outside the saved state (gorge) | An L1 blob at any decision resumes; fork is a `memcpy`; phase.rs shows a stored `WaitingFor` works in Rust ([`WaitingFor`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/game_state.rs#L17201)). |
| Frame shape | a byte stack of variable-size frames, each with an 8-byte header (kind, size, pc), payload inline ([D7](00-decisions.md)) | one fixed record per frame; a Rust enum per kind; payloads in side pools | A `Sba` frame (well over a kilobyte, frame table below) and a `Priority` frame (16 B) share one buffer with no slack and no side record; `Copy` and pointer-free still hold. |
| Writes to frames | `emit` of `FramePush`, `FramePop`, `FrameSet`, `SetDecision` ([03](03-events-journal.md), [D5](00-decisions.md)), recorded by the `Full` journal only ([D17](00-decisions.md)) | journal frame events in every mode | An undo mark records the control header (`top`, `used`, `depth`, flags) and the decision record; a frame write under a mark saves prior bytes only below the mark's `used` (none under a `Cast` mark; the pass counter and popped frames under a caller's `Undo` mark), and rollback zeroes the frame bytes above the mark's `used`, so no control-stack bytes leak ([D6](00-decisions.md), [03](03-events-journal.md)). |
| Action encoding | an index into the decision's legal list in canonical legal order (strictly ascending action code, below) | a structured action the seat builds | The seat stays rules-ignorant; illegal actions cannot be expressed; search branches are dense integers. |
| Legal list | enumerated once at the decision into `Scratch` ([D2](00-decisions.md)); `apply` indexes it | re-enumerate in `apply` (`legal::nth` every time) | Saves the second enumeration on the hot path; the tag makes a stale list a miss, never a wrong action. |
| All pass in succession | one pass counter in the `Priority` frame (CR 117.4), reset by any action, a mana ability activated with priority included ([D17](00-decisions.md)) | a per-player "passed" set (XMage [`allPassed`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L1973)) | One byte; a seat that leaves lowers the live count. |
| CR 117.5 loop | `Sba` and `TriggerOrder` frames pushed before every priority | one function call that loops | A trigger-ordering decision inside the loop is then just a frame waiting. |
| Turn sequencing | a turn plan record: the base step list cursor, up to 8 inserted entries and 8 queued extra turns | a hard-coded step switch | CR 500.7 to 500.10 add steps, phases and turns; the plan is data. |
| Illegal actions | the journal's undo mark, opened by `Cast` or `Activate` at 601.2a and closed at `CastCommitted` ([D6](00-decisions.md)) | copy the whole state (XMage, phase.rs); compensating events (gorge) | Cost is the events the attempt emitted ([03](03-events-journal.md)); works under `NoJournal`. |
| Loop detection | a masked fingerprint of the store at armed `Priority` pushes, kept in the `Game` frame | byte equality of the store; a turn or action cap | Incarnations and timestamps grow every cycle, so raw bytes never repeat (CR 400.7, 613.7). |
| Shortcuts | a seat-proposed run of action indexes, applied with `apply_run` | auto-pass flags inside the engine | CR 733.2 is a negotiation between players; the engine checks each action of the run when its turn comes. |
| Sets a routine builds | a set tail inside the `Resolve` frame, k x S/8 bytes, sized at push from the routine | a store pool of ObjRef lists; one fixed tail of 6 sets in every `Resolve` | no new store bytes ([D17](00-decisions.md)); 93% of abilities have no set and keep 56 bytes ([02](02-ir-program-filters.md#set-registers)). CR 608.2c |
| Cast during resolution | the `CAST` op pushes a `Cast` frame above `Resolve`; `CastCommitted` pops back to `Resolve` with no priority | resolve first, then cast at the next priority | CR 608.2g: the spell is cast mid-resolution and the resolution continues; the `Cast` frame reads `below` to know it. |
| Vote for words | a loop over the seats from the controller, one choice each, that adds to a bound number per word | a vote frame kind of its own | the `Choose` frame already walks seats in turn and delivers each answer; CR 701.38a |
| A search's finds | one `Choose` kind, `LIBRARY`: the frame holds a second slot bitset after the pick set, the **candidates**, marked once when the choice is posed (each card of the searcher's library through `pf::test`); the picks are delivered whole into set register `s0` of the `Resolve` frame (`resolve::put_set`) | one kind per question ("find", "top N"); a pool of `ObjRef` lists; a filter kept in the frame and re-run for every legal list | a search may find fewer, or none (CR 701.23b), so `min` is 0 unless the search names no quality and an exact count; the legal list is the candidates and `DONE`, no card twice; a seat that left delivers nothing (CR 800.4a); the searcher looks at the cards it may find (one `LookAt` row each, posed with the choice, shown to it alone). The scry and surveil split is a second use of the same kind (below). CR 701.23, 608.2c |
| A scry's or surveil's cards | the same `LIBRARY` kind; the op keeps its own state in the `Resolve` frame's `aux` word (how many cards are looked at, stay and are ordered, and where the top card belongs) and restarts at itself after each answer; the order chosen so far stands in the library itself, whose looked-at cards are hidden from the other players until the end; every answer lands in `s0` | a second kind (`LIBRARY_TOP`) with its own table row and file; the order held in the frame, which bounds the number of cards | no new kind and no new frame bytes: the first answer (any number of the top `n`: min 0, max `n`) names the cards that go to the bottom (scry) or the graveyard (surveil); each end of two or more cards is then ordered by one pick per position (min = max = 1, the last card of an end no choice), the card on top staying there until the last run; one `LibraryOrder` row per end that moves, then, for surveil, a `ZoneMove` per card put into the graveyard. A look at more than six cards stops by name; the compiled routine asks for `s0` through a `SET_OP s0, s0, #0` clear after the op. CR 701.22a, 701.25a |
| A card name (`NAME`) | one `Choose` kind, `NAME` (`ckind = 9`), posed by `CHOOSE_VALUE dst, #0, seat`; no candidate bitset: the legal list has `S + U` ascending `CHOOSE \| idx` codes with no `DONE` (`min = max = 1`), where `S = Program::choosable_names().len()` is the in-game shortlist and `U = Program::name_count()` is the format-legal release name table (`0..U`); `idx < S` delivers `choosable_names()[idx]` and `idx >= S` delivers `idx - S` into register `reg` of the `Resolve` frame (`resolve::put_reg`) | a candidate bitset in the frame; passing raw name ids as action operands; storing chosen names in a store pool; copying the full table into `Scratch` | full CR 201.4 card-name universe with no new frame bytes and no allocation; duplicates between shortlist and table are harmless (two codes, one outcome); `Sink::nth(i)` stops at entry `i`, so replay costs at most `i` pushes; `S + U == 0` skips the choice with `reg = 0` (CR 101.3); `S + U` is exact, never truncated, and at most `NAME_MAX` = 65,534 (`Decision.count` is a u16 and `u16::MAX` means no list), past which the pose is a counted capacity stall, guarded in CI by `gx-bench`'s `name_universe` test; a seat that left delivers nothing and leaves `reg = 0` (CR 800.4a); replay is byte-equal from `ChoiceMade` (`CHOOSE \| idx`). |
| One or more of `n` options (`OPTION`) | one `Choose` kind, `OPTION` (`ckind = 13`), posed by `CHOOSE_VALUE dst, #(OPTION_BASE + n), seat` (`OPTION_BASE = 0x100`, `2 <= n <= 8`) for one pick (`min = max = 1`, delivers the index `0..n`), or with `choose_option::pack(n, min, max)` (`MULTI = 0x0400`, `0 <= min <= max <= n`, `max >= 1`) for a subset pick: `filter` keeps `n` in its low byte and bit 8 (`0x0100`) marks multi-pick over the existing pick set (`SET`, a bitmask of chosen options); single-pick lists `CHOOSE \| 0..n` with no `DONE` and delivers the index; its chooser operand is `seat \| barred << OPTION_BARRED`, where an option of `barred` can't be done: it is not listed (until the answer `SET` holds `barred`), one option left is the answer unasked, and with none the answer is 0 (CR 608.2d); a one-pick vote for a word names in bits 12 to 15 of the immediate (`OPTION_VOTES`) the first of the registers that count the votes, `FrameChoose::earlier` keeps it, and the voter is told the numbers (CR 701.38b, 101.4b); multi-pick omits already-picked options, offers `DONE` once `picked >= min`, finishes automatically at `max` picks or `DONE`, and delivers the `1 << i` bitmask into `dst` (`resolve::put_reg`). A kind of counter (`CHOOSE_VALUE dst, #(CHOICE_COUNTER + r), seat`, CR 122.1) is one more list of it: bit 11 of `filter` (`0x0800`) says that its low byte is no number of options but the register of the destination `Resolve` frame with the object or player; each kind there is `CHOOSE \| id`, in the order of the ids, read from the counters when the question is listed and again when it is answered, so any number of kinds is listed and a saved, undone or forked game lists the same (`choose::counter_kind`); one kind is taken unasked and none leaves `dst` 0; when the object or player leaves the game while the question is open, no kind is left and it ends with no answer (CR 800.4a) | a yes or no whose meaning the decision does not say; nested `ChooseAmong` trees; one kind per option count | a reader sees `n` numbered options (and `DONE` once `min` is met for multi-pick), never a bare yes or no or a nested subset tree; no new frame bytes (`filter` high byte and `SET` were already present); a seat that left delivers nothing and `dst` stays 0 (CR 800.4a; CR 800.4g passes on unless `OPTION_LIVE` is set). CR 608.2d, 700.2 |
| One card of a set (`SET`) | one `Choose` kind, `SET` (`ckind = 12`), posed by `CAST` with `cast_flag::ONE` when its set register holds two or more castable candidates (CR 608.2g): the op prunes the register to those candidates first, the frame copies it into the candidate bitset when the choice is posed, and the pick replaces the register (`resolve::put_set`) so the op's re-run casts exactly that card. `CHOOSE_HAND` in the `AMONG` mode poses it too, over any set register, and `filter` then holds what the picks must have in common or add up to (`choose/rule.rs`: different powers, mana values or names, a total at most): a candidate is offered only while it and the picks keep the rule | one kind per question; a choices pool of `ObjRef` lists; the candidates re-tested in the legal list | the register is the candidate list, so no filter runs in the frame and a card that changed zone since is no longer castable on the re-run; exactly one candidate is cleared from the register and cast with no decision; a seat that left delivers nothing and the register empties (CR 800.4a). CR 608.2g, 608.2d |
| Any number of a set's objects as one pile (`PILE`) | the first kind past the `ckind` nibble (`kindx = 16`, owner decision 12-15: every one of the 16 nibble values was taken, so the layout's first reserve byte became `kindx`, the other kinds keep their numbers and read 0 there); posed by `CHOOSE_HAND` in mode `PILE` over set register `reg` (CR 700.3): the frame's `ckind` nibble holds its host kind `SET`, so candidates (the register, objects of any zone) and delivery (the picks replace the register as a set, `resolve::put_set`) are the set kind's; `min` 0 and `max` the count, so a pile may be empty (700.3d); the rest is `SET_OP` difference, each object in exactly one pile (700.3a); no object moves (700.3c) | a pick that is an object row; a pile as an object (700.3b) | a seat that left delivers nothing and the register empties (CR 800.4a). `scenarios/700` has no card for it yet (#3499). CR 700.3 |
| Whether to reveal the first card drawn in a turn (`MIRACLE`) | `kindx = 17`, its host kind `FLOW`; pushed by `act` right after the batch that drew the card, above whatever proposed it (`trigger::miracle`), so that batch counts as suspended; where the same batch draws again for that seat (a draw replaced by several), the rows from that draw on wait under the question in a `Replace` frame at its entry stage with nothing left to ask, and are written after the answer as a batch of their own; the frame keeps the drawn card's reference behind the two answer bytes and behind that the permanent whose rule asks (`REVEAL_FIRST_DRAW`), 0 for a miracle of the card, and behind that which one (u16: 0 its own, else the routine of the static ability that gave it); yes reveals the card to every seat and pends its trigger, or writes the permanent's act on the card (`REVEALS_DRAWN`), no does nothing; the answer makes the frame the next question about the card, of another miracle it has or of another such permanent, if one is left | a question of the draw step or of `DRAW` alone (an ability, a replacement and a turn-based draw all draw); a mark on the card | one place asks for every draw; asked only when the drawn card is the first the seat draws this turn, and has miracle or a permanent lets the player reveal it (CR 701.20a). A copy of the game for a seat that is not asked holds no such question; that the game waits, and for whom, can't be hidden. A seat that left delivers nothing (CR 800.4a). CR 702.94a, 121.2 |

</details>

**A search inside a resolution** (CR 701.23, 701.24a, 400.6): `SEARCH` stops the run, the `Resolve` frame
suspends at the next op, and a `LIBRARY` `Choose` frame above it asks the searcher; the picks land in `s0`,
where the put and the shuffle that follow read them. A search of the library with the graveyard or the hand is
the same frame with the cards of all its zones as candidates; the yes or no about the library comes before it
(`CHOOSE_MAY`), and the shuffle reads that answer.

![SEARCH suspends into a Choose frame, puts the picks into a set, puts them onto the battlefield and always shuffles.](img/04-search-flow.svg)

**A scry inside a resolution** (CR 701.22a, 701.25a): `SCRY` or `SURVEIL` looks at the top cards
(`LookAt`, for the scrying seat only), then asks again and again through the same `LIBRARY` kind, restarting
at itself each time with its state in the frame's `aux` word, until every end is ordered; one batch then
writes the order, and for a surveil moves the picked cards to the graveyard.

![SCRY or SURVEIL: look at the top n, choose which go to an end, order each end, one batch.](img/04-scry-flow.svg)

**A card name choice inside a resolution** (`Choose` frame `NAME` kind, `ckind = 9`; CR 201.4, 101.3, 608.2d, 800.4a):
`CHOOSE_VALUE dst, #0, seat` zeroes `dst`, suspends the `Resolve` frame at the next op, and pushes a `NAME` `Choose`
frame above it (skipped without pushing when `S + U == 0`, leaving `dst = 0`). The frame needs no candidate bitset
and copies no table: its index space is `S = Program::choosable_names().len()` shortlist entries (the cards present
in the game, ascending name id), followed by `U = Program::name_count()` release-table entries (`0..U` in table
order), listed lazily as `S + U` ascending `CHOOSE | idx` codes with no `DONE` (`min = max = 1`). `Sink::nth(i)`
stops at entry `i`, so answering or replaying a choice past `legal::LIST` costs at most `i` pushes with zero
allocation. The pick stores the chosen name's id in the frame's pick set (`choosable_names()[idx]` for `idx < S`,
`Program::numbered_name(idx - S + 1)` otherwise: for a card that shares its name with an earlier one, that card's id,
CR 201.2a) and delivers it into register `dst` of the `Resolve` frame via `resolve::put_reg` (replay from
the decision log is byte-equal; duplicates between the shortlist and the table are harmless: two codes, one outcome)
and onto the resolving object as a `gx_prog::chosen` row of kind `NAME` (link `0x7FB5`), which the filters of the later
instructions read as "the chosen name" (atom `SOURCE_NAME`, value 2; CR 607.2). A seat that left delivers nothing and
leaves `dst = 0`. A choice with words ("a nonland card name", CR 201.4a) has the immediate
`op::choose::name_choice(rule)`, `rule` a row of `gx_prog::chosen::NAME_RULES`; the frame's `filter` field holds the
rule, and only the codes whose card (`Program::named_face`) it allows are listed, each with its number unchanged. A
permanent that has its controller choose a name as it enters (CR 614.1c) poses the same frame over its `Replace` frame,
the rule in `Entry::except`, and keeps the same row.
The list is at most `choose::name::NAME_MAX` = 65,534 entries (`Decision.count` is a u16; `u16::MAX` means no list in
`legal::set_tag`): a larger `S + U` is never cut (CR 201.4) but stalls the pose, counted in `env.stalls`, and
`gx-bench`'s `name_universe` test fails CI before the release table can outgrow it.

## LLD

### Data

The control area is a 16-byte control header with the decision record, the
56-byte turn plan, then the frame bytes. Frames are 8-byte aligned; `below`
links each frame to the one underneath, so a pop is `top = frame.below`.

![Frame header, 8 bytes](img/04-frame-header.svg)

![Control header and decision record, 16 bytes](img/04-control.svg)

![Turn plan, 56 bytes](img/04-turn-plan.svg)

**Frame table.** Every frame any core topic uses, in `FrameKind` order (the
header's kind byte: `Game` 0 to `CombatDamage` 13, then 15's reserved `Subgame`
14 and `Melee` 15). Sizes include the header; "scales" marks a payload whose
width follows S ([D8](00-decisions.md)). A frame with no layout TOML takes its
size from this table, and gx-core's frame test checks every row at four and
eight seats.

<!-- main-table -->
<details>
<summary>Full numbers: frame sizes, 16 rows</summary>

| Frame | Payload | Bytes, 4 seats | Bytes, 8 seats | Poses decisions | Layout owner |
|---|---|---:|---:|---|---|
| `Game` | starting seat, mulligan round, kept-seat mask and mulligan cursor, loop ring | 80 | 80 | mulligans | 04 |
| `Turn` | turn number, active seat, the turn's real-choice count `choices` | 24 | 24 | no | 04 |
| `Step` | step, phase, cleanup repeat, batch id | 16 | 16 | no | 04 |
| `Priority` | pass counter, live seats, reserved `team_passed` mask ([15](15-everything-in.md)) | 16 | 16 | yes | 04 |
| `Cast` | object, ability, undo mark, modes, cost plan | 64 | 64 | yes: the announcements, targets and mana window, as `Choose` ([topic](#posed-decisions)) | [05](05-cast-resolve.md) |
| `Activate` | as `Cast` | 64 | 64 | no (a payment refused rolls back to its mark) | [05](05-cast-resolve.md) |
| `Resolve` | object, routine, 8 registers, the op's batch count `iter` and saved word `aux`; pc is the op index; a set tail of k set registers when the routine declares k > 0, and, when the object has object-capable targets, `lki_n` 72-byte target LKI entries after the sets ([04-frame-resolve-lki](layouts/04-frame-resolve-lki.toml), CR 608.2h) ([02](02-ir-program-filters.md#set-registers)) | 56, or 64 + 80k + 64m | 56, or 64 + 160k + 64m | no (pushes `Choose`, or `Cast` from the `CAST` op) | 04, stages in [05](05-cast-resolve.md) |
| `Choose` | choice kind, bounds, filter, destination frame and register (8 + i: set register i), then a pick set of one bit per slot | 24 + pad8(S/8) = 104 | 184 | yes | 04 |
| `TriggerOrder` | the header and the round's bound (the batch of the round's first put, CR 603.3b: a row of that batch or later waits for the next round), with, while another player chooses an ability's targets, the ability's controller (bits 20 to 23) and the opponent the controller named to choose (bits 24 to 27), each seat + 1 and 0 for nobody (CR 603.3d, 800.4g); the placing seat, its rows and their order are read from the store's pending area each time, never kept in the frame (D1: a fork or rollback poses the same list); listing finds the seat from one pass of controller bits and `nth` stops at its entry | 16 | 16 | yes | [08](08-triggers.md); no layout TOML, size from this row |
| `Sba` | batch id, step, count; one slot bitset of pending actions per object SBA check (24, scales), 6 seat masks ([D21](00-decisions.md)) | 1,944 | 3,864 | no (pushes `Choose`) | [09](09-sba.md) |
| `Replace` | applied and candidate sets over `repl_index` entries (scales), decider, cursors, then the staged event batch inline, 16 B per event (k events), the waiting rows' applied sets as m runs, and the batch's payload (p words) | 64 + 16k + pad8(24m + 2p) | 104 + 16k + pad8(44m + 2p) | yes: it poses its own replacement choice, since a `Choose` record cannot hold an entry set; pushed only when a replacement choice is needed | [07](07-replacement.md) |
| `DeclareAttackers` | seat, candidate cursor, requirement bound, batch id, 4-byte undo mark handle (opened at 508.1a, [10](10-combat.md)) | 32 | 32 | yes | [10](10-combat.md); `10-frame-attackers.toml` |
| `DeclareBlockers` | as `DeclareAttackers`, per defending seat; mark opened at 509.1a | 32 | 32 | yes | [10](10-combat.md); `10-frame-blockers.toml` |
| `CombatDamage` | step (first strike or regular), batch id, assignment cursor, damage left | 24 | 24 | no (pushes `Choose`) | [10](10-combat.md); `10-frame-damage.toml` |
| `Subgame` | seed, seats, depth, carry, winners, held count (reserved, CR 730) | 24 | 24 | no | [15](15-everything-in.md) |
| `Melee` | reserved for Grand Melee (CR 807); the header only until its group lands | 8 | 8 | no | [15](15-everything-in.md); no layout TOML, size from this row |

</details>

The 04-owned payloads:

![Game frame, 80 bytes](img/04-frame-game.svg)

![Turn frame, 24 bytes](img/04-frame-turn.svg)

![Step frame, 16 bytes](img/04-frame-step.svg)

![Priority frame, 16 bytes](img/04-frame-priority.svg)

![Resolve frame, 56 bytes](img/04-frame-resolve.svg)

![Resolve frame set tail, 96 bytes at four seats with one set](img/04-frame-resolve-sets.svg)

The set tail follows the 48 bytes above. k is the routine's set
register count, 0 to 6, so k = 0 keeps today's frame. `collect` and `batch`
name the one register the running op gathers into ([02](02-ir-program-filters.md#set-registers)).
When the object has object-capable targets (a spec with `zones != 0`), the
tail also carries `lki_n` 72-byte target LKI entries after the sets, one per
object-capable target (m = `lki_n`, 0 to 8): a `TargetLki` fold writes a
36-word staged `lki.toml` image there, `refs` forced to 0 ([04-frame-resolve-lki](layouts/04-frame-resolve-lki.toml), CR 608.2h).

The head is 16 bytes: `run` (offset 8, u16) names a targets-pool run of the last-known
images of the last `MOVE_SET` batch's members (CR 608.2h, 400.7j); `SetLki` writes it,
cause 1 and every `FramePop` free it. Moved bytes (owner-approved D-20261216-1): `set[0]`
from 8 to 16, every later register and the `lki_n` entries with it.

![Choose frame, 24 bytes](img/04-frame-choose.svg)

![Control stack at five moments, against the four-seat capacity](img/04-stack-map.svg)

Every size is padded to a multiple of 8 bytes, so inline `ObjRef`, u32 and u64
fields stay aligned ([D7](00-decisions.md)). A pass uses 128 bytes; a cast
inside a resolution, with a mana ability whose event is replaced and a choice
open, uses 408; an SBA pass with a legend-rule choice uses 2,080; an SBA pass
whose 80-event batch waits on a replacement choice uses 3,424. A cascade whose
routine holds two set registers, casting with a choice open, uses 432.
The capacity is 6 x S bytes, 3,840 at four seats and 7,680 at eight, so that a
board wipe in a Commander game with two replacement effects out fits.

<a id="staged-batch-capacity"></a>**Staged-batch capacity** (the one home of
these counts, [D8](00-decisions.md)). A staged batch at a replacement choice is
bounded twice: by the control stack, and by phase 1's row buffer, `MAX_ROWS` =
768 rows at every seat count (`gx-core::replace`; #6576: a creation of 256 tokens
with a counter each stages 512). Beside the `Sba` frame and
its `Choose`, the stack has room for 106 events at four seats and 223 at eight,
so a batch that waits at a choice holds at most 106 at four seats and 223 at
eight. Inside an ordinary resolution the stack has room for 223 at four seats,
and a batch with no choice open is bounded by 768 alone. A batch past these counts
packs its rows ([07](07-replacement.md#packed-rows)); similar rows, as those of many
equal tokens, then take 4 or 5 bytes each. [01](01-store-identity-zones.md#byte-ledger) holds the store's
total. A push past capacity is a capacity
stall, counted and visible to the gate; the real high-water mark is measured
at G0 and sets the capacity ([D7](00-decisions.md)).

`Scratch` holds the legal list: up to 1,024 action codes of 4 bytes plus a
16-byte tag (store address 8 bytes, decision tag 4, count + 1 in 2, so an
all-zero tag never matches, then 2 zero bytes). [14](14-speed-alloc.md) sizes
`Scratch`; a decision with more actions keeps no list and `apply` uses `nth`.

**Canonical legal order.** An **action code** is a u32: the class in bits 24 to
31, the class's operand in bits 0 to 23. A decision's legal list is its codes in
strictly ascending order. Each posing frame has one enumerator, and `fill`,
`nth` and `check` all run it, so they cannot disagree; a code out of order is
counted and fails the tests.

<details>
<summary>Full numbers: data, 12 rows</summary>

| Class | Code | Operand | Posed by | CR |
|---|---:|---|---|---|
| `PASS` | 0x00 | 0 | `Priority` | 117.3d |
| `KEEP` | 0x01 | 0 | `Game` (mulligans) | 103.5 |
| `MULLIGAN` | 0x02 | 0 | `Game` (mulligans) | 103.5 |
| `SPECIAL` | 0x10 | the object's slot (bits 8 to 18) and the action byte (0 to 7: 0 play land, 1 play back face, 2 turn face up) | `Priority` | 116 |
| `MANA` | 0x20 | the source's slot and ability | `Priority` | 605.3a, D17 |
| `CAST` | 0x30 | the object's slot (bits 8 to 18), cast-as mode (4 to 7) and face (0 to 3) | `Priority` | 601 |
| `ACTIVATE` | 0x40 | the source's slot and ability | `Priority` | 602 |
| `CHOOSE` | 0x50 | the option index | `Choose` | 601.2, 608.2 |
| `ORDER` | 0x60 | the pending row put next | `TriggerOrder` | 603.3b |
| `ATTACK` | 0x70 | the attacker and its target | `DeclareAttackers` | 508.1, D16 |
| `BLOCK` | 0x80 | the blocker and the attacker | `DeclareBlockers` | 509.1, D16 |
| `DONE` | 0xF0 | 0 | the declaration frames | 508.1, 509.1 |

</details>

Pass is class 0, so it is always entry 0 of a priority decision. Within a class,
an operand that holds a slot orders by slot: the order is deterministic within
one store, and a blob import that renumbers slots enumerates again.

The slot is the operand's high field, so one card's codes sit together and a
lower slot's come first:

- `CAST`: slot in bits 8 to 18, cast-as mode in 4 to 7, face in 0 to 3.
  `SPECIAL`: slot, then the action byte (0 play land, 1 play back face, 2 turn face up). `MANA` and
  `ACTIVATE`: slot, then the ability index.
- A modal card's back face (CR 712.8b) lists before the next slot. A card on
  an adventure in exile (716.3d) lists among the hand by its slot: `cast::list`
  walks hand, command zone and exile once, in slot order.
- `legal::operand::decode` returns the face and mode with the slot.

The decision record in the control header holds the seat, the answering seat,
the decision kind, the posing frame's offset and the count. Decision kinds:
`Priority` 0, `Choose` 1, `TriggerOrder` 2, `DeclareAttackers` 3,
`DeclareBlockers` 4, `Mulligan` 5. The record has no tag field: the tag is the
`CONTROL` facet generation after `SetDecision`.

Player control (CR 724, #3497). The answering seat differs from the seat when
the seat's turn is controlled: `pose`, the one place every frame's
`Flow::Decide` becomes a decision, writes `answerer` as the controller held in
the seat fact `ctl_by` (`Designate` id `CONTROLLED_BY`, seat + 1, 0 none) of the
decision's seat, one byte read and one branch. The redirect is one level: a
controller's own decisions go to whoever controls the controller, and the
decisions it makes for the controlled seat do not. The legal list stays the
decision's seat's, so only the controlled seat's resources pay (CR 724.5a), and
concession is a session command, never a legal action (CR 724.6). A pending
"controls the next turn" effect is a `CeRecord` with duration kind
`NEXT_TURN_OF`; `turn::ended` makes the newest live one active for the seat
whose turn began, and a skipped turn never reaches it (CR 724.1b). The fact and
the widened `known` bytes (12 "Redact") land with the store change; the effect,
the turn hook and the redirect are later changes of #3497.

### Algorithms

```text
fn step<J, L, G, C>(g, d, log, env): Outcome
  if a decision is pending: return it unchanged
  loop:
    if g.game_over(): return Over
    match dispatch(g, g.control.top()):          // one handler per frame kind
      Continue        => {}                       // handler emitted events, pushed or popped
      Halt(kind)      => return Halt(kind)        // a frame kind with no handler yet
      Decide(ask)     =>
        count = legal::fill(g, ask, scratch)      // one enumeration, list kept in Scratch
        g.emit(SetDecision(ask, count))
        tag = d.gen[CONTROL]                       // the decision tag
        scratch.legal_tag = (addr(g), tag, count + 1)
        return Decision(tag)

fn apply<J, L, G, X>(g, d, log, scratch, tag, i): Result
  let dec = g.control.decision
  if tag != dec.tag: return Err(Stale)             // store unchanged
  if i >= dec.count: return Err(OutOfRange)        // store unchanged
  let a = if scratch.legal_tag == (addr(g), tag) { scratch.legal[i] }
          else { legal::nth(g, dec, i) }           // fork, import or a shared Scratch
  resume(g, dec.frame, a)                          // the posing frame records the answer
  if the pending flag is still set: emit ChoiceMade(current pc)
  step(g, d, log, scratch)
```

`apply` is all or nothing over `ChoiceMade` and the posing frame's `resume`
(D6), not over the `step` after it: a resume that fails leaves the decision
pending and the store, the decision record and the `Full` log as they were. The
guard is a savepoint under an open mark, else a mark of its own. A priority pass skips the
guard when no mark is open or the mark buffer has 128 bytes free, because its writes cannot
then fail.

A priority cast or activation (`CAST`, `ACTIVATE`; 601.2a, 602.2a) answered with
no mark open skips the guard: its `begin` opens the action's own undo mark, so
`ChoiceMade` is its only earlier write. `begin` is split into its checks
(`prepare`: no writes, every refusal that is not a capacity one) and its writes
(`open`); `prepare` runs before `ChoiceMade`, and the capacity refusals of
`open` (a mark level, frame stack room) are checked before it too, so nothing
between `ChoiceMade` and the mark can fail. Per-game options chosen at setup
(automatic payment, [05](05-cast-resolve.md)) live in 13's seat header `flags`,
written by `GameSetup`.

```text
Priority handler (CR 117)
  if passes == live:                                                       // 117.4, checked first
      if stack nonempty: passes = 0; push Resolve(top); return Continue
      else: pop Priority; Step.pc = End; return Continue                   // 500.2
  if not flags.loop_done:                                                  // 117.5
      for hook in [sba, trigger]:
          if hook pushed a frame: return Continue                          // re-run when it pops
      flags.loop_done = 1
  if game.armed: loop_check(g)                                             // 733.4
  return NeedDecision{seat: holder, answerer: controller_of(holder), kind: Priority}
resume(Priority, a):
  Pass          -> passes += 1; if not clean or recheck: loop_done = 0, recheck = 0; emit PriorityTo(next live seat)  // 117.3d, 117.5
  SpecialAction -> run routine; passes = 0                                 // 116.3
  ManaAbility   -> run it inline; passes = 0                               // 117.4, D17
  Cast/Activate -> push Cast or Activate; passes = 0 at CastCommitted      // 117.3c
```

The holder seat lives in the store header (`TURN`, written by `PriorityTo`);
the frame keeps only the counter. A pass with an empty stack costs one
dispatch, one 4-byte `FrameSet` (the counter, the live mask and the flags), one
`PriorityTo` and one enumeration of the holder's `cast_cand` entries. A pass is **clean** when
`sba_cand` is fresh and empty and no trigger is pending as the answer arrives. A clean pass
keeps `loop_done`, so the next seat gets priority without the hooks (#6618). Any other pass
clears it, and so does the first pass after a quiet `Sba` pass (the `RECHECK_SBA` flag). A seat that leaves shrinks the frame's live
mask and lowers `passes` once for each departed seat among those that passed
before the holder. The counter resets only when the action completes, so a
rolled-back cast leaves it as it was (CR 734.2).

**The quiet mark.** An `Sba` pass that performed nothing sets the `Priority`
frame's `QUIET` flag bit as it pops ([09](09-sba.md); CR 704.3). On the next
entry the SBA hook sees the mark, skips the check and leaves the mark set. If the
trigger hook is idle too, the handler clears the mark in the one flags write that
sets `loop_done`, so a quiet pass costs that write alone. The same write sets
`RECHECK_SBA`, so the next pass runs the loop again. If the trigger hook
pushes a `TriggerOrder` frame, the loop clears the mark right after the push, so
the entry after that frame pops checks state-based actions again (CR 117.5,
603.3). The SBA hook writes the flags byte to clear `loop_done` only when the
byte holds it. `departures` reads the counter, the live mask and the flags from
one borrow of the frame bytes, and the handler goes on from those values.

#### Turn and Step frames (CR 500 to 514)

- The `Turn` frame's `pc` holds the walk's position: the next base step index in
  the low byte and the last completed plan node in the high byte (a base step id,
  `0x40 | e` for inserted entry e run to its end, `0x80 | j << 4 | s` for step s
  of the inserted phase entry j in progress, or `0xFF` before any step).
- Its `taken` byte is the mask of inserted entries already taken and `phase_at`
  the phase entry in progress. An effect adds an entry after the step or phase
  that is running, so an entry runs after the next node that completes the id it
  follows, whatever older entries wait or are over: the second combat damage step
  of a combat stays in that combat (CR 510.4) when an additional combat phase
  waits. Only the second entry of a pair waits for the first, the entry just
  before it: the main phase of "a combat phase, then a main phase", or a step
  added after a step. A combat phase added in a second main phase does not wait
  for the main phase of an older pair.
  After a node completes, the entries that follow it run newest first, each
  followed by its own, and then the walk goes back up; a skipped or dropped step
  leaves the position where it was, so nothing queued after it runs (CR 500.8 to
  500.11), but the main phase added with a skipped combat phase still comes, as
  the turn's own does. A phase whose last step does not happen (a skipped draw step) is over
  all the same: what was added after the phase runs, what was queued after that
  step does not.
  The plan holds eight entries, and only those that wait, run or are waited for:
  from the fourth on, the walk first takes out what is over (`AddStep` with
  `DROP`). An entry equal to the newest one that waits is that entry once more,
  so the ninth combat added in one combat needs no ninth entry; one use of it
  becomes an entry of its own as it begins (`SPLIT`). What has no room is nine
  different entries that wait at once.
- Once the mulligans are over, `Game` reads each hand once for a card with an `On::OpeningHand` row
  (an inert trigger row, as `On::Room`). With none the turns begin at once. With one, the stage
  `pc::OPENING` asks each such seat, in turn order from the starting seat, for one of those cards or
  none, again until it takes none or has no other: the order of the picks is the order of the actions
  (CR 103.6). A card begins on the battlefield by a proposed `ZoneMove` (103.6a), or is revealed to
  every seat and its row's routine runs off the stack (103.6b); a card every seat knows already is
  not offered again. The stage keeps the seats done and the card picked in the bytes the mulligans
  used, zero again as the first turn begins.
- `TurnBegin`, `StepBegin` and every turn-based action (the untap, the draw-step
  draw, the cleanup discard, damage wearing off, the opening hands and the
  mulligan's moves) are proposed through `act` (D4), so replacements apply and
  observers see them. A frame writes its next stage before it proposes, so a batch
  that waits in a `Replace` frame resumes at the next stage and is never proposed
  twice. A dropped `TurnBegin` or `StepBegin` skips the turn or step (CR 614.10).
- A skip bit drops the seat's next turn of either kind; a queued extra turn that
  does not happen, skipped or of a seat that has left, leaves the queue by
  `DropTurn` (CR 500.11, 800.4j). Durations end through `ce::watch`, one `CeEnd`
  batch at each point: "until end of turn" in the cleanup's wear-off batch with
  the damage (CR 514.2), "until <step>" in that step's `StepBegin` batch, so before
  the step's triggers are matched (CR 500.4, 500.6), "until your
  next turn" after that seat's `TurnBegin`. A turn that a replacement dropped is
  no beginning, so it ends no duration: the end is on the path where the turn
  began, never on the no-turn path (CR 611.2, 614.10). The `Turn` frame's
  `PROPOSED` flag covers a `CeEnd` batch as well as a `TurnBegin`: a batch that
  waits in a `Replace` frame leaves the flag set, and the next run ends the rest
  and goes on. A control effect that ends there returns its permanent as the turn
  begins, before the turn's first step, so the turn start follows layer 2 once
  more (`follow::sync_as_turn_begins`) and its `ControlChange` rows clear the
  returned permanent's summoning sickness: it has been its controller's since the
  turn began (CR 611.2b, 302.6), while `TurnBegin`'s own clear ran before the
  durations ended.
- **Cast during resolution (CR 608.2g).**

![Resolve at a CAST op: optionally choose a card, push Cast, then pop on commit or roll back and continue.](img/04-cast-op-flow.svg)

The `Cast` frame sees a `Resolve` frame as its `below` and then skips the 601.3
timing test and, on `CastCommitted`, pops to that frame without `PriorityTo`
(608.2g). Flag `free` is the alternative cost "without paying its mana cost"
(118.9, 118.6a); a mana value cap (702.85a, 701.57a) is tested at stage 4 and an
over-cap spell rolls back. The cast card leaves the `CAST` op's candidate set by
the sweep; a rolled-back card is cleared from it by the op, so each card is
offered once and several go in the caster's order (608.2g).

**Choices into a set, votes and new targets.** A choice into a set, new targets
(`CHANGE_TARGETS`, CR 115.7a) and a vote for a word (CR 701.38a) use the
`Choose` frame and its one-decision-per-pick legal list (`CHOOSE | option` in
slot order, then `DONE` once `min` picks are made).

| Choice | Posed by | `ckind` | Each answer | Ends | CR |
|---|---|---|---|---|---|
| several objects | `CHOOSE_OBJS` | objects | sets bit `slot` of set register `reg - 8` in the `Resolve` frame; a picked object is not offered again | `max` picks or `DONE` | 601.2c, 608.2d |
| new targets | `CHANGE_TARGETS` | targets | for target index `picked`: keep, or a legal new target; written by `StackWord` | every index offered; only the final set is checked | 115.7a to 115.7e, 707.10c |

#### Rollback (CR 734)

The `Cast` frame opens an undo mark at 601.2a; the mark is a store record of the
mark-buffer offset and the control-stack pointer, which is the `Cast` frame's
`below` ([03](03-events-journal.md)). Rollback undoes the store writes since the
mark, then sets `top` to that pointer: the frame and everything above it go, so
frame events need no undo records under a `Cast` mark ([D6](00-decisions.md),
[D17](00-decisions.md)). Nothing below was written while the mark was open,
which `verify` checks by comparing the bytes under the marking frame at open and
close.

**Loop detection (CR 733.4, 104.4b).**

![At a priority grant, an armed fingerprint ring detects a repeated period and draws the game.](img/04-repetition-draw.svg)

`Game.forced` counts `Resolve` pops since the last answer other than a pass or
a one-option answer, and only once turns have begun (during the mulligans the
same frame holds the bottom counts in `ring[0]`, so the `Game` frame must be at
`PLAYING`); it stops counting at 16, which arms the detector, and any other
answer clears it, `ring_n` and `ring_at` in one write (a yes or no "may" is a
real choice, CR 104.4b's second sentence). Armed, each priority grant that
follows a resolution (the pass counter is 0), after rule 117.5's loop has gone
quiet, hashes the state with the masks below into a 64-bit fingerprint; when a
fingerprint equals the ones at distance `d` and `2d` back in the ring (`d` from
1 to 4, with `ring_n` above `2d`), the cycle is a mandatory loop and `GameOver`
with no winner ends the game as a draw (CR 104.4a, 104.4b, 733.4). A game
already over is not checked.

<details>
<summary>Full numbers: loop fingerprint, 8 rows</summary>

| Store bytes | In the fingerprint | Why |
|---|---|---|
| incarnation in slots and in every stored ObjRef | masked; a reference is hashed as the zone and the place it holds in that zone's order | bumps on every zone change (CR 400.7), so a bounce loop never repeats raw |
| slot timestamps, header's next timestamp | masked; `ce` records are walked with their rank among the live ones | grow every cycle; only their order matters (CR 613.7) |
| this-turn history tallies | each value clamped at the program's largest threshold for that tally plus one (`Program::tally_clamp`, built from the rows and routines that compare a tally with a constant); a tally no card compares is masked (clamp 0); one compared with anything but a constant is kept whole | a card that asks "N or more this turn" acts differently once the tally reaches N, so the cycles on both sides of N are not a repeat (CR 104.4b, 733.4); a tally past every threshold repeats, so a loop that only grows one is still found; an amount read ("equal to the number") needs no clamp, its amount changes other kept bytes |
| event batch counter | masked | churns every cycle |
| LKI records and the LKI spill pool, mark buffer, the `Game` frame's own `forced` and ring bytes | masked | follow the objects ([D17](00-decisions.md)); no mark is open at a grant; the ring is the record |
| zones in order (card, face, owner, controller, status, damage, counters and their spill chain, facts word, attachment, stack ability and cast words, targets as zone positions, choice words), seat records and facts, turn plan, seat bytes of the header, RNG state | kept | a real loop repeats them exactly; a shuffle draws new results, so no repeat |
| shields, links, delayed and trigger records, frame kinds and pcs, the combat header | kept | the rest of the rules state a cycle can change |
| seat commander bytes, commander damage, the `ce` scope and `until` words, the locked sets | kept as raw bytes | no reader decodes them without more context; a loop through an incarnation in them is not found, never a false draw |

</details>

The walk runs in place, with no allocation, at four seats about as much as
one pass over the objects, paid only while armed; unarmed, a resolve writes
`forced` at most 16 times between choices and an answer reads it once. A false
draw needs a 64-bit collision repeated at one period, which is accepted.
CR 733.6 ("[A] unless [B]") is not built: no such effect is lowered today, so
no loop can reach it; when one is, its declined [B] must count as forced (not
disarm), so the lane that lowers it adds that. A this-turn tally that changes
behaviour inside the loop is settled in the table above (#618): the clamp is a
table of 64 `u16` on the program, one `min` per hashed tally while armed, no
store bytes; a program with no tally read has the all-zero table, as masked as
before.

**Real choices this turn (CR 733.3; the arm of the fragmented-loop rule).**
The `Turn` frame's `choices` (u16, saturating) counts the answers this turn to
a decision of more than one option that is no priority pass, the predicate
`on_answer` already uses above; it is written beside that call, one `FrameSet` per
real choice (a pass, a one-option answer and every grant pay nothing), and a
new turn's frame starts it at 0, so there is no reset event. Nothing reads it
yet: a later change arms the rule at a count no normal turn reaches. Measured
with `pair --summary`'s `max_turn_choices` at `3db67ebd2` over the Commander
tables (four seats, 300 seeds a mix, four rotations): at most 48 real
choices in one turn for the baseline policies (`hbot`, `heuristic`), 100 for the
random policy, so the proposed arm of 256 holds above every turn seen.

**Ending the turn (CR 725.1).**

![EndTurn clears pending triggers, exiles stack objects, runs SBAs, pops frames and checks for another cleanup.](img/04-cleanup-flow.svg)

Pending triggers are dropped (725.1a), every stack object moves by `ZoneMove`
cause Exile (725.1b), SBAs run with no priority (725.1c), and creatures leave
combat by `RemoveFromCombat` (725.1d). The `Resolve` that ran `EndTurn`
finishes first with its header flag set to unwinding. A cleanup with triggers
or SBAs gives priority and repeats (514.3a, 725.1f). `EndCombat` (725.2) is
the same with the end of combat as the target; outside combat it does nothing
(725.2g).

### Read-sets and write-sets

<details>
<summary>Full numbers: read-sets and write-sets, 8 rows</summary>

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| `Priority` frame | `CONTROL`, `SEAT_STATUS`, `STACK`, `TURN` | `CONTROL`, `TURN` (through `PriorityTo`) |
| `Step` frame begin and end | `TURN`, `TURN_PLAN`, `CE` (durations) | `CE` (through `CeEnd`, 500.4, 500.5), `POOL` (through `EmptyPool`, 500.5), `TURN` |
| untap step | `CONTROLLER`, `TAPPED`, `PHASING`, untap restrictions in `chars` | `TAPPED`, `PHASING`, `DESIGNATION` (day and night, 502.2) |
| draw step | `ZONE` of the library | through `Draw` |
| cleanup | hand size in `chars`, `DAMAGE` | `ZONE` (discard), `DAMAGE`, `CE` |
| `legal` (gx-core, not a view) | `cast_cand`, `mana_potential`, `CONTROL`, `TURN` | the `Scratch` legal list |
| `Sba` frame | `sba_cand` | through the SBA events ([09](09-sba.md)) |
| loop check | the whole store, masked | `CONTROL` (the `Game` ring) |

</details>

### Incremental behaviour

Frame events write only `CONTROL`. The views that read `CONTROL` are exactly
one: `seat_view`, which shows the decision and a spell in progress. `cast_cand`
reads timing from `TURN` and `STACK`, never `CONTROL`, so a pass dirties
`CONTROL` and `TURN`: `cast_cand` refreshes only the timing column of the old
and new holders, and no `chars`, `ce` or index entry moves.

### Cost and allocation

<details>
<summary>Full numbers: cost and allocation, 7 rows</summary>

| Path | Work | Allocation |
|---|---|---|
| a pass, empty stack | 1 dispatch, 1 `FrameSet`, 1 `PriorityTo`, 1 enumeration into `Scratch` | none |
| `apply`, tag hit | 1 compare, 1 load | none |
| `apply`, tag miss | `nth`: one enumeration up to `i` | none |
| step change | `StepEnd`, expiry of `ce` durations by duration kind, `StepBegin`, trigger probe for "at the beginning of" | none |
| cast rollback | undo of the events since the mark, one store to `top` | none (mark buffer fixed, [03](03-events-journal.md)) |
| loop check, armed only | one masked hash of the store, about 15,000 instructions | none (`Scratch`) |
| `apply_run` (shortcut) | the actions in the run, each checked | none in core; the run is borrowed |

</details>

### Invariants and verify

- The bottom frame is always `Game`; exactly one `Turn` frame exists while a turn is in progress.
- Every frame's `size` is a multiple of 8 and `below` names the previous header; walking `below` from `top` visits `depth` frames.
- A decision exists exactly when `step()` returned `Decision`; its `frame` is the offset of a frame that poses decisions.
- While an undo mark is open, the bytes below the marking frame do not change, except set-tail words of a `Resolve` frame written by the sweep, each saved by an `UndoRec` ([02](02-ir-program-filters.md#set-registers)).
- A `Resolve` frame's set tail has k = the routine's set count, and `collect` is none whenever no op is running.
- No event is emitted between `StepEnd` and the next `StepBegin` (CR 500.12).
- `verify` re-enumerates `legal` at every `apply` and compares with the `Scratch` list.
- Importing an L1 blob at a decision and calling `apply(i)` gives the same events as the original game did.

### Failure modes

<details>
<summary>Full numbers: failure modes, 8 rows</summary>

| Case | CR | Handling |
|---|---|---|
| A seat leaves while holding priority | 800.4 | `SeatLeaves` lowers the live count; priority moves to the next live seat; passes are kept |
| A mandatory loop | 104.4b, 733.4 | masked fingerprint repeats at one period twice: `GameOver`, draw |
| A cast fails after a mana ability moved, shuffled or revealed library cards | 734.1 | that mana ability is not reversible, nor is every earlier one when a kept one paid mana: rollback re-emits the keep records; a hand or exile reveal, a tap, life paid and a sacrifice to the graveyard are reversible and undone. The ruling and its four classes are in [05, Rollback](05-cast-resolve.md); no engine path records a keep yet, so today all are undone |
| Frame bytes over capacity, a large staged batch at a replacement choice included | none | capacity stall, counted as a declared limit |
| Undo mark buffer overflows | 734 | capacity stall ([D6](00-decisions.md)), never a fork |
| A view's pool runs out (`DeriveError::Capacity`), or a transition's staged rows or the replacement staging are full (`ReplError::Staging`) | none | capacity stall (`Capacity::View`, `Capacity::Staging`), counted in `env.stalls` like every other: one mapping, `control::derive_error` and `control::act_error`, for every frame ([D6, D9](00-decisions.md)); each stall names its buffer (`Capacity::name`, a `View` stall its view), and `pair` counts them by that name |
| An effect ends the turn during cleanup | 725.1d | a new cleanup step: the cursor stays at Cleanup and `Step.repeat` rises |
| A resolving op asks for the same cast again and again with no decision between (its cast refused each time) | 608.2g | the `Resolve` frame refuses the request past `CAST_REPEAT_LIMIT` in a row with `ExecError::CastRepeat`: the step fails with `StepError::Exec(pc)`, never spins ([05](05-cast-resolve.md), "Cast during resolution") |
| A routine asks the same question again and again, nobody answers it (its chooser left) and nothing changes | 800.4a, 101.3 | from the 64th `Choose` frame that ends unasked in one `step`, the control stack's bytes and whether any other facet was written since are compared (`gx-core::control::again`); a board that changed or a decision that was posed starts the count anew; the same state more than 64 times is `StepError::SameQuestion`, never a hang |

</details>

## Worked example: a cast across a decision

A rules engine spends most of its life waiting for a player. When it asks
"which target?" halfway through a cast, something must remember where the cast
was. Forge and XMage keep that on the host call stack, which cannot be forked,
saved or shipped to another process; gorge keeps it in `Engine` fields outside
the saved state. A frame is bytes: a fork is a `memcpy`, a blob carries it, and
undo truncates it.

![A decision pushes Cast and Choose frames, hands the seat a legal list, then pops Choose and resumes Cast at its pc.](img/04-decision.svg)

The seat applies; `control` pushes `Cast`, then `Choose`, builds the legal list
in `Scratch` and answers with a decision. On the next `apply` the chosen index
reads the list, `Choose` pops and `Cast` resumes at its pc.

<details>
<summary>Full numbers: what must survive a decision, 6 rows</summary>

| What must survive a decision | Where it lives |
|---|---|
| which procedure, and where in it | frame kind and pc |
| a routine's registers | the `Resolve` frame, 8 registers |
| a staged event batch waiting on a replacement choice | the `Replace` frame, 16 B per event |
| an SBA action list waiting on the legend rule | the `Sba` frame's bitsets |
| the open undo mark | the store's mark buffer |
| the legal list | nowhere: `Scratch` is rebuilt, the tag detects a miss |

</details>

Nothing in `Scratch` survives a decision ([D2](00-decisions.md)); everything
that must is store bytes, so the control stack's capacity is fixed at build (see
[Data](#data)).

## How the reference engines do it

gorge's statuses for this topic's turn and priority groups (`refs.py --stats`):

<details>
<summary>Full numbers: how the reference engines do it, 10 rows</summary>

| Group | ids | gorge follows |
|---|---:|---:|
| 116 | 16 | 8 |
| 117 | 21 | 19 |
| 500 | 16 | 12 |
| 502 | 6 | 4 |
| 503 | 4 | 2 |
| 505 | 11 | 7 |
| 514 | 5 | 4 |
| 725 | 16 | 12 |
| 733 | 13 | 0 |
| 734 | 3 | 1 |

</details>

![Gaussian resumes from saved state; Forge and XMage block a game thread; gorge reads engine fields and submits.](img/04-other-engines.svg)

gorge keeps the pending decision, pending triggers and resume hooks in
`Engine` fields beside `state.Game`, so the saved state alone cannot resume.

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|
| gorge | [`Engine.Advance`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/engine.go#L191), [`Submit`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/engine.go#L202), [`step`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/turn.go#L740), [`priorityRound`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/turn.go#L840) | `Advance` loops `step()` until `e.pending` is set; `Submit` validates the intent against the pending decision, then runs a chain of resume hooks (mana after cost, turn-up after cost, opening) | turn and priority: correct (19 of 21 ids of 117 follow); resume mid-cast from saved state: partial | The pending decision, pending triggers (cleared for CR 725.1a in [`emit`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/emit.go#L44)) and resume hooks live on `Engine`, not `state.Game`. A saved `state.Game` alone cannot resume a half-cast spell; a log can, by replaying every intent. |
| Forge | [`PhaseHandler.mainLoopStep`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/phase/PhaseHandler.java#L1039), [pass check](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/phase/PhaseHandler.java#L1129), [`endTurnByEffect`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/phase/PhaseHandler.java#L1238) | `mainGameLoop` calls `mainLoopStep`, which asks the priority player's controller `chooseSpellAbilityToPlay` and waits; `pFirstPriority` marks who started the pass round and is reset when anyone acts | all pass in succession: correct; resume mid-cast: absent; ending the turn: partial | The pass round ends when the next player would be `pFirstPriority`, which is CR 117.4. Decisions are blocking calls, so a cast in progress exists only on the Java stack. `endTurnByEffect` clears extra phases and jumps to cleanup; exiling the stack and dropping waiting triggers are done elsewhere, not read here. |
| XMage | [`GameImpl.playPriority`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L1719), [`Turn.play`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/turn/Turn.java#L84), [`Turn.endTurn`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/turn/Turn.java#L321) | `playPriority` loops players, calls `player.priority(game)`, and resolves when `allPassed()`; a `resuming` flag re-enters at a priority boundary; a bookmark taken at priority start rolls back on error | all pass in succession: correct; resume mid-cast: absent; ending the turn: partial | `resetPassed` runs after each resolution, so passes are counted from the last action. Re-entry exists only at the priority loop; a choice inside a cast waits inside the player call. `endTurn` exiles the stack and removes creatures from combat in order with CR 725.1b and 725.1d. |
| phase.rs | [`WaitingFor`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/game_state.rs#L17201), [`pending_cast`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/game_state.rs#L26582), [`handle_priority_pass`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/priority.rs#L43), [`advance_phase`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/turns.rs#L234) | `GameState` holds a `WaitingFor` enum (about 70 variants) and a boxed `pending_cast`; `apply` matches the action against it | resume mid-cast: correct; all pass in succession: not established | The state serialises with the cast in progress and its waiting decision, so a saved game resumes mid-cast. The phase transition can pause for a choice and store its progress (`pending_phase_transition_progress`). Each new decision kind is a new enum variant with its own payload, which is the growth gaussian's fixed frame avoids. |

## What we take and what we avoid

- Take phase.rs's decision stored in the state, but as a byte stack of frames rather than a growing enum and boxed side records.
- Take Forge's "first passer" round and XMage's reset-on-action as one counter.
- Take gorge's strict validation: an action not offered is refused before it does anything.
- Avoid decisions as blocking calls (Forge, XMage) and continuation state outside the saved state (gorge).

## Scenarios

<details>
<summary>Full numbers: scenarios, 14 rows</summary>

| Scenario | Proves |
|---|---|
| Four seats pass with a spell on the stack: it resolves; active player gets priority | 117.4, 117.3b |
| A seat casts in response after two passes: the counter resets; all four must pass again | 117.4, 117.3c |
| A seat taps a land for mana with priority after two passes: the counter resets | 117.4, D17 |
| Play a land, then the same seat still holds priority | 116.2a, 116.3 |
| Export an L1 blob while choosing targets for a spell, import it, apply the same choice: same events | resume mid-cast |
| Cast, cannot pay: rollback; the stack bytes equal those before the cast, passes included | 734.1, 734.2 |
| Time Stop with a trigger waiting: the trigger is gone, stack exiled, cleanup with priority if a trigger fires | 725.1a to 725.1f, 514.3a |
| An extra turn and an extra combat added in one turn: the plan runs them in order | 500.7, 500.8 |
| Two mandatory triggers bounce two creatures forever: draw, though incarnations and timestamps grew | 733.4, 104.4b |
| An SBA pass with a legend-rule choice fits under capacity at four and eight seats | frame table |
| Fork at a replacement choice inside a Wrath batch: both branches finish the batch from the `Replace` frame | D2, D7 |
| Planned: a cascade casts a spell from the `Resolve` frame; no seat gets priority before the resolution ends; the rest of the exiled set goes to the bottom | 608.2g, 702.85a |
| Planned: `Resolve` frames with k = 0 and k = 6 round-trip push and pop at four and eight seats | frame table |

</details>
