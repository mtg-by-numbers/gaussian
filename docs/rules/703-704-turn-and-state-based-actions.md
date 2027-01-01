# CR 703 Turn-Based Actions and CR 704 State-Based Actions

Turn-based actions are fixed ops in the entry and exit routines of the step
frames (`gx-core::control::step`, `control::combat`). State-based actions are
SBA checks in the `gx-view::sba_cand` view, read by the `Sba` frame
(`gx-core::control::sba`) each time a player would get priority. A pass is never
chunked (D21): the frame holds one compact bitset of pending actions per SBA
check in the store, makes the choices, then applies every action as one event
batch through `act`'s four phases (replacements over the whole event batch,
look-back triggers against the pre-batch state, `emit`, after-write triggers),
and repeats until a pass performs nothing. Mechanism:
[state-based and turn-based actions](../hld/09-sba.md); turn structure:
[control stack](../hld/04-control-stack.md). Terms: [glossary](../glossary.md).

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 703 | Group title | none | `definition` | none |
| 703.1 | Turn-based actions happen automatically and do not use the stack | `gx-core::control::step` entry and exit ops | `frame` | follows; gx follows (2 scn; the repeated check, `rules_scn_vz_b`) |
| 703.1a | Abilities that watch for a step are triggers | `gx-view::trig_index` step-begin buckets | `index` | follows; gx follows (1 scn) |
| 703.2 | No player controls turn-based actions | `gx-core::control::step` | `frame` | follows; gx follows (untap-and-cleanup-use-no-stack-and-no-priority) |
| 703.3 | Turn-based actions first, then triggers, then priority | `gx-core::control::step` entry order | `frame` | follows; gx follows (untap-and-cleanup-use-no-stack-and-no-priority) |
| 703.4 | The list of turn-based actions | `gx-core::control::step` | `frame` | follows; gx unbuilt |
| 703.4a | Phasing in the untap step | `gx-core::control::step` untap entry (`control::phasing::untap`) | `frame` | follows; gx follows (1 scn) |
| 703.4b | Day and night check in the untap step | `gx-core::control::step` untap entry op | `frame` | follows; gx unbuilt |
| 703.4c | Untap the active player's permanents | `gx-core::control::step` untap entry op, through `repl_index` | `frame` | follows; gx follows (1 scn) |
| 703.4d | Draw in the draw step | `gx-core::control::step` draw entry op | `frame` | follows; gx follows (1 scn) |
| 703.4e | Archenemy: set a scheme in motion | `gx-core::control::step` precombat main entry op on the reserved scheme deck zone ([landing](../hld/15-everything-in.md)) | `deferred` | n/a |
| 703.4f | Lore counters on Sagas in the precombat main phase | `gx-core::control::step::lore` precombat main entry action (producer `gx-compile` `layout/chapter.rs`, LAY-S4 #2190; mutants `LoreStepAddsNothing`, `LoreStepIgnoresChapterTest`); scenario: `its-controllers-precombat-main-phase-adds-a-lore-counter-and-chapter-ii-triggers` | `frame` | partial: precombat main-phase Saga lore-counter turn-based action incomplete |
| 703.4g | Roll to visit Attractions | `gx-core::control::step::attraction`: one die for an active player who controls an Attraction; the roll is a `Chance` event, so what changes or hears a die changes and hears it, and what it visits is the result (706.2) | `frame` | not-impl: no Attraction deck; gx follows (2 scn): `scenarios/703/a-real-attraction-is-visited-as-the-main-phase-begins.scn`, `scenarios/703/a-real-attraction-of-another-player-has-nobody-roll.scn`; engine points `no-roll-to-visit-each-turn`, `rolls-to-visit-without-attractions`, `visit-reads-the-roll-as-drawn` |
| 703.4h | Choose the player to attack in some multiplayer games | `gx-core::control::combat` beginning of combat op | `frame` | n/a: every attacker picks |
| 703.4i | Declare attackers | `gx-core::control::combat` | `frame` | follows; gx follows (1 scn) |
| 703.4j | Declare blockers | `gx-core::control::combat` | `frame` | follows; gx follows (1 scn) |
| 703.4k | Assign combat damage in APNAP order | `gx-core::control::combat` `CombatDamage` frame | `frame` | follows; gx n/a: `scenarios/unobservable.txt`, only the attacking seat divides damage (one blocker blocks one attacker), so the APNAP order cannot be seen; reopen when blocking several attackers lands (#2391) |
| 703.4m | Deal all combat damage at once | `gx-core::control::combat` one damage event batch | `frame` | follows; gx follows (1 scn) |
| 703.4n | Discard to maximum hand size in cleanup | `gx-core::control::step` cleanup entry op | `frame` | follows; gx follows (1 scn) |
| 703.4p | Remove damage, end "this turn" effects | `gx-core::control::step` cleanup entry op | `frame` | follows; gx follows (1 scn) |
| 703.4q | Mana pools empty as each step and phase ends | `gx-core::control::step` exit op, through `repl_index` (`scenarios/703/untap-and-cleanup-use-no-stack-and-no-priority.scn`, `ManaKeptAcrossSteps`) | `frame` | follows; gx follows |
| 704 | Group title | none | `definition` | none |
| 704.1 | State-based actions happen without the stack | `gx-core::control::sba` (`scenarios/704/all-state-based-actions-happen-at-once.scn`) | `frame` | follows; gx follows: 704.1a now follows too |
| 704.1a | Abilities that watch for a state are triggers | `gx-view::trig_index` state bucket: a state trigger is pended and waits on the stack (scenario `a-state-trigger-waits-once-on-the-stack`, mutant `StateWatcherActsAtOnce`, `cr_703_7`) | `index` | follows; gx partial: proven on the engine through the scenario word `Stub No Creatures`; lowering emits a state trigger over the source's own counters and over a count of permanents (`gx-front::lower::ability::event`, scenario `a-state-trigger-over-a-count-pends-once-and-still-resolves`); other state conditions refuse by name |
| 704.2 | Checked throughout the game, controlled by no one | `gx-core::control::sba` pushed by `control::priority` | `frame` | follows; gx follows (1 scn) |
| 704.3 | All at once, repeated until none, then triggers | `gx-core::control::sba` gather, choose, emit loop | `frame` | follows; gx follows (1 scn) |
| 704.4 | Ignored during resolution | `gx-core::control::sba` never pushed mid-routine | `frame` | follows; gx follows (scenario `a-real-hand-size-creature-survives-the-wheel-that-empties-the-hand-for-a-moment`, engine point `state-actions-between-instructions`) |
| 704.5 | The list of state-based actions | `gx-view::sba_cand` SBA checks | `view` | follows; gx unproven |
| 704.5a | 0 or less life: loses | `gx-view::sba_cand` seat SBA check on `LIFE`; a rule that its player doesn't lose for it (101.2): player rule `KEEPS_AT_ZERO_LIFE`, asked only at 0 or less life | `check` | follows; gx follows (8 scn) |
| 704.5b | Drew from an empty library: loses | `gx-view::sba_cand` seat SBA check on `SEAT_STATUS` (the drew-from-empty flag) | `check` | follows; gx follows (1 scn) |
| 704.5c | Ten or more poison: loses | `gx-view::sba_cand` seat SBA check on `SEAT_COUNTERS` | `check` | follows; gx follows (1 scn) |
| 704.5d | Token off the battlefield ceases to exist | `gx-view::sba_cand` object SBA check on `ZONE` | `check` | follows; gx follows (1 scn) |
| 704.5e | Copy off the stack or battlefield ceases to exist | `gx-view::sba_cand` object SBA check on `ZONE` | `check` | follows; gx follows (1 scn) |
| 704.5f | Toughness 0 or less: to the graveyard, no regeneration | `gx-view::sba_cand` SBA check on `CHARS_PT`; a direct move | `check` | follows; gx follows (1 scn) |
| 704.5g | Lethal damage: destroyed | `gx-view::sba_cand` SBA check on `DAMAGE`, `CHARS_PT`; a `ZoneMove` cause Destroy | `check` | follows; gx follows (1 scn) |
| 704.5h | Deathtouch damage: destroyed; the mark is read once (`DeathtouchSeen` clears it, damage stays) | `gx-view::sba_cand` SBA checks on `DEATHTOUCHED`; `gx-core::control::sba` | `check` | follows; gx follows (2 scn) |
| 704.5i | Planeswalker with 0 loyalty | `gx-view::sba_cand` SBA check on `COUNTERS` | `check` | follows; gx follows (2 scn) |
| 704.5j | Legend rule: keep one, the rest to the graveyard | `gx-view::sba_cand` legend groups; `control::choose`; a permanent the rule "doesn't apply to" (`NO_LEGEND_RULE`) is in no group (`control::sba::exempt`, scenarios `a-real-legend-rule-spares-the-permanents-of-the-player-who-says-so`, `a-real-token-the-legend-rule-passes-over-is-not-counted-with-the-card-it-copies`) | `check` | follows; gx follows (2 scn: one group; two groups chosen active seat first, nothing moves until both have chosen (704.3 behaviour, cited as 101.4), `704/legend-rule-keeps-one-per-name-chosen-active-seat-first.scn`) |
| 704.5k | World rule: newest world stays | `gx-view::sba_cand::world` (index 7 of the object checks, rebuilt when a re-tested slot is a world permanent or the set holds a bit; reads `CHARS_TYPES`, `TIMESTAMP`, and the live `ce` records that add the supertype), and its action in `gx-core::control::sba::rows` | `check` | follows; gx partial, known limit: a printed world permanent is ranked by its zone-entry timestamp and one that gained the supertype from an effect record by that record's own timestamp (the later of it and the entry; the earliest live record when several reach it), but two that enter at once (a tie, all go) rank apart, since no store field records a shared entry batch (owner decision A25.4: no layout change); a supertype a static ability grants ranks by entry, and an earlier effect that has ended is not remembered |
| 704.5m | Aura on an illegal object, or unattached | `gx-view::sba_cand` SBA check on `ATTACH`, `CHARS_ABILITIES`; an enchant controller restriction compares the host's controller with the Aura's (`sba_cand::attach::host_controller_fits`); a former Aura that an effect made something else is no Aura, also once another effect makes it an enchantment again (`sba_cand::attach::lone_aura`; scenario `a-real-aura-that-became-a-treasure-stays-when-it-is-an-enchantment-again`, wrong engine `former-aura-is-an-aura`) | `check` | follows; gx follows (4 scn) |
| 704.5n | Equipment or Fortification on an illegal permanent | `gx-view::sba_cand` SBA check on `ATTACH`, `CHARS_ABILITIES` | `check` | partial: protection ignored; gx follows (2 scn) |
| 704.5p | A battle or creature attached to something | `gx-view::sba_cand` SBA check on `ATTACH`, `CHARS_TYPES` | `check` | follows; gx follows (1 scn) |
| 704.5q | +1/+1 and -1/-1 counters annihilate | `gx-view::sba_cand` SBA check on `COUNTERS` | `check` | follows; gx follows (1 scn) |
| 704.5r | More counters than an ability allows | `gx-view::sba_cand::counter::over_limit` sets the `COUNTERS` bit (behind `Program::has_counter_limits`, the limit from `Program::counter_limit`); `gx-core::control::sba::board` removes the excess in the 704.5q batch; scenario `a-permanent-over-its-counter-limit-loses-the-excess`, mutant `CounterLimitRemovesAll` | `check` | not-impl: counter-cap excess removal SBA absent; gx follows for a card table that states a limit (the scenario word `counter-limit`); the front does not lower the release's one card that states one (not lowered for other reasons too), so no real-card scenario |
| 704.5s | Saga with lore at or above its final chapter | `gx-view::sba_cand::saga` check and `gx-core::control::sba::saga` action, held by a chapter ability that has triggered and not left the stack; scenarios: `it-stays-while-its-final-chapter-is-on-the-stack-and-is-sacrificed-after-it-resolves`, `a-sagas-non-chapter-trigger-on-the-stack-does-not-keep-it` | `check` | follows; gx follows |
| 704.5t | Venture marker on the last room of a dungeon | `gx-view::sba_cand::dungeon` object check `DUNGEON_DONE`; `gx-core::control::sba` clears a dungeon with a pending or stacked ability | `check` | follows; gx follows |
| 704.5u | Space sculptor: creatures without a sector get one | `gx-view::sba_cand` SBA check; `control::choose` | `check` | not-impl: space sculptor sector-assignment SBA absent; gx unbuilt |
| 704.5v | Siege with 0 defense, not a pending or stack trigger source | `gx-view::sba_cand::battle::defense_bit` (`crates/gx-view/src/sba_cand/battle.rs`, `obj::SIEGE_DEFENSE`); `gx-core::control::sba::siege::filter_triggered` (`crates/gx-core/src/control/sba/siege.rs`); `gx-core::control::sba::rows::action_of` (`crates/gx-core/src/control/sba/rows.rs`) | `check` | follows; gx follows (2 scn) |
| 704.5w | Non-Siege battle with 0 defense | `gx-view::sba_cand` SBA check on `COUNTERS` | `check` | follows; gx follows (2 scn) |
| 704.5x | Battle with no protector and no attackers | `gx-view::sba_cand` SBA check on the protector field; `gx-core::control::sba::protector::filter_attacked` (exempts a battle only while a live attacker targets it) | `check` | partial: no choice; gx follows (2 scn) |
| 704.5y | Battle whose protector can't be its protector | `gx-view::sba_cand` SBA check; `control::choose` | `check` | partial: no choice; gx follows (2 scn) |
| 704.5z | Several Roles from one player on a permanent | `gx-view::sba_cand::role::bits`, `retest_siblings` (`crates/gx-view/src/sba_cand/role.rs`, `obj::ROLE`, `attached_to` live-host check); `gx-core::control::sba::rows::action_of` (`crates/gx-core/src/control/sba/rows.rs`) | `check` | follows; gx follows (1 scn) |
| 704.6 | Variant state-based actions | `gx-view::sba_cand` variant SBA checks | `view` | follows; gx unbuilt |
| 704.6a | Two-Headed Giant: team at 0 life | `gx-view::sba_cand` team SBA check on the reserved team field ([landing](../hld/15-everything-in.md)) | `deferred` | n/a |
| 704.6b | Two-Headed Giant: team at fifteen poison | `gx-view::sba_cand` team SBA check on `SEAT_COUNTERS` and the team field ([landing](../hld/15-everything-in.md)) | `deferred` | n/a |
| 704.6c | Commander: 21 combat damage from one commander | `gx-view::sba_cand` seat SBA check on `CMDR_DAMAGE` | `check` | follows; gx follows (1 scn) |
| 704.6d | Commander in graveyard or exile may go to the command zone | `gx-view::sba_cand` SBA check on `ZONE`; owner choice | `check` | follows; gx follows (1 scn) |
| 704.6e | Archenemy: abandon a non-ongoing scheme | `gx-view::sba_cand` command-zone SBA check ([landing](../hld/15-everything-in.md)) | `deferred` | n/a |
| 704.6f | Planechase: phenomenon leaves | `gx-view::sba_cand` command-zone SBA check, planar deck zone ([landing](../hld/15-everything-in.md)) | `deferred` | not-impl: Planechase phenomenon planeswalk SBA absent; gx unbuilt |
| 704.7 | Several SBAs with the same result: once | `gx-core::control::sba` dedupe of the action list (scenario `a-seat-with-two-losing-reasons-loses-once`, mutant `SameResultTwice`, `cr_703_7`) | `frame` | partial: can't-lose losses only; gx follows (1 scn) |
| 704.8 | Leaving permanents and look-back triggers see one state | `gx-core::control::sba` one event-batch id for the pass (`scenarios/704/all-state-based-actions-happen-at-once.scn`, `OneDeathPerCheck`) | `frame` | follows; gx follows (1 scn): `scenarios/704/all-state-based-actions-happen-at-once.scn` |

## How the reference engines do it

![CR 703 and 704: rule ids (of 61) each engine's source names: gorge rows 59, phase.rs cites 35, XMage cites 18, Forge cites 15.](img/703-704-turn-and-state-based-actions-1.svg)

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`checkStateBased`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/sba.go#L233), [`crcoverage/700-additional-rules.md`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/crcoverage/700-additional-rules.md) | follows 45 of 59, partial 5, not-impl 4, n/a 5 | One event batch per pass; a 32-pass cap; 704.5n ignores protection; 704.5r and 704.5u absent. |
| Forge | [`GameAction.checkStateEffects`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameAction.java#L1400) | 704.3 partial | Gathers destroy and move lists then applies them together, but stops after 9 passes and rescans every zone each pass. |
| XMage | [`GameImpl.checkStateBasedActions`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L2389) | 704.3 partial | The toughness-0 move happens inside the walk over permanents ([L2596](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L2596)), so the board changes before the walk ends; whether later checks see changed values depends on when effects are reapplied, which was not established. |
| phase.rs | [`sba.rs`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/sba.rs#L166) | 704.5a to 704.5c correct; 704.3 partial | Every player loss of a pass is collected and applied together; the loop is capped at 9 iterations. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 10 rows</summary>

| Scenario | Proves |
|---|---|
| Untap step order: phasing, day/night, untap | 703.4a, 703.4b, 703.4c |
| Cleanup: discard, then damage removed | 703.4n, 703.4p |
| Mana pool empties at the end of each step | 703.4q |
| Both players at 0 life: a draw | 704.5a, 704.3 |
| Lethal damage with regeneration; toughness 0 with regeneration | 704.5g, 704.5f |
| Two legends of one name | 704.5j |
| Twelve creatures die in one pass; a death trigger counts all of them | 704.3, 704.8 |
| A chain of ten passes, each death shrinking the next creature | 704.3 |
| Equipment on a creature with protection from artifacts falls off | 704.5n |
| 21 combat damage from one commander | 704.6c |

</details>
