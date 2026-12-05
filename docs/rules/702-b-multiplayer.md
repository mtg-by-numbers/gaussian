# CR 702 (multiplayer group) Deck Construction and Multiplayer Keywords

Three keywords act before the game or from outside it. Partner and its
variants and companion are deck rules: they compile to data the deck check
reads, plus, for companion, a pregame reveal and one special action. Hidden
agenda is a conspiracy and is `deferred` with the rest of Conspiracy
([904-905](904-905-archenemy-conspiracy.md)); it lands through [15](../hld/15-everything-in.md). The two commanders a partner
pair produces are the "two commander indexes" of
[multiplayer](../hld/13-multiplayer.md). Keywords whose effect depends on
the number of opponents (myriad, melee, undaunted, surge, assist) live in
their groups: [triggers](702-b-triggers.md), [costs](702-b-costs.md).
Terms: [glossary](../glossary.md).

## Mechanism

```mermaid
flowchart TB
  subgraph pre[Before the game]
    DL[deck list + sideboard] --> FC{"gx-prog::format<br/>pairing kinds match?<br/>identity union subset?"}
    DL --> CP{"companion condition<br/>filter over starting deck"}
  end
  FC -->|yes| CZ["control::game setup:<br/>two commander indexes"]
  CP -->|holds| OG[("outside-the-game slot<br/>revealed companion")]
  OG --> SA["special action at Priority:<br/>pay 3, sorcery timing"]
  SA --> HAND["hand: now a game object"]
```

| Facet | Read | Written |
|---|---|---|
| card definitions (pairing kind, colour identity, companion filter) | yes, before the game | no |
| seat commander indexes, `CAST_TALLY` | yes ([903](903-commander.md)) | at setup |
| outside-the-game slot, `ZONE` | yes, by the special action's `cast_cand` row | the special action |

Cost per transition: the deck check runs once, before the first transition.
The companion action is one `cast_cand` row per seat. No allocation in
core; the deck check runs in `gx-prog`, outside the core crates.

## Keywords

| Keyword | Expands to (`gx-compile::keyword`) | Core topic | Forge `Keyword` | XMage class |
|---|---|---|---|---|
| Hidden Agenda (702.106) | deferred: a face-down conspiracy in the command zone with a secretly chosen name, as [904-905](904-905-archenemy-conspiracy.md) plans | [13 multiplayer](../hld/13-multiplayer.md) | [`HIDDEN_AGENDA`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L104) | none by name |
| Partner (702.124) | deck rule only: a pairing kind on the card definition (`partner`, `partner-text`, `partner-with name`, `background`, `doctor's companion`) read by the deck check; `partner with` also compiles an entry trigger (search for the named card) | [13 multiplayer](../hld/13-multiplayer.md) | [`PARTNER`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L142) | [`PartnerAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/PartnerAbility.java) |
| Companion (702.139) | deck rule: the companion condition as a filter over the starting deck; a pregame reveal; a special action ({3}, sorcery timing) that puts it from outside the game into the hand | [13 multiplayer](../hld/13-multiplayer.md), [04 control stack](../hld/04-control-stack.md) | [`COMPANION`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L39) | [`CompanionAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/CompanionAbility.java) |

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 702.106 | Hidden agenda: group title | `gx-compile::keyword` keyword row ([904-905](904-905-archenemy-conspiracy.md), [15](../hld/15-everything-in.md)) | `deferred` | not-impl: conspiracy hidden-agenda keyword absent; gx unbuilt |
| 702.106a-702.106f | Hidden agenda and double agenda: face-down conspiracy, a secretly chosen name, the reveal special action, linked abilities, reveal on leaving | `gx-compile::keyword` face-down command-zone conspiracy, a hidden named-card choice, a reveal special action in `gx-core::legal` ([15](../hld/15-everything-in.md)) | `deferred` | not-impl: secret name note and command-zone face-up action absent; gx unbuilt |
| 702.124 | Partner: group title | `gx-compile::keyword` keyword row | `compile` | none; gx n/a: group title |
| 702.124a | Partner abilities modify Commander deck construction before the game | `gx-prog::format` deck check ([903](903-commander.md)) pairs the compiled pairings: `gx-front::lower::cmdr::deck_rule` lowers a real card's partner ability to `gx-ir::keyword::Keyword::{Partner, PartnerText, ChooseBackground, DoctorsCompanion}` and `gx-compile::layout::identity::deck_facts` writes it into `DeckFacts::pairings`; scenario `two-real-partner-commanders-make-a-legal-hundred-card-deck`, mutant `PartnerDropped` (`cr_compile_kw2b`) | `check` | follows; gx follows (two-real-partner-commanders-make-a-legal-hundred-card-deck) |
| 702.124b | Partner: 100 cards including both commanders; both start in the command zone | `gx-prog::format` deck check counts both commanders in the 100; `gx-core::control::game` setup; scenario `two-real-partner-commanders-make-a-legal-hundred-card-deck` (101 refused), mutant `DeckSizeIgnored` | `check` | follows; gx follows (two-real-partner-commanders-make-a-legal-hundred-card-deck) |
| 702.124c | Partner: colour identity is the union of both | `gx-prog::format` deck check: `commanders` joins the two commanders' compiled identities (`gx-compile::layout::identity::deck_facts`); scenario `two-real-partner-commanders-make-a-legal-hundred-card-deck` (two real partners, one white and one red, lead a deck of Plains and Mountains), scoped mutant `PartnerIdentityFirstOnly` (`cr_8_903`) | `check` | follows; gx follows (two-real-partner-commanders-make-a-legal-hundred-card-deck) |
| 702.124d-702.124e | Partner: the two commanders work independently; "your commander" means either | two commander indexes per seat ([13](../hld/13-multiplayer.md)); tax and damage per index | `table` | follows; gx unbuilt |
| 702.124f | Partner: different partner abilities don't combine | `gx-prog::format` deck check pairing kind match over the compiled pairings (`gx-front::lower::cmdr::deck_rule` lowers a real card's partner ability to `gx-ir::keyword::Keyword::{Partner, PartnerText, ChooseBackground, DoctorsCompanion}` and `gx-compile::layout::identity::deck_facts` writes it into `DeckFacts::pairings`); scenario `only-the-same-partner-text-pairs-two-real-commanders`, mutant `PartnerTextAsPartner` (`cr_compile_kw2b`) | `check` | follows; gx follows (only-the-same-partner-text-pairs-two-real-commanders) |
| 702.124g | Partner: a card with several partner abilities uses one | `gx-prog::format` deck check tries each of the card's two pairings; `gx-compile::layout::identity::deck_facts` keeps the first two | `check` | follows; gx unproven: no real card with two partner abilities compiles |
| 702.124h | Partner: both commanders have partner | `gx-prog::format` deck check pairing kinds over the compiled pairings: `gx-front::lower::cmdr::deck_rule` lowers a real card's partner ability to `gx-ir::keyword::Keyword::{Partner, PartnerText, ChooseBackground, DoctorsCompanion}` and `gx-compile::layout::identity::deck_facts` writes it into `DeckFacts::pairings`, here as `Pairing::Partner`; scenario `two-real-partner-commanders-make-a-legal-hundred-card-deck`, mutant `PartnerDropped` (`cr_compile_kw2b`) | `check` | follows; gx follows (two-real-partner-commanders-make-a-legal-hundred-card-deck) |
| 702.124i | Partner with text: both have the same "partner—[text]" | `gx-prog::format` deck check pairing kinds over the compiled pairings: `gx-front::lower::cmdr::deck_rule` lowers a real card's partner ability to `gx-ir::keyword::Keyword::{Partner, PartnerText, ChooseBackground, DoctorsCompanion}` and `gx-compile::layout::identity::deck_facts` writes it into `DeckFacts::pairings`, here as `Pairing::PartnerText` with the text's id (`gx-ir::keyword::partner_text`); scenario `only-the-same-partner-text-pairs-two-real-commanders`, mutant `PartnerTextAsPartner` (`cr_compile_kw2b`) | `check` | follows; gx follows (only-the-same-partner-text-pairs-two-real-commanders) |
| 702.124j | Partner with a name (and its search trigger) | `gx-prog::format` deck check pairing kind `PartnerWith`; `gx-front::lower::cmdr::deck_rule` refuses it by name (`PartnerKind::With`) | `check` | follows; gx unbuilt: its entry search trigger ("a card named [name]") needs a card-name filter atom, which `gx-ir::filter::Filter` does not have (the filter design's "name" atom), and the deck check's pairing needs the partner's name id from the deck's name table; held as brief RS-702-124j |
| 702.124k | Choose a Background: pair with a legendary Background enchantment | `gx-prog::format` deck check pairing kinds over the compiled pairings: `gx-front::lower::cmdr::deck_rule` lowers a real card's partner ability to `gx-ir::keyword::Keyword::{Partner, PartnerText, ChooseBackground, DoctorsCompanion}` and `gx-compile::layout::identity::deck_facts` writes it into `DeckFacts::pairings`, here as `Pairing::ChooseBackground`, and the `Background` kind of a legendary Background enchantment card; `gx-prog::format` deck check pairing kind `background`; scenario `a-real-choose-a-background-commander-pairs-only-with-a-background`, mutant `BackgroundKindDropped` (`cr_compile_kw2b`) | `check` | not-impl: Choose a Background commander pairing absent; gx follows (a-real-choose-a-background-commander-pairs-only-with-a-background) |
| 702.124m | Doctor's companion: pair with a legendary Time Lord Doctor creature | `gx-prog::format` deck check pairing kinds over the compiled pairings: `gx-front::lower::cmdr::deck_rule` lowers a real card's partner ability to `gx-ir::keyword::Keyword::{Partner, PartnerText, ChooseBackground, DoctorsCompanion}` and `gx-compile::layout::identity::deck_facts` writes it into `DeckFacts::pairings`, here as `Pairing::DoctorsCompanion`, and the Time Lord Doctor kind of a creature whose creature types are Time Lord and Doctor alone; `gx-prog::format` deck check pairing kind `doctor` | `check` | partial: Accepts any Doctor; gx unproven: no real Time Lord Doctor card compiles yet |
| 702.124n | Partner: naming one partner ability means only it | `gx-compile::keyword` pairing kind ids | `compile` | follows; gx unbuilt |
| 702.139 | Companion: group title | `gx-compile::keyword` keyword row | `compile` | none; gx n/a: group title |
| 702.139a | Companion: reveal from outside the game if the condition holds; {3} special action into the hand | `gx-prog::format` deck check condition filter; `gx-core::control::game` pregame reveal; `gx-core::legal` special action (116.2g) | `check` | partial: registered as understood: the keyword is inert in the deck, but there is no pregame; gx unproven |
| 702.139b | Companion: the starting deck is the deck after sideboarding; in Commander it includes the commander | `gx-prog::format` deck check input = main deck + command zone cards | `check` | not-impl: no outside-the-game zone or companion special action; gx unproven |
| 702.139c-702.139d | Companion: once in the hand it stays in the game; it may enter Commander games this way | `gx-state::zone` `ZoneMove` from the seat's outside-the-game slot (`gx-state::store`) into the hand makes a game object | `event` | not-impl: no outside-the-game zone or companion special action; gx unbuilt |

## How the reference engines do it

```mermaid
xychart-beta
  title "Multiplayer group: keywords (of 3) each engine names"
  x-axis ["gorge all ids follow", "Forge Keyword", "XMage class", "phase.rs Keyword"]
  y-axis "keywords" 0 --> 3
  bar [0, 3, 2, 2]
```

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`IsPartnerPair`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/deck/partner.go), [`partnerPairOK`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/commander_config.go) | partner partial; companion and hidden agenda absent | Partner follows except Choose a Background (not implemented, 702.124k) and Doctor's companion, which accepts any Doctor (702.124m). Companion is inert: no reveal from outside the game and no {3} special action (702.139b-d). |
| Forge | [`Player.assignCompanion`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/player/Player.java#L3105), [move to command zone](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/player/Player.java#L3175) | companion partial | The companion is picked from the sideboard by testing each condition against the library, then moved into the command zone with an effect that grants the {3} action. CR 702.139a keeps it outside the game, so the command-zone stand-in is visible to command-zone effects, and the test over the library alone does not include a Commander deck's commander (702.139b). |
| XMage | [`CompanionAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/CompanionAbility.java#L19) | companion special action correct | A `SpecialAction` with a {3} generic cost and sorcery timing; the pregame reveal and condition check were not read. |
| phase.rs | none read | not established | phase.rs names partner and companion in its `Keyword` enum; no code path was read. |

What gaussian takes: XMage's special-action shape for companion; what it
avoids: Forge's command-zone stand-in. gaussian holds the companion in an
outside-the-game slot that no in-game filter can see.

## Scenarios

<details>
<summary>Full numbers: scenarios, 7 rows</summary>

| Scenario | Proves |
|---|---|
| Two partner commanders: colour identity is the union; each has its own tax | 702.124c-d |
| "Partner with" pair: the entry trigger may search for the named partner | 702.124j |
| Partner card and a Background-pairing card: deck rejected | 702.124f |
| Choose a Background commander with a legendary Background: deck accepted | 702.124k |
| Doctor's companion with a non-Time-Lord Doctor: deck rejected | 702.124m |
| Companion in Commander whose condition fails only because of the commander: not revealed | 702.139b |
| Companion put into the hand for {3} at sorcery timing, then discarded: it is in the graveyard, a game object | 702.139a, 702.139c |

</details>
