// group: RulesSortC + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::rules_sort_c`: engine points for the
//! ids of CR 106 and 107 proved in #4859, batch 3. A variant is a one-line
//! wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

group! {
    RulesSortC;
    /// A chapter ability hears lore counters put onto any Saga, so a second
    /// Saga entering triggers the chapter of one already past it (wrong, CR
    /// 107.15).
    ChapterHearsAnySaga,
    /// A chapter ability reads the lore count before the counters as one below
    /// the count after, so a batch of several counters misses the chapters it
    /// crosses before its last (wrong, CR 107.15a).
    ChapterBeforeAssumesOneCounter,
    /// The level bar's static half is lost: an ability printed under a bar
    /// works at level 1 (wrong, CR 107.16).
    ClassTriggerLevelGateDropped,
    /// A Class ability printed with a level bar works at exactly that level
    /// and not above it, so a level 2 trigger ends once the Class is level 3
    /// (wrong, CR 107.16a).
    ClassTriggerEndsAboveItsLevel,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ChapterHearsAnySaga, "chapter-hears-any-saga"),
    (M::ChapterBeforeAssumesOneCounter, "chapter-before-assumes-one-counter"),
    (M::ClassTriggerLevelGateDropped, "class-trigger-level-gate-dropped"),
    (M::ClassTriggerEndsAboveItsLevel, "class-trigger-ends-above-its-level"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ChapterHearsAnySaga,
        &["107.15"],
        &["a-chapter-symbol-hears-only-lore-counters-put-on-its-own-saga"],
    ),
    (
        M::ChapterBeforeAssumesOneCounter,
        &["107.15a"],
        &["a-chapter-symbol-hears-only-lore-counters-put-on-its-own-saga"],
    ),
    (
        M::ClassTriggerLevelGateDropped,
        &["107.16"],
        &["a-class-ability-works-at-its-level-and-every-level-above"],
    ),
    (
        M::ClassTriggerEndsAboveItsLevel,
        &["107.16a"],
        &["a-class-ability-works-at-its-level-and-every-level-above"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ChapterHearsAnySaga, "gx-core::trigger::program::chapter"),
    (M::ChapterBeforeAssumesOneCounter, "gx-core::trigger::program::chapter"),
    (M::ClassTriggerLevelGateDropped, "gx-view::trig_index::rebuild"),
    (M::ClassTriggerEndsAboveItsLevel, "gx-view::trig_index::rebuild"),
];
