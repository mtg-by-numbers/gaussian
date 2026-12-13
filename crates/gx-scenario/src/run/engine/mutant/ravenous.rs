// group: TriggerCastX + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::ravenous`: the wrong engine of an enters
//! trigger that reads the X its spell was cast with (CR 107.3m, 702.156a,
//! #4969). The wrong lowerings of ravenous itself are in `enter_counters`.
//! The engine point is one in `gx-core` behind `gx_state::mutant::on("name")`
//! (`POINTS`). Compiled in a debug build only.

group! {
    TriggerCastX;
    /// An enters trigger reads an X of 0, not the X its spell was cast with
    /// (wrong, CR 107.3m). Engine point `trigger-cast-x-reads-zero` in
    /// `gx-core::trigger::cond::arms`.
    TriggerCastXReadsZero,
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[(M::TriggerCastXReadsZero, "trigger-cast-x-reads-zero")];

/// No wrong engine is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill on an `[expect]`
/// fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::TriggerCastXReadsZero,
    &["702.156a"],
    &["a-real-ravenous-creature-cast-with-five-draws-a-card"],
)];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[(M::TriggerCastXReadsZero, "gx-core::trigger::cond::arms")];
