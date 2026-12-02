//! `gx-scenario::run::engine::mutant::cr_60`: mutations for the casting,
//! activating and mana-ability rules (CR 601, 602, 605). Each is the card
//! table read wrongly (`program`, `program::ability`): a cost or timing
//! restriction dropped, or an ability on the wrong side of the stack. A
//! fixture, never a game.

group! {
    Cr60;
    /// The card table drops an activated ability's mana cost (CR 602.1a).
    ActivationCostDropped,
    /// The card table drops `{T}` from activation costs: no summoning-sickness
    /// restriction applies, and nothing taps (CR 602.5a).
    TapSymbolDropped,
    /// "Only as a sorcery" and "only if you control ..." are dropped from
    /// activated abilities (CR 602.1b, 602.5).
    RestrictionDropped,
    /// Every untargeted ability resolves at once, as a mana ability does (CR 602.2).
    ActivatedResolvesAtOnce,
    /// No ability is a mana ability: each goes on the stack (CR 405.6c, 605.1, 605.3b).
    ManaAbilityOnStack,
    /// A targeted ability that adds mana counts as a mana ability (CR 605.5a).
    TargetedManaAbility,
    /// A spell's mana cost is dropped from the card table (CR 601.2, 601.2e).
    SpellCostDropped,
    /// Every spell has instant timing: no casting restriction applies (CR 601.3).
    CastRestrictionDropped,
    /// Loyalty symbols and loyalty counter costs are dropped from abilities
    /// (CR 209.2, 606.2, 606.4).
    LoyaltyCostDropped,
    /// Loyalty timing and once-per-turn restrictions are dropped (CR 306.5d, 606.3).
    LoyaltyRestrictionsDropped,
    /// Negative loyalty costs require and remove zero loyalty counters (CR 606.6).
    LoyaltyNegativeFree,
    /// Once-per-turn activation restrictions are dropped (CR 602.5b).
    OncePerTurnDropped,
    /// "Only as an instant" activated abilities are restricted to sorcery timing
    /// (CR 602.5e).
    InstantAbilityAsSorcery,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::ActivationCostDropped, &["602.1", "602.1a"]),
    (M::TapSymbolDropped, &["602.5a"]),
    (M::RestrictionDropped, &["602.1b", "602.5"]),
    (M::ActivatedResolvesAtOnce, &["602.2"]),
    (M::ManaAbilityOnStack, &["605.1", "605.3", "605.3b", "405.6c"]),
    (M::TargetedManaAbility, &["605.5", "605.5a"]),
    (M::SpellCostDropped, &["601.2", "601.2e"]),
    (M::CastRestrictionDropped, &["601.3"]),
    (M::LoyaltyCostDropped, &["209.2", "606.2", "606.4"]),
    (M::LoyaltyRestrictionsDropped, &["306.5d", "606.3"]),
    (M::LoyaltyNegativeFree, &["606.6"]),
    (M::OncePerTurnDropped, &["602.5b"]),
    (M::InstantAbilityAsSorcery, &["602.5e"]),
];
