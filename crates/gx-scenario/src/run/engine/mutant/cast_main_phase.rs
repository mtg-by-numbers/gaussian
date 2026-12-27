// group: CastMainPhase + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cast_main_phase`: wrong lowerings of
//! "if you cast it during your main phase" (CR 505.1, 608.2c, 500.2), each a
//! branch in `gx-front` behind `toggle::on("name")` ([`toggle`] names it).

group! {
    CastMainPhase;
    /// The test forgets whose turn it is: a spell cast in another player's
    /// main phase passes (wrong, CR 505.1).
    MainPhaseTestAnyTurn,
    /// The test forgets which step it is: a spell cast in the combat of its
    /// controller's turn passes (wrong, CR 505.1, 500.1).
    MainPhaseTestAnyStep,
    /// A spell that has exiled itself was not cast (wrong, CR 608.2h).
    CastForgottenAsItMoves,
}

const TWO_PHASES: &str =
    "a-real-instant-asking-if-it-was-cast-in-your-main-phase-counts-only-the-main-phase-cast";
const OTHER_TURN: &str =
    "a-real-instant-asking-if-it-was-cast-in-your-main-phase-fails-in-an-opponents-main-phase";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::MainPhaseTestAnyTurn, &["505", "608"], &[OTHER_TURN]),
    (M::MainPhaseTestAnyStep, &["505", "608"], &[TWO_PHASES]),
    (
        M::CastForgottenAsItMoves,
        &["608.2h"],
        &["a-real-spell-that-exiled-itself-still-was-cast-in-its-controllers-main-phase"],
    ),
];

pub const HOMES: &[(M, &str)] = &[
    (M::MainPhaseTestAnyTurn, "gx-front::lower::flow"),
    (M::MainPhaseTestAnyStep, "gx-front::lower::flow"),
    (M::CastForgottenAsItMoves, "gx-compile::routine::flow"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::MainPhaseTestAnyTurn => "main-phase-test-any-turn",
        M::MainPhaseTestAnyStep => "main-phase-test-any-step",
        M::CastForgottenAsItMoves => "cast-forgotten-as-it-moves",
    }
}
