# CR 109 to 111 Objects, permanents, tokens

An object is a slot at one incarnation; a permanent is a slot whose `zone` is the
battlefield; a token is a slot with the `token` status bit and a program-side
token definition instead of a card. Controller lives in the slot and is valid only
on the battlefield and the stack; characteristics are the `chars` view; status is
four bits reset at every entry (CR 110.5b). Tokens outside the battlefield cease
to exist at the next state-based action check and free their slot. Mechanisms:
[store, identity and zones](../hld/01-store-identity-zones.md),
[layers](../hld/06-layers.md), [state-based actions](../hld/09-sba.md).
Terms: [glossary](../glossary.md).

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 109 | Group title | none | `definition` | none |
| 109.1 | What an object is | `gx-state::store` slot at an incarnation | `table` | follows; gx n/a |
| 109.2-109.2b | A card-type word means a permanent; "card", "spell" widen it | `gx-compile::filter` default zone and object-kind operand | `compile` | follows (109.2); no rows for 109.2a-109.2b; gx follows (3 scn): `scenarios/115/a-creature-target-is-a-permanent.scn` |
| 109.2c | A described "source" is a source in any zone | `gx-core::replace::source_ok` reads the damage source whatever zone it is in (a spell on the stack counts); scenario `a-source-may-be-a-spell-on-the-stack`, engine point `SourceFilterBattlefieldOnly` | `filter` | partial: the scenario and engine point pin the source-filter read; no real card's source-described prevention is lowered to it yet |
| 109.2d | "this scheme" widens it | `gx-compile::filter` default zone and object-kind operand | `compile` | no rows for 109.2d |
| 109.3 | An object's characteristics | `gx-view::chars` | `view` | follows; gx n/a |
| 109.4 | Only stack and battlefield objects have a controller | `gx-state::store` slot `controller`, valid by zone | `table` | follows; gx follows |
| 109.4a | A mana ability's controller, as if on the stack | `gx-core::control::activate` mana path (`ctx.controller` is the source's controller, so its mana lands in that seat's pool); producer `gx-front::lower::mana` | `frame` | follows; gx follows: `gx-front::lower::mana` lowers the ability and `gx-core::control::activate` runs it for its source's controller; scenarios `a-mana-abilitys-controller-is-its-sources-controller` |
| 109.4b | A triggered ability waiting to go on the stack | `gx-core::control::trigger` pending record `controller`; producer `gx-front::lower::ability` (`triggered`, `event`: "at the beginning of your upkeep" and the other events) | `frame` | follows; gx follows: `gx-front::lower::ability` lowers the trigger and `gx-core::control::trigger` gives it the controller its source had when it triggered; scenarios `a-pending-trigger-belongs-to-its-sources-controller` |
| 109.4c | An emblem's controller | `gx-state::zone::reset_transient` sets the new object's `controller` for a `ZoneMove{cause Create}` into the command zone; scenario `an-emblem-is-controlled-by-the-player-who-makes-it` (four seats), mutant `CreatedControlledByAnother` | `table` | partial: the engine behaviour is proven; no real producer yet (gx-compile lowers `Effect::CreateEmblem` as not built), so scenario words only |
| 109.4d-109.4g | Planes, vanguards, schemes, conspiracies: controlled by their owner or the planar controller | `gx-state::store` slot `controller` for command-zone cards | `table` | follows; gx n/a: 109.4g in `scenarios/variant-only.txt` (D-PB2) |
| 109.5 | "You" means the controller, or the owner when there is none | `gx-compile::filter` `ctx.controller` operand with owner fallback; `gx-core::control::choose::object` binds `FilterCx.controller` to `ctx.controller` | `compile` | follows; gx follows |
| 110 | Group title | none | `definition` | none |
| 110.1 | A permanent is a card or token on the battlefield | `gx-state::store` zone `BATTLEFIELD` | `table` | follows; gx n/a |
| 110.2 | Owner of a permanent | `gx-state::store` slot `owner` | `table` | follows; gx partial (110.2 partial) |
| 110.2a | Put onto the battlefield under a player's control | `gx-state::zone` `reset_transient`: a resolving permanent spell keeps its controller (608.3); an effect's `ZoneMove` naming a seat (`PUT_ONTO_BATTLEFIELD r, seat, #flags`, `gx-core::exec::library`) makes that seat the controller as it enters, folded in `gx-state::event::emit::moves` and read by the entry grants in `gx-core::act::entering` (614.12), no layer-2 record; compiled from a put of a card from any graveyard under `You` (`gx-compile::routine::library`, the former `engine:put under another controller`): scenario `a-card-put-onto-the-battlefield-under-your-control`, mutants `EntersUnderOwner` (`control`), `EntersUnderItsOwner` (`r6_low`) | `event` | follows; gx follows |
| 110.2b | A permanent spell whose control changed enters under that control | `gx-state::zone` carry table (controller kept, stack to battlefield) | `event` | follows; gx follows |
| 110.3 | A nontoken permanent's characteristics: printed, then effects | `gx-view::chars`; producer `gx-front::lower::effects` (a continuous effect: "gets +2/+2 until end of turn") then `gx-compile::effects` | `view` | follows; gx follows: `gx-view::chars` reads the card's printed face and applies the effect records `gx-front::lower::effects` lowers; scenarios `a-nontoken-permanents-characteristics-are-printed-then-modified` |
| 110.4-110.4a | Permanent types; "permanent card" | `gx-prog::table` permanent-type mask (the title 110.4: scenario `six-permanent-types-enter-and-instants-and-sorceries-do-not`, mutant `PermanentSpellLost`); `gx-front::lower::filter` card-type list of "permanent card" (110.4a: scenario `a-permanent-card-is-a-card-of-a-permanent-type`, no battle or planeswalker card is lowerable yet); `gx-compile::filter` | `table` | partial: Treasure, Food, Gold, Walker, Clue, Blood, Heartwood and Shard are scenario-proven faces in the scenario card table; the gx-compile IR has no predefined-token words |
| 110.4b | "Permanent spell": an artifact, battle, creature, enchantment or planeswalker spell | `gx-core::control::resolve` destination reads the permanent-type mask of the spell's characteristics (scenario `artifact-creature-and-enchantment-spells-are-permanent-spells`, mutant `PermanentSpellLost`; producer: `gx-front::lower` reads each face's `card_types`; no battle or planeswalker card is lowerable yet) | `table` | partial: artifact, creature and enchantment spells are proven; battle and planeswalker spells are not |
| 110.4c | A permanent that loses all its permanent types stays a permanent | `gx-prog::table` permanent-type mask; no read of the types decides membership of the battlefield (scenario `a-permanent-that-loses-all-permanent-types-stays-a-permanent`, engine point `TypelessPermanentLeaves`, `rules_scn_107_115b`) | `table` | unknown: not reached; gx follows (1 scn) |
| 110.5-110.5d | Status: tapped, flipped, face down, phased out; not a characteristic; defaults at entry; only permanents | `gx-state::store` slot `status` bits, reset by `ZoneMove` | `table` | follows; gx follows (5 scn): `scenarios/110/a-tapped-permanent-stays-tapped.scn` |
| 111 | Group title | none | `definition` | none |
| 111.1 | Effects create tokens | `gx-state::zone` `ZoneMove{cause Create}` from zone `NONE`; a replacement rider (`gx-core::replace::rider`) stages the creation as a child row | `event` | follows; gx follows (4 scn: `scenarios/111/an-opponent-s-instant-makes-tokens-under-that-opponent.scn` at four seats, `x-tokens-are-the-announced-number`, `a-token-may-stand-for-a-noncreature-permanent`) |
| 111.2 | The creator owns the token; it enters under the creator's control | `gx-state::zone` `ZoneMove{cause Create}` owner and controller; `TOKENS_CREATED` (id 19), one for each `Cause::Create` row for the creator whoever the token enters under, `History::TokensCreated`; a count of one predefined kind (Treasure, Food, Clue, Blood) is a watch of edge `CREATED` (`Expr::Watched`, `WatchEdge::Created`; `gx-core::act::tally::write_watches`, test `a_created_token_counts_once_for_its_creator`; the one card that asks it also needs other abilities, so no scenario yet); scenarios `a-token-created-this-turn-enables-the-activation`, `a-resolved-spell-copy-is-no-token-created`, `two-tokens-from-one-instruction-make-two-on-the-reader`, mutants `TokensCreatedCountsSpellCopies` and `TokensCreatedFirstOfABatch`; "the Nth token you create each turn" (N above 1, any token) lowers to `NthEachTurn(CreatesToken, N)` on that tally, one count per token, scenario `the-second-token-created-in-a-turn-triggers-once`, mutant `NthTokenCountsWholeBatch` | `event` | follows; gx follows (2 scn: an opponent who is not the active player creates tokens under itself at four seats, `scenarios/111/an-opponent-s-instant-makes-tokens-under-that-opponent.scn`) |
| 111.3-111.4 | The effect sets the token's characteristics, name and subtypes | `gx-compile::routine` token definitions in the program | `compile` | follows; gx follows (5 scn: the token has only the types, size, subtype and colour its effect defines, `scenarios/111/a-token-has-only-the-characteristics-its-effect-defines.scn`; a card named in the token's own ability is the card of that name, `scenarios/111/a-real-token-returns-the-card-that-made-it.scn`, `scenarios/111/a-real-token-returns-its-maker-in-the-upkeep.scn`, `scenarios/111/a-real-token-that-left-returns-its-maker-to-hand.scn`) |
| 111.5 | A token that can't enter (or copies an instant or sorcery) isn't created | `gx-core::replace` probe on `ZoneMove{cause Create}`; `gx-core::exec` spell-type check | `index` | follows; gx follows (1 scn) |
| 111.6 | Tokens are permanents for every effect | `gx-view::chars` (no token special case) | `view` | follows; gx follows (1 scn) |
| 111.7 | A token outside the battlefield ceases to exist | `gx-core::control::sba` `ZoneMove{cause Cease}` to zone `NONE` | `check` | follows; gx follows (1 scn) |
| 111.8 | A token that left the battlefield can't move or return | `gx-core::act` `ZoneMove` guard dropping moves of off-battlefield tokens | `check` | follows; gx follows (1 scn) |
| 111.9 | Legendary tokens | `gx-compile::routine` token definition supertype | `compile` | unknown: not reached; gx follows (1 scn); gx partial: a named legendary token follows the legend rule (scenario `a-legendary-token-follows-the-legend-rule`); a card's named token refuses `TokenName::<kind>` (`gx-front::lower::tokens::face`) |
| 111.10-111.10x | Predefined tokens (Treasure, Food, Clue, Roles and the rest) | `gx-prog::table` predefined token definitions (Lander 111.10u and Incubator 111.10i are right to have no sorcery-speed restriction, as the rule text has none; the mutants `LanderAtSorcerySpeed` and `IncubatorAtSorcerySpeed` add it; `gx-compile`'s `predefined_tokens` test compares every recipe the release makes from a real card with 111.10a to 111.10x, Incubator having none); Junk 111.10t runs `IMPULSE_EXILE` (mutant `permit_row::OutlivesItsTurn`); Vibranium 111.10w is a colourless artifact with indestructible and the restricted `{C}` ability (`dsl::words::cr2_tokens`: `scenarios/111/a-vibranium-token-is-indestructible-and-makes-restricted-mana.scn`) | `table` | partial (111.10t Junk is a scenario-proven face: `scenarios/111/a-junk-token-exiles-the-top-card-to-play.scn` runs its impulse exile with a "this turn" window): Treasure, Food, Gold, Walker, Clue, Blood, Powerstone, Incubator, Heartwood, Shard, Map, Lander, Mutagen, Junk, and Monster, Cursed, Royal, Sorcerer, Virtuous, Wicked, and Young Hero Role tokens are scenario-proven faces in the scenario card table (Sorcerer and Young Hero grant their attack triggers to the enchanted creature in layer 6, so the creature controls them; Map's explore and Incubator's incubate use raw ops; the gx-compile IR has no predefined-token words); the release names the Heartwood token with no subtype, so `gx-front::lower::predefined` adds it (`scenarios/205/a-real-card-red-green-artifact-token-has-its-subtype.scn`); gx follows (23 scn) |
| 111.11 | A token created by name only | `gx-prog::table` token-by-name lookup | `table` | unknown: not reached; gx unbuilt; gx not-impl: a token by name alone refuses `TokenRecipe::<kind>` (`gx-front::lower::tokens`) |
| 111.12 | A token copy of a nonexistent object creates nothing (unless using LKI) | `gx-core::exec::faces` `CREATE_TOKEN_COPY` op skipping a nonexistent object, or reading `held_lki` for a departed source | `op` | unknown: not reached; gx follows (2 scn); gx follows: `gx-core::exec::faces` creates nothing for a gone original, LKI otherwise; scenarios `a-token-copy-of-a-gone-object-creates-nothing`, `a-token-copy-of-a-sacrificed-source-uses-what-it-last-was` |
| 111.13 | A copy of a permanent spell becomes a token on resolution | `gx-core::control::resolve` | `frame` | unknown: not reached; gx follows (1 scn); gx follows: scenario `a-permanent-spell-copy-becomes-a-token`; crate test `token_edge_cases` |

## How the reference engines do it

![CR 109 to 111: gorge follows per group of its ids: 109 17 and 13; 110 15 and 10; 111 36 and 8 (ids in the group, gorge follows).](img/109-111-objects-permanents-tokens-1.svg)

Bars are ids per group, the line gorge follows. 111 is mostly unknown: 27 of
its ids are predefined tokens and copy edge cases that gorge's pools never reach.

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | coverage rows | follows 30 of 68, unknown 31, no row for 4 (and 3 group titles) | Status bits and token ceasing follow; 111.8 notes that ceasing is not a zone change, so no zone-change trigger reads it. |
| Forge | [`GameAction.changeZone`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameAction.java#L122) | 111.8 correct; others not established | A token that is not on the battlefield or the stack stays where it is when an effect would move it, except a spell permanent cast through a play effect. |
| XMage | [`ZonesHandler.moveCard`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/ZonesHandler.java#L32) | not established | Tokens are a separate class (`PermanentToken`) and a separate set in the group zone-change event; the 111.7 and 111.8 paths were not read. |
| phase.rs | [`zones.rs` 111.8 guard](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/zones.rs#L1598) | 111.8 correct | The zone mover refuses to move a token that has left the battlefield, with the stack excepted for spell copies; the SBA then removes it (111.7). |

## Scenarios

<details>
<summary>Full numbers: scenarios, 6 rows</summary>

| Scenario | Proves |
|---|---|
| Exile a token and return it in one resolution: it stays in exile and ceases to exist | 111.7, 111.8 |
| A token dies: "whenever a creature dies" triggers; the token then ceases to exist | 111.6, 111.7 |
| A creature with a Treasure-making attack trigger creates a Treasure the attacker's controller owns | 111.2, 111.10a |
| Steal a creature spell on the stack: it enters under the new controller | 110.2b |
| A face-down creature flickered returns face up and untapped | 110.5b |
| Copy of a creature that was sacrificed as the cost uses its last known characteristics | 111.12 |

</details>
