//! `gx-scenario::run::engine::mutant::rules_r5`: engine points for "can't"
//! effects, a static prevention of a fixed amount and a replacement on a
//! contained event (CR 614.17b, 614.17d, 615.10, 616.1g), and layer
//! dependencies reevaluated after each application (CR 613.8c), and a linked
//! reader of several exiled cards (CR 607.3). A variant is a
//! one-line wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    RulesR5;
    /// A cost whose life payment is a loss that can't happen is still
    /// payable: the ability is offered (CR 614.17b).
    CantLoseCostPayable,
    /// A reselected attacker that can't attack is left on its defender: the
    /// reselection checks the attack restrictions (CR 508.7b).
    ReselectChecksRestrictions,
    /// A cost whose tap is one that can't happen still pays with the
    /// permanent: it is a candidate for the tap cost (CR 614.17b).
    CantTapCostPayable,
    /// A cost whose untap (`{Q}`) is one that can't happen is still payable:
    /// the ability is offered (CR 614.17b).
    CantUntapCostPayable,
    /// A cost that sacrifices its source as "this" is still payable when the
    /// sacrifice is one that can't happen: the ability is offered (CR 614.17b).
    CantSacrificeCostPayable,
    /// A cost whose discard is one that can't happen still pays with the
    /// card: it is a candidate for the discard cost (CR 614.17b).
    CantDiscardCostPayable,
    /// A cost whose exile is one that can't happen is still payable with
    /// the object: it is a candidate for the exile cost (CR 614.17b).
    CantExileCostPayable,
    /// A "can't" effect is not read for a permanent entering the
    /// battlefield: a creature card enters under "permanents can't enter"
    /// (CR 614.17d).
    CantEnterIgnored,
    /// A "can't enter" that names a graveyard or a library stops a card
    /// from every zone (CR 614.17d).
    CantEnterFromAnyZone,
    /// A static prevention of a fixed amount prevents the whole damage
    /// event (CR 615.10).
    PreventAmountWhole,
    /// A replacement of the life loss contained in damage to a player is
    /// offered with the damage's own replacements, before the damage effect
    /// has been chosen (CR 616.1g).
    ContainedLossOffered,
    /// A replacement of the move contained in a destruction is offered beside
    /// the ones that replace the destruction (CR 616.1g).
    ContainedMoveOffered,
    /// A layer's dependency waits are decided once, before its first
    /// application, and never reevaluated (CR 613.8c).
    DependencyWaitsOnce,
    /// A subtype part's wait on a type change compares what it does from the
    /// object's own subtypes before and after the trial, so a second making
    /// of the same effect waits for a later type change (CR 613.8a, 205.3d).
    DependencyComparesOwnSubtypes,
    /// A linked reader of the cards an ability exiled takes only the first
    /// of them (CR 607.3).
    LinkedFirstOnly,
    /// (Rules chunk r13.) A prevention's colour or artifact source clause
    /// passes every damage source (CR 609.7, 615.10).
    SourceQualityIgnored,
    /// (Rules chunk r13.) "Equipped creature" as a prevention's recipient
    /// passes every object (CR 615.10).
    HostReadsAnyObject,
    /// A shield against a chosen source with certain properties does not
    /// recheck them as the damage would be dealt (CR 615.9).
    ChosenShieldKeepsNoProperties,
    /// A pick is taken for the first move of its set, whatever stands before
    /// the move: an object that can't be sacrificed can't be picked for the
    /// counter either (CR 608.2d).
    PickReadsPastAnEffect,
    /// The permanents that can't be sacrificed are left out of a pick only when its own set moves, not when the picks
    /// of several players are joined first (CR 614.17b).
    JoinedPicksUnread,
    /// A permanent that can't be sacrificed is offered to devour and earns its counters (CR 614.17b).
    BarredSacrificeDevoured,
    /// Exploit offers a creature that can't be sacrificed (CR 614.17b).
    BarredSacrificeExploited,
    /// A sacrifice that asks what the pick was offers what can't be sacrificed (CR 614.17b).
    BarredSacrificeTested,
    /// A sacrifice whose power counts later offers what can't be sacrificed (CR 614.17b).
    BarredSacrificeMeasured,
    /// One permanent of each of two kinds is given up, and one that can't be sacrificed may be picked: it stays, and
    /// spares another (CR 614.17b).
    BarredSacrificeOfEach,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CantLoseCostPayable, "cant-lose-cost-payable"),
    (M::CantTapCostPayable, "cant-tap-cost-payable"),
    (M::CantUntapCostPayable, "cant-untap-cost-payable"),
    (M::CantSacrificeCostPayable, "cant-sacrifice-cost-payable"),
    (M::CantDiscardCostPayable, "cant-discard-cost-payable"),
    (M::ReselectChecksRestrictions, "reselect-checks-restrictions"),
    (M::CantExileCostPayable, "cant-exile-cost-payable"),
    (M::CantEnterIgnored, "cant-enter-ignored"),
    (M::CantEnterFromAnyZone, "cant-enter-from-any-zone"),
    (M::PreventAmountWhole, "prevent-amount-whole"),
    (M::ContainedLossOffered, "contained-loss-offered"),
    (M::ContainedMoveOffered, "contained-move-offered"),
    (M::DependencyWaitsOnce, "dependency-waits-once"),
    (M::DependencyComparesOwnSubtypes, "dependency-compares-own-subtypes"),
    (M::LinkedFirstOnly, "linked-first-only"),
    (M::SourceQualityIgnored, "source-quality-ignored"),
    (M::HostReadsAnyObject, "prevention-host-any"),
    (
        M::ChosenShieldKeepsNoProperties,
        "chosen-source-shield-keeps-no-properties",
    ),
    (M::PickReadsPastAnEffect, "pick-reads-past-an-effect"),
    (M::JoinedPicksUnread, "joined-picks-unread"),
    (M::BarredSacrificeDevoured, "devour-offers-a-barred-sacrifice"),
    (M::BarredSacrificeExploited, "exploit-offers-a-barred-sacrifice"),
    (M::BarredSacrificeTested, "tested-pick-offers-a-barred-sacrifice"),
    (M::BarredSacrificeMeasured, "measured-pick-offers-a-barred-sacrifice"),
    (M::BarredSacrificeOfEach, "barred-given-up"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::BarredSacrificeOfEach,
        &["614.17b"],
        &[
            "a-real-artifact-that-cant-be-sacrificed-does-not-stand-for-one-that-can",
            "a-real-artifact-that-cant-be-sacrificed-leaves-the-artifact-land-to-give-up",
            "a-real-creature-that-cant-be-sacrificed-spares-no-other-in-a-loop-over-opponents",
            "a-real-trigger-grants-can-t-be-sacrificed-and-the-new-controller-is-not-offered-it",
        ],
    ),
    (
        M::CantLoseCostPayable,
        &["614.17b"],
        &["a-cost-that-includes-an-event-that-cant-happen-cannot-be-paid"],
    ),
    (
        M::CantTapCostPayable,
        &["614.17b"],
        &["a-tap-cost-cannot-use-a-permanent-that-cant-become-tapped"],
    ),
    (
        M::ReselectChecksRestrictions,
        &["508.7b"],
        &["a-reselection-ignores-an-attack-restriction"],
    ),
    (
        M::CantUntapCostPayable,
        &["614.17b"],
        &["an-untap-cost-cannot-use-a-permanent-that-cant-become-untapped"],
    ),
    (
        M::CantSacrificeCostPayable,
        &["614.17b"],
        &[
            "a-sacrifice-cost-cannot-use-a-permanent-that-cant-be-sacrificed",
            "a-real-cost-that-sacrifices-all-your-lands-is-not-offered-while-they-cannot-be-sacrificed",
            "a-real-spells-sacrifice-cost-cannot-use-a-permanent-that-cant-be-sacrificed",
            "a-real-ability-that-sacrifices-a-creature-is-not-offered-while-none-can-be-sacrificed",
            "a-real-forage-cost-offers-no-food-that-cant-be-sacrificed",
            "a-real-optional-sacrifice-is-not-offered-when-nothing-may-be-sacrificed",
            "a-sacrifice-chosen-as-a-spell-resolves-offers-only-what-may-be-sacrificed",
            "a-real-sacrifice-of-the-source-is-not-asked-about-when-it-cant-happen",
            "a-real-sacrifice-whose-toughness-counts-is-not-asked-for-when-it-cant-happen",
            "a-real-treasure-its-controller-cant-sacrifice-makes-no-mana",
            "a-real-cost-in-artifacts-takes-no-treasure-its-controller-cant-sacrifice",
            "a-real-creature-its-only-opponent-owns-stays-home-and-pays-for-nothing",
            "a-real-trigger-grants-can-t-be-sacrificed-and-the-new-controller-is-not-offered-it",
        ],
    ),
    (
        M::CantDiscardCostPayable,
        &["614.17b"],
        &[
            "a-discard-cost-cannot-use-a-card-that-cant-be-discarded",
            "a-real-spells-discard-cost-cannot-use-a-card-that-cant-be-discarded",
            "a-real-optional-discard-is-not-offered-when-no-card-may-be-discarded",
            "a-discard-cost-is-not-offered-once-a-resolved-spell-says-no-card-can-be-discarded",
        ],
    ),
    (
        M::CantExileCostPayable,
        &["614.17b"],
        &[
            "an-exile-cost-cannot-use-a-permanent-that-cant-be-exiled",
            "a-real-spells-exile-cost-cannot-use-a-card-that-cant-be-exiled",
            "an-exile-chosen-as-a-spell-resolves-is-not-offered-when-nothing-may-be-exiled",
            "a-real-exile-of-a-dead-creature-is-not-asked-about-when-it-cant-happen",
        ],
    ),
    (
        M::CantEnterIgnored,
        &["614.17d"],
        &["a-cant-enter-effect-from-another-permanent-stops-the-entry"],
    ),
    // A manifest and a cloak that a "can't enter" effect stops (CR 701.40f,
    // 701.58f): the same test, reached by the face-down move.
    (
        M::CantEnterIgnored,
        &["701.40f"],
        &["a-prohibition-stops-manifest"],
    ),
    (
        M::CantEnterIgnored,
        &["701.58f"],
        &["a-prohibited-cloak-leaves-the-card-in-its-zone"],
    ),
    (
        M::CantEnterFromAnyZone,
        &["614.17d"],
        &["a-card-from-a-graveyard-or-a-library-cannot-enter-while-the-effect-lasts"],
    ),
    (
        M::PreventAmountWhole,
        &["615.10", "702.64a"],
        &[
            "a-static-prevention-of-one-applies-to-each-damage-event",
            "an-absorb-prevents-a-fixed-amount-of-each-damage-event",
        ],
    ),
    (
        M::ContainedLossOffered,
        &["616.1g"],
        &["a-loss-replacement-waits-for-the-damage-replacement"],
    ),
    (
        M::ContainedMoveOffered,
        &["616.1g"],
        &[
            "a-real-regeneration-shield-goes-before-an-exile-that-replaces-the-death",
            "a-real-regeneration-shield-goes-before-the-exile-when-damage-is-lethal",
            "a-real-umbra-goes-before-the-exile-and-the-aura-is-exiled",
        ],
    ),
    (
        M::DependencyWaitsOnce,
        &["613.8c"],
        &["a-dependency-is-reevaluated-after-each-application"],
    ),
    (
        M::DependencyComparesOwnSubtypes,
        &["613.8a"],
        &["an-animation-made-twice-does-not-wait-for-a-later-type-change"],
    ),
    (
        M::LinkedFirstOnly,
        &["607.3"],
        &[
            "a-reader-of-the-exiled-card-acts-on-each-card-exiled",
            "a-real-imprint-of-two-artifacts-of-mana-value-zero-costs-nothing-and-copies-both",
        ],
    ),
    (
        M::SourceQualityIgnored,
        &["615.10", "609.7"],
        &[
            "a-real-prevention-from-a-red-source-spares-other-colours",
        ],
    ),
    (
        M::HostReadsAnyObject,
        &["615.10"],
        &["a-real-prevention-for-the-equipped-creature-spares-other-creatures"],
    ),
    (
        M::ChosenShieldKeepsNoProperties,
        &["615.9"],
        &[
            "a-chosen-source-colour-shield-rechecks-the-colour",
            "a-chosen-colour-shield-rechecks-the-chosen-colour",
        ],
    ),
    (
        M::PickReadsPastAnEffect,
        &["614.17b"],
        &["a-pick-that-does-something-before-the-sacrifice-offers-every-creature"],
    ),
    (
        M::JoinedPicksUnread,
        &["614.17b"],
        &[
            "a-real-sacrifice-of-half-the-permanents-offers-only-what-may-be-sacrificed",
            "a-real-sacrifice-of-a-chosen-number-asks-nobody-while-nothing-may-be-sacrificed",
        ],
    ),
    (
        M::BarredSacrificeDevoured,
        &["614.17b", "702.82a"],
        &[
            "a-real-creature-that-cant-be-sacrificed-is-not-devoured",
            "a-real-artifact-token-that-cant-be-sacrificed-is-not-devoured",
        ],
    ),
    (
        M::BarredSacrificeExploited,
        &["614.17b", "702.110a"],
        &[
            "a-real-creature-that-cant-be-sacrificed-is-not-exploited",
        ],
    ),
    (
        M::BarredSacrificeTested,
        &["614.17b"],
        &[
            "a-real-sacrifice-that-asks-what-it-was-offers-only-what-may-be-sacrificed",
        ],
    ),
    (
        M::BarredSacrificeMeasured,
        &["614.17b"],
        &[
            "a-real-sacrifice-whose-power-is-dealt-is-not-asked-for-when-it-cant-happen",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CantLoseCostPayable, "gx-core::control::pay"),
    (M::CantTapCostPayable, "gx-core::control::activate::costs"),
    (M::CantUntapCostPayable, "gx-core::control::activate::costs"),
    (M::CantSacrificeCostPayable, "gx-core::control::activate::costs"),
    (M::CantDiscardCostPayable, "gx-core::control::activate::costs"),
    (M::ReselectChecksRestrictions, "gx-core::exec"),
    (M::CantExileCostPayable, "gx-core::control::activate::costs"),
    (M::CantEnterIgnored, "gx-core::replace::qual"),
    (M::CantEnterFromAnyZone, "gx-core::replace::qual"),
    (M::PreventAmountWhole, "gx-core::replace"),
    (M::ContainedLossOffered, "gx-core::replace"),
    (M::ContainedMoveOffered, "gx-core::replace::qual"),
    (M::DependencyWaitsOnce, "gx-view::chars::dep"),
    (M::DependencyComparesOwnSubtypes, "gx-view::chars::dep"),
    (M::LinkedFirstOnly, "gx-core::exec::linked"),
    (M::SourceQualityIgnored, "gx-core::replace::source"),
    (M::HostReadsAnyObject, "gx-core::replace::damage_amount"),
    (M::ChosenShieldKeepsNoProperties, "gx-core::replace::source"),
    (M::PickReadsPastAnEffect, "gx-core::exec::choice::forbidden"),
    (M::JoinedPicksUnread, "gx-core::exec::choice::forbidden"),
    (M::BarredSacrificeDevoured, "gx-core::control::replace::entry"),
    (M::BarredSacrificeExploited, "gx-core::exec::choice::forbidden"),
    (M::BarredSacrificeTested, "gx-core::exec::choice::forbidden"),
    (M::BarredSacrificeMeasured, "gx-core::exec::choice::forbidden"),
];
