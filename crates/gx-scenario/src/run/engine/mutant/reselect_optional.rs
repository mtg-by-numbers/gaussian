// group: ReselectOptional + HOMES + SCOPED + POINTS
//! Engine points: an attacker whose controller of the effect may leave it as it is (CR 506.4c, 508.7),
//! behind `gx_state::mutant::on("name")` in a debug build (docs/hld/16-scenarios.md, "Engine points").

group! {
    ReselectOptional;
    /// A creature that attacks nothing has to attack something again (wrong, CR 508.7).
    ReselectIsNotOptional,
    /// Removing an attacked planeswalker or battle leaves its attackers naming it (wrong, CR 506.4c).
    AttackedLeaveKeepsTarget,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ReselectIsNotOptional, "reselect-is-not-optional"),
    (M::AttackedLeaveKeepsTarget, "attacked-leave-keeps-target"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ReselectIsNotOptional,
        &["508.7"],
        &[
            "a-real-creature-may-leave-an-attacker-attacking-nothing",
            "a-real-flyer-skips-departed-attacker-and-leaves-one-attacking-nothing",
        ],
    ),
    (
        M::AttackedLeaveKeepsTarget,
        &["506.4c"],
        &[
            "a-real-reselect-spell-moves-one-attacker-to-a-stolen-planeswalker-and-leaves-the-other-attacking-nothing",
            "a-real-reselect-spell-moves-both-attackers-to-a-stolen-planeswalker-under-the-new-defender",
            "a-real-flyer-moves-one-attacker-to-a-stolen-planeswalker-and-leaves-the-other-attacking-nothing",
            "a-real-enchantment-moves-one-attacker-to-a-stolen-planeswalker-and-the-unreselected-deals-none",
            "a-real-reselect-spell-moves-one-attacker-to-a-battle-that-lost-and-regained-its-type",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ReselectIsNotOptional, "gx-core::exec::reselect"),
    (M::AttackedLeaveKeepsTarget, "gx-state::event::emit::combat"),
];
