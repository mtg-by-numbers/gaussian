//! `gx-scenario::run::engine::mutant::eng_sacrifice`: the engine point for the
//! "whenever you sacrifice a permanent" trigger (CR 701.21a, 603.10a). A variant
//! is a one-line wrong branch behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngSacrifice;
    /// A sacrifice row hears every permanent that leaves the battlefield, not
    /// only the ones sacrificed: a destroyed creature triggers it (CR 701.21a).
    SacrificeHearsAnyLeave,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::SacrificeHearsAnyLeave, "sacrifice-hears-any-leave")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::SacrificeHearsAnyLeave,
    &["603.2"],
    &["a-sacrifice-watcher-hears-a-sacrifice-and-not-a-destroy"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::SacrificeHearsAnyLeave, "gx-core::trigger::program")];
