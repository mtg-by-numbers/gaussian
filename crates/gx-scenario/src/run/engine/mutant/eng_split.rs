//! `gx-scenario::run::engine::mutant::eng_split`: engine points for the total
//! cost of a fused split spell (CR 702.102c, 601.2f). A variant is a one-line
//! wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build
//! only. To add one: a variant, a `POINTS` row, a `SCOPED` row, a `HOMES` row
//! and the `on(..)` call site.

group! {
    EngSplit;
    /// The listing prices a fused cast at the left half's mana cost alone
    /// (CR 702.102c).
    FusedListingLeftCostOnly,
    /// The cost stage locks the left half's mana cost alone for a fused cast
    /// (CR 702.102c, 601.2f).
    FusedPaymentLeftCostOnly,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::FusedListingLeftCostOnly, "fused-listing-left-cost-only"),
    (M::FusedPaymentLeftCostOnly, "fused-payment-left-cost-only"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FusedListingLeftCostOnly,
        &["702.102c"],
        &["fuse-needs-the-mana-of-both-halves"],
    ),
    (
        M::FusedPaymentLeftCostOnly,
        &["702.102c"],
        &["fuse-a-fused-spell-pays-both-costs-and-resolves-left-then-right"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::FusedListingLeftCostOnly, "gx-core::control::cast::fused_cost"),
    (M::FusedPaymentLeftCostOnly, "gx-core::control::cast::origin"),
];
