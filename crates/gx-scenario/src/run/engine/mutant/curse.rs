// group: Curse + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::curse`: wrong engines of an Aura that
//! enchants a player (CR 303.4, 702.5d, 704.5m, 800.4a): engine points,
//! in `gx-core::trigger`, `gx-core::exec` and `gx-view::sba_cand::attach`.

group! {
    Curse;
    /// "The upkeep of enchanted player" fires in the Aura's controller's
    /// upkeep instead (wrong, CR 303.4, 603.2).
    EnchantedPlayerIsController,
    /// An Aura on a player who has left the game stays on the battlefield
    /// (wrong, CR 704.5m, 800.4a).
    CurseStaysAfterPlayerLeaves,
    /// "Whenever enchanted player is attacked" hears an attack on any player
    /// (wrong, CR 508.3b, 303.4).
    CurseAttackAnyPlayer,
    /// "Each opponent attacking that player" is every opponent (wrong, CR 508.1b).
    OpponentsAttackingIgnored,
    /// "That player" of a Curse's body is the Aura's controller (wrong, CR
    /// 303.4, 701.3a).
    EnchantedReadIsController,
    /// A static's scope reads no player host: "creatures enchanted player
    /// controls" reaches nobody (wrong, CR 303.4, 613.6).
    StaticHostUnread,
    /// A trigger's filter reads no player host: "a land enchanted player
    /// controls" never matches (wrong, CR 303.4, 603.2).
    TriggerHostUnread,
    /// An Aura token made attached to a player is on the one who makes it (wrong, CR 303.4f).
    TokenOnItsMaker,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EnchantedPlayerIsController, "enchanted-player-is-controller"),
    (M::CurseStaysAfterPlayerLeaves, "curse-stays-after-player-leaves"),
    (M::CurseAttackAnyPlayer, "curse-attack-any-player"),
    (M::OpponentsAttackingIgnored, "opponents-attacking-ignored"),
    (M::EnchantedReadIsController, "enchanted-read-is-controller"),
    (M::StaticHostUnread, "curse-static-host-unread"),
    (M::TriggerHostUnread, "curse-trigger-host-unread"),
    (M::TokenOnItsMaker, "player-token-host-is-its-maker"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EnchantedPlayerIsController,
        &["702.5d"],
        &[
            "a-curse-doubles-the-life-only-the-player-it-is-attached-to-loses",
            "a-curse-cast-on-an-opponent-acts-only-in-that-players-upkeep",
            "a-curse-reacts-only-to-the-enchanted-player-drawing",
            "a-real-curse-counts-the-spells-of-the-player-it-enchants-and-pays-as-that-player-loses",
            "a-real-curse-grows-only-the-creature-that-damages-the-player-it-enchants",
        ],
    ),
    (
        M::CurseStaysAfterPlayerLeaves,
        &["704.5m"],
        &["a-curse-on-a-player-who-leaves-goes-to-the-graveyard"],
    ),
    (
        M::CurseAttackAnyPlayer,
        &["508.3b"],
        &[
            "a-curse-hears-an-attack-on-the-enchanted-player-alone",
            "a-curse-hears-each-creature-attacking-the-enchanted-player",
            "an-attacker-of-the-enchanted-player-is-the-creature-its-trigger-names",
        ],
    ),
    (
        M::OpponentsAttackingIgnored,
        &["508.1b"],
        &[
            "a-curse-hears-an-attack-on-the-enchanted-player-alone",
            "an-untap-curse-untaps-for-the-attacking-opponents-and-no-other",
        ],
    ),
    (
        M::EnchantedReadIsController,
        &["608.2h"],
        &["a-real-aura-on-a-player-still-creates-tokens-after-leaving"],
    ),
    (
        M::StaticHostUnread,
        &["302.4c"],
        &["a-curse-shrinks-only-the-creatures-the-enchanted-player-controls"],
    ),
    (
        M::TriggerHostUnread,
        &["702.5d"],
        &[
            "a-curse-answers-only-a-land-the-enchanted-player-plays",
            "a-real-curse-counts-the-spells-of-the-player-it-enchants-and-pays-as-that-player-loses",
        ],
    ),
    (M::TokenOnItsMaker, &["303.4f"], &["a-real-curse-token-made-by-a-death-doubles-the-life-the-target-opponent-loses"]),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EnchantedPlayerIsController, "gx-core::trigger"),
    (M::CurseStaysAfterPlayerLeaves, "gx-view::sba_cand"),
    (M::CurseAttackAnyPlayer, "gx-core::trigger"),
    (M::OpponentsAttackingIgnored, "gx-core::exec"),
    (M::EnchantedReadIsController, "gx-core::exec"),
    (M::StaticHostUnread, "gx-view::chars"),
    (M::TriggerHostUnread, "gx-core::trigger"),
    (M::TokenOnItsMaker, "gx-core::exec::attach"),
    // It names the host of the created token in place of the text (the rule row's home, CR 303.4f).
    (M::TokenOnItsMaker, "gx-core::control::choose"),
];
