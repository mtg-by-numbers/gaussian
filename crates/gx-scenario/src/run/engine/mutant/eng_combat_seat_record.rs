// group: EngCombatSeatRecord + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_combat_seat_record`: the engine point for the
//! per-turn record of combat damage to a player, written with its damage row (CR 510.2,
//! 120.3a; #6576). Compiled in a debug build only.

group! {
    EngCombatSeatRecord;
    /// A combat damage row to a player writes no record of it (wrong, CR 120.4).
    CombatSeatNeverRecorded,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::CombatSeatNeverRecorded, "combat-seat-never-recorded")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::CombatSeatNeverRecorded,
    &["120.4"],
    &["combat-damage-partly-prevented-is-recorded-as-dealt"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::CombatSeatNeverRecorded, "gx-core::act")];
