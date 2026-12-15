//! `gx-scenario::run::engine::mutant::eng_turn_history`: the engine points for
//! a static gated on its controller's this-turn tally, "as long as two or more
//! nonland permanents entered the battlefield under your control this turn"
//! (CR 611.3a, 500.4; M1P-5c). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngTurnHistory;
    /// A permanent entering does not walk the static's source again, so its
    /// condition keeps the answer of the last walk (CR 611.3a).
    NotRewalked,
    /// Every seat's tally counts, not only the controller's own: the static's
    /// text is "under your control" (CR 611.3a).
    AnySeat,
    /// "Two or more" reads as "more than two" (CR 611.3a).
    Strict,
    /// A base size set to a this-turn tally (layer 7a) is not walked again
    /// when the tally moves, so it keeps the number of the last walk (CR
    /// 604.3a, 613.4a, 500.4).
    SizeTallyStale,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::NotRewalked, "static-turn-history-not-rewalked"),
    (M::AnySeat, "static-turn-history-any-seat"),
    (M::Strict, "static-turn-history-strict"),
    (M::SizeTallyStale, "size-tally-not-rewalked"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::NotRewalked,
        &["611.3a"],
        &["a-celebration-static-counts-nonland-entries-under-your-control"],
    ),
    (
        M::AnySeat,
        &["611.3a"],
        &["a-celebration-static-counts-nonland-entries-under-your-control"],
    ),
    (
        M::Strict,
        &["611.3a"],
        &[
            "a-celebration-static-counts-nonland-entries-under-your-control",
            "a-creature-that-has-drawn-twice-cant-be-blocked",
        ],
    ),
    (
        M::SizeTallyStale,
        &["604.3a"],
        &["a-real-creature-sets-its-power-to-the-cards-its-controller-drew-this-turn"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::NotRewalked, "gx-view::ce"),
    (M::AnySeat, "gx-view::chars::scope"),
    (M::Strict, "gx-view::chars::scope"),
    (M::SizeTallyStale, "gx-view::ce"),
];
