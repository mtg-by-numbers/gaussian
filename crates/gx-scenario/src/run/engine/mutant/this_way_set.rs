// group: ThisWaySet + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::this_way_set`: the wrong compiles of a set a
//! sacrifice, a destroy or an exile moved and a later instruction reads (CR 608.2c,
//! 608.2h), each a branch behind `toggle::on("name")` ([`toggle`] names it).

group! {
    ThisWaySet;
    /// A sacrifice of every matching permanent moves them as a destroy, so an
    /// indestructible one stays and is not counted (wrong, CR 701.21a).
    SacrificeAllAsDestroy,
    /// A total read of what a destroy destroyed is captured before the move, so
    /// a member the destroy spared is added (wrong, CR 608.2h, 701.8a).
    DestroyedSumBeforeMove,
    /// A count of what a move moved reads an empty set, as when the move kept
    /// no set (wrong, CR 608.2h).
    MovedCountReadsEmpty,
    /// A count of moved objects tests only who controlled them, not their card
    /// types or whether they were tokens (wrong, CR 608.2h).
    MovedBeforeFilterIgnored,
    /// "For each spell countered this way" counts one that can't be countered and stays on the
    /// stack (wrong, CR 701.6a).
    CountedThoughNotCountered,
    /// A live rules-only effect scoped to the event player binds to the ability's controller instead
    /// (wrong, CR 611.2c).
    LiveSeatUsesSelf,
    /// Life lost in a life-total exchange sums every seat's life loss instead of the actor's
    /// (wrong, CR 701.12c).
    ExchangeLifeMeasuresAllSeats,
    /// A conditional counter-to-exile ignores `destination_when` and exiles non-matching spells
    /// too (wrong, CR 701.6a, 614.6).
    CounterDestWhenIgnored,
}

const SACRIFICE_ALL: &str = "a-real-sacrifice-of-all-your-creatures-counts-the-indestructible-one";
const DESTROYED_SUM: &str = "a-real-destroy-totals-the-mana-value-of-only-what-it-destroyed";
const EXILE_COUNT: &str = "a-real-exile-sweep-puts-a-counter-per-exiled-creature-on-the-new-token";
const NONTOKEN: &str = "a-real-destroy-sweep-counts-only-the-nontoken-creatures";
const NONARTIFACT: &str = "a-real-destroy-sweep-counts-only-the-nonartifact-creatures";

const COUNTERED: [&str; 2] = [
    "a-real-counter-of-every-spell-draws-for-those-it-countered-alone",
    "a-real-counter-of-opponents-spells-makes-none-for-one-that-cant-be-countered",
];
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::SacrificeAllAsDestroy, &["701.21a"], &[SACRIFICE_ALL]),
    (M::DestroyedSumBeforeMove, &["608.2h"], &[DESTROYED_SUM]),
    (M::MovedCountReadsEmpty, &["608.2h"], &[EXILE_COUNT]),
    (
        M::MovedBeforeFilterIgnored,
        &["608.2h"],
        &[NONTOKEN, NONARTIFACT],
    ),
    (M::CountedThoughNotCountered, &["701.6a"], &COUNTERED),
    (
        M::LiveSeatUsesSelf,
        &["611.1"],
        &["a-real-enchantment-lets-the-active-player-draw-and-stops-their-attacks"],
    ),
    (
        M::ExchangeLifeMeasuresAllSeats,
        &["701.12c"],
        &["a-real-creature-exchanges-life-totals-and-draws-for-life-lost"],
    ),
    (
        M::CounterDestWhenIgnored,
        &["701.6a"],
        &["a-real-counter-exiles-permanent-spells-to-cast-free-but-sends-instants-to-graveyard"],
    ),
];

pub const HOMES: &[(M, &str)] = &[
    (M::SacrificeAllAsDestroy, "gx-compile::routine::sacrifice"),
    (
        M::DestroyedSumBeforeMove,
        "gx-compile::routine::mill_this_way",
    ),
    (M::MovedCountReadsEmpty, "gx-compile::routine::sacrifice"),
    (
        M::MovedBeforeFilterIgnored,
        "gx-compile::routine::mill_this_way",
    ),
    (M::CountedThoughNotCountered, "gx-compile::routine::results"),
    (M::LiveSeatUsesSelf, "gx-compile::effects::live"),
    (M::ExchangeLifeMeasuresAllSeats, "gx-compile::routine::arith"),
    (M::CounterDestWhenIgnored, "gx-compile::routine::dest"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::SacrificeAllAsDestroy => "sacrifice-all-as-destroy",
        M::DestroyedSumBeforeMove => "destroyed-sum-before-move",
        M::MovedCountReadsEmpty => "moved-count-reads-empty",
        M::MovedBeforeFilterIgnored => "moved-before-filter-ignored",
        M::CountedThoughNotCountered => "counted-though-not-countered",
        M::LiveSeatUsesSelf => "live-seat-uses-self",
        M::ExchangeLifeMeasuresAllSeats => "exchange-life-measures-all-seats",
        M::CounterDestWhenIgnored => "counter-dest-when-ignored",
    }
}
