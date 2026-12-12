// group: EngAttackingToken + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_attacking_token`: the wrong engines of
//! tokens that enter attacking (CR 508.4): wrong compiles ([`toggle`]) and one
//! engine point ([`POINTS`], debug builds only).

group! {
    EngAttackingToken;
    /// The token enters and is never put onto the attack: the entering ops are
    /// dropped (wrong, CR 508.4).
    TokenStaysHome,
    /// The token was declared as an attacker, so "whenever attacks" abilities
    /// trigger for it (wrong, CR 508.4).
    DeclaredAttackerToken,
    /// The token attacks what the source does and its controller is never
    /// asked which player or planeswalker (wrong, CR 508.4, 508.7).
    TokenKeepsSourceDefender,
}

const NO_DECLARED: &str = "a-token-entering-attacking-is-no-declared-attacker";
const TWO: &str = "two-tokens-entering-attacking-choose-two-different-players";
const ENCHANTMENT: &str = "an-enchantment-making-an-attacking-token-asks-for-the-defender";
const EACH: &str = "each-opponent-gets-one-token-attacking-that-opponent";

/// The `gx_state::mutant::on` name of each engine point.
pub const POINTS: &[(M, &str)] = &[(M::DeclaredAttackerToken, "attacking-token-was-declared")];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TokenStaysHome,
        &["508.4"],
        &[NO_DECLARED, TWO, ENCHANTMENT, EACH],
    ),
    (M::DeclaredAttackerToken, &["508.4"], &[NO_DECLARED]),
    (
        M::TokenKeepsSourceDefender,
        &["508.4", "508.7"],
        &[NO_DECLARED, TWO, ENCHANTMENT],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TokenStaysHome, "gx-compile::routine::tokens"),
    (M::DeclaredAttackerToken, "gx-core::exec::turns"),
    (M::TokenKeepsSourceDefender, "gx-compile::routine::tokens"),
];

/// The wrong-compile toggle a variant turns on (`None` for an engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::TokenStaysHome => Some("attacking-token-not-attacking"),
        M::DeclaredAttackerToken => None,
        M::TokenKeepsSourceDefender => Some("attacking-token-follows-source"),
    }
}
