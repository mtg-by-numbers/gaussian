// group: DrawUpTo + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::draw_up_to`: the wrong compiles of "draw
//! up to N" (CR 121.2, 608.2d), each a `toggle::on("name")` branch in
//! `gx-compile::routine::draw_up_to` ([`toggle`] names it), turned on while
//! the scenario's `oracle` card table is built.

group! {
    DrawUpTo;
    /// The answer is asked but ignored: the player draws all N cards (wrong,
    /// CR 121.2, 608.2d).
    DrawUpToDrawsAll,
    /// The choice is asked of the ability's controller, not of the player who
    /// draws (wrong, CR 608.2d).
    DrawUpToAsksController,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DrawUpToDrawsAll,
        &["608.2d"],
        &["a-real-creature-lets-each-other-seat-draw-up-to-three-cards"],
    ),
    (
        M::DrawUpToAsksController,
        &["608.2d"],
        &["a-real-creature-lets-each-other-seat-draw-up-to-three-cards"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DrawUpToDrawsAll, "gx-compile::routine::draw_up_to"),
    (M::DrawUpToAsksController, "gx-compile::routine::draw_up_to"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::DrawUpToDrawsAll => "draw-up-to-draws-all",
        M::DrawUpToAsksController => "draw-up-to-asks-the-controller",
    }
}
