// group: EngGrantedChoice + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_granted_choice`: engine points for an
//! "as it enters" choice a permanent grants (riot, read ahead; CR 113.10,
//! 614.1c, 614.12). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngGrantedChoice;
    /// A granted choice reaches the objects of every seat, not only those the
    /// granter's controller puts onto the battlefield (wrong, CR 614.1c, 113.10).
    GrantedChoiceAnySeat,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::GrantedChoiceAnySeat, "granted-choice-any-seat"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::GrantedChoiceAnySeat,
        &["702.155a", "614.1c"],
        &["a-real-read-ahead-granter-gives-it-only-to-its-controllers-sagas"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::GrantedChoiceAnySeat, "gx-core::act::entering::grant"),
];
