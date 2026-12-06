# What happened this turn

Many cards ask a question about the turn so far: "if you gained life this turn", "the first time
you draw each turn", "if this creature dealt damage this turn". This page answers where the
engine keeps those facts, what each costs in bytes, when each is cleared and how a condition
reads one. It also says which of them exist on main and which are only designed.

![Each this-turn fact lives where its shape fits, from one byte per seat to a 128-byte history row.](img/22-placement.svg)

There is no single "history" table. The placement rule the owner signed (D-ARCH1) sends each
fact to a home by its shape: a count per seat goes in the seat's history row, a per-object
fact that dies with the turn goes in the links pool under a per-turn id, and a fact that lasts
as long as the object goes in the facts word.

<div class="stats cols3"><span class="stat"><span class="stat-q">History row</span><span class="stat-v">128 B</span><span class="stat-u">per seat, 64 counters of 2 B</span><span class="stat-c">read from code</span></span><span class="stat"><span class="stat-q">Links row</span><span class="stat-v">8 B</span><span class="stat-u">owner, id, value; S/2 rows</span><span class="stat-c">read from code</span></span><span class="stat"><span class="stat-q">Facts word</span><span class="stat-v">8 B</span><span class="stat-u">per slot, for object-lifetime facts</span><span class="stat-c">read from code</span></span></div>

Read from gaussian at commit `79d48f505`. `EventHistory` and `HistoryMeasure` are the
parser release's node names, not gaussian types: the front end lowers them to `Expr::TurnHistory`
and `Cond::OpponentHistory` in `gx-ir`. What main has is below.

## 1. Per-seat counts: the history row

Each seat owns a row of 64 `u16` counters, 128 bytes, indexed by a tally id.

<details>
<summary>Full numbers: the tally ids, 8 rows</summary>

| Ids | Meaning | Written by |
|---|---|---|
| 0, 1 | life gained, life lost (points) | the life events |
| 2 | cards drawn | the draw's move event |
| 3, 4 | spells cast, commander casts | the cast commit |
| 5 | creatures that died (CR 700.4) | a `Tally` row written beside the move |
| 6 | damage dealt to the seat as a player (CR 120.3a) | the damage fold |
| 7 | nonland permanents that entered under the seat's control | a `Tally` row written beside the move |
| 8-47 | open for further tallies | the `Tally` event kind, no engine writer on main |
| 48-63 | reserved for combat and activation history | nothing; `Tally` rejects them |

</details>

Every write is a saturating add inside `events.apply`'s fold, so it is journalled and undone
with the rest of the turn. At turn begin the engine clears ids 0-47 of every seat, except the
commander-cast count, which is a whole-game tax (CR 903.8). Cost of the sweep: each seat's 48
tallies are read as 12 words and a zero word is skipped.

## 2. Combat: one mask per attacker

"Who attacked whom this turn" lives in the combat header: one seat mask per seat, one byte
each (4 bytes at four seats). Declaring an attack ORs the defender's bit into the attacker's
byte; turn begin zeroes it. One condition reads it: "if you attacked this turn" tests that the
controller's byte is non-zero (`attacked_this_turn` in `trigger/cond.rs`). The per-seat history
ids 48-63 are reserved for this kind of fact, but nothing writes them.

## 3. Per-object marks: the links pool

A fact about one object that ends with the turn is a row in the links pool: 8 bytes holding
the owner reference, a 16-bit id and a 16-bit value. The pool has S/2 rows, with S = 160
slots per seat, so 80 rows per seat (2,560 bytes at four seats). Ids come from one registry,
and the range `0x7E00-0x7EFF` is the per-turn class.

- **Damage dealt.** Id `0x7E02` on the source holds the seat mask it dealt combat damage to.
  Settlement of each combat damage row rewrites the same row, so a second recipient adds a bit.
- **Cast this turn.** Id `0x7E03` on a card holds the seat that may cast it until the turn ends.
- **Once each turn.** An activation key sets bit 15 on the routine id and stores the turn
  number as its value; the sweep frees a key whose turn is not the current one. Loyalty
  abilities share one id for the same purpose.

The turn sweep (`clear_turn_marks`) frees every live per-turn row. When the pool is empty it
tests one bitmap word and emits nothing, so a quiet game pays nothing for it.

## 4. Object-lifetime facts: the facts word

A fact of 8 bits or fewer that lasts as long as its object goes in the facts word, 8 bytes
per slot (5,120 bytes at four seats). Its fields cover alternative cost, cast-from zone,
paid options, colours spent, a seat reference and a 16-bit designation block (monstrous,
unearthed, echo asked and so on). A move from the stack to the battlefield keeps only the
fields marked "carried"; a zone change otherwise gives a new object with a clear word.

None of these is a this-turn fact. They are the answer to "was it cast with a gift", not "did
it attack". Seat-wide facts that last the whole game (turns taken, experience, ring level)
sit in a 16-byte seat facts record. Lands played is a plain byte in the seat record.

## 5. How a condition reads one

<figure class="strip"><ol>
<li><b>Card text</b><span>"the first time you draw each turn"</span></li>
<li><b>Compile</b><span>layout/nth.rs picks DRAWS = id 2</span></li>
<li><b>Program row</b><span>Cond TALLY_NTH, id in the filter slot</span></li>
<li class="hi"><b>Match</b><span>trigger/cond.rs: history[seat][id] equals the value</span></li>
<li><b>Store</b><span>the seat's history row, u16 x 64; the draw's move event adds 1</span></li>
</ol><figcaption>"The first time you draw this turn" compiles to a read of one counter in the seat's history row.</figcaption></figure>

Three condition kinds read history. `TALLY_NTH` is "the nth time this turn". `TURN_HISTORY`
compares a tally with a number ("if a creature died this turn", "if an opponent lost life this
turn"), and `ATTACKED_THIS_TURN` is raid, "at least one" or "none" only. For `TALLY_NTH` the
compiler maps a draw to tally id 2 and a first life gain to id 0, and refuses every other
"each turn" count by name (`engine:nth each turn`, `engine:nth life gain`). At match time the
trigger code reads `history[controller][id]` after the event's own fold, so a first draw sees
a count of 1. A compiled program can also read any id with the `GET_TALLY` opcode, which
bounds-checks the id against 64.

The front end reaches the other two through `Expr::TurnHistory` (one seat's tally, or the sum
over every seat) and `Cond::OpponentHistory` (some opponent still in the game passes a
comparison). `History` names six measures: life gained, life lost, attacked, creatures died,
damage taken and nonland permanents entered. Other shapes refuse by name, for example
`engine:turn history over opponents`.

Per-object marks have their own readers, not a shared expression: `damage_seats` scans the
used link rows for the source, and the cast listing asks `any_mark` for the cast-this-turn id.

## 6. Why these homes

| Fact shape | Home | Why |
|---|---|---|
| Counter per seat, this turn | history row | hot, dense, one sweep clears it |
| Mask per attacker | combat header | already open during combat |
| One object, this turn, any width | per-turn link id | the sweep frees it, no per-object field |
| One object, lifetime of the object, 8 bits | facts word | read without a scan |

The cost of the links choice is a linear scan of used rows on read, which is why a hot read
belongs in a counter or the facts word.

## Coming next

Per-object this-turn marks for saddled, crewed, blocked and became-a-target are in the signed
design as per-turn link ids; none exists on main (the registry holds damage, cast-this-turn,
read-ahead, play-permit and mode marks). Also not built: "spells cast this turn" as a
condition (the cast tally exists, no `History` measure names it), a creature-died count for
one player, and a history read over opponents as a number.

<details>
<summary>Full numbers: byte costs at four seats, read from code</summary>

| Store | Per unit | Count at four seats | Total |
|---|---|---|---|
| History row | 128 B | 4 seats | 512 B |
| Combat attacked mask | 1 B | 4 | 4 B |
| Links pool | 8 B | 320 rows | 2,560 B |
| Facts word | 8 B | 640 slots | 5,120 B |
| Seat facts | 16 B | 4 | 64 B |

</details>

<details>
<summary>Where it lives</summary>

- `crates/gx-state/src/event.rs` (tally ids), `event/emit/seats.rs` (`fold_tally`),
  `event/emit/control.rs` (turn clear), `event/emit/combat.rs` (attacked mask)
- `crates/gx-core/src/marks.rs` (link id registry, `damage_seats`),
  `control/activate/costs/loyalty.rs` (`clear_turn_marks`)
- `crates/gx-state/src/facts.rs` (facts word fields), `docs/hld/layouts/01-slot-facts.toml`
- `crates/gx-core/src/trigger/cond.rs` (`tally_nth`), `crates/gx-compile/src/layout/nth.rs`

</details>
