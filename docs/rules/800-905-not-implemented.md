# CR 800 to 905 Rules Not Implemented Yet

Three multiplayer groups and the two small casual variants are mostly `deferred` (D23): they land
additively through [15](../hld/15-everything-in.md), on the seat record's reserved team field, the reserved scheme
deck zone and the shared team turns of the `Turn` frame, changing no existing record format. Only
two groups are built or partly built: attack multiple players (CR 802) and Free-for-All (CR 806).
They come first; every deferred row follows under its CR group. Mechanism:
[multiplayer and Commander](../hld/13-multiplayer.md), [combat](../hld/10-combat.md). Terms:
[glossary](../glossary.md).

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

## Built or partly built

### CR 802 Attack multiple players

Attack multiple players lands first: Commander and Free-for-All use it (CR 903.2, 806.2b). It lives in
`control::combat` as a per-attacker target and APNAP order for blocks and damage. Each attacker picks a
player, planeswalker or battle of a defending player, one attacker per action (D16). Restrictions and
requirements that name no player are checked over the whole attacking group; each defender's block
legality ignores the other defenders' attackers and blockers. It reads `SEAT_STATUS`, `TURN` (APNAP) and
the `CONTROLLER` of attack targets, and writes only `COMBAT` through `DeclareAttacker` and
`DeclareBlocker`: one target check per attacker and target kind, one APNAP rotate per declaration round,
no allocation.

![Flow for CR 802 from DeclareAttackers frame to COMBAT: 9 boxes, coloured steps, decisions and stores.](img/800-905-not-implemented-1.svg)

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 802 | Group title | none | `definition` | none |
| 802.1 | The active player may attack several players, or one | `gx-core::control::combat` declare attackers | `frame` | follows: the only mode; gx follows |
| 802.2 | Every opponent is a defending player | `gx-core::control::combat` defending set = opponents minus left mask | `frame` | follows; gx follows (1 scn): `scenarios/802/each-attacked-seat-blocks-only-its-own-attackers.scn` |
| 802.2a | "Defending player" means the one an attacker attacks | `gx-compile::filter` ctx operand resolves per attacker | `compile` | follows; gx follows |
| 802.3 | Each attacker chooses a player, planeswalker or battle | `gx-core::control::combat` per-attacker target | `decision` | follows; gx partial (802.3 partial) |
| 802.3a | Restrictions not naming a player apply to the whole group | `gx-core::control::combat` group check: `combat::require::pref` lets a requirement that names no player ("attacks each combat if able", `ch_flag::MUST_ATTACK`) be obeyed at any defending player or planeswalker; scenario `a-requirement-naming-no-player-is-met-at-any-defender` (four seats), mutant `RequirementNamesNextOpponent` (`rules_r7`) | `check` | partial: known approximation; gx partial: the first sentence (a requirement naming no player) is proven; a restriction that names a player is two combat-check kinds (`CantAttackYou`, `CantAttackUnless`, #4338) that real cards now lower to (`gx-front::lower::rule`, `gx-compile::combat::attack_where`): scenarios `a-real-card-bars-attacking-its-controller-and-no-one-else`, `a-real-aura-bars-attacking-you-and-your-planeswalkers`, `a-real-attacker-that-must-attack-may-not-attack-the-barred-player` and `a-real-creature-attacks-only-a-player-who-controls-an-island` (four seats); goad's requirement (701.15b) is the only requirement that names a player |
| 802.3b | A band attacks one player, planeswalker or battle | `gx-core::control::combat` band check | `check` | follows; gx not-impl: no scenario cites it |
| 802.4 | Defending players declare blockers in APNAP order | `gx-core::control::combat` APNAP declaration rounds | `frame` | follows; gx partial (802.4 partial) |
| 802.4a | Block only with your creatures, only attackers of you or yours | `gx-core::control::combat` block legality | `check` | follows; gx follows (1 scn): `scenarios/802/each-attacked-seat-blocks-only-its-own-attackers.scn` |
| 802.4b | Block legality ignores other defenders' combats: company for a blocker is counted among its own player's blockers | `gx-core::control::combat` per-defender check | `check` | follows; gx partial (802.4b partial) |
| 802.5 | Combat damage assigned in APNAP order | `gx-core::control::combat` damage assignment | `frame` | follows; gx n/a: `scenarios/unobservable.txt`, only the attacking seat divides damage (one blocker blocks one attacker), so the APNAP order cannot be seen; reopen when blocking several attackers lands (#2391) |

### CR 806 Free-for-All

Free-for-All is the multiplayer column of every `gx-prog::format` row, with attack multiple players and
no range of influence.

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 806 | Group title | none | `definition` | none |
| 806.1 | Players compete as individuals | `gx-prog::format` multiplayer column (Free-for-All) of every row | `table` | follows; gx follows |
| 806.2 | Options are fixed before play | `gx-prog::format` row, read once at game start | `table` | follows; gx follows (free-for-all-attacks-two-seats-across-the-table) |
| 806.2a | Range of influence usually unused; equal if used | `gx-prog::format`: range of influence never set | `table` | follows; gx follows |
| 806.2b | Exactly one of attack left, right or multiple | `gx-prog::format`: attack multiple players | `table` | follows; gx follows (1 scn): `scenarios/806/free-for-all-attacks-two-seats-across-the-table.scn` |
| 806.2c | No deploy creatures | `gx-prog::format`: deploy never set | `table` | follows; gx n/a: `scenarios/unobservable.txt` (D-PB3) |
| 806.3 | Random seating | `gx-core::control::game` start: seat order from the table; a random seating travels as a random result | `frame` | deviates: seats not randomised; gx not-impl: no scenario cites it |

## Deferred: CR 801 to 805 multiplayer options

Range of influence, attack left and right, deploy creatures and shared team turns.

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 801-801.18 | Limited range of influence option (every id) | `gx-view::seat_view` range mask per seat, read by `gx-compile::filter` player operands; partial wins in `gx-core::control::game` ([15](../hld/15-everything-in.md)) | `deferred` | not-impl: host offers no such option |
| 803-803.1b | Attack left and attack right options | `gx-prog::format` option; `gx-core::control::combat` defending set = neighbour seat ([15](../hld/15-everything-in.md)) | `deferred` | not-impl: host offers no such option |
| 804-804.2 | Deploy creatures option | `gx-core::control::combat` deploy step over the team field ([15](../hld/15-everything-in.md)) | `deferred` | not-impl: no teams |
| 805-805.10f | Shared team turns option | `gx-core::control::turn` shared team turn over the team field ([15](../hld/15-everything-in.md)) | `deferred` | not-impl: no teams |

## Deferred: CR 807 to 811 multiplayer variants

Grand Melee and the team variants (Team vs. Team, Emperor, Two-Headed Giant, Alternating Teams) use the
seat record's reserved team field, and the `Turn` frame's shared team turns (805) and turn markers (807)
come from reserved capacity. Two-Headed Giant is open for this year.

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 807-807.5b | Grand Melee: several simultaneous turns, turn markers | `gx-core::control::turn` turn markers, several active seats ([15](../hld/15-everything-in.md)) | `deferred` | not-impl: no such variant |
| 808-808.5 | Team vs. Team | `gx-prog::format` row; `gx-state::store` team field ([15](../hld/15-everything-in.md)) | `deferred` | not-impl: no teams |
| 809-809.7 | Emperor | `gx-prog::format` row; team field, range of influence (801) and deploy (804) ([15](../hld/15-everything-in.md)) | `deferred` | not-impl: no teams |
| 810-810.11 | Two-Headed Giant | `gx-prog::format` row; team field, shared life, shared team turns in `gx-core::control::turn` ([15](../hld/15-everything-in.md)) | `deferred` | not-impl: no teams |
| 811-811.5 | Alternating Teams | `gx-prog::format` row; `gx-state::store` team field ([15](../hld/15-everything-in.md)) | `deferred` | not-impl: no teams |

## Deferred: CR 904 to 905 Archenemy and Conspiracy Draft

Archenemy needs a team of one against a team (CR 904.2), a scheme deck in the reserved scheme deck zone and,
in its Commander option, a shared team life total read through the team field. Conspiracy Draft needs
draft-time actions (CR 905.2), recorded at game setup by `gx-prog::format`, and conspiracies in the command
zone, which `control::game` reads before the first turn. Until the landing, a game requested with an
Archenemy or Conspiracy format is refused at build time with the variant named.

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 904-904.11 | Archenemy: teams, scheme deck, setting schemes in motion | `gx-prog::format` Archenemy row; scheme deck zone, team field and the scheme routine in `gx-core::control::step` ([15](../hld/15-everything-in.md)) | `deferred` | not-impl: host offers no such variant |
| 904.12-904.12c | Supervillain Rumble option | `gx-prog::format` option row over the scheme deck zone ([15](../hld/15-everything-in.md)) | `deferred` | not-impl |
| 904.13-904.13d | Archenemy Commander option: shared team life | `gx-state::store` team field and shared life read; `gx-view::sba_cand` team SBA check ([15](../hld/15-everything-in.md)) | `deferred` | not-impl |
| 905-905.6 | Conspiracy Draft: draft-time abilities, conspiracy cards in the command zone | `gx-prog::format` draft-time record at setup; command-zone conspiracies in `gx-core::control::game` ([15](../hld/15-everything-in.md)) | `deferred` | not-impl: no draft |

## The reference engines

gorge follows 802 (802.3a is a known approximation) and 806 (806.3 is wrong: seats are not randomised;
[`combat.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/combat.go),
[`table.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/server/host/table.go)) and has no
row for the rest. phase.rs follows APNAP under shared team turns
([`apnap_order_from`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/topology.rs#L448))
and keys shared life by team
([`seat_team_info`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/seat-reducer/src/types.rs#L32)).
XMage takes an attack option and a range of influence per game
([`GameImpl`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L175)).
Forge keeps a collection of defenders per combat
([`Combat.getDefenders`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/Combat.java#L194)).
The rest was not read.

## Scenarios

<details>
<summary>Full numbers: scenarios, 9 rows</summary>

| Scenario | Proves |
|---|---|
| Three attackers at two players and one planeswalker: each defender blocks only its own attackers, in APNAP order | 802.3, 802.4, 802.4a |
| "Must attack if able" with one opponent's planeswalker attacked: requirement met | 802.3a |
| A defender's blocker cannot block an attacker of another player | 802.4b |
| Combat damage of several defenders in APNAP order: not observable while only the attacking seat divides damage (`scenarios/unobservable.txt`; #2391) | 802.5 |
| Free-for-All game built from a table with seating given as a random result: replay gives the same seats | 806.3 |
| Any format row's Free-for-All column: attack multiple players, no range of influence, no deploy | 806.2a, 806.2b, 806.2c |
| Two-Headed Giant: a team at 0 shared life loses together | 810.8, 704.6a |
| Archenemy: the archenemy sets a scheme in motion in the precombat main phase and its effect resolves | 904.9 |
| Archenemy Commander option: the team loses together at 0 shared life | 904.13 |

</details>
