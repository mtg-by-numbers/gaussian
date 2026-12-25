// group: Firebending + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::firebending`: the wrong lowerings of firebending (CR 702.189a),
//! each behind `toggle::on("name")` ([`toggle`] names it); debug builds only.

group! {
    Firebending;
    /// One mana whatever N is (wrong, CR 702.189a).
    AddsOne,
}

/// The toggle name a wrong lowering or compile turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::AddsOne => "firebending-adds-one",
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::AddsOne, &["702.189a"], &["a-real-firebending-of-a-count-is-read-as-it-resolves"]),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AddsOne, "gx-front::lower::mech::kw3::firebending"),
];
