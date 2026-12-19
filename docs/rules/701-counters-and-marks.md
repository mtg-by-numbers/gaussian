# CR 701 Keyword actions: counters, status and designations

Keyword actions that change a permanent without moving it are counter events
(`AddCounters`, `RemoveCounters`), status events (`Tap`, `Untap`, `Designate`
for goaded, exerted, detained, suspected, monstrous, harnessed, ring-bearer)
and the attachment and exchange events. Goaded, exerted and the rest are
**designations** with an expiry (until your next turn, until it leaves) in the
store's `DESIGNATION` facet; the `chars` signature carries a bit per
designation, so filters test it there. Bundles such as endure are planned to compile into routines of these events;
bolster, support and adapt are exercised as raw `gx-core::exec` op
routines without `gx-compile::keyword` lowering or `gx-ir` words yet; amass
compiles from `Effect::Amass` (`gx-compile::routine::seam::amass`).
Mechanisms: [events, journal and determinism](../hld/03-events-journal.md),
[continuous effects and layers](../hld/06-layers.md). Terms:
[glossary](../glossary.md).

## Mechanism

![Flow for CR 701 from keyword action op to signature refresh on read: 13 boxes, coloured steps, decisions and stores.](img/701-counters-and-marks-1.svg)

Every branch goes through `act`: replacements first, then the final events
(an exchange is both halves or neither, 701.12a; a fight is one event batch),
then triggers. The signature refreshes when `chars` is next read while dirty.

| Facet | Read | Written |
|---|---|---|
| `COUNTERS` | filters, `chars` (P/T layer 7c) | `AddCounters`, `RemoveCounters` |
| `DESIGNATION` | filters via signature | `Designate`, `Undesignate` |
| `TAPPED` | filters | `Tap`, `Untap` |
| `ATTACH`, `CONTROLLER`, `LIFE` | legality | `Attach`, `Unattach`, `ControlChange`, `GainLife`, `LoseLife` |

Cost per transition: one event per object touched, one signature refresh per
dirty object. Designations live in the `DESIGNATION` facet; no allocation.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 701.3-701.3d | Attach, unattach, illegal and same-bearer attaches | `gx-state::event` `Attach`; `gx-core::target` legality; "attach" as an instruction `gx-compile::routine::attach` | `event` | follows 2, partial 2: non-attachment objects not checked; player-leaves unattach; gx follows (7 scn) |
| 701.10-701.10g | Double: life, counters, power and toughness, mana, damage; 701.10b fixes X and Y as the effect begins: `gx-compile::effects` reads each object's power and toughness (`GET`) before its `ADD_EFFECT` of a `ModPt` | `gx-compile::routine` lowering per doubled quantity; 701.10g (a source deals twice the damage, a replacement) is proven by a scenario word only, the damage replacement `multiply 2`, with no `gx-front` producer for a real card: `scenarios/701/doubling-the-damage-a-source-would-deal-replaces-it.scn`, mutant `DamageDoubleAdds` (`gx-core::replace::damage_amount::scaled`) | `compile` | follows; gx follows (6 scn); gx partial; open subrules: 701.10g |
| 701.11-701.11c | Triple | `gx-compile::routine` lowering per tripled quantity | `compile` | n/a; gx follows (2 scn) |
| 701.12-701.12c | Exchange: all or nothing, control, life totals | Two indefinite layer-2 `CeAdd` (`BUILTIN_CONTROL_ROUTINE`, followed by `ControlChange`), or `GainLife` and `LoseLife` pair, after an all-or-nothing check in the op | `event` | deviates: one prevented side still lets the other apply; gx partial (701.12d to 701.12h are unbuilt; 701.12a to 701.12c follow, 4 scn) |
| 701.12d-701.12h | Exchange of zones, numeric values, text and abilities | `ZoneMove` pairs for zones, `CeAdd` for values, text (layer 3) and abilities (layer 6) | `event` | not-impl 3, partial 2; gx unbuilt |
| 701.14-701.14d | Fight: each deals damage equal to its power to the other (701.14b and 701.14d proven by scenario) | `gx-core::exec` two `DEAL_DAMAGE` in one event batch; `FIGHT_EACH` pairs the tokens a creation batch made (`COLLECT_NEXT`) with a different object each and stages every pair's damage in one batch (701.14a); real cards: `gx-front::lower::lanes::m1p_fight` lowers `KeywordAction::Fight` to `Effect::Fight`, which `gx-compile::routine::m1p_fight` compiles to one `FIGHT_EACH` over two one-member sets | `op` | follows; gx follows (4 scn) |
| 701.15-701.15d | Goad: must attack, not the goading player if able | a rule part (`p == GOAD`) in an effect record lasting until the goader's next turn, one per goader; `combat::require` makes the goaded creature attack, and a player other than each goader if able; real cards lower to it (`Rule::Goad` from the keyword action or the written-out pair, `gx-front::lower::lanes::goad`; the goader is the record's controller; a static "is goaded" lowers to the same rule, `gx-compile::statics` makes the part `MUST_ATTACK` and a `GoadedBySource` combat check, and `combat::require::pref` reads the controller of the check's source now as one more goader, counted once; "for the rest of the game" in an effect, a filter on "goaded" and another goader stay refused by name) | `event` | follows; gx follows (6 scn) |
| 701.26-701.26b | Tap and untap | `gx-state::event` `Tap`, `Untap`; a replacement stages no `Tap` for a permanent that is already tapped | `event` | follows; gx follows (2 scn) |
| 701.34-701.34b | Proliferate: one more of each kind already there | `gx-front::lower::tokens` lowers `KeywordAction::Proliferate` to `Effect::Proliferate`; `gx-compile::routine::proliferate` compiles it (`CHOOSE_OBJS`, then `ADD_COUNTERS` in one batch); `gx-core::exec::choice::objs` and `control::choose::mixed` run the one choice | `op` | follows: one `CHOOSE_OBJS` choice of any number of the permanents (any controller) and players that have a counter (`CHOOSE; gx follows | seat` and `CHOOSE | OBJECT_BASE + slot` in one `Choose` frame, permanents into `s0`, seats into a mask register), then one counter of each kind each chosen one has, in one batch; the compiled routine is pinned by `crates/gx-compile/tests/proliferate.rs`; 701.34b is variant-only (Two-Headed Giant team poison, `scenarios/variant-only.txt`); gx follows (3 scn) |
| 701.35-701.35a | Detain: cannot attack, block or activate until your next turn | `gx-front::lower::keyword_act::detain` lowers it to one continuous effect on the object until the controller's next turn with `Rule::CantAttack`, `Rule::CantBlock` and `Rule::CantActivate` (a spare bit of the signature, `chars::cant_activate`, read by the activation listing and `try_may_activate`); one object only (a "detain up to two" set is not lowered); scenario `a-real-detain-holds-a-creature-until-the-detainers-next-turn` (`DetainKeepsAbilities`, `DetainEndsThisTurn`) | `event` | follows; gx follows on a real card (1 scn) |
| 701.37-701.37c | Monstrosity: counters and the monstrous designation | `gx-state::facts` `MONSTROUS` bit (D-ARCH1), set by `gx-core::exec` `DESIGNATE`/`UNDESIGNATE` (`OBJ_MONSTROUS`); the `monstrosity N` routine is `gx-compile::keyword` and is not lowered | `event` | partial: the designation is stored and set by DESIGNATE (I1200a, I1200b); the monstrosity N routine and "becomes monstrous" are not lowered; gx partial: follows (1 scn: a-permanent-stays-monstrous-until-it-leaves-the-battlefield); no scenario cites 701.37c |
| 701.39-701.39a | Bolster: counters on your creature with least toughness | `gx-core::exec` ops (`GET`, `MIN`, `ADD_COUNTERS`, `control::choose`) | `op` | partial: proven as raw ops by scenario; no gx-compile routine or gx-ir word; tie choice unbuilt (`CHOOSE_OBJ` takes a static filter); gx follows (1 scn) |
| 701.41-701.41a | Support: counters on other creatures, targeted | `gx-core::exec` ops (`ADD_COUNTERS`, `control::choose`, `target` `where another`) | `op` | partial: proven as raw ops by scenario; no gx-compile routine or gx-ir word; gx follows (1 scn) |
| 701.43-701.43a | Exert: does not untap during your next untap step | `gx-core::exec` `DESIGNATE` exerted (`OBJ_EXERT` / `LinkSet` `EXERT_LINK`); `gx-core::control::step` untap reads and clears it | `event` | follows; gx follows (2 scn); exert as a cost of an activated ability is `CostPart::Exert`, the leg `EXERT_SELF` (`gx-core::control::activate::costs::exert`: the `EXERT_LINK` bit and `Act(EXERTED)`; `a-real-creature-exerts-itself-as-an-activation-cost`, engine point `exert-cost-leaves-no-mark`) |
| 701.43b-701.43c | Exert an untapped or already exerted permanent; only on the battlefield | `gx-core::exec::status` `exert` (one seat-bitmask `EXERT_LINK` row, so every effect clears at the same untap step; a zone check keeps off-battlefield objects unmarked); proven by a scenario word (`DESIGNATE` op) only: no `gx-front` lowering emits exert for real cards yet (`scenarios/701/exerting-an-untapped-permanent-twice-expires-together.scn`, mutants `ExertUntappedIgnored`, `ExertTwiceCancels`; `scenarios/701/an-object-off-the-battlefield-cannot-be-exerted.scn`, mutant `ExertOffBattlefield`) | `event` | partial: engine behaviour proven, no real-card producer; gx partial |
| 701.43d | Exert as it attacks: an optional attack cost with a linked "when you do" trigger | `gx-front::lower::lanes::exert` lowers `RuleChange::MayExert` to `Rule::MayExert` and an optional linked `TriggerEvent::ExertedAsAttacks` (`On::ExertAttack`); `gx-compile::combat` emits `Kind::MayExert` linking the trigger index; `gx-core::control::combat::exert` poses a `YesNo` decision at CR 508.1g, records `EXERT_ATTACK` (rolled back on unpayable attack taxes), applies `EXERT_LINK`, emits `Act(EXERTED)` for `PlayerEvent::Exerts` (`On::Exerts`), and pends the linked trigger directly (`scenarios/701/a-real-creature-may-exert-as-it-attacks.scn`, mutants `ExertAttackAlwaysFires`, `ExertAttackSkipsUntapLock`, `ExertAttackNoLinkedTrigger`) | `event` | follows; gx follows (1 scn) |
| 701.46-701.46a | Adapt: counters if it has none | `gx-core::exec` ops (`COUNT_COUNTERS`, `ADD_COUNTERS`) | `op` | partial: proven as raw ops by scenario; no gx-compile routine or gx-ir word; gx follows (1 scn) |
| 701.47-701.47a | Amass: counters on an Army, creating one if needed; the Army becomes the subtype | lowering `gx-front::lower::tokens::amass` (`KeywordAction::Amass` to an `Effect::If` "no Army creature you control" around `CreateTokens` of a 0/0 black [subtype] Army, then `Effect::Amass`); compile `gx-compile::routine::seam::amass` (`COUNT`, `CHOOSE_OBJ` among two or more Armies, `ADD_COUNTERS`, an indefinite layer-4 `ADD_EFFECT` adding the subtype, its part from `effects::table_with`); real cards: a-real-amass-creates-an-army-then-adds-counters, a-real-amass-grows-the-army-you-control-and-adds-the-type (mutants `AmassTokenAlways`, `AmassCountersDropped`, `AmassTypeNotAdded`); also the raw-op scenarios (create, existing Army, controller filter, Army choice) | `op` | follows; gx partial (701.47 partial: its subrules 701.47b, 701.47c, 701.47d are open, see below; 701.47a follows, 6 scn) |
| 701.47b-701.47d | Amass: "amassed" even if some actions were impossible; "the Army you amassed"; older cards read amass Zombies N | 701.47b: every path of `gx-compile::routine::seam::amass` ends on `DESIGNATE ctx.controller, #DESIGNATE_AMASSED, #0`, which stages an `Act` of action `AMASSED` (`seat` the player), Army or none, and `On::Amasses` hears it (scenario `a-real-amass-is-heard-once-the-army-grows`, wrong compile `amass-not-heard`; no real card says "whenever you amass", so no lowering yet); 701.47c: "the Army you amassed" reads the chosen Army (`ObjRef::Picked`); 701.47d is Oracle text, which the front reads already | `op` | partial: 701.47b follows (1 scn); gx partial; open subrules: 701.47c, 701.47d |
| 701.54-701.54e | The Ring tempts you: choose a Ring-bearer, level the emblem | command-zone Ring emblem with `LinkSet` tempt count, two-part Ring-bearer effect record (`p == RING_BEARER`, `WHILE_CONTROLLED`, layer-4 legendary and combat blockability), inherent triggers for levels 2-4 (the level-3 sacrifice skips a phased-out blocker), `Act(RING_TEMPTS)` and `cond::RING_BEARER` | `event` | follows; gx follows (6 scn) |
| 701.60-701.60d | Suspect: menace and cannot block, until it leaves | two-part effect record (`p == SUSPECT`, `WHILE_ON_BATTLEFIELD`) granting menace (layer 6) and `CANT_BLOCK` (rules); `UNDESIGNATE` ends it | `event` | follows; gx follows (3 scn) |
| 701.63-701.63b | Endure: counters or an N/N Spirit token | `gx-front::lower::keyword_act::endure` lowers it to a two-way choice (`Effect::ChooseOne`), asked only while the permanent is on the battlefield (with it gone the counters cannot be put, so the token is made and nothing is asked, 608.2d), between N +1/+1 counters on the permanent and an N/N white Spirit token for the ability's controller; endure 0 lowers to nothing (701.63b: no real card endures a printed 0, so no scenario); an amount that is not a constant (an X, a count) refuses `shape:endure amount`, because a token's size is a printed number; scenarios `a-real-endure-may-put-its-counters-on-the-creature` (`EndureNoCounters`) and `a-real-endure-may-make-a-spirit-token-instead` (`EndureCountersOnly`) and `a-real-endure-with-the-creature-gone-makes-the-token-and-asks-nothing` (`EndureAsksWhenGone`) | `compile` | follows for a constant N; the X cases not-impl; gx partial: 701.63b uncited (no real card endures a constant 0); gx follows on real cards (3 scn) |
| 701.64-701.64b | Harness: becomes harnessed | `Designate` harnessed | `event` | follows; gx unbuilt |
| 701.66-701.66b | Earthbend: land becomes a 0/0 creature with counters and a return trigger | `gx-front::lower::keyword_act::earthbend` lowers it to an indefinite `Continuous` (add the creature type, base 0/0, haste), `AddCounters` and two named once-only `DelayedTrigger`s (the target dies, the target is put into exile) that put the event's new object onto the battlefield tapped under the earthbender; a land put into a hand or a library is not returned; scenarios `a-real-earthbend-makes-the-land-a-haste-creature-with-counters` (`EarthbendNoHaste`), `a-real-earthbent-land-that-dies-returns-tapped` and `a-real-earthbent-land-that-is-exiled-returns-tapped` (`EarthbendNoReturn`, `EarthbendReturnsUntapped`) | `compile` | follows for 701.66a; 701.66b not-impl: no "a player earthbends" trigger event exists; gx partial: 701.66b uncited; gx follows on real cards (3 scn) |
| 701.67-701.67c | Waterbend: pay a cost, tapping artifacts or creatures for generic | `gx-core::cost` object leg that pays generic pips, coupled in `mana_potential` | `op` | follows; gx unbuilt |
| 701.68-701.68d | Blight: -1/-1 counters on a creature you control | `CostPart::Blight(n)` (`gx-front::lower::keyword_act::cost_part`) compiles to one `BLIGHT` leg (`gx-compile::layout::parts::legs`) that `gx-core::control::activate::costs::kw` pays: one decision over the creatures the activator controls, the chosen one gaining `n` -1/-1 counters (701.68a); an activation's cost, and the instruction "blight N" (`keyword_act::blight`, a `PayMust`, or a `PayCost` of the cost part that the compiled payment runs through the same leg); a spell's additional cost paid one way of two with mana ("blight N or pay {M}": a `CHOICE` casting record whose leg is the blight, `gx-core::control::cast::blight_leg`: one creature whatever N, scenario `a-real-blight-two-or-pay-puts-two-counters-on-one-creature-or-takes-the-mana`, mutants `CastBlightPickPerCounter`, `CastBlightOneCounter`); an optional "blight N" instruction is one pick list over the creatures you control with DONE, no yes or no first (`gx-compile::routine::pay_chosen::blight_one`, 608.2d; scenarios `a-real-optional-blight-or-lose-life-is-one-pick-with-done`, `a-real-optional-blight-declined-takes-the-consequence`, mutants `BlightAsksYesNo`, `BlightPickOneCounter`); another player's blight and the blighted creature of a reflexive trigger (701.68c) are not built; scenarios `a-real-blight-cost-puts-a-counter-on-a-creature-you-choose-never-an-opponents`, `a-real-optional-blight-puts-a-counter-on-a-creature-you-choose-then-pays-off`, `a-real-blight-cannot-be-chosen-without-a-creature-to-put-counters-on`, `a-real-blight-cost-is-not-payable-without-a-creature-you-control` (mutants `BlightNoCounters`, `BlightOpponents`, `BlightNoCreatureNeeded`) | `compile` | follows 2, unknown 1; gx partial: 701.68a follows on a real card (4 scn); 701.68b follows (1 scn); 701.68c, 701.68d are uncited |
| 701.69-701.69a | Heal: remove marked damage | `gx-core::exec::obj_ops` `REMOVE_DAMAGE` stages `ClearDamage` with the amount removed, 0 for all marked damage: scenarios `healing-some-damage-removes-only-that-much-marked-damage`, `healing-more-than-is-marked-removes-all-marked-damage`, engine points `HealRemovesAllDamage`, `HealAllLeavesOneDamage` (`rules_scn_unproven`) | `event` | follows; gx follows on the raw op: no lowered card heals yet |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | coverage rows | exchange and support deviate; detain absent | 701.12a: life exchange lets one side apply when the other is prevented; 701.41a: support ignores hexproof and ward. |
| Forge | [`CountersProliferateEffect.resolve`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/ability/effects/CountersProliferateEffect.java#L35) | 701.34a correct | The player chooses any number of entities with counters ([L63](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/ability/effects/CountersProliferateEffect.java#L63)), each gets one counter of each kind it already has. |
| XMage | `WaterbendCost` | not established | 38 citations across 701, 4 in the waterbend cost. |
| phase.rs | `game/effects/` | not established | Densest citations; not read here. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 12 rows</summary>

| Scenario | Proves |
|---|---|
| Exchange life totals when one player cannot gain life: no exchange | 701.12a |
| Exchange control when one permanent leaves before resolution: no exchange | 701.12a |
| Exchange control swaps two permanents indefinitely and ignores same controller | 701.12b |
| Fight when either creature leaves the battlefield before resolution: no damage dealt | 701.14b |
| Fight with a creature of power 0 or negative power: it deals no damage | 701.14d |
| Proliferate a creature with +1/+1 and a player with poison: both grow | 701.34a |
| Support targeting a hexproof creature an opponent controls is not allowed | 701.41a |
| Goaded creature in a four-seat game attacks a player other than the goader | 701.15 |
| Monstrosity 0 still makes the creature monstrous | 701.37b |
| A permanent stays monstrous until it leaves the battlefield | 701.37a, 701.37b |
| Earthbended land dies: returns under the earthbender's control | 701.66a |
| A regeneration shield on a tapped creature taps it no second time | 701.26a |

</details>
