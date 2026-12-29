//! `gx-scenario::run::engine::mutant::m1p_mana`: the wrong engines of the
//! mana lanes (M1P-14, M1DB-1, M1DB-2). A wrong compile is a one-line wrong
//! branch in `gx-front` or `gx-compile` behind `toggle::on("name")`, turned on
//! while the scenario's `oracle` card table is built ([`toggle`], read by
//! `cr_compile`'s `compile_toggle`); an engine point is one in `gx-core`
//! behind `gx_state::mutant::on("name")` (`POINTS`, docs/hld/16-scenarios.md,
//! "Engine points"), compiled in a debug build only.

use super::hooks::Hooks;

group! {
    M1pMana;
    /// Mana for a subtype's spells or its sources' abilities pays no ability
    /// (wrong, CR 106.6, 602.2b). Engine point `mana-row-pays-no-ability`
    /// in `gx-core::control::admit`.
    SubtypeManaPaysNoAbility,
    /// One mana of any colour, restricted, compiles to its first colour's
    /// ability alone (wrong, CR 106.6, 106.1). Toggle `mana-any-colour-first-only`
    /// in `gx-compile::routine::mana_choices`.
    AnyColourManaWhiteOnly,
    /// The mana potential credits a source counted from the board with one
    /// unit, whatever it counts (wrong, CR 605.3b). Engine point
    /// `potential-counted-adds-one` in
    /// `gx-core::control::activate::potential::branch`.
    PotentialCountsOne,
    /// The mana potential credits a source of several units, each of any
    /// colour, with one unit (wrong, CR 106.1, 605.3a). Engine point
    /// `potential-each-unit-counts-one` in
    /// `gx-core::control::activate::potential::each`.
    PotentialEachUnitCountsOne,
    /// A seat's retained-mana rule is ignored as a step ends, so its unspent
    /// mana empties with the rest (wrong, CR 500.5, 106.4). Engine point
    /// `retain-mana-ignored` in `gx-core::control::step::pool`.
    RetainManaIgnored,
    /// A payment of any amount offers no number: the most the payer can pay
    /// reads as 0 (wrong, CR 107.1c). Engine point
    /// `pay-any-offers-none` in `gx-core::exec::pay`.
    PayAnyOffersNone,
    /// A resolving payment of `{X}` pays nothing: the announced X reads as 0
    /// (wrong, CR 107.3a, 118.12). Engine point `pay-x-ignored` in
    /// `gx-core::exec::pay`.
    PayXIgnored,
    /// "Pay {cost}. If you don't, ..." is declined though the mana for it is in the pool (wrong,
    /// CR 118.12: only the mana abilities are the player's choice, 118.3c). Engine point
    /// `must-payment-keeps-the-pool` in `gx-core::exec::pay`.
    MustPaymentKeepsThePool,
    /// A payment of any amount of 0 counts as paid, so its reflexive trigger
    /// is put (wrong, CR 107.1c). Toggle `pay-any-zero-triggers` in
    /// `gx-compile::routine::pay_any`.
    PayAnyZeroTriggers,
    /// A real card's coloured, restricted mana carries no restriction, so a
    /// {R} for creature spells pays an instant (wrong, CR 106.6). Toggle
    /// `mana-restriction-ignored` in `gx-compile::routine::mana`.
    ColouredManaPaysAnySpell,
    /// Rider mana spent on a spell writes no mark, so a matching creature
    /// enters without haste (wrong, CR 106.6, 601.2h). Engine point
    /// `mana-rider-ignored` in `gx-core::mana::rider`.
    RiderIgnored,
    /// Rider mana skips its creature/subtype filter, so a non-creature spell
    /// paid with it gains haste too (wrong, CR 106.6, 205.3). Engine point
    /// `mana-rider-any-spell` in `gx-core::mana::rider`.
    RiderAnySpell,
    /// Split once-each-turn mana abilities ignore their shared key, so
    /// activating one colour leaves the other colours offered the same turn
    /// (wrong, CR 602.5b, 605.1a). Engine point
    /// `once-per-turn-shared-key-ignored` in `gx-core::control::activate::costs`.
    SplitManaOncePerTurnNotShared,
    /// Permanent-type ability mana restrictions ignore the source's zone, so
    /// artifact-ability mana pays to cycle an artifact card in hand (wrong,
    /// CR 106.6, 109.2). Engine point `mana-ability-zone-ignored` in
    /// `gx-core::control::admit`.
    AbilityRestrictionIgnoresZone,
    /// Coupled potential requires `{T}` and empty cost legs (wrong, CR 605.3a).
    CoupledFilterTapOnly,
    /// Coupled potential reads only the first split colour row (wrong, CR 106.1, 605.3a).
    CoupledFilterFirstColourOnly,
    /// Coupled potential reads only the first colour row of a multi-unit
    /// colour choice (wrong, CR 106.1, 605.1a).
    CoupledFilterFirstColourOnlyN,
    /// Coupled potential counts only the first bundle of a source whose peers
    /// are each a whole bundle of mana (wrong, CR 106.1, 605.1a, 601.2g).
    CoupledBundlesFirstOnly,
    /// Coupled potential counts only the first of two whole bundles that are
    /// not every way to choose (wrong, CR 106.1, 605.1a, 601.2g).
    CoupledBundlePairFirstOnly,
    /// Coupled potential skips a source whose one ability adds more types at
    /// once than an entry has words (wrong, CR 106.1, 605.1a, 601.2g).
    CoupledBundleOfManySkipped,
    /// A source a leg sacrificed still adds its own bundle by sacrificing
    /// itself (wrong, CR 118.3, 605.3a, 601.2g).
    CoupledSackedSourceAdds,
    /// A leg that sacrifices one of several permanents takes a source that
    /// sacrifices itself for mana though another would do (wrong, CR 118.3,
    /// 601.2g, 605.3a).
    SacLegTakesCoupledSource,
    /// A source a repeated leg sacrificed is left out, not traded for one of
    /// that leg's activations (wrong, CR 118.3, 601.2g, 605.3a).
    SackedCoupledSourceSkipped,
    /// A mana ability's generic cost of more than two units paid from the pool
    /// inside a payment spends what the plan takes, not what the total spares
    /// (wrong, CR 601.2g, 605.3a).
    FilterPoolSpendsPlanned,
    /// Coupled potential counts only the first half of a source whose cost is
    /// a hybrid symbol (wrong, CR 107.4e, 601.2g, 605.1a).
    CoupledHybridFirstHalfOnly,
    /// A source's first ability that adds a type of mana names its
    /// restriction, though another adds it with none (wrong, CR 106.6, 605.1a).
    FirstAbilityNamesTheRestriction,
    /// Coupled potential lets only the any-ability classes pay a mana ability's
    /// cost, not the classes its source admits (wrong, CR 106.6, 702.73a).
    CoupledCostSourceMaskIgnored,
    /// A cost is paid from a source's alternative of one unit only, so a
    /// source whose restricted alternative adds two pays none (wrong, CR
    /// 106.6, 601.2g, 605.3a).
    CoupledCostOneUnitAlts,
    /// Coupled potential leaves out a paid mana ability that costs life
    /// (wrong, CR 118.3, 119.4, 605.1a).
    CoupledFilterLifeIgnored,
    /// A filter's cost is paid from no multi-source unit, so a land with a
    /// restricted second ability pays none (wrong, CR 106.6, 601.2g, 605.1a).
    CoupledCostSkipsMulti,
    /// A filter's cost is paid from no unit restricted to abilities, so mana
    /// for abilities only pays no mana ability's cost (wrong, CR 106.6,
    /// 601.2g, 605.1a).
    CoupledCostSkipsAbilityMana,
    /// A source that costs mana and adds a count from the board is listed as
    /// adding one (wrong, CR 605.3b, 608.2h).
    CoupledCountedAddsOne,
    /// A source that costs mana and counts tapped or untapped permanents is
    /// still counted before its own cost is paid (wrong, CR 605.3b, 608.2h).
    CoupledCountedUnsteady,
    /// The mana potential counts a source with an each-unit ability and others
    /// by its first ability alone (wrong, CR 106.1, 605.1a, 605.3a). Engine
    /// point `potential-each-alts-unread` in
    /// `gx-core::control::activate::potential::alts`.
    PotentialEachAltsUnread,
    /// A creature tapped to convoke pays a mana ability's own mana cost as well
    /// as the spell's (wrong, CR 702.51a, 601.2g).
    ConvokePaysManaAbilityCost,
    /// An artifact tapped to improvise is also counted as the mana ability that
    /// taps it, the ability's activation not taking the improvise unit out
    /// (wrong, CR 702.126a, 605.3a). Engine point `improvise-and-ability-both`
    /// in `gx-core::mana::coupled`.
    ImproviseAndAbilityBoth,
    /// Potential omits zero-mana counter-removing mana abilities (wrong, CR 122.6, 605.3a).
    CounterManaPotentialIgnored,
    /// A permanent tapped for another source's cost still pays its own mana
    /// (wrong, CR 118.10, 605.1a, 601.2g).
    TapCostSourceKeepsMana,
    /// A creature counted for its own "{T}, sacrifice this" mana is also the
    /// creature another source taps for its cost (wrong, CR 601.2h, 118.10).
    /// Engine point `tap-sac-source-also-helps` in
    /// `gx-core::control::activate::potential::legs`.
    TapSacSourceAlsoHelps,
    /// A land's cost-free `{T}` mana still counts beside its other `{T}`
    /// ability that taps a creature counted for its own mana (wrong, CR
    /// 605.3a, 601.2h, 118.10). Engine point `tap-pair-keeps-plain-unit` in
    /// `gx-core::control::activate::potential::legs`.
    TapPairKeepsPlainUnit,
    /// A source counted with two or more units of one type is never the
    /// creature another source's cost taps, so a cast only that pairing pays
    /// is not listed (wrong, CR 601.2g, 601.2h, 118.10). Engine point
    /// `multi-unit-helper-unpaired` in
    /// `gx-core::control::activate::potential::legs`.
    MultiUnitHelperUnpaired,
    /// A source with two or more cost-free `{T}` mana abilities beside one
    /// whose cost taps another creature keeps its counted unit when that
    /// creature is paired, so its one `{T}` pays twice and a cast it cannot
    /// pay is listed (wrong, CR 605.3a, 601.2h, 118.10). Engine point
    /// `many-plain-taps-unpaired` in
    /// `gx-core::control::activate::potential::legs`.
    ManyPlainTapsUnpaired,
    /// A mana ability whose cost has mana and also discards a card or
    /// sacrifices another permanent is never counted, so a cast only its mana
    /// pays is not listed (wrong, CR 605.3a, 601.2g, 118.3). Engine point
    /// `coupled-pool-legs-ignored` in
    /// `gx-core::control::activate::potential::coupled`.
    CoupledPoolLegsIgnored,
    /// The tap-pay unit a creature's mana ability with a mana cost gives up is
    /// counted with its word's mask as its number of units, so a convoke cast
    /// that ability's mana pays is not listed (wrong, CR 702.51a, 605.3a).
    /// Engine point `coupled-forfeit-mask-counted` in `gx-core::mana::coupled`.
    CoupledForfeitMaskCounted,
    /// A mana ability with a mana cost that sacrifices a creature still counts
    /// beside convoke, so the creature it sacrifices also convokes and a cast
    /// the seat cannot pay is listed (wrong, CR 601.2g, 601.2h, 702.51a).
    /// Engine point `coupled-takers-beside-tap-pay` in
    /// `gx-core::control::activate::potential::coupled`.
    CoupledTakersBesideTapPay,
    /// Mana restricted to abilities of sources in any zone is read as the
    /// battlefield's, so it pays no cycling ability from a hand (wrong, CR
    /// 106.6, 109.2c, 602.2b, 702.29a). Engine point `mana-any-zone-ignored`
    /// in `gx-core::control::admit`.
    AnyZoneFlagIgnored,
    /// Potential omits mana abilities whose cost returns or exiles their own
    /// source (wrong, CR 605.1a, 601.2g, 118.3). Engine point
    /// `move-self-mana-potential-ignored` in `gx-core::control::activate::potential::legs`.
    MoveSelfManaPotentialIgnored,
    /// Potential counts a mana ability that costs only life, with no `{T}`,
    /// once whatever the life left (wrong, CR 119.4, 602.2b, 605.3a). Engine
    /// point `life-mana-counts-once` in `gx-core::control::activate::potential::legs`.
    LifeManaCountsOnce,
    /// A source with a `{T}` mana ability and a "sacrifice this" one without
    /// `{T}` counts one of them, so a cast it pays by tapping and then
    /// sacrificing it is not listed (wrong, CR 605.3a, 602.2, 701.21a).
    /// Engine point `tap-then-sac-counted-once` in
    /// `gx-core::control::activate::potential::slot`.
    TapThenSacCountedOnce,
    /// A walk for one payment spends the life of a life-cost mana ability
    /// whose mana cannot pay it, so a cast paid by another life ability is not
    /// listed (wrong, CR 119.4, 601.2g). Engine point
    /// `life-spent-on-mana-that-cannot-pay` in
    /// `gx-core::control::activate::potential::slot`.
    LifeSpentOnManaThatCannotPay,
    /// A mana ability whose cost exiles a card from the graveyard counts the
    /// card being cast from there, so a cast nothing can pay is listed (wrong,
    /// CR 601.2a, 601.2h). Engine point `yard-cast-card-pays-mana` in
    /// `gx-core::control::cast::list_help`.
    YardCastCardPaysMana,
    /// Mana whose amount is counted is none that its source could produce (wrong, CR 106.7). Engine
    /// point `could-produce-skips-counted` in `gx-core::control::activate::costs::could`.
    CouldProduceSkipsCounted,
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SubtypeManaPaysNoAbility, "mana-row-pays-no-ability"),
    (M::PotentialCountsOne, "potential-counted-adds-one"),
    (M::CouldProduceSkipsCounted, "could-produce-skips-counted"),
    (
        M::PotentialEachUnitCountsOne,
        "potential-each-unit-counts-one",
    ),
    (M::RetainManaIgnored, "retain-mana-ignored"),
    (M::PayAnyOffersNone, "pay-any-offers-none"),
    (M::PayXIgnored, "pay-x-ignored"),
    (M::MustPaymentKeepsThePool, "must-payment-keeps-the-pool"),
    (M::RiderIgnored, "mana-rider-ignored"),
    (M::RiderAnySpell, "mana-rider-any-spell"),
    (
        M::SplitManaOncePerTurnNotShared,
        "once-per-turn-shared-key-ignored",
    ),
    (M::AbilityRestrictionIgnoresZone, "mana-ability-zone-ignored"),
    (M::CoupledFilterTapOnly, "coupled-filter-tap-only"),
    (
        M::CoupledFilterFirstColourOnly,
        "coupled-filter-first-colour-only",
    ),
    (
        M::CoupledFilterFirstColourOnlyN,
        "coupled-filter-first-colour-only-n",
    ),
    (
        M::CoupledBundlesFirstOnly,
        "coupled-bundles-first-only",
    ),
    (
        M::CoupledBundlePairFirstOnly,
        "coupled-bundle-pair-first-only",
    ),
    (
        M::CoupledBundleOfManySkipped,
        "coupled-bundle-of-many-skipped",
    ),
    (M::CoupledSackedSourceAdds, "coupled-sacked-source-adds"),
    (M::SacLegTakesCoupledSource, "sac-leg-takes-coupled-source"),
    (M::SackedCoupledSourceSkipped, "sacked-coupled-source-skipped"),
    (M::FilterPoolSpendsPlanned, "filter-pool-spends-planned"),
    (
        M::CoupledHybridFirstHalfOnly,
        "coupled-hybrid-first-half-only",
    ),
    (
        M::FirstAbilityNamesTheRestriction,
        "first-ability-names-the-restriction",
    ),
    (
        M::CoupledCostSourceMaskIgnored,
        "coupled-cost-source-mask-ignored",
    ),
    (
        M::CoupledCostOneUnitAlts,
        "coupled-cost-one-unit-alts",
    ),
    (
        M::CoupledFilterLifeIgnored,
        "coupled-filter-life-ignored",
    ),
    (
        M::CoupledCostSkipsMulti,
        "coupled-cost-skips-multi",
    ),
    (
        M::CoupledCostSkipsAbilityMana,
        "coupled-cost-skips-ability-mana",
    ),
    (M::CoupledCountedAddsOne, "coupled-counted-adds-one"),
    (M::CoupledCountedUnsteady, "coupled-counted-unsteady"),
    (
        M::ConvokePaysManaAbilityCost,
        "convoke-pays-mana-ability-cost",
    ),
    (M::PotentialEachAltsUnread, "potential-each-alts-unread"),
    (M::ImproviseAndAbilityBoth, "improvise-and-ability-both"),
    (
        M::CounterManaPotentialIgnored,
        "counter-mana-potential-ignored",
    ),
    (M::TapCostSourceKeepsMana, "tap-cost-source-keeps-mana"),
    (M::TapSacSourceAlsoHelps, "tap-sac-source-also-helps"),
    (M::TapPairKeepsPlainUnit, "tap-pair-keeps-plain-unit"),
    (M::MultiUnitHelperUnpaired, "multi-unit-helper-unpaired"),
    (M::ManyPlainTapsUnpaired, "many-plain-taps-unpaired"),
    (M::CoupledPoolLegsIgnored, "coupled-pool-legs-ignored"),
    (M::CoupledForfeitMaskCounted, "coupled-forfeit-mask-counted"),
    (M::CoupledTakersBesideTapPay, "coupled-takers-beside-tap-pay"),
    (M::AnyZoneFlagIgnored, "mana-any-zone-ignored"),
    (
        M::MoveSelfManaPotentialIgnored,
        "move-self-mana-potential-ignored",
    ),
    (M::LifeManaCountsOnce, "life-mana-counts-once"),
    (M::TapThenSacCountedOnce, "tap-then-sac-counted-once"),
    (
        M::LifeSpentOnManaThatCannotPay,
        "life-spent-on-mana-that-cannot-pay",
    ),
    (M::YardCastCardPaysMana, "yard-cast-card-pays-mana"),
];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SubtypeManaPaysNoAbility,
        &["106.6"],
        &[
            "a-real-camps-mana-pays-party-spells-and-abilities-of-party-permanents",
            "a-real-chambers-mana-pays-alien-spells-and-abilities-only",
            "a-real-retreats-mana-pays-outlaw-spells-and-outlaw-cards-of-any-zone",
            "a-real-sages-mana-pays-a-colourless-spell-and-any-ability",
            "a-real-temples-mana-pays-colourless-eldrazi-spells-and-permanents-only",
            "mana-spent-on-a-subtype-spell-or-its-sources-ability",
        ],
    ),
    (
        M::AnyColourManaWhiteOnly,
        &["106.6"],
        &["a-real-dragon-creature-mana-pays-no-kindred-spell"],
    ),
    (
        M::PotentialCountsOne,
        &["605.3b"],
        &["a-real-counted-mana-source-pays-what-it-counts"],
    ),
    (
        M::CouldProduceSkipsCounted,
        &["106.7"],
        &["a-real-stone-adds-the-colour-of-a-land-that-counts-creatures-while-there-is-one"],
    ),
    (
        M::PotentialEachUnitCountsOne,
        &["106.6", "601.2g"],
        &[
            "two-mana-in-any-combination-pays-a-spell",
            "two-mana-in-any-combination-pays-an-ability",
            "a-source-that-costs-five-pays-any-combination-of-colours",
        ],
    ),
    (
        M::RetainManaIgnored,
        &["500.5", "106.4"],
        &["unspent-red-mana-stays-while-a-retain-rule-stands"],
    ),
    (
        M::PayAnyOffersNone,
        &["107.1c"],
        &[
            "a-real-payment-of-any-amount-feeds-its-reflexive-trigger",
            "a-real-payment-of-any-amount-of-energy-feeds-its-reflexive-trigger",
        ],
    ),
    (
        M::PayXIgnored,
        &["118.12a"],
        &["a-real-counterspell-asks-for-the-announced-x"],
    ),
    (
        M::MustPaymentKeepsThePool,
        &["118.12"],
        &[
            "what-must-be-paid-is-not-declined-while-the-pool-pays-it",
            "a-rule-that-lets-any-mana-pay-for-creature-spells-pays-no-other-debt",
        ],
    ),
    (
        M::PayAnyZeroTriggers,
        &["107.1c"],
        &["a-real-payment-of-any-amount-feeds-its-reflexive-trigger"],
    ),
    (
        M::ColouredManaPaysAnySpell,
        &["106.6"],
        &[
            "a-real-red-mana-pays-only-a-creature-spell",
            "a-real-land-adds-two-different-colours-only-for-a-planeswalker-spell",
            "a-real-augurs-mana-does-not-turn-a-creature-face-up",
            "a-real-champions-mana-pays-abilities-and-no-spell-or-special-action",
            "a-real-companions-mana-pays-noncreature-spells-only",
            "a-real-conquerors-mana-counts-the-cards-drawn-this-turn",
            "a-real-emperors-mana-pays-noncreature-spells-only",
            "a-real-furnace-pays-artifact-spells-and-abilities-of-artifacts",
            "a-real-leaders-frogs-make-mana-for-creature-spells-only",
            "a-real-ritual-of-a-sacrificed-creature-pays-creature-spells-only",
            "a-real-vehicles-four-mana-pay-abilities-only",
        ],
    ),
    (
        M::RiderIgnored,
        &["106.6"],
        &[
            "mana-spent-on-a-creature-spell-gives-it-haste",
            "mana-spent-on-a-dragon-creature-spell-gives-it-haste",
            "a-real-land-hears-its-mana-spent-on-a-face-down-spell-of-every-creature-type",
        ],
    ),
    (
        M::RiderAnySpell,
        &["106.6"],
        &[
            "mana-spent-on-a-creature-spell-gives-it-haste",
            "mana-spent-on-a-dragon-creature-spell-gives-it-haste",
        ],
    ),
    (
        M::SplitManaOncePerTurnNotShared,
        &["602.5b"],
        &["a-split-once-each-turn-mana-ability-blocks-its-other-colours"],
    ),
    (
        M::AbilityRestrictionIgnoresZone,
        &["106.6"],
        &[
            "a-real-camps-mana-pays-party-spells-and-abilities-of-party-permanents",
            "a-real-temples-mana-pays-colourless-eldrazi-spells-and-permanents-only",
            "artifact-ability-mana-rejects-cycling-an-artifact-card-in-hand",
        ],
    ),
    (
        M::AnyZoneFlagIgnored,
        &["106.6"],
        &[
            "a-real-retreats-mana-pays-outlaw-spells-and-outlaw-cards-of-any-zone",
            "a-real-sages-mana-pays-a-colourless-spell-and-any-ability",
            "artifact-ability-mana-of-any-source-pays-cycling-an-artifact-card-in-hand",
        ],
    ),
    (
        M::CoupledFilterTapOnly,
        &["605.3a", "601.2g"],
        &[
            "paid-and-repeatable-mana-filters-pay-a-cast",
            "a-paid-source-of-three-colours-pays-a-cast-net-of-its-cost",
            "a-source-that-costs-mana-pays-for-the-next-source",
            "a-source-that-costs-mana-pays-for-the-next-source-in-the-other-order",
            "two-lands-pay-a-source-of-two-mana-in-any-combination",
        ],
    ),
    (
        M::CoupledFilterFirstColourOnly,
        &["605.3a", "601.2g"],
        &["paid-and-repeatable-mana-filters-pay-a-cast"],
    ),
    (
        M::CoupledFilterFirstColourOnlyN,
        &["605.3a", "601.2g"],
        &["a-two-mana-of-one-chosen-colour-behind-a-cost-pays-a-cast"],
    ),
    (
        M::CoupledBundlesFirstOnly,
        &["605.3a", "601.2g"],
        &["a-paid-source-of-whole-bundles-pays-a-cast-with-any-of-them"],
    ),
    (
        M::CoupledBundlePairFirstOnly,
        &["605.3a", "601.2g"],
        &["a-paid-source-of-two-irregular-bundles-pays-a-cast-with-either"],
    ),
    (
        M::CoupledBundleOfManySkipped,
        &["605.3a", "601.2g"],
        &["a-paid-source-of-three-colours-pays-a-cast-with-any-of-them"],
    ),
    (
        M::CoupledSackedSourceAdds,
        &["605.3a", "118.3"],
        &[
            "a-source-sacrificed-for-mana-cannot-also-sacrifice-itself",
            "a-source-sacrificed-for-mana-cannot-also-sacrifice-itself-for-two",
        ],
    ),
    (
        M::SacLegTakesCoupledSource,
        &["605.3a", "118.3"],
        &["a-leg-spares-a-source-that-sacrifices-itself-for-mana"],
    ),
    (
        M::SackedCoupledSourceSkipped,
        &["605.3a", "118.3"],
        &["a-source-a-repeated-cost-may-sacrifice-still-makes-its-own-mana"],
    ),
    (
        M::FilterPoolSpendsPlanned,
        &["605.3a", "601.2g"],
        &["a-paid-source-spares-the-units-the-cast-still-needs"],
    ),
    (
        M::CoupledHybridFirstHalfOnly,
        &["107.4e"],
        &["a-filter-lands-hybrid-cost-is-paid-by-either-colour"],
    ),
    (
        M::FirstAbilityNamesTheRestriction,
        &["106.6"],
        &["a-land-given-an-unrestricted-ability-pays-any-spell"],
    ),
    (
        M::CoupledCostSourceMaskIgnored,
        &["106.6"],
        &[
            "mana-of-one-creature-type-pays-the-ability-of-a-creature-of-every-type",
            "mana-for-artifact-permanents-abilities-only-pays-an-artifacts-mana-ability-cost",
        ],
    ),
    (
        M::CoupledCostOneUnitAlts,
        &["106.6", "601.2g"],
        &["mana-for-artifact-abilities-only-pays-an-artifacts-mana-ability-cost"],
    ),
    (
        M::CoupledFilterLifeIgnored,
        &["605.3a", "601.2g"],
        &["a-paid-filter-that-costs-life-pays-a-cast"],
    ),
    (
        M::CoupledCostSkipsMulti,
        &["106.6", "601.2g"],
        &[
            "a-land-with-a-restricted-second-ability-pays-a-filters-cost",
            "a-land-with-a-restricted-second-ability-pays-a-creatures-filter",
            "one-source-s-three-mana-pay-another-source-and-the-spell",
            "one-source-s-three-mana-pay-another-source-and-the-spell-in-the-other-order",
        ],
    ),
    (
        M::CoupledCostSkipsAbilityMana,
        &["106.6", "601.2g"],
        &["mana-for-abilities-only-pays-a-mana-abilitys-cost"],
    ),
    (
        M::CoupledCountedAddsOne,
        &["605.3b", "601.2g"],
        &["a-paid-source-that-adds-one-for-each-land-pays-a-cast"],
    ),
    (
        M::CoupledCountedUnsteady,
        &["605.3b", "608.2h", "601.2g"],
        &["a-paid-source-counting-untapped-lands-is-not-listed"],
    ),
    (
        M::PotentialEachAltsUnread,
        &["106.6", "601.2g"],
        &["a-source-with-a-plain-and-a-restricted-ability-counts-the-restricted-two"],
    ),
    (
        M::ConvokePaysManaAbilityCost,
        &["702.51"],
        &["convoke-never-pays-a-mana-abilitys-own-cost"],
    ),
    (
        M::ImproviseAndAbilityBoth,
        &["605.3"],
        &["improvise-never-counts-an-artifact-as-its-own-mana-too"],
    ),
    (
        M::CounterManaPotentialIgnored,
        &["605.3a", "601.2g"],
        &["a-counter-removing-mana-ability-pays-per-counter"],
    ),
    (
        M::MoveSelfManaPotentialIgnored,
        &["605.3a", "601.2g"],
        &["a-real-artifact-exiling-itself-for-mana-pays-a-cast"],
    ),
    (
        M::LifeManaCountsOnce,
        &["605.3a", "119.4"],
        &["a-life-only-mana-ability-pays-once-for-each-payment-the-life-covers"],
    ),
    (
        M::TapCostSourceKeepsMana,
        &["118.10"],
        &[
            "a-source-that-taps-another-permanent-needs-one",
            "five-sources-that-each-tap-a-creature-share-four-creatures",
        ],
    ),
    (
        M::TapSacSourceAlsoHelps,
        &["601.2h", "118.10"],
        &["a-tap-and-sacrifice-source-is-not-also-a-tap-helper"],
    ),
    (
        M::TapPairKeepsPlainUnit,
        &["605.3a", "601.2h", "118.10"],
        &["a-land-that-taps-a-creature-for-mana-gives-up-its-plain-mana"],
    ),
    (
        M::MultiUnitHelperUnpaired,
        &["601.2h", "118.10", "601.2g"],
        &[
            "a-two-mana-tap-and-sacrifice-creature-can-be-the-creature-another-source-taps",
            "a-payment-that-taps-a-creature-with-restricted-mana-for-another-source-is-not-given-up",
        ],
    ),
    (
        M::ManyPlainTapsUnpaired,
        &["605.3a", "601.2h", "118.10"],
        &["a-land-of-two-plain-mana-abilities-that-taps-a-creature-gives-up-its-plain-mana"],
    ),
    (
        M::CoupledPoolLegsIgnored,
        &["605.3a", "601.2g", "118.3"],
        &["a-paid-filter-that-discards-or-sacrifices-pays-a-cast"],
    ),
    (
        M::CoupledForfeitMaskCounted,
        &["702.51a", "605.3a"],
        &["a-creature-that-convokes-or-pays-for-its-filter-pays-a-convoke-cast"],
    ),
    (
        M::CoupledTakersBesideTapPay,
        &["702.51a", "601.2h"],
        &["a-creature-a-paid-filter-sacrifices-does-not-also-convoke"],
    ),
    (
        M::TapThenSacCountedOnce,
        &["605.3a", "701.21a"],
        &["a-source-tapped-for-mana-can-then-be-sacrificed-for-more"],
    ),
    (
        M::LifeSpentOnManaThatCannotPay,
        &["119.4", "601.2g"],
        &["life-is-not-spent-on-mana-the-cast-cannot-take"],
    ),
    (
        M::YardCastCardPaysMana,
        &["601.2h"],
        &["a-card-cast-from-the-graveyard-does-not-pay-its-own-mana"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::SubtypeManaPaysNoAbility, "gx-core::control::admit"),
    (
        M::AnyColourManaWhiteOnly,
        "gx-compile::routine::mana_choices",
    ),
    (
        M::PotentialCountsOne,
        "gx-core::control::activate::potential::branch",
    ),
    (
        M::CouldProduceSkipsCounted,
        "gx-core::control::activate::costs::could",
    ),
    (
        M::PotentialEachUnitCountsOne,
        "gx-core::control::activate::potential::each",
    ),
    (M::RetainManaIgnored, "gx-core::control::step::pool"),
    (M::PayAnyOffersNone, "gx-core::exec::pay"),
    (M::PayXIgnored, "gx-core::exec::pay"),
    (M::MustPaymentKeepsThePool, "gx-core::exec::pay"),
    (M::PayAnyZeroTriggers, "gx-compile::routine::pay_any"),
    (M::ColouredManaPaysAnySpell, "gx-compile::routine::mana"),
    (M::RiderIgnored, "gx-core::mana::rider"),
    (M::RiderAnySpell, "gx-core::mana::rider"),
    (
        M::SplitManaOncePerTurnNotShared,
        "gx-core::control::activate::costs",
    ),
    (M::AbilityRestrictionIgnoresZone, "gx-core::control::admit"),
    (M::AnyZoneFlagIgnored, "gx-core::control::admit"),
    (
        M::MoveSelfManaPotentialIgnored,
        "gx-core::control::activate::potential::legs",
    ),
    (
        M::CoupledFilterTapOnly,
        "gx-core::control::activate::potential::coupled",
    ),
    (
        M::CoupledFilterFirstColourOnly,
        "gx-core::control::activate::potential::coupled",
    ),
    (
        M::CoupledFilterFirstColourOnlyN,
        "gx-core::control::activate::potential::coupled",
    ),
    (
        M::CoupledBundlesFirstOnly,
        "gx-core::control::activate::potential::coupled",
    ),
    (
        M::CoupledBundlePairFirstOnly,
        "gx-core::control::activate::potential::coupled",
    ),
    (
        M::CoupledBundleOfManySkipped,
        "gx-core::control::activate::potential::coupled",
    ),
    (
        M::CoupledSackedSourceAdds,
        "gx-core::control::activate::potential::coupled",
    ),
    (
        M::SacLegTakesCoupledSource,
        "gx-core::control::activate::potential::legs",
    ),
    (
        M::SackedCoupledSourceSkipped,
        "gx-core::control::activate::potential::coupled",
    ),
    (M::FilterPoolSpendsPlanned, "gx-core::control::activate::filter"),
    (
        M::CoupledHybridFirstHalfOnly,
        "gx-core::control::activate::potential::coupled",
    ),
    (
        M::FirstAbilityNamesTheRestriction,
        "gx-core::control::activate::potential::alts",
    ),
    (
        M::CoupledCostSourceMaskIgnored,
        "gx-core::mana::coupled",
    ),
    (
        M::CoupledCostOneUnitAlts,
        "gx-core::mana::coupled",
    ),
    (
        M::CoupledFilterLifeIgnored,
        "gx-core::control::activate::potential::coupled",
    ),
    (
        M::CoupledCostSkipsMulti,
        "gx-core::mana::coupled",
    ),
    (
        M::CoupledCostSkipsAbilityMana,
        "gx-core::mana::coupled",
    ),
    (
        M::CoupledCountedAddsOne,
        "gx-core::control::activate::potential::coupled",
    ),
    (
        M::CoupledCountedUnsteady,
        "gx-core::control::activate::potential::coupled",
    ),
    (M::ConvokePaysManaAbilityCost, "gx-core::mana::coupled"),
    (M::ImproviseAndAbilityBoth, "gx-core::mana::coupled"),
    (
        M::PotentialEachAltsUnread,
        "gx-core::control::activate::potential::alts",
    ),
    (
        M::CounterManaPotentialIgnored,
        "gx-core::control::activate::potential::legs",
    ),
    (
        M::TapCostSourceKeepsMana,
        "gx-core::control::activate::potential::legs",
    ),
    (
        M::TapSacSourceAlsoHelps,
        "gx-core::control::activate::potential::legs",
    ),
    (
        M::LifeManaCountsOnce,
        "gx-core::control::activate::potential::legs",
    ),
    (
        M::TapPairKeepsPlainUnit,
        "gx-core::control::activate::potential::legs",
    ),
    (
        M::MultiUnitHelperUnpaired,
        "gx-core::control::activate::potential::legs",
    ),
    (
        M::ManyPlainTapsUnpaired,
        "gx-core::control::activate::potential::legs",
    ),
    (
        M::CoupledPoolLegsIgnored,
        "gx-core::control::activate::potential::coupled",
    ),
    (M::CoupledForfeitMaskCounted, "gx-core::mana::coupled"),
    (
        M::CoupledTakersBesideTapPay,
        "gx-core::control::activate::potential::coupled",
    ),
    (
        M::TapThenSacCountedOnce,
        "gx-core::control::activate::potential::slot",
    ),
    (
        M::LifeSpentOnManaThatCannotPay,
        "gx-core::control::activate::potential::slot",
    ),
    (M::YardCastCardPaysMana, "gx-core::control::cast::list_help"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` and
/// `gx_compile::toggle`; `None` for an engine point.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::SubtypeManaPaysNoAbility => None,
        M::AnyColourManaWhiteOnly => Some("mana-any-colour-first-only"),
        M::PayAnyZeroTriggers => Some("pay-any-zero-triggers"),
        M::ColouredManaPaysAnySpell => Some("mana-restriction-ignored"),
        M::PotentialCountsOne
        | M::CouldProduceSkipsCounted
        | M::PotentialEachUnitCountsOne
        | M::RetainManaIgnored
        | M::PayAnyOffersNone
        | M::PayXIgnored
        | M::MustPaymentKeepsThePool
        | M::RiderIgnored
        | M::RiderAnySpell
        | M::SplitManaOncePerTurnNotShared
        | M::AbilityRestrictionIgnoresZone
        | M::CoupledFilterTapOnly
        | M::CoupledFilterFirstColourOnly
        | M::CoupledFilterFirstColourOnlyN
        | M::CoupledFilterLifeIgnored
        | M::CoupledCostSkipsMulti
        | M::CoupledCostSkipsAbilityMana
        | M::CoupledBundlesFirstOnly
        | M::CoupledBundlePairFirstOnly
        | M::CoupledBundleOfManySkipped
        | M::CoupledSackedSourceAdds
        | M::SacLegTakesCoupledSource
        | M::SackedCoupledSourceSkipped
        | M::FilterPoolSpendsPlanned
        | M::CoupledHybridFirstHalfOnly
        | M::FirstAbilityNamesTheRestriction
        | M::CoupledCostSourceMaskIgnored
        | M::CoupledCostOneUnitAlts
        | M::CoupledCountedAddsOne
        | M::CoupledCountedUnsteady
        | M::ConvokePaysManaAbilityCost
        | M::ImproviseAndAbilityBoth
        | M::PotentialEachAltsUnread
        | M::CounterManaPotentialIgnored
        | M::TapCostSourceKeepsMana
        | M::TapSacSourceAlsoHelps
        | M::TapPairKeepsPlainUnit
        | M::MultiUnitHelperUnpaired
        | M::ManyPlainTapsUnpaired
        | M::CoupledPoolLegsIgnored
        | M::CoupledForfeitMaskCounted
        | M::CoupledTakersBesideTapPay
        | M::AnyZoneFlagIgnored
        | M::MoveSelfManaPotentialIgnored
        | M::LifeManaCountsOnce
        | M::TapThenSacCountedOnce
        | M::LifeSpentOnManaThatCannotPay
        | M::YardCastCardPaysMana => None,
    }
}

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
