// group: EngDayNight + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_daynight`: engine points for day and
//! night (CR 732; `docs/rules/731-732-merge-day-night.md`). A variant is a
//! one-line wrong branch in the engine behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngDayNight;
    /// Day becoming night leaves it day (CR 732.1a).
    NightWrittenAsDay,
    /// One spell last turn is taken for none, so day turns to night (CR 732.2a).
    DayTurnsAtOneSpell,
    /// The check forgets the previous turn's spells, so night never turns to day (CR 732.2b).
    NightIgnoresPreviousTurn,
    /// A game that is neither day nor night is checked as day (CR 732.1, 732.2c).
    NeitherTurnsNight,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::NightWrittenAsDay, "night-written-as-day"),
    (M::DayTurnsAtOneSpell, "day-turns-at-one-spell"),
    (M::NightIgnoresPreviousTurn, "night-ignores-previous-turn"),
    (M::NeitherTurnsNight, "neither-turns-night"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::NightWrittenAsDay,
        &["732.1a"],
        &["day-becomes-night-when-the-previous-active-seat-cast-no-spell"],
    ),
    (
        M::DayTurnsAtOneSpell,
        &["732.2a"],
        &["day-stays-day-when-the-previous-active-seat-cast-one-spell"],
    ),
    (
        M::NightIgnoresPreviousTurn,
        &["732.2", "732.2b"],
        &["night-becomes-day-when-the-previous-active-seat-cast-two-spells"],
    ),
    (
        M::NeitherTurnsNight,
        &["732.1"],
        &["neither-day-nor-night-is-left-alone-by-the-untap-step"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::NightWrittenAsDay, "gx-state::event::emit::faces"),
    (M::DayTurnsAtOneSpell, "gx-core::control::daynight"),
    (M::NightIgnoresPreviousTurn, "gx-core::control::daynight"),
    (M::NeitherTurnsNight, "gx-core::control::daynight"),
];
