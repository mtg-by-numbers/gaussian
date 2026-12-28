// group: LastAttack + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::last_attack`: wrong answers to "it attacked during its
//! controller's last turn" (CR 508.1, 500.1): engine points.

group! {
    LastAttack;
    /// The last turn of any player counts, a former controller's too (CR 109.4).
    LastAttackOfAnyPlayer,
    /// A creature that once attacked stays marked (CR 500.1).
    LastAttackInAnyTurnBefore,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LastAttackOfAnyPlayer, "last-attack-of-any-player"),
    (
        M::LastAttackInAnyTurnBefore,
        "last-attack-is-any-turn-before",
    ),
];

/// No variant is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const NEXT: &str = "a-real-creature-that-attacked-stays-home-in-its-controllers-next-turn";

/// Claim-scoped variants: CR ids and the scenario file stems each must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LastAttackOfAnyPlayer,
        &["508.1"],
        &["a-real-creature-that-changed-hands-answers-for-its-new-controllers-last-turn"],
    ),
    (M::LastAttackInAnyTurnBefore, &["508.1"], &[NEXT]),
];

/// The module each variant breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LastAttackOfAnyPlayer, "gx-view::chars::last_attack"),
    (
        M::LastAttackInAnyTurnBefore,
        "gx-core::control::last_attacks",
    ),
];
