// group: ScnFirstUpkeep + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::scn_first_upkeep`: the wrong compile of
//! a scenario's own card table for the trigger word `first-upkeep`, "at the
//! beginning of your first upkeep" (CR 503.1, 603.2, 500.1): a branch in
//! `run::engine::program::cr2_turns::link`, taken while the table of a
//! stand-in scenario is built.

group! {
    ScnFirstUpkeep;
    /// The row tests nothing, so the trigger fires at every upkeep of the
    /// player, not only the first (wrong, CR 503.1).
    FirstUpkeepIsEveryUpkeep,
}

const OWN: &str =
    "a-commanders-first-upkeep-trigger-fires-once-for-each-owner-from-the-command-zone";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] =
    &[(M::FirstUpkeepIsEveryUpkeep, &["503.1"], &[OWN])];

pub const HOMES: &[(M, &str)] = &[(
    M::FirstUpkeepIsEveryUpkeep,
    "gx-scenario::run::engine::program::cr2_turns",
)];
