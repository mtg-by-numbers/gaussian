//! `gx-scenario::run::engine::mutant::cr_compile_d`: lane D's wrong compiles,
//! the wrong engines that break the producer itself (docs/hld/16-scenarios.md,
//! "Oracle faces"). A variant is a one-line wrong branch in `gx-front` or
//! `gx-compile` behind `toggle::on("name")`, turned on while the scenario's
//! `oracle` card table is built ([`toggle`] names it). To add one: add the
//! variant to `group!`, a `toggle` arm, a `SCOPED` row (CR ids, the scenario
//! stems that must fail on it) and a `HOMES` row, and the toggle call site.

group! {
    CrCompileD;
    /// "Tap X untapped ..." counts none of the permanents the controller
    /// chose to tap, so the X the rest of the text reads is always 0 (wrong,
    /// CR 107.3f).
    ChosenXNotCounted,
    /// An alternative cost loses its parts: casting for it costs nothing
    /// (wrong, CR 113.6d).
    AlternativeCostPartsDropped,
    /// "Prevent all damage that would be dealt to this by creatures" loses
    /// its source clause: damage from every source is prevented (wrong,
    /// CR 609.7c).
    PreventionSourceClauseDropped,
    /// A negative loyalty cost adds that many loyalty counters instead of
    /// removing them (wrong, CR 606.4).
    LoyaltyMinusAdds,
    /// A planeswalker enters with one loyalty counter, whatever its printed
    /// loyalty (wrong, CR 306.5b).
    PrintedLoyaltyIsOne,
    /// "[This card] can be your commander" is read as no ability: the deck
    /// check refuses a planeswalker commander that has it (wrong, CR 903.3a).
    CanBeCommanderDropped,
    /// Every creature card is legendary to the deck check, so any may lead a deck (wrong, CR 903.3).
    EveryCreatureLeads,
    /// A real card's own "any number" or "up to N" copies text is read as no
    /// ability: the deck check holds it to the row's limit (wrong, CR 113.6n).
    DeckCopiesDropped,
    /// "After this phase, there is an additional combat phase" compiles to
    /// nothing: the turn goes on to its main phase (wrong, CR 500.8).
    AdditionalCombatDropped,
    /// "There is an additional combat phase" is read as "you get" one: in
    /// another player's turn it adds nothing (wrong, CR 500.8, 500.10a).
    AdditionalCombatOnYourTurnOnly,
    /// "A fights B" compiles as A fighting itself: B is dealt no damage and
    /// A is dealt twice its power (wrong, CR 701.14a).
    FightFirstFightsItself,
    /// A real card's "sacrifice this" leaves the source on the battlefield
    /// (wrong, CR 701.21a).
    SacrificeThisSkipped,
    /// "Enchanted creature" read as the ability resolves names the Aura or
    /// Equipment itself, not the object it is or was attached to (wrong, CR
    /// 608.2h, 303.4).
    AttachedLkiNamesSource,
    /// "Attach this Equipment to target creature" (or "to that creature")
    /// attaches it to its own source, so nothing is attached (wrong, CR
    /// 701.3a).
    AttachInstrToSource,
    /// Doubling the counters of a kind on an object adds one counter, not as
    /// many as it has (wrong, CR 701.10e).
    CountersDoubledByOne,
    /// "The number of +1/+1 counters on that creature" counts its -1/-1
    /// counters instead (wrong, CR 122.1).
    CountersOnReadsOtherKind,
    /// "If that creature has a counter on it" finds none on the creature of the event once it left or phased out
    /// (wrong, CR 608.2h).
    GoneMemberHasNoCounters,
    /// "If it has an odd number of counters on it" answers no once the source has left (wrong,
    /// CR 608.2h).
    GoneSourceParityReadsNo,
    /// "If it was dealt damage this turn" of an exiled target is tested after
    /// the move, where its history is gone (wrong, CR 608.2h, 400.7).
    HistoryTestAfterMove,
    /// "Take the initiative" designates the monarch instead: the holder of the
    /// initiative stays as it was (wrong, CR 727.1, 727.3).
    TakeInitiativeMakesMonarch,
    /// "Remove a counter" puts the counter on instead (wrong, CR 122.1).
    RemoveCountersAdds,
    /// "If this (a creature an opponent controls) would die, exile it
    /// instead" applies to every permanent that dies (wrong, CR 614.1a).
    DiesInsteadAnyObject,
    /// A permanent that goes to its owner's hand instead of dying is exiled (wrong, CR 614.1a).
    DiesToHandExiled,
    /// Tokens created under any player's control are multiplied for one player only (wrong, CR 614.1a).
    AnyTokensTimesIsYours,
    /// A token creation's rider is left out of the compiled routine: the
    /// creation repeats once and adds no token (wrong, CR 614.1a, 111.1).
    InsteadTokenRiderOmitted,
    /// "You gain twice that much life instead" gains that much plus two
    /// (wrong, CR 614.1a, 119.3).
    GainLifeTimesAdds,
    /// A real card's "draw a card, then act on it" omits `DRAWN`, so the
    /// follow-up action never sees the drawn card (wrong, CR 121.6c, 614.11b).
    DrawnOpOmitted,
    /// "Put a creature card from your hand onto the battlefield tapped and
    /// attacking" only puts it: it enters tapped and never attacks (wrong,
    /// CR 508.4).
    PutAttackingNotAttacking,
    /// It attacks only what the source of the trigger attacked, so nobody once that player has left
    /// (wrong, CR 508.4).
    PutAttackingOnlyAtTheSources,
    /// A face with dethrone compiles without its trigger, so the creature
    /// never grows (wrong, CR 702.105a).
    DethroneNotCompiled,
    /// The loop that finds "the greatest power among" takes the register of
    /// its own result for the object it visits, so the result is an object
    /// number and the choice offers no creature (wrong, CR 701.21a, 608.2h).
    FoldResultRegisterReused,
    /// The different values among the lands one player controls are counted among every player's
    /// (wrong, CR 305.6, 608.2h).
    DistinctSetIgnoresWhose,
    /// "Up to two target creatures can't block this turn" puts its effect on
    /// the spell's source, not on the creatures it was cast at, so they may
    /// still block (wrong, CR 611.2c, 509.1b).
    TargetsEffectOnSource,
    /// "If you attacked with creatures with total power N or greater this
    /// combat" sums every creature the controller controls instead of only
    /// attacking creatures (wrong, CR 603.4, 508.1).
    PackTacticsCountsEveryCreature,
    /// "If you attacked with creatures with total power N or greater this
    /// combat" drops the event-time wrapper and re-checks current attacking
    /// power at resolution (wrong, CR 603.4, 508.4).
    PackTacticsRecheckedOnResolution,
    /// Non-mana alternative-cost parts (sacrifice, discard, life, move) are
    /// dropped during lowering so the spell casts without paying the non-mana
    /// leg (wrong, CR 118.9, 601.2h).
    AlternativeCostNonManaDropped,
    /// `modal::shift` skips externally-tagged `DamageRecipients::Target` /
    /// `Targets` slots, leaving a later mode's prevention shield targeting
    /// slot 0 instead of its own target slot (wrong, CR 601.2c, 615.7, 700.2a).
    ModalShiftSkipsExternalTarget,
    /// A modal spell's "X target" word keeps the places the other modes' targets
    /// leave, so X past them is never offered (wrong, CR 601.2c, 107.3a).
    ModalXWordKeepsPlaces,
    /// The "any number of untapped creatures you control" choice is lowered
    /// with no controller, so it offers every seat's creatures (wrong,
    /// CR 608.2d, 109.5).
    TapChoiceDropsController,
    /// "Becomes a <creature type>" is lowered as an add, as the card data read
    /// it to g0.22.0, so the target keeps its creature types (wrong, CR 205.1a,
    /// 613.1d).
    BecomesTypeKeepsOthers,
    /// Two readings the card data had to g0.22.0 are lowered: "permanent card"
    /// is any card, "that card" a cost moved is the source (wrong, CR 603.2c,
    /// 110.4a, 608.2k).
    CardMisreadKept,
    /// Every written amount, power and toughness is lowered one too high (wrong, CR 608.2c);
    /// only the proof templates kill it, for they read the text without the front end.
    AmountsReadOneHigher,
    /// "Your opponents" is lowered as every player (wrong, CR 102.3); only the proof templates
    /// kill it.
    OpponentsReadAsEveryone,
    /// Every written number of objects or times is lowered one too high (wrong, CR 608.2c); only
    /// the proof templates kill it.
    CountsReadOneHigher,
    /// A card is lowered without its keywords (wrong, CR 702.1); only the proof templates kill it
    /// for every card.
    KeywordsUnread,
    /// "Get N energy" puts one counter whatever the amount (wrong, CR 107.14).
    EnergyGainIsOne,
    /// The `{E}` cost leg names no energy, so the ability costs nothing of it
    /// (wrong, CR 107.14, 118.3).
    EnergyCostPaysNothing,
    /// A later instruction reads a payment of any amount as 1 when anything
    /// was paid, not as the number paid (wrong, CR 107.14).
    PayAnyPerformedIsFlag,
    /// A payment of one or more energy compiles as one of any amount, so 0 is
    /// offered as an amount (wrong, CR 107.14).
    EnergySomeIsAny,
    /// A delayed trigger over a moved set holds nothing, so the exiled object
    /// never returns at the next end step (wrong, CR 603.7c).
    HeldMovedEmpty,
    /// A delayed trigger over a searched-and-put permanent holds nothing, so
    /// it is never exiled at the next end step (wrong, CR 603.7c, 400.7).
    HeldSearchPutEmpty,
    /// A zone exile with a next-end-step return drops its delayed trigger, so
    /// the exiled creatures never return (wrong, CR 603.7c, 610.3).
    ZoneReturnNextEndDropped,
    /// "Two mana of different colours" adds the first colour picked for every
    /// unit, so a colour repeats (wrong, CR 106.1).
    DifferentColoursMayRepeat,
    /// A token made tapped keeps "enters tapped" on its face, so a copy of
    /// it enters tapped (wrong, CR 707.2, 110.5).
    TokenTappedOnFace,
}

/// No wrong compile is rule-wide: each is claim-scoped to the scenarios that
/// read the card text it breaks.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ChosenXNotCounted,
        &["107.3f"],
        &["x-in-resolving-text-is-chosen-as-it-resolves"],
    ),
    (
        M::AlternativeCostPartsDropped,
        &["113.6d"],
        &["an-alternative-cost-works-as-the-spell-is-cast"],
    ),
    (
        M::PreventionSourceClauseDropped,
        &["609.7c"],
        &["a-real-creature-keyed-prevention-reads-sources-in-any-zone"],
    ),
    (
        M::LoyaltyMinusAdds,
        &["606.4"],
        &["a-real-planeswalker-pays-plus-and-minus-loyalty-costs"],
    ),
    (
        M::PrintedLoyaltyIsOne,
        &["306.5b"],
        &["a-real-planeswalker-enters-with-its-printed-loyalty"],
    ),
    (
        M::CanBeCommanderDropped,
        &["903.3a"],
        &["a-real-planeswalker-that-can-be-your-commander-leads-a-deck"],
    ),
    (
        M::EveryCreatureLeads,
        &["903.3"],
        &["a-real-creature-that-is-not-legendary-cannot-lead-a-commander-deck"],
    ),
    (
        M::DeckCopiesDropped,
        &["113.6n"],
        &["a-real-card-sets-its-own-copy-limit-for-the-deck"],
    ),
    (
        M::AdditionalCombatDropped,
        &["500.8"],
        &["a-real-attack-trigger-adds-a-combat-phase-after-this-one"],
    ),
    (
        M::AdditionalCombatOnYourTurnOnly,
        &["500.8"],
        &["a-real-ability-adds-a-combat-phase-to-an-opponents-turn"],
    ),
    (
        M::FightFirstFightsItself,
        &["701.14a"],
        &["a-real-fight-each-deals-damage-equal-to-its-power"],
    ),
    (
        M::SacrificeThisSkipped,
        &["701.21a"],
        &[
            "a-real-card-sacrifices-itself-at-the-end-step",
            "a-real-lands-last-counter-pays-and-the-land-is-sacrificed",
            "a-real-land-of-any-colour-is-sacrificed-with-its-last-counter",
        ],
    ),
    (
        M::TokenTappedOnFace,
        &["110.5b"],
        &["a-real-copy-of-a-token-made-tapped-enters-untapped"],
    ),
    (
        M::AttachedLkiNamesSource,
        &["608.2h"],
        &["an-aura-sacrificed-to-its-own-ability-pumps-the-creature-it-was-on"],
    ),
    (
        M::AttachInstrToSource,
        &["701.3"],
        &[
            "a-real-equipment-attaches-itself-to-a-target-as-it-enters",
            "a-real-equipment-attaches-to-the-creature-that-entered",
        ],
    ),
    (
        M::CountersDoubledByOne,
        &["601.2c"],
        &[
            "a-real-spell-doubles-the-counters-on-its-target",
            "a-real-spell-reads-the-counters-on-its-target",
        ],
    ),
    (
        M::CountersOnReadsOtherKind,
        &["601.2c"],
        &["a-real-spell-reads-the-counters-on-its-target"],
    ),
    (
        M::GoneMemberHasNoCounters,
        &["608.2h"],
        &[
            "a-real-creature-that-died-is-known-with-the-counter-it-had-when-it-dealt-damage",
            "a-real-creature-that-phased-out-is-known-with-the-counter-it-had-when-it-dealt-damage",
        ],
    ),
    (
        M::GoneSourceParityReadsNo,
        &["608.2h"],
        &[
            "a-departed-god-with-one-counter-still-draws-two-07e15387",
            "a-departed-god-counts-both-kinds-together-07e15387",
        ],
    ),
    (
        M::HistoryTestAfterMove,
        &["608.2h"],
        &["an-exiled-target-was-dealt-damage-this-turn-by-last-known-information"],
    ),
    (
        M::RemoveCountersAdds,
        &["601.2c"],
        &["a-real-ability-removes-a-counter-from-its-target"],
    ),
    (
        M::AnyTokensTimesIsYours,
        &["614.1a"],
        &["a-real-enchantment-doubles-the-tokens-and-counters-of-every-player"],
    ),
    (
        M::InsteadTokenRiderOmitted,
        &["614.1a"],
        &["a-real-rider-chosen-before-a-doubler-makes-two-auras-and-two-foods"],
    ),
    (
        M::DiesToHandExiled,
        &["614.6"],
        &["a-real-enchanted-creature-that-would-die-returns-to-its-owners-hand"],
    ),
    (
        M::DiesInsteadAnyObject,
        &["701.8"],
        &[
            "a-real-creature-that-would-die-is-exiled-instead",
            "a-real-opponents-creature-that-would-die-is-exiled-instead",
        ],
    ),
    (
        M::GainLifeTimesAdds,
        &["119.3"],
        &["a-real-enchantment-doubles-only-its-controllers-life-gain"],
    ),
    (
        M::DrawnOpOmitted,
        &["121.6c"],
        &["a-real-card-reveals-its-drawn-card-and-discards-a-nonland"],
    ),
    (
        M::PutAttackingNotAttacking,
        &["508.4"],
        &[
            "a-real-attack-trigger-puts-a-creature-from-hand-onto-the-attack",
            "a-real-attack-trigger-put-creature-may-attack-the-same-player",
        ],
    ),
    (
        M::PutAttackingOnlyAtTheSources,
        &["508.4"],
        &[
            "a-real-creature-put-onto-the-attack-after-the-attacked-player-left-attacks-another",
            "a-real-creature-put-onto-the-attack-attacks-the-one-player-who-is-left",
        ],
    ),
    (
        M::DethroneNotCompiled,
        &["702.105a"],
        &[
            "dethrone-grows-an-attacker-of-the-player-with-the-most-life",
            "a-real-creature-gives-dethrone-beside-the-dethrone-a-creature-has",
        ],
    ),
    (
        M::FoldResultRegisterReused,
        &["701.21a"],
        &["a-promised-gift-returns-a-creature-after-the-greatest-power-sacrifice"],
    ),
    (
        M::DistinctSetIgnoresWhose,
        &["305.6", "608.2h"],
        &[
            "a-real-upkeep-gains-life-for-the-land-types-of-the-player-whose-upkeep-it-is",
            "a-real-sorcery-draws-for-the-land-types-of-its-target-player",
        ],
    ),
    (
        M::TargetsEffectOnSource,
        &["509.1b"],
        &["up-to-two-target-creatures-cant-block-this-turn"],
    ),
    (
        M::PackTacticsCountsEveryCreature,
        &["603.4"],
        &["pack-tactics-reads-only-the-declared-attackers-power"],
    ),
    (
        M::PackTacticsRecheckedOnResolution,
        &["603.4"],
        &["pack-tactics-holds-after-an-attacker-leaves"],
    ),
    (
        M::AlternativeCostNonManaDropped,
        &["118.3", "601.2h"],
        &[
            "a-real-spell-pays-sacrifice-discard-and-exile-alternative-costs",
            "a-real-alternative-cost-bounces-a-land-tapped-for-mana-at-payment",
        ],
    ),
    (
        M::ModalShiftSkipsExternalTarget,
        &["615.7", "601.2c", "700.2c"],
        &["a-real-modal-spell-prevents-the-next-three-damage-to-its-mode-two-target"],
    ),
    (
        M::ModalXWordKeepsPlaces,
        &["601.2c", "107.3a"],
        &[
            "a-real-modal-x-target-word-takes-five-targets-past-its-mode-places",
            "a-real-modal-up-to-x-target-word-takes-six-targets-past-its-mode-places",
        ],
    ),
    (
        M::TapChoiceDropsController,
        &["701.26a", "118.12"],
        &["a-pick-of-creatures-to-tap-lists-your-own"],
    ),
    (
        M::BecomesTypeKeepsOthers,
        &["205.3m"],
        &["becoming-a-creature-type-replaces-the-creature-types"],
    ),
    (
        M::CardMisreadKept,
        &["110.4a", "608.2k"],
        &[
            "a-trigger-on-permanent-cards-ignores-an-instant",
            "a-creature-sacrificed-as-a-cost-returns-at-the-next-end-step",
        ],
    ),
    (
        M::EnergyGainIsOne,
        &["107.14"],
        &[
            "a-real-card-gains-the-energy-it-names",
            "a-doubler-sees-the-energy-a-player-gets",
            "a-real-counterspell-gives-energy-for-the-mana-value-it-countered",
        ],
    ),
    (
        M::EnergyCostPaysNothing,
        &["107.14", "605.3b", "118.12", "118.12a"],
        &[
            "a-real-energy-cost-takes-the-energy-it-names",
            "a-real-land-pays-energy-for-mana-of-any-colour",
            "a-real-optional-energy-payment-takes-what-it-names",
            "a-real-unless-energy-keeps-the-creature-when-paid",
            "a-real-required-energy-payment-that-cannot-be-made-returns-the-creature",
        ],
    ),
    (
        M::TakeInitiativeMakesMonarch,
        &["727.1", "727.3"],
        &["a-real-card-takes-the-initiative-from-its-holder"],
    ),
    (
        M::PayAnyPerformedIsFlag,
        &["107.14"],
        &["a-real-payment-of-any-amount-of-energy-deals-that-much"],
    ),
    (
        M::EnergySomeIsAny,
        &["107.14"],
        &["a-real-payment-of-one-or-more-energy-offers-no-zero"],
    ),
    (
        M::HeldMovedEmpty,
        &["603.7c"],
        &[
            "a-real-gift-blink-returns-with-a-counter-at-the-next-end-step",
            "a-real-creature-put-from-a-shown-hand-is-sacrificed-at-the-end-step",
            "a-real-creature-card-exiled-from-the-library-is-returned-to-hand-at-the-end-step",
            "a-real-creature-card-exiled-with-a-permanent-is-sacrificed-at-the-end-step-and-exiled",
            "a-real-pair-of-creatures-put-attacking-waits-for-two-returns-at-end-of-combat",
            "a-real-coin-flip-exiles-a-permanent-that-returns-at-the-end-step",
            "a-real-pair-of-creatures-from-the-library-waits-for-two-end-step-returns",
            "a-real-pair-of-exiled-creatures-put-back-waits-for-two-end-step-sacrifices",
            "a-real-creature-put-attacking-from-the-top-cards-returns-to-hand-at-end-of-combat",
            "a-real-pair-of-face-down-cards-comes-to-hand-at-your-end-step",
            "a-real-pair-of-target-cards-of-one-graveyard-is-sacrificed-at-the-end-step",
            "a-real-reanimation-of-x-cards-is-undone-at-the-end-step-for-those-still-there",
        ],
    ),
    (
        M::HeldSearchPutEmpty,
        &["603.7c"],
        &["a-real-search-put-exiles-the-found-creature-at-the-next-end-step"],
    ),
    (
        M::ZoneReturnNextEndDropped,
        &["603.7c"],
        &["a-real-zone-exile-returns-all-your-creatures-at-the-next-end-step"],
    ),
    (
        M::DifferentColoursMayRepeat,
        &["605.3b"],
        &["a-real-artifact-adds-two-mana-of-different-colours"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ChosenXNotCounted, "gx-compile::routine::m1z_9"),
    (M::AlternativeCostPartsDropped, "gx-front::lower::casting"),
    (
        M::PreventionSourceClauseDropped,
        "gx-compile::routine::m1p_dmgrepl",
    ),
    (M::LoyaltyMinusAdds, "gx-compile::routine::m1p_loyalty"),
    (
        M::PrintedLoyaltyIsOne,
        "gx-front::lower::lanes::m1p_loyalty",
    ),
    (M::CanBeCommanderDropped, "gx-compile::layout::identity"),
    (M::EveryCreatureLeads, "gx-compile::layout::identity"),
    (M::DeckCopiesDropped, "gx-compile::layout::identity"),
    (
        M::AdditionalCombatDropped,
        "gx-compile::routine::m1p_combat",
    ),
    (
        M::AdditionalCombatOnYourTurnOnly,
        "gx-compile::routine::m1p_combat",
    ),
    (M::FightFirstFightsItself, "gx-compile::routine::m1p_fight"),
    (M::SacrificeThisSkipped, "gx-compile::routine::sacrifice"),
    (M::TokenTappedOnFace, "gx-compile::tokens"),
    (M::AttachedLkiNamesSource, "gx-compile::routine::guards"),
    (M::AttachInstrToSource, "gx-compile::routine::attach"),
    (M::CountersDoubledByOne, "gx-compile::routine::counters_on"),
    (
        M::CountersOnReadsOtherKind,
        "gx-compile::routine::counters_on",
    ),
    (
        M::GoneMemberHasNoCounters,
        "gx-compile::routine::counter_test",
    ),
    (
        M::GoneSourceParityReadsNo,
        "gx-compile::routine::counter_test",
    ),
    (M::HistoryTestAfterMove, "gx-compile::routine::counters_on"),
    (M::RemoveCountersAdds, "gx-compile::routine::counter"),
    (M::DiesInsteadAnyObject, "gx-compile::routine::m1p_zonerepl"),
    (M::DiesToHandExiled, "gx-compile::routine::m1p_zonerepl"),
    (M::AnyTokensTimesIsYours, "gx-compile::replace"),
    // The row of 614.1a names the compiled "instead" routine; this wrong
    // compile leaves the rider's mode out of that routine in gx-compile::routine.
    (M::InsteadTokenRiderOmitted, "gx-compile::routine"),
    (M::GainLifeTimesAdds, "gx-front::lower::replace"),
    (M::DrawnOpOmitted, "gx-compile::routine"),
    (
        M::PutAttackingNotAttacking,
        "gx-compile::routine::m1p_combat",
    ),
    (
        M::PutAttackingOnlyAtTheSources,
        "gx-compile::routine::m1p_combat",
    ),
    (M::DethroneNotCompiled, "gx-compile::mech::dethrone"),
    (M::FoldResultRegisterReused, "gx-compile::routine::arith"),
    (M::DistinctSetIgnoresWhose, "gx-compile::routine::arith"),
    (M::TargetsEffectOnSource, "gx-front::lower::effects"),
    (
        M::PackTacticsCountsEveryCreature,
        "gx-front::lower::history",
    ),
    (
        M::PackTacticsRecheckedOnResolution,
        "gx-front::lower::history",
    ),
    (M::AlternativeCostNonManaDropped, "gx-front::lower::casting"),
    (M::ModalShiftSkipsExternalTarget, "gx-front::lower::modal"),
    (M::ModalXWordKeepsPlaces, "gx-front::lower::modal"),
    (
        M::TapChoiceDropsController,
        "gx-front::lower::lanes::m1p_choose",
    ),
    (M::BecomesTypeKeepsOthers, "gx-front::lower::cda"),
    (M::CardMisreadKept, "gx-front::lower::misread"),
    (M::AmountsReadOneHigher, "gx-front::lower::misread"),
    (M::OpponentsReadAsEveryone, "gx-front::lower::misread"),
    (M::CountsReadOneHigher, "gx-front::lower::misread"),
    (M::KeywordsUnread, "gx-front::lower::misread"),
    (M::EnergyGainIsOne, "gx-front::lower::keyword_act"),
    (M::EnergyCostPaysNothing, "gx-compile::layout::parts::legs"),
    (M::PayAnyPerformedIsFlag, "gx-compile::routine::pay_any"),
    (M::EnergySomeIsAny, "gx-compile::routine::pay_any"),
    (M::TakeInitiativeMakesMonarch, "gx-compile::routine::seam"),
    (M::HeldMovedEmpty, "gx-compile::routine::delayed_trigger"),
    (
        M::HeldSearchPutEmpty,
        "gx-compile::routine::delayed_trigger",
    ),
    (M::ZoneReturnNextEndDropped, "gx-compile::routine::until"),
    (
        M::DifferentColoursMayRepeat,
        "gx-compile::routine::mana::different",
    ),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` and
/// `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ChosenXNotCounted => "chosen-x-not-counted",
        M::AlternativeCostPartsDropped => "alternative-cost-parts-dropped",
        M::PreventionSourceClauseDropped => "prevention-source-clause-dropped",
        M::LoyaltyMinusAdds => "loyalty-minus-adds",
        M::PrintedLoyaltyIsOne => "printed-loyalty-is-one",
        M::CanBeCommanderDropped => "can-be-commander-dropped",
        M::EveryCreatureLeads => "creature-kind-is-legendary",
        M::DeckCopiesDropped => "deck-copies-dropped",
        M::TakeInitiativeMakesMonarch => "take-initiative-makes-monarch",
        M::AdditionalCombatDropped => "additional-combat-dropped",
        M::AdditionalCombatOnYourTurnOnly => "additional-combat-on-your-turn-only",
        M::FightFirstFightsItself => "fight-first-fights-itself",
        M::SacrificeThisSkipped => "sacrifice-this-skipped",
        M::TokenTappedOnFace => "token-tapped-on-face",
        M::AttachedLkiNamesSource => "attached-lki-names-source",
        M::AttachInstrToSource => "attach-to-source",
        M::CountersDoubledByOne => "counters-doubled-by-one",
        M::CountersOnReadsOtherKind => "counters-on-reads-other-kind",
        M::GoneMemberHasNoCounters => "gone-member-has-no-counters",
        M::GoneSourceParityReadsNo => "gone-source-parity-reads-no",
        M::HistoryTestAfterMove => "history-test-after-move",
        M::RemoveCountersAdds => "remove-counters-adds",
        M::DiesInsteadAnyObject => "dies-instead-any-object",
        M::DiesToHandExiled => "dies-to-hand-exiled",
        M::AnyTokensTimesIsYours => "any-tokens-times-is-yours",
        M::InsteadTokenRiderOmitted => "instead-token-rider-omitted",
        M::GainLifeTimesAdds => "gain-life-times-adds",
        M::DrawnOpOmitted => "drawn-op-omitted",
        M::PutAttackingNotAttacking => "put-attacking-not-attacking",
        M::PutAttackingOnlyAtTheSources => "put-attacking-only-what-the-source-attacked",
        M::DethroneNotCompiled => "dethrone-not-compiled",
        M::FoldResultRegisterReused => "fold-result-register-reused",
        M::DistinctSetIgnoresWhose => "distinct-set-ignores-whose",
        M::TargetsEffectOnSource => "targets-effect-on-source",
        M::PackTacticsCountsEveryCreature => "pack-tactics-counts-every-creature",
        M::PackTacticsRecheckedOnResolution => "pack-tactics-rechecked-on-resolution",
        M::AlternativeCostNonManaDropped => "alternative-cost-non-mana-dropped",
        M::ModalShiftSkipsExternalTarget => "modal-shift-skips-external-target",
        M::ModalXWordKeepsPlaces => "modal-x-word-keeps-places",
        M::TapChoiceDropsController => "tap-choice-drops-controller",
        M::BecomesTypeKeepsOthers => "becomes-type-keeps-others",
        M::CardMisreadKept => "card-misread-kept",
        M::AmountsReadOneHigher => "amounts-one-higher",
        M::OpponentsReadAsEveryone => "opponents-read-as-everyone",
        M::CountsReadOneHigher => "counts-one-higher",
        M::KeywordsUnread => "keywords-unread",
        M::EnergyGainIsOne => "energy-gain-is-one",
        M::EnergyCostPaysNothing => "energy-cost-pays-nothing",
        M::PayAnyPerformedIsFlag => "pay-any-performed-is-flag",
        M::EnergySomeIsAny => "energy-one-or-more-is-any-amount",
        M::HeldMovedEmpty => "held-moved-empty",
        M::HeldSearchPutEmpty => "held-search-put-empty",
        M::ZoneReturnNextEndDropped => "zone-return-next-end-dropped",
        M::DifferentColoursMayRepeat => "different-colours-may-repeat",
    }
}
