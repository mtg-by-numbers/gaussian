// group: EngDevotionCost + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_devotion_cost`: engine points for a
//! spell that costs less for its caster's devotion (CR 700.5, 601.2f, 118.7a;
//! `docs/rules/700-general.md`). A variant is a one-line wrong branch in
//! `gx-view` or `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    EngDevotionCost;
    /// A spell that costs less for its caster's devotion takes nothing off
    /// (CR 601.2f, 700.5).
    DevotionReductionIgnored,
    /// A cost reduction by devotion counts the mana symbols of every
    /// player's permanents, not only its caster's (CR 700.5).
    DevotionReadsAnyController,
    /// Devotion to two colours counts a hybrid symbol of both once for each
    /// colour, not once (CR 700.5; #6681).
    HybridDevotionCountsTwice,
    /// A spell that left the stack before the count is read has no mana
    /// symbols (CR 700.5, 608.2h).
    ManaSymbolsHeldCostLost,
    /// A cast trigger's mana-symbol condition asks the spell's colour instead
    /// of the symbols of its mana cost (CR 700.5, 202.2, 105.2).
    ManaSymbolsConditionAsksColour,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DevotionReductionIgnored, "devotion-reduction-ignored"),
    (M::DevotionReadsAnyController, "devotion-reads-any-controller"),
    (M::HybridDevotionCountsTwice, "devotion-counts-hybrid-twice"),
    (M::ManaSymbolsHeldCostLost, "mana-symbols-held-cost-lost"),
    (M::ManaSymbolsConditionAsksColour, "mana-symbols-condition-asks-colour"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const OWN: &str = "a-real-devotion-cost-reduction-takes-one-generic-for-each-symbol-its-caster-controls";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::DevotionReductionIgnored, &["700.5"], &[OWN]),
    (M::DevotionReadsAnyController, &["700.5"], &[OWN]),
    (
        M::HybridDevotionCountsTwice,
        &["700.5"],
        &["devotion-to-two-colours-counts-a-hybrid-symbol-of-both-once"],
    ),
    (
        M::ManaSymbolsHeldCostLost,
        &["700.5"],
        &["a-real-cast-trigger-counts-the-cost-of-a-countered-spell"],
    ),
    (
        M::ManaSymbolsConditionAsksColour,
        &["700.5"],
        &[
            "a-real-cast-trigger-counts-a-colourless-spell-with-blue-symbols",
            "a-real-cast-trigger-ignores-a-blue-spell-without-blue-symbols",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::DevotionReductionIgnored,
        "gx-core::control::cast::affinity",
    ),
    (M::DevotionReadsAnyController, "gx-view::chars::devotion"),
    (M::HybridDevotionCountsTwice, "gx-view::chars::devotion"),
    (M::ManaSymbolsHeldCostLost, "gx-core::exec::each"),
    (
        M::ManaSymbolsConditionAsksColour,
        "gx-core::trigger::cond::tested",
    ),
];
