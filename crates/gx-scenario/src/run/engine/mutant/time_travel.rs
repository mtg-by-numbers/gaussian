// group: TimeTravel + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::time_travel`: the wrong compiles of time travel (CR 701.56a)
//! and the engine point of a card given suspend (CR 702.62b); debug builds only.

group! {
    TimeTravel;
    /// The suspended cards the player owns are not offered (wrong, CR 701.56a).
    TimeTravelBattlefieldOnly,
    /// What gets a counter is offered again to lose it (wrong, CR 701.56a).
    TimeTravelOffersTwice,
    /// A card an effect gave suspend is not one with suspend (wrong, CR 702.62a, 702.62b).
    GivenSuspendNoFamily,
}

/// The toggle name a wrong compile turns on; `None` for the engine point.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::TimeTravelBattlefieldOnly => Some("time-travel-battlefield-only"),
        M::TimeTravelOffersTwice => Some("time-travel-offers-twice"),
        M::GivenSuspendNoFamily => None,
    }
}

/// The `gx_state::mutant::on` name of the engine point.
pub const POINTS: &[(M, &str)] = &[(M::GivenSuspendNoFamily, "given-suspend-no-family")];

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

const ONE: &[&str] = &["a-real-time-travel-adds-to-one-and-takes-from-another"];

/// Each wrong engine, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::TimeTravelBattlefieldOnly, &["701.56a"], ONE),
    (M::TimeTravelOffersTwice, &["701.56a"], ONE),
    (M::GivenSuspendNoFamily, &["702.62b"], &["a-real-time-travel-finds-a-card-given-suspend"]),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TimeTravelBattlefieldOnly, "gx-compile::routine::keyword_act::time_travel"),
    (M::TimeTravelOffersTwice, "gx-compile::routine::keyword_act::time_travel"),
    (M::GivenSuspendNoFamily, "gx-core::trigger::suspend"),
];
