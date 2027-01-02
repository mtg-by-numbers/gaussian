// group: Deck098Arrived + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::deck_098_arrived`: wrong engines for a
//! card of deck list 098 (#5159) that counts the cards put into a graveyard
//! from a zone this turn (CR 400.7, 404.1), and for "milled" and "discarded this turn"
//! (701.17a, 701.9a). Some are compile
//! toggles (`toggle`, read by `cr_compile`'s `later_toggle`), the others
//! engine points behind `gx_state::mutant::on("name")` (`POINTS`). Debug builds only.

group! {
    Deck098Arrived;
    /// "Put there from the battlefield" counts a card put there from any zone:
    /// milled, discarded or a resolved spell (wrong, CR 404.1).
    ArrivedIgnoresFrom,
    /// A card's arrival is never cleared, so one put there on an earlier turn
    /// still counts as put there this turn (wrong, CR 514.2).
    ArrivalsNeverCleared,
    /// "Milled" holds each card put there from a library (wrong, CR 701.17a).
    MilledIsFromLibrary,
    /// "Discarded" holds each card put there this turn (wrong, CR 701.9a).
    DiscardedIsFromAnywhere,
    /// A card with madness that was discarded and not cast is not a discarded one (wrong, CR 702.35a).
    MadnessForgetsDiscard,
    /// A card whose madness trigger was countered is a discarded one on a later turn too (wrong, CR 701.9a).
    MadnessDiscardOutlivesTurn,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ArrivalsNeverCleared, "arrivals-never-cleared"),
    (M::MadnessForgetsDiscard, "madness-forgets-discard"),
    (
        M::MadnessDiscardOutlivesTurn,
        "madness-discard-outlives-its-turn",
    ),
];

pub const ALL: &[(M, &[&str])] = &[];

const STEM: &str = "a-real-count-of-cards-put-into-a-graveyard-from-the-battlefield-this-turn";

const MILLED_ONE_USE: &str =
    "a-real-permission-to-cast-one-milled-spell-is-not-for-a-card-surveil-put-there";
const MILLED: &str = "a-real-creature-card-comes-back-only-if-it-was-milled-this-turn";
const DISCARDED: &str = "a-real-instant-returns-the-cards-discarded-this-turn-and-no-others";
const MADNESS: &str = "a-real-card-with-madness-that-was-not-cast-was-discarded-this-turn";

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::ArrivedIgnoresFrom, &["404.1"], &[STEM]),
    (
        M::ArrivalsNeverCleared,
        &["514.2", "702.187b"],
        &[STEM, "a-real-mayhem-card-is-not-cast-on-a-later-turn"],
    ),
    (M::MilledIsFromLibrary, &["701.17a"], &[MILLED, MILLED_ONE_USE]),
    (M::DiscardedIsFromAnywhere, &["701.9a"], &[DISCARDED]),
    (M::MadnessForgetsDiscard, &["702.35a"], &[MADNESS]),
    (
        M::MadnessDiscardOutlivesTurn,
        &["702.35a"],
        &["a-real-card-whose-madness-was-countered-was-discarded-that-turn-alone"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ArrivedIgnoresFrom, "gx-compile::filter::arrived"),
    (M::ArrivalsNeverCleared, "gx-core::facts"),
    (M::MilledIsFromLibrary, "gx-compile::filter::arrived"),
    (M::DiscardedIsFromAnywhere, "gx-compile::filter::arrived"),
    (M::MadnessForgetsDiscard, "gx-core::act::tally::arrived"),
    (
        M::MadnessDiscardOutlivesTurn,
        "gx-core::control::activate::costs::loyalty",
    ),
];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::ArrivedIgnoresFrom => Some("arrived-ignores-from"),
        M::MilledIsFromLibrary => Some("milled-is-from-library"),
        M::DiscardedIsFromAnywhere => Some("discarded-is-from-anywhere"),
        M::ArrivalsNeverCleared | M::MadnessForgetsDiscard | M::MadnessDiscardOutlivesTurn => None,
    }
}
