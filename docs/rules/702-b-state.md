# CR 702 (state group) Keywords With Their Own Game State

Ten keywords read or write state no other keyword has: a player
designation (the city's blessing, an enduring story), a seat value (speed),
the game's day or night, an object designation (sector, solved) or a designation
(harnessed). The state is a few bits in the store; each keyword compiles to
a seat check run with state-based actions, a `ce` or `trig_index` entry
gated on those bits, or an entry replacement. Design:
[state-based actions](../hld/09-sba.md), [layers](../hld/06-layers.md),
[copies and faces](../hld/11-copy-faces.md) (day and night, Case,
Saga). Terms: [glossary](../glossary.md).

## Mechanism

![Flow for CR 702 from seat DESIGNATION to legal restriction: 7 boxes, coloured steps, decisions and stores.](img/702-b-state-1.svg)

Seat designations: the city's blessing, enduring story, speed (0 to 4) and
day or night. Object designations: sector, solved, harnessed. The seat checks
are ascend, storied, start your engines!, space sculptor and the day and night
immediate pass; gated entries cover max speed, the solved static and
trigger, infinity and the solved activated restriction.

![Flow for CR 702 from Sba seat check to after-write triggers: 7 boxes, coloured steps, decisions and stores.](img/702-b-state-2.svg)

The `Designate` goes through `act`'s four phases. `emit` only sets the
dirty bit; the `ce` entries gated on the blessing (702.131d) refresh when
`chars` is next read, so the after-write trigger probe sees the new state.
The gate is tested against the Layer-2 controller in the `chars` walk.

| Facet | Read | Written |
|---|---|---|
| `ZONE` counts and `CHARS_TYPES` per seat (ascend, storied) | yes, by seat checks | no |
| seat `DESIGNATION`, `DESIGNATION` (speed); game `DESIGNATION` (day or night) | yes, by gated entries | `Designate`, `Designate` (speed), `Designate` (day or night) |
| object `DESIGNATION` (sector, solved), harnessed designation | yes | `Designate` |
| `TALLY` (speed trigger once per turn) | yes | the speed trigger |

Cost per transition: a seat check is one counter compare per seat, refreshed
when a permanent enters or leaves or `CHARS_TYPES` is dirty; a designation
that is already held is never re-checked (ascend and storied are permanent
for the game). Gated entries refresh only on their bit. No allocation.

## Keywords

<details>
<summary>Full numbers: keywords, 10 rows</summary>

| Keyword | Expands to (`gx-compile::keyword`) | Core topic | Forge `Keyword` | XMage class |
|---|---|---|---|---|
| Ascend (702.131) | spell: a routine head that grants the city's blessing; permanent: a seat check (ten or more permanents) that writes the player designation | [09 SBA](../hld/09-sba.md), [06 layers](../hld/06-layers.md) | [`ASCEND`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L18) | [`AscendAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/AscendAbility.java) |
| Daybound and Nightbound (702.145) | statics on the two faces: enter transformed at night, the day-or-night start rule, immediate transform checks; game `DESIGNATION` (day or night) ([732](731-732-merge-day-night.md)) | [11 copies and faces](../hld/11-copy-faces.md) | none by name | [`DayboundAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/DayboundAbility.java), [`NightboundAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/NightboundAbility.java) |
| Read Ahead (702.155) | entry replacement: choose a chapter number, enter with that many lore counters; a trigger restriction on chapters below it this turn | [07 replacement](../hld/07-replacement.md), [11 copies and faces](../hld/11-copy-faces.md) | [`READ_AHEAD`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L156) | [`ReadAheadAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ReadAheadAbility.java) |
| Space Sculptor (702.158) | an immediate check: creatures without a sector get one, chosen by their controllers; `sector` designation | [09 SBA](../hld/09-sba.md) | [`SPACE_SCULPTOR`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L175) | none by name |
| Visit (702.159) | trigger on `Act` (roll to visit) matching a lit number; the prize paragraph is part of the routine ([718](715-723-card-frames.md)) | [08 triggers](../hld/08-triggers.md) | none by name | none by name |
| Solved (702.169) | a gate on the following ability: static active, trigger allowed or activation allowed only while the Case is solved (`DESIGNATION` solved) | [06 layers](../hld/06-layers.md), [08 triggers](../hld/08-triggers.md), [11 copies and faces](../hld/11-copy-faces.md) | none by name | none by name |
| Max Speed (702.178) | a layer 6 grant gated on the controller's speed = 4; the granted ability keeps its own zones | [06 layers](../hld/06-layers.md) | none by name | none by name |
| Start Your Engines! (702.179) | a seat check (speed none to 1) run as a state-based action; per seat `DESIGNATION` (speed); an inherent sourceless trigger per seat with speed: opponents lose life on your turn, once per turn, speed + 1 | [09 SBA](../hld/09-sba.md), [08 triggers](../hld/08-triggers.md) | [`START_YOUR_ENGINES`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L182) | [`StartYourEnginesAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/StartYourEnginesAbility.java) |
| ∞ (Infinity) (702.186) | a static gated on the harnessed designation ([701.64](701-counters-and-marks.md)) | [06 layers](../hld/06-layers.md) | none by name | none by name |
| Storied (702.195) | a seat check (three or more artifacts, Sagas or legendaries) that writes the enduring story player designation | [09 SBA](../hld/09-sba.md), [06 layers](../hld/06-layers.md) | [`STORIED`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L185) | [`StoriedAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/StoriedAbility.java) |

</details>

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 702.131 | Ascend: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx follows (1 scn) |
| 702.131a | Ascend on an instant or sorcery: blessing on resolution at ten permanents | `gx-compile::routine` head op `DESIGNATE` (the city's blessing) with the count condition | `op` | follows; gx follows (1 scn) |
| 702.131b | Ascend on a permanent: blessing any time you control ten permanents | `gx-core::control::ascend` seat check from `sba_hook` (not a 704 action), after `leave_rest` and the `Check` duration end; deferred while a duration has lapsed, and `gx-ir::statics` `StaticCond::TenPermanents`, counting phased-in permanents via `chars` | `check` | follows; gx follows (1 scn) |
| 702.131c | Ascend: the city's blessing is a player designation, permanent for the game | seat `DESIGNATION` bit; `Designate` event | `event` | follows; gx follows (2 scn) |
| 702.131d | Ascend: continuous effects reapplied before trigger checks | `gx-core::control::ascend` post-write check in `trigger::after_write` emits `Designate` before `gx-view::derive` refreshes `ce`, `chars` and `trig_index`, after `leave_rest` and the `Check` duration end; deferred while a duration has lapsed | `view` | follows; gx follows (1 scn) |
| 702.145 | Daybound and nightbound: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.145a | Daybound and nightbound are on opposite faces of DFCs | `gx-compile::layout` face rows | `compile` | follows; gx follows (the keyword is the face's entry row, `gx_prog::enter::Entry::bound`; scenario `a-real-daybound-permanent-transforms-as-night-falls`) |
| 702.145b | Daybound: enter transformed at night; can't transform except by day/night | `gx-core::act::entering::bound` entry face; `gx-core::control::daynight::bound` transform ban in the `SetFace` (transform) op | `index` | follows; gx follows: what the permanent has now is read (`daynight::keyword_of`: none after losing all abilities, the copied card's for a copy) (scenarios `a-real-daybound-card-cast-at-night-enters-transformed`, `a-transform-effect-leaves-a-daybound-permanent-alone`, engine points `daybound-enters-front-at-night`, `daybound-transforms-freely`) |
| 702.145c | Daybound: transform at night, immediately, not as an SBA | `gx-core::control::daynight::hook`, before the state-based check of the priority loop | `check` | follows; gx follows: what the permanent has now is read (scenarios `a-real-daybound-permanent-transforms-as-night-falls`, `a-real-daybound-permanent-that-lost-its-abilities-is-not-turned-at-night`, `a-copy-of-a-daybound-permanent-is-not-turned-back-and-forth-at-night`, engine points `daybound-stays-front-at-night`, `bound-reads-printed-face`, `bound-turns-the-wrong-face`): only a permanent with its front face up is turned |
| 702.145d | Daybound: neither day nor night with a daybound permanent: it becomes day | `gx-core::act::entering::bound`: the entering batch carries the `SetFace{day-night}` | `check` | follows; gx partial: 702.145d follows (scenarios `a-real-daybound-card-entering-a-game-with-neither-makes-it-day`, `a-real-copy-of-a-daybound-permanent-makes-it-day`, and for a starting position that names neither, setup only, `a-real-daybound-permanent-in-the-starting-position-makes-it-day`; engine points `first-daybound-leaves-neither`, `neither-scan-skipped`): a permanent already there is found by `daynight::hook`, which looks only when an effect rewrites abilities; partial: a copy whose abilities come back (the effect that removed them ends while the game is neither) is not looked for then, though 702.145d says it becomes day |
| 702.145e | Nightbound: transform as it becomes day; can't transform otherwise | `gx-core::control::daynight::bound` transform ban; the turn-over is the immediate check | `index` | follows; gx follows (scenario `a-transform-effect-leaves-a-nightbound-permanent-alone`, engine point `daybound-transforms-freely`) |
| 702.145f | Nightbound: transform by day, immediately | `gx-core::control::daynight::hook` | `check` | follows; gx follows: what the permanent has now is read (scenarios `a-real-nightbound-permanent-transforms-as-day-comes`, `a-copy-of-a-nightbound-permanent-is-not-turned-back-and-forth-at-day`, engine points `nightbound-stays-back-at-day`, `bound-turns-the-wrong-face`): only a permanent with its back face up is turned |
| 702.145g | Nightbound: neither, no daybound permanents: it becomes night | `gx-core::act::entering::bound` | `check` | follows; gx follows (scenarios `a-real-copy-of-a-nightbound-permanent-makes-it-night` and, for a starting position, setup only, `a-real-nightbound-permanent-in-the-starting-position-makes-it-night`; engine point `nightbound-alone-makes-day`) |
| 702.155 | Read ahead: group title | `gx-front::lower::mech` `ReadAhead` mechanic to `Keyword::ReadAhead`; `gx-compile::mech` sets `Row.read_ahead` | `compile` | follows; gx follows |
| 702.155a-702.155b | Read ahead: choose a chapter as it enters, enter with that many lore counters; the turn it entered a chapter triggers only at exactly its number | `gx-core::act::entering::chapter` stages a `READ_AHEAD` mark (per-turn link `0x7E04`) and one lore row; `gx-core::control::replace` read-ahead stage (before phase 1, so replacements of the entering counters modify the chosen number; CR 614.12) and `control::choose::chosen` offer 1 to the final chapter number and raise the row; `gx-core::trigger::program::chapter` tests `after == N` while the mark lives; `Program::read_ahead` (real: `gx-bench::real::saga`; scenario: `read-ahead` word); scenarios: `read-ahead-choosing-chapter-3-triggers-only-chapter-iii-that-turn`, `read-ahead-a-lore-counter-later-that-turn-triggers-the-next-chapter`, `read-ahead-the-choice-offers-1-to-the-final-chapter-number`, `read-ahead-a-counter-doubler-doubles-the-chosen-number` | `index` | follows; gx follows |
| 702.155c | Read ahead: redundant instances | `gx-front::lower::dedup` `keyword_redundant` drops the second instance; `Row.read_ahead` is one flag | `compile` | follows; gx n/a |
| 702.158 | Space sculptor: group title | `gx-compile::keyword` keyword row | `compile` | not-impl: space sculptor keyword absent; gx unbuilt |
| 702.158a-702.158b | Space sculptor: sector designations alpha, beta, gamma on permanents | object `DESIGNATION` sector (2 bits) | `table` | not-impl: sector designations (alpha, beta, gamma) absent; gx unbuilt |
| 702.158c | Space sculptor: creatures without a sector get one, chosen by their controllers | `gx-core::control::sba` immediate pass; `gx-core::control::choose` per controller | `check` | not-impl: unassigned-creature sector choice check absent; gx unbuilt |
| 702.158d-702.158e | Space sculptor: choosing a sector; same sector | `gx-compile::filter` sector atom | `filter` | not-impl: sector choice and same-sector filter absent; gx unbuilt |
| 702.159 | Visit: group title | `gx-front::lower::attraction` | `compile` | not-impl: Attraction visit keyword absent; gx follows |
| 702.159a | Visit: triggers on a roll to visit matching a lit number | an ordinary trigger on the act `VISITED` of its own object; the lights are read in one place, `gx_view::attraction::lights`. Reading: they are copied with the card (707.2), so a copy of an Attraction is visited on the lights of the card it copies | `index` | not-impl: roll-to-visit trigger matching lit numbers absent; gx follows (4 scn): `scenarios/702/a-real-number-that-is-not-lit-up-visits-nothing.scn`, `scenarios/702/a-real-copy-of-an-attraction-has-its-lights.scn`; engine points `visits-an-unlit-number`, `copied-attraction-own-lights` |
| 702.159b | Visit: claim the prize | the prize's text is lowered where the visit ability says to claim it, then the act `CLAIMED`; a prize with a target or a mode is refused | `compile` | not-impl: claim-the-prize paragraph handling absent; gx follows (1 scn): `scenarios/702/a-real-prize-is-claimed-and-another-attraction-is-opened.scn` |
| 702.169 | Solved: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.169a | Solved: the ability text forms a static, triggered or activated ability | `gx-compile::keyword` gate on the following ability | `compile` | follows; gx unbuilt |
| 702.169b | Solved static: active only while solved | `gx-view::ce` entry condition on `DESIGNATION` solved | `view` | follows; gx unbuilt |
| 702.169c | Solved trigger: triggers only while solved | `gx-view::trig_index` entry gated on `DESIGNATION` solved | `index` | follows; gx unbuilt |
| 702.169d | Solved activated: activate only while solved | `gx-core::legal` restriction on `DESIGNATION` solved | `check` | follows; gx follows (1 scn): `scenarios/702/an-unsolved-real-case-has-no-solved-activated-ability-to-use.scn` |
| 702.178 | Max speed: group title | `gx-front::lower::statics` and `cycling` lower `PlayerState::MaxSpeed` conditionals to `StaticCond::MaxSpeed`, `ActCond::MaxSpeed`, and `Cond::MaxSpeed` (`gx-ir`); `gx-compile` compiles them to `static_cond::MAX_SPEED`, `leg::MAX_SPEED`, `cond::MAX_SPEED`, and `prop::MAX_SPEED` | `compile` | follows; gx follows (2 scn) |
| 702.178a | Max speed: has the ability while your speed is 4 | `gx-view::ce` / `chars::Walk` (`static_cond::MAX_SPEED`), `gx-core::trigger::cond` (`cond::MAX_SPEED`), and `gx-core::control::activate::costs::requires` (`leg::MAX_SPEED`) gate statics, triggers, and activations on `seat.speed >= 4`: scenarios `a-real-start-your-engines-permanent-reaches-max-speed-for-static-and-trigger`, `a-real-max-speed-activates-on-battlefield-and-from-graveyard`, mutants `MaxSpeedStaticGateDropped`, `MaxSpeedTriggerGateDropped`, `MaxSpeedActivationGateDropped` (`cr_compile_kw2b`) | `view` | follows; gx follows (2 scn) |
| 702.178b | Max speed: functions from the granted ability's zones | `gx-front::lower::cycling` and `gx-compile::cycling` preserve graveyard scope on Max speed activated and static abilities (`zone = GRAVEYARD` / `zone_bit::GRAVEYARD`): scenario `a-real-max-speed-activates-on-battlefield-and-from-graveyard`, mutant `MaxSpeedActivationGateDropped` (`cr_compile_kw2b`) | `compile` | follows; gx follows (1 scn) |
| 702.179 | Start your engines!: group title | `gx-front::lower::mech` lowers `StartYourEngines` to `Keyword::StartYourEngines` (redundant duplicates dropped); `gx-compile::mech` emits a 0-part `static_cond::START_YOUR_ENGINES` row: scenario `a-real-start-your-engines-permanent-reaches-max-speed-for-static-and-trigger`, mutant `StartEnginesNotCompiled` (`cr_compile_kw2b`) | `compile` | follows; gx follows (1 scn) |
| 702.179a | Start your engines!: no speed becomes 1, as an SBA | `gx-view::sba_cand::seat` (`obj::START_ENGINES`) and `gx-core::control::sba::board` stage simultaneous `Designate(SPEED = 1)` for `speed == 0` controllers of phased-in face-up Start your engines! permanents: scenarios `a-real-start-your-engines-permanent-reaches-max-speed-for-static-and-trigger`, `a-real-max-speed-activates-on-battlefield-and-from-graveyard`, mutant `StartEnginesNotCompiled` (`cr_compile_kw2b`) | `check` | follows; gx follows (2 scn) |
| 702.179b-702.179c | Speed: none until set; increase from none sets it | seat `speed` byte (`0` = none) and `Designate(designation::SPEED)` event (`gx-state`): scenario `a-real-start-your-engines-permanent-reaches-max-speed-for-static-and-trigger`, mutant `StartEnginesNotCompiled` (`cr_compile_kw2b`) | `event` | follows; gx follows (1 scn) |
| 702.179d | Speed: the inherent sourceless trigger on opponents losing life on your turn, once each turn | `gx-core::trigger::inherent` (`marks::routine::SPEED_UP`, tally `SPEED_TRIGGERED`) pends once per turn on active turn opponent `LoseLife` while `speed` in `1..=3` and increases speed by 1 capped at 4 with CR 603.4 intervening-if: scenarios `a-real-start-your-engines-permanent-reaches-max-speed-for-static-and-trigger`, `a-real-max-speed-activates-on-battlefield-and-from-graveyard`, mutant `StartEnginesNotCompiled` (`cr_compile_kw2b`) | `index` | follows; gx follows (2 scn) |
| 702.179e-702.179f | Max speed is 4; no speed reads as 0 | `seat.speed >= 4` and `GET prop::SPEED` / `prop::MAX_SPEED` (`gx-core::exec::each`): scenarios `a-real-start-your-engines-permanent-reaches-max-speed-for-static-and-trigger`, `a-real-max-speed-activates-on-battlefield-and-from-graveyard`, mutants `StartEnginesNotCompiled`, `MaxSpeedStaticGateDropped`, `MaxSpeedTriggerGateDropped`, `MaxSpeedActivationGateDropped` (`cr_compile_kw2b`) | `table` | follows; gx follows (2 scn) |
| 702.186 | Infinity: group title | `gx-front::lower::statics` | `compile` | none; gx n/a: group title |
| 702.186a-702.186b | Infinity: has the ability while harnessed | `gx-front::lower::statics` `while_source_is`: the condition goes on the trigger's event | `compile` | follows; gx partial: 702.186a is uncited; 702.186b follows (3 scn) |
| 702.195 | Storied: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.195a | Storied: enduring story at three artifacts, Sagas or legendaries | `gx-core::control::ascend`, the walk that serves 702.131b: `gx-ir::statics` `StaticCond::Storied`; a phased-in permanent of `chars` that is more than one of the three counts once | `check` | follows; gx follows (2 scn) |
| 702.195b | Storied: enduring story is a player designation | seat `DESIGNATION` bit 3; `Designate` event; a static reads it by `static_cond::HAS_DESIGNATION`, a routine by `GET` of `prop::ENDURING_STORY` | `event` | follows; gx follows (3 scn) |
| 702.195c | Storied: continuous effects reapplied before trigger checks | `gx-core::control::ascend` post-write check in `trigger::after_write`, as 702.131d | `view` | follows; gx follows (1 scn) |

## How the reference engines do it

![State group: keywords (of 10) each engine names: gorge all ids follow 8, Forge Keyword 5, XMage class 5, phase.rs Keyword 5.](img/702-b-state-3.svg)

The low counts are not gaps: day and night, solved, max speed and infinity
are often held as game or card state rather than as keywords.

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`checkSpeedStart`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/speed.go), [`dayNightStateCheck`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/daynight.go), [`ascendPossible`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/ascend.go) | follows 38 of 48 ids; space sculptor and visit absent | Speed, day and night, ascend, read ahead, solved, max speed, infinity and storied follow; space sculptor (702.158) and visit (702.159) are not implemented. |
| Forge | [`Player.increaseSpeed`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/player/Player.java#L1879), [speed trigger](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/player/Player.java#L1928) | speed partial | Speed is a player integer capped at 4. The 702.179d trigger is a trigger string with a once-per-turn limit and a "your turn" condition, hosted on an effect card in the command zone, so it has a source, which 702.179d says it does not. |
| XMage | [`PlayerImpl.increaseSpeed`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/players/PlayerImpl.java#L4923) | speed correct where read | Speed is a player integer; setting it to 1 also adds a `Speed` designation to game state, which carries the trigger; increase is capped at 4. |
| phase.rs | [702.179d citation](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/triggers.rs) | not established | Cites 702.179d in its trigger code; not read for this doc. |

What gaussian takes: XMage's view of speed as a player designation that
owns its trigger; gaussian's trigger is a seat-owned `trig_index` entry with
no source object, so "the source of the ability" filters never match it.

## Scenarios

<details>
<summary>Full numbers: scenarios, 9 rows</summary>

| Scenario | Proves |
|---|---|
| Ascend permanent: tenth permanent enters, blessing granted; dropping to nine keeps it | 702.131b-c |
| Blessing-gated anthem applies before a "whenever a creature enters" trigger checks | 702.131d |
| Daybound enters while it is night: enters transformed | 702.145b |
| First daybound permanent with neither day nor night: it becomes day | 702.145d |
| Read ahead choosing chapter 3: chapters 1 and 2 don't trigger that turn | 702.155a-b |
| Solved Case: its static applies only after it is solved | 702.169b |
| Opponent loses life twice on your turn: speed rises by one, not two | 702.179d |
| Speed 4: max speed abilities appear; a granted graveyard ability works from the graveyard | 702.178a-b |
| Storied with two artifacts and a legendary Saga: enduring story | 702.195a |

</details>
