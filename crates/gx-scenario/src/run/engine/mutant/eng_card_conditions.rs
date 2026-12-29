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

/// Claim-scoped engine points: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::ExileCountOwnOnly, &["611.3a"], &[EXILE]),
    (M::ExileGateNotWoken, &["611.3a"], &[EXILE, OWN_EXILE]),
    (M::LinkedTypesCountCards, &["607.2a"], &[LINKED]),
    (M::TypeSetsByOneType, &["205.2a"], &[MILLED]),
    (M::OneIsPrime, &["603.4"], &[PRIME]),
    (M::AttackingAnyone, &["508.6"], &[ATTACKED]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ExileCountOwnOnly, "gx-view::chars::scope::board"),
    (M::ExileGateNotWoken, "gx-view::derive::dynamic"),
    (M::LinkedTypesCountCards, "gx-view::chars::scope::board"),
    (M::TypeSetsByOneType, "gx-view::chars::values"),
    (M::OneIsPrime, "gx-compile::routine::flow::prime"),
    (M::AttackingAnyone, "gx-front::lower::flow"),
];
