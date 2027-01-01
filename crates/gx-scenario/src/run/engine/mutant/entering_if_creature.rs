// group: EnteringIfCreature + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::entering_if_creature`: wrong handling of
//! "if it's a creature" on an entering continuous effect over a returned card
//! (CR 608.2c, 611.2e, 614.12, 205.3d).

group! {
    EnteringIfCreature;
    /// "If it's a creature" on an entering effect over a returned permanent is
    /// ignored, attaching the effect unconditionally (wrong, CR 608.2c, 611.2e).
    EnteringIfCreatureIgnored,
}

/// No engine point here: the test itself is `gx-core::act::entering::when`'s (`enters_when`).
pub const POINTS: &[(M, &str)] = &[];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill on `[expect]`.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EnteringIfCreatureIgnored,
        &["611.2e"],
        &[
            "a-returned-vehicle-that-died-crewed-is-not-a-zombie-when-crewed-again",
            "a-returned-god-without-devotion-is-not-a-zombie-when-devotion-rises",
            "a-returned-vehicle-and-a-returned-creature-are-judged-each-on-its-own",
        ],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[(M::EnteringIfCreatureIgnored, "gx-compile::routine::entering")];

/// The wrong-compile toggle a variant turns on while the oracle card table is
/// built.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::EnteringIfCreatureIgnored => Some("entering-if-creature-ignored"),
    }
}
