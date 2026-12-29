// group: SmallLimits + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::small_limits`: wrong engines that stop at the count a face or a choice was once
//! limited to: eight activated abilities (CR 602.1), four subtypes (205.3), eight card types (205.2a).

group! {
    SmallLimits;
    /// The ninth and the tenth ability a permanent prints are never offered (wrong, CR 602.1).
    AbilitiesPastEightUnlisted,
    /// A face has its first four subtypes only (wrong, CR 205.3).
    SubtypesPastFourLost,
    /// The last of nine card types can't be chosen (wrong, CR 205.2a).
    NinthCardTypeNotOffered,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::AbilitiesPastEightUnlisted,
    "abilities-past-eight-unlisted",
)];

/// The toggle a wrong compile turns on in `gx_compile::toggle`; an engine point has none.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::SubtypesPastFourLost => Some("subtypes-past-four-lost"),
        M::NinthCardTypeNotOffered => Some("ninth-card-type-not-offered"),
        M::AbilitiesPastEightUnlisted => None,
    }
}

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AbilitiesPastEightUnlisted,
        &["602.5", "605.1"],
        &[
            "a-real-artifact-with-nine-abilities-offers-each-of-them",
            "a-real-artifact-taps-a-legendary-creature-for-its-last-abilities",
            "a-real-artifact-gives-three-mana-with-three-lands-of-one-name",
        ],
    ),
    (
        M::SubtypesPastFourLost,
        &["205.3"],
        &["a-real-creature-has-all-six-of-its-types"],
    ),
    (
        M::NinthCardTypeNotOffered,
        &["205.2"],
        &["a-real-instant-offers-nine-card-types-and-takes-the-last"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AbilitiesPastEightUnlisted, "gx-view::act_sets"),
    (M::SubtypesPastFourLost, "gx-compile::layout"),
    (M::NinthCardTypeNotOffered, "gx-compile::routine::choose_among"),
];
