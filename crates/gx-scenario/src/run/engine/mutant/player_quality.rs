// group: PlayerQuality + HOMES + SCOPED + POINTS
//! Engine points: what a player is or has, asked of a defending or an attacking player
//! (CR 508.1c, 509.1b), behind `gx_state::mutant::on("name")` in a debug build
//! (docs/hld/16-scenarios.md, "Engine points").

group! {
    PlayerQuality;
    /// The controller of the ability is asked, not the player (wrong, CR 508.1c, 509.1b).
    QualityOfTheAsker,
    /// "Can't block unless" is not read (wrong, CR 509.1b).
    BlockUnlessUnread,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::QualityOfTheAsker, "quality-of-the-asker"),
    (M::BlockUnlessUnread, "block-unless-unread"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::QualityOfTheAsker,
        &["508.1c"],
        &[
            "a-real-creature-attacks-only-a-player-with-fewer-creatures",
            "a-real-creature-attacks-and-blocks-by-lands",
            "a-real-creature-attacks-a-poisoned-player",
            "a-real-creature-attacks-the-monarch-alone",
            "a-real-creature-attacks-a-battle-protected-by-the-monarch",
            "a-real-creature-attacks-by-the-graveyard-of-the-defending-player",
        ],
    ),
    (
        M::BlockUnlessUnread,
        &["509.1b"],
        &[
            "real-creatures-block-only-with-more-creatures-than-the-attacking-player",
            "a-real-creature-attacks-and-blocks-by-lands",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::QualityOfTheAsker, "gx-core::target"),
    (M::BlockUnlessUnread, "gx-core::control::combat"),
];
