// group: EngNoCombatDamage + HOMES + SCOPED + POINTS
//! Wrong engines for "assigns no combat damage this turn" (CR 510.1a, 611.2c).

group! {
    EngNoCombatDamage;
    /// The creature deals its combat damage all the same (wrong, CR 510.1a).
    NoCombatDamageIgnored,
    /// No creature assigns combat damage, not only the effect's own object (wrong, CR 611.2c).
    NoCombatDamageForAll,
}

/// Engine point names.
pub const POINTS: &[(M, &str)] = &[
    (M::NoCombatDamageIgnored, "no-combat-damage-ignored"),
    (M::NoCombatDamageForAll, "no-combat-damage-for-all"),
];

/// No rule-wide mutants.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario stems each kills.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::NoCombatDamageIgnored,
        &["510.1a"],
        &[
            "a-real-unblocked-creature-draws-a-card-and-deals-no-damage",
            "a-real-blocked-creature-that-assigns-none-is-still-dealt-damage",
        ],
    ),
    (
        M::NoCombatDamageForAll,
        &["510.1a"],
        &[
            "a-real-unblocked-creature-draws-a-card-and-deals-no-damage",
            "a-real-blocked-creature-that-assigns-none-is-still-dealt-damage",
        ],
    ),
];

/// Module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::NoCombatDamageIgnored, "gx-core::control::combat::checks"),
    (M::NoCombatDamageForAll, "gx-core::control::combat::checks"),
];
