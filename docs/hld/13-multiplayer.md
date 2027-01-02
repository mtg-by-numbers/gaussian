# Multiplayer and Commander

Commander in four-seat pods is the headline format, and the store is sized for up to eight seats. A player leaving the game is one procedure in `control::leave` that runs CR 800.4a's steps as one batch, or as a few batches in a fixed order when a late departure does not fit one. A loss found by a state-based action is two batches: `SeatLeaves` in the SBA batch, then the departure batch (split further when it does not fit).

Commander in four-seat pods is the headline format, and the store is sized for
it: a const seat count `N` of 2, 4 or 8, one layout each ([D30](00-decisions.md)), one `left` bit per seat, APNAP as a rotate
over a u8 seat mask, one pass counter in the `Priority` frame
([04](04-control-stack.md)), and Commander bookkeeping in a 12-byte part of each
seat record plus an `N x 2N` commander damage matrix.

The commander marker is a physical field of the slot ([D20](00-decisions.md)):
it belongs to the card, so `ZoneMove` keeps it and `Shuffle` permutes it with
the card.

A player leaving the game (CR 800.4) is one procedure (`control::leave`, re-exported
by `control::game`) that runs CR 800.4a's steps in order as one event batch
when the rows fit, else as a short run of batches in that same order (Split
departure below) ([03](03-events-journal.md));
every later 800.4 rule is a `check` at the place it bites.

Range of influence and team variants are deferred ([D23](00-decisions.md)): the
seat record already reserves a team field for Two-Headed Giant
([D24](00-decisions.md)), and [15](15-everything-in.md) holds the landing plan.

## Rules designed here

<details>
<summary>Full numbers: rules designed here, 6 rows</summary>

| CR | What this topic designs | Rule doc |
|---|---|---|
| 800.1 to 800.7 | seat count, seating, leaving the game, multiplayer mulligan and first draw | [800 multiplayer general](../rules/800-multiplayer.md) |
| 801 to 805 | range of influence, attack options, deploy, shared team turns: 802 designed, the rest deferred (D23) | [801 to 805, not implemented](../rules/800-905-not-implemented.md) |
| 806 to 811 | Free-for-All designed; Grand Melee and team variants deferred (D23), Two-Headed Giant's team field reserved (D24) | [806 to 811, not implemented](../rules/800-905-not-implemented.md) |
| 903 | Commander: designation, colour identity, deck rules, command zone, tax, return, commander damage, Brawl | [903 Commander](../rules/903-commander.md) |
| 101.4, 603.3b | APNAP at more than two seats | [100-105-general.md](../rules/100-105-general.md), [603-triggered-abilities.md](../rules/603-triggered-abilities.md) |
| 408.3, 704.6c | command zone start, commander damage loss | [400-408-zones.md](../rules/400-408-zones.md), [703-704-turn-and-state-based-actions.md](../rules/703-704-turn-and-state-based-actions.md) |

</details>

## HLD

### Context

![Which crates and records carry the multiplayer rules](img/13-multi-context.svg)

The format table fixes starting life, deck size, the commander damage
threshold and the mulligan and first-draw rules; [15](15-everything-in.md#card-coverage-by-format)
holds the built table with each value's CR id. The header holds the left
mask and turn order; the pass counter is the `Priority` frame's (04); `sba` reads the damage matrix for
CR 704.6c and offers the 903.9a return.

### Flow

![The SeatLeaves batch: cease, end control effects, leave, drop triggers, game over test](img/13-multi-leave-flow.svg)

A controller that leaves ends the player-control effects it holds (CR 800.4a): the pending `NEXT_TURN_OF` records through the grantee sweep, and `leave::designations` clears the seat fact `ctl_by` of every seat it controls, so the withdrawn decision is posed again to the seat it belongs to (#3497; the clear lands with the turn hook).

Every departure is `SeatLeaves` first, then the steps (#423): a concession,
the lose-the-game op and a loss the `Sba` pass finds put only the leavers'
`SeatLeaves` (a concession and the op also `TailOwed` 1) in their batch, and
the departure follows in the next batch for the seats whose left flag is
then set. A `SeatLeaves` a replacement drops (a "can't lose" entry on a
loss) therefore ceases nothing: the seat plays on, and the next batch only
clears the tail-owed bit. The CR 800.4a steps run in rule order inside one
event batch when the rows fit (a split departure is the exception, below),
so triggers and state-based actions see the departure once. The session defers
a departure that waits on another seat's open cast, and flushes the lowest
pending seat whose own departure is unblocked; a bit clears only when the seat
left or was already gone, so a concession is never dropped behind a lower
seat that still waits (CR 104.3a). Each leaving seat gets its own `SeatLeaves` row
in ascending seat order (`b = 1 << seat`), carrying `cause` `0` (`LOSE`, game
loss: replaceable by "can't lose" entries under `qual::LOST`) or `1` (`CONCEDE`,
CR 104.3a: cannot be prevented); the fold still accepts a multi-seat mask from
older logs. The same batch also ends the leavers' delayed
records (`DelayedEnd`) and the prevention shields whose recipient is a
leaver or a leaver's object (`ShieldEnd`; a shield a leaver only made lasts).
Cease and Leave are
`ZoneMove` causes ([03](03-events-journal.md)): owned objects cease to exist,
and objects the leavers control but do not own are exiled. Leaves-the-battlefield
triggers of objects the leavers do not own still fire; pending triggers the
leavers control are dropped (800.4d). The game ends when one seat or none
remains (104.2a, 104.4a).

### Decisions

<details>
<summary>Chosen, alternatives and why: 16 rows</summary>

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Seat count | const generic `N`, one layout per `N` used: 4 seats (S = 640) and 8 (S = 1,280) built (`crates/gx-state/src/store.rs`), 2 seats (320 slots) built behind the feature `two-seat`, which is off by default ([D30](00-decisions.md)); `gx-server` sessions seat four, or two under the two-seat build | runtime `Vec` of seats; a Cargo feature that sets `N` | store stays `Copy` and fixed; 4-seat Commander is the headline (CR 903.2); a feature would unify across the build, so the four- and eight-seat layouts could not build beside a two-seat one |
| Seat order | turn order = seat order fixed at game start; seating chosen by the table (CR 800.5, 806.3) | engine shuffles seats | seating is outside the game's rules; a random seating is a random result carried by the replay |
| Departed seat | seat record kept with the `left` bit; it is the player's LKI (CR 800.4i) | delete the seat | 800.4i reads the last information about a departed player; seat indexes stay stable for the blob |
| Leaving | one `Leave` procedure in `control::leave`, CR 800.4a steps in order, simultaneous leavers in one mask | per-player sequential removal | phase.rs departs simultaneous leavers together ([`eliminate_players`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/elimination.rs#L199)); sequential removal lets one leaver's exile trigger see another's objects |
| APNAP | `apnap(start) = seats from start in turn order, minus the left mask`, a rotate and mask, no list | a sorted list per call | 101.4, 603.3b and 802.4 call it every turn; it costs a few instructions |
| Attack target | per attacker: a player, a planeswalker or a battle (CR 802.3), stored as a CIx-free u16 (seat or ObjRef slot) | one defending player per combat | Commander uses attack multiple players (CR 903.2, 806.2b) |
| Commander marker | a 2-bit physical `cmdr` field in the slot (none, commander 0, commander 1), set at setup from the seat's `cmd_card[2]`; physical like card and owner, so `ZoneMove` keeps it and `Shuffle` permutes it with card, face, owner and origin as one unit ([D20](00-decisions.md)); a token or a copy never has it | a transient status bit; an ObjRef; a test of (owner, card id) | status bits reset on a zone move and an ObjRef changes on every zone change (CR 400.7); 903.3d asks about the physical card in any zone; a field travels with the card even where card ids repeat (non-singleton casual variants), which a card-id test does not |
| Pass counter | one counter in the `Priority` frame ([04](04-control-stack.md)), not the store header | a header byte; a pass mask | the counter lives as long as the priority round it counts; D7 |
| Two-Headed Giant | deferred (D23); the seat record reserves a `team` byte (01, D24) that defaults to the seat itself, so every team query works before teams exist (15) | team records added later | a shared life total, shared turns and team priority (CR 810) land on the reserved field without changing any record format |
| Commander damage | matrix `cmd_damage[victim][commander index]`, u8, `N x 2N` cells, written by `DamageDealt` | a watcher log | 704.6c reads one cell; 32 bytes at four seats, 128 at eight |
| Commander tax | `cmd_casts[2]` per seat, counted by `CastCommitted` when the spell was cast from the command zone; cost adds 2 generic per cast (CR 903.8) | count from the event log | the cost total must not read history |
| 903.9a return | an owner's `Choose` in the `Sba` frame (704.6d in its choose list), offered for each commander put into graveyard or exile since the last check; the edge is a pending-return bit per commander in the seat's `cmdr_flags`, set by the `ZoneMove` fold of a `cmdr`-marked slot into a graveyard or exile and cleared when the offer is answered (the `Undesignate` in the batch that moves the accepted returns, so a declined return is not offered again), or dropped when the slot leaves a graveyard or exile, a departure's `Cease` included; posing the choice does not clear it ([09](09-sba.md)) | a replacement effect; a pure zone test | the rule is a state-based choice, not a replacement, so dies triggers see the commander die (CR 903.9a); a pure zone test would re-offer a declined return at every check and could not pass `verify` |
| 903.9b return | a rules replacement in `repl_index`, one entry per commander outside the command zone: `ZoneMove` classes to a hand or a library, affected `SELF`, routine `REDIRECT` to the command zone, flags `OPTIONAL` and `RULES`; the decider applies or declines it in the `Replace` frame, and `act`'s fast path tests the move's class against the index's class mask, so other moves stay unstaged. A draw is a `Draw` row and no `ZoneMove` (121.1): while the commander is in its owner's library a second entry, of kind `Draw`, hears the draw that would take it (phase 1 names the card in the row), and applying it turns the row into the move to the command zone, so that card is not drawn | special case in zone moves | it is a replacement effect and must order with others (CR 616) |
| Format numbers | `gx-prog::format` table: starting life, deck size, singleton, commander damage threshold, first mulligan free, starting player draws | constants in code | Commander, Brawl and plain multiplayer differ only in these numbers (CR 903.7, 903.12d, 903.12f, 903.12h, 800.6, 800.7) |
| Range of influence | deferred (D23) | a seat mask per seat | 801.10 changes every effect, 801.14 and 801.15 make a win or draw partial; no supported format uses it (806.2a) |
| Other team variants | deferred (D23), on the same `team` field | team records | landing plans in [15](15-everything-in.md) |

</details>

### Two-seat build

**Planned** ([D30](00-decisions.md)). The two-seat layout `n2` (N = 2, 320 slots) is
the game's seat count, not a ceiling over it: the store's `SEATS` const is 2 and
exact, so a loop to the game's seats has a const bound, and the two-seat build
points the play layout at it. A two-seat game on `n4` stays legal and plays the
same game; the layout changes what a fork copies and what a loop walks, never a
rule.

What folds at two seats, as a const test of `G::SEATS` and only where the duel
rows measure it:

- APNAP is the active player, then the one other seat (CR 101.4, 603.3b).
- The pass round ends at two passes (CR 117.4).
- One defending player a combat, so the attack-target walk and the block
  declaration each cover one seat (CR 506.2, 509.1a).
- A seat leaving ends the game: the other seat wins (CR 104.2a), so the
  departure procedure of CR 800.4a never needs a later batch.
- The format rows' two-player columns: the starting player skips the first draw
  (CR 103.8a) and the free multiplayer mulligan is not offered.

What stays: the command zone, the commander tax, commander damage and the
monarch and initiative designations, which two-seat Commander variants play
(CR 903). Range of influence and teams are deferred as at any seat count
([D23](00-decisions.md)).

## LLD

### Data

![Seat fields of the store header, 8 bytes](img/13-seat-header.svg)

![Commander part of a seat record, 12 bytes](img/13-seat-cmdr.svg)

The commander damage matrix is `cmd_damage[victim][2 x owner + index]`, one
u8 per cell: `N x 2N` bytes, 32 at four seats and 128 at eight. Life,
`SEAT_COUNTERS` and the mana pool are the rest of the seat record; [01](01-store-identity-zones.md)
places these fields and holds the totals. Attack targets are not here: each
attacker's target (a player, a planeswalker or a battle, CR 802.3) lives in
the combatant table of [10](10-combat.md).

### Algorithms

**APNAP** (CR 101.4), 6 instructions:

```text
apnap(start, left, N) -> u8 iterator:
  order = rotate_right(all_seats(N), start) & !left
  yield seats of order from bit 0 upwards
```

**Leave** (CR 800.4a), O(objects owned or controlled by leavers):

```text
leave(mask):
  if another seat pays in a resolution: leave beside it  # #7892, no mark but that one is open
  if another seat's cast, activation or combat payment is open:  # #433
      return false                               # nothing written; asked again once it closed
  if a leaver's own is open: rollback to its mark   # 601.2, 602.2
  batch_open()                                   # SeatLeaves alone (#423)
  emit SeatLeaves{1 << s, cause} per s in mask, ascending # SEAT_STATUS (0 lose, 1 concede)
  emit TailOwed{1} if the bit is clear           # SEAT_STATUS
  batch_close()                                  # a dropped SeatLeaves: the seat stays
  mask = seats whose left flag is set
  loop over batches until none is owed:          # the rest runs at once
    if at most one seat remains:                 # the game ends (#468)
        emit TailOwed{0} if the bit is set; emit GameOver; stop   # nothing ceases
    batch_open()
    first batch only:
      for s in shields tied to mask:             # read before any object ceases (#427)
        emit ShieldEnd{s}                        # SHIELDS (615.1)
    for o in objects where owner in mask, outside the owner's library, hand, graveyard, but the resolving spell:  # 608.2m
        emit ZoneMove{o, cause Cease}            # MOVE: slot freed, incarnation bump
    then = (a CeEnd or such a cease is staged) and a leaver controls another's object
    for o in the leavers' own library, hand, graveyard cards, as many as fit:
        emit ZoneMove{o, cause Cease}
    if then:                                     # 800.4a "then": chars read again
        for e in ce where e grants control to a seat in mask:
            emit CeEnd{e}                        # CE
        emit TailOwed{1} if the bit is clear     # SEAT_STATUS
        batch_close(); continue                  # the second batch re-reads layer 2
    if the rest does not fit:
        emit TailOwed{1} if the bit is clear; batch_close(); continue
    for e in ce where e grants control to a seat in mask:
        emit CeEnd{e}                            # CE
    for o in objects where layer-2 controller in mask, owner outside mask, but the resolving spell:
        emit ZoneMove{o, Exile, cause Leave}     # MOVE (a token or copy on the stack: cause Cease)
    for a in abilities on the stack where controller in mask, but the one resolving:  # 608.2m (05 "Splice")
        emit PopStack{a, cause Cease}            # STACK, LKI: releases its LKI rows (D17)
    for p in pending where controller in mask:
        emit TriggerPut{p, cause drop}           # PENDING (800.4d)
    for d in delayed where controller in mask:
        emit DelayedEnd{d}                       # DELAYED, LKI
    if no other seat's tail is still owed and the bit is set: emit TailOwed{0}
    batch_close()
  if a decision is pending:
      emit ChoiceMade{code WITHDRAWN}            # CONTROL: the frame runs again
      retire the cached legal list
```

The objects and abilities of the controlled step are walked in slot order, so
their `ZoneMove` and `PopStack` rows interleave. A batch that does not fit
(S/2 rows, one kept for `GameOver`) leaves its rest to the next batch the same
way, with no control ends in it unless the "then" is owed.

`leave` does not touch the turn: a departed active player's turn going on
without them (800.4j) is handled by the turn and step code, not by this
procedure.

A departed seat's "until your next turn" `ce` records and shield rows last
until that turn would have begun (800.4m): they do not end at the departure.
Where the `Game` frame's next turn choice passes over the departed seat (its
queued extra turn at the head of the queue, or its place in the normal order),
`leave::end_skipped_turns`, called at the `PLAYING` stage before the turn is
pushed, ends them through `step::end_turn_start` as a turn that begins would.
A game nobody has left pays one mask compare per turn choice.

A concession can come while a decision is pending (CR 104.3a). After a
departure every pending decision is withdrawn, whoever answers it (`ChoiceMade` with code
`WITHDRAWN`, `u32::MAX`, no action of any legal list) and its posing frame
runs again, reading who is still in the game. No frame takes a default
answer for the left seat: each re-reads the store, where the departure has
already removed what the seat owned or controlled (800.4a, 800.4d). A cast or
an activation is the one exception (#433): the leaver's own open cast,
activation or attack or block payment is rolled back to its mark before
the departure batch, so no later rollback can undo the departure, and the
card then ceases from the zone it came from (`control::leave::abandon_casts`).
Another seat's open one is not touched: it goes on, and the departure
waits until its mark closes (`leave` writes nothing and returns false;
`control::leave::blocked` tells a waiting concession from one with nothing
to do, and the host asks again). The reason is the undo mark: it keeps the
prior bytes of everything written since it opened, so a departure written
inside a bystander's open mark would be undone by that cast's own later
rollback (a cancelled or illegal cast, CR 601.2, 734.1). A target that
ceased with the leaver is caught when the spell resolves (608.2b). A
frame whose posed decision only a leaver answers counts as the leaver's:
the departure cannot wait on it, and the cast goes back. Where the leaver
was only to choose a mode or a target of another player's spell or ability
and a further player is left for its controller to name (CR 800.4g, #7870),
it does not go back: the departure is written inside the open mark, the
frame runs again and asks for another name, and the leaver's objects are no
candidates any more. Before that question what the leaver had taken is its
player's again and what was exiled until the leaver's permanent left is back
(CR 800.4a, 610.3; `leave::give_back`). The exiled cards are back at once
after every departure that is whole, whatever is asked next, but at a choice
of a state-based check, which goes on first. A target already chosen that the
departure made illegal does not take the cast back: it is seen as the spell
resolves (608.2b). What triggered on the departure triggers again when the
cast goes back after all (`leave::back_to`). The `SeatLeaves` is also written as a keep record of
that mark ([03](03-events-journal.md) "Keep records"), so a cast taken back
later brings the departure back with it and `rollback::to_mark` owes its rest again; a caller's
undo mark above rolls it back exactly. A spell or an ability's source the
leaver owns leaves with them, so there the cast goes back as before, and so
it does when the undo log has no room for the departure. So it does too when the leaver was asked for
the colour of a card returned to pay a cost, though another opponent could be named.

A payment that another player makes in a resolution holds nobody (CR 104.3a, 118.12, #7892): it is not a cast or an
activation, and what follows in the resolution must find the leaver gone. The departure is written inside the
payment's mark (`leave::during_payment`), the payer is asked again where they were, and a payment taken back brings
the departure back as above. Only the payer's own departure takes the payment back. It waits as before while a mana
ability with a mark of its own is open inside the payment, and when the undo log has no room for it.
What the leaver takes along is off the payer's open pick list (`activate::costs::several::departed`; CR 118.3): a
pick moves nothing before the last one, so a pick made of something else stands. When a picked object left, the picks
of that part start over, and when too few are left, or a list by total power was open, the cost stage asks for the
part from the start or finds that it can't be paid, and then the payment is not made.
Limit: a payer who chose one of two ways to pay is not offered the other when the chosen one has become impossible.

The server's session holds a waiting
concession (accepted, nothing written or recorded, the seat still seated)
and applies it after the first settled answer at which no other seat's
mark is open, each pending seat in seat order; the recorded leave names
that answer index, so a replay applies it where it took effect. When a
leaver's own rollback closes the open cast mark that had held other seats'
concessions, the session applies those at once, before it commits the leave
(CR 104.3a), rather than waiting for the next answer. A pending
concession is not durable across a server restart before it is applied. A mana ability with no cost part past mana
and `{T}` pays under no mark (CR 605.3b), so it cannot be rolled back: once
the departure and the withdrawal ran, such an `Activate` frame of a left
seat on top of the stack is popped, and one that waits under another
seat's open choice, or under the departure's own batch, stops when it next
runs: the `Activate` frame's handler pops an unmarked mana ability whose
seat has left (one live-mask test per step of a mana ability). Its effect
never runs further for a seat that left (800.4a).

A permanent a leaver controls by a control effect that ends with it goes
back (800.4a's "then", 613.1b): when the departure ends a control effect or
ceases a leaver's object while a leaver controls another's object, the
first batch stops after the `CeEnd` rows, and the next batch reads the
layer-2 controller again and exiles only what a leaver still controls. A
concession and the `Sba` pass propose that next batch as soon as the first
finishes, whatever the leaver owns, so a leaver with an empty library, hand
and graveyard gives the permanent back too. The lose-the-game op splits the
same way: the op's batch holds the departure's first batch
(`control::leave::stage_first`), and the rest follows once the op's batch is
done (CR 104.3, #584). Every path marks the owed rest with the seat header's
tail-owed bit (Split departure, below).

<details>
<summary>Full numbers: what a withdrawn decision does, per kind (8 rows)</summary>

| Decision (posing frame) | Answerer left | Rule |
|---|---|---|
| priority (`Priority`) | withdrawn; the departure step updates `live`, the pass counter and clears the loop-done flag in one `FrameSet`, so 117.5's loop runs before the next live seat gets priority | 104.3a, 117.5 |
| a cast's or activation's choice (`Cast`, `Activate`) | any seat's frame is rolled back to its mark first; the frame beneath (`Priority` or `Resolve`) runs again with no decision pending | 601.2, 602.2, 800.4a |
| a choice of a `Choose` frame | withdrawn; the frame skips the left seat (its APNAP turn passes), delivering the picks of the seats still in. A left seat's picks in an each-player round are forgotten before it leaves, and an object that left with it is taken out of the picks before they go into a set register, and is owed again by a player still choosing (`choose/delivery.rs`); a permanent chosen to be sacrificed or tapped as an offer that another player controls after the departure is taken out too (CR 701.21a, 118.3, 118.12, `leave/lent.rs`); a scry or surveil of a left seat ends (`exec/library/scry.rs`) | 101.3, 101.4, 800.4a |
| the legend or commander choice (`Sba`) | withdrawn; the pass re-finds its choices, without the left seat's objects, and its propose stage skips every candidate slot that ceased (or that the departure exiled from the battlefield) since the gather | 704.5j, 903.9a |
| which replacement applies (`Replace`) | withdrawn; the top frame is rebuilt (`control::replace::rebuild`). A row drops when it cannot happen any more: its affected object ceased, its affected seat left (a left active seat's `TurnBegin` or `StepBegin` stays, 800.4j), or an operand that resolved before the departure no longer does. A dropped `DamageDealt` row the frame had passed takes the rows staged from it (marked damage, counters, the life lost, the lifelink gain). An `Attach` stays while its host is live and the move before it stays (608.3c). A row whose operand had left before the departure (last-known information) stays. Every kept row's applied set moves to the new entry numbers by keys read before the departure: what the entry is (source, shield, routine, kind, qualifier, class and flags) and its place among the source's equal entries, so a change in the source's own entries moves no key (614.5, 903.9b), and phase 1 runs again from the cursor with the decider found again | 120.3, 608.3c, 614.5, 616.1, 702.15b, 800.4a, 800.4h, 800.4j |
| trigger order, a trigger's target (`TriggerOrder`) | withdrawn; the left seat's rows are dropped, and a target stage goes back to ordering (its ability ceased) | 603.3b, 800.4d |
| declare attackers or blockers | withdrawn; nothing of the left seat's is left to declare, so the frame moves on | 508.1, 509.1, 800.4a |
| keep or mulligan (`Game`) | withdrawn; the next live seat decides | 103.5, 800.4a |

</details>

Cost: on a departure only, one decision read and at most one `ChoiceMade`;
the cast rollback check reads the open-mark byte and walks the control stack
only while a mark is open; when a `Replace` choice is open, one operand read
per row and one index read of its applied entries before the batch, then one
operand read per row and one key match after: a row is dropped only for what
the departure took (an operand live before it and gone after, or an affected
object or seat it removed), never for what had already left. The `Replace`
frame's pose pays one live-mask test. A departure in which a leaver controls
another's object pays one more slot pass and, when a control effect ends,
one more batch. Every step of the control stack reads one header byte, the
tail-owed bit; nothing more while no departure is owed.

**Split departure** (CR 800.4a; decided by the lead for the late
four-seat game). When one batch's staged rows (S/2, 320 at four seats) cannot
hold a departure (a leaver's 100-card deck and its tokens: about 400 rows),
it is split across batches in the same fixed order:

- `SeatLeaves` is a batch of its own before the departure (#423, above).
- The first batch holds the `ShieldEnd` of every shield
  tied to a leaver (staged before any object ceases, so a recipient on the
  battlefield still resolves to its owner; #427), every owned object
  outside the leavers' own libraries, hands and graveyards, and as many
  own-zone cards as fit with one row kept for `GameOver`.
- Each next batch (`control::leave::rest`) holds more of those cards; the
  batch that ceases the last of them also holds the control ends, the
  exiles and the dropped triggers.
- A departure that ends the game (at most one seat is left once its
  `SeatLeaves` folded) stages none of the 800.4a steps: the batch after
  the `SeatLeaves` batch is `GameOver` (CR 104.2a, 104.4a) alone, with
  `TailOwed` 0 when the bit is set, and the final store keeps the leavers'
  objects (#468; owner decision D-TC2-468). The steps would make a state
  nothing reads again, once per game and once per search rollout that
  reaches the end. A rest an earlier departure still owed is dropped with
  them. A departure that does not end the game is unchanged: `GameOver`
  never comes before its last batch.
- The first batch of a split departure sets the seat header's tail-owed
  bit (`flags` bit 3, `TailOwed` 1), and the batch that ends the last owed
  departure clears it (`TailOwed` 0). A middle batch writes neither, and a
  batch that ends a departure while another seat's tail is still owed does
  not clear it. So the owed rest is one header byte, never a scan, and it
  is found the same way after a concession, the `Sba` pass or the
  lose-the-game op, and after a batch that waited on a choice.
- When the owned objects outside those zones do not fit one batch (more than
  about 320, or two departures that a cast taken back owes again, #7870),
  they go over several batches, in slot order and for all leavers alike. The
  control ends, the exiles and the dropped triggers still wait for the last of
  them, so no leaver's object is exiled or handed back that would leave with
  its owner. What differs from one batch: an ability of a player who stays
  that triggers once for "one or more" objects leaving triggers for each batch.
- Each batch is atomic; `leave` and the `Sba` pass run the next batches at
  once. `control::step`'s loop runs any still owed
  (`control::leave::leave_rest`) before its game-over check, whenever the
  bit is set, no decision is pending and no `Replace` frame waits on its
  choice. So no seat gets priority, and no decision is posed, while the
  tail is owed. The game-over check waits for an owed rest too: its
  live-seat clause does not hold while the bit is set, so a rest batch
  waiting on a replacement choice still poses it (to a seat still in the
  game, CR 616.1, 800.4h) before the game ends (#682); and the departure
  (or, when it ends the game, its `GameOver`) lands in one transition under
  the caller's one undo mark.
- The lose-the-game op stages `SeatLeaves` and `TailOwed` 1 inside its
  op's batch and nothing of the departure; `control::step` lands the
  departure once the op's batch is done (or, when it ends the game,
  `GameOver` alone). A host that runs the op outside a frame while a decision is
  pending (the scenario runner's `op`) lands it with
  `control::game::settle`, which withdraws that decision as a concession
  does.
- A departure whose tail cannot fit a batch beside its `TailOwed` and
  `GameOver` rows, or whose control ends cannot fit the first batch beside
  its other rows and its `TailOwed`, is a counted capacity stall.

An ability on the stack has no owner (CR 113.8): the leavers' abilities cease
to exist with the controlled objects, by `PopStack` with cause `Cease`, which
releases their LKI rows and state-trigger marks (D17), and other seats'
abilities stay. One spell or ability of a leaver keeps its slot for a while: the one
that resolves (with a routine that runs in place of its draw). The rest of its text still happens (CR 608.2m); its own `Resolve` frame
removes it at the end, and until then every reader treats it as gone
([05](05-cast-resolve.md), "A spell or ability whose player leaves while it resolves").

```text
rest():
  loop:
    if not tail_owed or game over: return      # one header byte
    stage own-zone cards of every left seat, as many as fit (one row kept)
    if a "then" is owed: stage CeEnd only
    if at most one seat is left: stage TailOwed 0, GameOver; act; return  # #468
    else if all fitted: stage CeEnd, Leave exiles, PopStack, TriggerPut
        drops, DelayedEnd, TailOwed 0
    act(batch); if it waits on a choice: return   # leave_rest finds the rest
```

**Commander damage** (CR 903.10a): `DEAL_DAMAGE` emits `DamageDealt` with the
combat flag; when the recipient is a player and the source, or a component
of a merged source, carries the `cmdr` marker, the fold adds the
amount to `cmd_damage[victim][index]` (saturating at 255). `sba_cand` marks
the victim; `Sba` checks `cmd_damage` against the format row's commander
damage threshold (21 for Commander, none for Brawl, CR 903.12h).

**Commander tax** (CR 903.8): `cost` adds `2 x cmd_casts[k]` generic mana
when the spell is cast from the command zone; `CastCommitted` with cause
command zone increments `cmd_casts[k]` at CR 601.2i.

### Read-sets and write-sets

<details>
<summary>Full numbers: read-sets and write-sets, 9 rows</summary>

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| `apnap` | `SEAT_STATUS`, `TURN` | none |
| `Leave` procedure | `ZONE`, `CONTROLLER`, `CE`, `PENDING`, `DELAYED`, `SHIELDS`, `SEAT_STATUS` (the tail-owed bit and the left mask), the derived `chars` view (the layer-2 controller) | `SEAT_STATUS` (`SeatLeaves`, `TailOwed`, `GameOver`), `GAME`, MOVE (`ZoneMove`), `STACK` and `LKI` (`PopStack`, `DelayedEnd`, `TriggerPut`), `CE` (`CeEnd`), `PENDING`, `DELAYED`, `SHIELDS` (`ShieldEnd`) |
| 800.4b control-change check | `SEAT_STATUS` of the new controller | none (the event is dropped) |
| 800.4e combat damage check | `SEAT_STATUS` of the attack target | none |
| commander damage | `DESIGNATION` (the slot's physical `cmdr` marker), `CHARS_BASE` of the source | `CMDR_DAMAGE` (through `DamageDealt`) |
| 704.6c check | `CMDR_DAMAGE` | `SEAT_STATUS` through `Leave` |
| tax | `CAST_TALLY`, `ZONE` of the spell before the cast | `CAST_TALLY` (through `CastCommitted`) |
| 903.9a offer | `ZONE`, `DESIGNATION` (the seat's pending-return bits) | `DESIGNATION` (`Undesignate` clears the offered bits), MOVE for an accepted return |
| 903.9b replacement | `DESIGNATION` | the replaced `ZoneMove` destination |

</details>

### Incremental behaviour

![Life of a seat: in game, leaving, left](img/13-multi-seat-life.svg)

A seat loses by CR 104.3, 704 or 903.10a, or concedes; the 800.4a steps close
in one batch. A left seat's turn is skipped (800.4k), and a choice it would
make passes to another seat (800.4g, 800.4h).

`SEAT_STATUS` is a rare facet: views that read it (`cast_cand`, `legal`, every
filter over "each opponent") refresh only on the transition where a seat
leaves. Commander damage dirties one seat's `CMDR_DAMAGE`, which `sba_cand`
reads for that seat only.

### Cost and allocation

| Work | Cost per transition | Allocation |
|---|---|---|
| APNAP order at every priority pass | about 6 instructions | none |
| attack-multiple declaration | 1 legality check per attacker per target kind | none: the combatant table ([10](10-combat.md)) |
| commander damage | 1 bit test per combat damage result | none |
| leaving | O(objects owned or controlled by the leaver), about 400 events at worst, once per game per seat | none |
| colour identity | none at play time: computed at compile | `alloc_scope!(compile.layout)` at build time |

### Invariants and verify

- No object in the store has an owner with the `left` bit after the `Leave`
  batch; the controller of a returned permanent is synced by the next
  state-based check (`follow::sync`).
- `apnap` never yields a left seat; `priority` is never a left seat.
- `cmd_damage` only grows; `cmd_casts` only grows.
- `verify` recomputes commander damage from the `Full` journal and compares.
- At most one non-token object per seat matches each commander marker.

### Failure modes

<details>
<summary>Full numbers: failure modes, 8 rows</summary>

| Case | CR | Handling |
|---|---|---|
| The active player leaves during their turn | 800.4j | turn continues without them; priority starts at the next seat in turn order (turn and step code, not `leave`) |
| Combat damage assigned to a departed player | 800.4e | not assigned; the attacking creatures stay attacking |
| A departed player would pay a cost | 800.4f | not built: no payer check for a departed seat is in the code |
| A departed player would choose for an object | 800.4g | the object's resolving spell or ability picks a live player, who makes the choice (the proxy `Choose` kind, `control::choose::player`); a choice among the departed player's own objects (a sacrifice, a discard) has nothing left and is not made (101.3); whether to pay a cost (800.4f) and a "may", which offers something to do, stay declined; when the controller was the chooser, has left too, or leaves while asked who chooses, the next live seat after them in turn order makes the choice itself (800.4h); in a vote, a secret choice or the picks of each player that also holds for one who left after the choices began and before their own turn, and nobody chooses for one who left earlier |
| A rule asks a departed player to choose | 800.4h | the next seat in turn order chooses |
| A commander merged or melded | 903.3b, 903.3c, 903.9c | each component in the pile keeps its own `cmdr` marker; the 903.9b move to the command zone takes only the component that is a commander, and each other component goes where the move was going (`ZoneMove.b` keeps that destination, `gx-state::event::emit::pile::ORIG_DEST`) |
| Two commanders (partner) | 903.3, 903.8 | two commander indexes per seat; tax and damage per commander |
| All remaining seats leave at once | 104.4a | the game is a draw |

</details>

## How the reference engines do it

![gorge status over the multiplayer rule groups this page designs.](img/13-gorge-designed-groups.svg)

gorge's 903 gaps are Brawl and Commander Draft (not offered by its host); its
800 deviations are all in leaving the game.

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|
| gorge | [`sba.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/sba.go), [`turn.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/turn.go), [`combat.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/combat.go), [`replacement_cmdzone.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/replacement_cmdzone.go), [`mana.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/mana.go) | 2 to 8 seats, attack multiple players only; departed seats kept with LKI | leaving partial; attack multiple correct; Commander partial | Coverage rows: 800.4e deviates (attackers removed from combat when the defender leaves); 800.4g and 800.4h deviate (who chooses after a departure); 802.3a partial. 903.9a follows as a state-based choice; 903.9b partial (always applied first); 903.11a not implemented. |
| Forge | [`Game.onPlayerLost`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/Game.java#L861), [`Player` commander damage](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/player/Player.java#L679), [loss check](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/player/Player.java#L2046), [`Player.getCommanderCast`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/player/Player.java#L2861), [`Combat.getDefenders`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/Combat.java#L194) | one loop over all cards when a player loses | leaving partial; commander damage correct | On a loss, owned cards cease to exist, stolen permanents return, and cards the loser controls are exiled, which is 800.4a's outcome. But effect cards the loser owned in the command zone move to the next player "so they continue to work", so an effect of the departed player's survives. Commander damage is added only for combat damage, keyed by the real card behind a merged permanent, and skipped for Brawl (903.12h). |
| XMage | [`GameImpl.leave`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L3370), [`CommanderInfoWatcher.watch`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/watchers/common/CommanderInfoWatcher.java#L39), [`GameCommanderImpl` loss](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameCommanderImpl.java#L259), [`getPlayersInRange`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameState.java#L772) | the leaver's permanents go outside the game, control effects targeting their permanents are discarded, the stack loses objects they control, the rest is exiled | leaving partial; commander damage correct; range of influence partial | The steps match 800.4a's set but not its order: owned permanents move out first, then control effects are discarded by scanning layer-2 effects for the permanent's id. Commander damage is one watcher per commander counting combat damage to each player; the loss test is `> 20` per commander. Range of influence is a per-player set refreshed each turn; card-level 801 rules were not read. |
| phase.rs | [`eliminate_players`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/elimination.rs#L199), [`apnap_order_from`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/topology.rs#L448), [`commander_tax`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/commander.rs#L11), [`commander_lethal_headroom`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/commander.rs#L102) | simultaneous elimination batch, APNAP over seat order with team groups, a format config with a commander damage threshold | leaving correct on the path read; APNAP correct; Commander partial | Elimination runs 800.4a's steps in the rule's order over all leavers at once and settles in-flight casts and payments. APNAP skips departed seats and follows turn-order direction and team order. Commander tax is 2 per cast keyed by object id; whether that id survives zone changes was not read, so tax across zone changes is not established. |

## What we take and what we avoid

Take phase.rs's simultaneous departure batch in rule order, and its format
config that carries the commander damage threshold as a number. Take Forge's
commander damage key, the physical card behind a merged permanent. Take
gorge's departed seat kept as the player's last known information.

Avoid Forge's handing of a leaver's effects to the next player; avoid
XMage's per-commander watchers when one fixed matrix answers 704.6c; avoid
gorge's removal of attackers from combat when their defender leaves (800.4e
says only that damage is not assigned).

## Scenarios

<details>
<summary>Full numbers: scenarios, 11 rows</summary>

| Scenario | Proves |
|---|---|
| A commander shuffled into its owner's library and drawn: still a commander in hand, tax and damage kept | 903.3, 701.24, D20 |
| A commander that dies and returns to the battlefield keeps its marker; a token copy of it has none | 903.3, 707.2, 111.1 |
| Four seats pass in turn with an empty stack: the `Priority` frame's counter reaches the live count and the step ends | 117.4, 800.4g |
| Three of four seats have passed and the fourth, with priority, concedes: the next seat gets priority in the same step, and its pass completes the round | 800.4a, 117.4 |
| A player concedes in the middle of a round, or a state-based action comes in it, and an ability that triggered goes on the stack: the passes made before it count no more, and all who are left pass on it. Our reading: CR 117.4 does not spell this case out | 117.4, 117.5, 603.3b |
| Four seats; seat 2 loses while controlling seat 3's creature: the creature returns to seat 3, seat 2's own creatures cease to exist, a token seat 2 controls but seat 1 owns is exiled | 800.4a |
| Active player concedes in their main phase: the turn runs to cleanup, priority starts at the next seat | 800.4j, 800.4k |
| Attackers at two players; one leaves before damage: no damage to them, attackers stay attacking | 800.4e, 802.3 |
| Three seats' triggers on one event: placed in APNAP order from the active seat, skipping a departed seat | 101.4, 603.3b |
| Commander deals 11 then 10 combat damage to one seat over two turns: that seat loses; 21 non-combat damage does not | 903.10a, 704.6c |
| Commander cast twice from the command zone after dying: third cast costs 4 more | 903.8 |
| Commander dies: dies trigger sees it in the graveyard, then its owner moves it at the next state-based check | 903.9a |
| Brawl, multiplayer: life 30, commander damage never ends the game | 903.12f, 903.12h |

</details>
