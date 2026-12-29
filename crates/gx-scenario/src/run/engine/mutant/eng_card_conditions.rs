// group: EngCardConditions + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_card_conditions`: wrong engines for conditions on cards in exile, on
//! the card types of cards, on a prime number and on whom a player attacks (CR 611.3a, 603.4). Each variant turns
//! on a cold `gx_state::mutant::on` point or a wrong lowering ([`toggle`]). Debug builds only.

group! {
    EngCardConditions;
    /// Only the cards the static's controller owns in exile are counted (wrong, CR 406.1).
    ExileCountOwnOnly,
    /// A static that counts the cards in exile keeps its answer as one comes or goes (wrong, CR 611.3a).
    ExileGateNotWoken,
    /// The cards exiled with the source are counted, not their card types (wrong, CR 205.2a).
    LinkedTypesCountCards,
    /// Two cards with one card type in common have the same card types (wrong, CR 205.2a).
    TypeSetsByOneType,
    /// One is a prime number (wrong, CR 107.1).
    OneIsPrime,
    /// A player who attacks anyone attacks you (wrong, CR 508.6).
    AttackingAnyone,
    /// "No cards in your library" is asked of every player's (wrong, CR 109.5).
    LibraryOfAnyPlayer,
    /// Every card in exile counts, whatever it is and whoever owns it (wrong, CR 611.3a).
    ExileFilterIgnored,
    /// Every card in exile was exiled with the source (wrong, CR 607.2a).
    LinkedCountOfAllExile,
}

/// The `crate::toggle::on` name of a variant that breaks the front end or the compiler.
pub const fn toggle(m: M) -> Option<&'static str> {
    Some(match m {
        M::OneIsPrime => "one-is-a-prime-number",
        M::AttackingAnyone => "attacking-a-player-is-attacking-anyone",
        _ => return None,
    })
}

/// The `gx_state::mutant::on` name each other variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ExileCountOwnOnly, "static-exile-count-own-only"),
    (M::ExileGateNotWoken, "exile-gate-is-not-woken"),
    (M::LinkedTypesCountCards, "linked-types-counts-cards"),
    (M::TypeSetsByOneType, "type-sets-compared-by-one-type"),
    (M::LibraryOfAnyPlayer, "static-library-of-any-player"),
    (M::ExileFilterIgnored, "static-exile-filter-ignored"),
    (M::LinkedCountOfAllExile, "linked-count-of-all-exile"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const EXILE: &str = "a-real-creature-may-attack-only-with-seven-cards-in-exile";
const OWN_EXILE: &str =
    "a-real-creature-may-attack-as-its-players-seventh-card-is-exiled";
const LINKED: &str = "a-real-creature-grows-with-four-card-types-among-the-cards-it-exiled";
const MILLED: &str =
    "a-real-enchantment-is-sacrificed-when-both-milled-cards-have-the-same-card-types";
const PRIME: &str = "a-real-end-step-ability-asks-for-a-prime-number-of-lands";
const ATTACKED: &str = "a-real-ability-asks-if-the-attacking-player-attacks-you-too";
const EMPTY: &str = "a-real-creature-is-ten-ten-as-its-players-last-card-is-drawn";
const ADVENTURE: &str =
    "a-real-creature-has-haste-while-its-player-owns-an-exiled-card-with-an-adventure";
const THREE: &str = "a-real-creature-grows-as-the-third-card-is-exiled-with-it";

/// Claim-scoped engine points: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::ExileCountOwnOnly, &["611.3a"], &[EXILE]),
    (M::ExileGateNotWoken, &["611.3a"], &[EXILE, OWN_EXILE]),
    (M::LinkedTypesCountCards, &["607.2a"], &[LINKED]),
    (M::TypeSetsByOneType, &["205.2a"], &[MILLED]),
    (M::OneIsPrime, &["603.4"], &[PRIME]),
    (M::AttackingAnyone, &["508.6"], &[ATTACKED]),
    (M::LibraryOfAnyPlayer, &["611.3a"], &[EMPTY]),
    (M::ExileFilterIgnored, &["611.3a"], &[ADVENTURE]),
    (M::LinkedCountOfAllExile, &["607.2a"], &[THREE]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ExileCountOwnOnly, "gx-view::chars::scope::board"),
    (M::ExileGateNotWoken, "gx-view::derive::dynamic"),
    (M::LinkedTypesCountCards, "gx-view::chars::scope::board"),
    (M::TypeSetsByOneType, "gx-view::chars::values"),
    (M::OneIsPrime, "gx-compile::routine::flow::prime"),
    (M::AttackingAnyone, "gx-front::lower::flow"),
    (M::LibraryOfAnyPlayer, "gx-view::chars::scope::board"),
    (M::ExileFilterIgnored, "gx-view::chars::scope::board"),
    (M::LinkedCountOfAllExile, "gx-view::chars::scope::board"),
];
