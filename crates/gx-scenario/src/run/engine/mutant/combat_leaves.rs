// group: CombatLeaves + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::combat_leaves`: the wrong compiles of an effect that removes
//! a creature from combat and of one that lasts until end of combat (CR 506.4, 500.5a); debug builds only.

group! {
    CombatLeaves;
    /// "Remove it from combat" leaves the creature attacking or blocking (wrong, CR 506.4).
    RemoveFromCombatDropped,
    /// "Remove that creature from combat" removes the source of the ability (wrong, CR 506.4).
    RemoveFromCombatTakesTheSource,
    /// "Until end of combat" lasts until the cleanup step (wrong, CR 500.5a).
    EndOfCombatLastsTheTurn,
}

/// The compile toggle each wrong compile turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::RemoveFromCombatDropped => "remove-from-combat-dropped",
        M::RemoveFromCombatTakesTheSource => "remove-from-combat-takes-the-source",
        M::EndOfCombatLastsTheTurn => "end-of-combat-lasts-the-turn",
    }
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong compile, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::RemoveFromCombatDropped,
        &["506.4"],
        &[
            "a-real-blocked-attacker-that-is-removed-from-combat-deals-and-takes-no-damage",
            "a-real-land-removes-one-attacker-and-leaves-the-other",
            "a-real-aura-taps-its-host-and-takes-it-out-of-combat",
        ],
    ),
    (
        M::RemoveFromCombatTakesTheSource,
        &["506.4"],
        &["a-real-watcher-removes-the-blocked-creature-and-not-itself"],
    ),
    (
        M::EndOfCombatLastsTheTurn,
        &["500.5a"],
        &[
            "a-real-pump-until-end-of-combat-is-gone-in-the-second-main-phase",
            "a-real-artifact-is-a-creature-until-end-of-combat",
        ],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::RemoveFromCombatDropped,
        "gx-compile::routine::m1p_combat",
    ),
    (
        M::RemoveFromCombatTakesTheSource,
        "gx-front::lower::lanes::leave_combat",
    ),
    (M::EndOfCombatLastsTheTurn, "gx-front::lower::effects"),
];
