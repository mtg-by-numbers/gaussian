// group: EngInteract + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_interact`: wrong engines of the amount
//! routines a replacement or a prevention runs on one event (CR 614.1, 614.1a, 615.1).
//! Each is a one-line wrong branch in `gx-core::replace` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for each
//! engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug
//! build only. The scenarios that kill them use a factor, an addend and an amount
//! the old tracked scenarios never used (2 and 1 only), so a routine that ignores
//! its argument was alive until these.

group! {
    EngInteract;
    /// Every "multiply by N" replacement multiplies by two (wrong, CR 614.1a).
    MultiplierDoubles,
    /// Every "plus N" replacement adds one (wrong, CR 614.1).
    PlusAddsOne,
    /// A prevention of a fixed amount never prevents the last point of the event
    /// (wrong, CR 615.1).
    PreventKeepsOne,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::MultiplierDoubles, "multiplier-doubles"),
    (M::PlusAddsOne, "plus-adds-one"),
    (M::PreventKeepsOne, "prevent-keeps-one"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::MultiplierDoubles,
        &["614.1a"],
        &["a-tripling-effect-triples"],
    ),
    (
        M::PlusAddsOne,
        &["614.1"],
        &["a-plus-two-effect-adds-two"],
    ),
    (
        M::PreventKeepsOne,
        &["615.1"],
        &["a-prevention-of-two-prevents-all-of-a-two-point-event"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::MultiplierDoubles, "gx-core::replace"),
    (M::PlusAddsOne, "gx-core::replace"),
    (M::PreventKeepsOne, "gx-core::replace"),
];
