//! `gx-scenario::run::engine::mutant::rules_scn_615_rider`: the engine points
//! for a prevention effect's additional effect (CR 615.5). A variant is a
//! one-line wrong branch in `gx-core::replace::rider` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    Rules615Rider;
    /// The rider runs for no prevention: the shield prevents and its
    /// controller gains nothing (wrong, CR 615.5).
    PreventionRiderSkipped,
    /// The rider reads the whole damage event, the prevented part and the
    /// part dealt, not the amount prevented (wrong, CR 615.5).
    PreventionRiderReadsEvent,
    /// The gain goes to the first seat, not the shield's controller (wrong,
    /// CR 615.5, 109.5).
    RiderLifeToFirstSeat,
    /// The rider counts what the shield prevented of the first source only, where two deal damage at once (wrong,
    /// CR 615.5, 615.7).
    SharedShieldGainsOnce,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::PreventionRiderSkipped, "prevention-rider-skipped"),
    (M::PreventionRiderReadsEvent, "prevention-rider-reads-event"),
    (M::RiderLifeToFirstSeat, "prevention-rider-first-seat"),
    (M::SharedShieldGainsOnce, "shared-shield-gains-once"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PreventionRiderSkipped,
        &["615.5"],
        &[
            "a-prevention-rider-gains-life-equal-to-the-damage-prevented",
            "a-prevention-rider-reads-only-the-part-prevented",
            "a-real-prevention-with-a-life-gain-rider-gains-what-it-prevented",
        ],
    ),
    (
        M::PreventionRiderReadsEvent,
        &["615.5"],
        &["a-prevention-rider-reads-only-the-part-prevented"],
    ),
    (
        M::RiderLifeToFirstSeat,
        &["615.5"],
        &["a-prevention-rider-life-goes-to-a-caster-in-the-third-seat"],
    ),
    (
        M::SharedShieldGainsOnce,
        &["615.5"],
        &[
            "a-real-prevention-gives-the-life-for-two-attackers-at-once",
            "a-shield-used-on-two-sources-gains-life-once-for-both",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PreventionRiderSkipped, "gx-core::replace"),
    (M::PreventionRiderReadsEvent, "gx-core::replace"),
    (M::RiderLifeToFirstSeat, "gx-core::replace"),
    (M::SharedShieldGainsOnce, "gx-core::replace"),
];
