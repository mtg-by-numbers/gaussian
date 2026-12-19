// group: Deck098A + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::deck_098_a`: wrong engines for the shapes
//! of deck list 098 (#5159): a card looked at and hidden face down under a
//! link, and a second hidden card keeping the first one's link. Each is an
//! engine point behind `gx_state::mutant::on("name")` (`POINTS`) or a toggle
//! (`toggle`, read by `cr_compile`'s `later_toggle`). Debug builds only.

group! {
    Deck098A;
    /// The looked-at top card is exiled face up and linked to nothing (wrong,
    /// CR 406.3, 607.2a).
    LookHideExilesFaceUp,
    /// A second card hidden by the same source replaces the first one's link,
    /// so the first is no longer exiled with it (wrong, CR 607.2a).
    HideawayLinkReplaced,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::HideawayLinkReplaced, "hideaway-link-replaced")];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LookHideExilesFaceUp,
        &["406.3"],
        &["each-card-a-real-relic-hid-is-playable-when-it-opens"],
    ),
    (
        M::HideawayLinkReplaced,
        &["607.2a"],
        &["each-card-a-real-relic-hid-is-playable-when-it-opens"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LookHideExilesFaceUp, "gx-front::lower::lanes::look_hide"),
    (M::HideawayLinkReplaced, "gx-core::exec"),
];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::LookHideExilesFaceUp => Some("look-hide-exiles-face-up"),
        M::HideawayLinkReplaced => None,
    }
}
