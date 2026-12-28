// group: CounterMoves + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::counter_moves`: wrong lowerings of a card that moves the
//! counters of one object onto another, or puts as many on another as it had (CR 122.5, 122.8),
//! each a branch behind `toggle::on("name")` in `gx-front` or `gx-compile` ([`toggle`] names it).

group! {
    CounterMoves;
    /// "Move a counter" moves every counter of the kind (wrong, CR 122.5).
    OneIsAll,
    /// "Its counters" put on another are one counter (wrong, CR 122.8).
    CopiedAreOne,
    /// "Up to three counters" are three of each kind (wrong, CR 107.1).
    UpToOfEachKind,
    /// Of several kinds only the first is asked about (wrong, CR 107.1).
    FirstKindAlone,
}

/// No wrong lowering here is rule-wide: each is scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// CR ids and the scenario file stems each wrong lowering must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OneIsAll,
        &["122.5"],
        &["a-real-artifact-moves-one-of-its-counters-each-time"],
    ),
    (
        M::CopiedAreOne,
        &["122.8"],
        &["a-real-creature-that-dies-leaves-as-many-counters-on-another"],
    ),
    (
        M::UpToOfEachKind,
        &["107.1"],
        &["a-real-mode-removes-up-to-three-counters-of-any-kinds", "a-real-spell-removes-up-to-five-counters-and-draws"],
    ),
    (
        M::FirstKindAlone,
        &["107.1"],
        &["a-real-activated-ability-removes-any-number-of-counters-of-each-kind"],
    ),
];

/// The module each wrong lowering breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OneIsAll, "gx-front::lower::counter"),
    (M::CopiedAreOne, "gx-front::lower::counter"),
    (M::UpToOfEachKind, "gx-compile::routine::counters_on::numbers"),
    (M::FirstKindAlone, "gx-compile::routine::counters_on::numbers"),
];

/// The toggle name a wrong lowering turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::OneIsAll => "one-moved-counter-is-all",
        M::CopiedAreOne => "copied-counters-are-one",
        M::UpToOfEachKind => "up-to-counters-of-each-kind",
        M::FirstKindAlone => "first-counter-kind-alone",
    }
}
