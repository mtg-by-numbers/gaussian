// group: HeldObject + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::held_object`: the wrong readings of the object a delayed
//! trigger keeps (CR 400.7j, 603.7c, 701.21a), branches in `gx-front` and `gx-compile` behind
//! `toggle::on("name")` ([`toggle`] names them).

group! {
    HeldObject;
    /// A delayed trigger that keeps several objects keeps the first one only (wrong, CR 603.7c).
    KeptSetFirstOnly,
    /// A creature its controller is told to sacrifice stays when another player than the ability's controller has it (wrong, CR 701.21a).
    SacrificeByYouOnly,
    /// A test in the delayed body asks the source, not the object the trigger keeps (wrong, CR 603.7c).
    KeptObjectIsTheSource,
    /// The source phases out, not the object the trigger keeps (wrong, CR 603.7c).
    KeptAttackerStaysPhasedIn,
    /// What a delayed return put onto the battlefield is read as the source (wrong, CR 400.7j).
    ReturnMadeTheSource,
    /// The body of a trigger on the target's own event reads the source for "that creature" (wrong, CR 603.7c).
    FollowedTargetIsTheSource,
    /// The number a delayed trigger keeps is read of the countered spell as a card in the graveyard (wrong, CR 608.2h).
    KeptNumberReadAfterTheMove,
    /// "When that token leaves" is about the source (wrong, CR 603.7c).
    FollowedTokenIsTheSource,
    /// A card that its own cost moved isn't found by the delayed trigger that returns it (wrong, CR 400.7j).
    OwnCostCardForgotten,
    /// It finds that card in the zone the cost names only (wrong, CR 400.7j, 614.6).
    OwnCostCardElsewhereLost,
    /// The followed object that the trigger itself exiled is read as the source (wrong, CR 603.7c).
    MovedFollowedIsTheSource,
    /// A trigger that lasts for the turn keeps no card that a move before it made (wrong, CR 603.7c).
    MadeCardForgotten,
    /// A delayed sacrifice's "if you/they do" follow-up runs even when the held creature was not sacrificed (wrong, CR 603.7c, 701.21a).
    HeldSacrificeIfDropped,
    /// An unattach of the object a delayed trigger holds does nothing (wrong, CR 603.7c).
    HeldUnattachDropped,
    /// An optional attach drops what "if you do" says (wrong, CR 608.2d).
    AttachIfYouDoDropped,
}

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::MovedFollowedIsTheSource,
        &["603.7c"],
        &["a-real-followed-creature-that-its-trigger-exiles-returns-under-its-owners-control"],
    ),
    (
        M::MadeCardForgotten,
        &["603.7c"],
        &["a-real-sorcery-copies-the-card-it-exiled-for-each-creature-that-deals-its-damage"],
    ),
    (
        M::HeldSacrificeIfDropped,
        &["603.7c"],
        &["a-real-combat-steal-instant-sacrifices-at-end-step-and-gains-toughness-life"],
    ),
    (M::KeptSetFirstOnly, &["603.7c"], &["a-real-delayed-destruction-takes-the-target-and-its-source"]),
    (
        M::SacrificeByYouOnly,
        &["701.21a"],
        &[
            "a-real-delayed-sacrifice-is-made-by-the-creatures-new-controller",
            "a-real-golem-blocker-sacrifices-at-end-of-combat-and-creates-a-wall-token",
        ],
    ),
    (M::KeptObjectIsTheSource, &["603.7c"], &["a-real-taken-creature-of-small-mana-value-is-sacrificed-later"]),
    (M::KeptAttackerStaysPhasedIn, &["603.7c"], &["a-real-attacker-phases-out-at-end-of-combat"]),
    (M::ReturnMadeTheSource, &["400.7j"], &["a-real-enchantment-returns-every-creature-with-haste-at-the-next-combat"]),
    (
        M::FollowedTargetIsTheSource,
        &["603.7c"],
        &["a-real-burn-spell-hits-the-controller-of-the-creature-it-killed", "a-real-spell-pumps-its-target-once-it-is-blocked",
            "a-real-creature-that-dealt-damage-returns-to-its-owners-hand", "a-real-pair-of-unblockable-creatures-each-return-when-they-deal-damage", "a-real-stolen-equipment-comes-off-when-its-controller-loses-it"],
    ),
    (M::KeptNumberReadAfterTheMove, &["608.2h"], &["a-real-counter-of-a-wizards-master-adds-the-mana-that-was-spent"]),
    (
        M::OwnCostCardElsewhereLost,
        &["603.7c"],
        &["a-real-host-that-its-cost-exiled-comes-back-all-the-same", "a-real-host-that-an-opponents-rule-sent-to-exile-comes-back"],
    ),
    (
        M::OwnCostCardForgotten,
        &["603.7c"],
        &["a-real-blade-comes-back-from-exile-when-its-spirit-dies"],
    ),
    (
        M::FollowedTokenIsTheSource,
        &["603.7c"],
        &["a-real-maker-is-sacrificed-when-its-twin-leaves", "a-real-maker-with-two-twins-is-sacrificed-when-one-of-them-leaves", "a-real-blade-comes-back-from-exile-when-its-spirit-dies"],
    ),
    (
        M::HeldUnattachDropped,
        &["603.7c"],
        &["a-real-sorcery-lends-a-creature-and-unattaches-the-equipment-at-the-end-step"],
    ),
    (
        M::AttachIfYouDoDropped,
        &["603.7c"],
        &["a-real-sorcery-lends-a-creature-and-unattaches-the-equipment-at-the-end-step"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::KeptSetFirstOnly, "gx-compile::routine::delayed_trigger"),
    (M::SacrificeByYouOnly, "gx-compile::routine::sacrifice_special"),
    (M::KeptObjectIsTheSource, "gx-front::lower::lanes::held_ref"),
    (M::KeptAttackerStaysPhasedIn, "gx-front::lower::keyword_act"),
    (M::ReturnMadeTheSource, "gx-front::lower::lanes::held_ref"),
    (M::FollowedTargetIsTheSource, "gx-front::lower::lanes::sb_delayed"),
    (M::KeptNumberReadAfterTheMove, "gx-compile::routine::targets"),
    (M::FollowedTokenIsTheSource, "gx-compile::routine::delayed_trigger"),
    (M::OwnCostCardElsewhereLost, "gx-compile::routine::delayed_trigger"),
    (M::OwnCostCardForgotten, "gx-front::lower::lanes::m1p_delayed"),
    (M::MovedFollowedIsTheSource, "gx-front::lower::lanes::sb_delayed"),
    (M::MadeCardForgotten, "gx-front::lower::lanes::sb_delayed"),
    (M::HeldSacrificeIfDropped, "gx-front::lower::lanes::held_ref"),
    (M::HeldUnattachDropped, "gx-compile::routine::keyword_act"),
    (M::AttachIfYouDoDropped, "gx-compile::routine::attach"),
];

/// The toggle name a wrong lowering turns on in `gx_front::toggle` or `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::KeptSetFirstOnly => "held-union-first-only",
        M::SacrificeByYouOnly => "held-sacrifice-by-you-only",
        M::KeptObjectIsTheSource => "held-object-is-the-source",
        M::KeptAttackerStaysPhasedIn => "held-phase-out-is-the-source",
        M::ReturnMadeTheSource => "held-return-made-the-source",
        M::FollowedTargetIsTheSource => "followed-target-is-the-source",
        M::KeptNumberReadAfterTheMove => "kept-number-read-after-the-move",
        M::FollowedTokenIsTheSource => "followed-token-is-the-source",
        M::OwnCostCardElsewhereLost => "held-cost-card-in-the-graveyard-only",
        M::OwnCostCardForgotten => "own-cost-card-forgotten",
        M::MovedFollowedIsTheSource => "moved-followed-object-is-the-source",
        M::MadeCardForgotten => "made-card-forgotten",
        M::HeldSacrificeIfDropped => "held-sacrifice-if-dropped",
        M::HeldUnattachDropped => "held-unattach-dropped",
        M::AttachIfYouDoDropped => "attach-if-you-do-dropped",
    }
}
