// group: SeatRule + HOMES + SCOPED + POINTS
//! Engine points: a static ability about players that an effect gives a player for a time
//! (CR 611.2a), each a one-line wrong branch behind `gx_state::mutant::on("name")`
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    SeatRule;
    /// The ability is the effect's controller's, not the player's it was given to (CR 109.5).
    SeatRuleIsItsMakers,
    /// What the ability says of the cost of spells is not read (CR 601.2f).
    SeatCostUnread,
    /// Affinity granted to a seat's next spell does not count controlled permanents (CR 702.41a, 611.2a).
    SeatAffinityUncounted,
    /// A rule for every player is read for the controller of its source alone (CR 109.5).
    WideRuleIsItsControllers,
    /// No rule about spells that can't be countered or legends that are spared is read (CR 101.2, 704.5j).
    ObjectRuleUnread,
    /// "You" in such a rule is the controller of the object asked about (CR 109.5).
    ObjectRuleIsItsObjects,
    /// "Can't play lands" is not read (CR 101.2, 305.2).
    LandPlayBanUnread,
    /// A land-play ban reads its raw byte, so a rule under a condition or only for the hand is missed (CR 305.2, 611.3a).
    LandBanReadsRawNumber,
    /// A ban on playing cards from hand still allows playing lands from hand (wrong, CR 305.1).
    PlayFromHandBanAllowsLands,
    /// A land that can't enter the battlefield is offered as a land play (CR 101.2).
    LandThatCantEnterOffered,
    /// "Creature cards in graveyards can't enter" reads the permanent the card would be, not the card (CR 712.6a).
    ZoneBanReadsThePermanent,
    /// A face-down entry skips reading the card as it lies in its zone under a zone-card ban (CR 101.2, 614.17).
    FaceDownZoneBanSkipsCard,
    /// A maximum hand size that is changed is no maximum (CR 402.2).
    ChangedHandSizeIsNone,
    /// Of two rules that set a maximum hand size the older one counts (CR 613.11).
    OldestHandSizeCounts,
    /// What an older rule adds to a maximum hand size is added to the one that was set later (CR 613.11).
    EarlierHandSizeChangeCounts,
    /// A rule that an Aura gives is as old as the creature that has it (CR 613.7a).
    GivenRuleIsAsOldAsItsPermanent,
    /// A legend that is spared still counts as one of its name (CR 704.5j).
    ExemptLegendStillCounted,
    /// "Can't be the target of" is not read (CR 115.1).
    TargetBanUnread,
    /// "Your opponents control" is asked of an ability's source, not of the ability (CR 113.8).
    TargetBanReadsTheSourcesController,
    /// The least life damage leaves holds against any loss of life (CR 119.3, 614.1).
    LifeFloorStopsAnyLoss,
    /// Each of the sources that deal damage at once is held against the whole life total (CR 510.2).
    LifeFloorForEachSource,
    /// A gain of life in the same damage event is not seen by the floor (CR 120.4d).
    LifeFloorLeavesGainsOut,
    /// "Doesn't lose for having 0 or less life" is not read (CR 101.2, 704.5a).
    ZeroLifeRuleUnread,
    /// A player with that rule at 0 or less life loses for no other reason either (CR 704.5c).
    ZeroLifeRuleStopsAnyLoss,
    /// "Can't untap more than" is not read (CR 502.3).
    UntapLimitUnread,
    /// Such a limit is on every permanent, whatever it names (CR 502.3).
    UntapLimitOnAnything,
    /// "Can't be activated" is not read (CR 602.5).
    ActivationBanUnread,
    /// Such a ban during combat holds in every phase (CR 506.1).
    CombatBanAlways,
    /// Such a ban during its controller's turn holds in every turn (CR 102.1).
    OwnTurnBanAlways,
    /// A rule about objects does not read what was chosen for its permanent (CR 607.2d).
    ObjectRuleReadsNoChoice,
    /// "Can't crew" is not read (CR 702.122d).
    CrewBanUnread,
    /// "Crews using its toughness" is not read (CR 702.122a).
    TapByToughnessUnread,
    /// Such a rule for one of crewing and saddling serves the other too (CR 702.171a).
    TapByToughnessForEitherCost,
    /// "Can't be enchanted" and "can't be equipped" are not read (CR 303.4c, 704.5n).
    AttachBanUnread,
    /// An attachment that is phased out is there for all who read attachments (CR 702.26b).
    PhasedAttachmentCounts,
    /// The shroud of a player is not read (CR 702.18a).
    PlayerShroudUnread,
    /// The protection of a player is not read (CR 702.16b, 702.16c, 702.16e).
    PlayerProtectionUnread,
    /// The program says that no card enchants a player (CR 702.16c).
    PlayerAuraFlagOff,
    /// Mana that a rule turns into another type as a step ends is lost all the same (CR 500.5).
    UnspentManaDoesNotChange,
    /// Mana that becomes another type may be spent on anything (CR 106.6).
    ChangedManaLosesItsRestriction,
    /// Of two types that unspent mana may become the first stands, and nobody is asked (CR 616.1).
    UnspentManaTypeNotAsked,
    /// Lost mana costs no life under the rule that it does (CR 119.3).
    LostManaCostsNoLife,
    /// Mana with a restriction or a rider is no unspent mana for those who count it (CR 106.4).
    UnspentManaCountsPlainOnly,
    /// Mana that lasts until combat ends keeps that mark where two rules differ and a third keeps its colour (CR 500.5).
    KeptManaKeepsItsMark,
    /// A rule about the spells a player casts holds for a copy too (CR 707.10).
    CopiedSpellCountsAsCast,
    /// Damage that doesn't cause a loss of life takes the life (CR 120.3a).
    HarmlessDamageTakesLife,
    /// A spell that a permit exiles goes to the graveyard (CR 614.6).
    LimitedPermitExilesNothing,
    /// Rad counters take life from a player who gains it instead (CR 122.1i).
    RadiationAlwaysTakesLife,
    /// No rule adds a card to a surveil (CR 701.25b).
    SurveilBonusUnread,
    /// One rule adds cards to a surveil, however many there are (CR 701.25b).
    SurveilBonusCountsOnce,
    /// What lowers the cost of the next spell lowers that of every later one (CR 611.2a).
    NextSpellCostNotUsedUp,
    /// Of two such effects a spell uses up one, though both lowered its cost (CR 611.2a).
    NextSpellCostUsesUpOne,
    /// A number an effect keeps loses its sign when it is below 0 (CR 107.1b).
    KeptNumberLosesItsSign,
    /// The cleanup removes the damage of a permanent that says it stays (CR 514.2, 120.6).
    DamageThatStaysIsRemoved,
    /// A power below 0 assigns no combat damage where a rule reads it as positive (CR 510.1a, 609.4).
    NegativePowerAssignsNone,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SeatRuleIsItsMakers, "seat-rule-is-its-makers"),
    (M::SeatCostUnread, "seat-cost-unread"),
    (M::SeatAffinityUncounted, "seat-affinity-uncounted"),
    (M::NextSpellCostNotUsedUp, "next-spell-cost-not-used-up"),
    (M::NextSpellCostUsesUpOne, "next-spell-cost-uses-up-one"),
    (M::KeptNumberLosesItsSign, "kept-number-loses-its-sign"),
    (M::DamageThatStaysIsRemoved, "damage-that-stays-is-removed"),
    (M::NegativePowerAssignsNone, "negative-power-assigns-none"),
    (M::WideRuleIsItsControllers, "wide-rule-is-its-controllers"),
    (M::ObjectRuleUnread, "object-rule-unread"),
    (M::ObjectRuleIsItsObjects, "object-rule-is-its-objects"),
    (M::LandPlayBanUnread, "land-play-ban-unread"),
    (M::LandBanReadsRawNumber, "land-ban-reads-raw-number"),
    (M::PlayFromHandBanAllowsLands, "play-from-hand-ban-allows-lands"),
    (M::LandThatCantEnterOffered, "land-that-cant-enter-offered"),
    (M::ZoneBanReadsThePermanent, "zone-ban-reads-the-permanent"),
    (M::FaceDownZoneBanSkipsCard, "face-down-zone-ban-skips-card"),
    (M::ChangedHandSizeIsNone, "changed-hand-size-is-none"),
    (M::OldestHandSizeCounts, "oldest-hand-size-counts"),
    (
        M::EarlierHandSizeChangeCounts,
        "earlier-hand-size-change-counts",
    ),
    (
        M::GivenRuleIsAsOldAsItsPermanent,
        "given-rule-is-as-old-as-its-permanent",
    ),
    (M::ExemptLegendStillCounted, "exempt-legend-still-counted"),
    (M::TargetBanUnread, "target-ban-unread"),
    (
        M::TargetBanReadsTheSourcesController,
        "target-ban-reads-the-sources-controller",
    ),
    (M::LifeFloorStopsAnyLoss, "life-floor-stops-any-loss"),
    (M::LifeFloorForEachSource, "life-floor-for-each-source"),
    (M::LifeFloorLeavesGainsOut, "life-floor-leaves-gains-out"),
    (M::ZeroLifeRuleUnread, "zero-life-rule-unread"),
    (M::ZeroLifeRuleStopsAnyLoss, "zero-life-rule-stops-any-loss"),
    (M::UntapLimitUnread, "untap-limit-unread"),
    (M::UntapLimitOnAnything, "untap-limit-on-anything"),
    (M::ActivationBanUnread, "activation-ban-unread"),
    (M::CombatBanAlways, "combat-ban-always"),
    (M::OwnTurnBanAlways, "own-turn-ban-always"),
    (M::ObjectRuleReadsNoChoice, "object-rule-reads-no-choice"),
    (M::CrewBanUnread, "crew-ban-unread"),
    (M::TapByToughnessUnread, "tap-by-toughness-unread"),
    (
        M::TapByToughnessForEitherCost,
        "tap-by-toughness-for-either-cost",
    ),
    (M::AttachBanUnread, "attach-ban-unread"),
    (M::PhasedAttachmentCounts, "phased-attachment-counts"),
    (M::PlayerShroudUnread, "player-shroud-unread"),
    (M::PlayerProtectionUnread, "player-protection-unread"),
    (M::PlayerAuraFlagOff, "player-aura-flag-off"),
(M::UnspentManaDoesNotChange, "unspent-mana-does-not-change"),
(M::ChangedManaLosesItsRestriction, "changed-mana-loses-its-restriction"),
(M::UnspentManaTypeNotAsked, "unspent-mana-type-not-asked"),
(M::LostManaCostsNoLife, "lost-mana-costs-no-life"),
(M::UnspentManaCountsPlainOnly, "unspent-mana-counts-plain-only"),
(M::KeptManaKeepsItsMark, "mana-kept-by-colour-keeps-its-mark"),
(M::CopiedSpellCountsAsCast, "copied-spell-counts-as-cast"),
(M::HarmlessDamageTakesLife, "harmless-damage-takes-life"),
(M::LimitedPermitExilesNothing, "limited-permit-exiles-nothing"),
(M::RadiationAlwaysTakesLife, "radiation-always-takes-life"),
(M::SurveilBonusUnread, "surveil-bonus-unread"),
(M::SurveilBonusCountsOnce, "surveil-bonus-counts-once"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const SPELL: &str =
    "a-real-creature-spell-of-its-controller-cant-be-countered-while-the-rule-lasts";
const ANY_SPELL: &str =
    "a-real-creature-spell-of-any-player-cant-be-countered-but-another-spell-can";
const COMBAT_INSTANTS: &str =
    "a-real-ban-during-combat-stops-instants-and-abilities-but-no-creature-spell";
const LEGENDS_A_TURN: &str = "a-real-legend-rule-spares-the-permanents-of-a-player-for-a-turn";
const FLASH: &str = "a-real-flash-spell-of-its-controller-costs-less-and-cant-be-countered";
const FIVE: &str = "a-real-spell-of-mana-value-five-with-its-x-cant-be-countered";
const LEGENDS: &str = "a-real-legend-rule-spares-the-permanents-of-the-player-who-says-so";
const LOYALTY: &str = "a-planeswalker-with-loyalty-0-stays-while-a-permanent-says-so";
const TOKENS: &str =
    "a-real-token-the-legend-rule-passes-over-is-not-counted-with-the-card-it-copies";
const LANDS: &str = "a-real-ban-on-land-plays-wins-over-additional-ones-and-binds-whom-it-names";
const TURN: &str = "a-real-target-player-cant-play-lands-for-the-turn-alone";
const HAND: &str = "a-real-opponents-maximum-hand-size-is-reduced-by-every-such-rule";

const NEXT_TWO: &str = "two-real-attackers-both-lower-the-cost-of-the-next-spell-alone";
const NEXT_COUNT: &str = "a-real-next-spell-costs-less-by-the-number-as-the-ability-resolved";
const NEXT_POWER: &str = "a-real-next-spell-costs-less-by-the-power-its-dead-source-had";
const NEXT_SCRY: &str = "a-real-next-spell-costs-less-by-the-cards-looked-at-in-a-scry";
const NEXT_BELOW: &str = "a-real-next-spell-costs-no-less-by-a-power-below-zero";
const NEXT_ALONE: &str = "a-real-attack-alone-lowers-the-cost-of-the-next-spell";

/// Claim-scoped engine points: CR ids and the scenario file stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OldestHandSizeCounts,
        &["402.2"],
        &[
            "the-latest-real-rule-that-sets-a-maximum-hand-size-counts",
            "a-real-hand-that-more-than-doubles-stays-whole-until-a-later-hand-size-rule",
            "a-real-aura-gives-a-hand-size-rule-as-late-as-itself",
            "a-real-hand-size-rule-for-the-rest-of-the-game-is-as-late-as-its-spell",
        ],
    ),
    (
        M::EarlierHandSizeChangeCounts,
        &["402.2"],
        &[
            "the-latest-real-rule-that-sets-a-maximum-hand-size-counts",
            "two-real-rules-that-set-a-maximum-hand-size-and-the-later-one-leaves",
        ],
    ),
    (
        M::GivenRuleIsAsOldAsItsPermanent,
        &["402.2"],
        &["a-real-aura-gives-a-hand-size-rule-as-late-as-itself"],
    ),
    (
        M::SeatRuleIsItsMakers,
        &["601.3"],
        &[
            "a-real-effect-bars-a-target-player-from-creature-spells-for-the-turn",
            "a-real-attack-bars-the-defending-player-alone",
        ],
    ),
    (
        M::SeatAffinityUncounted,
        &["601.2f"],
        &[
            "a-real-attack-gives-the-next-noncreature-spell-affinity-for-artifacts",
            "two-real-next-spell-affinity-triggers-stack-and-are-used-up-together",
            "a-real-planeswalker-gives-the-next-spell-affinity-for-artifacts",
        ],
    ),
    (
        M::SeatCostUnread,
        &["601.2f"],
        &[
            "a-real-tax-of-an-effect-ends-as-its-controllers-turn-begins",
            "a-real-discount-of-an-effect-adds-up-for-each-attack",
            NEXT_TWO,
            NEXT_COUNT,
            NEXT_POWER,
            NEXT_SCRY,
            NEXT_ALONE,
        ],
    ),
    (
        M::NextSpellCostNotUsedUp,
        &["601.2f"],
        &[
            NEXT_TWO,
            NEXT_COUNT,
            NEXT_POWER,
            NEXT_SCRY,
            NEXT_ALONE,
        ],
    ),
    (M::NextSpellCostUsesUpOne, &["601.2f"], &[NEXT_TWO]),
    (M::KeptNumberLosesItsSign, &["601.2f"], &[NEXT_BELOW]),
    (
        M::WideRuleIsItsControllers,
        &["305.2", "402.2", "601.3e"],
        &[
            "a-real-additional-land-for-each-player-counts-every-source",
            "a-real-hand-size-rule-for-every-player-lasts-while-its-source-does",
            "a-real-flash-rule-for-any-player-ends-as-its-controller-leaves",
        ],
    ),
    (
        M::DamageThatStaysIsRemoved,
        &["514.2"],
        &["a-creature-keeps-the-damage-it-took-for-others-until-it-dies"],
    ),
    (
        M::NegativePowerAssignsNone,
        &["510.1a"],
        &[
            "a-creature-with-a-power-below-0-assigns-damage-as-though-it-were-positive",
            "a-creature-assigns-the-negative-power-it-has-as-damage-is-dealt",
        ],
    ),
    (
        M::ObjectRuleUnread,
        &["101.2", "704.5i", "704.5j"],
        &[SPELL, ANY_SPELL, LEGENDS, TOKENS, LEGENDS_A_TURN, FLASH, FIVE, LOYALTY],
    ),
    (
        M::ObjectRuleIsItsObjects,
        &["101.2", "704.5i", "704.5j"],
        &[SPELL, LEGENDS, LOYALTY],
    ),
    (M::LandPlayBanUnread, &["101.2", "305.2"], &[LANDS, TURN]),
    (
        M::LandBanReadsRawNumber,
        &["611.3a"],
        &[
            "a-real-enchantment-stops-land-plays-while-ten-lands-are-on-the-battlefield",
            "a-real-conditional-land-ban-binds-all-seats-across-two-copies-and-a-control-change",
        ],
    ),
    (
        M::PlayFromHandBanAllowsLands,
        &["607.2a"],
        &["a-real-vessel-exiles-seven-each-and-bars-playing-from-hand-until-your-next-turn"],
    ),
    (
        M::LandThatCantEnterOffered,
        &["101.2"],
        &[
            "a-land-that-cant-enter-from-the-graveyard-is-not-offered-as-a-land-play",
            "a-land-that-cant-enter-from-the-library-is-not-offered-as-a-land-play",
            "no-land-is-played-from-a-graveyard-whose-permanent-cards-cant-enter",
        ],
    ),
    (
        M::ZoneBanReadsThePermanent,
        &["101.2"],
        &[
            "a-creature-card-with-a-land-on-its-back-cant-enter-from-a-graveyard-as-that-land",
            "a-sorcery-card-with-a-land-on-its-back-is-no-permanent-card-in-a-graveyard",
            "a-land-card-in-a-graveyard-is-no-creature-card-though-lands-on-the-battlefield-are",
            "a-card-returned-from-a-graveyard-is-read-as-it-lies-there",
        ],
    ),
    (
        M::FaceDownZoneBanSkipsCard,
        &["101.2", "614.17"],
        &["a-creature-card-in-a-graveyard-cannot-return-face-down-as-a-land"],
    ),
    (M::ChangedHandSizeIsNone, &["402.2"], &[HAND]),
    (M::ExemptLegendStillCounted, &["704.5j"], &[TOKENS]),
    (
        M::TargetBanUnread,
        &["101.2"],
        &[
            "a-real-creature-that-red-sources-cant-target-is-open-to-other-ones",
            "a-real-spell-whose-target-cant-be-its-target-any-more-does-nothing",
            "a-real-card-in-any-graveyard-cant-be-a-target-while-the-rule-lasts",
            "a-real-aura-names-the-opponents-of-its-controller-not-of-the-creatures",
        ],
    ),
    (
        M::TargetBanReadsTheSourcesController,
        &["113.8"],
        &["a-real-ability-of-a-creature-that-changed-hands-is-still-its-controllers"],
    ),
    (
        M::ZeroLifeRuleUnread,
        &["704.5a", "101.2"],
        &[
            "a-real-rule-keeps-its-controller-at-zero-life-until-its-source-leaves",
            "a-real-player-kept-at-less-than-zero-life-still-loses-by-an-effect",
            "a-real-rule-at-zero-life-and-the-permanents-its-controller-gives-up",
        ],
    ),
    (
        M::ZeroLifeRuleStopsAnyLoss,
        &["704.5b", "704.5c"],
        &["a-real-rule-at-zero-life-stops-no-loss-for-poison-or-an-empty-library"],
    ),
    (
        M::LifeFloorStopsAnyLoss,
        &["616.1f"],
        &["a-real-life-floor-stops-damage-and-no-other-loss-of-life"],
    ),
    (
        M::LifeFloorForEachSource,
        &["120.3f"],
        &["real-damage-dealt-at-once-stops-at-the-life-floor-and-stays-whole"],
    ),
    (
        M::LifeFloorLeavesGainsOut,
        &["120.4d"],
        &[
            "a-gain-in-the-same-damage-event-is-held-against-the-life-floor-too",
            "damage-that-a-gain-of-the-same-event-outweighs-is-not-made-less",
            "a-doubled-gain-is-counted-whole-against-the-life-floor",
            "the-gains-of-two-blockers-count-together-against-the-life-floor",
        ],
    ),
    (
        M::UntapLimitUnread,
        &["502.3"],
        &[
            "a-real-limit-on-what-untaps-lets-the-active-player-choose-which",
            "two-real-limits-on-what-untaps-hold-together",
            "a-real-limit-on-what-untaps-binds-whom-it-names-while-it-holds",
        ],
    ),
    (
        M::UntapLimitOnAnything,
        &["502.3"],
        &[
            "a-real-limit-on-what-untaps-lets-the-active-player-choose-which",
            "two-real-limits-on-what-untaps-hold-together",
        ],
    ),
    (M::CombatBanAlways, &["506.1"], &[COMBAT_INSTANTS]),
    (M::OwnTurnBanAlways, &["101.2"], &["a-real-ban-in-your-turn-binds-no-one-in-the-next"]),
    (
        M::ActivationBanUnread,
        &["101.2", "606.1", "607.2", "702.29a"],
        &[
            COMBAT_INSTANTS,
            "a-real-ban-in-your-turn-binds-the-opponents-alone",
            "a-real-ban-on-abilities-of-creatures-leaves-their-mana-abilities",
            "a-real-ability-on-the-stack-resolves-though-its-creatures-may-use-none-now",
            "a-real-ban-on-a-chosen-name-reaches-a-card-in-a-hand",
            "two-real-bans-on-abilities-by-name-each-read-their-own",
            "a-real-aura-stops-the-abilities-of-its-creature-but-no-mana-ability",
            "a-real-aura-that-gains-life-stops-only-the-abilities-of-its-permanent",
            "a-real-ban-on-loyalty-abilities-leaves-every-other-ability",
            "a-real-ban-on-cycling-binds-each-player-and-leaves-other-abilities",
            "a-real-ban-on-creatures-leaves-the-ability-of-a-card-in-a-graveyard",
            "a-real-name-bans-a-token-copy-and-every-loyalty-ability-of-its-source",
            "a-real-ban-on-a-chosen-name-waits-until-the-permanent-is-face-up",
        ],
    ),
    (
        M::ObjectRuleReadsNoChoice,
        &["607.2"],
        &[
            "a-real-ban-on-a-chosen-name-reaches-a-card-in-a-hand",
            "two-real-bans-on-abilities-by-name-each-read-their-own",
            "a-real-name-bans-a-token-copy-and-every-loyalty-ability-of-its-source",
            "a-real-ban-on-a-chosen-name-waits-until-the-permanent-is-face-up",
        ],
    ),
    (
        M::TapByToughnessUnread,
        &["702.171a"],
        &[
            "a-real-creature-crews-with-its-toughness-and-saddles-with-its-power",
            "a-real-copy-of-a-creature-that-saddles-with-its-toughness-does-too",
        ],
    ),
    (
        M::TapByToughnessForEitherCost,
        &["702.171a"],
        &["a-real-creature-crews-with-its-toughness-and-saddles-with-its-power"],
    ),
    (
        M::CrewBanUnread,
        &["702.122d"],
        &[
            "a-real-creature-that-cant-crew-is-not-tapped-for-a-crew-cost",
            "a-real-creature-that-crewed-before-the-ban-has-crewed",
            "a-real-aura-takes-crewing-and-every-ability-but-mana-from-its-creature",
            "a-real-aura-takes-crewing-and-abilities-from-its-creature-in-two-sentences",
        ],
    ),
    (
        M::PhasedAttachmentCounts,
        &["702.26b"],
        &[
            "a-real-guarding-aura-keeps-nothing-off-while-phased-out-and-does-again-after",
            "a-real-curse-of-a-protected-player-comes-back-with-their-permanents",
        ],
    ),
    (
        M::AttachBanUnread,
        &["704.5n", "704.5m", "303.4g"],
        &[
            "a-real-creature-that-cant-be-equipped-leaves-the-equipment-where-it-is",
            "a-real-equipment-comes-off-a-creature-that-becomes-one-that-cant-be-equipped",
            "a-real-creature-that-lost-its-abilities-may-be-equipped",
            "a-real-land-that-cant-be-enchanted-by-others-sheds-the-aura-it-had",
            "two-real-auras-that-let-no-other-aura-stay-go-together",
            "a-real-aura-finds-no-creature-that-others-may-enchant",
            "a-real-aura-keeps-spells-and-other-auras-off-its-creature",
        ],
    ),
    (
        M::PlayerShroudUnread,
        &["702.18b"],
        &[
            "a-real-player-with-shroud-is-no-target-of-any-spell-their-own-too",
            "a-real-player-who-gains-shroud-in-response-is-no-legal-target",
        ],
    ),
    (
        M::PlayerProtectionUnread,
        &["702.16e", "702.16c", "702.16b"],
        &[
            "a-real-player-with-protection-from-a-type-is-dealt-no-damage-by-it",
            "a-real-player-with-protection-from-each-opponent-is-no-target-of-theirs",
            "a-real-player-with-protection-from-each-opponent-takes-no-damage-of-theirs",
            "a-real-player-with-protection-from-everything-sheds-a-curse",
            "a-real-player-whose-life-is-locked-has-protection-until-their-next-turn",
        ],
    ),
    (
        M::PlayerAuraFlagOff,
        &["702.16c"],
        &["a-real-player-with-protection-from-everything-sheds-a-curse"],
    ),
(M::UnspentManaDoesNotChange, &["500.5"], &["a-real-artifact-keeps-unspent-mana-as-colourless-from-step-to-step", "a-real-idol-keeps-mana-and-a-hand-of-any-size"]),
(M::ChangedManaLosesItsRestriction, &["106.6"], &["a-real-restriction-stays-with-unspent-mana-that-changes"]),
(M::UnspentManaTypeNotAsked, &["616.1"], &["a-real-player-chooses-which-type-unspent-mana-becomes"]),
(M::LostManaCostsNoLife, &["106.4"], &["lost-mana-costs-each-player-life-once"]),
(M::UnspentManaCountsPlainOnly, &["106.4"], &["a-real-king-counts-restricted-mana-and-keeps-its-restriction"]),
(M::KeptManaKeepsItsMark, &["500.5", "616.1"], &["a-real-kings-combat-mana-that-was-kept-goes-with-its-rules", "a-real-kings-combat-mana-that-was-kept-is-asked-for-later"]),
(M::CopiedSpellCountsAsCast, &["101.2"], &["a-real-copy-of-a-spell-that-cant-be-countered-was-not-cast-and-is-countered"]),
(M::HarmlessDamageTakesLife, &["120.3b", "118.3b"], &["a-real-monarchs-life-stays-what-it-was-through-damage", "a-real-monarch-pays-and-loses-life-though-damage-takes-none"]),
(M::LimitedPermitExilesNothing, &["406.1", "701.6a"], &["a-real-mage-casts-one-spell-from-the-graveyard-in-each-own-turn", "a-real-countered-spell-that-a-mage-cast-from-the-graveyard-is-exiled"]),
(M::RadiationAlwaysTakesLife, &["122.1i"], &["a-real-giant-gains-life-from-its-players-radiation"]),
(M::SurveilBonusUnread, &["701.25b"], &["a-real-enchantment-shows-two-more-cards-each-time-its-player-surveils"]),
(M::SurveilBonusCountsOnce, &["701.25b"], &["two-real-enchantments-each-add-two-cards-to-a-surveil-but-none-to-surveil-zero"]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::KeptNumberLosesItsSign, "gx-core::exec::effect::guard"),
    (M::SeatRuleIsItsMakers, "gx-core::control::player_rules"),
    (M::SeatCostUnread, "gx-core::control::cast::costmods"),
    (M::SeatAffinityUncounted, "gx-core::control::cast::costmods"),
    (
        M::NextSpellCostNotUsedUp,
        "gx-core::control::cast::until_cast",
    ),
    (
        M::NextSpellCostUsesUpOne,
        "gx-core::control::cast::until_cast",
    ),
    (
        M::WideRuleIsItsControllers,
        "gx-core::control::player_rules",
    ),
    (M::DamageThatStaysIsRemoved, "gx-core::control::step::ends"),
    (M::NegativePowerAssignsNone, "gx-core::control::combat::damage"),
    (M::ObjectRuleUnread, "gx-core::control::player_rules"),
    (M::ObjectRuleIsItsObjects, "gx-core::control::player_rules"),
    (M::LandPlayBanUnread, "gx-core::control::land"),
    (M::LandBanReadsRawNumber, "gx-core::control::land"),
    (M::LandThatCantEnterOffered, "gx-core::control::land"),
    (
        M::ZoneBanReadsThePermanent,
        "gx-core::replace::program_filter",
    ),
    (
        M::FaceDownZoneBanSkipsCard,
        "gx-core::replace::program_filter",
    ),
    (M::ChangedHandSizeIsNone, "gx-core::control::player_rules"),
    (M::OldestHandSizeCounts, "gx-core::control::player_rules"),
    (
        M::EarlierHandSizeChangeCounts,
        "gx-core::control::player_rules",
    ),
    (
        M::GivenRuleIsAsOldAsItsPermanent,
        "gx-core::control::player_rules",
    ),
    (M::ExemptLegendStillCounted, "gx-core::control::sba"),
    (M::TargetBanUnread, "gx-core::target"),
    (M::TargetBanReadsTheSourcesController, "gx-core::target"),
    (M::LifeFloorStopsAnyLoss, "gx-core::replace"),
    (M::LifeFloorForEachSource, "gx-core::replace"),
    (M::ZeroLifeRuleUnread, "gx-core::control::sba"),
    (M::ZeroLifeRuleStopsAnyLoss, "gx-core::control::sba"),
    (M::UntapLimitUnread, "gx-core::control::step"),
    (M::UntapLimitOnAnything, "gx-core::control::step"),
    (M::ActivationBanUnread, "gx-core::control::player_rules"),
    (M::CombatBanAlways, "gx-core::control::player_rules"),
    (M::OwnTurnBanAlways, "gx-core::control::player_rules"),
    (M::ObjectRuleReadsNoChoice, "gx-core::control::player_rules"),
    (M::CrewBanUnread, "gx-core::control::player_rules"),
    (M::TapByToughnessUnread, "gx-core::control::player_rules"),
    (
        M::TapByToughnessForEitherCost,
        "gx-core::control::player_rules",
    ),
    (M::AttachBanUnread, "gx-view::sba_cand::attach"),
    (M::AttachBanUnread, "gx-core::act::entering::aura"),
    (M::PhasedAttachmentCounts, "gx-state::event::emit"),
    (M::PlayerShroudUnread, "gx-core::control::player_rules"),
    (M::PlayerProtectionUnread, "gx-core::control::player_rules"),
    (M::PlayerAuraFlagOff, "gx-view::sba_cand"),
(M::UnspentManaDoesNotChange, "gx-core::control::step"),
(M::ChangedManaLosesItsRestriction, "gx-core::control::step"),
(M::UnspentManaTypeNotAsked, "gx-core::control::step"),
(M::LostManaCostsNoLife, "gx-core::control::step"),
(M::UnspentManaCountsPlainOnly, "gx-view::derive"),
(M::KeptManaKeepsItsMark, "gx-core::control::step"),
(M::CopiedSpellCountsAsCast, "gx-core::control::player_rules"),
(M::HarmlessDamageTakesLife, "gx-core::replace"),
(M::LimitedPermitExilesNothing, "gx-core::control::cast::price"),
(M::RadiationAlwaysTakesLife, "gx-core::control::rad"),
(M::SurveilBonusUnread, "gx-core::exec::library::scry"),
(M::SurveilBonusCountsOnce, "gx-core::exec::library::scry"),
(M::PlayFromHandBanAllowsLands, "gx-core::control::land"),
];
