// group: EngStackAbility + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_stack_ability`: the engine points for a filter
//! that asks which sort of ability is on the stack and what its source is (CR 113.3,
//! 113.7, 113.8). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for each engine
//! call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngStackAbility;
    /// An activated ability reads as a triggered one and the reverse (wrong, CR 113.3b,
    /// 113.3c).
    AbilitySortsSwapped,
    /// An ability whose source is gone matches no word about a source (wrong, CR 113.7a,
    /// 608.2h).
    DepartedAbilitySourceUnread,
    /// The controller of an ability is the controller of its source (wrong, CR 113.8).
    AbilityOfItsSourcesController,
    /// The copy of an ability keeps its targets and its controller is asked nothing (wrong,
    /// CR 707.10c).
    AbilityNewTargetsSkipped,
    /// A spell with two targets has a single target (wrong, CR 115.9a).
    SingleTargetUncounted,
    /// A spell target that left the battlefield still matches (wrong, CR 115.9b).
    DepartedTargetStillMatches,
    /// Changing a target judges legality for the changer, not the spell's controller (wrong, CR 115.7a).
    MustChangeJudgesChangersController,
    /// An ability of a card in a hand is an ability of a permanent (wrong, CR 109.2, 113.7).
    AbilitySourceZoneIgnored,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AbilitySortsSwapped, "ability-sorts-swapped"),
    (
        M::DepartedAbilitySourceUnread,
        "departed-ability-source-unread",
    ),
    (
        M::AbilityOfItsSourcesController,
        "ability-of-its-sources-controller",
    ),
    (M::AbilityNewTargetsSkipped, "ability-new-targets-skipped"),
    (M::SingleTargetUncounted, "single-target-uncounted"),
    (
        M::DepartedTargetStillMatches,
        "departed-target-still-matches",
    ),
    (
        M::MustChangeJudgesChangersController,
        "must-change-judges-changers-controller",
    ),
    (M::AbilitySourceZoneIgnored, "ability-source-zone-ignored"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AbilitySortsSwapped,
        &["113.3b", "113.3c"],
        &["a-real-counter-of-an-activated-ability-takes-no-trigger-and-no-spell"],
    ),
    (
        M::DepartedAbilitySourceUnread,
        &["113.7a"],
        &["a-real-copy-of-an-ability-whose-artifact-was-sacrificed"],
    ),
    (
        M::AbilityOfItsSourcesController,
        &["113.8"],
        &["a-real-ability-stays-its-players-when-its-source-is-taken"],
    ),
    (
        M::AbilityNewTargetsSkipped,
        &["707.10c"],
        &["a-real-copy-of-a-triggered-ability-may-take-another-target"],
    ),
    (
        M::SingleTargetUncounted,
        &["115.9a"],
        &["a-real-change-of-a-target-has-to-name-another-one"],
    ),
    (
        M::DepartedTargetStillMatches,
        &["115.9b"],
        &["a-real-counter-ignores-a-target-that-is-gone"],
    ),
    (
        M::MustChangeJudgesChangersController,
        &["115.7a"],
        &["a-real-target-with-no-other-to-take-its-place-stays"],
    ),
    (
        M::AbilitySourceZoneIgnored,
        &["113.7"],
        &["a-real-ability-of-a-discarded-card-is-from-no-artifact-or-creature"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AbilitySortsSwapped, "gx-view::emblem"),
    (
        M::DepartedAbilitySourceUnread,
        "gx-core::target::ability_source",
    ),
    (
        M::AbilityOfItsSourcesController,
        "gx-core::target::ability_source",
    ),
    (M::AbilityNewTargetsSkipped, "gx-core::control::cast"),
    (M::SingleTargetUncounted, "gx-core::target::ability_source"),
    (
        M::DepartedTargetStillMatches,
        "gx-core::target::ability_source",
    ),
    (
        M::MustChangeJudgesChangersController,
        "gx-core::control::cast::must",
    ),
    (
        M::AbilitySourceZoneIgnored,
        "gx-core::target::ability_source",
    ),
];
