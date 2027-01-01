// group: CombatSkip + HOMES + SCOPED + POINTS
//! Engine points: the combat phases that an effect has a player skip for a time (CR 500.11, 611.2a, 614.10),
//! behind `gx_state::mutant::on("name")` in a debug build (docs/hld/16-scenarios.md, "Engine points").

group! {
    CombatSkip;
    /// A skip of the next combat phase skips each one (wrong, CR 614.10).
    NextCombatSkipIsKept,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::NextCombatSkipIsKept, "next-combat-skip-is-kept"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::NextCombatSkipIsKept,
        &["614.10"],
        &["a-real-instant-skips-only-the-next-combat-phase-of-this-turn"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::NextCombatSkipIsKept, "gx-core::control::turn"),
];
