// group: FollowsEdgesD + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::follows_edges_d`: an edge mutant for a
//! switch-off-only `follows` id (issue #3481, combat batch: CR 510.4). It
//! keeps the first-strike step and breaks one boundary of it, behind
//! `gx_state::mutant::on("name")` (`CoreEngine` turns the `POINTS` name on for
//! each engine call; a debug build only).

use super::hooks::Hooks;

group! {
    FollowsEdgesD;
    /// A creature with first strike but not double strike also deals damage in
    /// the regular combat damage step, after the first-strike step (CR 510.4
    /// broken on the second-step edge).
    FirstStrikeDealsAgain,
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[(M::FirstStrikeDealsAgain, "first-strike-deals-again")];

/// No rule-wide rows: the edge mutant is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped edge mutants: CR ids and the scenario stems each kills on an
/// `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FirstStrikeDealsAgain,
        &["510.4"],
        &["a-real-first-striker-deals-damage-only-in-the-first-step"],
    ),
    // The printed-twice scenario: a first striker that deals damage again is
    // first strike read wrong (CR 702.7).
    (
        M::FirstStrikeDealsAgain,
        &["702.7"],
        &["first-strike-twice-strikes-once"],
    ),
];

/// The module each edge mutant breaks.
pub const HOMES: &[(M, &str)] = &[(M::FirstStrikeDealsAgain, "gx-core::control::combat::damage")];

impl Hooks for M {}
