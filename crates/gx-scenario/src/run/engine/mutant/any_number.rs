// group: AnyNumber + HOMES + SCOPED + POINTS
//! Engine points for "any number" on real cards (Part of #5754): a crew cost on
//! a Vehicle token, a target word of any number, a cast of any number, and a cast by the player the text names. Each is a cold
//! `gx_state::mutant::on` point in `gx-core`, compiled in a debug build only.

group! {
    AnyNumber;
    /// A crew list closes one power short of the crew number (CR 702.122a).
    CrewOnePowerShort,
    /// A word of any number is offered no DONE before its first target
    /// (CR 601.2c, 107.1c).
    AnyNumberNeedsOne,
    /// A cast of any number casts the first pick and asks no more
    /// (CR 608.2g: several are cast, in the order the player picks).
    CastAnyCastsOne,
    /// "That player may cast it" is offered to the controller of the text, who casts it (wrong, CR 608.2g).
    CastByTheTextsController,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CrewOnePowerShort, "crew-one-power-short"),
    (M::AnyNumberNeedsOne, "any-number-needs-one"),
    (M::CastAnyCastsOne, "cast-any-casts-one"),
    (M::CastByTheTextsController, "cast-by-the-texts-controller"),
];

/// No row is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its one CR id and the scenario stems it must fail on an
/// `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CrewOnePowerShort,
        &["702.122b"],
        &["a-real-token-vehicle-needs-its-full-crew-power"],
    ),
    (
        M::AnyNumberNeedsOne,
        &["107.1c"],
        &[
            "a-real-saga-chapter-takes-any-number-of-cards-or-none",
            "a-real-saga-chapter-takes-no-card-at-all",
        ],
    ),
    (
        M::CastAnyCastsOne,
        &["608.2g"],
        &[
            "a-real-free-cast-of-any-number-asks-again-after-each-cast",
            "a-real-spell-casts-any-number-of-the-cards-it-exiled-and-buries-the-rest",
        ],
    ),
    (
        M::CastByTheTextsController,
        &["608.2g"],
        &[
            "a-player-who-leaves-as-they-may-cast-a-card-casts-nothing",
            "a-real-counterspell-lets-the-countered-player-cast-the-card-they-revealed",
            "a-real-spell-asks-only-an-owner-who-can-cast-the-exiled-card-and-a-land-is-put-out",
            "a-real-spell-lets-the-controller-of-what-it-destroyed-cast-the-card-they-exiled",
            "a-real-spell-lets-the-owner-of-a-permanent-cast-the-card-it-exiles",
        ],
    ),
];

/// The module each wrong engine breaks (the rule-map Home column).
pub const HOMES: &[(M, &str)] = &[
    (
        M::CrewOnePowerShort,
        "gx-core::control::activate::costs::power",
    ),
    (M::AnyNumberNeedsOne, "gx-core::control::cast"),
    (M::CastAnyCastsOne, "gx-core::exec::sets"),
    (M::CastByTheTextsController, "gx-core::exec::sets"),
];
