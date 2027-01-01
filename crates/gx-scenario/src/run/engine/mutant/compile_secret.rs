// group: CompileSecret + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::compile_secret`: a wrong reading of what each player chose, secretly or not (CR 101.4, 701.38), a
//! `toggle::on("name")` branch in `gx-front` or `gx-compile` ([`toggle`]).

group! {
    CompileSecret;
    /// The highest number is read as the lowest (wrong, CR 101.4).
    HighestIsTheLowest,
    /// Each player says for themselves whether they are a friend (wrong, CR 101.4).
    EachIsTheirOwnFriend,
    /// A player chooses a card though the condition is not true of them (wrong, CR 101.4).
    EveryoneChoosesCards,
    /// Every hand is discarded though only some players discard theirs (wrong, CR 101.4).
    EveryHandIsDiscarded,
    /// The votes for each word are read as those for the first (wrong, CR 701.38b).
    VotesAreTheFirstWords,
    /// The votes each player got are read as yours (wrong, CR 701.38b).
    VotesForAPlayerAreYours,
    /// A vote for another player may be for oneself (wrong, CR 701.38b).
    SecretVoteForOneself,
    /// Any player of the set may be chosen, whatever is asked of them (wrong, CR 608.2d).
    AnyoneIsChosen,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::HighestIsTheLowest,
        &["101.4"],
        &[
            "a-real-secret-number-deals-the-highest-to-all-who-chose-it-and-spares-the-lowest-hand",
            "a-copy-of-a-real-spell-asks-for-secret-numbers-of-its-own",
            "a-real-dilemma-that-is-mixed-deals-twelve-to-those-who-kept-silent",
        ],
    ),
    (M::EachIsTheirOwnFriend, &["101.4"], &["a-real-friend-finds-a-land-and-a-real-foe-loses-an-enchantment", "a-real-friend-draws-one-more-than-they-discard-and-a-foe-is-dealt-their-hand"]),
    (M::EveryoneChoosesCards, &["101.4", "701.38b"], &["a-real-friend-returns-a-creature-card-and-a-foe-sacrifices-one", "a-real-secret-vote-for-players-draws-for-each-and-lets-the-others-put-a-permanent"]),
    (M::EveryHandIsDiscarded, &["101.4"], &["a-real-friend-draws-one-more-than-they-discard-and-a-foe-is-dealt-their-hand"]),
    (M::VotesAreTheFirstWords, &["701.38b"], &["a-real-secret-vote-draws-for-one-word-and-hurts-a-random-opponent-for-the-other"]),
    (M::VotesForAPlayerAreYours, &["701.38b"], &["a-real-secret-vote-for-another-player-hurts-each-opponent-by-the-votes-they-got", "a-real-secret-vote-for-players-draws-for-each-and-lets-the-others-put-a-permanent"]),
    (M::SecretVoteForOneself, &["701.38b"], &["a-real-secret-vote-for-another-player-hurts-each-opponent-by-the-votes-they-got"]),
    (M::AnyoneIsChosen, &["509.1b", "608.2d", "119.1", "701.55b"], &["a-real-gate-enters-paying-life-and-bars-most-life-players-blockers", "a-real-spirits-highest-number-hurts-one-opponent-who-may-cast-an-exiled-card", "a-real-creature-goes-to-the-player-its-controller-chooses-among-the-lowest", "a-real-artifacts-death-lets-the-opponent-with-the-most-life-face-the-choice", "a-real-pegasus-counts-the-lands-of-the-opponent-chosen-among-those-with-more"]),
];

/// The module each wrong lowering breaks.
pub const HOMES: &[(M, &str)] = &[(M::HighestIsTheLowest, "gx-compile::routine::secret"),(M::EachIsTheirOwnFriend, "gx-front::lower::players"),(M::EveryoneChoosesCards, "gx-compile::routine::players::chosen"),(M::EveryHandIsDiscarded, "gx-compile::routine::players::gather"),(M::VotesAreTheFirstWords, "gx-compile::routine::secret"),(M::VotesForAPlayerAreYours, "gx-compile::routine::secret"),(M::SecretVoteForOneself, "gx-compile::routine::secret"),(M::AnyoneIsChosen, "gx-front::lower::players::chosen"),];

/// The toggle name a wrong lowering turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::HighestIsTheLowest => "secret-highest-is-the-lowest",
        M::EachIsTheirOwnFriend => "each-player-is-their-own-friend",
        M::EveryoneChoosesCards => "each-chooses-whatever-is-asked",
        M::EveryHandIsDiscarded => "hands-of-everyone-are-discarded",
        M::VotesAreTheFirstWords => "secret-votes-are-the-first-words",
        M::VotesForAPlayerAreYours => "secret-votes-for-a-player-are-yours",
        M::SecretVoteForOneself => "secret-vote-may-be-for-oneself",
        M::AnyoneIsChosen => "chosen-player-is-any",
    }
}
