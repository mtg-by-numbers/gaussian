// group: LibraryEnds + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::library_ends`: wrong engines for cards that a replacement effect puts on one end
//! of a library (CR 401.4, 614.1a). Wrong compiles behind a branch ([`toggle`]), and engine points.

group! {
    LibraryEnds;
    /// Two that go there at one time lie in the order of the batch, and nobody is asked (CR 401.4).
    OrderUnasked,
    /// What goes on the bottom goes on top (CR 614.1a).
    BottomIsTop,
    /// "Enchanted player's graveyard" is that of the Aura's controller (CR 303.4, 108.3).
    EnchantedOwnsReadsYou,
    /// "Instead of putting it anywhere else" of a discarded card is about the graveyard alone (CR 614.1a).
    AnywhereElseIsTheGraveyard,
}

/// The `gx_state::mutant::on` name of each engine point.
pub const POINTS: &[(M, &str)] = &[
    (M::OrderUnasked, "library-order-unasked"),
    (M::BottomIsTop, "replaced-bottom-is-top"),
];

/// None is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// The CR ids and the scenarios each must fail on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::OrderUnasked, &["401.4"], &[
        "two-real-creatures-that-die-at-one-time-go-on-top-in-the-order-their-owner-picks",
        "three-real-creatures-that-die-at-one-time-go-under-the-library-one-after-another",
        "real-creatures-that-go-to-both-ends-of-a-library-are-ordered-at-each-end",
        "the-owner-of-a-real-stolen-creature-orders-it-in-their-library",
    ]),
    (M::BottomIsTop, &["614.1a"], &["a-real-creature-that-would-die-goes-under-its-owners-library"]),
    (M::EnchantedOwnsReadsYou, &["614.1a"], &["a-real-token-of-the-enchanted-player-dies-beside-a-card-that-goes-under-the-library"]),
    (M::AnywhereElseIsTheGraveyard, &["614.1a"], &["a-card-on-its-way-to-exile-for-madness-may-still-go-on-top"]),
];

/// The module each breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OrderUnasked, "gx-core::control::replace::entry"),
    (M::BottomIsTop, "gx-core::replace::zone_redirect"),
    (M::EnchantedOwnsReadsYou, "gx-compile::filter"),
    (M::AnywhereElseIsTheGraveyard, "gx-compile::routine::m1p_zonerepl"),
];

/// The branch a wrong compile turns on; an engine point has none.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::EnchantedOwnsReadsYou => Some("enchanted-owns-reads-you"),
        M::AnywhereElseIsTheGraveyard => Some("anywhere-else-is-the-graveyard"),
        _ => None,
    }
}
