// group: EngEscape + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_escape`: wrong engines for escape
//! (CR 702.138). Each variant turns on a cold `gx_state::mutant::on` point in
//! `gx-core`'s cast origin that breaks one half of what the id says. Compiled
//! in a debug build only.

group! {
    EngEscape;
    /// An escape cast pays no exile of other graveyard cards (CR 702.138a).
    EscapeNoExile,
    /// An escape cast pays the card's printed mana cost, not the escape cost
    /// (CR 702.138a, 118.9).
    EscapePrintedCost,
    /// The card being cast counts as one of the other cards to exile (CR
    /// 702.138a).
    EscapeCountsItself,
    /// A permanent that escaped is not marked as such (CR 702.138b).
    EscapeNotMarked,
    /// A permanent cast from the hand is marked as escaped too (CR 702.138b).
    EscapeMarkedFromHand,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EscapeNoExile, "escape-no-exile"),
    (M::EscapePrintedCost, "escape-printed-cost"),
    (M::EscapeCountsItself, "escape-counts-itself"),
    (M::EscapeNotMarked, "escape-not-marked"),
    (M::EscapeMarkedFromHand, "escape-marked-from-hand"),
];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::EscapeCountsItself => Some("escape-counts-itself"),
        _ => None,
    }
}

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EscapeNoExile,
        &["702.138a"],
        &["a-real-escape-creature-casts-from-the-graveyard-exiling-other-cards"],
    ),
    (
        M::EscapePrintedCost,
        &["702.138a"],
        &["a-real-escape-creature-casts-from-the-graveyard-exiling-other-cards"],
    ),
    (
        M::EscapeCountsItself,
        &["702.138a"],
        &["a-real-escape-creature-is-not-offered-with-too-few-other-cards"],
    ),
    (
        M::EscapeNotMarked,
        &["702.138b"],
        &["a-real-escaped-creature-enters-with-counters-and-one-cast-from-hand-does-not"],
    ),
    (
        M::EscapeMarkedFromHand,
        &["702.138b"],
        &["a-real-escaped-creature-enters-with-counters-and-one-cast-from-hand-does-not"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EscapeNoExile, "gx-core::control::cast::origin"),
    (M::EscapePrintedCost, "gx-core::control::cast::origin"),
    (M::EscapeCountsItself, "gx-core::control::cast"),
    (M::EscapeNotMarked, "gx-core::control::cast::origin"),
    (M::EscapeMarkedFromHand, "gx-core::control::cast::origin"),
];
