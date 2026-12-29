// group: EngSecret + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_secret`: engine points for secret choices (CR 101.4). A variant is a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on
//! for each engine call (docs/hld/16-scenarios.md, "Engine points"). Debug builds only.

group! {
    EngSecret;
    /// What a player chose secretly counts no more when they have left before all is revealed (wrong, CR 101.4,
    /// 608.2h).
    AnswerOfWhoLeftDropped,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::AnswerOfWhoLeftDropped,
    "secret-answer-of-who-left-dropped",
)];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::AnswerOfWhoLeftDropped,
    &["101.4"],
    &["a-real-secret-number-of-a-player-who-left-counts-and-another-chooses-for-one-who-leaves-asked"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::AnswerOfWhoLeftDropped, "gx-core::exec::secret")];
