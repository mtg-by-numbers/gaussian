// group: RealKw702 + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::real_kw_702`: a wrong engine of its own for
//! the keyword ids whose real cards already compile (CR 702.96, 702.98, 702.100,
//! 702.103, 702.105, 702.108; #4823). A wrong compile (`toggle`, read by
//! `cr_compile`'s `compile_toggle`) or an engine point (`POINTS`); compiled in
//! a debug build only.

group! {
    RealKw702;
    /// The overload cost compiles one generic mana less than printed (wrong,
    /// CR 702.96).
    OverloadCostOneLess,
    /// The overload cost compiles as no cost at all (wrong, CR 702.96a).
    OverloadCostFree,
    /// An overloaded spell still asks for the targets of its printed text
    /// (wrong, CR 702.96b).
    OverloadAsksTargets,
    /// An overloaded spell keeps its printed text, "target" never changed to
    /// "each" (wrong, CR 702.96c).
    OverloadTextUnchanged,
    /// A creature that takes unleash's counter enters without it (wrong,
    /// CR 702.98).
    UnleashAcceptAddsNone,
    /// Evolve puts two +1/+1 counters (wrong, CR 702.100).
    EvolveTwoCounters,
    /// An ability a layer 6 effect granted is not listed, so a creature with
    /// evolve of its own gets no second instance (wrong, CR 702.100d).
    GrantedInstanceUnlisted,
    /// A spell cast bestowed pays its printed mana cost, not its bestow cost
    /// (wrong, CR 702.103).
    BestowFacePrintedCost,
    /// Dethrone puts two +1/+1 counters (wrong, CR 702.105).
    DethroneTwoCounters,
    /// Prowess gives +1/+0 (wrong, CR 702.108).
    ProwessNoToughness,
    /// A face with morph, disguise, unearth, madness, suspend, foretell, kicker,
    /// flashback, convoke, affinity, prowess, cascade or cumulative upkeep carries
    /// no signature bit (wrong, CR 702.1).
    KeywordBitsUnset,
}

/// The `gx_state::mutant::on` name each engine variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::OverloadAsksTargets, "overload-asks-targets"),
    (M::OverloadTextUnchanged, "overload-text-unchanged"),
    (M::UnleashAcceptAddsNone, "unleash-accept-adds-none"),
    (M::GrantedInstanceUnlisted, "granted-instance-unlisted"),
];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::OverloadCostOneLess => Some("overload-cost-one-less"),
        M::OverloadCostFree => Some("overload-cost-free"),
        M::EvolveTwoCounters => Some("evolve-two-counters"),
        M::BestowFacePrintedCost => Some("bestow-face-printed-cost"),
        M::DethroneTwoCounters => Some("dethrone-two-counters"),
        M::ProwessNoToughness => Some("prowess-no-toughness"),
        M::KeywordBitsUnset => Some("keyword-bits-unset"),
        _ => None,
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: the CR id and the scenario stems each must kill
/// on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OverloadCostOneLess,
        &["702.96"],
        &["a-real-overload-spell-pumps-one-target-or-each-creature-without-targeting"],
    ),
    (
        M::OverloadCostFree,
        &["702.96a"],
        &["a-real-overload-spell-pumps-one-target-or-each-creature-without-targeting"],
    ),
    (
        M::OverloadAsksTargets,
        &["702.96b"],
        &["a-real-overload-spell-pumps-one-target-or-each-creature-without-targeting"],
    ),
    (
        M::OverloadTextUnchanged,
        &["702.96c"],
        &["a-real-overload-spell-pumps-one-target-or-each-creature-without-targeting"],
    ),
    (
        M::UnleashAcceptAddsNone,
        &["702.98"],
        &["a-real-unleash-creature-enters-with-a-counter-or-not"],
    ),
    (
        M::EvolveTwoCounters,
        &["702.100"],
        &["a-real-evolve-creature-grows-on-greater-power-or-toughness"],
    ),
    (
        M::GrantedInstanceUnlisted,
        &["702.100d"],
        &["a-real-creature-with-evolve-twice-evolves-twice"],
    ),
    (
        M::BestowFacePrintedCost,
        &["702.103"],
        &["a-real-bestow-card-cast-bestowed-is-an-aura-spell-that-enchants-a-creature"],
    ),
    (
        M::DethroneTwoCounters,
        &["702.105"],
        &["dethrone-grows-an-attacker-of-the-player-with-the-most-life"],
    ),
    (
        M::ProwessNoToughness,
        &["702.108"],
        &["prowess-pumps-only-on-a-noncreature-spell"],
    ),
    (
        M::KeywordBitsUnset,
        &["702.1"],
        &["real-cards-of-thirteen-keywords-carry-their-signature-bit"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OverloadCostOneLess, "gx-compile::casting"),
    (M::OverloadCostFree, "gx-compile::casting"),
    (M::OverloadAsksTargets, "gx-core::control::cast"),
    (M::OverloadTextUnchanged, "gx-core::trigger"),
    (M::UnleashAcceptAddsNone, "gx-core::control::replace::entry"),
    (M::EvolveTwoCounters, "gx-front::lower::mech::kw3::kw4"),
    (M::GrantedInstanceUnlisted, "gx-view::trig_index"),
    (M::BestowFacePrintedCost, "gx-compile::bestow"),
    (M::DethroneTwoCounters, "gx-compile::mech::dethrone"),
    (M::ProwessNoToughness, "gx-front::lower::mech"),
    (M::KeywordBitsUnset, "gx-compile::layout::keyword"),
];
