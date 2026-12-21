// group: EngSortE2 + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_sort_e2`: engine points for rules of
//! CR 700 to 717, each a one-line wrong branch behind `gx_state::mutant::on`
//! (docs/hld/16-scenarios.md, "Engine points"). Debug builds only.

group! {
    EngSortE2;
    /// Devotion reads each permanent's own printed card and so leaves out the
    /// cost a copy effect gave it (CR 700.5a, 707.2).
    DevotionBeforeCopy,
    /// A sacrifice that names "that creature" is let go when the object has
    /// stopped being a creature by then (CR 700.7).
    SacrificeNeedsACreature,
    /// A scan for the permanents a seat controls also takes that seat's cards
    /// of other zones, so an outlaw card in a graveyard counts (CR 700.12a).
    PermanentScanTakesOtherZones,
    /// A resolving routine pauses at each draw for the 0-toughness check, so
    /// a creature that is 0/0 for a moment dies (CR 704.4).
    StateActionsBetweenInstructions,
    /// A card with an Adventure counts for two in a hand-size count, once for
    /// each set of characteristics (CR 716.2c).
    AdventurerCountsAsTwoCards,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DevotionBeforeCopy, "devotion-before-copy"),
    (M::SacrificeNeedsACreature, "sacrifice-that-needs-a-creature"),
    (M::PermanentScanTakesOtherZones, "permanent-scan-takes-other-zones"),
    (M::StateActionsBetweenInstructions, "state-actions-between-instructions"),
    (M::AdventurerCountsAsTwoCards, "adventurer-counts-as-two-cards"),
];

/// None is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// CR ids and the scenario stems each point must fail on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DevotionBeforeCopy,
        &["700.5a"],
        &[
            "a-real-devotion-counts-the-cost-a-copy-took",
            "a-real-devotion-cost-reduction-counts-the-cost-a-copy-took",
        ],
    ),
    (
        M::SacrificeNeedsACreature,
        &["700.7"],
        &["a-real-sacrifice-names-a-creature-that-is-one-no-longer"],
    ),
    (
        M::PermanentScanTakesOtherZones,
        &["700.12a"],
        &["a-real-outlaw-check-counts-only-outlaw-permanents-you-control"],
    ),
    (
        M::StateActionsBetweenInstructions,
        &["704.4"],
        &["a-real-hand-size-creature-survives-the-wheel-that-empties-the-hand-for-a-moment"],
    ),
    (
        M::AdventurerCountsAsTwoCards,
        &["716.2c"],
        &["a-real-adventurer-in-hand-is-one-card-in-the-count"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DevotionBeforeCopy, "gx-view::chars::devotion"),
    (M::SacrificeNeedsACreature, "gx-core::exec::zone_move"),
    (M::PermanentScanTakesOtherZones, "gx-core::trigger::cond"),
    (M::StateActionsBetweenInstructions, "gx-core::exec::mid_sba"),
    (M::AdventurerCountsAsTwoCards, "gx-view::chars::scope::count"),
];
