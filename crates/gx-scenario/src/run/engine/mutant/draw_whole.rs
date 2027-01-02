// group: DrawWhole + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::draw_whole`: wrong engines for a replacement effect on all the cards of one
//! instruction to draw (CR 121.2a, 616.1g). One wrong compile behind a branch ([`toggle`]), and engine points.

group! {
    DrawWhole;
    /// "Two or more cards" is one card too (CR 121.2a).
    DrawOfOneIsOfSeveral,
    /// Two cards in place of one draw are no instruction to draw two (CR 616.1f).
    DoubledDrawIsNoInstruction,
    /// The draw of a draw step is no instruction to draw a card (CR 504.1, 121.2a).
    StepDrawIsNoInstruction,
    /// An instruction of which no card can be drawn is replaced (CR 614.17c).
    BarredDrawReplacedWhole,
    /// An instruction to draw no card is replaced too (CR 614.7).
    DrawOfNoCardReplaced,
}

/// The `gx_state::mutant::on` name of each engine point.
pub const POINTS: &[(M, &str)] = &[
    (M::DoubledDrawIsNoInstruction, "doubled-draw-is-no-instruction"),
    (M::StepDrawIsNoInstruction, "step-draw-is-no-instruction"),
    (M::BarredDrawReplacedWhole, "barred-draw-replaced-whole"),
    (M::DrawOfNoCardReplaced, "draw-of-no-card-replaced"),
];

/// None is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// The CR ids and the scenarios each must fail on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::DrawOfOneIsOfSeveral, &["121.2a"], &["a-draw-of-one-card-is-no-draw-of-two-or-more"]),
    (M::DoubledDrawIsNoInstruction, &["616.1f"], &["a-doubled-draw-is-a-draw-of-two-cards"]),
    (M::StepDrawIsNoInstruction, &["504.1"], &["the-draw-of-a-draw-step-gets-a-card-more"]),
    (M::BarredDrawReplacedWhole, &["614.17c"], &[
        "nothing-is-drawn-in-place-of-draws-beyond-the-one-of-the-turn",
    ]),
    (M::DrawOfNoCardReplaced, &["614.7"], &[
        "a-real-sphinx-adds-nothing-to-a-draw-of-no-cards",
    ]),
];

/// The module each breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DrawOfOneIsOfSeveral, "gx-compile::replace::drawn"),
    (M::DoubledDrawIsNoInstruction, "gx-core::replace::drawn"),
    (M::StepDrawIsNoInstruction, "gx-core::control::step::draw"),
    (M::BarredDrawReplacedWhole, "gx-core::replace"),
    (M::DrawOfNoCardReplaced, "gx-core::replace"),
];

/// The branch a wrong compile turns on; an engine point has none.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::DrawOfOneIsOfSeveral => Some("draw-of-one-is-of-several"),
        _ => None,
    }
}
