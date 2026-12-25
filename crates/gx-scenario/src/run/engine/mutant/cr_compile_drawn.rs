// group: CrCompileDrawn + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_drawn`: wrong compiles of what takes
//! the place of a draw (CR 614.11). Each variant is a one-line wrong branch behind
//! `toggle::on("name")` ([`toggle`] names it).

group! {
    CrCompileDrawn;
    /// The player draws and does not win (wrong, CR 614.11).
    DrawInsteadOfWin,
    /// The cards are drawn and no life is lost (wrong, CR 614.11).
    DrawForgetsLoss,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DrawInsteadOfWin,
        &["614.11", "614.11a"],
        &[
            "a-real-planeswalker-wins-in-place-of-a-draw-from-no-library",
            "a-draw-made-two-takes-the-last-card-and-then-wins",
        ],
    ),
    (
        M::DrawForgetsLoss,
        &["614.11"],
        &["a-real-creature-draws-two-for-a-life-with-no-cards-in-hand"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DrawInsteadOfWin, "gx-compile::replace::drawn"),
    (M::DrawForgetsLoss, "gx-compile::replace::drawn"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` or `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::DrawInsteadOfWin => "draw-instead-of-win",
        M::DrawForgetsLoss => "draw-forgets-loss",
    }
}
