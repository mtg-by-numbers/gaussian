// group: SeatBans + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::seat_bans`: wrong engines of a player who can't search libraries or can't
//! become the monarch (CR 101.2, 726.4).

group! {
    SeatBans;
    /// A player who can't search finds a card (wrong, CR 101.2).
    SearchFinds,
    /// A player who can't search is asked whether to (wrong, CR 101.2, 608.2d).
    SearchOffered,
    /// A player who was barred from searching still shuffles under "who searched a library this way" (wrong, CR 101.2, 701.23a).
    BarredSearchStillShuffles,
    /// A player who can't search a library searches no other zone either (wrong, CR 101.2).
    GraveyardClosedToo,
    /// A player who can't become the monarch does (wrong, CR 101.2).
    CrownTaken,
    /// The crown of a player who leaves goes to one who can't become the monarch (wrong, CR 726.4).
    CrownInherited,
    /// What an effect says of a player is read as said of its source's controller (wrong, CR 109.5, 611.2a).
    EffectsOfNoSeat,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SearchFinds, "barred-search-finds"),
    (M::SearchOffered, "barred-search-offered"),
    (M::BarredSearchStillShuffles, "barred-search-still-shuffles"),
    (M::GraveyardClosedToo, "barred-search-of-every-zone"),
    (M::CrownTaken, "barred-seat-is-monarch"),
    (M::CrownInherited, "barred-heir-is-monarch"),
    (M::EffectsOfNoSeat, "no-seat-walks-effects"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario file stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SearchFinds,
        &["101.2"],
        &[
            "a-real-artifact-has-a-search-find-nothing-and-the-library-is-still-shuffled",
            "a-real-artifact-stops-a-search-of-another-players-library",
            "a-real-enchantment-stops-the-searches-and-the-extra-turns-of-opponents-alone",
        ],
    ),
    (
        M::SearchOffered,
        &["101.2"],
        &[
            "a-real-artifact-has-no-player-asked-whether-to-search",
            "a-real-artifact-leaves-a-search-of-the-graveyard-open",
            "a-real-spell-stops-each-search-for-one-turn",
            "a-real-tempting-offer-blocked-by-cant-search-asks-nobody-and-shuffles-none",
        ],
    ),
    (
        M::BarredSearchStillShuffles,
        &["101.2"],
        &["a-real-tempting-offer-blocked-by-cant-search-asks-nobody-and-shuffles-none"],
    ),
    (
        M::GraveyardClosedToo,
        &["101.2"],
        &["a-real-artifact-leaves-a-search-of-the-graveyard-open"],
    ),
    (
        M::CrownTaken,
        &["101.2"],
        &["a-real-creature-crowns-an-opponent-who-keeps-the-crown-from-its-controller-that-turn"],
    ),
    (
        M::CrownInherited,
        &["726.4"],
        &["the-crown-of-a-leaving-player-passes-over-one-who-cant-become-the-monarch"],
    ),
    (
        M::EffectsOfNoSeat,
        &["101.2", "702.11b", "704.5j"],
        &[
            "a-real-spell-of-the-first-player-stops-the-abilities-of-its-target-alone",
            "a-real-spell-of-the-second-player-stops-the-abilities-of-its-target-alone",
            "a-real-spell-of-the-third-player-stops-the-abilities-of-its-target-alone",
            "a-real-land-that-changed-hands-gives-no-legend-exemption-to-its-new-controller",
            "a-real-artifact-that-changed-hands-opens-no-hexproof-to-its-new-controller",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::SearchFinds, "gx-core::exec::choice::library"),
    (M::SearchOffered, "gx-core::exec::choice::barred"),
    (M::BarredSearchStillShuffles, "gx-core::exec::obj_ops"),
    (M::GraveyardClosedToo, "gx-core::exec::choice::library"),
    (M::CrownTaken, "gx-core::exec::route::status"),
    (M::CrownInherited, "gx-core::control::leave::designations"),
    (M::EffectsOfNoSeat, "gx-core::control::player_rules"),
];
