// group: AttackDespite + HOMES + SCOPED + POINTS
//! Engine points: a creature that attacks as though something did not keep it from it, and whom
//! (CR 302.6, 508.1a, 609.4), behind `gx_state::mutant::on("name")` in a debug build
//! (docs/hld/16-scenarios.md, "Engine points").

group! {
    AttackDespite;
    /// Nothing lets a creature attack as though it had haste (wrong, CR 609.4).
    AttackDespiteUnread,
    /// A creature that may attack some players so attacks anyone (wrong, CR 508.1b).
    AttackDespiteAtAnyone,
    /// What a player did in their own last turn is what they did in the last turn of anyone (wrong, CR 500.1).
    OwnLastTurnIsTheLastTurn,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AttackDespiteUnread, "attack-despite-unread"),
    (M::AttackDespiteAtAnyone, "attack-despite-at-anyone"),
    (
        M::OwnLastTurnIsTheLastTurn,
        "own-last-turn-is-the-last-turn",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AttackDespiteUnread,
        &["609.4"],
        &[
            "a-real-enchanted-creature-attacks-though-it-is-new-and-has-no-haste",
            "a-real-creature-lets-new-creatures-attack-only-its-controllers-opponents",
        ],
    ),
    (
        M::AttackDespiteAtAnyone,
        &["609.4"],
        &[
            "a-real-creature-lets-new-creatures-attack-only-its-controllers-opponents",
            "a-real-defender-attacks-only-those-who-attacked-its-controller-in-their-last-turn",
        ],
    ),
    (
        M::OwnLastTurnIsTheLastTurn,
        &["508.6"],
        &["a-real-defender-attacks-only-those-who-attacked-its-controller-in-their-last-turn", "a-real-defender-asks-for-the-last-turn-of-each-player-though-it-was-an-extra-turn"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AttackDespiteUnread, "gx-core::control::combat"),
    (M::AttackDespiteAtAnyone, "gx-core::control::combat"),
    (M::OwnLastTurnIsTheLastTurn, "gx-core::control::turn"),
];
