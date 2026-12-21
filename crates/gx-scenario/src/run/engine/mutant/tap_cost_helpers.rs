// group: TapCostHelpers + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::tap_cost_helpers`: wrong engines of a
//! mana ability whose cost taps other untapped creatures, beside creatures
//! counted for their own `{T}` mana (CR 605.3a, 601.2g-h;
//! `gx_core::control::activate::potential::legs::convert`, #6529).

group! {
    TapCostHelpers;
    /// A creature whose `{T}` mana ability has a graveyard or other pool leg
    /// is never the creature another source's cost taps, so a cast only that
    /// pays is not listed (wrong, CR 605.3a, 601.2h).
    TapPairSkipsOwnTapped,
    /// A mana ability without `{T}` whose cost taps creatures is never paired
    /// with a creature counted for its own mana, so a cast only it pays is
    /// not listed (wrong, CR 605.3a, 601.2h).
    TaplessTapLegNeverPaired,
    /// A creature another source's cost taps still makes its own `{T}` mana:
    /// one creature counted in both, so an unpayable cast is listed (wrong,
    /// CR 605.3a).
    TapCostHelperCountedTwice,
    /// The creatures a tap leg's pairing taps are not taken from convoke, so
    /// one creature pays the cost and convokes: an unpayable cast is listed
    /// (wrong, CR 605.3a, 702.51a). Point in
    /// `gx-core::control::activate::potential::legs` (`claimed_pools`).
    TapPairHelpersNotTaken,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TapPairSkipsOwnTapped, "tap-pair-skips-own-tapped"),
    (M::TaplessTapLegNeverPaired, "tapless-tap-leg-never-paired"),
    (M::TapCostHelperCountedTwice, "tap-cost-helper-counted-twice"),
    (M::TapPairHelpersNotTaken, "tap-pair-helpers-not-taken"),
];

pub const ALL: &[(M, &[&str])] = &[];

const GRAVE: &str = "a-real-convoke-beside-a-graveyard-mana-creature-another-cost-taps";
const ELVES: &str = "a-real-creature-tapping-two-creatures-may-tap-a-mana-creature";

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::TapPairSkipsOwnTapped, &["605.3a"], &[GRAVE]),
    (M::TaplessTapLegNeverPaired, &["605.3a"], &[ELVES]),
    (M::TapCostHelperCountedTwice, &["605.3a"], &[GRAVE, ELVES]),
    (M::TapPairHelpersNotTaken, &["605.3a"], &[ELVES]),
];

const CONVERT: &str = "gx-core::control::activate::potential::legs::convert";

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TapPairSkipsOwnTapped, CONVERT),
    (M::TaplessTapLegNeverPaired, CONVERT),
    (M::TapCostHelperCountedTwice, CONVERT),
    (
        M::TapPairHelpersNotTaken,
        "gx-core::control::activate::potential::legs",
    ),
];
