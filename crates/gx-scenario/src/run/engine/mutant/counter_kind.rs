// group: CounterKind + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::counter_kind`: the wrong choices of a kind among the
//! counters on an object or player (CR 122.1, 608.2d; `gx-core::exec::choice::counter_kind`).

group! {
    CounterKind;
    /// One kind is asked about too, though there is nothing to choose (CR 608.2d).
    OneKindIsAsked,
    /// The first kind is taken, and nobody is asked (CR 608.2d).
    FirstKindTaken,
    /// A player other than the one who acts picks the kind (CR 608.2d).
    OtherPlayerPicks,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::OneKindIsAsked, "one-counter-kind-is-asked"),
    (M::FirstKindTaken, "first-counter-kind-taken-unasked"),
    (M::OtherPlayerPicks, "other-player-picks-the-counter-kind"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OneKindIsAsked,
        &["608.2d"],
        &["a-counter-of-the-one-kind-there-is-removed-unasked"],
    ),
    (
        M::FirstKindTaken,
        &["608.2d"],
        &["a-counter-of-a-kind-its-controller-picks-is-removed"],
    ),
    (
        M::OtherPlayerPicks,
        &["608.2d"],
        &["a-counter-of-a-kind-its-controller-picks-is-removed"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OneKindIsAsked, "gx-core::exec::choice"),
    (M::FirstKindTaken, "gx-core::exec::choice"),
    (M::OtherPlayerPicks, "gx-core::exec::choice"),
];
