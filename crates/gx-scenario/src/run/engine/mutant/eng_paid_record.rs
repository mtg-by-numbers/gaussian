//! `gx-scenario::run::engine::mutant::eng_paid_record`: the engine point for
//! the `RECORD_PAID` leg writing the paid card's or tapped creature's number
//! as X (CR 400.7j), or the tapped creature itself (CR 608.2h). Compiled in a debug build only.

group! {
    EngPaidRecord;
    /// The `RECORD_PAID` leg writes nothing: X stays 0 (CR 400.7j).
    RecordPaidDropped,
    /// The tapped creature is not recorded, only its power as paid: the number
    /// is read at payment, so a pump in response is missed (CR 608.2h); nor is
    /// the card a sacrifice made, so "that card" never returns (CR 608.2k).
    PaidObjectUnrecorded,
    /// The tapped creature that leaves before the ability resolves is not
    /// held: its power is read as it was paid, a pump that resolved before it
    /// died is missed (CR 608.2h, 113.7a).
    PaidObjectLkiDropped,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::RecordPaidDropped, "record-paid-dropped"),
    (M::PaidObjectUnrecorded, "paid-object-unrecorded"),
    (M::PaidObjectLkiDropped, "paid-object-lki-dropped"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::RecordPaidDropped,
        &["400.7j", "702.184a"],
        &[
            "x-is-the-paid-cards-or-tapped-creatures-number",
            "station-puts-the-tapped-creatures-power-as-charge-counters",
            "station-reads-the-tapped-creatures-power-as-it-resolves",
        ],
    ),
    (
        M::PaidObjectUnrecorded,
        &["400.7j", "608.2h", "608.2k", "702.184a"],
        &[
            "station-reads-the-tapped-creatures-power-as-it-resolves",
            "a-creature-sacrificed-as-a-cost-returns-at-the-next-end-step",
            "a-real-activated-ability-creates-an-artifact-token-copy-of-the-exiled-cost-card",
            "a-real-exiled-cost-card-copied-after-leaving-exile-uses-last-known-values",
        ],
    ),
    (
        M::PaidObjectLkiDropped,
        &["608.2h", "702.184a", "707.2"],
        &[
            "station-reads-the-tapped-creatures-power-as-it-resolves",
            "a-real-exiled-cost-card-copied-after-leaving-exile-uses-last-known-values",
            "a-real-skaab-copies-the-zombie-it-sacrificed-a-token-too",
            "a-real-shapeshifter-becomes-the-creature-it-sacrificed-and-keeps-its-ability",
        ],
    ),
    (
        M::PaidObjectLkiDropped,
        &["608.2h"],
        &["a-station-counts-toughness-under-the-rule"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::RecordPaidDropped,
        "gx-core::control::activate::costs::power_x",
    ),
    (
        M::PaidObjectUnrecorded,
        "gx-core::control::activate::costs::power_x",
    ),
    (M::PaidObjectLkiDropped, "gx-core::act::lki"),
];
