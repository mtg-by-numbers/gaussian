// group: SecondInstance + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::second_instance`: a wrong lowering for the
//! ids about several instances of one keyword (#4854). A variant is a one-line
//! wrong branch in `gx-front::lower::dedup` behind `toggle::on("name")`
//! ([`toggle`] names it). Compiled in a debug build only.

group! {
    SecondInstance;
    /// A second printed myriad is dropped as redundant, so only one trigger
    /// is made (wrong, CR 702.116b).
    MyriadSecondDropped,
}

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::MyriadSecondDropped => "second-myriad-dropped",
    }
}

/// No wrong lowering is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill on an `[expect]`
/// fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::MyriadSecondDropped,
        &["702.116b"],
        &["a-real-creature-printed-with-myriad-twice-makes-two-triggers"],
    ),
];

/// The module each wrong lowering breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::MyriadSecondDropped, "gx-front::lower::dedup"),
];
