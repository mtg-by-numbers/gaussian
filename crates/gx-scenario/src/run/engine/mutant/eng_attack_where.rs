// group: EngAttackWhere + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_attack_where`: the engine points for
//! attack restrictions that name a player ("can't attack you", CR 508.1c,
//! 802.3a). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

// Every wrong engine breaks the where-check, so the names share it.
#![allow(clippy::enum_variant_names)]

group! {
    EngAttackWhere;
    /// The where-check is not read: every defender is offered.
    AttackWhereIgnored,
    /// The where-check names every defender, not only the ones it names.
    AttackWhereForbidsAll,
    /// A creature that must attack is owed even with no defender it may attack.
    AttackWhereOwed,
    /// Only the last player a creature attacked this turn is remembered.
    LastAttackedOnly,
    /// A planeswalker of a player the creature attacked is barred too.
    AttackedBarsWalkers,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AttackWhereIgnored, "attack-where-ignored"),
    (M::AttackWhereForbidsAll, "attack-where-forbids-all"),
    (M::AttackWhereOwed, "attack-where-owed"),
    (M::LastAttackedOnly, "only-the-last-attacked-player-counts"),
    (M::AttackedBarsWalkers, "attacked-player-bars-their-planeswalkers"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AttackWhereIgnored,
        &["802.3a"],
        &[
            "a-creature-cant-attack-the-player-its-check-names",
            "a-creature-under-an-opponent-attacks-each-combat-but-never-its-owner",
        ],
    ),
    (
        M::AttackWhereForbidsAll,
        &["802.3a"],
        &[
            "a-creature-cant-attack-the-player-its-check-names",
            "a-creature-under-an-opponent-attacks-each-combat-but-never-its-owner",
        ],
    ),
    (
        M::AttackWhereOwed,
        &["802.3a"],
        &["a-required-attacker-with-no-defender-it-may-attack-is-not-owed"],
    ),
    (M::LastAttackedOnly, &["508.6"], &["a-real-creature-attacks-each-player-once-in-the-combats-it-adds"]),
    (M::AttackedBarsWalkers, &["508.1b"], &["a-real-creature-may-attack-a-planeswalker-of-the-player-it-attacked"]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AttackWhereIgnored, "gx-core::control::combat::checks"),
    (M::AttackWhereForbidsAll, "gx-core::control::combat::checks"),
    (M::AttackWhereOwed, "gx-core::control::combat::attack"),
    (M::LastAttackedOnly, "gx-core::control::combat::declared"),
    (M::AttackedBarsWalkers, "gx-core::control::combat::checks::attack_where"),
];
