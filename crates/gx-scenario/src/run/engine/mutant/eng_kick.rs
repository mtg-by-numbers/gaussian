//! `gx-scenario::run::engine::mutant::eng_kick`: engine points for an optional
//! cost with a part that is no mana (CR 702.33a, 118.3, 601.2h). A variant is
//! a one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build
//! only. To add one: a variant, a `POINTS` row, a `SCOPED` row, a `HOMES` row
//! and the `on(..)` call site.

group! {
    EngKick;
    /// `payable` offers the kick without testing that the caster controls
    /// enough permanents to sacrifice for it (CR 702.33a, 601.2b, 118.3).
    KickSacrificeUnchecked,
    /// The part and the mana of an optional cost are asked about apart, so one permanent serves as both (CR
    /// 118.3, 702.166a). Engine point `chosen-part-asked-apart` in `gx-core::control::cast::required_cost`.
    ChosenPartAskedApart,
    /// The search does not know of the creature that a part puts counters on, or of the card or permanent
    /// that it shows, and gives it up for mana (CR 701.4a, 701.68a). Engine point
    /// `search-forgets-what-a-part-shows` in `gx-core::control::question::packed`.
    SearchForgetsWhatAPartShows,
    /// The search does not know of the creatures that a part taps for their power, and taps them for mana
    /// (CR 702.194a). Engine point `search-forgets-a-part-by-power` in `gx-core::control::question::packed`.
    SearchForgetsAPartByPower,
    /// A creature with a power of 0 takes a place in the question about a part paid by power, which has room for
    /// 32 objects (CR 107.1b, 702.194a). Engine point `a-creature-without-power-takes-room` in
    /// `gx-core::control::activate::costs::power`.
    PowerlessCreatureTakesRoom,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::KickSacrificeUnchecked, "kick-sacrifice-unchecked"),
    (M::ChosenPartAskedApart, "chosen-part-asked-apart"),
    (M::SearchForgetsWhatAPartShows, "search-forgets-what-a-part-shows"),
    (M::SearchForgetsAPartByPower, "search-forgets-a-part-by-power"),
    (M::PowerlessCreatureTakesRoom, "a-creature-without-power-takes-room"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::KickSacrificeUnchecked,
        &["702.33a", "118.3", "601.2h"],
        &["a-sacrifice-kicker-is-offered-only-with-something-to-sacrifice"],
    ),
    (
        M::ChosenPartAskedApart,
        &["702.166a"],
        &["an-artifact-given-up-for-mana-is-no-bargain-too"],
    ),
    (
        M::SearchForgetsWhatAPartShows,
        &["701.4a", "701.68a"],
        &[
            "a-creature-given-up-for-mana-takes-no-blight-counter",
            "a-dragon-given-up-for-mana-is-not-beheld",
        ],
    ),
    (
        M::SearchForgetsAPartByPower,
        &["702.194a"],
        &["a-creature-tapped-for-mana-is-not-tapped-for-teamwork"],
    ),
    (
        M::PowerlessCreatureTakesRoom,
        &["702.194a"],
        &["forty-creatures-without-power-pay-for-no-teamwork"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::KickSacrificeUnchecked, "gx-core::control::cast::kick"),
    (M::ChosenPartAskedApart, "gx-core::control::cast::required_cost"),
    (M::SearchForgetsWhatAPartShows, "gx-core::control::question::packed"),
    (M::SearchForgetsAPartByPower, "gx-core::control::question::packed"),
    (M::PowerlessCreatureTakesRoom, "gx-core::control::activate::costs::power"),
];
