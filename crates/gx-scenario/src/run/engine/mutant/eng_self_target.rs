// group: EngSelfTarget + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_self_target`: the engine point for
//! the candidate list of a spell's targets (CR 115.5). A variant is a one-line
//! wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngSelfTarget;
    /// A spell's target candidates keep the spell itself, so a spell may be
    /// offered as its own target (CR 115.5).
    SelfTargetOffered,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::SelfTargetOffered, "self-target-offered")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] =
    &[(
        M::SelfTargetOffered,
        &["115.5"],
        &[
            "a-spell-is-not-its-own-target",
            "a-real-ability-that-copies-abilities-is-not-its-own-target",
        ],
    )];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::SelfTargetOffered, "gx-core::control::cast::candidates")];
