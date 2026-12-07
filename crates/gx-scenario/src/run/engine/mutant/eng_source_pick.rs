//! `gx-scenario::run::engine::mutant::eng_source_pick`: the engine point for
//! the choice of a source of damage (CR 120.7, 609.7a). A variant is a
//! one-line wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    EngSourcePick;
    /// The pick offers only permanents: a spell on the stack and an object of
    /// the command zone are no choice of a source (CR 120.7, 609.7a).
    SourcePickBattlefieldOnly,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::SourcePickBattlefieldOnly, "source-pick-battlefield-only")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::SourcePickBattlefieldOnly,
    &["609.7a", "120.7"],
    &[
        "a-source-of-damage-may-be-a-spell-on-the-stack",
        "a-source-of-damage-may-be-an-object-of-the-command-zone",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::SourcePickBattlefieldOnly, "gx-core::control::choose::mixed")];
