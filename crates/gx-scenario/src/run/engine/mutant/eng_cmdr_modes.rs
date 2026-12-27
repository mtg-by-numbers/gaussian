// group: EngCmdrModes + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_cmdr_modes`: the engine point of a
//! spell or trigger whose count of modes a condition decides, such as a commander
//! under its controller's control (CR 700.2, 603.3c, 903.3; docs/hld/16-scenarios.md, "Engine points").

group! {
    EngCmdrModes;
    /// The condition always holds, so every caster may choose both modes, with or
    /// without a commander under their control (wrong, CR 700.2, 903.3).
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
    &["700.2a", "603.3c"],
    &[
        "a-commander-another-player-controls-does-not-offer-a-second-mode",
        "a-real-spell-whose-condition-fails-as-it-is-cast-chooses-one-mode",
        "a-real-trigger-whose-condition-fails-chooses-one-mode",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::CommanderModesIgnoreCommander,
    "gx-core::control::cast::modes",
)];
