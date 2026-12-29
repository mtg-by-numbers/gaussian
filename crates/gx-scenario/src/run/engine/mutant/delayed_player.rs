// group: DelayedPlayer + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::delayed_player`: wrong engines of a delayed
//! trigger's start, its kept player and its kept number (CR 603.7b, 603.7c, 505.1); debug builds only.

group! {
    DelayedPlayer;
    /// A delayed trigger made in an upkeep also runs at that upkeep, as if "the
    /// next turn's upkeep" were this one (wrong, CR 603.7b).
    NextUpkeepIsThisOne,
    /// The kept player is the trigger's controller, so the caster of the
    /// counterspell draws for both (wrong, CR 603.7c).
    TheCasterDrawsForBoth,
    /// "Your next main phase" is the next precombat one, so a trigger made in or before
    /// combat waits past the postcombat one (wrong, CR 505.1).
    NextMainIsPrecombat,
    /// The number a delayed trigger keeps is lost with the spell it was read from
    /// (wrong, CR 603.7c).
    KeptNumberForgotten,
    /// The card name a delayed trigger was made with is lost with the ability that chose it
    /// (wrong, CR 603.7c, 201.4).
    KeptNameForgotten,
    /// Every main phase after the first is the second one (wrong, CR 505.1b).
    LaterMainIsSecond,
}

pub const POINTS: &[(M, &str)] = &[
    (M::NextUpkeepIsThisOne, "delayed-next-upkeep-is-this-one"),
    (M::TheCasterDrawsForBoth, "delayed-player-is-controller"),
    (M::NextMainIsPrecombat, "next-main-is-precombat"),
    (M::KeptNumberForgotten, "delayed-number-forgotten"),
    (M::KeptNameForgotten, "delayed-name-forgotten"),
    (M::LaterMainIsSecond, "later-main-is-second"),
];

pub const ALL: &[(M, &[&str])] = &[];

pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::NextUpkeepIsThisOne,
        &["603.7b"],
        &["a-countered-spells-controller-draws-up-to-two-at-the-next-upkeep-made-in-an-upkeep"],
    ),
    (
        M::TheCasterDrawsForBoth,
        &["603.7c"],
        &[
            "a-countered-spells-controller-draws-up-to-two-at-the-next-upkeep",
            "a-real-pair-of-target-players-each-draw-at-the-next-turns-upkeep",
            "a-real-dead-creature-comes-back-under-a-chosen-opponent-at-the-end-step",
        ],
    ),
    (
        M::NextMainIsPrecombat,
        &["505.1"],
        &[
            "a-real-counter-in-a-main-phase-waits-for-the-next-one",
            "a-real-attacker-adds-mana-in-the-main-phase-after-combat",
            "a-real-sorcery-draws-in-the-next-main-phase-for-each-player-dealt-combat-damage",
        ],
    ),
    (
        M::KeptNumberForgotten,
        &["603.7c"],
        &[
            "a-real-counter-adds-the-spells-mana-value-in-your-next-main-phase",
            "a-real-counter-of-a-wizards-master-adds-the-mana-that-was-spent",
        ],
    ),
    (
        M::KeptNameForgotten,
        &["603.7c"],
        &["a-real-delayed-trigger-hears-only-creatures-of-the-name-chosen-as-it-was-made"],
    ),
    (
        M::LaterMainIsSecond,
        &["505.1b"],
        &[
            "a-real-added-main-phase-is-the-second-and-the-printed-one-the-third",
            "a-real-main-phase-added-after-the-second-is-the-third",
            "a-real-second-main-phase-trigger-comes-once-in-a-turn-of-four-main-phases",
        ],
    ),
];

pub const HOMES: &[(M, &str)] = &[
    (M::NextUpkeepIsThisOne, "gx-core::exec::delay"),
    (M::TheCasterDrawsForBoth, "gx-core::trigger"),
    (M::NextMainIsPrecombat, "gx-core::trigger::observe"),
    (M::KeptNumberForgotten, "gx-core::trigger"),
    (M::KeptNameForgotten, "gx-core::trigger::dmgtrig"),
    (M::LaterMainIsSecond, "gx-core::trigger::observe"),
];
