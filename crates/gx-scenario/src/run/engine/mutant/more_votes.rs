// group: MoreVotes + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::more_votes`: wrong engines of the votes a player has beyond the first
//! (CR 701.38d).

group! {
    MoreVotes;
    /// Each player votes once (wrong, CR 701.38d).
    RulesUnread,
    /// A vote that a player may leave uncast has to be cast (wrong, CR 701.38d).
    EachIsForced,
    /// A vote that has to be cast may be left uncast (wrong, CR 701.38d).
    EachIsOptional,
    /// Two rules that give a vote each give one (wrong, CR 701.38d).
    TwoCountAsOne,
    /// A player with nothing to vote for is asked whether to vote again (wrong, CR 701.38d).
    NothingAskedAgain,
    /// How many votes a player has is read before the first one alone (wrong, CR 800.4a).
    CountStandsWhileAsked,
}

/// The wrong compile a mutant swaps in (`gx_compile::toggle`), `None` for one of the engine.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::NothingAskedAgain => Some("vote-again-for-nothing"),
        M::CountStandsWhileAsked => Some("further-votes-read-once"),
        M::RulesUnread | M::EachIsForced | M::EachIsOptional | M::TwoCountAsOne => None,
    }
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::RulesUnread, "additional-vote-unread"),
    (M::EachIsForced, "additional-vote-is-forced"),
    (M::EachIsOptional, "additional-vote-is-optional"),
    (M::TwoCountAsOne, "additional-vote-counts-once"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario file stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::RulesUnread,
        &["701.38d"],
        &[
            "a-real-creature-lets-its-player-vote-twice-in-the-vote-of-its-own-ability",
            "a-real-vote-for-colours-counts-the-second-vote-of-its-player",
        ],
    ),
    (
        M::EachIsForced,
        &["701.38d"],
        &["a-real-creature-lets-its-player-vote-twice-in-the-vote-of-its-own-ability"],
    ),
    (
        M::EachIsOptional,
        &["701.38d"],
        &[
            "a-real-creature-has-its-player-alone-vote-twice-and-not-by-choice",
            "a-real-vote-for-permanents-counts-each-vote-of-a-player-with-three",
        ],
    ),
    (
        M::TwoCountAsOne,
        &["701.38d"],
        &["two-real-creatures-let-their-player-vote-up-to-three-times"],
    ),
    (
        M::NothingAskedAgain,
        &["701.38d"],
        &["a-real-player-with-nothing-to-vote-for-is-asked-for-no-second-vote"],
    ),
    (
        M::CountStandsWhileAsked,
        &["701.38d"],
        &[
            "a-real-player-votes-once-as-the-player-who-lent-the-permanent-leaves",
            "a-real-player-votes-once-for-a-permanent-as-the-permanent-with-the-other-vote-leaves",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::RulesUnread, "gx-core::exec::votes"),
    (M::EachIsForced, "gx-core::exec::votes"),
    (M::EachIsOptional, "gx-core::exec::votes"),
    (M::TwoCountAsOne, "gx-core::exec::votes"),
    (M::NothingAskedAgain, "gx-compile::routine::players::votes"),
    (M::CountStandsWhileAsked, "gx-compile::routine::players::votes"),
];
