// group: FirebendingPoints + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::firebending_points`: the engine points of mana that lasts until
//! end of combat (CR 702.189a, 500.5) and of mana a permanent keeps.

group! {
    FirebendingPoints;
    /// Such mana empties as the step ends (wrong, CR 702.189a).
    EmptiesAtTheStep,
    /// Such mana is still there after combat (wrong, CR 702.189a).
    StaysPastCombat,
    /// Mana that stays the turn is spent before it (wrong, CR 702.189a: more mana is lost).
    SpentLast,
    /// A permanent that keeps red mana does not keep it past combat (wrong, CR 500.5).
    KeptTypeIgnored,
    /// A permanent that keeps red mana does not keep red mana with a restriction or a rider (wrong, CR 500.5).
    RestrictedKeptTypeIgnored,
    /// Kept past combat, it stays without the permanent that kept it (wrong, CR 511.3).
    NeverWorn,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EmptiesAtTheStep, "mana-combat-persist-ignored"),
    (M::StaysPastCombat, "mana-combat-persist-past-combat"),
    (M::SpentLast, "mana-combat-persist-spent-last"),
    (M::KeptTypeIgnored, "mana-combat-persist-kept-type-ignored"),
    (M::RestrictedKeptTypeIgnored, "mana-restricted-kept-type-ignored"),
    (M::NeverWorn, "mana-combat-persist-never-worn"),
];

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::EmptiesAtTheStep, &["702.189a"], &["a-real-firebending-creatures-mana-lasts-until-end-of-combat"]),
    (M::StaysPastCombat, &["702.189a"], &["a-real-firebending-creatures-mana-lasts-until-end-of-combat"]),
    (M::SpentLast, &["702.189a"], &["a-real-mana-that-stays-the-turn-is-spent-after-mana-that-stays-the-combat"]),
    (M::KeptTypeIgnored, &["500.5"], &["a-real-firebending-creatures-mana-is-kept-past-combat-by-a-permanent-that-keeps-red-mana"]),
    (
        M::RestrictedKeptTypeIgnored,
        &["500.5"],
        &["a-real-dragon-keeps-red-mana-with-a-rider", "a-real-dragon-keeps-restricted-red-mana-restricted"],
    ),
    (M::NeverWorn, &["500.5"], &["a-real-firebending-creatures-mana-is-kept-past-combat-by-a-permanent-that-keeps-red-mana"]),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EmptiesAtTheStep, "gx-core::control::step::pool"),
    (M::StaysPastCombat, "gx-core::control::step::pool"),
    (M::SpentLast, "gx-core::mana"),
    (M::KeptTypeIgnored, "gx-core::control::step::pool"),
    (M::RestrictedKeptTypeIgnored, "gx-core::control::step::pool"),
    (M::NeverWorn, "gx-core::control::step::pool"),
];
