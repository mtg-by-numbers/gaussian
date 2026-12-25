// group: FirebendingPoints + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::firebending_points`: the engine points of mana that lasts until
//! end of combat (CR 702.189a, 500.5).

group! {
    FirebendingPoints;
    /// Such mana empties as the step ends (wrong, CR 702.189a).
    EmptiesAtTheStep,
    /// Such mana is still there after combat (wrong, CR 702.189a).
    StaysPastCombat,
    /// Mana that stays the turn is spent before it (wrong, CR 702.189a: more mana is lost).
    SpentLast,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EmptiesAtTheStep, "mana-combat-persist-ignored"),
    (M::StaysPastCombat, "mana-combat-persist-past-combat"),
    (M::SpentLast, "mana-combat-persist-spent-last"),
];

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::EmptiesAtTheStep, &["702.189a"], &["a-real-firebending-creatures-mana-lasts-until-end-of-combat"]),
    (M::StaysPastCombat, &["702.189a"], &["a-real-firebending-creatures-mana-lasts-until-end-of-combat"]),
    (M::SpentLast, &["702.189a"], &["a-real-mana-that-stays-the-turn-is-spent-after-mana-that-stays-the-combat"]),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EmptiesAtTheStep, "gx-core::control::step::pool"),
    (M::StaysPastCombat, "gx-core::control::step::pool"),
    (M::SpentLast, "gx-core::mana"),
];
