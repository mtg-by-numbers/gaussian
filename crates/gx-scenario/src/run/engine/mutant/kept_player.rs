// group: KeptPlayer + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::kept_player`: the engine point for a player a permanent keeps
//! (`gx-core::chosen::value`; CR 607.2d, 614.12). A one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    KeptPlayer;
    /// "The chosen player" is the controller of the permanent that chose (wrong, CR 607.2d).
    ChosenPlayerIsController,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::ChosenPlayerIsController, "chosen-player-is-controller")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ChosenPlayerIsController,
    &["607.2d", "607.5a", "800.4"],
    &[
        "a-chosen-player-who-left-is-nobody",
        "a-copy-has-no-chosen-player-to-name",
        "the-player-chosen-as-it-enters-is-the-one-its-ability-names",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::ChosenPlayerIsController, "gx-core::chosen::value")];
