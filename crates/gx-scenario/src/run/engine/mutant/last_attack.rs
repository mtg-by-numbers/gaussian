// group: LastAttack + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::last_attack`: wrong answers to "it attacked during its
//! controller's last turn" (CR 508.1, 500.1) and to "it hasn't dealt damage yet" (CR 120.2a): engine points.

group! {
    LastAttack;
    /// The last turn of any player counts, a former controller's too (CR 109.4).
    LastAttackOfAnyPlayer,
    /// A creature that once attacked stays marked (CR 500.1).
    LastAttackInAnyTurnBefore,
    /// Any damage a permanent dealt counts as combat damage (CR 510.2).
    AnyDamageDealtIsCombat,
    /// Damage that was no combat damage is not kept (CR 120.2a).
    OnlyCombatDamageIsKept,
    /// The first combat damage of a permanent that dealt other damage in the turn is seen only at the next walk
    /// (CR 611.3a).
    HasDealtNotRewalked,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LastAttackOfAnyPlayer, "last-attack-of-any-player"),
    (
        M::LastAttackInAnyTurnBefore,
        "last-attack-is-any-turn-before",
    ),
    (M::AnyDamageDealtIsCombat, "any-damage-dealt-is-combat"),
    (M::OnlyCombatDamageIsKept, "only-combat-damage-is-kept"),
    (M::HasDealtNotRewalked, "has-dealt-not-rewalked"),
];

/// No variant is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const KINDS: &str = "a-real-creature-keeps-hexproof-until-its-first-damage-of-the-kind-named";
const NEXT: &str = "a-real-creature-that-attacked-stays-home-in-its-controllers-next-turn";

/// Claim-scoped variants: CR ids and the scenario file stems each must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LastAttackOfAnyPlayer,
        &["508.1"],
        &["a-real-creature-that-changed-hands-answers-for-its-new-controllers-last-turn"],
    ),
    (M::LastAttackInAnyTurnBefore, &["508.1"], &[NEXT]),
    (M::AnyDamageDealtIsCombat, &["611.3a"], &[KINDS]),
    (M::OnlyCombatDamageIsKept, &["611.3a"], &[KINDS]),
    (M::HasDealtNotRewalked, &["611.3a"], &[KINDS]),
];

/// The module each variant breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LastAttackOfAnyPlayer, "gx-view::chars::last_attack"),
    (
        M::LastAttackInAnyTurnBefore,
        "gx-core::control::last_attacks",
    ),
    (M::AnyDamageDealtIsCombat, "gx-view::chars::last_attack"),
    (M::OnlyCombatDamageIsKept, "gx-core::replace::has_dealt"),
    (M::HasDealtNotRewalked, "gx-view::derive::dynamic"),
];
