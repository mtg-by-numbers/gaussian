// group: Deck098Arrived + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::deck_098_arrived`: wrong engines for a
//! card of deck list 098 (#5159) that counts the cards put into a graveyard
//! from a zone this turn (CR 400.7, 404.1): the zone dropped from the filter,
//! and the record of a card's arrival kept past its turn. One is a compile
//! toggle (`toggle`, read by `cr_compile`'s `later_toggle`), the other an
//! engine point behind `gx_state::mutant::on("name")` (`POINTS`). Debug builds only.

group! {
    Deck098Arrived;
    /// "Put there from the battlefield" counts a card put there from any zone:
    /// milled, discarded or a resolved spell (wrong, CR 404.1).
    ArrivedIgnoresFrom,
    /// A card's arrival is never cleared, so one put there on an earlier turn
    /// still counts as put there this turn (wrong, CR 514.2).
    ArrivalsNeverCleared,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::ArrivalsNeverCleared, "arrivals-never-cleared")];

pub const ALL: &[(M, &[&str])] = &[];

const STEM: &str = "a-real-count-of-cards-put-into-a-graveyard-from-the-battlefield-this-turn";

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::ArrivedIgnoresFrom, &["404.1"], &[STEM]),
    (M::ArrivalsNeverCleared, &["514.2"], &[STEM]),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ArrivedIgnoresFrom, "gx-compile::filter::arrived"),
    (M::ArrivalsNeverCleared, "gx-core::facts"),
];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::ArrivedIgnoresFrom => Some("arrived-ignores-from"),
        M::ArrivalsNeverCleared => None,
    }
}
