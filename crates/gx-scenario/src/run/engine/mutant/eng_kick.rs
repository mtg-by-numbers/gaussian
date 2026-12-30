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
    /// The search does not know of what a part takes for a total, creatures by their power or cards of the
    /// graveyard by their mana value, and uses it for mana (CR 118.3, 701.59b, 702.194a). Engine point
    /// `search-forgets-a-part-by-total` in `gx-core::control::question::packed`.
    SearchForgetsAPartByTotal,
    /// The search does not know of the counters that a play's own cost removes from its source, and uses them for
    /// mana too (CR 118.3, 601.2h). Engine point `search-forgets-its-own-counters` in
    /// `gx-core::control::question::packed`.
    SearchForgetsItsOwnCounters,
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
    (M::SearchForgetsAPartByTotal, "search-forgets-a-part-by-total"),
    (M::SearchForgetsItsOwnCounters, "search-forgets-its-own-counters"),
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
        M::SearchForgetsAPartByTotal,
        &["702.194a"],
        &["a-creature-tapped-for-mana-is-not-tapped-for-teamwork"],
    ),
    (
        M::SearchForgetsAPartByTotal,
        &["701.59b"],
        &[
            "a-real-spell-asks-for-no-evidence-that-its-own-mana-takes-22a33139",
            "a-real-spell-asks-for-no-evidence-that-its-own-mana-takes-5e238e67",
            "a-real-spell-asks-for-no-evidence-that-its-own-mana-takes-85ac3efc",
            "a-real-spell-asks-for-no-evidence-that-its-own-mana-takes-96480e86",
            "a-real-spell-asks-for-no-evidence-that-its-own-mana-takes-ec7d550b",
        ],
    ),
    (
        M::SearchForgetsAPartByTotal,
        &["118.3"],
        &[
            "a-real-ability-is-not-offered-where-its-own-mana-takes-the-evidence",
            "the-mana-of-a-real-ability-takes-the-card-that-its-evidence-can-spare",
            "the-mana-of-a-real-creature-spell-takes-the-card-that-its-evidence-can-spare",
        ],
    ),
    (
        M::SearchForgetsItsOwnCounters,
        &["601.2h"],
        &["the-counters-of-a-real-ability-pay-for-its-x-or-for-its-mana"],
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
    (M::SearchForgetsAPartByTotal, "gx-core::control::question::packed"),
    (M::SearchForgetsItsOwnCounters, "gx-core::control::question::packed"),
    (M::PowerlessCreatureTakesRoom, "gx-core::control::activate::costs::power"),
];
