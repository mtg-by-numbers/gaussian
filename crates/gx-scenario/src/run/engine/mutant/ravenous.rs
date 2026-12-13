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
    /// An enters trigger reads the X of its live source as it resolves, not
    /// the X kept as it triggered (wrong, CR 107.3m, 113.7a). Engine point
    /// `trigger-cast-x-read-live` in `gx-core::control::resolve`.
    TriggerCastXReadLive,
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TriggerCastXReadsZero, "trigger-cast-x-reads-zero"),
    (M::TriggerCastXReadLive, "trigger-cast-x-read-live"),
];

/// No wrong engine is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill on an `[expect]`
/// fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TriggerCastXReadsZero,
        &["702.156a"],
        &["a-real-ravenous-creature-cast-with-five-draws-a-card"],
    ),
    (
        M::TriggerCastXReadLive,
        &["702.156a"],
        &["a-real-ravenous-creature-dies-with-its-trigger-pending-still-draws"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TriggerCastXReadsZero, "gx-core::trigger::cond::arms"),
    (M::TriggerCastXReadLive, "gx-core::control::resolve"),
];
