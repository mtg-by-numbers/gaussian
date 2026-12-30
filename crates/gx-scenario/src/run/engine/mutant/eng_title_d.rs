//! `gx-scenario::run::engine::mutant::eng_title_d`: engine points for rules
//! that close a title (CR 113.9, 113.12, 702.25b). A variant is a one-line wrong branch
//! in `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only. To add one: a variant, a `POINTS`
//! row, a `SCOPED` row, a `HOMES` row and the `on(..)` call site.

group! {
    EngTitleD;
    /// `COUNTER` leaves an ability on the stack: only spells are countered
    /// (wrong, CR 113.9).
    CounterIgnoresAbilities,
    /// `COUNTER` removes a triggered ability whose text says it can't be
    /// countered (wrong, CR 603.1a, 101.2).
    TriggerCantBeCounteredIgnored,
    /// A creature with several instances of flanking triggers once (wrong,
    /// CR 702.25b).
    FlankingOneInstance,
    /// "Loses all abilities" also clears the colours a layer 5 effect set, as
    /// if a set colour were a granted ability (wrong, CR 113.12).
    RemoveAllStripsSetColours,
    /// "Spells and abilities can't be countered" is asked of spells alone (wrong, CR 101.2, 701.6a).
    NoCounteringIsOfSpellsAlone,
    /// "Spells you control can't be countered by [colour] spells" blocks countering by any colour or ability (wrong, CR 101.2, 701.6a).
    CantBeCounteredBySpellsBlocksAll,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CounterIgnoresAbilities, "counter-ignores-abilities"),
    (
        M::TriggerCantBeCounteredIgnored,
        "trigger-cant-be-countered-ignored",
    ),
    (M::FlankingOneInstance, "flanking-one-instance"),
    (M::RemoveAllStripsSetColours, "remove-all-strips-set-colours"),
    (M::NoCounteringIsOfSpellsAlone, "no-countering-is-of-spells-alone"),
    (
        M::CantBeCounteredBySpellsBlocksAll,
        "cant-be-countered-by-spells-blocks-all",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::NoCounteringIsOfSpellsAlone,
        &["701.6a"],
        &["no-spell-or-ability-of-any-player-can-be-countered"],
    ),
    (
        M::CantBeCounteredBySpellsBlocksAll,
        &["701.6a"],
        &["a-real-green-veil-blocks-blue-counterspells-but-not-white-ones-and-protects-creatures"],
    ),
    (
        M::CounterIgnoresAbilities,
        &["113.9"],
        &["a-countered-triggered-ability-never-resolves"],
    ),
    (
        M::TriggerCantBeCounteredIgnored,
        &["603.1a"],
        &[
            "a-triggered-ability-that-cant-be-countered-stays-on-the-stack",
            "only-the-trigger-that-says-so-cant-be-countered",
        ],
    ),
    (
        M::FlankingOneInstance,
        &["702.25b", "113.2c"],
        &["printed-and-granted-flanking-each-trigger"],
    ),
    (
        M::RemoveAllStripsSetColours,
        &["113.12"],
        &["a-characteristic-set-survives-losing-all-abilities"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CounterIgnoresAbilities, "gx-core::exec::zone_ops"),
    (M::TriggerCantBeCounteredIgnored, "gx-core::exec::zone_ops"),
    (
        M::FlankingOneInstance,
        "gx-core::trigger::keyword::instances",
    ),
    (M::RemoveAllStripsSetColours, "gx-view::chars"),
    (M::NoCounteringIsOfSpellsAlone, "gx-core::exec::zone_ops"),
    (
        M::CantBeCounteredBySpellsBlocksAll,
        "gx-core::control::player_rules",
    ),
];
