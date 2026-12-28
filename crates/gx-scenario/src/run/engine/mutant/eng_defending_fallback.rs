// group: EngDefendingFallback + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_defending_fallback`: the engine point
//! for the defending-player fallback of a trigger whose attacker left combat
//! (CR 508.5, 509.3e). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngDefendingFallback;
    /// An ability whose attacker attacks no more reads the player its event names as the
    /// defending player, not the one it keeps (CR 508.5, 603.2).
    DefendingFallbackIgnoresOnAttacks,
    /// A blocked trigger that an effect staged (a change row) saves no
    /// defending seat (CR 508.5, 509.3c, 603.7c).
    BecomeBlockedSavesNoDefender,
    /// An attacking creature's activated ability saves no defending seat, so
    /// it reads none once its source left combat (CR 508.5).
    ActivationSavesNoDefender,
    /// The trigger of an attacker no creature blocked keeps no defending seat, so it
    /// reads none once its source left combat (CR 508.5, 509.3g).
    UnblockedKeepsNoDefender,
    /// A creature that has left combat has no defending player, in its own dies trigger or in an
    /// ability activated later (CR 508.5).
    LeftAttackerNamesNobody,
    /// "If you're the defending player" asks whom the ability's source attacks, not the creature
    /// whose attack it hears (CR 508.5, 603.4).
    EventDefenderIsTheSources,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::DefendingFallbackIgnoresOnAttacks,
        "defending-fallback-ignores-on-attacks",
    ),
    (
        M::BecomeBlockedSavesNoDefender,
        "become-blocked-saves-no-defender",
    ),
    (
        M::ActivationSavesNoDefender,
        "activation-saves-no-defender",
    ),
    (M::UnblockedKeepsNoDefender, "unblocked-keeps-no-defender"),
    (M::LeftAttackerNamesNobody, "left-attacker-names-nobody"),
    (
        M::EventDefenderIsTheSources,
        "event-defender-is-the-sources",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DefendingFallbackIgnoresOnAttacks,
        &["508.5"],
        &[
            "an-ability-waiting-in-a-full-combat-keeps-the-player-its-source-attacked",
            "a-trigger-waiting-in-a-full-combat-keeps-the-player-its-source-attacked",
        ],
    ),
    (
        M::BecomeBlockedSavesNoDefender,
        &["508.5"],
        &["a-trigger-of-a-creature-made-blocked-in-a-full-combat-keeps-the-player-it-attacked"],
    ),
    (
        M::ActivationSavesNoDefender,
        &["508.5"],
        &["an-ability-waiting-in-a-full-combat-keeps-the-player-its-source-attacked"],
    ),
    (
        M::UnblockedKeepsNoDefender,
        &["508.5"],
        &["a-trigger-waiting-in-a-full-combat-keeps-the-player-its-source-attacked"],
    ),
    (
        M::LeftAttackerNamesNobody,
        &["508.5"],
        &[
            "a-dies-trigger-of-an-attacker-names-the-player-it-was-attacking",
            "an-ability-activated-after-the-attacker-left-combat-names-the-player-it-was-attacking",
            "an-attacker-that-left-combat-and-then-died-names-the-player-it-was-attacking",
            "a-creature-that-attacked-twice-names-the-player-it-attacked-last",
            "a-creature-put-back-on-the-attack-names-the-player-it-attacks-now",
        ],
    ),
    (
        M::EventDefenderIsTheSources,
        &["508.5"],
        &[
            "a-real-ogre-hears-only-the-creatures-that-attack-its-controller",
            "a-real-ogre-asks-the-attacker-to-pay-for-each-creature",
            "a-real-ogre-hears-an-attack-on-its-controllers-planeswalker",
            "a-real-ogre-hears-an-attack-on-the-battle-its-controller-protects",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::DefendingFallbackIgnoresOnAttacks,
        "gx-core::control::combat::defended",
    ),
    (M::BecomeBlockedSavesNoDefender, "gx-core::trigger"),
    (
        M::ActivationSavesNoDefender,
        "gx-core::control::activate::stages",
    ),
    (M::UnblockedKeepsNoDefender, "gx-core::trigger"),
    (
        M::LeftAttackerNamesNobody,
        "gx-core::control::combat::defended",
    ),
    (M::EventDefenderIsTheSources, "gx-core::trigger::cond"),
];
