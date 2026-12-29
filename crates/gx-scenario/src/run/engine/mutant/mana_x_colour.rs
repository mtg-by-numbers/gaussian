// group: ManaXColour + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::mana_x_colour`: wrong engines for "spend only mana of a colour on X" (CR
//! 107.3a, 106.6).

group! {
    ManaXColour;
    /// Any mana pays for an X that only mana of one colour may be spent on (wrong, CR 107.3a).
    AnyPays,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::AnyPays, "x-of-one-colour-is-any")];

/// The toggle a wrong compile turns on in `gx_compile::toggle`; an engine point has none.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::AnyPays => None,
    }
}

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AnyPays,
        &["107.3a"],
        &[
            "a-real-dragons-x-is-paid-with-red-mana-of-lands",
            "a-real-pestilence-takes-only-black-mana-for-its-x",
            "a-real-pestilence-with-no-black-mana-is-activated-for-zero",
        ],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AnyPays, "gx-core::control::activate"),
];
