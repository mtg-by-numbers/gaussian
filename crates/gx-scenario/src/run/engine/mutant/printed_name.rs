// group: PrintedName + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::printed_name`: the wrong compiles of a card name in a
//! filter (CR 201.2, 201.2a), behind `gx_compile::toggle::on("name")`.

group! {
    PrintedName;
    /// "Named X" is the name the ability's source has now (wrong, CR 201.2, 111.3): a token whose
    /// ability names a card, or an object with a gained ability, asks for its own namesakes.
    CardNameIsTheSourcesName,
    /// "Not named X" takes an object with that name too (wrong, CR 201.2a).
    NotNamedOffersNamesakes,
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
        &[
            "a-real-gained-search-finds-the-card-it-names",
        ],
    ),
    (
        M::NotNamedOffersNamesakes,
        &["601.2c", "604.1"],
        &[
            "a-real-ability-may-not-target-a-permanent-with-its-own-name",
            "a-real-attack-ban-spares-its-namesakes-and-artifact-creatures",
        ],
    ),
];

pub const HOMES: &[(M, &str)] = &[
    (M::CardNameIsTheSourcesName, "gx-compile::filter"),
    (M::NotNamedOffersNamesakes, "gx-compile::filter"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::CardNameIsTheSourcesName => "card-name-is-the-sources-name",
        M::NotNamedOffersNamesakes => "not-named-offers-namesakes",
    }
}
