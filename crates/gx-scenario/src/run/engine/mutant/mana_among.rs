// group: ManaAmong + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::mana_among`: wrong engines for "a colour among" some objects (CR 105.2, 106.1,
//! 106.5).

group! {
    ManaAmong;
    /// With one colour among the objects any colour may be added (wrong, CR 106.1).
    AnyOfThem,
    /// A permanent that adds a colour among some objects could produce every colour (wrong, CR 106.7).
    CouldProduceAll,
    /// Every card in exile counts, not only those exiled with the source (wrong, CR 607.2a).
    EveryExiledCard,
    /// One mana for each object of a colour, not one for the colour (wrong, CR 106.1).
    CountsObjects,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AnyOfThem, "mana-among-takes-any-colour"),
    (M::CouldProduceAll, "could-produce-any-colour-among"),
    (M::EveryExiledCard, "mana-among-every-exiled-card"),
];

/// The toggle a wrong compile turns on in `gx_compile::toggle`; an engine point has none.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::CountsObjects => Some("colour-among-counts-objects"),
        _ => None,
    }
}

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AnyOfThem,
        &["105.2"],
        &[
            "a-real-mox-adds-a-colour-of-its-players-legends-or-nothing",
            "a-real-offering-adds-a-colour-of-the-cards-it-exiled",
            "a-real-imprint-mox-adds-a-colour-of-the-card-it-exiled",
        ],
    ),
    (
        M::CouldProduceAll,
        &["106.7"],
        &["a-real-haven-adds-a-colour-of-legendary-creature-cards-in-its-players-graveyard"],
    ),
    (
        M::EveryExiledCard,
        &["607.2a"],
        &["a-real-offering-adds-a-colour-of-the-cards-it-exiled"],
    ),
    (
        M::CountsObjects,
        &["105.2"],
        &[
            "a-real-elder-adds-one-mana-for-each-colour-among-its-players-permanents",
            "a-real-tender-adds-one-mana-of-each-colour-among-its-players-permanents",
        ],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AnyOfThem, "gx-core::control::activate::costs::requires"),
    (M::CouldProduceAll, "gx-core::control::activate::costs::could"),
    (M::EveryExiledCard, "gx-core::control::activate::costs::requires"),
    (M::CountsObjects, "gx-compile::routine::mana::among"),
];
