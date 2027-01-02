# Scenarios and the CR ledger

A **scenario** is a data file, never a test function per case: a header with the
CR ids it proves, a setup, actions at decisions, random results and expected
facts. `gx-scenario` parses it (`dsl`), drives it through an engine (`run`) and
turns every result into one status per CR id (`ledger`). The ledger is the only
measure of how much of the CR gaussian follows, and each id that does not follow
becomes a ticket from one template.

Terms: [glossary](../glossary.md); where this page disagrees, the [lead
decisions](00-decisions.md) win.

## Rules designed here

No CR rule. This topic fixes how every rules doc's *Scenarios* table becomes
files, how a rule's status is computed rather than written by hand, and how a
change picks the scenarios it must pass. It reads the rule maps of every doc in
[rules/](../rules/) for each id's home, the ids at the pin
(`tools/spike/cr-ids.txt`), the `Tape` of [03](03-events-journal.md) for random
results, the `deferred` landing plans of [15](15-everything-in.md) and the
certification of [12](12-state-blob.md)'s differ.

## HLD

### Context

![Context](img/16-context.svg)

`run` calls the rules engine only through the `Engine` trait, so gaussian,
the dry engine and later a reference-engine harness plug in alike. The differ
of [12](12-state-blob.md) will fill the certification column; the slot exists
now and reads `-`. Certification is reported beside status and never changes
it: a rule with only B or C evidence is not `follows`, and status stays
computable from scenarios and mutants alone. Whether a citing scenario makes a
`definition` id follow is settled by the proof rule above: a pass counts only
when a mutant naming the id kills that scenario, so an id no scenario could
fail reads `n/a`.

### Flow: a scenario's lifecycle

![Flow: a scenario's lifecycle](img/16-flow-a-scenario-s-lifecycle.svg)

A fuzz repro is minimised before it is written: the smallest setup and action
list that still differs. Imported cases keep their external case id in the
`source` line, so a re-import replaces rather than duplicates. A converted test
names its old test function in `source test`.

**Vizier provenance.** `source vizier <case-id>` records that a scenario's situation
was taken from a case of the external compliance corpus (the vizier). It is an
extra line beside the one required `source` (a file with only vizier lines has no
source), repeated once per case, and the parse keeps the ids in file order
(`Scenario::vizier`, `vizier_ids()`). The id is one bare word of `A-Za-z0-9._/-`
(path-like, at most 200 bytes, no empty, `.` or `..` segment); a quoted string,
a second word or any other character is a `Problem` at that line. Rule 8 stays
strict: the line is the id and nothing else, with no card name, text or fixture of
the case, and the scenario still re-expresses the situation with its own `def`
cards. The ledger does not carry it: its rows are per CR id, and its TSV is
frozen, so the ids are read from the parse. `vizier` is the only origin of this
form for now; a new origin extends the line when one exists.

### Decisions

<details>
<summary>Full numbers: decisions, 16 rows</summary>

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Case form | one data file per scenario | one test function per case; a table inside Rust | A file is diffable, countable and importable; the ledger reads the citations without compiling anything. |
| File format | line-oriented plain text, one statement per line, parsed by hand | TOML; JSON; a Rust macro | No third-party crate; one fact per line makes a diff name the fact; error lines are exact. TOML cannot hold an ordered mix of actions, random results and checks without nesting. |
| Sections | `[setup]` once, then `[actions]` and `[expect]` repeated in any order | one expect block at the end | Facts checked between actions prove order (119.5 twice in a row; 121.3 before and after the choice). |
| Object names | handles `@name` bound in setup | slot numbers; card names | Slots are engine noise ([12](12-state-blob.md)); a name is ambiguous with copies. A handle holds the setup ObjRef, so `stale @h` proves CR 400.7. |
| Random results | `tape` statements in file order, read by `ChanceSource::Tape` | a seed | A seed replays alike only in one generator ([03](03-events-journal.md)); a tape survives a generator change and an import. |
| Rule-level actions | `op NAME args`: one op as from a resolving effect | a card for every rule | Most rules need an effect, not a card; an op scenario proves the rule before any card that uses it compiles. |
| Directory | `scenarios/<group>/<name>.scn`, group = first cited id's three digits; file stem = `scenario` name | by source; by rules doc | The group is stable across doc splits and merges; a reader finds a rule's cases by its number. The runner rejects a misplaced file. |
| Time limit | a deterministic transition `budget` per scenario (default 10,000); the gate's supervisor kills a process over 2 s | a clock in the runner | The runner reads no clock (clippy bans it); a budget fails the same way on every host. |
| Status rule | `follows` iff at least one passing scenario cites the id, none fails, a four-seat pass exists when the id is multiplayer-sensitive, and a mutation proves the pass: at least one deliberately wrong engine built for that id makes the scenario fail, and that kill's credit goes to the id (one id per kill; see Ledger derivation). A mutant row is either rule-wide (it must kill every passing scenario citing any of its ids) or scoped to named scenarios (the form for a one-guard mutant: it must kill each named scenario on an expectation and credits only those scenarios for the ids they cite). | hand-written status; a pass alone | Computed from results, so it cannot drift; D23 bans `out-of-scope`. A scenario that passes on a wrong engine does not test the rule it cites. |
| Card characteristics | `def` lines in the scenario header, served as the engine's `Program` | a shared table under `scenarios/`; real card definitions | A file stays self-contained and its cards are visible where they are used; invented cards keep real names out; the table needs no compiler front end. |
| Dry runs | `dry` is its own outcome and never counts as a pass | dry counts as pass | A scenario the engine did not execute proves nothing about the rule. |
| Multiplayer list | `scenarios/multiplayer.txt`: ids and three-digit groups | a rule-map column | Adding a column edits every rules doc; the list is one file and grows with [13](13-multiplayer.md). |
| Report | `.spike/ledger.tsv`, generated, never committed; a summary line on stdout | a committed TSV; a published page only | A committed report changes on every merge, so every concurrent change would edit it. TSV sorts, greps and diffs; the review page can render it. |
| Tickets | one template, rendered per id from its row | hand-filed issues | Every ticket carries the rule id, home, mechanism, rule-map line and scenarios; filing is then mechanical. |
| Affected scenarios | changed paths to modules, modules to ids by home, ids to citing scenarios | run all | Keeps the gate proportional to the change; a rules-doc or scenario edit selects its own cases. |
| Red-first proof | a change's new scenarios run on the engine with its production paths at the base (`tools/ci/redfirst.py`); at least one must fail on an `[expect]` fact. The guard: each scenario the change adds must fail on the base engine on an `[expect]` fact, or fail on one under a mutant the change introduces or names (a CamelCase name on the added or context lines of its diff under `run/engine/mutant/`, run on the head build); a scenario-only change needs that kill for every added scenario | harness mutants only; reviewer judgement | A harness mutant proves a scenario is wired to the rule, not that it needed the production change; running on the base engine catches vacuous and happy-path-only scenarios automatically. The guard closes the scenario-only path: a new scenario that an old rule-wide mutant already kills adds a citation, not a proof. It costs one more `gx-ledger` build on the pull request (about 50 s today) and runs only when the change adds a scenario. To guard a new scenario with an existing mutant, add its stem to that mutant's `SCOPED` row. |

</details>

## LLD

### Data

**Grammar.** Tokens are words split on spaces and tabs, double-quoted strings
(escapes `\"` and `\\`), and `#` comments outside strings. One statement per
line; blank lines are free; CR LF reads as LF. In the grammar below, `SEAT` is
`p1` to `p8`, `@h` is `@` then `a-z 0-9 - _`, `ID` is a CR id in form.

```text
file      := header "[setup]" setup* body*
header    := "scenario" NAME                      required, first statement
           | "cites" ID+                          required, repeatable
           | "source" SOURCE                      required, once
           | "source" VIZIER                      zero or more, beside the one SOURCE
           | "seats" 2..8                         required
           | "format" NAME                        default duel
           | "start" ("play" | "game")            default play
           | "budget" N                           default 10000 transitions
           | "tag" NAME+
           | "def" STR DEFWORD+                   the card table, repeatable
DEFWORD   := TYPE | SUPERTYPE | P "/" T | "ability" STR | "cost" MANA
           | "target" TKIND | "where" WHERE | "does" STR
           | "x" | "modes" N | "divide" N | "filter" STR
           | "activated" ACOST STR ("adds" MANA)* AWORD*
           | "triggered" EVENT ["this" | "another"] STR
           | "triggered" "nth-each-turn" N ("draws" | "gains-life" | "creates-token") "you" STR
           | "keywords" KEYWORD+
           | "aura" | "equipment" | "equip" MANA
           | "colour" COLOUR+ | "protection" COLOUR+ | "mana-choice" COLOUR+
           | "chooses-colour"
           | "spend-only-subtype" STR | "spend-only-subtype-ability" STR
           | "landwalk" BASIC
           | "subtype" NAME | "static" SUBOP NAME SCOPE
           | "static" ("pump" "+P/+T" | "grant" KEYWORD) SCOPE
           | "token" (N | "x") STR
           | "back" STR | "half" STR | "layout" WORD | "control-enchanted"
           | "loyalty" N | "defense" N
           | "enters-choose-type" | "enters-choose-colour"
AWORD     := "cost" ("sacrifice" ("this" | N STR) | "discard" N [STR]
           | "pay" "life" N) | "as-sorcery"
           | "activate-only-if-controls" N STR
           | "activate-only-if-controls-either" N STR STR
           | "activate-only-if-exiled" N
TKIND     := player | creature | permanent | spell | any
           | player-or-planeswalker | graveyard-card
WHERE     := you-control | opponent-controls | you-own | another
           | "power<="N | "power>="N | "subtype" NAME | "not-subtype" NAME
           | commander | not-source-card | source-card | same-name
SUBOP     := add-subtype | remove-subtype | set-subtype
SCOPE     := this | attached | yours | others-yours | opponents | all
           | self | creatures | your-creatures | other-creatures
COLOUR    := W | U | B | R | G
KEYWORD   := a 02-signature `[[keyword]]` name, `_` written `-` (first-strike)
ACOST     := MANA and "{T}" symbols, in any order
TYPE      := artifact | battle | conspiracy | creature | dungeon | enchantment
           | instant | kindred | land | phenomenon | plane | planeswalker
           | scheme | sorcery | vanguard
SUPERTYPE := basic | legendary | ongoing | snow | world
SOURCE    := "cr-rule" ID | "cr-example" ID | "ruling" STR
           | "import" STR | "fuzz" STR | "test" STR
VIZIER    := "vizier" VID                          an extra provenance line, see below
VID       := [A-Za-z0-9._/-]{1,200}, no empty, "." or ".." segment
setup     := "life" SEAT INT | "rad" SEAT N
           | "card" SEAT ZONE STR ["x" N] ["as" @h] FLAG*   library cards top first
           | "commander" SEAT STR [ZONE] ["chooses" COLOUR+] ["as" @h]   command zone by default; the choice joins its identity (CR 903.4b)
           | "turn" SEAT STEP ["number" N]
           | "priority" SEAT
           | "mana" SEAT MANA                     units in the pool; {N} is N colourless
           | "shield" SEAT ("all" | N) ["once"]   a damage prevention shield on a seat (CR 615.7); "once" ends at its first use (CR 615.8)
           | tape
FLAG      := "tapped" | "face-down" | "sick" | "counter" KIND N | "controller" SEAT
           | "damage" N | "deathtouched" | "token" | "attached" @h
body      := "[actions]" (action | tape)* | "[expect]" expect*
action    := SEAT VERB ARG*
VERB      := pass | play | cast | activate | choose | attack | block | order
           | keep | mulligan | concede | pass-to | op
ARG       := @h | SEAT | INT | WORD | STR | MANA          MANA: {2}{G}{W/U}
tape      := "tape" ( "coin" ("heads"|"tails") | "die" SIDES V | "pick" BOUND V
           | "shuffle" SEAT POSITION+ | "seating" SEAT )
expect    := "life" SEAT INT | "count" SEAT ZONE N | "zone" @h ZONE
           | "stale" @h | "live" @h | "events" KIND N
           | "decision" SEAT DKIND [STEP] | "decision" "none" | "pool" SEAT N
           | "lost" SEAT | "alive" SEAT | "tapped" @h | "untapped" @h
           | "counter" @h KIND N | "damage" @h N | "power" @h INT
           | "toughness" @h INT | "loyalty" @h INT | "defense" @h INT
           | "tape-empty"
           | "mode" @h N | "share" @h I N | "library" SEAT @h+
           | "picked" (@h [N] | "hidden")* | "picked" N+
           | "attacking" @h | "blocking" @h | "blocked" @h | "out-of-combat" @h
           | "banded" @h | "unbanded" @h
           | "castable" @h | "not-castable" @h
           | ("offered" | "not-offered") OFFER | "poison" SEAT N | "rad" SEAT N | "energy" SEAT N
           | "cmd-damage" SEAT @h N
           | "attached" @h @h | "unattached" @h | "controller" @h SEAT
           | "winner" (SEAT | "none")
           | "deck" SEAT VERDICT
           | ("subtype" | "not-subtype") @h NAME
           | "chosen-type" @h NAME | "chosen-colour" @h COLOUR
           | "token" @h STR                     names @h, see below
VERDICT   := legal | size | copies | identity | chosen | commander
OFFER     := "attack" @h (SEAT | @h) | "block" @h @h | "activate" @h [N]
           | "target" @h | "choose" (SEAT | @h | "done" | NAME)
           | "amount" (N | N ".." N)
DKIND     := priority | choose | trigger-order | attackers | blockers | mulligan
ZONE      := library | hand | battlefield | graveyard | stack | exile | command
STEP      := untap | upkeep | draw | main1 | begin-combat | attackers
           | blockers | damage | end-combat | main2 | end | cleanup
```

`token @h "NAME"` names a token an earlier action made: it binds `@h` to the newest token on the
battlefield that no handle names and that `NAME` describes now, `"P/T"`, `"P/T Subtype"` or
`"Subtype"` (CR 111.1), and differs where there is none. `await` in `[setup]` needs the token's face
when the board is set up and refuses without it; this line asks after the fact, so a board whose
token-making ability is switched off differs on it.

`KIND` is a counter's name as the rules write it (`+1/+1`, `-1/-1`, `stun`), or a name
the scenario's setup gives to a kind of its own. An `expect` line with any other name
fails at its line, for a count of 0 too: a misspelled kind is 0 in every engine.

Each verb has a fixed argument shape: `play @h [face N]`; `cast @h` then key and value
pairs (`mode`, `x`, `target`, `divide`, `pay`, `face N`, `as half|inset`);
`activate @h [ability N]` then `target`, `sacrifice @h`, `discard @h` and `pay @m` pairs;
`choose target SEAT|@h`;
`attack @h SEAT|@h` or `attack done`; `attack band @h` or `attack band done` (the band choice, 508.1e); `block @h @h` or `block done`; `pass-to
SEAT STEP`; `op NAME` with `NAME` in UPPER_SNAKE from `gx-prog::op`. `op NAME @a
@b ...` (two to six handles and nothing else) runs the op once per object inside
one event batch (`BATCH_OPEN` to `BATCH_CLOSE`, [03](03-events-journal.md)).

<details>
<summary>What each verb does, from cast to concede: 8 paragraphs</summary>

`cast @h` answers the priority decision with that cast, then each decision the
cast poses, in the order the Cast frame poses them whatever the order of the
pairs: each `mode N` (a several-mode spell takes one per mode, and `mode done`
ends its choice before its most) and `x N` (601.2b), each `target SEAT|@h` (601.2c; `target done` leaves the rest of an "up to" word unchosen), `divide A B
...` (one share per target, the last included, 601.2d), and `pay @h [N]` for
each mana ability, ability N of `@h` (default 0), activated in the mana window
(601.2g, 605.3a). When the window still offers `DONE` after the last `pay`, the
cast answers it and pays from the pool (601.2h).

`activate @h [ability N]` activates ability N (default 0) of `@h` at priority,
as a mana ability or onto the stack as the engine lists it (602.2, 605.3b),
then answers each `target SEAT|@h` pair (602.2b, 601.2c) and each `sacrifice
@h` or `discard @h` pair, the object chosen for a cost part, in the order the
Activate frame asks (targets first, then the cost parts); a `pay @m` pair activates
the mana ability of `@m` in the activation's mana window, and the `sacrifice @h` or
`discard @h` after it is that mana ability's own cost (601.2g, 605.3a). `choose target
SEAT|@h` answers a triggered ability's target decision as it is put on the
stack (603.3d); the code is the slot + 16, as a cast's target. `attack
@h SEAT|@w` answers the declare attackers decision with that creature attacking
that seat or planeswalker (508.1a, 508.1b); `block @b @a` answers a defending
seat's declare blockers decision with `@b` blocking the attacking `@a` (509.1a).

`attack done` and `block done` finish the seat's declaration while the frame
still poses one; a frame with no creature left to declare finishes by itself, so
a `done` there is refused, and a first `attack done` declares no attack (508.8).
Defending seats declare in turn order from the active seat; one with nothing to
declare is not asked. `attacking`, `blocking` and `out-of-combat` read the
card's combat status wherever it is now (a card that left the battlefield is out
of combat, 506.4); `banded @h` and `unbanded @h` hold for an attacker in a band or in none (702.22c); `blocked @h` holds for an attacker blocked this combat, even
with no blocker left (509.1h).

`castable @h` and `not-castable @h` step to the pending decision and check
whether its legal list holds casting the card's one face from its hand or the
command zone (307.1). For a card elsewhere, or with more than one way to cast it
(split, modal, adventurer, prototype, omen, room, bestow), the line is an error:
it names no action code that could be listed. Name the way with `castable-face`,
`castable-yard`, `castable-turn`, `castable-impulse`, `castable-as` or
`offered cast @h as flashback`. `offered OFFER` and
`not-offered OFFER` do the same for an attack (`attack @h SEAT|@w`), a block
(`block @b @a`), an activation (`activate @h [N]`, as a mana ability or onto
the stack), an entry of the pending mode decision (`mode N` or `mode done`,
601.2b), a candidate of the pending target decision (`target @h`, the
card where it is now, a spell on the stack included), a candidate of the
pending choice (`choose SEAT|@h`) or finishing that choice with the picks made
so far (`choose done`, as a search that finds nothing, 701.23b) or giving a payment up
(`choose abandon`, 601.2h, 734.1), so a scenario proves what
a keyword or summoning sickness allows (302.6, 702) and which objects a spell
may target (115.1, 115.5: `not-offered target @h` of the spell itself).
A `SEAT` after `choose`,
`choose target` or `offered choose` means that player, however the question numbers its
answers: a choice of a defender (508.4) lists the attacking player's opponents, so its
numbers are not the seats. `choose @h` names a planeswalker or battle there. A question
whose answers are neither players nor defenders refuses the line; the harness never guesses.
The other way round, a question for a player, an object, a target or a defender refuses `yes`,
`no` and a bare number, which would pick an answer by its place (`no` is 0, the first player);
the refusal says which name the number stood for.
A copy of a spell gets its name from the setup word `await-spell-copy @h @orig` (707.10), as a
token copy does from `await-copy`.
`offered amount LO..HI` holds when the amounts the pending choice lists (its
`CHOOSE | n` entries) are exactly `LO` to `HI`, as a combat damage division's
ask (510.1c, 702.19b); `offered amount N` and `not-offered amount N` check one
amount, and a range takes `offered` only (`run::engine::observe::amounts`).

`deck SEAT VERDICT` judges the seat's deck, its `commander` lines and every
`card` line it owns, with `gx-prog::format::check` against the scenario's
format row: `legal`, or the first failure as `size`, `copies`, `identity`,
`chosen` or `commander` (CR 903.4b, 903.5a to 903.5c). Its facts come from the
card table: the name, colour identity from `colour`, kinds from `legendary`,
`creature` and `basic`, and the pre-game colour choice of a `chooses-colour`
commander; it is computed once at setup (`run::engine::deck`).

`poison SEAT N` reads the seat's poison counters (120.3b), and `winner SEAT` or
`winner none` the seat header's winners once the game is over (104.2a; none is a
draw, 104.4a). `concede` takes the seat out of the game at once, whatever
decision is pending (CR 104.3a), through `gx-core::control::game::leave`: its
objects leave in the same batch (800.4a), and `GameOver` joins it when at most
one seat remains (104.2a, 104.4a). `pass-to SEAT STEP` answers each pending
priority decision with `pass`, whoever holds it, until priority in that step of
that seat's turn is pending; any other decision on the way refuses the action,
so a scenario declares its attackers and blockers itself. `pass-to SEAT empty` passes the same way until the stack is empty and SEAT holds priority (a choice on the way ends it, for the scenario to answer; a game that ended ends it too).

Event kinds are 03's names (`ZoneMove`, `LoseLife`); `events` counts them from
the first action.

A `commander` line marks its card with `Designate` (`designation::COMMANDER`, so
the owner's `cmd_card` is set through `emit`); a colour it `chooses` before the
game rides in the same mark's identity bits and joins the owner's identity
(CR 903.4b). Its handle follows the card
through zones, as the designation does (CR 903.3), so a scenario can cast a
commander again after it returned. `cmd-damage SEAT @h N` reads the seat's
damage-matrix cell for that commander (CR 903.10a). A four-seat Commander game
start is `format commander`, `seats 4`, `start game`, four `commander` lines,
the decks as `card ... library`, and `tape shuffle` and `tape seating` for the
start; it runs `gx-core::control::commander::start`. A `tape shuffle` names at least
one position, so an empty library's shuffle reads no tape result and has no tape
line.

</details>

#### Card table

A `def` line gives an invented card name (never a real one) its
characteristics, and `CoreEngine` serves the table as its `Program`
(`run::engine::program`), so `chars`, filters and `cast` read them: card types
and supertypes in the 02-signature bit order, printed power and toughness, and a
stub ability by its stub name (`gx-view` `repl_index::stub`,
`trig_index::stub`): the card then takes that stub's id, so one stub ability
belongs to one `def`.

`effect pump +P/+T|grant KEYWORD|control SCOPE eot|eoc` (w7-effect): one continuous effect the def's spell makes (CR 611.2), until end of turn (`eot`) or until end of combat (`eoc`, CR 500.5a), SCOPE `target` (target 0), `each-yours` or `each` (the def's first `filter`, locked as it resolves, 611.2c). With no `does`, the routine is generated: `ADD_EFFECT` on `r0`, or a `FOR_EACH_OBJ` fill of `s0` then `ADD_EFFECT`. Mutants: `EffectNeverEnds` (611.2a), `EffectSetNotLocked` (611.2c), `PumpIgnored` (611.2), `EocIsEndOfTurn` (500.5a).

An instant or sorcery is a spell row: `cost` in pips, `target` specs in order (a
player; a creature or any permanent on the battlefield; `spell`, an object on
the stack) and its effect in `gx-prog::op` assembly, statements split by `;`.
A permanent card with a `cost` and no other spell word is a permanent spell:
it is cast like one and resolves onto the battlefield (CR 608.3), and
`keywords flash` gives it instant timing (702.8a). `back "N"` names another
def as the card's face 1 (a double-faced card's back, an Adventurer's inset),
`half "N"` twice names a split card's halves (faces 1 and 2), and `layout W`
(`split`, `transforming`, `modal`, `adventure`) is the card's 02-card-def
layout, which says which faces a cast offers. A cast names its face with
`face N` and its mode with `as half` or `as inset`. A handle whose card was
drawn or returned to a hand, cast, went on an adventure, or was put onto the
battlefield follows the card to the hand, stack, exile or the battlefield for
`cast`, `play`, `activate`, `pay` and `target` (and onto the battlefield for
`attack` and `block`); the card a `cast` or a `play` names also follows into a
graveyard (a milled card a permission offers); a card in any other zone is gone. A card no `def` names has a
blank face, as under `NoProgram`. `keywords K...` sets the face's printed
keyword bits (02 "Keyword bits"), which `chars` copies at layer 0, so combat,
damage results and `exec` read them.

<details>
<summary>More def fields: set registers, x, modes, activated abilities, counters: 3 paragraphs</summary>

A def's effect text that names set registers (`s0` to `s5`) gets that many in
its routine's `regs` high nibble, so its `Resolve` frame carries the set tail
its set ops write. A spell row may also have `x` (its cost has `{X}`, announced
at 601.2b and read by `ctx.x` at resolution), `modes N` (one of N modes
announced first; with `modes-pick MIN MAX` from MIN to MAX of them, each once,
and with `surcharge MANA` that cost more for each mode past the first, CR 700.2,
702.120a; `modes-chosen-by another`: another player chooses them, the caster picking which when there are several, CR 700.2e), `divide N` (N divided among its targets, at least one each) and
`up-to` after a `target` (that target may be left unchosen, CR 601.2c); `word` after a
later `target` makes it a further place of the word before it (a place differs from the word's earlier
ones, and an unchosen place leaves the rest unchosen), and `x-count` after a `target` makes it a
place of a word of exactly the announced X (CR 107.3a).

`activated ACOST "ASM"` gives any def an activated ability, in printed order:
its mana cost, `{T}`, its effect, and one constant `kI` per `adds MANA` (a mana
word of one type, for `ADD_MANA`). Its mana-ability bit (605.1a) is computed: an
`ADD_MANA`, no target, and no `DRAW`, `MILL`, `SHUFFLE` or `SEARCH`. A def with
no `activated` line has no abilities, and `activate` on it is `not-impl`, on the face the
engine reads (a back face, a copy's card); an index past it is a `fail`. `mode
@h N...` and `share @h I N` read the stack object the handle's card became (the
mode mask is exactly the bits N named; target I's share), and `library SEAT @h...` holds when
the library's top cards are those cards, top first. `picked @h... hidden...` reads
the open APNAP round at the pending decision as its seat sees it (`gx-view::seat_view::round_picks`):
a handle for each pick the seat knows, `hidden` for a card 101.4a leaves face down, and no fewer
or more picks than the round has made (CR 101.4b). Where the picks are votes `N` is how many the
object has, and `picked N...` reads how many votes each word has, in the order of the options (CR 701.38).

Object counter kinds `+1/+1`, `-1/-1`, `loyalty` and `defense` are the ids the
state-based checks read; a keyword's word (`flying`, `first-strike`) is a
keyword counter kind, id `KEYWORD_FROM` plus its bit, which layer 6 grants as
that keyword (CR 122.1b). `loyalty N` on a planeswalker def and `defense N` on
a battle def set the face's entry counters (`Program::entry`, CR 209.1, 210.1,
306.5b, 310.4b). A permanent created in `[setup]` before the `turn` line is not
summoning sick; the `sick` flag makes it so (302.6).

`aura` (an enchantment) and `equipment` (an artifact) set the face's attachment
kind (CR 303.4, 301.5); an Aura may have `cost` and `target` like a spell, and
its target's card types are its enchant restriction (303.4a). `equip MANA` adds
an equip ability after the `activated` ones: that cost, sorcery timing, one
target creature its controller controls, effect `ATTACH_TO ctx.self, r0`
(702.6a). `colour C...` sets the face's colours and `protection C...`
protection from those colours with the protection keyword (702.16a);
`landwalk T` (T one of Plains, Island, Swamp, Mountain, Forest) gives the
face landwalk for that basic land type with the landwalk keyword (702.14a).
`mana-choice C...` adds, after the `activated` and `equip` abilities, one mana
ability per colour in W U B R G order, each `{T}`: add one mana of that colour,
so the player chooses the colour by choosing the ability (106.1, 605.1a; 05
"Mana potential"). `spend-only-subtype "S"` adds one mana ability after them,
`{T}`: add `{W}`, spend it only to cast a spell of subtype `S` (106.6, 205.3):
its unit carries the class `64 + k` of its row in the program's table
(`Program::mana_only`, one row for each `spend-only-subtype` name), so it pays a
spell of that subtype and never an ability; the row of `spend-only-subtype-ability "S"`
also pays an ability whose source, on the battlefield, has subtype `S`. The setup
flag `attached @h` attaches the card to a permanent bound on an earlier line
through an `Attach` event (701.3a); `attached @a @h` holds when the card `@a` is
now attached to `@h`'s live object, `unattached @a` when it is attached to
nothing live.

`control-enchanted` gives an Aura a static ability, a layer-2 part "the
effect's controller controls the enchanted permanent" (613.1b, 303.4m).
`cost` alone makes any card a spell: a permanent with a cost and no effect is a
permanent spell (110.4), and a card set up on the `stack` resolves with its
def's spell routine, under the `controller` its flag names (110.2a).
`controller @h SEAT` reads the store's controller of the card wherever it is
now, so it proves the store follows layer 2 (06 "Control follow").

</details>

<details>
<summary>Costs, targets of abilities, filters and subtypes: 4 paragraphs</summary>

After an `activated` word, `cost sacrifice this`, `cost sacrifice N "F"`,
`cost sacrifice-another-as-x "F"`, `cost discard N ["F"]` and
`cost pay life N` and `cost pay energy N` are its cost parts past mana and
`{T}` (CR 602.2b, 118.3), in printed order: `gx_prog::spell::Leg`s of
`Ability::costs`, paid at the Activate frame's cost stage (701.21a, 701.9a,
119.4). A chosen part is one decision per object, answered by the
`activate` pairs above. A part chooses 1 to 15 objects and an ability has at
most 15 parts: the Activate frame counts both in four bits, so the parser
refuses more at the `def` line. `as-sorcery` gives the ability sorcery timing
(602.5d). `cost sacrifice-another-as-x "F"` is exactly one permanent other
than the source, and its power as it is sacrificed is the ability's X
(`leg::SACRIFICE_OTHER_POWER`, CR 400.7j, 608.2h, 107.1b).

A `target` or `where` word after an `activated` or `triggered` word belongs
to that ability (CR 115.1c, 115.1d); before any ability word, to the spell.
`triggered nth-each-turn N draws|gains-life|creates-token you "ASM"` is "the
Nth time each turn you draw a card, gain life or create a token" (CR 603.2, `1`
for "the first time"): the engine's draw tally counts one per card (121.2), its
life tally the points of each gain (119.9) and its token tally one per token
created (111.2), so only those events take the count, and the phrase
takes no `batch`, `this` or `from` word. The mutant `NthCountsAll` drops the
count, so every occurrence fires the trigger.
`any` is a player, or a creature, planeswalker or battle (115.4);
`player-or-planeswalker` a player or a planeswalker; `graveyard-card` a card in
its owner's graveyard, so a `where` word names whose. `where you-own` is the
owner patch (108.3), `where another` the source atom (`NE`: not the ability's
source), `where not-source-card` the source-card atom (`NE`: not the card the
source became, in whatever zone it is now; 400.7e, 603.6c), `where source-card` its
`EQ` (the card itself, a filter word of a loop over a zone; 400.7, 603.10a), `where same-name`
the source's own name (201.2a, 201.5), `where subtype NAME`
and `not-subtype NAME` the subtype atom, `where commander` the commander atom
(CR 903.3: the seat's designated card, never a token or a copy of one, 903.3a).
`target spell` is a spell or ability on the stack, never the one targeting
(115.5). One
filter takes one patch word and at most four atoms, three on an ability's
target (the mutant `SourceNeverTarget` adds one there); the parser refuses more
at the `def` line.

`filter "WORDS"` appends one encoded filter (`Filter::encode`, 02 "Filters in
routines") to the constant pool of the same routine, after its `adds` words,
in a slot of `MAX_WORDS` (45) words padded with zeros: the first filter of a
routine with no `adds` is `#0`, the second `#45`, the operand of
`FOR_EACH_OBJ` and `COUNT`. A mutant that shortens one filter moves no other. Its words are card types (all required) and the
`where` words above, with the battlefield as its zone literal.

`subtype NAME` gives the face a subtype (at most four, CR 205.3a);
`static SUBOP NAME SCOPE` a static ability with one layer-4 part that adds,
removes or sets that subtype for its scope (613.1d). Subtype ids are numbered
from 1 in the order the scenario first names them, one table per scenario, as
the compiler numbers a program's. `subtype @h NAME` and `not-subtype @h NAME`
read the live permanent's subtypes after layer 4. `static pump +P/+T SCOPE`
gives a static ability one layer-7c part (613.4c) and `static grant KEYWORD
SCOPE` one layer-6 part (613.1f). `static pump-per WHAT [yours|opponents]
[in-graveyards|plus-graveyards] SCOPE` gives +1/+1 per object a count names
(613.4c, 107.1a): a card type on the battlefield, or with `in-graveyards` the
cards of every graveyard, or with `plus-graveyards` both — the words
`cda-pt-count` (a counted size, 604.3a) takes as well. The scope is the
source (`this`, `self`), the object it is attached to (`attached`, 301.5f, 303.4m), or creatures: its
controller's (`yours`, `your-creatures`), its controller's but itself
(`others-yours`), an opponent's (`opponents`), every one (`all`,
`creatures`) or every one but itself (`other-creatures`).

`token N "NAME"` gives the spell the effect "create N tokens" (1 to 16;
`token x "NAME"` creates X, CR 107.3): each a new object with the
characteristics of the def NAME, which takes a reserved card id below the
stub range, created in one batch by the spell's controller, who owns and
controls it (CR 111.1, 111.2, 111.3, 701.7a). It replaces the spell's
`does` routine, as `gx-compile` compiles a token-making effect.
`token own "NAME"` only binds the def as a token face (the same reserved card
id) and keeps the spell's `does` routine, so that routine can make the token
with an op of its own, such as `CREATE_TOKEN_SIZED` (a size read once from a
register, CR 111.3).

</details>

#### Oracle faces

`def "N" oracle ID` makes the card of Oracle id `ID` (the pinned oracle-grammar
release) the def of the invented name `N`: the card's types, cost, power and
toughness and abilities all come from the card, so the def takes no other word
(one is `Invalid`). The point is the rules the card-text reading decides at
compile time (trigger limits, colour identity from text, characteristic-defining
abilities, keyword shorthands, linked abilities): a hand-written def never runs
`gx-front` or `gx-compile`, so it cannot prove them.

- **Input: lookup by Oracle id.** A face record inline is not possible: the front
  end's refusal check (`lower::judge`) needs the release's schema, which the
  repo does not vendor, and skipping it would let a scenario play a card the
  real pipeline refuses. So `run::engine::oracle` opens the release once per
  process (`ogram::default_dir`), then for every oracle def calls
  `Index::lower_one` (which re-reads the face and judges it, the real lowering,
  every time) and builds the program with `RealBook::of`, the program real games
  run. The name stays invented; never write a real card name in a scenario.
- **All or nothing.** If any def is an `oracle` def, every def must be one
  (else `Invalid`, with the reason). A card name with no def still gets a blank
  face, as before; a name with no def that a card is printed with is an error of
  the card-data check `stand_in_names`, since the line would mean that card and get
  none of it. The game's program is then `Prog::Real`, not
  `ScenarioProgram`.
- **Card ids.** An oracle def's card id is its row + 1 for every copy (copies
  share an id, as in a deck); a name with no def gets an id past every row,
  token faces included.
- **No release.** The outcome is `NotImpl`, with a reason naming
  `.cards/oracle-grammar` (the ledger counts it as dry, never a pass). With
  `GX_ORACLE_REQUIRE` set it is a refusal, as for the other card-data tests. An
  Oracle id the index lacks, or a lowering or compile error, is a refusal, never a
  blank face.
- **Compile toggles.** `gx_front::toggle` and `gx_compile::toggle` hold test-only
  wrong compiles: `toggle::on("name")` guards a one-line wrong branch in the
  producer. They are live only in debug builds or with the `toggles` feature
  (`gx-scenario` enables it); in a release build `on` is the constant `false`.
  The switch is thread-local and set only around the oracle build
  (`toggle::with`), so a run is deterministic and tests do not see each other's.
  Each mutant of the `cr_compile*` groups names its toggle
  (`Mutation::compile_toggle`).
- **Engine points.** `gx_state::mutant::on("name")` guards a one-line wrong
  branch in `gx-state`, `gx-view` or `gx-core`. A group file with the `+ POINTS`
  mark declares a `POINTS` table naming the point each variant turns on
  (`Mutation::engine_point`; `None` for the real engine and for other groups), and
  `CoreEngine` runs each `Engine` call (`setup`, `tape`, `apply`, `observe`,
  `open_decision`) and `views_off_rebuild` inside `gx_state::mutant::with`, so a
  point is on for that call only, on that thread. Points are live only with debug
  assertions; in a release build `on` is the constant `false` and `with` just runs
  its closure, so bench rows do not move. Where one engine part would repair what
  another's point breaks, it stands down for the named points (`mutant::one_of`): the payment
  judge does for the points of the walk over the sources (`question::ask`). The scoped check
  panics ("engine points are compiled out") rather than pass when it runs in a release build. The groups
  so far: `eng_faces` (the face question of a cast made by a resolving effect) and `eng_backfill` (the commander return that is not recorded, CR 903.9a, and the hone count forced to one, CR 122.1j). A static check (`tools/static/mutant_points.py`, in the gate's static group) requires every `on(..)` site to have its `POINTS` row and a literal name, and a release-binary scan after the bench regression step requires that no point name survives in the measured `gx-bench` binary; `gx-ledger` refuses a point that is compiled out.

Every switch of either kind that a crate reads is named by a wrong engine or by a
test (`gx-state`'s `wrong_switches`): one that nothing turns on proves nothing.

Template for a compile-time rule: one scenario on a real card by Oracle id, and
one compile toggle (a one-line wrong branch in `gx-front` or `gx-compile` behind
`toggle::on("name")`) as a `SCOPED` mutant row of a `cr_compile*` group (variant,
`toggle` arm, row, `HOMES`). The ledger proof rule is unchanged: the mutant must
fail the scenario at an `[expect]` fact.

Template for a rule proven by an engine point: one scenario, and one point (a
one-line wrong branch behind `gx_state::mutant::on("name")` at the rule's site in
`gx-core`, one name and one site) as a variant of a `+ HOMES + SCOPED + POINTS`
group: the variant, its `POINTS` row, its `SCOPED` row (CR ids the scenario cites,
the stems that must fail) and its `HOMES` row. `CoreEngine` scopes the point with
`with` for each engine call, and the `LIVE` guard in `corpus/scoped.rs` keeps a
release build from passing the row. The proof rule is unchanged: the mutant must
fail the scenario at an `[expect]` fact.

An interaction template's own engine point, one that only its generated cases kill
(#6485), is a variant with its `POINTS` and `HOMES` rows and no `ALL` or `SCOPED`
row: both rows need a tracked scenario that fails on it, and a generated case is not
tracked and feeds no ledger. The template's `Spec::wrong` names it instead
(`tests/groups.rs` accepts either), and `Mutation::by_name` finds any declared
variant, so `gx-ledger --mutant NAME --files ...` runs it like any other. No tracked
scenario backs such a point, so `tests/template_own_kills.rs` does: with the card data, every
variant that only a template names must be killed by one of that template's cases (passing on
the real engine, failing under it at an `[expect]` fact; a misfit is not a kill), or the test
fails. Without the release it skips and says so.

#### Stall repros from saved state

A capacity stall is a property of a game, so a scenario cannot hold it. The
`stall_repro` test of `gx-bench` (`crates/gx-bench/tests/stall_repro.rs`)
keeps each stall the four-deck soak found as a file: the state blob
([12](12-state-blob.md)) of the store at the decision just before the stall,
that decision (seat, kind, legal-list length) with the answer the game gave,
and the Oracle ids of the program's cards in card-id order
(`stall_repro/blob.rs`, magic `GXSR`). The file holds no card name, and its
name carries the fingerprint of the card pool it was recorded on.

- **The gate** (`the_stalls_replay_from_state_blobs`) decodes the store, links
  a program of those Oracle ids alone, checks that the decoded store poses the
  recorded decision, applies the recorded answer and expects the recorded
  outcome, twice, for determinism. It reads no deck list, no stand-ins and no
  seed, so a card change elsewhere in the four decks cannot move it.
- **A file this build cannot read** (another store schema or file format, a
  truncated file, a blob that does not decode, cards that no longer link or
  take the recorded ids) fails the gate, never a silent pass. The file keeps the `IR_VERSION` (a hash of the gx-ir
  sources, [02](02-ir-program-filters.md#ir-version)) it was recorded at as
  information only: the program is rebuilt from the Oracle ids by this build's
  compiler, and a moved outcome names the version change.
- **No recorder.** The sweep that cut the files from seed games played them
  through `play` and is gone with it (#5091); `pair` names a stalling game by
  seed and rotation, and a recorder on its game is left. After a layout change
  the files are migrated (`tools/bench/stall_repro_migrate.py`), not cut again.

#### Decisions

`decision SEAT DKIND [STEP]` steps the game to its pending decision,
entering the turn at a written position as the next verb would, and checks who
answers it, its kind and, when given, the step of the turn; `decision none` holds
when the game is over. A run whose last action leaves a decision other than
priority open, with no `decision` expectation after that action, fails at line 0:
an open choice proves nothing about what follows it.

#### Engine-only scenarios

A scenario whose actions are only `op` lines and passes proves the op, not that a
player can reach it. It carries the header line `engine-only "reason"` (once, a
non-empty quoted reason), or is listed in `scenarios/engine-only.txt`, the frozen
list of the files that were that way when the check came in. The corpus test
(`tests/corpus/engine_only.rs`) fails an unlisted file with no reason, a listed
file that is no longer only ops (stale) and a listed file that has a reason. The
list only shrinks: convert a file to a cast or an activation, then delete its line.

#### Scenarios that prove less than they say

The corpus test (`tests/corpus/proves.rs`) fails a scenario that does not pass on the
real engine (`not-impl` included: the run stopped early) and one with no `[expect]` fact
after its last action, which could then do anything. The gaps known when the check came
in are listed in the test with their issues; the list only shrinks, and a listed gap
that no longer happens fails until its line is deleted.

#### AST (`dsl`)

`Scenario { name, cites, source, vizier, seats, format, start, budget,
tags, engine_only, defs, setup, steps }`, where `setup` is `Vec<Lined<Setup>>` and `steps` is
`Vec<Lined<Step>>` with `Step` one of `Act(Action)`, `Tape(TapeEntry)` and
`Expect(Expect)`. Every node keeps its line; a `Problem { line, msg }` is the one
error type, line 0 for a whole-file fault.

**Layout.**

```text
scenarios/
  multiplayer.txt                 ids and groups needing a four-seat pass
  BUILD.bazel                     filegroup corpus (Bazel data)
  101/apnap-each-player-sacrifices.scn
  119/set-life-is-gain-or-loss.scn
  121/draw-from-empty-library.scn
  400/moved-object-is-new.scn
```

**Report.** `.spike/ledger.tsv`, one header and one line per id in CR order:

<details>
<summary>Full numbers: AST (dsl), 9 rows</summary>

| Column | Holds |
|---|---|
| `cr` | the id |
| `status` | `follows`, `partial`, `not-impl`, `n/a` or `deferred` |
| `home` | the first `gx-crate::module` of the rule-map home, or `none` |
| `mechanism` | the rule-map mechanism |
| `pass`, `fail`, `dry` | citing scenarios by outcome; `dry` counts `not-impl` runs too |
| `four_seat` | `yes` (a four-seat pass), `needed` (multiplayer, none yet) or `-` |
| `cert` | `A`, `B` or `C` from 12's differ; `-` until it lands |
| `scenarios` | citing scenario paths, comma-separated, or `-` |
| `credit` | on a `follows` row `fixture only` (no proving wrong engine alters a production line), `shared kill` (a proving kill also credits another id) or `switch-off only` (every proving kill switches its rule off); `shared mutant` on a `partial` row only a shared row's kill reached; else `-` (an edge proof) |

</details>

**Ticket template** (`ledger::ticket`), for every row that is neither `follows`
nor `n/a`:

```text
title: CR <id>: <status> in <module>
labels: area/<crate>, ledger/<status>
Rule: CR <id>
Home: <rule-map home cell>
Mechanism: <mechanism> (rule map <doc>:<line>)
Status: <status> (pass P, fail F, dry D)
Scenarios: <paths> | none yet: write one under scenarios/<group>/
Done when:
- at least one passing scenario cites CR <id> and none fails
- a passing four-seat scenario cites it           (multiplayer ids only)
- the ledger row reads follows
```

The summary line gives the count per status, then the `follows` rows three ways
(`follows edge E, fixture only F, switch-off or shared kill W`) and how many
`partial` rows are a shared mutant.

### Algorithms

**The run loop.**

![Algorithms](img/16-algorithms.svg)

Static checks need no engine: every cited id exists at the pin, every seat is
below `seats`, every handle is bound once in setup before use, every card name is
well formed, and at least one expectation exists. The runner then also checks the
layout: the file stem equals the name, and the directory equals the first cited
id's group. A refused action or setup is a `fail` at its line. The parser
keeps no header line numbers, so a header refusal (seat count, deal) is a
`fail` at line 0.

An engine answers a setup, tape or action it cannot run yet with
`Refusal::NotImpl` and a reason; the run ends there as the fifth outcome,
`not-impl` (`Outcome::NotImpl`), with the reason at that line. Like `dry` it
proves nothing: the ledger counts it as `dry`, and `bin/ledger` lists its reasons.

**Ledger derivation**, per id at the pin, in CR order:

![Algorithms](img/16-algorithms-2.svg)

The rule-map reader is the same as `check.py`'s: a table whose header's first
cell is `CR`, ids, ranges (`400.7a-400.7c`, `400.7a-c`) and comma lists, the
`Home` and `Mechanism` columns found by header name. A `deferred` id whose group
lands in [15](15-everything-in.md) flips twice: the landing edits its row from
`deferred` to `not-impl`, then its first passing scenario makes it `follows`.
A passing scenario outranks `deferred` too, so the order of the two never
changes the result.

A pass is proven (#807) only when a mutant whose row names the id makes
that scenario fail on an `[expect]` fact (`run::Failure::Expectation`) and the
kill's credit goes to that id. A
refusal, a setup refusal, a spent budget, an observation error, an open
decision or a panic is a kill that proves nothing, and `bin/ledger` lists such
kills by cause beside the unproven ids. Two rules follow the diagram: an id in
`scenarios/unobservable.txt` (one id and its reason per line, such as
redundant keyword instances, which the OR'd keyword bits make invisible) reads
`n/a` whatever cites it, and a bare title id (one with lettered subrules) that
would read `follows` reads `partial` while any subrule that is not `n/a` or
`deferred` does not follow. A separate list, `scenarios/variant-only.txt`, holds
rules that belong only to casual variants gaussian does not play (team games,
Two-Headed Giant, Emperor, Archenemy, Planechase, Vanguard, supplementary decks
and Power Play); it reads `n/a` the same way and stays separate from
`unobservable.txt` because those rules are out-of-scope variants rather than
rules no engine can be seen to break, so entries drop out if gaussian ever plays
that variant.

**One id per kill** (#3480). A kill credits one id: the first id the killed
scenario cites that the mutant row names. A row naming one cited id credits it
as before. A row naming several ids the scenario cites credits only the first of
them in the scenario's `cites` order, and the others read `partial (shared
mutant)` (the report's `credit` column) until a kill of their own credits them:
a scoped row, or a row that names that id and no other cited one. The scenario's
first cite is its primary claim (it fixes the file's directory), so the rule
needs no table: a kill proves the fact the scenario was written for, not every
neighbour the row lists. A `partial` from a shared mutant is not `dry`; the
`shared` count is kept apart from it.

**Copies** (#4836). A wrong engine renamed and credited for a new id gets round the
rule. Two wrong engines are **alike** when they fail the same scenarios and, in each,
the same first `[expect]` fact with the same value read (`gx-ledger --alike`; each of
a candidate pair is also run on the other's scenarios, up to the first on which the
two differ). Alike is a suspicion: a copy (the same mistake at the same place) is
taken out, and the ids only it proved go back to `partial` or `not-impl`; two mistakes
that show one fact are one line each in `scenarios/alike.txt` (both names, what each does). The `corpus::alike`
test of `gx-scenario` fails on an alike pair that is not listed and on a listed pair
that is not alike any more.

**Rules monitors.** `gx-ledger --monitors` (before `--files`) arms the rules monitors
([00-invariants](00-invariants.md#rules-monitors)) for every scenario run, the real engine's
and each wrong engine's, and prints one line per broken clause: `monitor`, the engine (`real` or
the wrong engine's name), the scenario, the id, the clause, the check that first saw it, a detail
(a slot, seat or row) and how many checks saw it; then `monitored`, each engine and its runs.
A report: a scenario's verdict never changes. A wrong engine is seen by the monitors when one of
its runs shows a clause the real engine's run of the same scenario does not. The decision rule of
`R-OFF-3` is the one **Forced picks** uses (`gx_core::control::monitor::shape`).

**Forced picks** (#6626). A posed decision whose answers cannot differ is a question
with one answer: a `Choose` with no `DONE` whose picks still owed reach its options, or
any decision but priority with one option (an `ABANDON` is neither). `gx-ledger
--forced-picks [--seeds N]` runs every scenario once, then `N` whole offers games (the
Commander policy, seeds as `offers` deals them), and prints each such decision (where,
the seat, the shape, the posing routine as `frame/topic[/k<choice kind>][ posing op]`,
the source card's Oracle id), one line per routine and `forced-picks: N decisions over M
scenarios, K distinct routines` (an offers game is one place). A report: whether a routine
is a bug or a kept decision is judged against CR 608.2d. An order question is a real
choice and is never one: gaussian asks an order one position at a time (`ORDER` codes, or
one card, `min` = `max` = 1, of the two or more left), never the last card, and a
`Choose` frame's answer is a set, so the sequence of its picks holds no order.

**Switch-off only** (#3481). A mutant that switches its whole rule off (no
haste at all, a shuffle that does nothing) proves the rule is present, not that
its edges are right. The ledger reads this from the mutant's bare name
(`run::switch_off`): it starts `No` and a capital, `Never` or `Skip`, or ends
`Ignored`, `Skipped` or `Off`. A mutant that changes an edge of a rule takes a
name that says which edge, never one of these forms. An id whose every proving
kill, in every passing scenario that proves it, is a switch-off still reads
`follows` and counts; the report marks it `switch-off only` and the summary
counts it, so the number of rules with only presence proofs stays visible. A
second scenario with an edge mutant clears the mark.

**Follows by strength** (T2 of the health recheck). One `follows` count hid three
kinds of proof, so the ledger reports it three ways. A proof is graded per wrong
engine that kills the scenario on an `[expect]` fact: its **site** is production
when it turns on a gx-core engine point or a front-end or compile toggle
(`run::has_site`), and fixture when it only rewrites the store or edits the
scenario's card around the call.

| Grade | An id's proof | Report `credit` |
|---|---|---|
| edge | a kill at a production site that is not a switch-off and credits no other id | `-` |
| fixture only | every kill is fixture: no production line is altered | `fixture only` |
| switch-off or shared kill | the kills are at production sites but all switch the rule off, or one also credits another id | `switch-off only`, `shared kill` |

One edge kill in any passing scenario makes the id an edge id. Two ratchets keep
the grades honest, each a list in `scenarios/` that only shrinks: a new `follows`
row of the fixture-only grade fails `gx-ledger` and the corpus test
(`fixture_follows.txt`: the existing ids, counted, stay; the fix for a new one is
a wrong branch at a production site), and a (wrong engine, scenario) pair that two
claim-scoped rows name, so that one kill credits two ids, fails the
`one_wrong_engine_and_scenario_credit_one_id` test (`shared_kills.txt`). A
rule-wide wrong engine that credits two ids a scenario cites is graded
`shared kill` by the run itself. No status is changed by hand: the three counts come from the run.

**Affected scenarios.** A changed path `crates/<crate>/src/<module>...` becomes
`<crate>::<module>` (a `lib.rs` change becomes the whole crate); an id is hit
when its home module equals it or sits below it; a scenario is affected when it
cites a hit id. A changed `docs/rules/<doc>.md` hits every id it homes, and a
changed `.scn` file selects itself. `gx-ledger --affected <paths>` prints them.

### Word groups

![Word groups](img/16-word-groups.svg)

A **word group** is the set of card-table words one file owns, and a **mutant
group** the set of wrong engines one file owns. Each group lives in one file,
and the crate registers groups, never single words or mutants. A new word or a
new mutant touches its group's file; a new group adds a file and one line. The
shared files are small and mechanical: `dsl/words.rs` (one `WORD_GROUPS` line),
`mutant.rs` (the two macros, the `Before` snapshot, one call per hook in
`after`) and `program.rs` (one call per group per def).

A word's name is also a path: `crates/gx-scenario/claims/<kind>/<name>` holds the
name of the group that owns it (`expect` and `setup` for the scenario words, base
words under `base`; `def` for the card-table words). Groups live in separate
files, so two changes that add the same word in two groups merge without a
conflict and fail only when tested together. With the claim file, both changes
create one path with different content, and git reports the conflict before any
test runs; changes that add different words touch different paths. A new word
adds its claim file (`printf 'GROUP\n' > crates/gx-scenario/claims/KIND/NAME`), and
`corpus/word_claims.rs` fails, naming that command, when the directory and the
tables differ.

- **A card-table word** (`dsl/words/<group>.rs`) is a row of that file's
  `WORDS`: name, parser (`fn(&mut Cur, &mut Def)`) and a help line. The
  parser fills its group's struct on `Def` (`def.attach`, `def.face`,
  `def.faces`, `def.statics`, `def.effects`, `def.mana`, and `def.token` for
  the `tokens` group); the spell's and the abilities' words fill `Def`'s own
  fields. A group's checks after the whole line are its `check`, and every
  check lives in its group's file: the `spell` group's (targets, shares and
  which cards are spells) and the `attach` group's (an Aura is an
  enchantment, Equipment an artifact) included. `dsl::words::WORD_GROUPS`
  holds one line per group; a word name is unique across groups, and no word
  is a card type or supertype, which `def` reads first
  (`tests/groups.rs`).
- **Its program half** (`run/engine/program/<group>.rs`) turns that
  struct into program rows; `program.rs` calls each group once per def, in
  the order abilities, routines and statics are numbered.
- **A mutant** (`run/engine/mutant/<group>.rs`) is a variant inside the
  file's `group!` block (with its doc comment), a row of its `ALL` or
  `SCOPED` table, and the hook that matches on it, in the same file. A row
  in `ALL` is rule-wide and must fail every passing scenario citing any of
  its CR ids, while a row in `SCOPED` (`+ SCOPED` in `groups!`,
  `Mutation::scoped()`) is the form for a one-guard mutant and must fail
  each named scenario on an `[expect]` fact, crediting only those scenarios.
  A `SCOPED` row needs no test of its own: `mutation_shard` in `tests/corpus.rs`
  runs every row and fails on a survivor, or on a failure that is not an
  `[expect]` fact, so a `tests/*_mutant.rs` that runs one scenario clean and one
  mutant repeats the check, more weakly. Add the row, not a test file.
  `group!` also makes the variant an associated const of `Mutation` under
  its bare name (`Mutation::NoHaste`), so engine code and patterns read it
  as before, and emits `VARIANTS`, every variant declared. `groups!` in
  `mutant.rs` (its list generated from the group files, each with a
  `// group: Variant + MARK` line, after the frozen `mutant/ORDER`; a new group
  adds only its file) builds `Mutation` (`None` or one group's variant), its name
  (the bare variant name, unique across groups), `Mutation::by_name`,
  `Mutation::all()`, `Mutation::scoped()`, `Mutation::variants()` and
  `Mutation::group_names()`. `tests/groups.rs` fails on a variant in
  neither or both of `ALL` and `SCOPED`, a group with no rows and a word a
  type name shadows.
- **A mutant's home.** A mutant that lists an id of CR 301 or 303 declares
  beside its `ALL` the module its mutation breaks, as `HOMES` (the group's
  `groups!` line carries `+ HOMES`; `Mutation::homes()`): the module of the
  `Home` cell of the id's rule-map row, or its `Mechanism` where the cell
  names none. `corpus/cite_homes.rs` runs every scenario citing such an id,
  wherever it lives, and compares each cited id's row with the home of the
  mutations that kill it.

- **Wave-2 lane tables** (cr2-seams). Fourteen lane keys (`game turns combat
  pwbattle status choose objects delayed layers costs queries tokens keywords
  layouts`) each own a fixed set of stub files, so a lane edits no shared file:
  `mutant/cr2_<k>.rs` (its `group!`, `ALL` and an `impl Hooks`), `dsl/ext/cr2_<k>.rs`
  (`EXPECTS` and `SETUPS`, rows of `ExtWord`), `run/engine/ext/cr2_<k>.rs`
  (`observe`, `setup`, `answers` and `op_word` over the parsed `ExtFact`),
  `dsl/words/cr2_<k>.rs` (`WORDS`, `TRIGGERS`, a `Cr2<K>Words` held by `Def`) and
  `run/engine/program/cr2_<k>.rs` (`row`, `link`, `TRIGGERS`). Seams-owned tables
  list the 14 once and route to them: `mutant/ext.rs` (`ext_groups!`) calls a
  `mutant/hooks.rs` `Hooks` method (default no-op) only on the group of the
  active mutation; `dsl/ext.rs` (`EXT_GROUPS`) is searched after the base words,
  and `Expect::Ext` and `Setup::Ext` carry an `ExtFact { group, word, args }` to
  `run/engine/ext.rs` (`ext_lanes!`); `program.rs` (`ext_program!`) calls each lane's
  `row` and `link`. In gx-core `exec/route.rs` sends the ops no `step` arm names to
  their family file.

- **Round-2 hooks** (cr2-seams2). A lane's `row` fills five more `Row` fields,
  which `ScenarioProgram` serves as `Program` facts set once when the table is
  built: `additional` (`Spell::additional`, CR 118.8), `cost_mods`
  (`has_cost_mods`, CR 601.2f), `casting` (`has_casting`, CR 601.2b), `entry`
  (`has_entries`, loyalty and defense counters, CR 306.5b, 310.4b) and `rules`
  (`has_rules`, also set by any layer-13 part, CR 613.11). `op NAME ... may`
  runs, once a lane's `op_word` takes `may`, as `CHOOSE_MAY r7, ctx.controller;
  JUMP_IF_NOT r7, #3; NAME; RET`: the engine holds the run at the choice
  (`run/engine/may.rs`) until the chooser's `choose yes|no`, and reports it as
  the open `choose` decision. `op` operands take a designation word (`monarch`,
  `initiative`, `citys-blessing`), a step word (16 STEP) and an integer index.
  `control::decide` asks `ext_answers` about `cast` and `activate` too, before
  their own answers. The deck check reads a `sideboard SEAT "Name" [N]` setup
  fact of any group as the seat's sideboard (CR 100.4), and the game skips it.
  The `costs` lane's `autopay` setup word turns on the game option of automatic
  payment (05 "Automatic payment"), so a scenario states what the payer leaves
  to the seat.
  `Hooks::start_life` edits the starting life (CR 103.4). In gx-core the
  `Priority` frame asks `control/turn_end.rs::ending` (turns lane; CR 725.1,
  725.2) before its pass count; the stub answers false, at no cost.

![Word groups](img/16-word-groups-2.svg)

### Cost and allocation

<details>
<summary>Full numbers: cost and allocation, 6 rows</summary>

| Path | Work | Allocation |
|---|---|---|
| parse one file | linear in its bytes; a few hundred lines | tooling, unscoped: the thread is never armed |
| static checks | handles in a `BTreeMap`, one pass over steps | tooling, unscoped |
| run on gaussian | the engine's transitions, at most `budget` | inside the engine: none in core crates; `scenario.load` at start ([14](14-speed-alloc.md)) |
| read rule maps | every rules doc once, about 3,300 rows | tooling, unscoped |
| derive the ledger | one pass over ids, one over results | tooling, unscoped |
| whole corpus | 3,908 `.scn` files under `scenarios/`, <!--num ledger.ids-->3,330<!--/num--> ids, counted at `8f7c947678` (`find scenarios -name '*.scn'`) | the 4-file corpus ran in under 0.1 s in a debug build; not re-measured at this size |

</details>

Parsing and the ledger are tooling, so they allocate freely and never arm the
checking allocator. A run arms only around the engine's `apply`: `DryEngine` allocates nothing, and `CoreEngine` runs the real engine, which allocates
nothing in core crates.

### Invariants

- **Determinism.** The same files give the same report byte for byte: inputs are
  read in sorted path order, maps are `BTreeMap`, and nothing reads a clock or a
  random source. `corpus::run_twice` runs one scenario in twenty twice more and
  compares the results and the final states' blobs.
- **One status source.** No rules doc writes a ledger status; the `Reference status`
  column of a rule map is informational evidence about the reference engine only,
  never an input to gaussian's ledger status.
- **Dry proves nothing.** `dry`, `not-impl` included, never contributes to `follows` or `partial`.
- **One id per kill.** A mutant's kill of a scenario credits at most one id per row; a wrong engine named by two rows of one scenario is a *shared kill* (graded weak), and a new such claim-scoped pair is refused.
- **Every id has a row.** The ledger has exactly one row per id at the pin; an id
  with no rule-map home is `not-impl` with home `unhomed`, and `check.py` fails it.
- **Every citation exists.** A scenario citing an id not at the pin is `invalid`,
  and the corpus test fails.

### Templates and relations

A relation re-runs a scenario that already passes, with its text changed in a way the rules say
cannot matter, and the verdict must not change (`template::relate`, run by `gx-template`
over the tracked scenarios). It needs no second engine and no new expected value: the scenario's
own `[expect]` facts are the oracle.

- **`rotate`**: every seat `pK` becomes `p((K-1+by) mod seats + 1)` in the setup, the actions and
  the expectations (by 1, and by 2 for four seats). A fact that held for the first seat must hold for
  the seat that takes its place; a bug that reads "seat 0" where it means "the controller" shows here.
- **`pad`**: one card, `card pN exile "Filler Card"` (N the last seat), directly after `[setup]`.
  A bug that reads a slot, an index or a count that an irrelevant card moves shows here.

Both work on text, token by token: a comment, a quoted string and a `@handle` are never touched, and
the result gets a new scenario name. A scenario is eligible only when it passes unchanged and none of
these holds: `start game` (the seating and the shuffles depend on the seats); an action `choose` with
an integer; a `def` with effect code (a quoted string with `ctx.` or `RET`) or a seat word; `op REVEAL`;
`tape seating` or `tape pick` (the value is a position in a list, and seats are listed by number);
and, for `pad`, a `count SEAT exile` or a `deck` fact (the card is counted). The test plays a sample,
the eligible files whose name hashes into one of 128 buckets, so a new scenario moves no other in or out.
`cargo test -p gx-scenario --test tests -- --ignored every_eligible_scenario_turned` turns all of them,
once per batch.

A generated case ends in one of three outcomes, never mixed: **pass**; **finding**, an `[expect]` fact
differs (the engine is wrong, or the relation or template says too much); **misfit**, the case was
refused, left a decision open, is invalid or does not parse (the relation or template is wrong, not the
engine). A statement the engine cannot run yet is `unsupported`, as `not-impl` is for a scenario. Only
a differing `[expect]` fact is a finding, and nothing else is a pass.

Nothing generated is tracked and nothing generated feeds the ledger. A failing case is written
as an ordinary `.scn` (`gx-template --out`, default `.spike/template-fail`), in the folder of its first
cited id; it becomes a tracked scenario only when it finds a bug or kills a mutant nothing else kills,
and then it is a scenario like any other. Expansion is deterministic: sorted path order, no clock, no
random source, the same bytes on a second run. Measured at the commit this section was written
against, in a debug build: rotate 1,857 runs and pad 1,189 runs, all passing, about two minutes in all.

#### Templates

A template is scenario text with holes (`crates/gx-scenario/templates/*.tpl`, expanded by
`template::expand`). A matcher picks cards by the shape of their **printed record**, the release's
own face record (`template::face`: layout `normal`, status `unique`, in the pool), and works the
expected facts out from it by a hand-written rule. It never reads the lowered card, the compiled
program or what the engine showed: the compiler answers one question only, whether the card is
supported (it lowers and compiles alone); an unsupported card is counted, not run.

- **Deterministic.** Cards in Oracle-id order, grouped by a shape-class key, each class walked in
  the order of FNV-1a over the Oracle id, at most 3 supported cards per class (round by round
  across the classes) and at most 500 cases per template. Case `i` has acting seat
  `c = 1 + i % 4` and second seat `s = (c + i / 4 % 3) % 4 + 1`. No clock, no random source.
- **Holes.** `{{hole}}`; an unknown hole and an unused binding are errors. Every def is an
  `oracle` def with an invented name.
- **Mana.** One unit per printed symbol; a hybrid symbol is paid by its first half; `{N}` is N
  colourless; a symbol the expander does not know refuses the card.
- **Outcomes** as for relations; a refused action or an open decision is a template error.
- **A wrong engine that real cards reach.** Each template names one, and a test shows it fails
  under it at an `[expect]` fact, on cases that play real cards.

<details>
<summary>Templates, 16 rows</summary>

| Template | CR | Cards | Facts | Wrong engine |
|---|---|---|---|---|
| `block-matrix` | 509.1b, 702.9b, 702.13b, 702.28b, 702.31b, 702.36b, 702.118b | creatures whose abilities are all keywords, one an evasion keyword | `offered` / `not-offered block` against eight fixed blockers | `NoFlying` |
| `short-pool` | 601.2h, 118.3, 107.4e | permanents with a plain cost and no cost-changing text | `castable` with the exact pool, `not-castable` one unit short | `RealFlexPipsUnread` |
| `sacrifice-cost` | 118.8, 601.2b | instants and sorceries with a required sacrifice-one cost | `castable` / `not-castable`, from hand and with a free-cast permission | `OriginAdditionalCostUnchecked`, `AdditionalCostUnchecked` |
| `x-symbols` | 107.3a, 601.2b, 601.2f, 601.2h | spells whose printed cost has one or more `{X}` symbols | `zone stack`, `pool 0`, `mana-value` counting every `{X}` at 2 | `XLeftOut` |
| `lifelink-once` | 120.3f, 702.15e | lifelink creatures with power at least 2, double-blocked | `life` gained by power, `events TriggerPend 1`, one watcher counter | `LifelinkPerRecipient` |
| `crewed-size` | 301.7b, 702.122a, 611.2a | Vehicles with printed P/T and one Crew ability | `has-type creature`, printed `stats`, `not-type creature` next turn | `VehicleSizeDropped` |
| `flashback-exile` | 702.34a | instants and sorceries with a mana flashback cost, countered on the stack | `zone exile`, empty graveyard | `FlashbackStaysInGraveyard` |
| `untap-lock` | 502.3, 611.2a | spells that lock a permanent's next untap step, paired with a control Aura | `tapped` after both the former and new controller's untap steps | `SkipUntapPinsController` |
| `borrowed-permanent` | 701.21a, 109.5, 603.3a | creatures with Blitz, a self-sacrifice activation or a dies trigger, owned by one seat and controlled by another | owner's graveyard on sacrifice, controller's life or hand change, stolen Blitz creature stays | `SacrificeCostToController`, `BlitzSacksStolen`, `StolenTriggerForOwner` |
| `that-player` | 603.2 | permanents with a step, cast or zone-change trigger acting on `"that player"` | triggering seat's life or hand changes, the other three seats untouched | `EventSubjectPlayerUnfilled` |
| `repl-order` | 616.1, 616.1e, 616.1f, 614.5 | none: damage by a spell with 2 or 3 of multiply 2, add 1 and 2, prevent 1 and 2; life gain or life loss with 2 or 3 of multiply 2 and 3, add 1 and 2 (no prevent) | `decision` for the affected seat before each pick, then `life` of every seat | `ReplaceChoiceIgnored`, `DeciderIsActive`, `PreventAmountWhole` |
| `layer-order` | 613.1, 613.4b, 613.4c, 613.4d, 613.7 | none: a green 2/2 artifact creature with vigilance under 2 to 4 of a static set 1/3, a spell's set 5/1, a static +2/+1, two +1/+1 counters, a static switch, a static add-enchantment, a spell's set-creature, a spell's flying, a static lose-all, a static set-red and a spell's add-blue, in an arrival order | `power`, `toughness`, three `has-type` / `not-type`, two `has-keyword` / `not-keyword`, `colour` | `SetPtLate`, `SwitchEarly`, `StaticSizeIgnored`, `PumpToughnessDropped`, `PlusCountersUnread`, `EffectsFirst`, `StaticStampedOldest`, `SetStaticFirst`, `TypeAddDropped`, `TypeSetAdds`, `ColourAddReplaces`, `LoseAllDropped` |
| `pick-bounds` | 101.3, 101.4, 608.2d, 609.3, 601.2c, 107.3a, 701.9a, 701.20e, 701.23b, 701.23c, 701.23d | none: 1/1 creatures picked by a resolving spell's pick list of 0 to 1, 1, 0 to 2, 1 to 2, 2 or any number, chosen by its controller or its target opponent, or by a cast's target word of up to one, up to two or exactly X = 2; the same pick list over the chooser's hand (a discard); an each-player pick of one creature (every seat with 0, 1 or 2, one seat empty or alone, the active seat first or last); a search of the searcher's own library, by the caster or its target opponent, for one, two or any number of creature cards, or for one or two cards of no stated quality; a pick of 0 to 1, 1, 0 to 2, 1 to 2, 2 or any number of creature cards from among the looked-at top cards of the library; 0, 1, the minimum less one, the minimum, the maximum and one more candidates; two or four seats; every number of picks the bounds allow | `decision` before each pick, `offered` / `not-offered` for each candidate, a decoy (and a matching card in another hand, the searcher's graveyard, another library or below the looked-at cards) and `done`, then `decision priority`, `tapped` / `untapped` or `zone` | `UpToDoneNotOffered`, `TargetCountDoneEarly`, `PickOfferedAgain`, `PickDoneEarly`, `SearchMustFind`, `SearchQuantityMayFail`, `SearchAnyFindsOne`, `SearchAnyMustFind` |
| `damage-assign` | 510.1c, 702.19b, 702.2c | none: a power 1, 3 or 5 attacker with no keyword, trample, deathtouch or both, blocked by one 0-power creature (toughness 3, with 0 or 2 marked) or by two (2 and 3; 3 with 2 marked and 1; 1 and 4 with 3 marked); every division from the fewest to the most the rule allows at each ask; two or four seats | `decision choose damage` at each ask, `life` of the attacked seat, `zone` or `zone` and `damage` of each blocker | `DamageAutoDivided`, `DamageDestroysAtOnce` |
| `repl-order-card` | 616.1, 616.1e, 616.1f, 614.5 | pairs of permanents with one replacement member `GainLifePlus`, `GainLifeTimes`, `DamageMultiply`, `DamagePlus` or `PreventDamageAmount` with plain filters, 3 per member and number; a life gain of 2, or the damage of a real instant with a fixed amount | `decision` for the affected seat, then `life` of every seat, from the printed numbers | `ReplaceChoiceIgnored`, `DeciderIsActive`, `PreventAmountWhole` |
| `layer-order-card` | 613.1, 613.4b, 613.4c, 613.7 | pairs of permanents with one unconditional static over creatures (all, yours or your opponents', maybe "other") whose changes are a fixed pump, a set base size, a bare keyword granted or lost, losing all abilities or a colour set or added, 3 per change and number; a flying creature card with a fixed size of at least 3/3 as the subject | `power`, `toughness`, `has-keyword` / `not-keyword` for each keyword in play, `colour`, from the printed changes through the CR 613 evaluator | `SetPtLate`, `PumpToughnessDropped`, `NewestEffectFirst`, `ColoursDropped` |

</details>

#### Interaction templates

An interaction template reads no card: it crosses its own parameters (the event kind, which effects, who
controls them, how many seats, which seat is affected, the order picked) and its expander ignores the
corpus. An expected fact comes from a formula written from the rule over those parameters, never from
the engine; `repl-order` folds the picked effects over the event's amount (each applies once, in the
picked order, CR 616.1f and 614.5; an amount that reaches 0 ends the event, CR 614.7, and 120.8 for damage), and a test checks
the fold against values worked by hand. A family has no card classes to bound it, so the 500-case cap
binds by sampling: `repl-order` takes every pick order of every two-effect group and the three-effect
groups whose FNV-1a key hash is 2 mod 3, 480 cases. A wrong engine may make a case ask a pick the case
does not expect; that case is a misfit, and the test needs one case that fails at an `[expect]` fact.

`layer-order` gets its facts from a reference evaluator written from CR 613: layers 4, 5 and 6, then
sublayers 7b, 7c and 7d, and within one the effects by timestamp, which is the arrival order (a static
when its source enters, a spell's effect when it resolves, CR 613.7a and 613.7b); no effect of the family
depends on another (613.8 is not modelled), and no order leaves the creature with toughness below 1. It
takes every case of two effects, every case of the power and toughness effects alone, and of the rest
the cases whose name's FNV-1a hash is 0 mod 64: 429 cases.

`pick-bounds` gets its facts from the bounds clamped to the candidates (CR 609.3, 101.3: as many as
possible, never more than the maximum): a pick is asked while fewer than the clamped maximum are made,
`done` is offered once the clamped minimum is, and a picked permanent is not offered again. It takes
every case, 486: 168 of permanents, 136 of a hand (a discard, CR 701.9a: the candidates are the chooser's own cards of the kind, and a matching card in another hand is never offered), 36 of an each-player pick (CR 101.4: the seats are asked in turn order from the active seat, one with no creature skipped, and each is offered only its own), 112 of a library search and 34 of a look. A search's candidates are the cards of its stated quality in the searched library; with a stated quality its bounds are 0 to the number asked, so it may find none even when matching cards are there (701.23b), and with none they are the number asked, so it finds as many as it can (701.23c, 701.23d; "any number" admits none either way). A look's candidates are the creature cards among the looked-at top cards, at the bounds the permanent family crosses (701.20e). A matching card in the searcher's graveyard, in another library or under the looked-at cards is never offered. None fails on the engine now (a cast's "up to" target word with no candidate left once asked with `done` as the only answer, #6281, is fixed).

`damage-assign` gets its facts from the division rule written over its own parameters: a blocked attacker divides its damage among its blockers as its controller chooses, the last blocker taking the rest (CR 510.1c, pinned text with no damage assignment order); a trampler puts damage past its blockers only while each has lethal, counting damage already marked (702.19b), and with deathtouch lethal is 1 (702.2c). Each ask is answered with its fewest and its most legal amount. It takes every case, 206. Each ask states the range the engine lists with `offered amount LO..HI` (an ask with one legal amount is not posed), so the range is checked whole and not only through the two amounts a case answers with.

##### Real-card instances of `repl-order` and `layer-order`

The two templates above invent their effects. A real-card instance plays printed cards for them, so
the engine is checked on lowered cards and not only on hand-written `def`s. It is a separate family
beside the corpus-free ones, which stay. `repl-order-card` (`template::repl_card`) and
`layer-order-card` (`template::layer_card`) are built; the bullets below are written for the first,
and the second's differences follow them.

- **Picking by IR.** The one place the family reads the lowered card is the choice of card: the
  matcher walks `Corpus::faces` (`template/face.rs`, Oracle-id order) for printed records with a
  replacement, lowers each with `Index::lower_one` (`gx-front/src/lower/index.rs`) and keeps a
  card whose `card.abilities` (`gx-ir/src/card.rs`) hold exactly one `Ability::Replacement`
  (`gx-ir/src/ability.rs`), whose member is one of `GainLifePlus`, `GainLifeTimes`,
  `DamageMultiply`, `DamagePlus` or `PreventDamageAmount`, with
  plain filters: any source or one its controller controls, the players all, "you" or "your
  opponents", and not combat damage only. A gated member (`OnYourTurn`; `When`) does
  not qualify.
- **Only real cards.** A scenario with an `oracle` def has only `oracle` defs ("Oracle faces"), so a
  real card cannot take the place of one invented effect. A case is two kept cards of one event kind
  instead, every pair, in both pick orders, at two seats (the affected seat 2) and four (seat 3, not
  the active one). The event is a life gain of 2 by an `op`, or the damage of a real instant to the
  affected seat: the first supported instant in Oracle-id order whose printed record deals a fixed,
  preventable amount to any one target (a resolving spell restarts after the pick; a one-op routine
  does not, "Failure modes"). Where each card sits comes from its printed record too: one that
  reaches "you" is the affected seat's; one that needs a source of yours or reaches opponents is
  seat 1's, which casts the spell.
- **Deterministic.** The shape class is the member's variant and its number (`damage-times-2`).
  Cards go through `expand::pick` (`template/expand.rs`): classes in key order, each walked by
  `fnv1a` of the Oracle id, 3 per class that compile and whose printed record the reader
  reads, and the first 500 cases in pair order. The bytes depend on the release only through which
  ids it holds and what they lower to, so the same pin (`gx-front/src/ogram.rs`) gives the same
  bytes twice. A pin bump may change the picks; its pull request re-runs `gx-template` and states the
  new `X of Y supported passed` line.
- **Numbers.** The lowered member only chooses the card; it gives no number. The multiplier, the
  addend, the prevented amount, the event kind and whom the effect reaches are read from the card's
  printed record (`repl_card::printed`), and the damage from the instant's (`repl_card::dart`), the
  same source every other template uses, and never typed in the template. The reader takes a record
  with exactly one replacement, working on the battlefield, and besides it only keywords, activated
  abilities and casting mechanics (nothing else that could move life); any other record is refused
  and counted with the unsupported cards, not guessed. The expected life is the fold
  (`interact.rs`) over those printed numbers, written from the rule; neither the lowering nor the
  engine's result is consulted, so a wrong number in the lowering fails a fact and is not tested
  against itself. The rule of "Templates" that a matcher never reads the lowered card for its
  expected values stands.
- **Names.** A scenario names a card only by Oracle id (`def "Gen Card A" oracle ID`, "Oracle
  faces" above) and its case name uses the first eight characters of each id
  (`tpl-repl-order-card-damage-AAAAAAAA-BBBBBBBB-s2-pick-ab`); no printed name, no Oracle text.
- **A release drops a picked card.** There is no pinned list of picked cards: the walk is redone on
  every run, so a dropped id is simply not met, and the next card of its class in hash order takes
  the place (`expand.rs`). A card that stays but no longer lowers, or compiles, is counted
  `unsupported` (`face.rs`), not run. Neither changes any file by hand; the line's `Y` and
  `Z` move and the bump's pull request shows it. A scenario that names an id and was tracked (a
  generated case becomes tracked only when it finds a bug, "Templates") fails `invalid` with
  `setup:unknown-oracle-id` (`vizier.rs`); the bump moves it to the class's next card in the same change.
- **Measured** at the commit this was written against: `repl-order-card: 108 of 108 supported
  passed, 4 unsupported, 0 misfits, 0 findings`, the same bytes twice. A damage case passes until
  the instant has resolved: one round of passes for the spell and one for each card on the
  battlefield whose printed keywords trigger on casting a noncreature spell (prowess), so such a
  trigger cannot hide the pick (#6378). A finding is listed in the test only after a hand-written
  scenario reproduces it.
  `ReplaceChoiceIgnored`, `DeciderIsActive` and `PreventAmountWhole` each fail an `[expect]` fact on
  the other cases.

`layer-order-card` differs where the family does:

- **Picking by IR.** The matcher keeps a printed record with a static ability whose lowered card
  holds exactly one `Ability::Static` with no condition over `Scope::Objects`, each change of it a
  fixed `Pump`, a `GrantKeyword` or `LoseKeyword`, or a non-defining `Cda` of `SetBasePt`,
  `LoseAllAbilities` or `Colors`. The shape class is the changes in order (`lose-all+set-1-1`).
- **Numbers.** Each change, its numbers, its keyword and whom it reaches are read from the printed
  record (`layer_card::printed`): one static over creatures on the battlefield (all, its
  controller's or its controller's opponents', maybe "other"), and besides it only keywords that do
  nothing as the card moves and activated abilities; a mechanic, a trigger, any other filter or a
  number that is not a constant refuses the card. The subject is the first supported creature card
  in Oracle-id order whose one printed ability is flying, with a fixed size of at least 3/3, read
  from its printed record too. The expected characteristics are `layers::eval` (`layers.rs`) over
  the printed changes in arrival order; a creature card loses its own static under another card's
  "loses all abilities" (CR 613.1f, the effect never reaches its layer), and a case in which a
  creature would reach toughness 0 after an arrival is not made.
- **Cases.** Every pair of kept cards arrives by `op MOVE` from hand (no spell, no trigger), each
  card at the subject's seat unless it reaches only opponents' creatures. A pair arrives in both
  orders when the evaluator ends them differently (a timestamp decides, CR 613.7), else once.
  Ranked: those pairs, then pairs with a change beyond a pump or a grant, then the rest, each rank
  in FNV-1a order of the case name; the first 500 are kept.
- **Measured** at the commit this was written against: `layer-order-card: 500 of 500 supported
  passed, 351 unsupported, 0 misfits, 0 findings`, the same bytes twice; 42 cards kept, 17 pairs a
  timestamp decides. The wrong engines of `layer-order` that change the program a `def` compiles to
  (`LoseAllDropped`, `StaticSizeIgnored`) do not reach a real card's program, so the row names the
  engine-point ones that fail an `[expect]` fact here.

##### `token-zone`: tokens and zone-change triggers

The first template from the gap ranking below (its top pair, tokens with zone-change triggers,
#6485), played with real cards (`template::token_zone`). The subject is a printed permanent whose
one trigger is a zone change with a fixed life gain, life loss or draw for its controller: its own
death, its own leaving (for any zone), its own entering, or a watcher of another creature dying or
entering, maybe only yours or your opponents', maybe "token" or "nontoken". Anything else on the
card must stay idle in a main phase (quiet keywords, activated abilities, a trigger on a step, an
attack, a block or combat damage, a way to cast it from a hand or a graveyard); a planeswalker,
a static, a replacement, a cast trigger or another zone-change trigger refuses the card. Classes are
the shape and whether the effect draws, three cards each. The facts come from the rules:

- A token destroyed dies, so its own dies trigger fires, and an exiled one does not die
  (CR 700.4); a leaves trigger fires for a token destroyed, exiled or returned to a hand
  (603.6c), looking back at it (603.10a). Each time the token then ceases to exist where it
  went (111.7, 704.5d): no graveyard, exile or hand holds it.
- A real sorcery makes a token copy of the subject or of a vanilla creature card: the copy enters,
  so its own enter trigger and a watcher of entering fire (111.1, 603.6a); the subject must be an
  artifact or creature, and not legendary (two copies would meet the legend rule).
- A watcher hears the token it names; a "nontoken" one fires for a card and not a token, a "token"
  one the other way round, so each plays both (`Form::Card` dies by `op DESTROY` or enters by
  `op MOVE`).

Its wrong engine is `TokenLeavingCeasesAtOnce` (`cr_111_token_points`): a token that leaves the
battlefield for a zone other than a graveyard is classed as ceasing to exist on the spot
(`gx-core::trigger::observe::candidates`), so no leaves trigger hears it. It fails the exile and
hand cases of a leaves trigger at a life or hand fact, and no tracked scenario: every one passes
on it. Measured at the commit this was written against: `token-zone: 34 of 34 supported passed,
0 unsupported, 0 misfits, 0 findings`, the same bytes twice.

##### `token-sac`: tokens and sacrifice

The second template from the gap ranking (tokens with sacrifice, #6485), played with real cards
(`template::token_sac`). Three kinds of subject, each a printed card:

- An outlet: a permanent whose one acting ability costs mana, maybe a tap, and the sacrifice of one
  permanent its filter takes (a creature or a union with one, maybe "another", maybe "token" or
  "nontoken"), with a fixed life gain, life loss or draw for its controller. Its controller holds a
  creature token and a creature card, and an opponent a creature token. The choice offers only the
  controller's permanents the filter takes, the outlet itself when it may (CR 701.21a); the token
  picked is gone with no graveyard or exile holding it (111.7, 704.5d), the card picked is in the
  graveyard, and the effect happens either way.
- An edict: an instant or sorcery whose one instruction makes a target player, each player or each
  opponent sacrifice one creature. The caster holds none; one target opponent, or the next two seats,
  each hold a creature token and a creature card. Each sacrificing player chooses among only their
  own, in turn order from the active player (701.21a, 101.4); the first picks the token, the second
  the card, and the token ceases.
- A watcher from `token-zone`'s shapes: a creature that hears its own death or leaving (it is the
  token), or a permanent that hears another creature die, maybe only yours or your opponents',
  maybe "token" or "nontoken". The token is sacrificed by a fixed real outlet (a cost whose effect
  touches no life or hand) or by a fixed real edict its controller casts on itself; a sacrificed
  token goes to the graveyard, so it dies and leaves and the abilities that look back hear it
  (700.4, 603.6c, 603.10a), then it ceases. A "nontoken" or "token" watcher also plays the card
  sacrificed as a cost, the control that fires the other way.

Classes are the kind, the filter's token word or the shape, and whether the effect draws, three
cards each. Its wrong engine is `CostSacrificedTokenSkipsDying` (`cr_111_token_points`): a token
sacrificed to pay a cost ceases to exist on the spot, never put into a graveyard
(`gx-core::control::activate::costs::moved::sacrifice`), so no dies or leaves ability hears it. It
fails, at a life or hand fact, each watcher case that should hear a token sacrificed as a cost, and
no tracked scenario. A wider point, every sacrificed token skipping its death, is killed by tracked encore
scenarios, so the template's point is the cost path only. Measured at the commit this was written
against: `token-sac: 52 of 52 supported passed, 1 unsupported, 0 misfits, 0 findings`, the same
bytes twice.

##### `draw-sac`: draws and sacrifice

The third template from the gap ranking (draws with sacrifice, #6485), played with real cards
(`template::draw_sac`). Three kinds of subject, each a printed card:

- An outlet: a permanent whose one activated ability costs mana, maybe a tap, and the sacrifice of
  the card itself or of one permanent a `token-sac` filter takes, and has its controller draw a
  fixed number of cards. It is activated by a seat that is not the active one, so a loss leaves the
  turn where it was.
- A watcher from `token-sac`'s shapes whose effect draws: a creature that hears its own death or
  leaving, or a permanent that hears another creature die, maybe only yours or your opponents',
  maybe "token" or "nontoken". The creature goes by a fixed real outlet's cost or by a fixed real
  edict the active seat casts; when the watcher hears another seat's creature, that seat
  sacrifices it, and the watcher's controller draws all the same (CR 603.3a, 603.10a, 700.4).
- An edict from `token-sac`'s shapes: a target opponent, or the next two seats, each hold a fixed
  real creature that draws a card as it dies and a plain creature card; each chooses in turn order
  (701.21a, 101.4) and gives up the drawer, and the dies triggers go on the stack in APNAP order
  (603.3b). The first draws from the library the case names, the second from an empty one.

The library is the drawing seat's, in four forms: eight cards (the draws take the top ones,
121.1, 121.2); none (the draw takes nothing and the seat loses at the next check of the
state-based actions, not at once, 121.4, 704.5b); one card fewer than the draw (that card is
drawn, then the seat loses); none, with the stand-in `Stub Draw To Life` that gives 1 life instead
of each draw (each draw is still replaced on an empty library, and a seat that drew nothing does not
lose, 121.6a, 614.11). Every other seat draws nothing and stays in the game.

Classes are the kind, the filter's token word or the shape, and whether more than one card is
drawn, three cards each. Its wrong engine is `ReplacedEmptyDrawEndsDraws` (`cr_100_400_points`): a
replaced draw from an empty library ends a draw of several cards, as an unreplaced one does
(`gx-core::exec::seat_ops`), so the later draws are never replaced. It fails, at a life fact, each
case where the stand-in replaces two or more draws, and no tracked scenario; a wider point, every
draw of several stopping once the library is empty, is killed by a tracked scenario of CR 104.
Measured at the commit this was written against: `draw-sac: 85 of 85 supported passed, 0
unsupported, 0 misfits, 0 findings`, the same bytes twice.

##### `tokens-fly`: tokens with flying

The fourth template from the gap ranking (its top pair after `draw-sac`, tokens with flying, #6485),
played with real cards (`template::tokens_fly`). The subject is a printed card whose one acting
ability makes one to four creature tokens of one fixed recipe with flying for its controller,
untapped and with nothing more: an instant or sorcery, cast; an activated ability that costs mana
and maybe a tap; a trigger on the card's own entering (it is put onto the battlefield from a hand);
or a creature's trigger on its own death (it is destroyed). The token's other keywords are only ones
that change no block (vigilance, haste, lifelink, deathtouch, first strike, double strike, trample,
hexproof, indestructible). Besides its acting ability the card has only quiet keywords, ways to cast
it and activated abilities nobody activates (none beside an activated maker): a trigger could act as
a case passes turns. The facts come from the recipe and the rules:

- The tokens are made for the controller alone, each with the recipe's size, flying, card type,
  subtypes and colours (CR 111.1, 111.3); a case binds each with `await`.
- `block`: on an opponent's turn its flier and its plain creature attack the maker. The token may
  block either, and the maker's plain creature only the plain one (702.9b, 509.1a, 509.1b).
- `attack`: an opponent holds a plain creature, a flier and a creature with reach. On the maker's next
  turn the token may attack, held since that turn began (302.6, 508.1a), and only the flier and the
  reacher may block it (702.9b, 702.17b). Attackers are offered in slot order, so a case with one
  token declares it alone.

Classes are the kind, one token or more, whether the token has another keyword, and whether it is an
artifact, three cards each. Its wrong engine is `TokenFlyingUnreadInBlocks` (`cr_111_token_points`):
the block check reads no flying on a token (`gx-core::control::combat::block`), so a token flier is
blocked by any creature and blocks no flier. It fails every case at a `block` fact, and no tracked
scenario. Measured at the commit this was written against: `tokens-fly: 44 of 44 supported passed,
0 unsupported, 0 misfits, 0 findings`, the same bytes twice.

##### `life-zone`: life and zone-change triggers

The fifth template from the gap ranking (its top pair after `tokens-fly`, life with zone-change
triggers, #6485), played with real cards (`template::life_zone`). The subject is a printed permanent
whose one trigger is one of `token-zone`'s shapes (its own entering, leaving or death, or a watcher
of another creature dying or entering, maybe only yours or your opponents', maybe "token" or
"nontoken"; a token-only enters watcher and a dies trigger on a noncreature are left out) and whose
effect is one or two fixed gains or losses of life for its controller, each opponent or each player.
Anything else on the card must stay idle, as in `token-zone`. A creature enters by `op MOVE` from
its owner's hand and dies by `op DESTROY`. Each case expects every seat's total, or that it lost,
from a small model of the rules (`life_zone::resolve`), never from the engine. The forms:

- `fire`: on another seat's turn the trigger fires and the totals of the players it names move by
  its amounts (CR 119.3); "you" is the trigger's controller, not the active player (603.3a).
- `exile`: the subject is exiled, so a leaves trigger fires and a dies trigger does not (603.6c,
  603.10a, 700.4). `miss`: a watcher is shown a creature its filter leaves out (a card for a
  token-only one, a token for a nontoken one, else a creature of the seat it does not name), and
  nothing fires (603.2).
- `borrowed`: the leaving subject is owned by the next seat and controlled by the subject's seat; the
  trigger's controller is whoever controlled it as it left (603.3a, 603.10a), and the card goes to
  its owner's graveyard.
- `zero`: the first seat the subject makes lose life starts at that amount, ends at 0 and loses at
  the next check of the state-based actions (119.6, 704.5a, 104.3b); it is never the active seat.
- `first` and `last`: a fixed real watcher of another creature dying (each opponent loses 1) or
  entering (its controller gains 1) is on a third seat and hears the same event. Neither seat is
  the active one; the triggers go on the stack in turn order from the active seat, so the one whose
  seat comes later resolves first (603.3b). The two totals start at the first pair (from 20, 1, 2
  up to 5) at which the order changes the outcome: a seat brought to 0 by the first resolution loses
  before the second, which leaves the stack if it was that seat's (117.5, 704.5a, 800.4a), and a
  later "each opponent" no longer names it.

Classes are the shape and the signs of whom the instructions name, three cards each. Its wrong
engine is `ZeroLifeWaitsForEmptyStack` (`cr_104_119_points`): a seat at 0 or less life is spared by
the check while the stack holds an object (`gx-core::control::sba`), so a gain still on the stack
saves it and its own trigger still resolves. It fails 17 `first` and `last` cases, at a `lost` or a
`life` fact, and no tracked scenario: every one passes on it but one, not-impl on the real engine as
well. Measured at the commit this was written against: `life-zone: 141 of 141 supported passed, 0
unsupported, 0 misfits, 0 findings`, the same bytes twice.

##### `mana-sac`: mana and sacrifice

The sixth template from the gap ranking (its top pair after `life-zone`, mana with sacrifice: 138
precon slots in 59 lists, 340 cards; #6485), played with real cards (`template::mana_sac`). Two kinds of subject, each a printed card:

- An outlet: a permanent whose one acting ability is a mana ability (no target, CR 605.1a) whose
  costs are one sacrifice, of the card itself or of one permanent a `token-sac` filter takes, maybe a
  tap and maybe mana, and whose one instruction adds a fixed amount for its controller: one kind, a
  fixed bundle, a choice among bundles of one size, or a fixed number of units of chosen colours.
  Its controller holds the fixed real watcher (an enchantment: a creature dying gains its controller
  1 life), a creature token and a creature card; an opponent holds a creature token. The sacrifice
  offers only the controller's permanents the filter takes (701.21a, 602.2b); the mana is in the
  pool at once, with no stack (605.3b); a creature sacrificed dies, so the watcher's trigger goes on
  the stack before the next priority and resolves with the mana still in the pool (700.4, 603.3,
  106.4); a token sacrificed then ceases (111.7). Forms: `self`, `card` and `token`.
- A maker: a card whose one acting ability makes one to four Treasures for its controller, untapped
  (`tokens_fly::maker_of`: cast, activated, entering from a hand or destroyed). Each Treasure is an
  artifact token, no creature, so it taps the turn it is made (111.10a, 302.6); each is tapped and
  sacrificed for one mana, and none is left in any zone (111.7). Form: `make`.

The pool facts count units, not colours. Classes are the kind; for an outlet what its sacrifice
takes, whether it taps, whether it costs mana and whether a colour is chosen; for a maker its way
and whether it makes more than one; three cards each. Its wrong engine is
`ManaSacrificeDeathUnheard` (`eng_sacrifice`): a permanent sacrificed while a mana ability is paid
or resolves (not a pay frame's cost) dies unheard (`gx-core::trigger::observe`), so no dies or
leaves ability triggers, only a "sacrifice" one. It fails the 17 cases whose sacrifice is a
creature, at the watcher's life fact, and no tracked scenario: every one passes on it but one,
not-impl on the real engine as well. Measured at the commit this was written against: `mana-sac:
37 of 37 supported passed, 0 unsupported, 0 misfits, 0 findings`, the same bytes twice.

##### `haste-grant`: continuous effects with haste

The seventh template from the gap ranking (its top pair after `mana-sac`, continuous effects with
haste: 137 precon slots in 75 lists, 448 cards; #6485), played with real cards
(`template::haste_grant`). The subject is a printed card
whose one acting ability grants haste, maybe with other keywords that leave attacking alone (any but
defender) and a fixed pump:

- a target grant: an instant or sorcery, or a permanent's one activated ability that costs mana and
  maybe a tap, aimed at one target creature (any, maybe "or artifact", maybe with a power or mana
  value cap the plain creature is under; or its controller's, maybe "another") with one effect until
  end of turn;
- a steal: the same, aimed at any creature or another player's, that first takes control of it until
  end of turn and maybe untaps it;
- a static: a permanent (no Aura, Equipment or planeswalker) whose one static grants the same
  changes to the creatures its controller controls, maybe "other", or to all creatures.

Anything else on the card must stay idle: quiet keywords, ways to cast it, a spell's own colour,
activated abilities nobody activates (none beside an activated grant) and a trigger on its own
entering (a permanent subject starts on the battlefield, so it never enters). Every creature is a
fixed real vanilla 2/2; the acting seat holds one since its turn began and one that came this turn.
Each case expects keywords, sizes, controllers and attack offers from a small model of the rules,
never from the engine. The forms:

- `own`: a target grant on the acting seat's creature that came this turn. It has the keywords and
  the pumped size, and may attack while the other new creature may not (CR 302.6, 702.10b, 613.1f);
  in the next seat's first main phase the effect has ended in the cleanup step (611.2a, 514.2).
- `steal`: a steal of another seat's creature held since long ago (tapped when the subject untaps
  it): its controller is the acting seat, it is untapped and may attack, even its owner; in the next
  seat's turn it is back with its owner without the keywords. For a static, a fixed real Aura of
  control is cast on the creature instead: once the acting seat controls it, the static reaches it
  (613.1b before 613.1f, 611.3a), so it may attack although it is new to its controller.
- `enter`: a creature put onto the battlefield after the static's source gains the grant (611.3a).
- `leave`: the static's source is exiled, the grant stops (611.3a), and the creatures that came
  this turn may no longer attack.

Classes are the kind, whom it reaches, whether it steals, whether it pumps and whether it grants
more than haste, three cards each. Its wrong engine is `TakenHasteUnread` (`cr_702_keyword_points`):
the attack check reads no haste on a summoning-sick creature that a control effect gave its
controller (`gx-core::control::combat`), so a creature taken with haste may not attack. It fails
every `steal` case at an attack fact, and no tracked scenario at an `[expect]` fact: one tracked
scenario fails on it with a refused attack action, which is no kill. Measured at the commit this
was written against: `haste-grant: 41 of 41 supported passed, 0 unsupported, 0 misfits, 0
findings`, the same bytes twice.

##### `discard-watch`: discarded and cycled cards heard by real cards

The template of the discard-trigger lowering (#6647), played with real cards
(`template::discard_watch`). The subject is a printed card of one of two kinds:

- a watcher: a permanent whose one triggered ability hears each card you, an opponent or any
  player discards, or only the cards cycled;
- a card that hears itself: one trigger on its own cycling or its own discard, which the card-data
  release writes inside a scope of every zone.

The trigger's body must be one fact a scenario can read (life for its controller, life lost by the
player who discarded or by each opponent, a size change on its own permanent, tokens); anything else
on the card must stay idle. Three fixed real cards do the rest: a creature card whose one ability is
cycling, a creature whose one ability costs the discard of a card, and a sorcery whose target player
discards two cards. A card reaches a graveyard one of four ways: `cycled`, `spell` (the sorcery's
effect), `cost` (the creature's cost) and `milled` (from a library, never a discard, CR 701.17a).
A card that hears itself has a fifth way, `exiled`: it is cycled (or, with no cycling, discarded to
the creature's cost) while a real enchantment exiles every card that would be put into a graveyard;
the seat that controls the enchantment moves round the table.
Each case expects the trigger, or no trigger, from a small model of the rules and the printed
record, never from the engine: an ability that hears a discard triggers once for each card, for
the players it names relative to its controller (CR 701.9a, 603.2); a cycled card is a discarded
card and is heard once (702.29a, 702.29d); "cycle" hears only a card discarded to pay a cycling
cost (702.29c); a card that hears itself triggers from the zone the discard put it in, its owner's
graveyard or, under a replacement effect, exile, under its owner's control (702.29c, 701.9c, 113.6b).

Classes are whose discards, whether only cycled cards and whether the card hears itself: seven
hold a compiled card, three cards each. The first card of each class is played over the whole
grid, sixteen pairs of seats (the watcher's controller and the player who loses the card; for a
card that hears itself, its owner and the seat whose turn it is) times every way, and the others
over a short walk of the four seats; the grids come first, so the cap of 500 cuts only walks. The
slot order of the cards on the battlefield and in each hand alternates from one case to the next.
Its wrong engines, the first three wrong compiles of `cr_compile_discard` (`gx-compile::discard`)
and the last two engine points of `eng_discard`:

- `DiscardRowAnySeat`: the row names any player, so a watcher of its controller's discards hears an
  opponent's and a watcher of opponents' hears its controller's. It fails only cases where the rule
  names no trigger for the pair of seats, never a `milled` one.
- `CycleRowHearsAnyDiscard`: a "cycle" row without the cycling mark. It fails only `spell` and
  `cost` cases of the cycle classes.
- `OwnDiscardRowOnBattlefield`: a card that hears itself keeps the battlefield as its row's zone,
  so it never triggers from the graveyard. It fails only cases of the cards that hear themselves.
- `DiscardHearsAnyCause`: every move to a graveyard is a discard. It fails `milled` cases, and
  `spell` cases where the resolved sorcery's own move to the graveyard is heard.
- `OwnDiscardHeardFromGraveyardOnly` (`gx-view::trig_index`): a card that hears itself is listed
  from a graveyard only. It fails every `exiled` case and no other (the test asserts the set).

All five are also killed by a tracked scenario
(`scenarios/701/a-real-opponent-discard-watcher-hears-each-card-and-not-its-own-controller.scn`,
`scenarios/702/a-real-cycle-watcher-hears-a-cycled-card-and-not-a-plain-discard.scn`,
`scenarios/702/a-real-card-triggers-from-the-graveyard-when-cycled-and-not-when-discarded.scn`,
`scenarios/701/a-real-card-triggers-from-the-graveyard-when-its-owner-discards-it.scn`,
`scenarios/702/a-real-cycled-card-a-replacement-exiles-still-triggers-its-own-cycle-ability.scn`).
Not in the grid: a watcher's discard under the replacement effect (a tracked scenario of CR 701.9c
has it), and a replacement effect that puts the card into a hand, a library or onto the battlefield
(#6687).
Measured at the commit this was written against: `discard-watch: 500 of 500 supported passed,
0 unsupported, 0 misfits, 0 findings`, the same bytes twice.

##### `devotion-cost`: a spell that costs less for its caster's devotion

The template of the cost reduction by devotion (#6647), played with real cards
(`template::devotion_cost`). The subject is a printed card whose cost is generic mana and
symbols of one colour, with "this spell costs {X} less to cast, where X is your devotion to" that
colour, and nothing else that changes what it costs. The boards are built from real creatures with
no abilities, picked from the release by their printed costs: one symbol of the colour, a symbol of
another colour only, and hybrid symbols with the colour where the release has such a creature.
Each case gives the caster exactly the mana of the reduced cost, or one unit less, and expects the
spell `castable`, or `not-castable`, from the printed costs alone: devotion is the number of mana
symbols of the colour among the mana costs of the permanents the caster controls (CR 700.5), a
hybrid symbol with the colour counts once, and the reduction is counted as the total cost
is determined and takes generic mana only (601.2f, 118.7a, 118.7c). The boards:

- `empty`, `one`, `hybrid`, `off`: nothing; one symbol of the colour; the hybrid creature; a symbol
  of another colour (devotion 0);
- `over`: one more symbol of the colour than the cost has generic mana, so only the coloured
  symbols are left to pay;
- `theirs1` to `theirs3`: each other seat in turn controls one symbol of the colour (devotion 0);
- `mixed`: the caster one symbol of the colour and one of another, the next seat one of the colour.

Every subject is played at every seat, on every board, with both pools; the slot order of the
battlefield alternates from one case to the next. A spell with a target creature is not played at
the empty board, where it has no target whatever it costs. Its wrong engines:

- `DevotionReductionIgnored` (`eng_devotion_cost`, `gx-core::control::cast::affinity`): nothing is
  taken off. It fails only `exact` cases where the caster has devotion.
- `DevotionReadsAnyController` (`eng_devotion_cost`, `gx-view::chars::devotion`): every player's
  permanents count. It fails only `short` cases of `theirs` and `mixed`, and every `theirs` seat.
- `DevotionReductionAnyColour` (`cr_compile_devotion`, `gx-compile::casting`): the record counts
  every colour. It fails only `short` cases of `off`, `hybrid` and `mixed`.

Two tracked scenarios kill them too, each wrong engine at a fact of its own:
`scenarios/700/a-real-devotion-cost-reduction-takes-one-generic-for-each-symbol-its-caster-controls.scn`
(the first two) and
`scenarios/700/a-real-devotion-cost-reduction-counts-a-hybrid-symbol-once-and-no-other-colour.scn`
(the first and the third).
Measured at the commit this was written against: `devotion-cost: 208 of 208 supported passed, 0
unsupported, 0 misfits, 0 findings`, the same bytes twice.


`gx-template --all` (or `--only NAME`) prints `NAME: X of Y supported passed, Z unsupported, M
misfits, F findings` per template, the same bytes on a second run; a failing case is written as an
ordinary `.scn` under `--out`.

Which template comes next, and what each one earns: `gx-template --gaps --kills` in a debug build
(`--top N`, default 20). `--gaps` (`template::gaps`) ranks pairs of effect families, each family a CR
section of the ledger: a compiled nonland card holds a pair when one of its abilities' parser kinds
falls in both, and a precon slot when its card does (lists from `$GX_DECKS_DIR/precons`, else
`~/.cache/gaussian/decks/precons`); a tracked scenario or a generated case crosses a pair when its
cited ids fall under both sections. It prints the uncovered pairs by precon slots, then cards: the
next templates' order. `--kills` (`template::kills`) tries each template's passing cases on the
template's own wrong engines and on those whose rows name an id of a CR rule the case cites (`613`
for `613.4b`, `702.19` for `702.19b`: wider than the ledger's exact id), lists those a case kills
at an `[expect]` fact, then tries each killed one on every passing tracked scenario, citing ones
first (`gx-ledger --mutant M --files ...`), and lists those none kills.
Measured at the commit this was written against, on four threads (`GX_RUN_THREADS=4`): `--gaps`
about 80 seconds, `--kills` about 13 minutes; every wrong engine a template kills, a tracked
scenario kills too. With `token-zone` (#6485): 135 killed by a template's case, and one,
`TokenLeavingCeasesAtOnce`, by no tracked scenario; tokens with zone-change triggers is no longer
an uncovered pair (668 left). With `token-sac` (#6485): 135 killed by a template's case, and two,
`TokenLeavingCeasesAtOnce` and `CostSacrificedTokenSkipsDying`, by no tracked scenario; tokens with
sacrifice and zone-change triggers with sacrifice are no longer uncovered (666 left). With `draw-sac`
(#6485): 142 killed by a template's case, and three, the two above and `ReplacedEmptyDrawEndsDraws`, by
no tracked scenario; draws with sacrifice and with zone-change triggers, and replacement effects with
sacrifice and with zone-change triggers, are no longer uncovered (662 left). With `tokens-fly` (#6485):
155 killed by a template's case, and four, the three above and `TokenFlyingUnreadInBlocks`, by no
tracked scenario; tokens with flying, with attacks and with reach, and attacks with flying and with
reach, are no longer uncovered (656 left). With `life-zone` (#6485): 169 killed by a template's case,
and five, the four above and `ZeroLifeWaitsForEmptyStack`, by no tracked scenario; life with
zone-change triggers and with destroy, and zone-change triggers with destroy, are no longer uncovered
(653 left). With `mana-sac` (#6485): 175 killed by a template's case, and six, the five above and
`ManaSacrificeDeathUnheard`, by no tracked scenario; mana with sacrifice is no longer uncovered (652
left). With `haste-grant` (#6485): 182 killed by a template's case, and seven, the six above and
`TakenHasteUnread`, by no tracked scenario; continuous effects with haste is no longer uncovered (651
left). With `discard-watch` (#6647): 191 killed by a template's case, and the same
seven by no tracked scenario; it deepens one family (discard triggers of real cards) and crosses no new
pair (651 left). With `devotion-cost` (#6647): 194 killed by a template's case, and the same seven
by no tracked scenario; it deepens one family (cost reductions of real cards) and crosses no new pair
(651 left).

### Proof templates

A template above plays a sample of cards to test an interaction. A **proof template**
(`gx-scenario::proof`) plays *every* card whose typed text it can read, and asks one thing: does
the card do what it says? Its unit is the card, and nothing it generates is tracked: the
repository holds the templates, how many cards each must prove and the cards it is known to
differ on (`tests/proof.rs`), not a file per card.

The expected result comes neither from the engine nor from the front end:

- `proof::text` reads the **release's own typed form** of one ability (the record of
  `faces.jsonl.gz`, before `gx-front` lowers it) into a small form of its own. A card that is
  lowered wrongly therefore fails. The reader is strict: a field it does not know is no case,
  never a guess.
- `proof::world` follows that form by the rules on a model of the board: life, zones, tokens,
  counters, sizes, keywords, legal targets, state-based actions. It shares no code with the
  engine or the compiler. What it does not model is no case.
- `proof::cases` writes a four-seat board (`proof::board`), plays the card, answers every question
  with what the model chose, and states every fact of the board after it: each seat's life, hand,
  library, graveyard and tokens, and each object's zone, controller, tapped state, size, damage,
  counters and keywords. At each question it states what is offered and what is not. A text that
  would change nothing on the board is no case.

The front end answers one question only: whether the card compiles. Where the rules leave the
prompting or shuffle order open (a forced pick, CR 608.2d, 609.3; one or two questions for an
optional payment or choice, CR 118.12, 608.2d; a shuffled library, CR 701.24a, 701.24b), the model
accepts either legal form and asserts `tape-empty` rather than a shuffled order.

| Template | Plays | Wrong engine |
|---|---|---|
| `proof-spell` | an instant or sorcery with one spell ability, each of its modes in turn; with kicker paid and not, and again from the graveyard with flashback | `ResolvingSpellDoesNothing` |
| `proof-enters` | a permanent with one ability that triggers as it enters | `ResolvingAbilityDoesNothing` |
| `proof-activated` | a permanent on the battlefield, each activated ability in turn, its cost paid; and one that works only in the hand or the graveyard | `ResolvingAbilityDoesNothing` |
| `proof-triggers` | a permanent on the battlefield, each ability in turn that triggers on a step, an attack, combat damage, a death, a permanent that enters or a spell | `ResolvingAbilityDoesNothing` |
| `proof-mana` | a permanent tapped for mana, each way in turn, and what the pool then pays for | `ManaAbilityAtPriorityProducesNothing` |

| `proof-stands` | a permanent that enters tapped or with counters, or whose static abilities change sizes, colours, types or keywords; where a condition decides, once with it and once without | the wrong lowerings below |
| `proof-keywords` | a permanent, each of its keywords and combat rules in turn on a board where the rules give another result without it | `KeywordsUnread` |
| `proof-offers` | one ability that changes what a player is offered or how combat damage falls (haste, flying or reach as a block, flash, trample, an aura's target, equip), with the object that must not be offered beside the one that must; checked by switching the ability off | none |

The first two wrong engines finish the object without following its text (an engine point in
`gx-core::control::resolve`), so a case that passes under one checked only that the card was
played. Four **wrong lowerings** (`gx-front::lower::misread`) test the other half:
`AmountsReadOneHigher` lowers every written number one too high, `OpponentsReadAsEveryone`
lowers "your opponents" as every player, `CountsReadOneHigher` lowers every written count or
repetition one too high, and `KeywordsUnread` lowers a card without its keywords and source-only
combat or untap rules. The model follows the same misread text, which says for each case whether a
stated fact would change; every case where one would must fail, and a card whose misread text would
pass unchanged is blind and not counted.

A case has a second half where the first shows too little: what a regeneration shield, a
prevention shield or a delayed trigger does is stated after the damage, the destruction or the step
it waits for, and an "until end of turn" continuous effect advances to the next player's upkeep to
verify it ends at cleanup (CR 514.2, 502.3). A keyword counts as shown only if the model writes
another case for the same card without it; ward, hexproof and landwalk also have a case in which
they must not matter.

What these counts call proved is a board that passes and claims the ability; no ability is switched
off, so they do not say a board would notice it missing (**What stays shown** does). `proof::counts` reports three totals: cards with >=1 ability proved by passing non-blind cases,
cards with every printed ability proved (every clause claimed by a check that can fail), and
(apart) those with every ability proved where an `if`, `may` or `any of` ran on one side only,
plus each unclaimed clause's card count. Pull requests run a shape sample (`//crates/gx-scenario:proof`,
one card per atomic ability part across all seven templates on 1 CPU, under 60 s). The full run
costs ~19 CPU minutes, is not in CI and stays manual: run `bazelisk test //crates/gx-scenario:proof_{a,b,c,d,e,f,g}`
(enforcing floors) or `cargo run -p gx-scenario --bin gx-template -- --proof --real`.

A card of a template's kind with no case is counted and named with its reason in the test's log
and by `gx-template --proof [--out DIR]`, which also prints one line per card that differs and
writes its scenario to `DIR`. A difference is the engine's, the front end's or the template's
mistake: settle it with the rule and the card's text before any of them is changed.
`GX_ACTED=FILE` makes any run append one line per scenario with what each card in it did
(`run::engine::acted`), from which coverage is counted.

**What stays shown.** `tests/proof_shown/` holds a file per template with a line per card that
has a passing board: the first eight characters of its Oracle id and a mask of abilities. Bit `k`
says that a board claiming the whole of ability `k` fails an expectation when `k` is made to do
nothing (`run::engine::without`, for tests only): an ability with a body keeps its cost, event and
targets and loses its effects, so it is still activated; any other is taken out. A refused action
or a board that cannot be set up counts for nothing. A mask can be 0. The targets `proof_h` to
`_n` fail
when a listed card has no passing board or loses a bit; a line goes only by hand. The full run on
main has `proof_a` to `_p`, where a missing card-data release fails them instead of skipping. To add
what is new, run them through Cargo with `GX_SHOWN_WRITE` naming the directory:
`GX_SHOWN_WRITE=$PWD/crates/gx-scenario/tests/proof_shown cargo test -p gx-scenario --test tests --
--ignored still_shown --test-threads=1`.

### The payment check

`crates/gx-scenario/tests/payment_truth.rs` compares what the engine offers with a second program
that tries every order of making mana. A play that some order pays for has to be offered (CR
601.2g, 601.3, 602.2b), and one that no order pays for must not be. The second program
(`payment_truth/truth.rs`) is written from the rules and shares no code with the engine: not its
payment judge, not its count of mana, not its reading of the cards.

| File in `tests/payment_truth/` | What it holds |
|---|---|
| `cards.txt` | what each card costs and makes, read by hand from the printed card, by Oracle id |
| `fixed.txt` | the smallest boards of the payment bugs so far, each with the answer that the rules give, and with `alone` where automatic payment has to pay without a question in the payment window; on these the engine also compares each count of a payment window with the search that it saves, and stops where they differ |
| `known.txt` | the boards that the engine gets wrong today, each with its open issue and what is wrong |

The other boards are dealt from a fixed seed (`deal.rs`): board `i` of a deal has its own seed, so
adding a card or a deal changes no other board.

**Automatic payment.** Where the play can be paid for and is offered, a second board (`auto ...`)
begins it with automatic payment on. That may ask, so every answer that the engine lists is tried
(`auto.rs`), until one leaves the play on the stack. If none does, automatic payment has lost a
play that it had to pay for (CR 601.2g, 601.2h). A play that is still hidden is not tried: its
`auto` board counts from the change that offers it.
It is wrong too when the player has to make the mana in the payment window although sources pay that
only tap, and do nothing else than add mana (`auto-asks`, `Sources::Plain`). What stays the player's
choice is in 05 ("Still asked"): a source that does something more is, and so is a cost with a pip that
takes 2 life in place of its colour. One card of `cards.txt` with a craft cost stands for the costs that
the payment search does not hold.

**The payment window.** A third board (`window ...`) begins the play and reads the first window. For
each mana ability `truth.rs` says whether it can be announced now and whether some order still pays for
it and for the play; its own mana may be made after that (CR 602.2b, 605.3a). The window fails when nothing it lists leads to a finished payment (`window-stuck`), and
when it leaves out an ability that does (`window-hides`, CR 601.2g, 605.3a). It also fails when it
lists one that leads nowhere (`window-dead-end`), but only where 05 promises not to ("A tap gives
up the source's other abilities"): the source only taps, and another of its abilities does lead
there. Not read: a window whose pool pays already, permanents that give others a mana ability, and
abilities that pick several colours at once.

**Counters.** `28c0fd21+3` on a board is a permanent with three counters. One deal is about abilities whose cost takes
counters, of any kind, from among creatures or from one, beside mana abilities that take a counter of their own source
(CR 118.3, 601.2h). The first 150 of it have to find two wrong engines that give one counter to both.

**Paying by hand.** A `pay ...` board begins the play and taps its permanents for mana in the order of
its line. At the end the play is paid for, or the player says which mana is spent. A tap that leaves too
little life for the cost is legal (CR 605.3a), but the play could then only be taken back whole (CR 118.3,
119.4, 601.2h, 734.1). 05 leaves such an answer out while another one pays ("What the window lists"), so
the board fails when the window offers that tap.

**Taps only.** `truth.rs` can leave out every source whose cost is more than its own tap
(`Sources::TapsOnly`), for the game option of that name. The engine is not compared with it yet.

**When it fails.** A board outside `known.txt` came out wrong, or a listed one is wrong in another
way than its line says: the message has the board, the
smallest one with the same mistake, and a scenario that shows it. Or a listed board came out
right: take its line out, in the change that cured it. Never add a line for a mistake that the
change itself brings; a line needs an open issue.

**When it runs.** On a pull request that touches the engine: the fixed boards, all known ones and
1,500 of each deal (300 of the one about counters), about 9,900 different ones, and automatic payment and the
window on the first 500 of each (150 of that one). The packed search ([05](05-cast-resolve.md#packed-rows)) is held against the same
program there: on the fixed boards, one in eight of the known ones and 150 of each deal, and by hand on
all (`the_packed_search_on_the_full_deal`). The deals in full (6,000 of each, 40,878 different boards)
are four targets of their own (`payment_truth_a` to `_d`, tagged `manual`), which only the full run
on main names (`MAIN_ONLY` in `tools/ci/shard.py`). Boards are dealt to them by their number, and
within a target to its processes when it has a `shard_count` (`TEST_TOTAL_SHARDS`,
`TEST_SHARD_INDEX`): each number is played once, and the time limit holds for each process. By hand: `bazelisk test //crates/gx-scenario:payment_truth_a`.

**What it does not see.** Convoke, delve, X, costs paid with cards in hand, hybrid mana,
restricted mana, reductions and permanents that stop abilities; and, but for the few boards that
begin with `pay`, `auto` or `window`, what happens after the play is begun. That automatic payment
taps a source too many, or asks where a plan pays that gives something up, is no failure here.

### Real steps inside a listing

`crates/gx-scenario/tests/trials.rs` runs every scenario of the corpus once more and, at each
decision, does two things that must change nothing (`run::trials`). Three targets play a third of the
corpus each:

<details>
<summary>What is checked at each decision: 6 rows</summary>

| Check | What must hold |
|---|---|
| Real steps ([05](05-cast-resolve.md#real-steps-inside-a-listing)) are made and taken back at places inside every listing (the first eight, then each whose number is a power of two), for each seat's mana abilities | the list, the state hash and every generation but the undone facets' are those of a run without them |
| The same decision is listed from the `derived` the game has, from one whose keys are cleared, and from one of zeros | the three lists are equal |
| A listed mana ability is made as a trial and by the player's own answers (with automatic payment a trial also asks which mana pays for it, and is given the game's own way) | the two boards are equal |
| Each closed packed row ([05](05-cast-resolve.md#packed-rows)) of the seat that decides is made as a trial, alone and after one other (`crates/gx-scenario/tests/packed.rs`) | the board is the one the records say, and so are the rows usable next and their picks |
| The packed search ([05](05-cast-resolve.md#packed-rows)) is asked about every payment the listing asks about, and about the one that is open (`crates/gx-scenario/tests/asked.rs`) | a plan ends with the play paid; after a no, no answer that is tried does |
| At each question each player leaves, on copies of the game, and what follows is answered, with the first answers and with the last ([04](04-control-stack.md); `crates/gx-scenario/tests/leaves.rs`) | each question has an answer and the game takes it (CR 104.3a, 800.4a) |

</details>

Three engines that are wrong on purpose show that it can fail: one that keeps the undone `CONTROL`
generation, one that puts every generation back, one that puts nothing aside. The check is on in
builds with debug assertions only and only on the thread that asks for it.

**What it does not see.** Trials in whole games, and abilities a trial does not begin.

### A game that is saved and loaded

`crates/gx-scenario/tests/reloads.rs` runs every scenario of the corpus once more and saves and loads
the game after its setup and after every action; the run goes on as the loaded game (`run::reloads`).
Three targets play a third of the corpus each. A loaded game has no views until they are asked for,
so a reader that takes them without asking answers otherwise there. At each load these must hold:

| Check | What must hold |
|---|---|
| The views of the played and of the loaded game | equal |
| The open question: who is asked, its kind, its list | equal |
| The first, the middle and the last answer, given in copies of both games | the two boards are equal, or both refuse |
| The loaded game, saved again | the same bytes |

A load that is wrong on purpose shows that it can fail: a life total that is off, and empty views that
count as made. The check is on in builds with debug assertions only.

**What it does not see.** The other answers of a long list, and a game saved in the middle of a step.

### Failure modes

<details>
<summary>Full numbers: failure modes, 13 rows</summary>

| Case | CR | Handling |
|---|---|---|
| A file does not parse | none | `invalid` with the line and the message; the corpus test fails |
| A cited id is not at the pin (a CR update renumbered it) | none | `invalid` at the `cites` line; the pin bump fixes the citation in the same change |
| A scenario runs past its budget | none | `fail` at the action that crossed it |
| A scenario runs past 2 s | none | the gate's supervisor kills the process; the scenario counts as `fail` |
| The tape runs out, or a result's kind does not match | 705.1, 706.1 | the engine refuses the action; `fail` at that line, which names the `tape` line that is missing and the number of results ([03](03-events-journal.md)) |
| Two rule maps home one id | none | a ledger problem and a `check.py` failure |
| An expectation the engine cannot observe yet | none | `Observed::Unknown`; the run is `dry`, never `pass` |
| The run ends with a choice open that no `decision` expectation asserts | none | `fail` at line 0 |
| An `op` runs while a decision is already posed: the posed legal list is not listed again, so `offered` and `castable` read the list from before the op (known defect, not fixed: see "Scenarios") | none | write the op before the first expectation that poses the decision, or change the state with a decision verb instead |
| An `op` action suspends at a replacement choice with batches still to emit (`DRAW n`, `DEAL_DAMAGE`) | 616.1 | `not-impl`: the one-op routine has no `Resolve` frame to restart it; a one-batch op (several objects included) ends with its batch. A resolving spell's op restarts through its `Resolve` frame, so a scenario casts a spell to prove a restart |
| A setup line, tape result or action the engine cannot run yet | none | `Refusal::NotImpl`: the run is `not-impl` with the reason at that line, counted as `dry` |
| A `def` the engine cannot hold: a cost part over 15 objects, over 15 cost parts, a filter over its atoms or with two patch words, over 1,024 `def` lines (each routine band, abilities `0x1000`, triggers `0x3000`, statics `0x5000`, holds 1,024 rows of 8), over 8 statics on one row | 602.2b | `invalid` at the `def` line (parse), or `fail` at that line (`ScenarioProgram::new`) |
| Production and harness change a shared interface, so `gx-ledger` fails to build with production paths reverted to base (`unrevertable`) | none | reported with the first compiler error and location; exits 0 even under `--strict` so interface-changing pull requests are not falsely blocked |

</details>

## Scenarios

<details>
<summary>Every scenario and what it proves: 40 rows</summary>

| Scenario | Proves |
|---|---|
| `scenarios/400/moved-object-is-new.scn`: a creature put into the graveyard; the battlefield handle is stale, the card is found there | 400.7 |
| `scenarios/605/mana-ability-pays-during-a-cast.scn`: a spell cast from an empty pool, paid by a mana ability in the mana window, with no stack | 605.3a, 601.2g |
| `scenarios/602/an-ability-that-draws-uses-the-stack.scn`: an ability that adds mana and draws goes on the stack; nothing happens until it resolves | 602.2a, 605.1a, 117.3c |
| `scenarios/601/x-is-announced-and-paid.scn`, `a-mode-is-announced.scn`, `divided-shares-are-chosen-at-cast.scn`: X, a mode and shares announced at casting | 601.2b, 601.2f, 601.2d |
| `scenarios/608/a-resolving-draw-two-restarts-after-each-choice.scn`: a resolving draw of two meets two draw-two replacements; the op restarts after each choice, eight cards | 608.2c |
| `scenarios/800/a-departed-seat-is-skipped.scn`: four seats, one concedes; the other three play on and its turn never begins | 800.4, 800.4k, 104.3a, 117.3a |
| `scenarios/119/set-life-is-gain-or-loss.scn`: life set from 14 to 10, then to 15; one loss event, then one gain event | 119.5, 119.3 |
| `scenarios/121/draw-from-empty-library.scn`: an optional draw with an empty library is taken; the seat loses at the next check | 121.3, 704.5b |
| `scenarios/101/apnap-each-player-sacrifices.scn`: four-seat Commander, each player sacrifices one creature, chosen in turn order from the active seat | 101.4 |
| `scenarios/508/unblocked-attacker-deals-its-power.scn`: four seats, one attacker of two at the second seat; it taps, only that seat loses 2, it leaves combat at end of combat | 508.1a, 508.1b, 508.1f, 510.1a, 511.3 |
| `scenarios/508/two-seats-are-attacked-at-once.scn`: four seats, two seats attacked; the attacked seats declare blockers in turn order, the unattacked one is never asked | 508.1b, 509.1a, 510.1a |
| `scenarios/509/blocked-creatures-trade.scn`: a 3/3 blocked by a 2/2; both deal damage at once | 509.1a, 510.1d, 510.2 |
| `scenarios/506/blocker-leaves-attacker-stays-blocked.scn`: the blocker is exiled; it is out of combat, the attacker stays blocked and deals no damage | 506.4, 509.1h, 510.1c |
| `scenarios/302/haste-lifts-summoning-sickness.scn`, `a-sick-creature-cannot-pay-tap.scn`: four seats; a sick creature is not offered as an attacker or for a `{T}` cost, one with haste and a sick artifact are | 302.6, 702.10b |
| `scenarios/702/*.scn` (11 files) and `scenarios/510/first-strike-kills-blocker-first.scn`: four seats, one keyword rule each: defender, vigilance, flying and reach, menace, first and double strike, trample with deathtouch, deathtouch, lifelink with infect, infect and wither on a creature, indestructible | 702.2b, 702.2c, 702.3b, 702.4b, 702.7b, 510.4, 702.9b, 702.17b, 702.111b, 702.19b, 702.15b, 702.90b, 702.90c, 702.80b, 702.12b, 702.20b, 120.3b, 120.3d, 120.3f |
| `scenarios/800/a-leavers-objects-leave-in-one-batch.scn`, `active-seat-concedes-turn-runs-on.scn`, `an-attacked-seat-leaves-before-damage.scn`; `scenarios/104/last-seat-standing-wins.scn`, `every-seat-loses-at-once-is-a-draw.scn`: four seats leaving through `game::leave` | 800.4a, 800.4j, 800.4e, 104.2a, 104.4a |
| `scenarios/122/a-flying-counter-grants-flying.scn`: a `counter flying 1` setup flag; layer 6 grants flying, so a seat with no flier or reach is not asked to block | 122.1b |
| `scenarios/701/equip-attaches-the-equipment.scn`: equip is not offered in the upkeep with its cost in the pool, is in the main phase, and attaches | 701.3a, 702.6a |
| `scenarios/704/an-aura-whose-host-dies-goes-to-the-graveyard.scn`, `equipment-on-a-non-creature-falls-off.scn`, `an-attached-creature-becomes-unattached.scn`: the three attachment checks | 704.5m, 704.5n, 704.5p |
| `scenarios/303/an-aura-spell-enters-attached.scn`, `scenarios/608/an-aura-with-an-illegal-target-goes-to-the-graveyard.scn`: an Aura spell's target, entering attached, and its illegal-target fallback | 303.4a, 608.3c, 608.3e |
| `scenarios/702/protection-from-a-colour.scn`, `protection-prevents-damage.scn`: protection from a colour against targeting, Auras, blocking and damage | 702.16b, 702.16c, 702.16e, 702.16f |
| `scenarios/702/landwalk-unblockable-while-the-defender-has-the-land.scn`: a swampwalker is not offered as blocked while the defender controls a land with the swamp subtype; an attacker without it is (`LandwalkIgnored`) | 702.14c |
| `scenarios/614/destroyed-this-way-counts-the-replaced-out.scn`: a set-op sorcery through the card table; the replaced-out creature is not in the moved set | 614.1a |
| `scenarios/601/x-is-announced-and-paid.scn` (cites widened), `608/a-creature-spell-enters-the-battlefield.scn`: a cast card is on the stack; a creature spell enters the battlefield | 601.2a, 107.3a, 608.3 |
| `scenarios/508/no-attackers-skips-to-end-of-combat.scn`, `510/priority-after-combat-damage.scn`: the steps after declaring attackers | 508.8, 510.3 |
| `scenarios/704/drew-from-an-empty-library-loses.scn`, `ten-poison-counters-lose.scn`: the seat checks | 704.5b, 704.5c |
| `scenarios/120/damage-results-by-recipient.scn`, `damage-from-a-departed-source.scn`: damage to a seat, a creature and a planeswalker; from a source that left | 120.3, 120.3a, 120.3c, 120.3e, 608.2h |
| `scenarios/701/equip-to-the-same-host-does-nothing.scn`, `an-unattached-equipment-stays.scn` | 701.3c, 701.3d |
| `scenarios/702/` flash, hexproof, shroud, haste with a `{T}` cost, and five evasion files (intimidate, shadow, horsemanship, fear, skulk) | 702.8a, 702.11b, 702.18a, 702.10c, 702.13b, 702.28b, 702.31b, 702.36b, 702.118b, 509.1b |
| `scenarios/903/deck-size-is-checked.scn`, `deck-singleton-is-checked.scn`, `deck-identity-is-checked.scn`, `commander-x-leaves-room-for-the-tax.scn`; `800/an-attacked-seat-leaves-before-damage.scn` gains a mutant | 903.5a, 903.5b, 903.5c, 903.8, 107.3a, 802.3 |
| `scenarios/602/a-sacrifice-cost-is-paid-on-activation.scn`, `a-sacrifice-cost-takes-another-creature-you-control.scn`, `an-ability-activated-only-as-a-sorcery.scn`; `119/paying-life-needs-that-much-life.scn`; `701/a-discard-cost-discards-the-chosen-card.scn`: activation cost parts and timing | 602.2b, 701.21, 701.21a, 119.4, 701.9, 701.9a, 701.9b, 602.5d |
| `scenarios/115/an-activated-ability-targets.scn`, `an-ability-whose-target-left-does-nothing.scn`, `a-trigger-chooses-its-target.scn`; `603/a-trigger-with-no-legal-target-is-removed.scn`: targets of abilities, the source as a target, a target gone at resolution | 115.1c, 115.1d, 603.3d |
| `scenarios/115/a-spell-is-not-its-own-target.scn`: a spell that targets a spell is not castable alone; with another spell on the stack its target decision offers that spell and not itself (`not-offered target`); an ability may target its own source | 115.5 |
| `scenarios/205/a-face-has-its-subtypes.scn`, `613/layer-four-changes-subtypes.scn`: face subtypes, a subtype filter, layer 4 add, remove and set | 205.3a, 613.1d |
| `scenarios/115/any-target-and-player-or-planeswalker.scn`, `a-creature-target-is-a-permanent.scn`; `108/a-you-own-target.scn`: what a target word means | 115.4, 115.2, 109.2, 108.3, 110.2 |
| `scenarios/102/each-opponent-is-the-other-seat.scn`, `109/each-creature-an-opponent-controls.scn`: an effect on each opponent and on each object of a filtered set | 102.2, 109.5 |
| `scenarios/709/a-split-card-is-cast-as-one-half.scn`, `716/an-adventure-resolves-into-exile.scn`, `712/a-transformed-permanent-shows-its-back-face.scn`, `707/a-spell-copy-may-take-new-targets.scn`, `514/cleanup-sba-gives-priority.scn`: faces, layouts, spell copies, the cleanup recheck | 709.3, 709.3b, 712.6d, 716.3, 716.3d, 707.10, 707.10c, 514.3a |
| `scenarios/613/an-aura-that-steals-moves-control.scn`, `611/control-returns-when-the-aura-leaves.scn`, `110/a-permanent-spell-enters-under-its-controller.scn`, `506/a-stolen-attacker-leaves-combat.scn`, `608/an-aura-with-an-illegal-target-goes-to-the-graveyard.scn` (widened): control change | 613.1b, 611.3a, 110.2a, 608.3b |
| A file with an undefined handle, a seat beyond `seats` and an id not at the pin: `invalid` at each line | the static checks |
| The same inputs twice: equal reports byte for byte | determinism |

</details>

![CR ledger status counts: dry engine at the old pin, and with the engine now](img/16-ledger.svg)

With only the dry engine nothing follows (top row). With `CoreEngine` the newest evidence row shows <!--num ledger.follows-->2,022<!--/num--> `follows`, <!--num ledger.partial-->112<!--/num--> `partial`
and <!--num ledger.not-impl-->436<!--/num--> `not-impl` of <!--num ledger.ids-->3,330<!--/num--> ids (`docs/hld/spec/evidence.json`, commit <!--num row.commit-->83b6cba17254<!--/num-->, <!--num row.date-->2026-12-30<!--/num-->).
