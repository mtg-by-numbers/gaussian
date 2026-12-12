//! `gx-scenario::run::engine::mutant::eng_paid_record`: the engine point for
//! the `RECORD_PAID` leg writing the paid card's or tapped creature's number
//! as X (CR 400.7j). Compiled in a debug build only.

group! {
    EngPaidRecord;
    /// The `RECORD_PAID` leg writes nothing: X stays 0 (CR 400.7j).
    RecordPaidDropped,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::RecordPaidDropped, "record-paid-dropped")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::RecordPaidDropped,
    &["400.7j", "702.184a"],
    &[
        "x-is-the-paid-cards-or-tapped-creatures-number",
        "station-puts-the-tapped-creatures-power-as-charge-counters",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::RecordPaidDropped,
    "gx-core::control::activate::costs::power_x",
)];
