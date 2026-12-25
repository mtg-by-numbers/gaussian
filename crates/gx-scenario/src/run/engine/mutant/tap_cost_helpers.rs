// group: TapCostHelpers + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::tap_cost_helpers`: wrong engines of a
//! mana ability whose cost taps other untapped creatures, beside creatures
//! counted for their own `{T}` mana (CR 605.3a, 601.2g-h;
//! `gx_core::control::activate::potential::legs::convert`, #6529), and of the
//! walk for one payment where such a permanent chooses otherwise
//! (`gx_core::control::activate::potential::one_pay`, #6405).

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
    /// No walk for one payment lets a permanent a tap leg looked at choose
    /// otherwise: the walk for every payment picks one mana by slot order, so
    /// a cast only the other pays is not listed (wrong, CR 605.3a, 601.2g).
    TapAltNeverWalked,
    /// The permanent that walk lets a tap leg take still makes its own mana:
    /// one permanent counted in both, so an unpayable cast is listed (wrong,
    /// CR 605.3a).
    TapAltFodderKeepsMana,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TapPairSkipsOwnTapped, "tap-pair-skips-own-tapped"),
    (M::TaplessTapLegNeverPaired, "tapless-tap-leg-never-paired"),
    (M::TapCostHelperCountedTwice, "tap-cost-helper-counted-twice"),
    (M::TapPairHelpersNotTaken, "tap-pair-helpers-not-taken"),
    (M::TapAltNeverWalked, "tap-alt-never-walked"),
    (M::TapAltFodderKeepsMana, "tap-alt-fodder-keeps-mana"),
];

pub const ALL: &[(M, &[&str])] = &[];

const GRAVE: &str = "a-real-convoke-beside-a-graveyard-mana-creature-another-cost-taps";
const ELVES: &str = "a-real-creature-tapping-two-creatures-may-tap-a-mana-creature";
const EITHER: &str = "a-real-artifact-and-creature-tapping-each-other-make-either-mana";
const COLOURS: &str = "a-real-creature-of-two-colours-may-be-tapped-for-a-third";
const LIMITED: &str = "a-real-creature-of-restricted-mana-may-be-tapped-for-any-spell";
const NONE: &str = "a-real-creature-whose-own-mana-is-none-is-tapped-for-another-source";
const PAIR: &str = "a-real-creature-of-restricted-mana-is-one-of-two-creatures-tapped";
const BLOOM: &str = "a-real-creature-may-tap-an-artifact-counted-for-its-own-mana";
const CONVOKE: &str = "a-creature-tapped-for-another-source-s-mana-does-not-convoke-too";
const BOTH: &str = "a-source-that-taps-two-creatures-takes-two-that-make-mana-themselves";

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::TapPairSkipsOwnTapped, &["605.3a"], &[GRAVE]),
    (M::TaplessTapLegNeverPaired, &["605.3a"], &[ELVES, PAIR, BOTH]),
    (M::TapCostHelperCountedTwice, &["605.3a"], &[GRAVE, ELVES, CONVOKE]),
    (M::TapPairHelpersNotTaken, &["605.3a"], &[ELVES, CONVOKE]),
    (M::TapAltNeverWalked, &["605.3a"], &[EITHER, COLOURS, LIMITED, NONE]),
    (M::TapAltFodderKeepsMana, &["605.3a"], &[BLOOM]),
];

const CONVERT: &str = "gx-core::control::activate::potential::legs::convert";
const ONE_PAY: &str = "gx-core::control::activate::potential::one_pay";

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TapPairSkipsOwnTapped, CONVERT),
    (M::TaplessTapLegNeverPaired, CONVERT),
    (M::TapCostHelperCountedTwice, CONVERT),
    (
        M::TapPairHelpersNotTaken,
        "gx-core::control::activate::potential::legs",
    ),
    (M::TapAltNeverWalked, ONE_PAY),
    (M::TapAltFodderKeepsMana, ONE_PAY),
];
