// group: EngBlocking + HOMES + SCOPED + POINTS
//! Wrong engines for "creatures blocking" an object, the other side of a block pair (CR 509.1g),
//! and for "attacking that player" of a trigger (CR 508.1b, 508.3a).

group! {
    EngBlocking;
    /// A creature that blocks any attacker counts as blocking the named one (wrong, CR 509.1g).
    AnyBlockerCounts,
    /// "Blocking it" is read as "blocked by it" (wrong, CR 509.1g, 509.1h).
    BlockingReadAsBlockedBy,
    /// A static ability does not see the creatures blocking its source (wrong, CR 611.3a).
    BlockingUnreadInStatics,
    /// A creature that attacks any player counts as attacking "that player" (wrong, CR 508.1b).
    AttackingAnyPlayer,
    /// "That player" of one creature's attack on a player is its own controller (wrong, CR 508.3a).
    AttackNamesTheAttacker,
    /// Nothing is kept of the creatures that were blocking an attacker that left (wrong, CR 608.2h).
    DepartedAttackerForgotten,
    /// A creature removed from combat after its attacker left was not blocking it (wrong, CR 608.2h).
    DepartedBlockersReadNow,
}

/// Engine point names.
pub const POINTS: &[(M, &str)] = &[
    (M::AnyBlockerCounts, "blocking-any-attacker"),
    (M::BlockingReadAsBlockedBy, "blocking-read-as-blocked-by"),
    (M::BlockingUnreadInStatics, "blocking-unread-in-statics"),
    (M::AttackingAnyPlayer, "attacking-any-player-is-that-player"),
    (M::AttackNamesTheAttacker, "attack-names-the-attacker"),
    (M::DepartedAttackerForgotten, "departed-attacker-keeps-no-blockers"),
    (M::DepartedBlockersReadNow, "departed-attackers-blockers-read-now"),
];

/// No rule-wide mutants.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario stems each kills.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AnyBlockerCounts,
        &["509.1g"],
        &[
            "a-real-trigger-counts-the-creatures-blocking-the-creature-it-is-about",
            "a-real-spell-returns-every-creature-paired-with-its-target",
        ],
    ),
    (
        M::BlockingReadAsBlockedBy,
        &["509.1g"],
        &[
            "a-real-trigger-counts-the-creatures-blocking-the-creature-it-is-about",
            "a-real-spell-returns-every-creature-paired-with-its-target",
        ],
    ),
    (
        M::BlockingUnreadInStatics,
        &["509.1g"],
        &["a-real-creature-gives-lifelink-to-what-blocks-it"],
    ),
    (
        M::AttackingAnyPlayer,
        &["508.3e"],
        &["a-real-first-strike-goes-only-to-an-attacker-of-the-attacked-player"],
    ),
    (
        M::AttackNamesTheAttacker,
        &["508.3a"],
        &["a-real-attack-on-one-of-your-opponents-costs-that-player-life"],
    ),
    (
        M::DepartedAttackerForgotten,
        &["608.2h"],
        &[
            "a-real-trigger-damages-what-blocked-its-source-as-it-left",
            "a-real-ability-still-hits-a-blocker-of-its-source-that-left",
            "a-real-creature-that-dies-with-a-blocker-destroys-the-other-one",
            "a-real-creature-that-dies-destroys-one-blocker-of-two-attackers",
            "a-real-creature-that-is-sacrificed-destroys-what-was-blocking-it-then",
            "a-real-creature-that-dies-in-a-second-combat-destroys-only-its-blocker-then",
            "a-real-end-of-combat-trigger-destroys-what-blocked-its-source-that-left",
            "a-real-ability-shrinks-the-blockers-of-its-source-that-left",
            "a-real-equipment-lets-its-creature-hit-a-blocker-though-it-left",
        ],
    ),
    (
        M::DepartedBlockersReadNow,
        &["608.2h"],
        &["a-real-trigger-damages-what-blocked-its-source-as-it-left", "a-real-creature-that-is-sacrificed-destroys-what-was-blocking-it-then"],
    ),
];

/// Module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AnyBlockerCounts, "gx-core::control::combat"),
    (M::BlockingReadAsBlockedBy, "gx-core::control::combat"),
    (M::BlockingUnreadInStatics, "gx-view::chars::attacked"),
    (M::AttackingAnyPlayer, "gx-core::control::combat"),
    (M::AttackNamesTheAttacker, "gx-core::trigger::attack"),
    (M::DepartedAttackerForgotten, "gx-state::event::emit"),
    (M::DepartedBlockersReadNow, "gx-core::control::combat"),
];
