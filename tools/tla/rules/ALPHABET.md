# The event alphabet of the rules modules

Every rules module (one per rules section, [README](README.md)) says which **events** may follow which.
An event is one fact of a game that a judge at the table could see. The alphabet is fixed here, before any
module is written, so that two translators of one section, an engine's recorded run and a worked example of
the rules all speak of the same things. `Alphabet.tla` is the same list for TLC.

Nothing in this file is a rule. A row says what an event *is* and names the rule that defines the thing; what
may happen when is the modules' business.

## One shape

Every event is the record `[k, p, o, x]`:

| field | holds |
|---|---|
| `k` | the kind, one of the names below |
| `p` | a seat, a number from 1 in turn order; 0 when the kind has none |
| `o` | an object's number, or a count; 0 when the kind has none. Objects are numbered from 1 and a number is never reused in one game |
| `x` | a word that splits the kind; `""` when the kind has none |

## The kinds

| kind | `p` | `o` | `x` | the fact | defined by |
|---|---|---|---|---|---|
| `Start` | 0 | index of a snapshot | | the first event of every list: the game as it stands when the list begins | CR 103.1 |
| `TurnBegin` | the active player | 0 | `""`, `"extra"` | a turn begins; `extra` when an effect added it | CR 500.1, 500.7 |
| `StepBegin` | 0 | 0 | a step name | a step or a main phase begins | CR 500.1, 501 to 514 |
| `StepEnd` | 0 | 0 | a step name | that step or phase ends | CR 500.2, 500.3 |
| `Attack` | the active player | number of attackers | | attackers were declared (0: none) | CR 508.1 |
| `Grant` | the player | 0 | | a player receives priority | CR 117.3 |
| `Pass` | the player | 0 | | the player with priority passes | CR 117.3d |
| `Put` | its controller | the object | `spell`, `activated`, `triggered`, `copy` | an object goes on the stack: a spell as its cast begins, an ability as its activation begins, a triggered ability, a copy | CR 405.1, 601.2a, 602.2a, 603.3, 707.10 |
| `Done` | the player | the object | | the player finished casting the spell or activating the ability | CR 601.2i, 602.2b |
| `Undo` | the player | the object | | an unfinished cast or activation is taken back; the object is off the stack | CR 733.1, 601.2e |
| `Resolved` | 0 | the object | | the object finished resolving | CR 608.2n, 608.3 |
| `Gone` | 0 | the object | `countered`, `moved`, `fizzled`, `if`, `left` | the object left the stack without resolving: countered; moved elsewhere by an effect; no legal target left; its intervening condition was false; its controller left the game | CR 701.6, 608.2c, 608.2b, 608.2a, 800.4a |
| `Act` | the player | 0 | `mana`, `special` | a mana ability was activated and resolved, or a special action was taken (neither uses the stack) | CR 605.3, 116 |
| `Trig` | its controller | the ability | | an ability triggered; it now waits to be put on the stack. When it is put there, `Put` names the same number | CR 603.2 |
| `TrigDrop` | 0 | the ability | | a waiting ability is dropped and will not be put on the stack | CR 603.3d, 800.4d |
| `Check` | 0 | number of actions performed, 1 or more | | state-based actions were performed: that many, together, as one event. A check that finds nothing to do is not an event. A player who loses to one leaves by a `Leaves` with `lose` right after it | CR 704.3 |
| `Life` | the player | the new life total, 0 for any total of 0 or less | | a player's life total changed | CR 119 |
| `DrawEmpty` | the player | 0 | | a player drew from a library with no cards | CR 121.4 |
| `Poison` | the player | the new count | | a player's poison counters changed | CR 122.1f |
| `CmdDmg` | the player | the new highest total | | the most combat damage one commander has dealt that player changed | CR 903.10a |
| `Leaves` | the player | 0 | `lose`, `concede` | a player leaves the game | CR 104.3, 800.4a |
| `Over` | the winner, 0 for a draw | 0 | | the game is over | CR 104.1, 104.2, 104.4 |

Step names, in a turn's order: `untap`, `upkeep`, `draw`, `main1`, `begin_combat`, `attackers`, `blockers`,
`first_damage`, `damage`, `end_combat`, `main2`, `end`, `cleanup`. `first_damage` is the first of two combat
damage steps and is there only in a combat that has one (CR 510.4).

## The snapshot `Start` names

`Start`'s `o` indexes the constant `Snaps`, a sequence of records. A list that begins at the start of a game
names the game-start snapshot; a list that begins in the middle of a game (a test position) names the position.
A module reads the fields its section needs and must not assume anything the snapshot does not say.

| field | holds |
|---|---|
| `order` | the seats still in the game, in turn order (CR 101.4) |
| `active` | the active player, 0 before the first turn |
| `step` | the open step, `"none"` when none is (before the first turn, or between steps) |
| `turn` | how many turns have begun |
| `stack` | the stack, bottom first: records `[o, p]`, the object and its controller |
| `prio` | the seat that holds priority, 0 when none does |
| `passed` | the seats that have passed in succession since the last action (CR 117.4); empty when the holder has just received priority in a fresh round |
| `waiting` | abilities that have triggered and are not on the stack: records `[o, p]` |
| `life`, `poison`, `cmdr` | per seat of `order`, in its order: life total, poison counters, highest commander damage |

What a position's snapshot cannot say (who has passed so far in the open step, say) is unknown: a module
starts such a list without that constraint and never invents one.

## Object shapes from the card IR

`Sh(o)` is a constant operator: the shape of object `o`, a record of the facts of its card's IR that the
modules' rules read. `tools/tla/rules/ir.py` derives the shapes from the card data release.

| field | from the IR | read by |
|---|---|---|
| `tg` | the ability's or spell's `announcement.targets` is not empty | CR 608.2b |
| `iif` | a triggered ability's `intervening_if` is present | CR 603.4, 608.2a |
