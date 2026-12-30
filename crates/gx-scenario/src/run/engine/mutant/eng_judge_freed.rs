// group: EngJudgeFreed + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_judge_freed`: the engine points for a payment that gives up
//! for mana the permanent whose effect stops some (CR 601.2g, 605.3a, 611.3b; #7430). Compiled in a
//! debug build only.

group! {
    EngJudgeFreed;
    /// Each mana ability is read with every permanent still there, so a spell that is only paid once
    /// the permanent whose effect stops the mana is gone is hidden (wrong, CR 601.2g, 611.3b).
    JudgeFreedManaUnread,
    /// The mana that a land adds only while an effect lasts is lost, though it can be tapped before
    /// the source of the effect is given up (wrong, CR 601.2g, 605.3a).
    JudgeFreedManaOnlyAfter,
    /// One such permanent is given up and no second one after it (wrong, CR 601.2g, 611.3b).
    JudgeFreedManaByOneAlone,
    /// The spell is offered, and its payment offers to give it up, though it can be finished once the
    /// permanent is given up (wrong, CR 601.2g, 601.2h).
    PayWindowFreedManaUnread,
    /// The list of abilities goes on over the board of a payment that was tried for an earlier one and
    /// taken back, so an ability that board did not have is hidden (wrong, CR 602.2b).
    TrialLeavesItsBoard,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::JudgeFreedManaUnread, "judge-freed-mana-unread"),
    (M::JudgeFreedManaOnlyAfter, "judge-freed-mana-only-after"),
    (M::JudgeFreedManaByOneAlone, "judge-freed-mana-by-one-alone"),
    (M::PayWindowFreedManaUnread, "pay-window-freed-mana-unread"),
    (M::TrialLeavesItsBoard, "trial-leaves-its-board-to-the-list"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const LANDS: &str =
    "a-real-spell-is-castable-when-the-creature-that-changes-the-lands-is-given-up-for-mana";
const CREATURES: &str =
    "a-real-spell-is-castable-when-the-artifact-that-stops-the-creatures-is-given-up-for-mana";
const TWO: &str =
    "a-real-spell-is-castable-when-two-creatures-that-change-the-lands-are-given-up-for-mana";
const GIVEN: &str =
    "a-real-given-ability-is-offered-after-a-sacrifice-was-tried-for-an-earlier-one";
const BEFORE: &str = "a-land-is-tapped-for-mana-before-the-creature-that-changes-it-is-given-up";

/// Claim-scoped engine points: CR ids and the scenario file stems each must kill on an `[expect]`
/// fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::JudgeFreedManaUnread, &["601.2g"], &[LANDS, CREATURES, TWO, BEFORE]),
    (M::JudgeFreedManaOnlyAfter, &["601.2g"], &[BEFORE]),
    (M::JudgeFreedManaByOneAlone, &["601.2g"], &[TWO]),
    (M::PayWindowFreedManaUnread, &["601.2g"], &[LANDS]),
    (M::TrialLeavesItsBoard, &["602.2b"], &[GIVEN]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::JudgeFreedManaUnread, "gx-core::control::activate::question::freed"),
    (M::JudgeFreedManaOnlyAfter, "gx-core::control::activate::question::freed"),
    (M::JudgeFreedManaByOneAlone, "gx-core::control::activate::question::freed"),
    (M::PayWindowFreedManaUnread, "gx-core::control::activate::sacrifice::judged"),
    (M::TrialLeavesItsBoard, "gx-core::control::real"),
];
