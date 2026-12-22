// group: RulesSortF + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::rules_sort_f`: engine points for the ids
//! of CR 103 to 122 proved in #4859, batch 6. A variant is a one-line wrong
//! branch behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

group! {
    RulesSortF;
    /// The copy of a card cast from exile is never finished being cast, so
    /// no ability that watches casts sees it (wrong, CR 112.1b).
    CardCopyCastNotACast,
    /// A target changed by an effect is kept out of the list when it already
    /// is a target of the spell (wrong, CR 115.7e).
    RetargetJudgedAgainstOldSet,
    /// The hybrid symbols of a special action's cost are not announced, so
    /// each is paid with its first option unasked (wrong, CR 118.13c).
    SpecialActionHybridUnasked,
    /// The hybrid symbols of a resolution payment are not announced, so each
    /// is paid with its first option unasked (wrong, CR 118.13b).
    PayHybridUnasked,
    /// A target already illegal as new targets are chosen is judged with the
    /// new ones, so keeping it undoes every choice (wrong, CR 115.7d).
    NewTargetsRejectStale,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CardCopyCastNotACast, "card-copy-cast-not-a-cast"),
    (M::RetargetJudgedAgainstOldSet, "retarget-judged-against-old-set"),
    (M::SpecialActionHybridUnasked, "special-action-hybrid-unasked"),
    (M::PayHybridUnasked, "pay-hybrid-unasked"),
    (M::NewTargetsRejectStale, "new-targets-reject-stale"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CardCopyCastNotACast,
        &["112.1b"],
        &["a-cast-copy-of-a-card-is-a-spell"],
    ),
    (
        M::RetargetJudgedAgainstOldSet,
        &["115.7e"],
        &["only-the-final-set-of-changed-targets-is-checked"],
    ),
    (
        M::SpecialActionHybridUnasked,
        &["118.13c"],
        &["a-hybrid-symbol-of-a-special-action-is-chosen-just-before-paying"],
    ),
    (
        M::PayHybridUnasked,
        &["118.13b"],
        &[
            "a-hybrid-symbol-of-a-resolution-cost-is-chosen-just-before-paying",
            "extort-asks-which-half-is-paid-once-it-is-accepted",
        ],
    ),
    (
        M::NewTargetsRejectStale,
        &["115.7d"],
        &["new-targets-change-one-and-leave-an-illegal-other"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CardCopyCastNotACast, "gx-core::control::cast"),
    (M::RetargetJudgedAgainstOldSet, "gx-core::control::cast"),
    (M::SpecialActionHybridUnasked, "gx-core::control::special"),
    (M::PayHybridUnasked, "gx-core::exec::pay"),
    (M::NewTargetsRejectStale, "gx-core::control::cast::resolving"),
];
