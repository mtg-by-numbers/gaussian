// group: OuterCostSource + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::outer_cost_source`: the wrong engine of a mana ability
//! paying for another ability's cost (#5311). Turns on a cold `gx_state::mutant::on` point in
//! `gx-core`. Compiled in a debug build only.

group! {
    OuterCostSource;
    /// A mana ability activated while another ability's cost is paid may give up the source that
    /// ability still has to tap or sacrifice, so the cost is left with nothing to pay it with
    /// (CR 118.3, 601.2g broken).
    OuterSourceOffered,
    /// The source an ability only sacrifices for its cost cannot be tapped for the mana that
    /// pays for that ability (CR 601.2g, 601.2h, 602.2b broken).
    TapBeforeSacrificeRefused,
    /// The payment window lists a mana ability whose only object to give up is that source: it is
    /// listed, and taking it changes nothing (CR 118.3 broken).
    OuterSourceCounted,
    /// That source is always tapped for a cost that can take it, also when the one source that
    /// pays then has nothing else to tap (CR 601.2g, 602.2b broken).
    SacrificedAlwaysTapped,
    /// That source may be tapped for mana also when the ability's own cost taps a creature, and
    /// the ability is offered though the mana takes every creature that cost could tap
    /// (CR 118.3, 602.2b broken).
    OuterTapLegUnread,
    /// The question which creature to tap lists that source also when its own mana is needed
    /// (CR 118.3, 601.2g broken).
    GivenSourceUnjudged,
    /// The window lists that source's own mana also when another source must tap it
    /// (CR 118.3, 601.2g broken).
    GivenSourceManaListed,
    /// The window lists that source's own mana also when tapping it costs the life its ability
    /// still has to pay (CR 119.4, 601.2g broken).
    GivenSourceLossUnread,
    /// A source's other ability is hidden because one of its abilities may tap that source, though
    /// the window lists it while the source is kept (CR 601.2g broken).
    LoneSiblingHidden,
    /// The window offers no way out of a payment that can no longer be made, because the walk counts
    /// enough mana and nothing asks what else is due (CR 601.2h, 734.1 broken).
    LostPaymentNotLeft,
    /// Automatic payment lets the first cost that taps a creature have it, also where another
    /// source needs it (CR 118.3, 601.2g broken).
    FirstTapTakesTheCreature,
    /// A cost that sacrifices its source counts as paid when the source is gone by then
    /// (CR 118.3, 602.2b broken).
    GoneSourceIsFree,
    /// A payment window lists a mana ability that only the sacrifice of its own source could pay,
    /// though the cost the window pays still has to give that source up (CR 118.3 broken).
    KeptSourceFed,
    /// A payment inside a payment keeps what the ability next to it needs, and not what the play
    /// around both needs (CR 118.3, 601.2g broken).
    OuterPaymentForgotten,
    /// A payment inside a payment does not count what the play around both still gives up for a
    /// condition or a cost reduction (CR 602.5b, 601.2f broken).
    OuterSourceCountsForNothing,
    /// A payment inside a payment gives up a creature that is tapped for convoke further out
    /// (CR 601.2g, 118.3 broken).
    OuterTapForgotten,
    /// A permanent tapped for convoke does not count for a condition or a cost reduction of a mana
    /// ability in the same payment (CR 602.5b, 601.2f, 702.51a broken).
    TapPaidCountsForNothing,
    /// The payment of a mana ability inside a spell's payment lists the own sacrifice of a creature
    /// that the spell tapped for convoke (CR 601.2g, 601.2h broken).
    TapPaidSourceGivenUpInside,
    /// A payment window that cannot be paid lists no way to give up (CR 601.2g broken).
    WayOutHidden,
    /// A source that a cost gives up as "this" is not tapped first for "tap a creature" in the same
    /// cost (CR 601.2h, 602.2b broken).
    OwnSourceNeverTappedFirst,
    /// Such a source is tapped first only where its player has no other creature, also when the mana
    /// needs the other one (CR 601.2h, 602.2b broken).
    OwnSourceTappedOnlyAlone,
    /// The listing counts the creatures an ability's own cost has to tap as mana too, when it can do
    /// without each of them alone (CR 118.3, 602.2b broken).
    OwnTapLegUnreserved,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::OuterSourceOffered, "outer-source-offered"),
    (M::TapBeforeSacrificeRefused, "outer-source-never-tapped"),
    (M::OuterSourceCounted, "outer-source-counted"),
    (M::SacrificedAlwaysTapped, "outer-source-always-a-helper"),
    (M::OuterTapLegUnread, "outer-tap-leg-unread"),
    (M::GivenSourceUnjudged, "tap-pick-given-source-unjudged"),
    (M::GivenSourceManaListed, "pay-window-given-source-unjudged"),
    (M::GivenSourceLossUnread, "pay-window-given-source-loss-unread"),
    (M::LoneSiblingHidden, "pay-window-lone-sibling-hidden"),
    (M::LostPaymentNotLeft, "pay-window-lost-payment-not-left"),
    (M::FirstTapTakesTheCreature, "autopay-given-source-unplanned"),
    (M::GoneSourceIsFree, "cost-of-a-gone-source-is-free"),
    (M::KeptSourceFed, "sac-fed-filter-of-a-kept-source"),
    (M::OuterPaymentForgotten, "outer-source-one-payment-deep"),
    (M::OuterSourceCountsForNothing, "outer-source-counts-for-nothing"),
    (M::OuterTapForgotten, "convoke-spent-one-payment-deep"),
    (M::TapPaidCountsForNothing, "tap-paid-counts-for-nothing"),
    (M::TapPaidSourceGivenUpInside, "tap-paid-source-given-up-inside"),
    (M::WayOutHidden, "pay-window-no-way-out"),
    (M::OwnSourceNeverTappedFirst, "own-source-never-tapped-first"),
    (M::OwnSourceTappedOnlyAlone, "own-source-tapped-only-alone"),
    (M::OwnTapLegUnreserved, "act-tap-leg-unreserved"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OuterSourceOffered,
        &["118.3"],
        &["a-real-mana-ability-sacrifices-another-object-than-the-source-it-pays-for"],
    ),
    (
        M::OuterSourceCounted,
        &["118.3"],
        &[
            "a-real-mana-ability-cannot-sacrifice-the-source-it-pays-for",
            "a-mana-ability-cannot-tap-the-source-it-pays-for",
        ],
    ),
    (
        M::TapBeforeSacrificeRefused,
        &["602.2b"],
        &["an-artifact-is-tapped-for-the-mana-of-its-own-ability-and-then-sacrificed"],
    ),
    (
        M::SacrificedAlwaysTapped,
        &["602.2b"],
        &["a-creature-that-is-sacrificed-does-not-take-the-one-tap-that-pays"],
    ),
    (
        M::OuterTapLegUnread,
        &["602.2b"],
        &["a-source-that-is-sacrificed-first-is-not-tapped-for-the-mana-of-a-cost-that-taps-too"],
    ),
    (
        M::GivenSourceUnjudged,
        &["601.2g"],
        &[
            "a-creature-to-be-sacrificed-is-not-listed-to-tap-while-its-own-mana-is-needed",
            "the-creature-whose-own-mana-is-needed-is-not-tapped-beside-an-ability-that-cannot-help",
        ],
    ),
    (
        M::GivenSourceManaListed,
        &["601.2g"],
        &[
            "a-creature-to-be-sacrificed-is-not-listed-for-its-mana-while-another-must-tap-it",
            "a-land-is-not-tapped-for-the-mana-that-leaves-its-ability-to-be-sacrificed-for-unpaid",
            "the-second-of-two-lands-with-the-same-two-auras-in-another-order-lists-only-the-mana-that-pays",
        ],
    ),
    (
        M::GivenSourceLossUnread,
        &["601.2g"],
        &["a-creature-to-be-sacrificed-is-not-tapped-for-mana-that-costs-the-life-its-ability-pays"],
    ),
    (
        M::LoneSiblingHidden,
        &["601.2g"],
        &["a-land-is-still-listed-for-its-own-mana-beside-an-ability-that-taps-the-creature-to-be-sacrificed"],
    ),
    (
        M::LostPaymentNotLeft,
        &["602.2b"],
        &["an-ability-whose-creature-to-sacrifice-went-for-mana-can-be-given-up"],
    ),
    (
        M::FirstTapTakesTheCreature,
        &["601.2g"],
        &["the-payer-taps-the-source-that-pays-and-leaves-the-one-that-does-not"],
    ),
    (
        M::GoneSourceIsFree,
        &["118.3", "602.2b"],
        &["an-ability-whose-source-is-gone-before-it-is-sacrificed-is-taken-back"],
    ),
    (
        M::KeptSourceFed,
        &["118.3"],
        &["a-source-the-cost-gives-up-does-not-pay-for-its-own-mana-ability"],
    ),
    (
        M::OuterPaymentForgotten,
        &["118.3", "601.2g"],
        &["a-payment-inside-a-payment-does-not-give-up-the-outer-source"],
    ),
    (
        M::OuterSourceCountsForNothing,
        &["602.5", "601.2f"],
        &[
            "a-condition-counts-the-source-that-the-play-around-the-payment-gives-up",
            "a-cost-reduction-counts-the-source-that-the-play-around-the-payment-gives-up",
        ],
    ),
    (
        M::OuterTapForgotten,
        &["118.3", "601.2g"],
        &["a-creature-tapped-for-convoke-is-not-given-up-two-payments-further-in"],
    ),
    (
        M::TapPaidCountsForNothing,
        &["602.5", "601.2f"],
        &[
            "a-condition-counts-a-creature-that-convoke-tapped",
            "a-cost-reduction-counts-a-creature-that-convoke-tapped",
        ],
    ),
    (
        M::TapPaidSourceGivenUpInside,
        &["601.2g"],
        &["a-creature-that-convoke-tapped-is-not-sacrificed-for-a-mana-ability-inside-that-payment"],
    ),
    (
        M::WayOutHidden,
        &["601.2g"],
        &["a-payment-is-given-up-after-the-creature-that-makes-the-other-colour-was-sacrificed-for-mana"],
    ),
    (
        M::OwnSourceNeverTappedFirst,
        &["602.2b"],
        &[
            "a-creature-its-own-ability-sacrifices-is-first-tapped-for-that-cost",
            "a-source-is-tapped-for-its-own-sacrifice-cost-once-the-other-creature-is-tapped",
            "a-source-is-tapped-for-its-own-sacrifice-cost-once-the-other-creature-makes-the-mana",
        ],
    ),
    (
        M::OwnSourceTappedOnlyAlone,
        &["602.2b"],
        &["a-source-is-tapped-for-its-own-sacrifice-cost-once-the-other-creature-makes-the-mana"],
    ),
    (
        M::OwnTapLegUnreserved,
        &["118.3"],
        &[
            "two-creatures-that-make-the-mana-are-not-tapped-for-the-cost-too",
            "a-creature-sacrificed-for-mana-is-not-tapped-for-the-cost",
            "a-creature-is-not-counted-for-two-taps",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OuterSourceOffered, "gx-core::control::activate::costs"),
    (M::OuterSourceCounted, "gx-core::control::activate::costs"),
    (M::TapBeforeSacrificeRefused, "gx-core::control::activate::costs"),
    (M::SacrificedAlwaysTapped, "gx-core::control::activate::costs"),
    (M::OuterTapLegUnread, "gx-core::control::activate::costs"),
    (M::GivenSourceUnjudged, "gx-core::control::activate::tap_cost::given"),
    (M::GivenSourceManaListed, "gx-core::control::activate::tap_cost::given"),
    (M::GivenSourceLossUnread, "gx-core::control::activate::tap_cost::given"),
    (M::LoneSiblingHidden, "gx-core::control::activate::sacrifice"),
    (M::LostPaymentNotLeft, "gx-core::control::question::ask"),
    (M::FirstTapTakesTheCreature, "gx-core::control::activate::tap_cost::given"),
    (M::GoneSourceIsFree, "gx-core::control::activate::costs"),
    (M::KeptSourceFed, "gx-core::control::activate::afford"),
    (M::OuterPaymentForgotten, "gx-core::control::activate::costs"),
    (M::OuterSourceCountsForNothing, "gx-core::control::activate::costs"),
    (M::OuterTapForgotten, "gx-core::control::cast::convoke"),
    (M::TapPaidCountsForNothing, "gx-core::control::activate::costs"),
    (M::TapPaidSourceGivenUpInside, "gx-core::control::activate"),
    (M::WayOutHidden, "gx-core::control::pay"),
    (M::OwnSourceNeverTappedFirst, "gx-core::control::activate::costs"),
    (M::OwnSourceTappedOnlyAlone, "gx-core::control::question"),
    (M::OwnTapLegUnreserved, "gx-core::control::activate::afford::spared"),
];
