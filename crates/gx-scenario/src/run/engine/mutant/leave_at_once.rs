// group: LeaveAtOnce + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::leave_at_once`: the engine point for players who leave one right after the
//! other while a batch waits on a choice (`gx-core::control::replace::rebuild`; CR 800.4a). It is a cold wrong
//! branch behind `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md, "Engine points"), compiled in a debug
//! build only.

group! {
    LeaveAtOnce;
    /// What a second leaver's objects were about to do stays in the batch (wrong, CR 800.4a).
    SecondLeaverKeepsItsRows,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::SecondLeaverKeepsItsRows, "second-leaver-keeps-its-rows")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::SecondLeaverKeepsItsRows,
    &["800.4"],
    &["a-bystander-and-then-the-player-who-chooses-a-replacement-leave-at-once"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::SecondLeaverKeepsItsRows, "gx-core::control::replace")];
