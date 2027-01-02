// group: RevealTop + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::reveal_top`: wrong lowerings and compiles of
//! "reveal the top card of a library, then act on it" (CR 701.20a, 608.2c, 608.2h),
//! behind `toggle::on("name")` ([`toggle`] names it).

group! {
    RevealTop;
    /// The type test of the revealed card passes every card (wrong, CR 608.2c).
    TestOfTopCardIgnored,
    /// The reveal is of the controller's library, not the named player's (wrong, CR 701.20a).
    TopCardOfTheController,
    /// The card revealed is the second from the top (wrong, CR 701.20a).
    SecondCardIsRevealed,
    /// "Still on top" holds even for a card that was cast (wrong, CR 701.20b, 400.7).
    StillOnTopAlways,
    /// The cap counts the lands, not their different names (wrong, CR 201.2, 202.3).
    LandNamesCountedAsLands,
    /// "Still on top" never holds, so the card kept is never drawn (wrong, CR 701.20b).
    StillOnTopNever,
    /// Copying a revealed card copies the source instead of the revealed card (wrong, CR 707.2, 701.20a).
    RevealedCopyKeepsSelf,
    /// A spell-type or mana-value filter on a `Matching` cast set is dropped (wrong, CR 601.3e, 608.2g).
    PlayMatchingDropsFilter,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TestOfTopCardIgnored,
        &["401.5"],
        &["a-revealed-land-goes-onto-the-battlefield-and-another-card-to-the-hand"],
    ),
    (
        M::TopCardOfTheController,
        &["508.5"],
        &["a-defending-seats-revealed-land-goes-to-its-owners-hand"],
    ),
    (
        M::SecondCardIsRevealed,
        &["608.2h"],
        &["you-lose-life-equal-to-the-mana-value-of-the-card-now-in-your-hand"],
    ),
    (
        M::StillOnTopAlways,
        &["608.2g"],
        &["a-revealed-card-within-the-cap-is-cast-and-not-drawn"],
    ),
    (
        M::LandNamesCountedAsLands,
        &["608.2h"],
        &["a-revealed-card-over-the-cap-is-not-offered-and-is-drawn"],
    ),
    (
        M::StillOnTopNever,
        &["608.2g"],
        &["a-kept-castable-card-is-drawn"],
    ),
    (
        M::RevealedCopyKeepsSelf,
        &["707.2"],
        &[
            "a-real-shapeshifter-reveals-a-top-creature-and-copies-it-with-flying-until-end-of-turn",
            "a-real-attacker-reveals-until-an-opponents-creature-and-copies-it-until-end-of-turn",
            "a-real-creature-reveals-a-top-creature-and-copies-it-onto-other-creatures-you-control",
            "a-real-enchantment-mills-an-opponents-top-creature-and-becomes-a-copy-of-it",
        ],
    ),
    (
        M::PlayMatchingDropsFilter,
        &["608.2g"],
        &["first-spell-reveal-decline-higher-mv-and-empty-library"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TestOfTopCardIgnored, "gx-front::lower::lanes::reveal_top"),
    (M::TopCardOfTheController, "gx-compile::routine::reveal_set"),
    (M::SecondCardIsRevealed, "gx-compile::routine::reveal_set"),
    (M::StillOnTopAlways, "gx-front::lower::lanes::reveal_top"),
    (M::LandNamesCountedAsLands, "gx-front::lower::lanes::reveal_top"),
    (M::StillOnTopNever, "gx-front::lower::lanes::reveal_top"),
    (M::RevealedCopyKeepsSelf, "gx-front::lower::lanes::reveal_top"),
    (M::PlayMatchingDropsFilter, "gx-front::lower::play"),
];

/// The toggle name a wrong lowering or compile turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::TestOfTopCardIgnored => "reveal-top-test-ignored",
        M::TopCardOfTheController => "reveal-top-of-the-controller",
        M::SecondCardIsRevealed => "reveal-top-reads-the-next-card",
        M::StillOnTopAlways => "reveal-top-still-on-top-always",
        M::LandNamesCountedAsLands => "reveal-top-land-names-counted-as-lands",
        M::StillOnTopNever => "reveal-top-still-on-top-never",
        M::RevealedCopyKeepsSelf => "revealed-copy-keeps-self",
        M::PlayMatchingDropsFilter => "play-matching-drops-filter",
    }
}
