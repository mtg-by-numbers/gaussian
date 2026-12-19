//! `gx-scenario::run::engine::mutant::m1_r7`: the wrong engines of the
//! M1R-7 lane. Seam stub (SEAM-M1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::hooks::Hooks;

group! {
    M1R7;
    /// `same_name` counts every candidate of the leg's filter whatever its
    /// name: "three lands" instead of "three lands with the same name"
    /// (CR 602.5b, 201.2).
    SameNameCountsAll,
    /// `requires::mode` passes a `SOURCE_MATCHES` leg without testing the
    /// source: "activate only if this is a creature" offered to a source that
    /// is not one (CR 602.5).
    SourceMatchesIgnored,
    /// `requires::history` holds a turn-tally leg without reading the tally:
    /// "activate only if a creature died this turn" offered when none has
    /// (CR 602.5b).
    ActHistoryIgnored,
    /// `requires::mode` drops the step half of a `YOUR_UPKEEP` leg:
    /// "activate only during your upkeep" offered in every step of the
    /// activator's turn (CR 602.5b, 503.1).
    UpkeepStepIgnored,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SameNameCountsAll, "same-name-counts-all"),
    (M::SourceMatchesIgnored, "source-matches-ignored"),
    (M::ActHistoryIgnored, "act-history-ignored"),
    (M::UpkeepStepIgnored, "upkeep-step-ignored"),
];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SameNameCountsAll,
        &["602.5b"],
        &["an-ability-activated-only-with-three-lands-of-one-name"],
    ),
    (
        M::SourceMatchesIgnored,
        &["602.5"],
        &[
            "an-ability-activated-only-if-its-source-has-power-four",
            "an-ability-activated-only-with-counters-on-its-source",
            "a-real-mana-ability-needs-oil-counters-on-its-source",
            "an-ability-activated-only-while-its-source-is-in-combat",
            "an-ability-activated-only-while-its-source-lacks-defender",
        ],
    ),
    (
        M::ActHistoryIgnored,
        &["602.5"],
        &["an-ability-activated-only-if-a-creature-died-this-turn"],
    ),
    (
        M::UpkeepStepIgnored,
        &["602.5"],
        &["a-real-ability-activated-only-during-your-upkeep"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::SameNameCountsAll,
        "gx-core::control::activate::costs::requires",
    ),
    (
        M::SourceMatchesIgnored,
        "gx-core::control::activate::costs::requires",
    ),
    (
        M::ActHistoryIgnored,
        "gx-core::control::activate::costs::requires",
    ),
    (
        M::UpkeepStepIgnored,
        "gx-core::control::activate::costs::requires",
    ),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
