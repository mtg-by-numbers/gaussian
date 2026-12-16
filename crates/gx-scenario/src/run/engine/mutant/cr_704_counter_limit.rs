// group: Cr704CounterLimit + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_704_counter_limit`: the engine point of
//! the state-based action that trims a permanent's counters to the limit its card
//! states (CR 704.5r). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; compiled in a debug build only.

group! {
    Cr704CounterLimit;
    /// A permanent over its limit loses every counter of that kind, not only
    /// the excess (wrong, CR 704.5r).
    CounterLimitRemovesAll,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::CounterLimitRemovesAll, "counter-limit-removes-all")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::CounterLimitRemovesAll,
    &["704.5r"],
    &["a-permanent-over-its-counter-limit-loses-the-excess"],
), (
    M::CounterLimitRemovesAll,
    &["122.4"],
    &["a-permanent-over-its-counter-limit-loses-the-excess"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::CounterLimitRemovesAll, "gx-view::sba_cand::counter")];
