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
    /// A kind with a high id is held as the kind below it (wrong, CR 122.1).
    HighKindIsTheOneBelow,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::OneKindIsAsked, "one-counter-kind-is-asked"),
    (M::FirstKindTaken, "first-counter-kind-taken-unasked"),
    (M::OtherPlayerPicks, "other-player-picks-the-counter-kind"),
    (M::HighKindIsTheOneBelow, "high-counter-kind-is-the-one-below"),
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
    (
        M::HighKindIsTheOneBelow,
        &["122.6"],
        &[
            "a-real-tenth-counter-of-a-won-flip-wins-the-game-at-the-next-upkeep",
            "two-kinds-of-real-counters-stay-apart-and-each-gets-one-more",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OneKindIsAsked, "gx-core::exec::choice"),
    (M::FirstKindTaken, "gx-core::exec::choice"),
    (M::OtherPlayerPicks, "gx-core::exec::choice"),
    (M::HighKindIsTheOneBelow, "gx-state::event::emit::counters"),
];
