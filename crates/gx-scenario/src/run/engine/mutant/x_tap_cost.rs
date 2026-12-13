// group: XTapCost + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::x_tap_cost`: engine points for a tap of X
//! permanents as a cost (CR 107.3a, 107.5; docs/hld/16-scenarios.md).

group! {
    XTapCost;
    /// The source counts for a tap of X though its own `{T}` taps it (CR 107.5).
    XTapCountsTheSource,
    /// A tap of X permanents taps one, whatever X is (CR 107.3a).
    XTapTapsOne,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::XTapCountsTheSource, "x-tap-counts-the-source"),
    (M::XTapTapsOne, "x-tap-taps-one"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::XTapCountsTheSource, &["602.2b"], &["a-target-of-power-x-gets-only-the-x-that-can-be-paid"]),
    (M::XTapTapsOne, &["602.2b"], &["a-target-of-power-x-gets-only-the-x-that-can-be-paid"]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::XTapCountsTheSource, "gx-core::control::activate::xcost"),
    (M::XTapTapsOne, "gx-core::control::activate::xcost"),
];
