// group: CrKeywords4 + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_keywords_4`: a wrong engine of its own
//! for the keywords built in #4858's fourth batch (bargain, surge, undaunted). Each is a wrong
//! lowering behind `toggle::on("name")` ([`toggle`] names it); debug builds only.

group! {
    CrKeywords4;
    /// Bargain takes any permanent for its cost (wrong, CR 702.166a).
    BargainAnyPermanent,
    /// A spell reads as bargained whether or not the cost was paid (wrong,
    /// CR 702.166b).
    BargainAlwaysBargained,
    /// Surge is offered whether or not another spell was cast this turn
    /// (wrong, CR 702.117a).
    SurgeUnconditional,
    /// Undaunted takes a flat {1} off, whatever the number of opponents
    /// (wrong, CR 702.125a).
    UndauntedFlat,
    /// A trigger that needs the permanent to have been bargained fires for
    /// every entry (wrong, CR 702.166c).
    BargainedTriggerUnlinked,
    /// A target read only by the bargained part is always chosen, so an
    /// unbargained spell asks for it (wrong, CR 702.166d).
    BargainedTargetAlwaysChosen,
}

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::BargainAnyPermanent => Some("bargain-any-permanent"),
        M::BargainAlwaysBargained => Some("bargain-always-bargained"),
        M::SurgeUnconditional => Some("surge-unconditional"),
        M::BargainedTriggerUnlinked => Some("bargained-trigger-unlinked"),
        M::BargainedTargetAlwaysChosen => Some("bargained-target-always-chosen"),
        M::UndauntedFlat => Some("undaunted-flat"),
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::BargainAnyPermanent,
        &["702.166a"],
        &["a-real-bargain-spell-sacrifices-only-an-artifact-enchantment-or-token"],
    ),
    (
        M::BargainAlwaysBargained,
        &["702.166b"],
        &["a-real-bargain-spell-is-bargained-only-when-the-cost-was-paid"],
    ),
    (
        M::SurgeUnconditional,
        &["702.117a"],
        &["a-real-surge-spell-is-offered-only-after-another-spell-was-cast"],
    ),
    (
        M::UndauntedFlat,
        &["702.125a"],
        &["a-real-undaunted-spell-costs-one-less-for-each-opponent"],
    ),
    (
        M::BargainedTriggerUnlinked,
        &["702.166c"],
        &["a-real-bargained-enters-trigger-fires-only-for-a-bargained-permanent"],
    ),
    (
        M::BargainedTargetAlwaysChosen,
        &["702.166d"],
        &["a-real-bargained-only-target-is-chosen-only-when-bargained"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::BargainAnyPermanent, "gx-front::lower::mech::kw3::bargain"),
    (M::BargainAlwaysBargained, "gx-front::lower::flow"),
    (M::SurgeUnconditional, "gx-front::lower::mech::kw2::surge"),
    (M::BargainedTriggerUnlinked, "gx-front::lower::mech::kw3::bargain"),
    (M::BargainedTargetAlwaysChosen, "gx-front::lower::kicker_branch"),
    (M::UndauntedFlat, "gx-front::lower::mech::kw2::undaunted"),
];
