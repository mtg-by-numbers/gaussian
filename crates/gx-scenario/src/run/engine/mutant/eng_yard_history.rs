// group: EngYardHistory + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_yard_history`: wrong engines for the
//! this-turn history of a graveyard's use: a spell cast from a graveyard (CR
//! 601.2a) and an ability of a card in a graveyard activated (CR 602.2),
//! counted for the player who did it (CR 500.4). Each variant turns on a cold
//! `gx_state::mutant::on` point in `gx-core`, . Compiled in
//! a debug build only.

group! {
    EngYardHistory;
    /// A spell cast from a graveyard is not counted (CR 601.2a).
    CastUntallied,
    /// An ability activated from a graveyard is not counted (CR 602.2).
    ActivationUntallied,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CastUntallied, "yard-cast-untallied"),
    (M::ActivationUntallied, "yard-activation-untallied"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CastUntallied,
        &["601.1"],
        &["a-real-end-step-draw-asks-for-a-spell-cast-from-a-graveyard"],
    ),
    (
        M::ActivationUntallied,
        &["602.1c"],
        &["a-real-end-step-draw-asks-for-an-ability-activated-from-a-graveyard"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CastUntallied, "gx-core::act::tally"),
    (M::ActivationUntallied, "gx-core::control::activate::stages"),
];
