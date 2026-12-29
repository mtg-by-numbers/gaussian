// group: EngSecret + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_secret`: engine points for secret choices (CR 101.4). A variant is a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on
//! for each engine call (docs/hld/16-scenarios.md, "Engine points"). Debug builds only.

group! {
    EngSecret;
    /// What a player chose secretly counts no more when they have left before all is revealed (wrong, CR 101.4,
    /// 608.2h).
    AnswerOfWhoLeftDropped,
    /// Nobody votes or chooses for a player who left after the choices began and before their own turn (wrong,
    /// CR 800.4g, 701.38a, 101.4).
    RoundForgetsWhoLeft,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::AnswerOfWhoLeftDropped,
        "secret-answer-of-who-left-dropped",
    ),
    (
        M::RoundForgetsWhoLeft,
        "round-forgets-who-left-before-their-turn",
    ),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AnswerOfWhoLeftDropped,
        &["101.4"],
        &[
            "a-real-secret-number-of-a-player-who-left-counts-and-another-chooses-for-one-who-leaves-asked",
        ],
    ),
    (
        M::RoundForgetsWhoLeft,
        &["800.4g"],
        &[
            "a-real-vote-of-a-player-who-left-while-another-voted-is-cast-by-another-opponent",
            "a-real-vote-of-the-last-player-who-left-is-cast-by-the-one-opponent-there-is",
            "a-real-vote-for-a-permanent-of-a-player-who-left-before-their-turn-is-cast-by-another",
            "a-real-secret-number-is-chosen-for-a-player-who-left-while-another-chose",
            "a-real-secret-number-of-the-last-player-who-left-is-chosen-by-the-one-opponent-there-is",
            "a-real-villainous-choice-of-an-opponent-who-left-before-it-is-faced-by-another",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AnswerOfWhoLeftDropped, "gx-core::exec::secret"),
    (M::RoundForgetsWhoLeft, "gx-core::exec::each"),
];
