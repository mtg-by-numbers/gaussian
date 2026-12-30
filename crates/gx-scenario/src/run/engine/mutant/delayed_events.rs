// group: DelayedEvents + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::delayed_events`: wrong engines of a delayed trigger that waits for one
//! combat, for damage to one player or for a creature that attacks alone (CR 603.7b, 603.7c).

group! {
    DelayedEvents;
    /// A trigger for this combat lasts past the combat phase and the turn (wrong, CR 511.3, 603.7b, 725.1d).
    CombatLasts,
    /// Damage to any player is heard as damage to the chosen one (wrong, CR 603.7c).
    AnyPlayerHit,
    /// A creature that attacks beside another is heard as one that attacks alone (wrong, CR 506.5).
    AloneUnread,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CombatLasts, "delayed-this-combat-lasts"),
    (M::AnyPlayerHit, "delayed-damage-to-any-player"),
    (M::AloneUnread, "attacks-alone-unread"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario file stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CombatLasts,
        &["511.3", "603.7c", "725.1d", "725.2"],
        &[
            "a-real-creatures-this-combat-trigger-is-gone-in-the-next-combat-of-the-turn",
            "a-real-creature-is-prepared-by-the-damage-of-its-target-in-that-combat-alone",
            "a-real-instant-takes-unblocked-attackers-out-of-that-combat-alone",
            "a-this-combat-trigger-is-gone-when-an-effect-ends-the-combat-phase",
            "a-this-combat-trigger-is-gone-when-an-effect-ends-the-turn-in-that-combat",
        ],
    ),
    (
        M::AnyPlayerHit,
        &["603.7c"],
        &["a-real-instant-makes-treasure-for-combat-damage-to-the-chosen-opponent-alone"],
    ),
    (
        M::AloneUnread,
        &["603.7c"],
        &["a-real-sagas-this-turn-trigger-waits-for-a-creature-that-attacks-alone"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CombatLasts, "gx-core::control::trigger"),
    (M::AnyPlayerHit, "gx-core::trigger"),
    (M::AloneUnread, "gx-core::trigger"),
];
