// group: PrintedName + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::printed_name`: the wrong compiles of a card name in a
//! filter and of the names a card has (CR 201.2, 201.2a, 709.4a), behind `gx_compile::toggle::on("name")`.

group! {
    PrintedName;
    /// "Named X" is the name the ability's source has now (wrong, CR 201.2, 111.3): a token whose
    /// ability names a card, or an object with a gained ability, asks for its own namesakes.
    CardNameIsTheSourcesName,
    /// "Not named X" takes an object with that name too (wrong, CR 201.2a).
    NotNamedOffersNamesakes,
    /// A split card has one name of its own, neither half's (wrong, CR 709.4a, 201.2a).
    SplitCardHasOwnName,
    /// A split card has the name of its left half alone (wrong, CR 709.4a).
    SplitCardHasLeftName,
    /// A Room with no door unlocked has the names of both halves (wrong, CR 709.5).
    ClosedRoomHasNames,
    /// Another face than a split card's half has a name of its own, not its printed one or, prototyped
    /// or bestowed, the card's (wrong, CR 201.2a).
    OtherFaceHasOwnName,
    /// Only a permanent that is face down has no name (wrong, CR 201.2a, 707.2).
    NoNameIsFaceDown,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill on `[expect]`.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CardNameIsTheSourcesName,
        &["111.3"],
        &[
            "a-real-token-returns-the-card-that-made-it",
            "a-real-token-returns-its-maker-in-the-upkeep",
            "a-real-token-that-left-returns-its-maker-to-hand",
        ],
    ),
    (
        M::CardNameIsTheSourcesName,
        &["701.23"],
        &["a-real-gained-search-finds-the-card-it-names"],
    ),
    (
        M::CardNameIsTheSourcesName,
        &["601.2c"],
        &["a-real-gained-ability-still-means-the-name-it-was-printed-with"],
    ),
    (
        M::NotNamedOffersNamesakes,
        &["601.2c", "604.1"],
        &[
            "a-real-ability-may-not-target-a-permanent-with-its-own-name",
            "a-real-attack-ban-spares-its-namesakes-and-artifact-creatures",
        ],
    ),
    (
        M::SplitCardHasOwnName,
        &["201.2a"],
        &[
            "a-real-half-cast-has-a-name-of-its-whole-card-in-a-graveyard",
            "a-real-half-cast-is-countered-for-its-whole-card-in-a-graveyard",
            "a-real-room-with-one-door-has-a-name-of-the-one-with-both",
            "two-real-rooms-count-as-two-permanents-of-one-name-by-one-door",
            "a-real-room-card-in-a-graveyard-has-a-name-of-the-room-with-one-door",
        ],
    ),
    (
        M::SplitCardHasLeftName,
        &["201.2a"],
        &["a-real-right-half-cast-has-a-name-of-its-whole-card-in-a-graveyard"],
    ),
    (
        M::ClosedRoomHasNames,
        &["709.5"],
        &[
            "two-real-rooms-with-no-door-unlocked-have-no-name",
            "two-real-rooms-with-no-door-unlocked-are-no-two-permanents-of-one-name",
        ],
    ),
    (
        M::OtherFaceHasOwnName,
        &["201.2a"],
        &[
            "a-real-prototyped-permanent-has-the-name-of-its-card",
            "a-real-bestowed-legend-has-the-name-of-its-card",
            "a-real-prepared-copy-has-the-name-printed-in-its-inset",
        ],
    ),
    (
        M::NoNameIsFaceDown,
        &["509.1b"],
        &["creatures-without-a-name-cannot-block-a-real-creature"],
    ),
];

pub const HOMES: &[(M, &str)] = &[
    (M::CardNameIsTheSourcesName, "gx-compile::filter"),
    (M::NotNamedOffersNamesakes, "gx-compile::filter"),
    (M::SplitCardHasOwnName, "gx-bench::real::faces"),
    (M::SplitCardHasLeftName, "gx-bench::real::faces"),
    (M::ClosedRoomHasNames, "gx-bench::real::faces"),
    (M::OtherFaceHasOwnName, "gx-bench::real::faces"),
    (M::NoNameIsFaceDown, "gx-compile::filter"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::CardNameIsTheSourcesName => "card-name-is-the-sources-name",
        M::NotNamedOffersNamesakes => "not-named-offers-namesakes",
        M::SplitCardHasOwnName => "split-card-has-own-name",
        M::SplitCardHasLeftName => "split-card-has-left-name",
        M::ClosedRoomHasNames => "closed-room-has-names",
        M::OtherFaceHasOwnName => "other-face-has-own-name",
        M::NoNameIsFaceDown => "no-name-is-face-down",
    }
}
