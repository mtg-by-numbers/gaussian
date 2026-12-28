// group: EngNumber + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_number`: engine points for the numbers a card reads: turns
//! begun (CR 500.1), cards kept on top (CR 701.25a), names of unlocked doors (CR 709.5), players who
//! lost (CR 104.3), a greatest power (CR 208.1), a difference, a power of a number and the counters
//! put this way (CR 107.1b, 608.2c). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")` or a wrong lowering ([`toggle`]), compiled in a debug build only.

group! {
    EngNumber;
    /// Another player's turn is one of a player's first turns (wrong, CR 102.1).
    FirstTurnsOnAnyTurn,
    /// The last of the first turns is left out (wrong, CR 500.1).
    FirstTurnsEndEarly,
    /// The cards a surveil put into the graveyard are read for those it kept (wrong, CR 701.25a).
    KeptIsTheGone,
    /// A Room with both doors unlocked has one name (wrong, CR 709.5).
    OneNameForARoom,
    /// The players still in the game are counted for those who lost (wrong, CR 104.3).
    LostAreTheLiving,
    /// The greatest mana value is read for the greatest power (wrong, CR 208.1).
    GreatestPowerIsManaValue,
    /// The difference of two numbers is the first less the second (wrong, CR 107.1b).
    DifferenceOneWay,
    /// A number to the power of zero is that number (wrong, CR 107.3a).
    PowerStartsAtTheBase,
    /// The counters that were there are counted among those put this way (wrong, CR 608.2c).
    PlacedCountsAll,
}

/// The `crate::toggle::on` name of a variant that breaks the front end or the compiler.
pub const fn toggle(m: M) -> Option<&'static str> {
    Some(match m {
        M::GreatestPowerIsManaValue => "static-greatest-power-is-mana-value",
        M::DifferenceOneWay => "difference-one-way",
        M::PowerStartsAtTheBase => "power-starts-at-the-base",
        M::PlacedCountsAll => "placed-counts-what-was-there",
        _ => return None,
    })
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::FirstTurnsOnAnyTurn, "first-turns-on-any-turn"),
    (M::FirstTurnsEndEarly, "first-turns-end-early"),
    (M::KeptIsTheGone, "surveil-kept-counts-the-gone"),
    (M::OneNameForARoom, "door-names-one-for-each-room"),
    (M::LostAreTheLiving, "lost-players-are-the-living"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Engine points scoped to scenario claims: (mutant, rules, scenario names).
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FirstTurnsOnAnyTurn,
        &["614.12"],
        &["a-real-land-put-out-on-another-players-turn-enters-tapped"],
    ),
    (
        M::FirstTurnsEndEarly,
        &["614.12"],
        &[
            "a-real-land-enters-untapped-on-the-third-turn-and-tapped-on-the-fourth",
            "an-extra-turn-is-one-of-the-first-turns-of-a-real-land",
"a-skipped-turn-is-none-of-the-first-turns-of-a-real-land",
        ],
    ),
    (
        M::KeptIsTheGone,
        &["608.2h"],
        &[
            "a-real-surveil-that-keeps-both-draws-two",
            "a-real-surveil-that-keeps-none-draws-none",
            "a-real-surveil-of-a-library-of-one-keeps-at-most-one",
        ],
    ),
    (
        M::OneNameForARoom,
        &["709.5"],
        &["eight-names-of-unlocked-doors-win-with-a-real-room"],
    ),
    (
        M::LostAreTheLiving,
        &["104.3"],
        &["a-real-creature-grows-for-each-player-who-has-lost"],
    ),
    (
        M::GreatestPowerIsManaValue,
        &["208.1"],
        &[
            "a-real-creature-gets-the-greatest-power-in-its-controllers-graveyard",
            "a-real-creature-gets-nothing-from-a-power-below-zero",
        ],
    ),
    (
        M::DifferenceOneWay,
        &["608.2h"],
        &[
            "a-real-attacker-gets-the-difference-of-its-power-and-toughness",
            "a-real-blocker-gets-the-difference-as-the-trigger-resolves",
"a-real-token-takes-the-difference-of-two-life-totals",
"a-real-enchantment-takes-the-difference-either-way",
        ],
    ),
    (
        M::PowerStartsAtTheBase,
        &["107.3"],
        &[
            "a-real-spell-with-an-x-of-zero-draws-two-to-that-power",
            "a-real-spell-with-an-x-of-one-draws-two-to-that-power",
            "a-real-spell-with-an-x-of-four-draws-two-to-that-power",
        ],
    ),
    (
        M::PlacedCountsAll,
        &["608.2h"],
        &["a-real-ability-does-not-count-the-counters-that-were-there"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::FirstTurnsOnAnyTurn, "gx-core::trigger::cond"),
    (M::FirstTurnsEndEarly, "gx-core::trigger::cond"),
    (M::KeptIsTheGone, "gx-core::exec::library::scry"),
    (M::OneNameForARoom, "gx-view::chars::values"),
    (M::LostAreTheLiving, "gx-view::chars::scope::count::amount"),
    (M::GreatestPowerIsManaValue, "gx-compile::count::cda"),
    (M::DifferenceOneWay, "gx-compile::routine::arith"),
    (M::PowerStartsAtTheBase, "gx-compile::routine::arith"),
    (M::PlacedCountsAll, "gx-compile::routine::arith"),
];
