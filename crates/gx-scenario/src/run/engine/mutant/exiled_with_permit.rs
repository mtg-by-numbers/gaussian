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
    /// "One of those cards", of cards an instruction moved, is each of them (CR 601.3).
    OneOfMovedIsEach,
    /// A spell cast from a graveyard uses up no permission for one of several cards (CR 601.3).
    OneInAGraveyardIsKept,
    /// The cast that a card in a graveyard itself allows uses it up (CR 601.3, 702.146a).
    PrintedCastUsesOneUp,
    /// A converted cast of a card in a graveyard keeps the permission for one of several (CR 601.3, 702.162a).
    ConvertedCastKeepsOne,
    /// A converted cast by a static rule spends the permission for one of several too (CR 601.3).
    ConvertedRuleUsesOne,
    /// The cast by a rule of the turn for a graveyard uses it up (CR 601.3).
    TurnRuleUsesOneUp,
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::OneIsNeverUsedUp, "one-of-permit-never-used-up"),
    (M::AnyPlayUsesOneUp, "one-of-permit-used-up-by-any-play"),
    (M::TwoForOneAreOne, "one-of-permits-are-one"),
    (M::AnyCardInExile, "exiled-with-permit-takes-any-card"),
    (M::OneInAGraveyardIsKept, "one-of-permit-kept-by-a-cast-from-a-graveyard"),
    (M::PrintedCastUsesOneUp, "one-of-permit-used-by-a-printed-one"),
    (M::ConvertedCastKeepsOne, "one-of-permit-kept-by-a-converted-cast"),
    (M::ConvertedRuleUsesOne, "one-of-permit-used-by-a-converted-rule"),
    (M::TurnRuleUsesOneUp, "one-of-permit-used-by-a-rule-of-the-turn"),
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
    (
        M::OneOfMovedIsEach,
        &["305.1", "601.3e", "611.1", "701.17a"],
        &[
            "a-real-permission-for-one-of-three-players-cards-is-used-up-by-either",
            "a-real-permission-for-one-instant-or-sorcery-of-five-covers-an-adventure",
            "a-real-permission-for-one-spell-of-five-lasts-to-the-end-of-the-next-turn",
            "a-real-permission-for-one-spell-among-milled-cards-reaches-each-graveyard",
        ],
    ),
    (
        M::OneInAGraveyardIsKept,
        &["701.17a", "702.127a"],
        &[
            "a-real-permission-for-one-spell-among-milled-cards-reaches-each-graveyard",
            "a-real-permission-for-one-milled-spell-is-used-by-the-aftermath-half-of-a-foes-card",
            "a-real-aftermath-beside-a-one-spell-permission-keeps-it",
        ],
    ),
    (
        M::PrintedCastUsesOneUp,
        &["702.146a"],
        &["a-real-permission-for-one-milled-spell-outlives-a-disturbed-cast"],
    ),
    (
        M::ConvertedCastKeepsOne,
        &["702.162a"],
        &[
            "a-real-converted-spell-uses-up-a-one-spell-permission",
            "a-real-converted-vehicle-uses-up-a-one-spell-permission",
            "a-real-converted-burner-uses-up-a-one-spell-permission",
            "a-real-converted-raider-uses-up-a-one-spell-permission",
            "a-real-converted-cast-burns-the-permission-when-its-source-is-gone",
            "a-real-converted-cast-burns-the-permission-when-its-source-changes-controller",
            "a-real-two-copy-permissions-each-cover-a-converted-cast-alone",
        ],
    ),
    (
        M::ConvertedRuleUsesOne,
        &["601.3"],
        &[
            "a-real-converted-artifact-choice-burns-a-per-kind-permission",
            "a-real-three-permissions-spend-only-the-chosen-once-a-turn-use",
            "a-real-three-permissions-spend-only-the-chosen-per-kind-use",
        ],
    ),
    (
        M::TurnRuleUsesOneUp,
        &["701.17a"],
        &["a-real-permission-for-one-milled-spell-outlives-a-cast-by-a-rule-of-the-turn"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OneIsNeverUsedUp, "gx-core::control::cast::origin::permit"),
    (M::AnyPlayUsesOneUp, "gx-core::control::cast::origin::permit"),
    (M::TwoForOneAreOne, "gx-core::exec::may_cast"),
    (M::AnyCardInExile, "gx-core::control::cast::origin::permit"),
    (M::CardsLocked, "gx-compile::routine::cast_permit"),
    (M::OneOfMovedIsEach, "gx-compile::routine::cast_permit"),
    (M::OneInAGraveyardIsKept, "gx-core::control::cast::origin::permit"),
    (M::PrintedCastUsesOneUp, "gx-core::control::cast::origin::permit"),
    (M::ConvertedCastKeepsOne, "gx-core::control::cast::origin::permit"),
    (M::ConvertedRuleUsesOne, "gx-core::control::cast::origin::permit"),
    (M::TurnRuleUsesOneUp, "gx-core::control::cast::origin::permit"),
];

/// The wrong-compile toggle a variant turns on while the oracle card table is built.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::CardsLocked => Some("exiled-with-permit-locks-its-cards"),
        M::OneOfMovedIsEach => Some("one-of-moved-cards-is-each"),
        _ => None,
    }
}
