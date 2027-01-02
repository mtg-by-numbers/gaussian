# CR 903 Commander

Commander is the headline format. Its rules live in three places: the
`gx-prog::format` row (deck size, singleton, life, threshold, the Brawl row),
colour identity computed at compile in `gx-compile::layout`, and store state
read in play: the **commander marker** (the seat record's `cmd_card` id; a
non-token object that seat owns with that card is a commander in every zone,
so the marker travels with the card's physical fields, D20), `CAST_TALLY`,
`CMDR_DAMAGE` and the command zone. The return to the command zone is a
state-based choice (903.9a) plus a rules replacement (903.9b). Mechanism:
[multiplayer and Commander](../hld/13-multiplayer.md); blob form of the
commander facets: [state blob](../hld/12-state-blob.md). Terms: [glossary](../glossary.md).

## Mechanism

![Flow for CR 903 from deck list to Replace owner choice 903.9b: 14 boxes, coloured steps, decisions and stores.](img/903-commander-1.svg)

The deck checks are 100 cards, singleton, colour identity and no sideboard;
the game start puts each commander in the command zone and sets life from the
format row. The tax is 2 for each earlier cast from the command zone; the
`CMDR_DAMAGE` cell is per victim and commander, written by `DamageDealt`.

| Facet | Read | Written |
|---|---|---|
| commander marker (seat record `cmd_card`, matched by owner and card, survives zone changes) | yes | at start only |
| `CAST_TALLY` per seat and commander | `cost` | `CastCommitted` |
| `CMDR_DAMAGE` matrix | `Sba` | `DamageDealt` from the combat damage results stage |
| `ZONE` of commanders | `Sba` (903.9a offer) | `ZoneMove` |

Cost per transition: one bit test per combat damage result, one add in cost
totals when a spell is cast from the command zone, one `sba_cand` entry per
victim whose `CMDR_DAMAGE` changed. No allocation.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 903 | Group title | none | `definition` | none |
| 903.1 | A deck led by a commander | `gx-prog::format` Commander row | `table` | follows; gx follows (1 scn) |
| 903.2 | Two-player or multiplayer; default Free-for-All, attack multiple | `gx-prog::format` Commander row | `table` | follows: 2 to 8 seats; gx follows (1 scn) |
| 903.3 | The commander: a legendary creature, Vehicle or Spacecraft card | `gx-prog::format` deck check; `gx-prog::filter::atom::COMMANDER` reads the slot's marker in a filter; `gx-front::lower::filter`'s `cmdr` hook lowers the `State` leaf, and `gx-compile::filter` makes the atom from card text | `check`, `filter` | follows; gx partial (open: 903.3b); the title's own part follows (1 scn) |
| 903.3a | "Can be your commander" abilities act at deck construction | `gx-prog::format` deck check: `eligible` reads `Kinds::CAN_BE_COMMANDER`, which `gx-compile::layout::identity::deck_facts` sets from `gx-ir::ability::Ability::CanBeCommander` (`gx-front::lower::cmdr::deck_rule` lowers the parser's `DeckRule::CanBeCommander`); `gx-compile` test `deck_pairings::can_be_your_commander_lets_a_planeswalker_lead`; real card: `scenarios/903/a-real-planeswalker-that-can-be-your-commander-leads-a-deck.scn` (wrong compile `CanBeCommanderDropped`), possible since loyalty abilities lower | `check` | follows; gx follows (1 scn): `scenarios/903/a-real-planeswalker-that-can-be-your-commander-leads-a-deck.scn` |
| 903.3b | A melded commander is the commander | `gx-state::zone` meld keeps the commander marker's card | `event` | follows; gx follows: `gx-state::event::emit::pile::meld_face`, scenario `a-melded-commander-remains-its-owners-commander` |
| 903.3c | A merged permanent with a commander is the commander | `gx-state::event::emit::commander::of`: the marker of a merged permanent is that of its commander component, a token on top or not | `event` | follows; gx follows (4 scn): `scenarios/903/a-real-commander-under-a-merged-token-that-dies-may-go-home.scn`, engine point `commander-under-a-token-forgotten` |
| 903.3d | Controlling or casting "a commander" | `gx-prog::filter::atom::COMMANDER` on the commander marker, read by target legality, the trigger subject filter and `COUNT`; `gx-front::lower::filter` (its `cmdr` hook: "a commander", and the "commander you own" conjunction) and `gx-compile::filter` for card text | `filter` | follows; gx follows (2 scn), a battlefield static scope over the filter is a program filter the layer walk tests (`a-static-reaches-only-commander-creatures`) |
| 903.3e | "Your commander" sees current characteristics in any zone | `gx-view::chars` read of the commander card wherever it is; the mana-value pump (`COUNT_CMDR_MV`, `chars::scope::count`) reads it in every zone, the stack included, so a commander being cast still counts while its cost is fixed (601.2f); a real Equipment's pump by the greatest mana value among your commanders lowers in `gx-front::lower::lanes::m1_t14b`: scenario `a-real-commander-mv-pump-reads-the-commander-in-hand-and-library` (engine point `CommanderMvHiddenZonesUnread`) | `view` | follows; gx follows on a real card (1 scn) |
| 903.4 | Colour identity: colours and mana symbols in cost and text, including the mana a spell's own effect adds by name or as a choice among fewer than five colours; a commander's identity is written to its owner's seat at setup and limits "any colour in your commander's identity" mana | `gx-compile::layout` identity per card definition; `gx-core::control::commander::start_with`, `gx-state` `commander_mark`, `gx-core::control::activate::identity` | `compile`, `emit`, `ready` | follows; gx follows (1 scn) |
| 903.4a | Identity is fixed before the game | `gx-prog::card` identity in the deck facts per card definition | `table` | follows; gx follows: the game start every game runs (`gx-core::control::commander::start_chosen` writes the identity from `Program::identity`, which `gx-compile::cmdr::identity` builds from the face's cost and text; the identity life cost is `gx-front::lower::arith` `Expr::IdentityColours`); scenarios a-commanders-identity-is-fixed-before-the-game |
| 903.4b | A colour chosen before the game applies to deck construction | `gx-prog::format` deck check reads the pre-game choice; `gx-core::control::commander::start_chosen` adds it to the commander's identity mark | `check`, `emit` | partial: deck validator ignores the choice; gx follows (2 scn) |
| 903.4c | Reminder text is ignored | `gx-compile::layout::intrinsic`: a basic land type's mana ability (reminder text) is left out of `identity` | `compile` | follows; gx follows (1 scn) |
| 903.4d | Back faces count | `gx-compile::layout` union over faces (`identity_of`, the real producer: `deck_facts` over `Lowered` card and `faces`); scenario `a-double-faced-cards-back-face-colour-joins-its-identity-in-a-deck`, wrong compile `IdentityFirstFaceOnly` | `compile` | follows; gx follows (1 scn) |
| 903.4e | Alternative characteristics count | `gx-compile::layout` union over faces (an Adventure inset joins the card's identity); scenario `an-adventurers-adventure-colour-joins-its-identity-in-a-deck`, wrong compile `IdentityFirstFaceOnly` | `compile` | follows; gx follows (1 scn) |
| 903.4f | Identity is undefined without a commander: such a seat's identity mana abilities add nothing, and a cost that pays life for the number of colours in its identity is unpayable | `gx-core::control::activate::identity` (seat identity 0); `gx-core::exec` identity value op yields undefined; `gx-prog::spell::leg::LIFE_IDENTITY` paid through `gx-core::control::activate::costs::identity_life` (a colourless commander's marker pays 0, no commander pays nothing) | `ready`, `op` | follows; gx follows (2 scn) |
| 903.5 | Commander deck construction rules | `gx-prog::format` deck checks, every rule over every deck; scenario `every-commander-deck-is-checked-by-each-rule` (four seats), mutants `DeckSizeIgnored`, `DeckCopiesIgnored`, `DeckIdentityIgnored` (`commander`) | `check` | follows; gx partial: 903.5a-d and 903.5f follow; 903.5e follows on the deck check through scenario words only, with no producer (no card's deck-construction ability is compiled; RS-113-6n) |
| 903.5a | Exactly 100 cards | `gx-prog::format` deck check | `check` | follows; gx follows (1 scn) |
| 903.5b | Singleton by English name, basics excepted | `gx-prog::format` deck check | `check` | follows; gx follows (1 scn) |
| 903.5c | Identity within the commander's | `gx-prog::format` deck check | `check` | follows; gx follows (1 scn) |
| 903.5d | Basic land types within the commander's identity | `gx-prog::format` deck check | `check` | follows; gx follows (1 scn) |
| 903.5e | A commander's own deck-construction abilities apply only while it is the deck's commander, before the game (new at the 2026-11-06 pin) | `gx-prog::format` deck check reads the commander's deck-construction ability (`DeckFacts::as_commander`) from the deck's commanders only; scenario `a-commanders-deck-rule-applies-only-while-it-is-the-commander` (four seats, setup word `commander-copy-limit`), mutants `CommanderLimitIgnored` and `CommanderLimitFromTheDeck` (`cr_8_903`) | `check` | follows; gx partial: proven on the deck check through the scenario word `commander-copy-limit`; no producer (no card's deck-construction ability is compiled; queued as RS-113-6n) |
| 903.5f | No sideboards (was 903.5e before the 2026-11-06 pin) | `gx-prog::format` sideboard size 0 | `table` | follows; gx follows (1 scn) |
| 903.6 | Commander starts in the command zone; shuffle the rest | `gx-core::control::game` start | `frame` | follows; gx follows (1 scn) |
| 903.7 | Life 40, hand of seven | `gx-prog::format` starting life and hand | `table` | follows; gx follows (1 scn) |
| 903.8 | Cast from the command zone with tax {2} per previous cast; the casts themselves are a number too (`Expr::CommanderCasts`, read as seat property `CMDR_CASTS`, or `COUNT_CMDR_CASTS` in a static pump, which records `TURN_HISTORY` so a cast committed makes the static be walked again) | `gx-core::cost` tax from `CAST_TALLY`; `gx-state::event::emit::commander::total_casts` | `op` | follows; gx follows (2 scn) |
| 903.9 | A commander may return to the command zone | none | `definition` | partial: see 903.9a and 903.9b; gx n/a: definition, proved by 903.9a and 903.9b |
| 903.9a | From graveyard or exile, at state-based check time | `gx-core::control::sba` owner's choice | `check` | follows; gx follows (1 scn) |
| 903.9b | Instead of hand or library: a replacement | `gx-core::replace` with a rules entry in `gx-view::repl_index` | `index` | partial: always applied first; gx follows (1 scn) |
| 903.9c | A merged or melded commander put into the command zone by 903.9b: only the commander card goes there, each other component to the zone the move was going to | `gx-core::replace::values::redirected` keeps the destination; `gx-state::event::emit::pile` splits the pile | `op` | unknown: not located; gx follows (2 scn) |
| 903.10 | Commander win and loss rules | none | `definition` | follows; gx unbuilt |
| 903.10a | 21 combat damage from one commander: loss | `gx-core::control::sba` reads `CMDR_DAMAGE` (704.6c) | `check` | follows; gx follows (1 scn) |
| 903.11 | No cards from outside the game except by named rules | `gx-prog::format` outside-game pool empty | `table` | partial: wishes reach a sideboard; gx unproven |
| 903.11a | A card brought in must match name and identity rules | `gx-core::control::choose` filter on identity and name | `check` | not-impl: no check; gx unbuilt |
| 903.12 | Brawl option title | none | `definition` | none; gx n/a: group title |
| 903.12a | Brawl uses Commander rules with changes | `gx-prog::format` Brawl row | `table` | not-impl: no Brawl; gx follows (1 scn) |
| 903.12b | Decks usually from Standard cards | `gx-prog::format` Brawl legal-set table, checked at deck build ([15](../hld/15-everything-in.md)) | `deferred` | not-impl: no Brawl legal-set table; gx unbuilt |
| 903.12c | Commander may also be a planeswalker | `gx-prog::format` Brawl deck check | `check` | not-impl: no Brawl; gx follows (1 scn) |
| 903.12d | Exactly 60 cards | `gx-prog::format` Brawl deck check | `check` | not-impl: no Brawl; gx follows (1 scn) |
| 903.12e | Colourless commander: basics of one type | `gx-prog::format` Brawl deck check | `check` | not-impl: no Brawl; gx follows (1 scn) |
| 903.12f | Life 25 in two-player, 30 in multiplayer | `gx-prog::format` Brawl row | `table` | not-impl: no Brawl; gx follows (1 scn) |
| 903.12g | First mulligan free | `gx-prog::format` Brawl row | `table` | not-impl: no Brawl; gx follows (1 scn) |
| 903.12h | No commander damage loss | `gx-prog::format` Brawl threshold none | `table` | not-impl: no Brawl; gx follows (1 scn) |
| 903.13-903.13g | Commander Draft | `gx-prog::format` Commander Draft row: deck from the draft pool, commander rules after ([15](../hld/15-everything-in.md)) | `deferred` | not-impl: no draft; gx unbuilt |

## How the reference engines do it

![CR 903: rule ids (of 50) each engine's source names: gorge rows 49, phase.rs cites 34, XMage cites 4, Forge cites 3.](img/903-commander-2.svg)

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`replacement_cmdzone.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/replacement_cmdzone.go), [`sba.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/sba.go), [`mana.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/mana.go), [`deck.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/deck/deck.go) | follows 27 of 49, partial 4, not-impl 17, unknown 1 | Core play rules follow; 903.9b is always applied first among replacements; Brawl and Commander Draft are not offered. |
| Forge | [`Player` commander damage](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/player/Player.java#L679), [loss check](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/player/Player.java#L2046) | 903.10a correct; 903.12h correct | Combat damage from a commander adds to a per-commander map keyed by the real card behind a merged permanent; Brawl, Oathbreaker and Tiny Leaders skip it; the loss test is 21 or more. |
| XMage | [`CommanderInfoWatcher.watch`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/watchers/common/CommanderInfoWatcher.java#L39), [`GameCommanderImpl`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameCommanderImpl.java#L259) | 903.10a correct | One watcher per commander counts combat damage to each player, including from a mutated permanent containing it; a player with more than 20 from one commander loses. |
| phase.rs | [`commander_tax`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/commander.rs#L11), [`commander_lethal_headroom`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/commander.rs#L102) | 903.8 partial; 903.10a correct | Tax is 2 times a cast count keyed by object id; whether the id survives zone changes was not read. Commander damage is per defender and commander, against a threshold the format sets (none for formats without it). |

## Scenarios

<details>
<summary>Full numbers: scenarios, 11 rows</summary>

| Scenario | Proves |
|---|---|
| Deck of 99 plus commander with one off-identity card: rejected, card named | 903.5a, 903.5c |
| Commander with a double-faced back of another colour: identity is the union | 903.4d |
| Pay life equal to a two-colour commander's identity: 2; a colourless commander's: 0 | 903.4, 903.4f, 119.4 |
| A colour chosen before the game joins the commander's identity for the deck check: a red card under a white commander that chose red is legal, refused with no choice, and a choice on a commander without the ability is refused | 903.4b |
| A chosen colour counts in the identity all game: a white commander that chose blue pays 2 life for two colours | 903.4b |
| Commander cast, killed, returned by its owner, cast again: second cast costs 2 more | 903.8, 903.9a |
| Commander bounced to hand: owner chooses command zone; another replacement on the same move is ordered with it | 903.9b, 616.1 |
| Merged commander put into the command zone (903.9b): only the commander goes, each other component to where the move was going | 903.3c, 903.9c |
| 21 combat damage from one commander over three turns: loss; 21 split over two commanders: no loss | 903.10a |
| Brawl, four seats: life 30, 60-card deck, no commander damage loss | 903.12d, 903.12f, 903.12h |
| A static scope names only the commander: the marker follows the card out of the command zone and back (`a-static-reaches-only-commander-creatures`) | 903.3, 611.3a |

</details>
