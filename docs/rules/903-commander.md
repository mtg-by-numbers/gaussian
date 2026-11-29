# CR 903 Commander

Commander is the headline format. Its rules live in three places: the
`gx-prog::format` row (deck size, singleton, life, threshold, the Brawl row),
colour identity computed at compile in `gx-compile::layout`, and four store
facets read in play (`COMMANDER` on the physical card, `CMD_CASTS`,
`CMD_DAMAGE`, the command zone). The return to the command zone is a
state-based choice (903.9a) plus a rules replacement (903.9b). Mechanism:
[multiplayer and Commander](../hld/13-multiplayer.md); blob form of the
commander facets: [state blob](../hld/12-state-blob.md). Terms: [glossary](../glossary.md).

## Mechanism

```mermaid
flowchart TB
  subgraph build[game build]
    D[deck list] --> F[gx-prog::format checks<br/>903.5: 100 cards, singleton,<br/>identity subset, no sideboard]
    F --> S[control::game start:<br/>commander to command zone 903.6,<br/>life from format 903.7]
  end
  subgraph play[play]
    C[cast from command zone] --> T[cost: + 2 x CMD_CASTS 903.8]
    T --> K[601.2i: emit CommanderCast]
    M[combat damage by a COMMANDER card<br/>to a player] --> X[CMD_DAMAGE victim, commander += n]
    X --> Y{Sba: any cell >= threshold?}
    Y -- yes --> L[Leave 704.6c]
    G[commander put into graveyard or exile] --> O[Sba: owner may move it<br/>to command zone 903.9a]
    H[commander would go to hand or library] --> R[repl_index: owner may<br/>send it to command zone 903.9b]
  end
```

| Facet | Read | Written |
|---|---|---|
| `COMMANDER` (bit on the physical card, survives zone changes) | yes | at start only |
| `CMD_CASTS` per seat and commander | `cost` | `CommanderCast` |
| `CMD_DAMAGE` matrix | `Sba` | combat damage results stage |
| `ZONE` of commanders | `Sba` (903.9a offer) | `ZoneMove` |

Cost per transition: one bit test per combat damage result, one add in cost
totals when a spell is cast from the command zone, one `sba_cand` entry per
victim whose `CMD_DAMAGE` changed. No allocation.

## Rule map

| CR | Subject | Home | Mechanism | gorge |
|---|---|---|---|---|
| 903 | Group title | none | `definition` | none |
| 903.1 | A deck led by a commander | `gx-prog::format` Commander row | `table` | follows |
| 903.2 | Two-player or multiplayer; default Free-for-All, attack multiple | `gx-prog::format` Commander row | `table` | follows: 2 to 8 seats |
| 903.3 | The commander: a legendary creature, Vehicle or Spacecraft card | `gx-prog::format` deck check | `check` | follows |
| 903.3a | "Can be your commander" abilities act at deck construction | `gx-compile::keyword` deck-construction flag | `compile` | follows |
| 903.3b | A melded commander is the commander | `gx-state::zone` meld carries `COMMANDER` | `event` | follows |
| 903.3c | A merged permanent with a commander is the commander | `gx-state::zone` merge carries `COMMANDER` | `event` | follows |
| 903.3d | Controlling or casting "a commander" | `gx-compile::filter` commander predicate on `COMMANDER` | `filter` | follows |
| 903.3e | "Your commander" sees current characteristics in any zone | `gx-view::chars` read of the commander card wherever it is | `view` | follows |
| 903.4 | Colour identity: colours and mana symbols in cost and text | `gx-compile::layout` identity per card definition | `compile` | follows |
| 903.4a | Identity is fixed before the game | `gx-prog::table` identity byte per card definition | `table` | follows |
| 903.4b | A colour chosen before the game applies to deck construction | `gx-prog::format` deck check reads the pre-game choice | `check` | partial: deck validator ignores the choice |
| 903.4c | Reminder text is ignored | `gx-compile::layout` | `compile` | follows |
| 903.4d | Back faces count | `gx-compile::layout` union over faces | `compile` | follows |
| 903.4e | Alternative characteristics count | `gx-compile::layout` union over faces | `compile` | follows |
| 903.4f | Identity is undefined without a commander | `gx-core::exec` identity value op yields undefined | `op` | follows |
| 903.5 | Commander deck construction rules | `gx-prog::format` deck checks | `check` | follows |
| 903.5a | Exactly 100 cards | `gx-prog::format` deck check | `check` | follows |
| 903.5b | Singleton by English name, basics excepted | `gx-prog::format` deck check | `check` | partial: duplicate entries not merged |
| 903.5c | Identity within the commander's | `gx-prog::format` deck check | `check` | follows |
| 903.5d | Basic land types within the commander's identity | `gx-prog::format` deck check | `check` | follows |
| 903.5e | No sideboards | `gx-prog::format` sideboard size 0 | `table` | partial: sideboard not rejected |
| 903.6 | Commander starts in the command zone; shuffle the rest | `gx-core::control::game` start | `frame` | follows |
| 903.7 | Life 40, hand of seven | `gx-prog::format` starting life and hand | `table` | follows |
| 903.8 | Cast from the command zone with tax {2} per previous cast | `gx-core::cost` tax from `CMD_CASTS` | `op` | follows |
| 903.9 | A commander may return to the command zone | none | `definition` | partial |
| 903.9a | From graveyard or exile, at state-based check time | `gx-core::control::sba` owner's choice | `check` | follows |
| 903.9b | Instead of hand or library: a replacement | `gx-core::replace` with a rules entry in `gx-view::repl_index` | `index` | partial: always applied first |
| 903.9c | A merged or melded commander returns with all components | `gx-core::replace` moves every component | `op` | unknown: not located |
| 903.10 | Commander win and loss rules | none | `definition` | follows |
| 903.10a | 21 combat damage from one commander: loss | `gx-core::control::sba` reads `CMD_DAMAGE` (704.6c) | `check` | follows |
| 903.11 | No cards from outside the game except by named rules | `gx-prog::format` outside-game pool empty | `table` | partial: wishes reach a sideboard |
| 903.11a | A card brought in must match name and identity rules | `gx-core::control::choose` filter on identity and name | `check` | not-impl: no check |
| 903.12 | Brawl option title | none | `definition` | none |
| 903.12a | Brawl uses Commander rules with changes | `gx-prog::format` Brawl row | `table` | not-impl: no Brawl |
| 903.12b | Decks usually from Standard cards | none: card pool legality lists live outside the engine | `out-of-scope` | not-impl |
| 903.12c | Commander may also be a planeswalker | `gx-prog::format` Brawl deck check | `check` | not-impl |
| 903.12d | Exactly 60 cards | `gx-prog::format` Brawl deck check | `check` | not-impl |
| 903.12e | Colourless commander: basics of one type | `gx-prog::format` Brawl deck check | `check` | not-impl |
| 903.12f | Life 25 in two-player, 30 in multiplayer | `gx-prog::format` Brawl row | `table` | not-impl |
| 903.12g | First mulligan free | `gx-prog::format` Brawl row | `table` | not-impl |
| 903.12h | No commander damage loss | `gx-prog::format` Brawl threshold none | `table` | not-impl |
| 903.13-903.13g | Commander Draft | none: no draft in the suite | `out-of-scope` | not-impl: no draft |

## How the reference engines do it

```mermaid
xychart-beta
  title "CR 903: rule ids (of 50) each engine's source names"
  x-axis ["gorge rows", "phase.rs cites", "XMage cites", "Forge cites"]
  y-axis "rule ids" 0 --> 50
  bar [49, 34, 4, 3]
```

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`replacement_cmdzone.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/replacement_cmdzone.go), [`sba.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/sba.go), [`mana.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/mana.go), [`deck.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/deck/deck.go) | follows 24, partial 6, not-impl 18, unknown 1 | Core play rules follow; 903.9b is always applied first among replacements; Brawl and Commander Draft are not offered. |
| Forge | [`Player` commander damage](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/player/Player.java#L679), [loss check](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/player/Player.java#L2046) | 903.10a correct; 903.12h correct | Combat damage from a commander adds to a per-commander map keyed by the real card behind a merged permanent; Brawl, Oathbreaker and Tiny Leaders skip it; the loss test is 21 or more. |
| XMage | [`CommanderInfoWatcher.watch`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/watchers/common/CommanderInfoWatcher.java#L39), [`GameCommanderImpl`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameCommanderImpl.java#L259) | 903.10a correct | One watcher per commander counts combat damage to each player, including from a mutated permanent containing it; a player with more than 20 from one commander loses. |
| phase.rs | [`commander_tax`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/commander.rs#L11), [`commander_lethal_headroom`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/commander.rs#L102) | 903.8 partial; 903.10a correct | Tax is 2 times a cast count keyed by object id; whether the id survives zone changes was not read. Commander damage is per defender and commander, against a threshold the format sets (none for formats without it). |

## Scenarios

| Scenario | Proves |
|---|---|
| Deck of 99 plus commander with one off-identity card: rejected, card named | 903.5a, 903.5c |
| Commander with a double-faced back of another colour: identity is the union | 903.4d |
| Commander cast, killed, returned by its owner, cast again: second cast costs 2 more | 903.8, 903.9a |
| Commander bounced to hand: owner chooses command zone; another replacement on the same move is ordered with it | 903.9b, 616.1 |
| Merged commander dies: every component goes to the command zone if chosen | 903.3c, 903.9c |
| 21 combat damage from one commander over three turns: loss; 21 split over two commanders: no loss | 903.10a |
| Brawl, four seats: life 30, 60-card deck, no commander damage loss | 903.12d, 903.12f, 903.12h |

## Glossary additions

None beyond [multiplayer and Commander](../hld/13-multiplayer.md#glossary-additions).
