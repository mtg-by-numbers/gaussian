// group: EngCmdrModes + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_cmdr_modes`: the engine point of a
//! spell that may choose both modes while its caster controls a commander
//! (CR 700.2, 903.3; docs/hld/16-scenarios.md, "Engine points").

group! {
    EngCmdrModes;
    /// Every caster may choose both modes, with or without a commander under
    /// their control (wrong, CR 700.2, 903.3).
    CommanderModesIgnoreCommander,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::CommanderModesIgnoreCommander,
    "commander-modes-ignore-commander",
)];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::CommanderModesIgnoreCommander,
    &["700.2a"],
    &["a-commander-another-player-controls-does-not-offer-a-second-mode"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::CommanderModesIgnoreCommander,
    "gx-core::control::cast::modes",
)];
