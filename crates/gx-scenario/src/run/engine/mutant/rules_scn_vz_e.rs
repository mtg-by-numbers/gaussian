// group: RulesVzE + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::rules_scn_vz_e`: engine points for
//! suspend's casting prohibitions (CR 702.62c). A variant is a one-line wrong
//! branch in `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    RulesVzE;
    /// Suspend's special action is listed while a split-second spell is on
    /// the stack, which forbids casting the card (wrong, CR 702.62c, 702.61a).
    SuspendIgnoresSplitSecond,
    /// A legendary sorcery with suspend may be suspended by a player who
    /// controls no legendary creature or planeswalker, who could not cast it
    /// (wrong, CR 702.62c, 205.4e).
    SuspendIgnoresLegendRule,
    /// A second dies trigger of one permanent on the same event is not put
    /// on the stack, so two instances of soulshift act as one (wrong, CR
    /// 702.46b).
    SecondDiesInstanceMerged,
    /// A second upkeep trigger of one permanent on the same event is not put
    /// on the stack, so two instances of cumulative upkeep act as one (wrong,
    /// CR 702.24b).
    SecondUpkeepInstanceMerged,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SuspendIgnoresSplitSecond, "suspend-ignores-split-second"),
    (M::SuspendIgnoresLegendRule, "suspend-ignores-legend-rule"),
    (M::SecondDiesInstanceMerged, "second-dies-instance-merged"),
    (M::SecondUpkeepInstanceMerged, "second-upkeep-instance-merged"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SuspendIgnoresSplitSecond,
        &["702.62c"],
        &["a-split-second-spell-on-the-stack-stops-a-suspend"],
    ),
    (
        M::SuspendIgnoresLegendRule,
        &["702.62c"],
        &["a-legendary-sorcery-is-suspended-only-with-a-legend"],
    ),
    (
        M::SecondDiesInstanceMerged,
        &["702.46b"],
        &["a-creature-with-two-soulshifts-returns-two-spirit-cards"],
    ),
    (
        M::SecondUpkeepInstanceMerged,
        &["702.24b"],
        &["two-ageing-triggers-each-count-every-counter-as-they-resolve"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::SuspendIgnoresSplitSecond,
        "gx-core::control::cast::suspend::could_begin",
    ),
    (
        M::SuspendIgnoresLegendRule,
        "gx-core::control::cast::suspend::could_begin",
    ),    (
        M::SecondDiesInstanceMerged,
        "gx-core::trigger::pend",
    ),
    (
        M::SecondUpkeepInstanceMerged,
        "gx-core::trigger::pend",
    ),
];
