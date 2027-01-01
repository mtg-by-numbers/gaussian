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
    /// Of a number shared among several the last may be given less than what is left (wrong, CR 601.2d).
    SharedLeftOver,
    /// One chosen to be given counters may be given none (wrong, CR 601.2d).
    SharedMayBeNone,
    /// Counters shared among objects are asked for though none can be put there, or taken from what has gone
    /// (wrong, CR 122.5, 608.2d).
    SharedAskedInVain,
    /// A counter of the picked kind goes on an object that has one of that kind (wrong, CR 608.2c).
    MissingPutAnyway,
    /// A player who loses the counters of one kind loses every counter (wrong, CR 122.1).
    LostAreEveryKind,
    /// As many counters count as removed as objects were picked (wrong, CR 608.2c).
    RemovedAreThePicks,
    /// A chosen counter kind among listed ones always puts the first kind without asking (wrong, CR 608.2d).
    ChosenCounterFirstOnly,
    /// Putting a counter per colour skips the fifth colour (wrong, CR 105.1).
    PerColourSkipsLast,
    /// Counting permanents given counters per colour counts picks even when prevented (wrong, CR 608.2c).
    PerColourCountsChosen,
    /// Putting a counter per colour skips putting a second counter on a multicoloured permanent (wrong, CR 105.2b).
    PerColourOncePerObject,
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
    (
        M::SharedLeftOver,
        &["107.1c"],
        &["a-real-spell-shares-four-counters-among-what-a-player-controls", "a-real-death-shares-its-counters-among-the-creatures-left"],
    ),
    (
        M::SharedMayBeNone,
        &["107.4h"],
        &["a-real-spell-shares-the-snow-mana-spent-and-then-draws"],
    ),
    (
        M::SharedAskedInVain,
        &["101.3", "101.2"],
        &[
            "a-real-upkeep-asks-nothing-for-a-creature-that-has-gone",
            "a-real-entry-asks-nothing-for-a-creature-that-has-gone",
            "a-real-entry-asks-nothing-while-a-rule-keeps-counters-off-it",
            "a-real-upkeep-asks-nothing-while-no-creature-can-have-counters",
            "a-real-upkeep-offers-no-creature-that-cannot-have-counters",
        ],
    ),
    (
        M::MissingPutAnyway,
        &["122.6"],
        &["a-real-attack-puts-a-picked-kind-of-counter-on-a-permanent-without-it"],
    ),
    (
        M::LostAreEveryKind,
        &["122.1i"],
        &[
            "a-real-artifact-takes-all-rad-counters-off-a-player-in-its-last-mode",
            "a-real-sorcery-deals-as-much-damage-as-the-poison-counters-it-took",
        ],
    ),
    (
        M::RemovedAreThePicks,
        &["122.6"],
        &["a-real-attack-takes-a-lore-counter-off-each-picked-saga"],
    ),
    (
        M::ChosenCounterFirstOnly,
        &["122.1b"],
        &[
            "a-real-sorcery-puts-a-chosen-keyword-counter-on-each-token",
            "a-real-sorcery-chooses-a-counter-for-each-doubled-token",
        ],
    ),
    (
        M::PerColourSkipsLast,
        &["122.1a"],
        &["a-real-enchantment-puts-a-counter-per-colour-on-dragons-and-wins"],
    ),
    (
        M::PerColourCountsChosen,
        &["122.6"],
        &["a-real-enchantment-does-not-win-when-counters-are-prevented"],
    ),
    (
        M::PerColourOncePerObject,
        &["122.1a"],
        &["a-real-enchantment-counts-distinct-dragons-across-colours"],
    ),
];

/// The module each wrong lowering breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OneIsAll, "gx-front::lower::counter"),
    (M::CopiedAreOne, "gx-front::lower::counter"),
    (M::UpToOfEachKind, "gx-compile::routine::counters_on::numbers"),
    (M::FirstKindAlone, "gx-compile::routine::counters_on::numbers"),
    (M::SharedLeftOver, "gx-compile::routine::counters_on::shared"),
    (M::SharedMayBeNone, "gx-compile::routine::counters_on::shared"),
    (M::SharedAskedInVain, "gx-compile::routine::counters_on::shared"),
    (M::MissingPutAnyway, "gx-compile::routine::counters_on::picked"),
    (M::LostAreEveryKind, "gx-compile::routine::counter"),
    (M::RemovedAreThePicks, "gx-compile::routine::arith"),
    (M::ChosenCounterFirstOnly, "gx-front::lower::counter"),
    (M::PerColourSkipsLast, "gx-compile::routine::counters_on"),
    (M::PerColourCountsChosen, "gx-compile::routine::counters_on"),
    (M::PerColourOncePerObject, "gx-compile::routine::counters_on"),
];

/// The toggle name a wrong lowering turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::OneIsAll => "one-moved-counter-is-all",
        M::CopiedAreOne => "copied-counters-are-one",
        M::UpToOfEachKind => "up-to-counters-of-each-kind",
        M::FirstKindAlone => "first-counter-kind-alone",
        M::SharedLeftOver => "shared-counters-may-be-left-over",
        M::SharedMayBeNone => "shared-counters-may-be-none",
        M::SharedAskedInVain => "shared-counters-asked-in-vain",
        M::MissingPutAnyway => "missing-counter-put-anyway",
        M::LostAreEveryKind => "player-loses-every-kind",
        M::RemovedAreThePicks => "removed-counters-are-the-picks",
        M::ChosenCounterFirstOnly => "chosen-counter-first-only",
        M::PerColourSkipsLast => "per-colour-skips-last",
        M::PerColourCountsChosen => "per-colour-counts-chosen",
        M::PerColourOncePerObject => "per-colour-once-per-object",
    }
}
