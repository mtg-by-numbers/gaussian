// group: TokensAsMade + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::tokens_as_made`: wrong engines for tokens and what is said of them as they
//! are made: whom they block, that they are tapped or goaded, and the copy of one chosen. Wrong compiles and one
//! wrong lowering behind a branch each ([`toggle`]), and one engine point.

group! {
    TokensAsMade;
    /// What a batch puts onto the battlefield blocking is there and blocks nothing (CR 509.4).
    BatchBlockerDropped,
    /// What says whom tokens block or attack is put in turn order apart from them (CR 509.4, 616.1).
    ArrivalMarkerRankedAlone,
    /// "Do this only once each turn" is not marked by a copy of one chosen (CR 603.2h).
    ChosenCopyNeverSpendsTheTurn,
    /// No copy was made of one chosen, and the turn's one is used up (CR 603.2h, 608.2d).
    ChosenCopyRefusedSpendsTheTurn,
    /// What tokens made for each player are told as they enter is lost (CR 611.2e).
    LoopTokensEnterUnchanged,
    /// A token made tapped enters untapped (CR 614.1d).
    TappedTokenEntersUntapped,
    /// "Is goaded" is no more than "attacks if able" (CR 701.15b).
    GoadedByIsMustAttack,
}

/// The `gx_state::mutant::on` name of the engine point.
pub const POINTS: &[(M, &str)] = &[
    (M::BatchBlockerDropped, "batch-blocker-dropped"),
    (M::ArrivalMarkerRankedAlone, "arrival-marker-ranked-alone"),
];

/// None is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// The CR ids and the scenarios each must fail on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::BatchBlockerDropped, &["509.4"], &["each-real-attacker-is-blocked-by-a-token-that-copies-it", "every-token-of-a-doubled-creation-blocks-the-real-attacker-it-copies"]),
    (M::ArrivalMarkerRankedAlone, &["509.4"], &["every-token-of-a-doubled-creation-blocks-the-real-attacker-it-copies"]),
    (M::ChosenCopyNeverSpendsTheTurn, &["603.2h"], &["a-real-druids-second-trigger-of-the-turn-does-nothing-after-a-copy"]),
    (M::ChosenCopyRefusedSpendsTheTurn, &["603.2h"], &["a-real-druids-refusal-leaves-the-second-trigger-of-the-turn-its-chance"]),
    (M::LoopTokensEnterUnchanged, &["611.2e"], &["two-real-tokens-for-each-opponent-must-attack-that-opponent", "a-doubled-creation-doubles-the-real-tokens-that-must-attack"]),
    (M::TappedTokenEntersUntapped, &["614.1c"], &["a-real-council-makes-tapped-tokens-of-the-life-gained-by-then", "each-player-makes-three-real-tapped-tokens-goaded-while-the-tale-lasts"]),
    (M::TappedTokenEntersUntapped, &["614.6"], &["a-real-council-makes-twice-as-many-tapped-tokens-each-with-a-counter"]),
    (M::GoadedByIsMustAttack, &["701.15b"], &["a-real-copy-an-opponent-made-is-goaded-for-the-rest-of-the-game", "a-real-hit-by-two-gives-that-player-one-token-that-is-goaded-in-every-later-turn"]),
];

/// The module each breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::BatchBlockerDropped, "gx-core::exec::enter_blocking"),
    (M::ArrivalMarkerRankedAlone, "gx-core::replace::apnap"),
    (M::ChosenCopyNeverSpendsTheTurn, "gx-compile::routine::flow"),
    (M::ChosenCopyRefusedSpendsTheTurn, "gx-compile::routine::flow"),
    (M::LoopTokensEnterUnchanged, "gx-compile::routine::players"),
    (M::TappedTokenEntersUntapped, "gx-compile::tokens"),
    (M::GoadedByIsMustAttack, "gx-front::lower::rule"),
];

/// The branch a wrong compile or lowering turns on; the engine point has none.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::BatchBlockerDropped => None,
        M::ArrivalMarkerRankedAlone => None,
        M::ChosenCopyNeverSpendsTheTurn => Some("chosen-copy-never-spends-the-turn"),
        M::ChosenCopyRefusedSpendsTheTurn => Some("chosen-copy-refused-spends-the-turn"),
        M::LoopTokensEnterUnchanged => Some("loop-tokens-enter-unchanged"),
        M::TappedTokenEntersUntapped => Some("tapped-token-enters-untapped"),
        M::GoadedByIsMustAttack => Some("goaded-by-is-must-attack"),
    }
}
