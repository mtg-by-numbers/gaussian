# CR 509 Declare Blockers Step

Declaring blockers is the `DeclareBlockers` frame: each defending player, in
APNAP order, answers one `Choose` per candidate blocker, and every option
offered keeps the declaration extendable to the requirement maximum the
solver computes as a min-cost flow. Design: [combat](../hld/10-combat.md);
triggers: [triggered abilities](../hld/08-triggers.md). Terms:
[glossary](../glossary.md).

## Mechanism

![Flow for CR 509 from defenders in APNAP order to trig_index: 12 boxes, coloured steps, decisions and stores.](img/509-declare-blockers-1.svg)

The graph joins each blocker to the attackers it may block, and `BlockForbid`
removes arcs for flying, fear and landwalk. An option is offered only when the
fixed prefix still reaches M and menace and alone checks stay satisfiable; each
action chooses none, one attacker, several when capacity allows, or finishes.
The cross-engine canonical walk offers BLOCK on an unblocked menace attacker
(CR 702.111b) only while a later unasked creature can be its second blocker
(per #2246).
Block costs are totalled and paid in a mana window (509.1d-f), and the commit's
`DeclareBlocker` events meet block, becomes-blocked and unblocked triggers.

| Facet | Read | Written |
|---|---|---|
| signatures of blockers and attackers (`CHARS_*`) | yes | no |
| `TAPPED`, `CONTROLLER` | yes | no |
| lands each defending player controls (landwalk) | yes, once per declaration | no |
| `COMBAT` | yes | `DeclareBlocker` |

Cost per transition: one option list per candidate blocker; with no
requirement the test is a mask check plus the menace partner count. No
allocation.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 509 | Group title | none | `definition` | none |
| 509.1 | Declaring blockers is a turn-based action in ordered steps; illegal declarations are reversed | `DeclareBlockers` frame, one pass per defending player in APNAP order | `frame` | follows; gx partial (509.1 partial) |
| 509.1a | Choose blockers: untapped, not battles; each blocks an attacker attacking its controller or that player's permanents | per-blocker `Choose`; candidates by signature mask; pairs by the solver graph | `decision` | follows; gx follows |
| 509.1b | Restrictions must be obeyed, including evasion | `BlockForbid`, `BlockerBound`, `CountBound`, `Alone` checks in the solver; "can't ... unless" checked at declaration on finished characteristics, gated on zone list, `self_only`, and level/solved flags with one battlefield-segment read per `(controller, n)` per declaration: `gx-core::control::combat::rule::unless`; a filtered "can't be blocked by ..." is a `gx_prog::combat::Kind::CantBeBlockedBy` check collected once per declaration and tested on the pair's current characteristics (`gx-core::control::combat::checks`), since every `chars` bit is taken; its scope is the source, the object the source is attached to (CR 303.4m), the source controller's creatures, or every creature with the static's set as the check's `who` (`gx-compile::combat::blocked_by`); "can't be blocked by more than N creatures" is a `Kind::MaxBlockers` check over the same scopes with N in its first pip byte (`gx-front::lower::rule` lowers `RuleChange::CombatGroup` to `Change::MaxBlockers`, `gx-compile::combat::max_blockers`), read where a block is offered or declared (`checks::Active::room`: the least limit covering the attacker must exceed the blockers already declared, and a menace attacker needs room for two, so both together leave it unblockable; scenario `cant-be-blocked-by-more-than-one`), though the 509.1c requirement solver does not model the limit | `check` | partial: plain can't block and can't be blocked are `chars` rule bits (w11-rule); LOUD: MinMaxBlocker Noted (AGENTS row) |
| 509.1c | Obey the maximum number of requirements without paying costs | `gx-core::control::combat::solver`: min-cost flow over `Scratch` (`BlockRequire`, `BeBlockedRequire`, `LureRequire`) with menace branching; taxed edges do not force payment; an effect's "all creatures able to block it do so" or "must be blocked if able" (CR 611.2c) is a rule bit of the attacker (`gx_compile::rule::effect_op`, `gx_view::chars::block_reqs`) that the same solver counts | `check` | partial: two effects that set the same requirement on one attacker count once; "must be blocked by two or more creatures if able" is a second... |
| 509.1d | Total cost to block is locked in | `DeclareBlockers` `TOTAL` stage locks summed `BlockCost` pips into the frame plan; a card's "can't block unless its controller pays" is `gx-ir::rule::BlockTax` from `gx-front::lower::rule`, one `BlockCost`/`AllCreatures` check from `gx-compile::combat` in `Row::combat`; a tax gated on its source being an attacking creature (CR 611.3a, 506.4) carries `gx_prog::combat::flags`, and a check whose condition fails at the declaration is not collected | `op` | follows; gx follows |
| 509.1e | Mana abilities may be activated | `DeclareBlockers` `MANA` stage (`combat::pay`) mana window | `frame` | follows; gx partial (509.1e partial) |
| 509.1f | Pay all costs; no partial payment | `DeclareBlockers` `PAY` stage (`gx-core::mana` payment; failure rolls back that seat's declaration to its 509.1a undo mark) | `op` | follows; gx partial (509.1f partial) |
| 509.1g | Chosen creatures become blocking creatures | `DeclareBlocker` event writes `BlockPair` rows | `event` | follows; gx partial (509.1g partial) |
| 509.1h | Attackers with blockers become blocked, others unblocked, until removed or changed by an effect | `DeclareBlocker` sets `Combatant.blocked`; later removal of blockers leaves it set; an effect that makes an unblocked attacker blocked is `Effect::BecomeBlocked` (`BECOME_BLOCKED`), a `DeclareBlocker` with flags bit 2 that sets the mark with no blocker and no pair (`scenarios/509/an-attacker-made-blocked-by-a-spell-becomes-blocked.scn`, `scenarios/506/a-spell-after-blockers-makes-an-unblocked-attacker-blocked.scn`; mutant `BecomeBlockedUnmarked`) | `event` | follows; gx follows |
| 509.1i | Block triggers trigger | `DeclareBlocker` event matched by `gx-core::trigger` with `gx-view::trig_index` | `index` | follows; gx follows |
| 509.2 | Active player gets priority | `gx-core::control::priority` | `frame` | follows; gx partial (509.2 partial) |
| 509.2a | Declaration triggers go on the stack before priority | `gx-core::control::trigger` before the `Priority` push | `frame` | follows; gx partial (509.2a partial) |
| 509.3 | Block trigger conditions vary | `gx-ir::ability` trigger conditions over `DeclareBlocker`, entered or declared | `front` | follows; gx partial (509.3 partial) |
| 509.3a | "Whenever [a creature] blocks": once per combat, also when an effect makes it block | trigger on the blocker's first pair in an event batch; an entered `DeclareBlocker` only if not already blocking | `index` | follows; gx follows |
| 509.3b | "Whenever [a creature] blocks a creature": once per attacker blocked | trigger per pair in the event batch; the per-blocker trigger is proven under 509.3a (`scenarios/509/every-blocker-of-an-attacker-triggers-a-block-watcher.scn`; mutant `BlockTriggerFirstBlockerOnly`); a declared blocker triggers once and a creature an effect puts onto the block does not (`scenarios/509/a-creature-put-onto-the-block-never-blocks-a-creature.scn`; mutant `BlocksHearsEntered`) | `index` | partial: "once for each attacker blocked" is not proven: a creature can block only one attacker (`gx-core::control::combat::block` has no "can block an additional creature" record), so no scenario can show one blocker triggering once per attacker; gx partial (509.3b partial) |
| 509.3c | "Whenever [a creature] becomes blocked": once per combat | trigger on the attacker's first pair; a `DeclareBlocker` makes it blocked only if not already blocked: `gx-core::control::combat::block::send` stages one `BLOCKERS_DECLARED` `Act` per attacker, however many blockers it has, so a count-at-least-one row fires once (`scenarios/509/a-blocked-trigger-fires-once-however-many-blockers.scn`; mutant `BlockedFiresPerBlocker`). Real cards reach it: `gx-front::lower::ability::event` lowers `ObjectEvent::BecomesBlocked` to `TriggerEvent::BecomesBlocked`, and `gx-compile::layout::blocked` compiles it to that row (`scenarios/509/a-real-becomes-blocked-creature-triggers-once-per-combat.scn`; mutant `BecomesBlockedEveryAttacker`) | `index` | partial: built for blockers declared, on real cards; an effect that makes an unblocked attacker blocked reaches the row through the `combat::BLOCKERS_CHANGED` row (count 0 to 1) `BECOME_BLOCKED` stages that row, and an attacker still blocked after its blockers left (509.1h) would trigger again there (follow-up RS-509-3c-CHANGED) |
| 509.3d | "Becomes blocked by a creature": once per blocker | trigger per pair, including entered `DeclareBlocker` pairs: an `On::Blocks` row with `seat::ATTACKER_SIDE` reads the attacker the pair names for its `this` relation and filter, and an entered or effect-made block counts (`gx-core::trigger::program`; `becomes-blocked-by-a-creature-triggers-once-per-blocker`, engine point `blocked-by-first-blocker-only`; `a-creature-put-onto-the-block-triggers-becomes-blocked-by`, engine point `blocked-by-skips-entered`) | `index` | partial: `TriggerEvent::BecomesBlockedBy` and gx-front's lowering of a block pair with a creature as its other half emit the row (`a-real-creature-becomes-blocked-by-a-creature-triggers-per-blocker`); a body that names the other creature of the pair ("that creature") reads it through `TriggerEvent::BlocksAttacker` and `seat::ATTACKER_SUBJECT` on a blocks row (`a-real-block-pair-trigger-names-the-other-creature`; engine point `block-group-names-the-blocker`); a number read from that creature (its power or toughness, as "life equal to that creature's toughness") is the sum over the one-member event group (`a-block-pair-body-reads-the-other-creatures-toughness`, engine point `block-group-names-the-blocker`); a body that is not one object effect otherwise keeps its refusal |
| 509.3e | Triggers on a number of blockers count at declaration or when an effect adds or removes blockers | `gx-core::control::combat` `block` `pc::SENT` writes an attacker's live blocker count in the `Act`'s `c` (`act_kind::BLOCKERS_DECLARED`, a removed pair is not a blocker); `cond::EVENT_N` compares it at the event and the trigger's amount carries it to `ctx.event_n` at resolution (`scenarios/509/blocked-by-two-or-more-counts-at-the-declaration.scn`); an effect that adds or removes a blocker stages the same row with the count before in `b` and `combat::BLOCKERS_CHANGED` set (`an-effect-adding-a-blocker-refires-a-blocker-count-trigger.scn`, `an-effect-removing-a-blocker-refires-a-blocker-count-trigger.scn`; mutants `EnteredBlockerCountUnstaged`, `RemovedBlockerCountUnstaged`, `BlockerChangeRefiresHeldCount`); a blocker that leaves the battlefield or phases out is read by `gx-core::act` `blockers_fell`, which compares `combat::count::Counts` taken before the batch writes with the counts at its end (`a-blocker-leaving-the-battlefield-refires-a-blocker-count-trigger.scn`, `a-phased-out-blocker-refires-a-blocker-count-trigger.scn`; mutant `DepartedBlockerCountUnstaged`) | `index` | partial: the first sentence (the count at the declaration) is built through a scenario word only for counts of two or more: the one compile path that emits `On::BlockersDeclared` with `cond::EVENT_N` is "becomes blocked" (a count of at least one, `gx-compile::layout::blocked`, 509.3c), so no card's "blocked by N or more" reaches it; the second sentence is built for an effect that adds a blocker (`ENTER_BLOCKING`) or removes one (`REMOVE_FROM_COMBAT`): each stages an `Act(BLOCKERS_DECLARED)` row with the count before in `b`, the count after in `c` and `combat::BLOCKERS_CHANGED` set, and `EVENT_N` holds for it only when the change makes the comparison true, so a count that already held does not fire again; a batch reports at most `combat::count::CAP` blocked attackers whose blocker left; no gx-front lowering or compile path emits a count word for "blocked by N or fewer" or "blocked by N or more" (a count of two or more), so no card reaches it; follow-up: the lowering brief on #2152 |
| 509.3f | Characteristics are checked at declaration or when the effect makes it block | trigger filter reads `chars` of the blocker at the event (no LKI): `gx-core::trigger::program` `event_ok` (`scenarios/509/a-block-trigger-filter-reads-the-blocker-at-the-declaration.scn`; mutant `BlockFilterReadsTheAttacker`); the filter reaches the row through `gx-front::lower::ability::event` and `gx-compile::layout` (`On::Blocks`) | `index` | follows; gx follows
| 509.3g | "Attacks and isn't blocked": no blockers declared for it, even if it entered attacking | `gx-core::control::combat` `block` `pc::SENT` names every live attacking row (an entered attacker too) with its blocker count and its blocked mark in flags bit 0 (`act_kind::BLOCKERS_DECLARED`), so an attacker whose blockers left is not unblocked (509.1h): `scenarios/508/an-unblocked-attacker-triggers-after-blockers-are-declared.scn`, `scenarios/509/an-attacker-entered-attacking-and-unblocked-triggers.scn` | `index` | partial: built for a card: `gx-ir` `TriggerEvent::AttacksUnblocked` lowers from the parser's `AttacksAndIsNotBlocked` (`gx-front::lower::ability::event`) and compiles to `On::Unblocked` with no condition (`gx-compile::layout::trigger`), once per attacker at the declaration (`scenarios/509/an-unblocked-attacker-with-the-real-word-triggers-once.scn`, `scenarios/509/a-blocked-attacker-with-the-real-word-never-triggers.scn`; mutant `attacks-unblocked-as-attack`); a body that reads the event's object keeps its refusal; the batched form ("one or more attackers aren't blocked") is not lowered (#2152) |
| 509.4 | Entering blocking: controller chooses which attacker, or the effect says; not "declared" | `gx-core::exec` `ENTER_BLOCKING` emits `DeclareBlocker` with the entered flag, not `DeclareBlockers`; a token made blocking is `Effect::CreateTokensBlocking` (`COLLECT_NEXT`, then `ENTER_BLOCKING` per token; `scenarios/509/a-token-made-after-blockers-enters-blocking-the-attacker.scn`, mutant `TokenNotBlocking`) | `op` | follows; gx follows |
| 509.4a | Named attacker no longer attacking, or not attacking that player: enters, not blocking | `gx-core::exec` `ENTER_BLOCKING` attacker check | `check` | follows; gx follows |
| 509.4b | Entering blocking ignores declaration requirements and restrictions | `gx-core::exec` `ENTER_BLOCKING` skips the declaration solver | `op` | follows; gx follows |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`validateBlockers`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/combat.go#L996), [`admissiblePair`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/combat.go#L1130), [`blockRequiredCore`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/decision/block_required.go#L36) | 509.1c partial; others mostly correct | Coverage: 17 of 24 follow, 6 partial. One predicate decides both the offer list and the validator, and a team search finds the most requirement units, but the search stops at a node budget ([L10](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/decision/block_required.go#L10)) and then accepts fewer. "Exactly N blockers" requirements and some block statics are noted partial. |
| Forge | [`CombatUtil.validateBlocks`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/CombatUtil.java#L638), [`mustBlockAnAttacker`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/CombatUtil.java#L746) | 509.1c partial; 509.1b correct for the keywords read | Each creature with a block duty is tested alone against a running pool of free blockers; no declaration-wide maximum is computed, so trading one requirement for another is judged locally. Block-alone and blocker-count restrictions are checked over the whole declaration. |
| XMage | [`Combat.checkBlockRequirementsAfter`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/combat/Combat.java#L915), [`checkBlockRestrictionsAfter`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/combat/Combat.java#L1333) | 509.1c partial | Builds per-attacker sets of potential blockers for "must be blocked" effects and checks each; a human who breaks one is told and asked again, the AI's declaration is fixed by taking the first potential blocker. |
| phase.rs | [`validate_blockers_core`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/combat.rs#L3371), [`BlockDeclarationConstraints`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/combat.rs#L2822) | 509.1c correct | An exact search over each blocker's capacity-bounded choices finds the tax-free maximum; proposals below it are replaced by a witness declaration. Exponential worst case, no budget. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 13 rows</summary>

| Scenario | Proves |
|---|---|
| Flying attacker, ground blocker without reach: the blocker is not offered that attacker | 509.1b, 702.9b |
| Lure attacker with menace and one able blocker: not blocking is legal | 509.1c, 702.111b |
| "Blocks each combat if able" creature and a "must be blocked" attacker it cannot block: both requirements counted separately | 509.1c |
| Block tax of {1}: not blocking is legal even with a requirement | 509.1c, 509.1d |
| Menace attacker, block tax {1} per blocker, two blockers, one mana: no block offered | 509.1d, 702.111b |
| Blocker removed: attacker stays blocked | 509.1h |
| An attacker blocked by two creatures triggers "blocked by two or more" once, one blocked by a single creature does not | 509.3e |
| A creature put onto the battlefield blocking an attacker with one blocker makes "blocked by two or more" fire once; a third does not fire it again (`an-effect-adding-a-blocker-refires-a-blocker-count-trigger`) | 509.3e |
| A blocker destroyed or phased out makes "blocked by one or fewer" fire when the count falls to one (`a-blocker-leaving-the-battlefield-refires-a-blocker-count-trigger`, `a-phased-out-blocker-refires-a-blocker-count-trigger`) | 509.3e |
| A blocker removed from combat makes "blocked by one or fewer" fire when the count falls to one, not when it falls to none (`an-effect-removing-a-blocker-refires-a-blocker-count-trigger`) | 509.3e |
| "Attacks and isn't blocked" waits for the declaration and fires for an attacker that entered attacking | 509.3g |
| An attacker blocked by two creatures: a watcher of any block gains life once per blocker | 509.1i, 509.3a |
| An attacker blocked by two creatures triggers "becomes blocked" once; an unblocked one does not | 509.3c |
| Block watcher filtered to creatures with flying: only the flying blocker triggers | 509.1i, 509.3f |
| Creature put onto the battlefield blocking: no "whenever blocks" trigger, "becomes blocked by a creature" does | 509.3d, 509.4 |
| Two defending players: two declarations, APNAP order | 509.1 |

</details>
