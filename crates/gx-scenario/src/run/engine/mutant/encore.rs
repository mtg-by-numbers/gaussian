// group: Encore + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::encore`: wrong engines of encore (CR 702.141a).

group! {
    Encore;
    /// A token has no requirement to attack its opponent (wrong, CR 702.141a).
    TokenAttacksAnybody,
    /// Encore makes one token, not one for each opponent (wrong, CR 702.141a).
    OneTokenOnly,
    /// The tokens are never sacrificed (wrong, CR 702.141a).
    TokensStayInPlay,
    /// Each token is paired with the next opponent in the order made, so the
    /// copies a token doubler adds read another seat (wrong, CR 702.141a, 614.1a).
    PairsByPosition,
}

const ATTACKS: &str = "a-real-encore-card-makes-a-hasty-token-for-each-opponent-that-must-attack-it";
const DOUBLED: &str =
    "encore-with-a-token-doubler-sends-each-extra-copy-at-its-original-opponent";
const SAC: &str = "a-real-encore-card-activated-after-combat-makes-tokens-that-are-sacrificed";

pub const POINTS: &[(M, &str)] = &[(M::TokenAttacksAnybody, "encore-attacks-anybody")];

pub const ALL: &[(M, &[&str])] = &[];

pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::TokenAttacksAnybody, &["702.141a"], &[ATTACKS]),
    (M::OneTokenOnly, &["702.141a"], &[ATTACKS]),
    (M::TokensStayInPlay, &["702.141a"], &[SAC]),
    (M::PairsByPosition, &["702.141a", "614.1a"], &[DOUBLED]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::TokenAttacksAnybody, "gx-core::control::combat::require"),
    (M::OneTokenOnly, "gx-compile::mech::encore"),
    (M::TokensStayInPlay, "gx-compile::mech::encore"),
    (M::PairsByPosition, "gx-compile::mech::encore"),
];

/// The wrong-compile toggle of a variant (`None` for an engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::TokenAttacksAnybody => None,
        M::OneTokenOnly => Some("encore-one-token"),
        M::TokensStayInPlay => Some("encore-tokens-stay"),
        M::PairsByPosition => Some("encore-pairs-by-position"),
    }
}
