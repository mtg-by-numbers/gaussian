# CR 702 (zones group) Keywords That Cast or Activate From Other Zones

Fourteen keywords let a card be used from the graveyard, from exile or from
the hand in a way the default rules forbid. Each compiles to a **zone
permission** (a `cast_cand` row with a zone, timing and cost), a special
action, or an activated ability whose zone is the graveyard, plus the
replacement that exiles the card when it leaves the stack. Token copies use
the copy patch of [copies and faces](../hld/11-copy-faces.md). Design:
[casting and resolving](../hld/05-cast-resolve.md),
[control stack](../hld/04-control-stack.md) (special actions),
[replacement](../hld/07-replacement.md). Terms: [glossary](../glossary.md).

## Mechanism

![Flow for CR 702 from keyword in IR to repl_index: 11 boxes, coloured steps, decisions and stores.](img/702-b-zones-1.svg)

![Flow for CR 702 from Hand to ExileWarped: 6 boxes, coloured steps, decisions and stores.](img/702-b-zones-2.svg)

| Facet | Read | Written |
|---|---|---|
| `ZONE`, `DESIGNATION` (foretold, plotted, warped) and its turn | yes, by `cast_cand` permission rows | special actions, delayed triggers |
| `HISTORY` (discarded this turn), `TALLY` (warped, resolutions by name) | yes | `ZoneMove` cause Discard, `CastCommitted`, `ZoneMove` cause Resolve |
| `LINK` (encoded, escaped) | yes, by cipher's trigger and "escapes with" | at encode and entry |
| `CHARS_COPY` patch | yes, by the token copy | `CREATE_TOKEN` |

Cost per transition: one `cast_cand` row per card in a graveyard or exile
that holds a permission, refreshed only when `ZONE`, `DESIGNATION` or the
turn changes. A stack-exit replacement is one `repl_index` entry. No
allocation.

## Keywords

<details>
<summary>Full numbers: keywords, 14 rows</summary>

| Keyword | Expands to (`gx-compile::keyword`) | Core topic | Forge `Keyword` | XMage class |
|---|---|---|---|---|
| Cipher (702.99) | spell ability tail: exile the card and encode it (a linked-ability record to the creature); a triggered ability of the encoded creature on combat damage to a player: cast a copy | [05 casting](../hld/05-cast-resolve.md), [08 triggers](../hld/08-triggers.md), [11 copies and faces](../hld/11-copy-faces.md) | [`CIPHER`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L38) | none by name |
| Aftermath (702.127) | cast option: zone permission graveyard for the aftermath half only, a ban on the other half from the graveyard, and an exile replacement for the stack exit | [05 casting](../hld/05-cast-resolve.md), [07 replacement](../hld/07-replacement.md), [11 copies and faces](../hld/11-copy-faces.md) | [`AFTERMATH`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L15) | [`AftermathAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/AftermathAbility.java) |
| Embalm (702.128) | activated ability, zone graveyard, cost includes exiling the card; effect: token copy with a copiable-value patch (white, Zombie, no mana cost) | [05 casting](../hld/05-cast-resolve.md), [11 copies and faces](../hld/11-copy-faces.md) | [`EMBALM`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L65) | [`EmbalmAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/EmbalmAbility.java) |
| Eternalize (702.129) | activated ability, zone graveyard, cost includes exiling the card; effect: token copy with a patch (black 4/4 Zombie, no mana cost) | [05 casting](../hld/05-cast-resolve.md), [11 copies and faces](../hld/11-copy-faces.md) | [`ETERNALIZE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L75) | [`EternalizeAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/EternalizeAbility.java) |
| Jump-Start (702.133) | cast option: zone permission graveyard + additional cost discard a card; exile replacement for the stack exit | [05 casting](../hld/05-cast-resolve.md), [07 replacement](../hld/07-replacement.md) | [`JUMP_START`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L115) | [`JumpStartAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/JumpStartAbility.java) |
| Escape (702.138) | cast option: zone permission graveyard with alternative cost `alt=Escape` (exile other graveyard cards); `escaped` kept from the cost plan | [05 casting](../hld/05-cast-resolve.md), [07 replacement](../hld/07-replacement.md) | [`ESCAPE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L73) | [`EscapeAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/EscapeAbility.java) |
| Encore (702.141) | activated ability, zone graveyard, sorcery timing; effect: per opponent a token copy with haste that must attack that opponent, delayed sacrifice | [05 casting](../hld/05-cast-resolve.md), [10 combat](../hld/10-combat.md), [11 copies and faces](../hld/11-copy-faces.md) | [`ENCORE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L68) | [`EncoreAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/EncoreAbility.java) |
| Foretell (702.143) | special action from the hand ({2}, your turn): exile face down, `foretold` designation; cast option: zone permission exile on a later turn for the foretell cost | [04 control stack](../hld/04-control-stack.md), [05 casting](../hld/05-cast-resolve.md) | [`FORETELL`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L91) | [`ForetellAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ForetellAbility.java) |
| Disturb (702.146) | cast option: zone permission graveyard, cast back face up for the disturb cost; exile replacement if it would go to a graveyard | [05 casting](../hld/05-cast-resolve.md), [07 replacement](../hld/07-replacement.md), [11 copies and faces](../hld/11-copy-faces.md) | [`DISTURB`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L58) | [`DisturbAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/DisturbAbility.java) |
| Plot (702.170) | special action from the hand (main phase, empty stack): exile face up, `plotted` designation; cast option: zone permission exile without paying, sorcery timing, a later turn | [04 control stack](../hld/04-control-stack.md), [05 casting](../hld/05-cast-resolve.md) | [`PLOT`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L146) | [`PlotAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/PlotAbility.java) |
| Harmonize (702.180) | cast option: zone permission graveyard, alternative cost `alt=Harmonize`, an optional tap leg that reduces the cost by the tapped creature's power; exile replacement | [05 casting](../hld/05-cast-resolve.md), [07 replacement](../hld/07-replacement.md) | [`HARMONIZE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L99) | [`HarmonizeAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/HarmonizeAbility.java) |
| Warp (702.185) | cast option: alternative cost `alt=Warp` from the hand; delayed trigger exiles it at the next end step and grants a later-turn cast permission from exile | [05 casting](../hld/05-cast-resolve.md), [08 triggers](../hld/08-triggers.md) | [`WARP`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L208) | [`WarpAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/WarpAbility.java) |
| Mayhem (702.187) | cast option: zone permission graveyard if the card was discarded this turn (`HISTORY`), with an alternative cost or none; a play permission when it has no cost | [05 casting](../hld/05-cast-resolve.md) | [`MAYHEM`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L122) | [`MayhemAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/MayhemAbility.java) |
| Paradigm (702.192) | spell ability tail: on the first resolution of its name, exile it; delayed trigger each of your first main phases: cast a copy without paying | [05 casting](../hld/05-cast-resolve.md), [08 triggers](../hld/08-triggers.md), [11 copies and faces](../hld/11-copy-faces.md) | [`PARADIGM`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L141) | [`ParadigmAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ParadigmAbility.java) |

</details>

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 702.99 | Cipher: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.99a | Cipher: the encode spell ability and the encoded creature's cast-a-copy trigger | `gx-compile::routine` tail ops `EXILE` then `LINK`; trigger template in `gx-core::trigger` | `compile` | follows; gx unbuilt |
| 702.99b-702.99c | Cipher: encoded; stays encoded while card exiled and creature on the battlefield | linked-ability record (`LinkSet`) owner = card, value = creature ObjRef; stale incarnation ends it | `table` | follows; gx unbuilt |
| 702.127 | Aftermath: group title | `gx-core::control::cast::origin::aftermath`; real cards: `gx-front::lower::mech` lowers the mechanic to `Keyword::Aftermath`, `gx-compile::layout::compile_card` sets face 0's `split` byte | `check` | follows; gx follows |
| 702.127a | Aftermath: cast that half only from the graveyard, the other not; exile on leaving the stack | `gx-core::control::cast::origin::aftermath`: the graveyard walk offers the half as cast-as mode 11 (`Program::has_aftermath`, `split_flags`), `faces::options` offers a hand only the first half, `leave_to_slot` names exile for the stack object that carries the mode (any exit) | `check` | follows; gx follows (8 scn) |
| 702.128 | Embalm: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.128a | Embalm: exile from the graveyard, token copy white Zombie without mana cost | `gx-core::control::activate` from the graveyard; `CREATE_TOKEN` copy with patch | `op` | follows; gx follows (1 scn): `scenarios/702/a-real-embalm-card-exiles-itself-and-makes-a-white-zombie-copy.scn` |
| 702.128b | Embalm: embalmed token | `DESIGNATION` bit set by the token's creation routine | `event` | follows; gx unbuilt |
| 702.129 | Eternalize: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx follows (1 scn): `scenarios/702/a-real-eternalized-card-makes-a-black-four-four-zombie-copy.scn` |
| 702.129a | Eternalize: exile from the graveyard, token copy black 4/4 Zombie without mana cost | `gx-core::control::activate` from the graveyard; `CREATE_TOKEN` copy with patch | `op` | follows; gx follows (3 scn): `scenarios/702/a-copy-of-an-eternalized-token-keeps-the-exceptions.scn` |
| 702.133 | Jump-start: group title | `gx-front::lower::mech` lowers printed jump-start to `Casting::JumpStart`; `gx-compile::casting` compiles `flag::JUMP_START`; `gx-core::control::cast::origin::jumpstart` lists the cast and pays the discard (scenario `a-real-jump-start-spell-casts-from-the-graveyard-by-discarding-a-card`, mutant `JumpStartNoDiscard`) | `compile` | follows; gx follows on real cards; granted jump-start unlowered |
| 702.133a | Jump-start: cast from the graveyard discarding a card; exile on leaving the stack | `gx-core::control::cast::origin::jumpstart` (face nibble 2 under `YARD`, cast-as `JUMP_START`); `origin::leave_to_slot` exiles it, countered or resolved (scenario `a-real-jump-start-spell-is-exiled-after-it-resolves-or-is-countered`, mutant `JumpStartSpellNotExiled`) | `check` | follows; gx follows on real cards (2 scn) |
| 702.138 | Escape: group title | `gx-front::lower::mech::kw3` lowers printed escape to `Casting::Escape`; `gx-compile::casting` compiles `flag::ESCAPE` (mana in `pips`, one exile-from-graveyard leg in `alt`); `gx-core::control::cast::origin::escape` lists and pays the cast (scenario `a-real-escape-creature-casts-from-the-graveyard-exiling-other-cards`) | `compile` | follows; gx partial (702.138d, escapes with an ability, is open; the rest follows on real cards) |
| 702.138a | Escape: cast from the graveyard for the escape cost | `gx-core::control::cast::origin::escape` (face nibble 3 under `YARD`, cast-as `escape::CAST_AS`): the cost is its mana and the exile of other graveyard cards, never the card itself, and the spell is not exiled after (scenarios `a-real-escape-creature-casts-from-the-graveyard-exiling-other-cards`, mutants `NoExile`, `PrintedCost`; `a-real-escape-creature-is-not-offered-with-too-few-other-cards`, mutant `CountsItself`) | `check` | follows; gx follows on real cards (2 scn) |
| 702.138b | Escape: escaped spell or permanent | `origin::escape::cast_with` makes `COMMIT` designate the cast, so the stack object's `facts::ALT` carries to the permanent and `Cond::AltCostPaid` reads it (scenario `a-real-escaped-creature-enters-with-counters-and-one-cast-from-hand-does-not`, mutants `NotMarked`, `MarkedFromHand`) | `table` | follows; gx follows on real cards (1 scn) |
| 702.138c | Escape: escapes with counters | `gx-front::lower::enter` lowers the escaped-entering replacement to `Entry::counters` whose amounts are `Num::When(Cond::AltCostPaid, n)` (same scenario; the "or your choice" and "instead" forms stay refused) | `index` | follows; gx follows on real cards for fixed counters |
| 702.138d | Escape: escapes with an ability | `gx-view::ce` layer 6 entry gated on escaped | `view` | follows; gx unbuilt: granting an ability to the escaped permanent is `Change::GrantAbility` in the front, open |
| 702.141 | Encore: group title | `gx-front::lower::mech::kw3::encore` lowers real cards to `Keyword::Encore`; `gx-compile::mech::encore` makes the graveyard ability | `compile` | follows; gx follows (1 scn): `scenarios/702/a-real-encore-card-activated-after-combat-makes-tokens-that-are-sacrificed.scn` |
| 702.141a | Encore: exile from the graveyard, a hasty attacking token copy per opponent, sacrificed at end step | `gx-compile::mech::encore` routine: `CREATE_TOKEN_COPY` for each opponent in one batch, haste and the marked rule part `require::ATTACK_PLAYER` (seat in the record\'s `regs[1]`) for the turn, one delayed `ENCORE_SAC` at the next end step | `op` | follows; gx follows (6 scn): `scenarios/702/a-real-encore-card-activated-after-combat-makes-tokens-that-are-sacrificed.scn` |
| 702.143 | Foretell: group title | `gx-front::lower::mech::kw3::kw4::foretell` lowers real cards to `Keyword::Foretell`; `gx-compile::mech::foretell` records the cost (`Program::foretell_cost`) | `compile` | follows; gx partial: the special action and the later-turn cast follow (702.143a, 702.143b); 702.143c-702.143f open (brief RS-702-143-foretell-followups) |
| 702.143a-702.143b | Foretell: pay {2} during your turn to exile it face down; a special action; cast on a later turn | `gx-core::control::special::foretell` lists the action in the holder's own turn and takes it through a cost-only frame paying {2} (`FORETELL` op, `gx-core::exec::foretell`: face-down exile and the `FORETOLD` mark with the turn); `gx-core::control::cast::origin::foretell` offers the foretold card from exile on a later turn for its foretell cost (cast-as mode 18); scenarios `a-real-foretell-card-is-exiled-face-down-for-two` (mutant `ForetoldFaceUp`), `a-real-foretell-card-is-not-foretold-on-another-seats-turn` (`ForetellAnyTurn`), `a-real-foretold-card-is-cast-on-a-later-turn-for-its-foretell-cost` (`ForetoldCastSameTurn`, `ForetoldPaysManaCost`) | `decision` | follows; gx follows: a real foretell card is exiled face down for {2} during its owner's turn without the stack, and cast from exile on a later turn for its foretell cost |
| 702.143c-702.143d | Foretell: foretelling, foretold cards, a card that becomes foretold by an effect | `DESIGNATION` foretold on the exiled object; owner may look via `gx-view::seat_view` | `event` | follows; gx unbuilt |
| 702.143e | Foretell: foretold cards kept distinguishable | `gx-view::seat_view` hidden-object ids per owner | `view` | follows; gx unbuilt |
| 702.143f | Foretell: revealed when the owner leaves or the game ends | `gx-core::control::game` departure and end reveal | `frame` | follows; gx unbuilt |
| 702.146 | Disturb: group title | `gx-front::lower::mech::kw3::mayhem` lowers it to `Casting::Disturb`; `gx-compile::casting::yard` makes it a graveyard cost record of the front face (`Casting::DISTURB`) | `compile` | follows; gx follows on real cards (13 scn) |
| 702.146a | Disturb: cast transformed from the graveyard for the disturb cost | `gx-core::control::cast::origin::disturb`: the cast names face 1 with cast-as `TRANSFORMED`, so timing, targets, prohibitions and cost modifiers read the back face, and the cost is the record's mana (scenarios `a-real-disturb-creature-is-cast-transformed-and-exiled-when-it-dies`; `a-real-disturb-aura-needs-a-creature-to-target`, mutant `DisturbTestsFrontFace`) | `check` | follows; gx follows on real cards |
| 702.146b | Disturb: enters back face up | `gx-core::control::resolve::finish` enters the spell's face with `TRANSFORMED` (scenarios `a-real-disturb-aura-attaches-and-is-exiled-with-its-host-gone`, `a-real-copy-of-a-disturb-spell-becomes-a-token-with-its-back-face-up`) | `event` | follows; gx follows on real cards |
| 702.170 | Plot: group title | `gx-front::lower::mech::kw3::kw4` lowers real cards to `Keyword::Plot`; `gx-compile::mech::plot` records the cost (`Program::plot_cost`); scenario `a-real-plot-card-is-exiled-face-up-for-its-plot-cost` (mutant `PlotNotExiled`) | `compile` | follows; gx partial (open: 702.170c, 702.170e, 702.170f; brief RS-702-170-plot-followups); the title's own part follows: the special action and the later-turn free cast (702.170a, 702.170b, 702.170d) |
| 702.170a-702.170b | Plot: exile from the hand at sorcery timing for the plot cost; a special action | `gx-core::control::special::plot` lists the action in the holder's own main phase with the stack empty and takes it through a cost-only frame paying the plot cost (`PLOT` op, `gx-core::exec::foretell`: face-up exile and the `PLOTTED` mark with the turn); scenarios `a-real-plot-card-is-exiled-face-up-for-its-plot-cost` (mutants `PlotNotExiled`, `PlotCostUnpaid`), `a-real-plot-card-waits-for-its-owners-main-phase-and-an-empty-stack` (`PlotAnyTime`) | `decision` | follows; gx follows: a real plot card is exiled face up for its plot cost in its owner's main phase with the stack empty, without the stack |
| 702.170c | Plot: a card can become plotted by an effect | `DESIGNATION` plotted set by an op | `event` | follows; gx unbuilt |
| 702.170d | Plot: cast without paying, main phase, empty stack, a later turn | `gx-core::control::cast::origin::plot` offers the plotted card from exile in its owner's main phase with the stack empty on a later turn, cast as mode 19 with the frame's `FREE` flag (no mana cost, X 0, additional costs kept); scenario `a-real-plotted-card-is-cast-free-on-a-later-turn` (mutants `PlottedCastSameTurn`, `PlottedPaysManaCost`) | `check` | follows; gx follows: a real plotted card is cast from exile without paying its mana cost on a later turn; the main-phase test that overrides a card's own timing is built but unproven (no plotted card with flash or an instant lowers) |
| 702.170e | Plot: plotting a card means the special action | `gx-state::event` `Act` (plotted) for `trig_index` | `event` | follows; gx unbuilt |
| 702.170f | Plot: plot from another zone exiles from that zone | special action source zone parameter | `compile` | follows; gx unbuilt |
| 702.180 | Harmonize: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.180a | Harmonize: cast from the graveyard; tap a creature to reduce by its power; exile on leaving the stack | `gx-view::cast_cand` zone permission + alternative cost; `gx-core::replace` stack-exit replacement (exile) | `check` | follows; gx unbuilt: the tap that cuts the cost by a creature's power needs the pick and its power held across the cast frame's stages (a stored field), so it waits |
| 702.180b | Harmonize: tap chosen at 601.2b, tapped at payment | `gx-core::cost` payment order | `op` | follows; gx unbuilt |
| 702.185 | Warp: group title | `gx-front::lower::mech::kw2::dash` lowers real cards to `Casting::AlternativeCost` and `Casting::WarpRider`; `gx-compile::casting` records `rider::WARP` (`Program::alt_rider`) | `compile` | follows; gx partial: 702.185a-b follow; 702.185c open |
| 702.185a | Warp: cast from the hand for the warp cost; exiled at the next end step; castable later from exile | `gx-core::control::cast::origin::alt_cast` restricts `rider::WARP` to the hand; `origin::rider` schedules `WARP_EXILE` without haste; `trigger::inherent` exiles and marks `WARPED`; `origin::exile_permit` offers the card at its mana cost on a later turn; scenarios `a-real-warped-creature-is-exiled-at-the-end-step-and-castable-next-turn` (mutants `WarpRiderDropped`, `WarpedCastSameTurn`, `WarpCostFromExile`), `a-real-warp-creature-cast-for-its-mana-cost-stays` (`AltRiderIgnoresPayment`) | `decision` | follows; gx follows: a real warp creature is cast from hand for its warp cost, exiled at the next end step without haste, and cast from exile for its mana cost on a later turn |
| 702.185b | Warp: warped cards in exile | `marks::link::WARPED` staged on the exiled object by `WARP_EXILE` | `event` | follows; gx follows: the delayed trigger marks the exiled card with its owner and turn until it leaves exile |
| 702.185c | Warp: a spell was warped this turn | `TALLY` warp casts this turn | `event` | follows; gx unbuilt |
| 702.187 | Mayhem: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.187a-702.187b | Mayhem: cast from the graveyard if discarded this turn, for the mayhem cost | `gx-view::cast_cand` zone permission reads `HISTORY` discarded-this-turn | `check` | follows; gx unbuilt |
| 702.187c | Mayhem without a cost: play it from the graveyard | `gx-view::cast_cand` zone permission also lists the land play | `check` | follows; gx unbuilt |
| 702.192 | Paradigm: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.192a | Paradigm: first resolution of its name exiles it; each first main phase cast a copy | `gx-compile::routine` tail; `TALLY` resolutions by name; `gx-core::trigger` delayed trigger | `op` | follows; gx unbuilt |

## How the reference engines do it

![Zones group: keywords (of 14) each engine names: gorge all ids follow 14, Forge Keyword 14, XMage class 13, phase.rs Keyword 14.](img/702-b-zones-3.svg)

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`foretellCastAvailable`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/altcast.go), [`graveyardCastsOver`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/legal_walk_alt.go), [`plotZoneAllowed`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/plotzone.go) | follows 50 of 50 ids | Coverage rows follow for every id; foretell checks your turn and only the foreteller may look (cr-g62, cr-g64). |
| Forge | [foretold cast](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameActionUtil.java#L207), [foretell special action](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/CardFactoryUtil.java#L2961) | foretell correct | The foretell action is a static ability with a {2} cost allowed only on the activator's turn; the foretold cast is a copied spell ability limited to exile and skipped while the card entered exile this turn, which is "a later turn" (702.143a). |
| XMage | [`ForetellAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ForetellAbility.java#L36), [later-turn test](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ForetellAbility.java#L438) | foretell correct | A `SpecialAction` exiles the card and stores the turn number in game state values keyed by card id; the foretell cast refuses when the stored turn equals the current turn. |
| phase.rs | [`handle_foretell`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/casting.rs#L2383) | foretell special action correct; cast not established | The special action refuses unless the player is the active player and moves the card through the replacement-aware zone path; the later-turn cast check was not found in the read. |

What gaussian takes: Forge and XMage both record the turn of the move and
compare it at cast time; gaussian stores that turn with the designation, so
the `cast_cand` row is a pure function of the store. What it avoids: XMage's
string-keyed game state values for the turn.

## Scenarios

<details>
<summary>Full numbers: scenarios, 9 rows</summary>

| Scenario | Proves |
|---|---|
| Foretell then try to cast the same turn: not offered; next turn: offered for the foretell cost | 702.143a |
| Foretold card's owner leaves a four-player game: the card is revealed | 702.143f |
| Plotted card: castable free on a later turn only at sorcery timing | 702.170d |
| Escape creature with "escapes with two +1/+1 counters" cast normally: no counters | 702.138b-c |
| Jump-start spell countered: exiled, not put into the graveyard | 702.133a |
| Encoded creature changes control: the card stays encoded; the creature leaves: the link breaks | 702.99c |
| Warp creature exiled at end step, then cast from exile next turn | 702.185a-b |
| Mayhem card discarded last turn: not castable from the graveyard | 702.187b |
| Embalm token is white, a Zombie, has no mana cost | 702.128a |

</details>
