// group: ExiledWithPermit + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::exiled_with_permit`: a permission for the turn to play the cards
//! exiled with its source, or one of them (CR 601.3, 607.2a, 611.2c): the engine points of
//! `gx-core::control::cast::origin::permit` and of the op that writes its mark, behind
//! `gx_state::mutant::on("name")`, and the wrong compile that locks the cards. Compiled in a debug
//! build only.

group! {
    ExiledWithPermit;
    /// "One of them" plays each of them (CR 601.3).
    OneIsNeverUsedUp,
    /// It is used up by a play that another permission allows (CR 601.3).
    AnyPlayUsesOneUp,
    /// Two permissions for one card each, of one ability in one turn, are a single one (CR 611.2a).
    TwoForOneAreOne,
    /// A card in exile that another object put there is covered too (CR 607.2a).
    AnyCardInExile,
    /// It covers the cards that are in exile as it begins, and none exiled later (CR 611.2c).
    CardsLocked,
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::OneIsNeverUsedUp, "one-of-permit-never-used-up"),
    (M::AnyPlayUsesOneUp, "one-of-permit-used-up-by-any-play"),
    (M::TwoForOneAreOne, "one-of-permits-are-one"),
    (M::AnyCardInExile, "exiled-with-permit-takes-any-card"),
];

/// None is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario file stems each must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OneIsNeverUsedUp,
        &["607.2a"],
        &[
            "a-real-attacker-lets-one-card-it-exiled-be-played",
            "a-real-land-exiled-with-an-attacker-is-its-one-card-and-the-land-of-the-turn",
            "a-real-attacker-of-two-combats-lets-two-of-its-cards-be-cast",
        ],
    ),
    (
        M::AnyPlayUsesOneUp,
        &["607.2a"],
        &["a-real-court-lets-one-card-be-cast-free-beside-one-paid-for"],
    ),
    (
        M::TwoForOneAreOne,
        &["607.2a", "611.1"],
        &[
            "a-real-attacker-of-two-combats-lets-two-of-its-cards-be-cast",
            "a-real-permission-for-one-of-two-exiled-cards-is-used-up-by-either",
        ],
    ),
    (
        M::AnyCardInExile,
        &["607.2a"],
        &[
            "a-real-attacker-lets-one-card-it-exiled-be-played",
            "a-real-saga-lets-each-card-it-exiled-be-cast-with-any-mana",
        ],
    ),
    (
        M::CardsLocked,
        &["607.2a"],
        &[
            "a-real-attacker-lets-a-card-it-exiles-after-combat-be-played",
            "a-real-artifact-lets-an-elf-that-dies-later-be-cast",
        ],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OneIsNeverUsedUp, "gx-core::control::cast::origin::permit"),
    (M::AnyPlayUsesOneUp, "gx-core::control::cast::origin::permit"),
    (M::TwoForOneAreOne, "gx-core::exec::may_cast"),
    (M::AnyCardInExile, "gx-core::control::cast::origin::permit"),
    (M::CardsLocked, "gx-compile::routine::cast_permit"),
];

/// The wrong-compile toggle a variant turns on while the oracle card table is built.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::CardsLocked => Some("exiled-with-permit-locks-its-cards"),
        _ => None,
    }
}
