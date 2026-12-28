// group: EngEarlierTurns + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_earlier_turns`: engine points for what
//! happened to a player in an earlier turn (CR 500.1, 603.4). A variant is a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngEarlierTurns;
    /// "Last turn" is any turn before this one (CR 500.1).
    LastTurnIsAnyTurnBefore,
    /// "Last turn" is the player's own last turn, not the turn just before (CR 500.1, 500.7).
    LastTurnIsYourLastTurn,
    /// "Since your last turn" does not start again with the player's own turn (CR 500.1).
    OwnTurnKeepsTheCount,
    /// "Since your last turn" leaves out the turn it is asked in (CR 500.1); behind a front-end
    /// toggle ([`toggle`]).
    SinceLeavesOutThisTurn,
}

/// The toggle name a wrong lowering turns on, `None` for an engine point.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::SinceLeavesOutThisTurn => Some("since-your-turn-leaves-out-this-one"),
        _ => None,
    }
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LastTurnIsAnyTurnBefore, "last-turn-is-any-turn-before"),
    (M::LastTurnIsYourLastTurn, "last-turn-is-your-last-turn"),
    (M::OwnTurnKeepsTheCount, "own-turn-keeps-the-count"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LastTurnIsAnyTurnBefore,
        &["603.4"],
        &[
            "a-real-upkeep-asks-whether-you-lost-life-in-the-turn-before",
            "a-real-upkeep-asks-whether-an-opponent-lost-life-in-the-turn-before",
        ],
    ),
    (
        M::LastTurnIsYourLastTurn,
        &["603.4"],
        &[
            "a-real-upkeep-asks-whether-you-lost-life-in-the-turn-before",
            "a-real-card-in-a-graveyard-asks-for-noncombat-damage-in-the-turn-before",
        ],
    ),
    (
        M::OwnTurnKeepsTheCount,
        &["603.4"],
        &["a-real-upkeep-asks-for-combat-damage-since-your-last-turn"],
    ),
    (
        M::SinceLeavesOutThisTurn,
        &["603.4"],
        &["a-real-second-upkeep-of-a-turn-finds-the-combat-damage-of-that-turn"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LastTurnIsAnyTurnBefore, "gx-core::control::turn"),
    (M::LastTurnIsYourLastTurn, "gx-core::control::turn"),
    (M::OwnTurnKeepsTheCount, "gx-core::control::turn"),
    (M::SinceLeavesOutThisTurn, "gx-front::lower::history"),
];
