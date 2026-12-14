// group: EngLandHistory + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_land_history`: a wrong engine for the
//! this-turn count of lands a player played (CR 305.1, 500.4). The variant
//! turns on a cold `gx_state::mutant::on` point in `gx-core`. Compiled in a
//! debug build only.

group! {
    EngLandHistory;
    /// The lands every seat played are counted for the seat asked (CR 500.4).
    LandsPlayedEverySeat,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::LandsPlayedEverySeat, "lands-played-every-seat")];

/// No engine point is rule-wide: it is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::LandsPlayedEverySeat,
    &["605.1"],
    &["a-real-land-adds-black-instead-once-a-land-was-played"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::LandsPlayedEverySeat, "gx-core::exec::tally")];
