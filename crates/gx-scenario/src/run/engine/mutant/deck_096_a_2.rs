// group: Deck096A2 + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::deck_096_a_2`: wrong engines for the
//! shapes of deck list 096 (#5159) that a boast cost reduction, a planeswalker's
//! emblem of two abilities and a supertype change need. Each is an engine point
//! behind `gx_state::mutant::on("name")` (`POINTS`) or a toggle (`toggle`, read
//! by `cr_compile`'s `later_toggle`). Debug builds only.

group! {
    Deck096A2;
    /// An emblem made with two abilities keeps only the first (wrong, CR 114.1).
    EmblemKeepsFirstAbility,
    /// A change of the card types erases the supertypes too (wrong, CR 205.4b).
    SetTypesErasesSupertypes,
    /// A boast cost reduction per permanent takes off its amount once (wrong,
    /// CR 601.2f, 118.7).
    BoastReductionNotCounted,
    /// A boast cost reduction never applies (wrong, CR 601.2f, 118.7).
    BoastReductionIgnored,
    /// Of two rules about players in one static ability the second is lost (wrong, CR 604.1, 601.3e).
    SecondPlayerRuleLost,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SetTypesErasesSupertypes, "set-types-erases-supertypes"),
    (M::BoastReductionIgnored, "boast-reduction-ignored"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EmblemKeepsFirstAbility,
        &["114.1"],
        &["a-real-planeswalker-becomes-a-legendary-dragon-and-makes-an-emblem"],
    ),
    (
        M::SetTypesErasesSupertypes,
        &["205.4b"],
        &["a-real-planeswalker-becomes-a-legendary-dragon-and-makes-an-emblem"],
    ),
    (
        M::BoastReductionNotCounted,
        &["702.142a"],
        &["a-real-boast-cost-is-reduced-by-the-dragons-its-controller-has"],
    ),
    (
        M::BoastReductionIgnored,
        &["601.2f"],
        &["a-real-boast-cost-is-reduced-by-the-dragons-its-controller-has"],
    ),
    (
        M::SecondPlayerRuleLost,
        &["601.3e", "601.3"],
        &[
            "a-real-permanent-discounts-sorceries-and-gives-them-flash",
            "a-real-limit-of-one-spell-a-turn-stands-beside-play-from-a-graveyard",
        ],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EmblemKeepsFirstAbility, "gx-front::lower::lanes::emblem"),
    (M::SetTypesErasesSupertypes, "gx-view::chars"),
    (M::BoastReductionNotCounted, "gx-front::lower::player_rule"),
    (M::BoastReductionIgnored, "gx-core::control::activate"),
    (M::SecondPlayerRuleLost, "gx-front::lower::player_rule"),
];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::EmblemKeepsFirstAbility => Some("emblem-keeps-first-ability"),
        M::BoastReductionNotCounted => Some("boast-reduction-not-counted"),
        M::SecondPlayerRuleLost => Some("second-player-rule-lost"),
        M::SetTypesErasesSupertypes | M::BoastReductionIgnored => None,
    }
}
