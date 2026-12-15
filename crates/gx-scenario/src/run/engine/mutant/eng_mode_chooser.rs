// group: EngModeChooser + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_mode_chooser`: the engine point of
//! a spell whose modes another player chooses (CR 700.2e;
//! docs/hld/16-scenarios.md, "Engine points").

group! {
    EngModeChooser;
    /// The caster chooses the modes, and no seat pick is asked, whoever the
    /// spell says chooses (wrong, CR 700.2e).
    ModeChooserIsController,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::ModeChooserIsController, "mode-chooser-is-controller")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ModeChooserIsController,
    &["700.2e"],
    &[
        "another-player-chooses-the-mode-and-the-caster-picks-which",
        "a-real-opponent-chooses-the-mode-of-a-sorcery-that-the-caster-picks-the-player-for",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::ModeChooserIsController,
    "gx-core::control::cast::modes::chooser",
)];
