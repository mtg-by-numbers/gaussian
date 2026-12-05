# State-based and turn-based actions

State-based actions are never a scan: `sba_cand` keeps the candidates of each check and a slot is re-tested only when its dirty facets meet the read-set. The common case, nothing to do, is one compare.

<div class="stats"><div class="stat"><span class="stat-q">No action</span><span class="stat-v">1</span><span class="stat-u">compare on a 32-bit word</span></div><div class="stat"><span class="stat-q">Candidate sets</span><span class="stat-v">704.5</span><span class="stat-u">and 704.6: one candidate set per check</span></div><div class="stat"><span class="stat-q">Per pass</span><span class="stat-v">1</span><span class="stat-u">one four-phase contract</span></div><div class="stat"><span class="stat-q">Action limit</span><span class="stat-v">none</span><span class="stat-u">loop until a pass does nothing</span></div></div>

State-based actions are never a scan. `sba_cand`, a view in `derived`, keeps for
each CR 704.5 and 704.6 SBA check the set of slots or seats whose last refresh
met that check's condition; a slot is re-tested only when its dirty facets meet
the check's read-set. When a player would get priority, the `Sba` frame pulls
`sba_cand` and reads one 32-bit summary word: zero means no action, the common
case, at one compare.

Otherwise it copies every SBA check's candidates into the frame as one bitset of
pending actions per SBA check, all from one state, makes the choices the rules
ask for (the legend rule, a battle's protector), proposes everything to `act` as
one event batch under 03's four-phase [batch
contract](03-events-journal.md#event-batches), and loops until a pass performs
nothing (CR 704.3). There is no action limit per pass and no chunking
([D21](00-decisions.md)). Turn-based actions (CR 703) are ops of the step
frames, run once as a step begins or ends.

## Rules designed here

- CR 703 (turn-based actions) and CR 704 (state-based actions) in full.
- Rule docs that point here: [703 to 704](../rules/703-704-turn-and-state-based-actions.md),
  [120](../rules/120-damage.md) (120.5, 120.6), [603](../rules/603-triggered-abilities.md)
  (603.8 state triggers run when the `Sba` frame is idle).

## HLD

### Context

```mermaid
flowchart LR
  subgraph core["gx-core"]
    PR["control::priority"] --> SB["Sba frame"]
    SB -->|choices| CH["control::choose"]
    SB -->|"one batch"| ACT["act"]
    SB -->|idle| CT["control::trigger"]
    ST["control::step"] -->|"turn-based ops"| ACT
  end
  subgraph view["gx-view: derived"]
    SC[("sba_cand")]
    CHS[("chars")]
  end
  subgraph state["gx-state"]
    STO[("store")]
  end
  ACT --> STO
  STO --> SC
  CHS --> SC
  SC --> SB
```

`control::sba` owns the `Sba` frame; `gx-view` derives `sba_cand` from the
store and `chars`. Every action goes through `act`, so regeneration, the
can't-lose effects and finality counters apply as replacements
([07](07-replacement.md)) and the batch's triggers are observed together
([08](08-triggers.md)).

### Flow

```mermaid
flowchart TB
  P["Priority would start"] --> S["push Sba frame"]
  S --> PL["pull sba_cand"]
  PL --> Z{"summary zero?"}
  Z -->|yes| T["control::trigger"]
  T --> TP{"triggers placed?"}
  TP -->|yes| PL
  TP -->|no| POP["pop: priority"]
  Z -->|no| G["gather all actions"]
  G --> C{"choices needed?"}
  C -->|yes| CH["Choose, APNAP"]
  C -->|no| B
  CH --> B["act: one batch,<br/>four phases"]
  B --> PL
```

Every SBA check reads the same state before any action is applied, which is
CR 704.3's simultaneity. One pass is one event batch: replacements resolve
over the whole batch first (regeneration for 704.5g, never for 704.5f), the
look-back probe sees every departure against the pre-batch state (CR 704.8,
603.10a), then every action is emitted. Placing triggers loops back to the SBA
check (CR 117.5).

### Decisions

<details>
<summary>Full numbers: decisions, 8 rows</summary>

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Finding candidates | `sba_cand` view: per SBA check a slot set, refreshed on pull from dirty facets | rescan every permanent per pass (Forge, XMage, phase.rs) | most checks find nothing; a summary word makes the empty check one compare |
| Pass limit | none: loop until a pass performs nothing; a `verify`-mode guard reports a state that repeats | a fixed cap of 9 (Forge, phase.rs) or 32 (gorge) | CR 704.3 has no cap; a repeat is a loop to report (CR 104.4b), not a silent stop |
| Simultaneity | gather all SBA checks from one state into the frame's bitsets, then one event batch under the four phases | apply each action as found (XMage); 64-action chunks under one batch id | CR 704.3, 603.10a; [D21](00-decisions.md) |
| Pending actions | one slot bitset per object SBA check and one seat mask per seat SBA check, in the `Sba` frame in the store | a list of 8-byte action rows | no size limit per pass, and a choice that suspends the pass leaves its state in the store ([D2](00-decisions.md)) |
| Choices inside SBAs | `Choose` sub-decisions before the batch is emitted, APNAP | auto-pick | CR 704.5j, 704.5y, 704.5u, and 704.6d, whose return the owner may decline (CR 903.9a) |
| Turn-based actions | ops in the step frame's entry and exit routines | stack objects | CR 703.1, 703.2 |
| State triggers | evaluated when the `Sba` frame is idle | inside the SBA pass | CR 704.1a, 603.8 |
| Lethal damage destruction | `act(ZoneMove{cause Destroy})`, probed against `repl_index` | a direct move | CR 704.5g (regeneration), unlike 704.5f |

</details>

## LLD

### Data

![Sba frame head, 16 bytes](img/09-sba-frame.svg)

![Sba frame by region, four and eight seats](img/09-sba-frame-map.svg)

![LegendGroup, 4 bytes](img/09-legend-group.svg)

Every width scales with the seat count S: a slot set has one bit per slot, S
bits or S/8 bytes ([01](01-store-identity-zones.md) gives S). Seat sets are
one byte, which holds eight seats.

| `sba_cand` part (derived) | Element | Count at four seats | at eight |
|---|---|---|---|
| `summary` | u32, a bit per non-empty SBA check | 1 | 1 |
| `obj_check` | slot set | 24 | 24 |
| `seat_check` | seat mask, u8 | 6 | 6 |
| `legend` | `LegendGroup`, 4 B | S/8 | S/8 |
| `follow_seen` | u32, the control sync's stamp (06 "Control follow") | 1 | 1 |

The `Sba` frame's size is 04's frame table row: the 16-byte head, then 24 object bitsets of S
bits (one per object SBA check), then 6 seat masks of one byte and the 2-byte
decided commander-return mask, to a multiple of 8. A set bit is a pending
action on that slot or seat. Arguments
need no storage: counters to remove (704.5q, 704.5r) and the creature kept by
a choice are read from the store, which no action of the pass changes before
phase 3, and a choice clears the bits of what it keeps. When a pass gathers
unattacked battles in 704.5x (`PROTECTOR_NONE`, index 18) or 704.5y
(`PROTECTOR_ILLEGAL`, index 19), the frame appends a padded 4-byte-per-battle
tail `[slot + 1: u16, chosen_seat + 1: u8, 0]` to hold protector choices across
forks and blobs (D2); passes without protector candidates add zero bytes. When a pass gathers a
Siege battle at 0 defense in 704.5v (`SIEGE_DEFENSE`, index 16), the gather
clears any Siege that is currently the source of a pending triggered ability
or a triggered ability on the stack (not an activated ability), so `sba_cand`
stays free of `PENDING` and `STACK` dirtying in non-Siege games.

A Saga whose lore count has reached its final chapter number (704.5s, 715.4;
`SAGA_FINAL`, index 13) is marked only when `Program::has_sagas`, and only for an
enchantment. The gather clears one that is the source of a pending or stacked
*chapter* ability (a trigger row with `Program::trigger_chapter` above 0), the
same walk as the Siege's; another triggered ability does not hold it. The action
is a sacrifice (701.21a): the owner's graveyard with `Cause::Sacrifice`.

Object SBA checks: 704.5d (token off battlefield), 704.5e (copy off its zone),
704.5f, 704.5g, 704.5h, 704.5i, 704.5j (via legend groups), 704.5k, 704.5m,
704.5n, 704.5p, 704.5q, 704.5r, 704.5s (`SAGA_FINAL`, index 13), 704.5t, 704.5u,
704.5v (`SIEGE_DEFENSE`, index 16), 704.5w (`DEFENSE`, index 12), 704.5x (`PROTECTOR_NONE`, index 18),
704.5y (`PROTECTOR_ILLEGAL`, index 19), 704.5z (`ROLE`, index 20), 704.6d
(commander in graveyard or exile, index 21), 704.6e and
704.6f (scheme and phenomenon), and the deathtouch seen mark of 704.5h at
index 23 (704.5k keeps index 7 reserved). Seat SBA checks: 704.5a, 704.5b, 704.5c,
704.6a, 704.6b, 704.6c.

The `sba_cand` region has no layout TOML; the part table above is its layout,
and gx-view checks its offsets against S/8. `follow_seen`, the last 4 bytes, is
the only part S/8 does not scale: the control sync's stamp, a cache that lets an
unchanged pass cost two compares instead of the walk
([`gx_view::sba_cand::follow_seen`]; 06 "Control follow"). `summary` bits 0 to 22 are the
object SBA checks in the order listed (704.6e and 704.6f share bit 22), bits 23
to 28 the seat SBA checks in the order listed, and bits 29 to 31 are spare.

704.5b reads `SEAT_STATUS`, the seat's drew-from-empty flag that 03's `Draw`
sets from an empty library, never `DRAW_TALLY`. Each SBA check that reads a set
flag clears it in its event batch, whether or not the loss happens, so a seat
that could not lose then does not lose later. The pass stages one `SeatLeaves`
row per losing seat in ascending seat order (`b = 1 << seat`, `cause = 0` lose),
so per-seat "can't lose" replacements match only their affected seat and CR 616.1
hands ordering choices to the losing seat itself. 704.6c compares
`cmd_damage` with the format row's commander damage threshold
([15](15-everything-in.md#card-coverage-by-format)): 21 for Commander, none
for Brawl (CR 903.12h).

#### 704.6d is edge-triggered

CR 903.9a asks for a commander put into a graveyard or exile *since the last
time state-based actions were checked*, so a commander whose owner declined
stays where it is and is not offered again. The edge is store state: each seat's
`cmdr_flags` holds a pending-return bit per commander ([13](13-multiplayer.md)).
The `ZoneMove` fold of a `cmdr`-marked slot sets its owner's bit when the
destination is a graveyard or exile and clears it for any other destination.

The check's predicate is then a pure function of the store: the slot is
`cmdr`-marked, in a graveyard or exile, and its owner's bit for that commander
is set; `verify` recomputes it like any other check. The pass's batch clears the
bits it offered with one `Undesignate` per seat (the frame's decided mask names
them), in the batch that moves the accepted ones to the command zone, so a
declined return is never offered again and no write precedes the batch. A cast
from a graveyard or exile of a commander whose bit is set clears it in the
`PushSpell` batch (CR 903.9a; `control::cast::push_spell`).

### Algorithms

**Refresh** (in `derive`, on pull, per dirty slot or seat):

```text
for chk in SBA checks whose read_set meets dirty(slot):
  if chk.pred(slot): obj_check[chk] |= bit(slot)    # e.g. 704.5g: creature, toughness > 0,
  else:              obj_check[chk] &= ~bit(slot)   #   damage >= toughness
  summary bit chk = obj_check[chk] != 0
legend: on CHARS_TYPES, CHARS_NAME, CONTROLLER, ZONE change of a slot,
  move its count between groups; summary bit set when any group count >= 2
  rebuilt only when a changed slot is legendary now or was in a group of two or more
```

**Pass** (`Sba` frame, cost O(candidates)):

```text
gather:  for chk in set summary bits: frame.obj[chk] = sba_cand.obj_check[chk]   # one copy of S bits
         frame.seat[i] = sba_cand.seat_check[i]
         # a loss check's seats keep only those the repl_index can't-lose mask
         # does not name (CR 104.3a): all blocked means no frame; 704.5b's
         # flag clear keeps its candidate
         if 704.5v set: clear any Siege that is the source of a pending or stack trigger
         if 704.5x/y set: clear any battle currently being attacked              # 310.11
choose:  704.5j legends whose controller changed since the gather (a departure ended a
           control effect): clear their bits, set every member of their new group  # 800.4a
         a pending legend with no other of its name and controller left: clear its bit
         any legend moved: the store controller follows layer 2                   # 613.1b
         for chk in {704.5j, 704.5u, 704.5y, 704.6d} with bits, APNAP: push Choose; clear kept bits
         #   704.6d: the owner chooses; a declined commander's bit is cleared, so it stays
propose: batch = Undesignate(owner, CMDR_RETURN) per seat with a decided commander   # 903.9a
               + SbaChecked(seats with the drew-from-empty flag)                     # 704.5b
               + 704.5n, 704.5p, 704.5q rows for every set bit, a moving slot included
               + DeathtouchSeen(slot) per 704.5h mark read, indestructible or not   # clears the mark
               + one move per set bit, cease and non-destroy checks before 704.5g/704.5h,
                 each in check then slot order (no zone: skipped)
               + SeatLeaves(1 << seat, lose) per seat in losers, ascending
         #   set bits: built checks only, each set read in place in the frame, a u64 word
         #   at a time up to the slot high-water mark; a zero word costs one compare
         act(batch)                                 # the four phases of 03; may suspend in phase 1
leave:   left = losers whose left flag is set in the store                    # never the staged list
         act(800.4a tail of left, or GameOver alone when one seat remains)    # a second batch (#468)
done:    loop to gather while the pass performed anything (the first two rows are no action)
```

The head's `count` u16 (pending actions are read from the bitsets, never from it)
holds the batch's bookkeeping rows (`Undesignate`, `SbaChecked`, `DeathtouchSeen`)
once the pass has candidates: `propose` writes it before `act`, so a batch that
suspends in a `Replace` frame has it stored. When that frame finishes, a batch that
then emitted no more rows than that count performed nothing, exactly as one that
never waited: the frame pops quiet (CR 704.3) and a cleanup `Step` below is not
marked as having acted (CR 514.3a). An empty check writes nothing.

**The deathtouch mark is read once** (704.5h, 702.2b). The `DEATHTOUCHED` status
bit says a deathtouch source dealt damage since the last check. The refresh sets
a separate check bit for every creature on the battlefield that carries it,
destroyed or not (an indestructible creature has no 704.5h destroy candidate but
has this one), and the pass stages one `DeathtouchSeen` row per such creature,
before the moves of the same batch, so a destroy and the clear land together
(704.3). The fold clears the bit and leaves the marked damage; damage dealt
after the check sets it again. A creature that survives the check (indestructible,
or its destroy replaced) is thus never destroyed later by a mark it already
spent. The check has its own index, 23 (the 24th set); index 7 stays reserved
for 704.5k, the world rule, which lands there with no change to the frame. The
rows are bookkeeping, so a pass with only them performs nothing.

The propose stage never copies the frame: it walks each built check's set
where it lies in the frame, one u64 word at a time, and stops at the slot
high-water mark (no slot past it has held an object, so no check has a
candidate there). Checks are staged in three groups: actions that keep their
object in place (704.5n, 704.5p, 704.5q, and 704.5x/704.5y protector
designations), then cease and non-destroy leaving checks (704.5d, 704.5e,
704.5f, 704.5i, 704.5j, 704.5m, 704.5v, 704.5w, 704.5x/704.5y with no legal
protector, 704.5z, 704.6d), and finally the destroy checks (704.5g, 704.5h). One shared
`moved` bitmap ensures only the first leaving check moves a slot, so staging
non-destroy checks ahead of destroy checks prevents a regeneration shield or
destroy-only replacement from intercepting a permanent that is also leaving by
a non-destroy SBA in the same pass (CR 704.3). A word with no bit set costs one
compare, and each set bit costs its row, so the stage is O(candidates) plus
S/64 compares per built check; the rows and their order match a scan of every
slot for every check in that group order. The legend choice copies only the
704.5j set.

A seat can leave between the gather and the batch (a concession at a
choice). Its departure can end a control effect and hand a pending legend
back to its owner, so the legend's group key no longer matches the gather.
The choose stage reads the store controller, which still holds the gather's
(it follows layer 2 only where SBAs are checked), and for each pending
legend whose layer-2 controller differs it clears the bit, sets the bit of
every member of the legend's new group of two or more, then lets the store
controller follow; the new group is then open and its controller chooses
(CR 704.5j, 800.4a).

- The store controller follows whenever a legend moved, even when the set
  is unchanged (two legends handed back together); otherwise the next entry
  sees the same move and asks again.
- A departure can shrink a group: a pending legend whose name and
  controller no other permanent shares any more leaves the set, so no
  one-option choice is posed and it stays.
- A legend handed back after its group was decided (its bit already
  cleared) is not in the set; the next pass gathers it.
- A departure clears the `Priority` frame's quiet mark, so the 117.5 loop
  checks again after it (CR 704.3, 800.4a). The mark lasts one entry of
  the `Priority` frame: the SBA hook skips the check on it, and the
  loop-done write after the hooks clears it (or the loop does, right after
  the trigger hook pushes its frame; [04](04-control-stack.md)), so the
  next action (a land played) is checked before priority (CR 117.5).
- In the cleanup the pass reports to the `Step` frame, not to `Priority`:
  a departure during a pass the 514.3a check pushed sets that frame's `sba`
  byte to 2 (unless the pass already set 1). The cleanup then checks again
  after the pass pops, even when the rebuilt pass performed nothing (an Aura
  the leaver's creature held is on nothing); the departure alone gives no
  priority, an action the next check performs does (CR 514.3a, 704.3,
  800.4a).

Seat losses (704.5a to 704.5c, 704.6c) become one `SeatLeaves` row in the
batch. The batch holds `Undesignate`, `SbaChecked`, `ZoneMove` (cause `Destroy`
for 704.5g and 704.5h, a plain move to the graveyard for 704.5f),
`RemoveCounters`, `Unattach`, `DeathtouchSeen` and `SeatLeaves`. The departure (800.4a: owned
objects cease, control ends, controlled objects exiled, triggers and shields
end) is a second batch on the frame's next entry, for the seats whose
`SeatLeaves` the first batch emitted: a replacement that drops a `SeatLeaves`
leaves that seat in the game with everything it owns, and the game goes on. A choice is a `Choose` frame above the `Sba`
frame; a replacement choice in phase 1 is a `Replace` frame holding the staged
batch ([07](07-replacement.md)). Either way the pending actions are bits in
the store, so a fork or an L1 blob at that decision resumes the pass.

**Repeat guard** (`verify` and the scenario runner only): hash the store after
each pass of one `Sba` frame; a repeated hash fails with the pass list. A real
game never needs it: a pass that performs an action changes the store.

**Turn-based actions** (CR 703.4):

```mermaid
flowchart LR
  subgraph U["untap step"]
    U1["phasing"] --> U2["day or night"] --> U3["untap"]
  end
  subgraph D["draw step"]
    D1["draw"]
  end
  subgraph M["precombat main"]
    M1["scheme"] --> M2["lore counters"] --> M3["Attraction roll"]
  end
  subgraph C["combat steps"]
    C1["choose defenders"] --> C2["declare attackers"] --> C3["declare blockers"] --> C4["assign damage"] --> C5["deal damage"]
  end
  subgraph K["cleanup step"]
    K1["discard to hand size"] --> K2["remove damage"] --> K3["end effects"]
  end
  U --> D --> M --> C --> K
  E["each step ends"] -.-> MP["empty mana pools"]
```

The untap step runs 703.4a, 703.4b and 703.4c in that order; the draw step
703.4d; the precombat main phase 703.4e to 703.4g; combat 703.4h to 703.4m,
through `control::combat` ([10](10-combat.md)); cleanup 703.4n then 703.4p.
In the precombat main phase the lore action (703.4f, `control::step::lore`) puts one
lore counter on each phased-in Saga the active seat controls that has a chapter
ability, as one proposed batch, so a replacement applies and the chapter abilities the
counters reach trigger; a program with no chapter ability pays one flag test. Mana empties as each step and phase ends (703.4q). Each action is an `act`
call, so replacements apply, and pending triggers and priority follow (703.3).

### Read-sets and write-sets

<details>
<summary>Full numbers: read-sets and write-sets, 9 rows</summary>

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| 704.5a, 704.5c, 704.6c refresh | `LIFE`, `SEAT_COUNTERS`, `CMDR_DAMAGE`, and `SEAT_STATUS`, `GAME` (every built seat check reads `n_seats`, and 704.6c reads the format row's threshold; `GameSetup` dirties every seat in the game) | `sba_cand` (view) |
| 704.5b | `SEAT_STATUS` (the drew-from-empty flag, written by 03's `Draw` from an empty library), `GAME` (`n_seats`) | `sba_cand` (view) |
| 704.5f, 704.5g, 704.5h refresh | `CHARS_PT`, `CHARS_TYPES`, `DAMAGE`, `DEATHTOUCHED` | `sba_cand` (view) |
| 704.5i, 704.5q, 704.5r, 704.5s, 704.5v, 704.5w | `COUNTERS`, `CHARS_TYPES`, `CHARS_ABILITIES` | `sba_cand` (view) |
| 704.5j, 704.5k | `CHARS_TYPES`, `CHARS_NAME`, `CONTROLLER`, `ZONE`, `TIMESTAMP` | `sba_cand` (view) |
| 704.5m, 704.5n, 704.5p, 704.5z | `ATTACH`, `TIMESTAMP`, `CONTROLLER`, `CHARS_TYPES`, `CHARS_SUBTYPES`, `CHARS_ABILITIES` (protection, enchant); 704.5z is gated by `Program::role_subtype() != 0` and re-tests sibling attachments on the same host | `sba_cand` (view) |
| 704.5d, 704.5e | `ZONE`, token and copy status bits | `sba_cand` (view) |
| 704.6d | `ZONE` of `cmdr`-marked slots, `DESIGNATION` of the owner seat (the pending-return bits) | `sba_cand` (view); a change of a seat's bits re-tests the cmdr-marked slots in its graveyard and in exile |
| `Sba` frame | `sba_cand` (view), `TURN`, the store fields its actions' arguments read | `CONTROL` (the bitsets); the batch's events: `DESIGNATION` (`Undesignate`, the 704.6d bits it offered), `SEAT_STATUS` (`SbaChecked`, kind 81; `SeatLeaves`), `ZONE`, `COUNTERS`, `ATTACH`, `DEATHTOUCHED`; the departure batch also `CE`, `PENDING`, `DELAYED`, `SHIELDS` (`ShieldEnd`, kind 80), `GAME` |

</details>

### Incremental behaviour

```mermaid
stateDiagram-v2
  [*] --> Clear
  Clear --> Candidate: condition true
  Candidate --> Clear: condition false
  Candidate --> Acted: pass acts
  Acted --> Clear: object left
  Acted --> Candidate: action replaced
```

Only slots whose dirty bits meet an SBA check's read-set are re-tested on
pull. A continuous effect that changes the toughness of many creatures marks
each affected slot through `chars`, so the refresh cost is the number of
affected creatures, not the number of permanents.

The refresh (not full) re-tests exactly: the slots the dirty summary names whose
masks meet the object checks' slot inputs
([03](03-events-journal.md#incremental-behaviour)), and the slots in the
**`chars` moves**, a bit per slot whose `chars` entry changed in any field since
`sba_cand`'s last refresh (the second half of 01's "slot summaries" row; `chars`
sets it at commit, `sba_cand` clears it) and the slots owed to it, a bit per
slot whose dirty bit `chars` took while `sba_cand` was stale
([03](03-events-journal.md#incremental-behaviour), "The owed sets").

A changed slot clears its bit in all 24 sets and sets the checks it meets now.
The 704.6d set is rebuilt from the graveyard and exile segments (it costs a seat
test when no return is pending). Legend groups are rebuilt only when a changed
slot is legendary now or was in a group of two or more, and when a seat has
left: a slot that was alone in its group and is no legend now changes no other
slot's membership, and the keys of the slots not re-tested did not move.

The summary word ORs the built sets a word at a time. A tap or a card moving
from a library to a hand changes no `chars` field and no check, so it re-tests
one slot and rebuilds nothing else. An action that a replacement changed
(regeneration, CR 614.8) leaves its slot a candidate while the condition holds.

### Cost and allocation

- Check with nothing to do: one generation compare for the pull, one compare
  on the summary word.
- Refresh: per dirty slot, the SBA checks whose read-sets meet its dirty
  facets; each predicate is a few loads from `chars` and the store.
- Pass with actions: O(candidates) plus the batch's `act` calls, each with its
  probe and observe ([07](07-replacement.md), [08](08-triggers.md)).
- Turn-based actions: the step's fixed ops; no search.
- Allocation: none. The pending actions are the frame's bitsets, one bit per
  slot per object SBA check, so a pass has no action limit and is never
  chunked ([D21](00-decisions.md)); the proposed batch is staged in `Scratch`
  within the step, or in a `Replace` frame at a replacement choice.

### Invariants and verify

- `verify` recomputes every SBA check's candidate set by testing every slot
  and seat, and compares with `sba_cand`; a difference fails with the SBA
  check and slot.
- Every action of a pass is computed before any is applied (asserted by the
  frame's step order), and every action of a pass carries the frame's batch id.
- A pass's bitsets are a subset of `sba_cand`'s sets at the pass's gather.
- After a pass, no live seat has the drew-from-empty flag (`SbaChecked`
  cleared every flag the gather read), and no seat whose `SeatLeaves` was
  dropped lost an object to the departure.
- The legend group counts equal a fresh count by (controller, name).

### Failure modes

<details>
<summary>Full numbers: failure modes, 8 rows</summary>

| Case | CR | Handling |
|---|---|---|
| Two players at 0 life at once | 704.5a, 104.4a | both losses in one batch; the game is a draw if none remain |
| Creature with lethal damage and regeneration shield | 704.5g, 614.8 | `ZoneMove{cause Destroy}` goes through `act`; the shield applies |
| Toughness 0 and regeneration | 704.5f | a plain move, not a destroy: no replacement for destruction applies |
| Two copies of a legend | 704.5j | controller chooses one to keep; the rest go together |
| +1/+1 and -1/-1 counters on a creature with lethal damage | 704.5q, 704.5g | both SBA checks act on the same state; the creature dies with both counters |
| An SBA during resolution | 704.4 | the `Sba` frame is pushed only by `control::priority`, never mid-routine |
| A repeating SBA state | 704.3, 104.4b | `verify` repeat guard fails with the passes; in play it is a draw by loop handled by `control::game` |
| Legend group table full | none | a counted capacity stall, never a skipped check |

</details>

## How the reference engines do it

```mermaid
xychart-beta
  title "gorge status of CR 703 and 704 ids (61 ids)"
  x-axis ["follows", "partial", "not-impl", "n/a", "no row"]
  y-axis "rule ids" 0 --> 50
  bar [45, 5, 4, 5, 2]
```

| Engine | Where | Approach | Rescans every permanent each time? | Verdict | Evidence |
|---|---|---|---|---|---|
| gorge | [`checkStateBased`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/sba.go#L233), [`maxSBAPasses`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/sba.go#L32), [`sba_prefilter.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/sba_prefilter.go#L14), [`sbaquiet.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/sbaquiet.go) | skips the whole loop when only layer-inert events happened since a quiet run; otherwise each pass computes fused board facts and scans the battlefield for the SBA checks whose flag is up; actions gathered into one batch | yes when not quiet, filtered by board facts | partial | Simultaneity through the batch follows (704.3, 704.8). The loop stops at 32 passes. 704.5n ignores protection from the Equipment; 704.5r and 704.5u are not implemented. |
| Forge | [`checkStateEffects`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameAction.java#L1400), [`handleLegendRule`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameAction.java#L2006) | each pass refreshes statics, walks every card in every zone for 704.5d, then every battlefield card for the creature SBA checks; destroy and no-regeneration lists applied together | yes, every pass, every zone | partial | Gathering into lists then destroying together follows 704.3. The loop runs at most 9 passes, which deviates from CR 704.3 when a tenth pass would act. |
| XMage | [`checkStateAndTriggered`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L2322), [`checkStateBasedActions`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L2389) | one walk over all active permanents per call; repeated until nothing happens, then triggers | yes, every call | partial | No pass cap. But 704.5f moves a creature to the graveyard inside the walk ([L2596](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L2596)), so the board changes before the walk ends. Simultaneity then holds only while later checks read values not yet reapplied; not established which. |
| phase.rs | [`MAX_SBA_ITERATIONS`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/sba.rs#L26), [pass loop](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/sba.rs#L166), [`lethal_damage_candidates`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/sba.rs#L967), [`check_legend_rule`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/sba.rs#L1349) | each pass collects player losers from every condition and eliminates them together, then runs per-SBA-check tests over a battlefield snapshot | yes, every pass | partial | Player-loss simultaneity follows (704.3, 104.4a). The loop stops at 9 iterations. |

Work per check when nothing needs an action, on a board of N permanents and Z
cards in all zones:

| Engine | Work |
|---|---|
| gaussian | 1 generation compare and 1 summary compare |
| gorge | a key compare when quiet; else board facts plus filtered battlefield walks |
| Forge | Z (704.5d walk) plus N per group of SBA checks, plus a statics refresh |
| XMage | N plus per-player checks |
| phase.rs | N per SBA check over the snapshot |

## What we take and what we avoid

- Take gorge's quiet argument as a principle: no work when the inputs a check
  reads have not changed. We make it exact per SBA check instead of per game.
- Take phase.rs's collection of all player losses into one event set.
- Take Forge's gather-then-apply lists.
- Avoid fixed pass caps, applying actions during the scan, and full rescans.

## Scenarios

<details>
<summary>Full numbers: scenarios, 13 rows</summary>

| Scenario | Proves |
|---|---|
| Wrath-like damage: twelve creatures with lethal damage die in one batch; "whenever another creature dies" sees all | 704.3, 704.8, 704.5g |
| Ninety tokens at toughness 0 after one effect: one pass, one batch of ninety moves, no chunk | 704.3, D21 |
| Two legends and a regenerating creature in one pass: the legend choice and then a replacement choice suspend; a fork at each resumes the same pass | 704.5j, 616.1, D2 |
| Draw from an empty library, then the next SBA check: the seat loses | 121.4, 704.5b |
| Two legends with the same name: the controller keeps one; the other goes to the graveyard | 704.5j |
| Toughness 0 with a regeneration shield: dies anyway | 704.5f |
| Deathtouch 1 damage to a 5/5: dies; the deathtouch mark is cleared | 704.5h |
| An indestructible creature dealt deathtouch damage survives; once it loses indestructible with the damage still marked, the next check leaves it alive | 704.5h, 702.2b |
| A creature with two +1/+1 and one -1/-1 counter: one of each removed | 704.5q |
| Both players at 0 life after one effect: draw | 704.5a, 104.4a |
| A 10-pass chain (each death shrinks the next creature): all ten die | 704.3 |
| Untap step: phasing, then day/night, then untap, in that order | 703.4a, 703.4b, 703.4c |
| Cleanup: discard to seven, then damage removed and "this turn" effects end | 703.4n, 703.4p |
| Mana empties as each step ends | 703.4q |

</details>
