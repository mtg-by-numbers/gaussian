// group: SpliceCompile + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::splice_compile`: the wrong compiles of
//! printed splice (CR 702.47a), branches in `gx-compile` behind
//! `toggle::on("name")` ([`toggle`] names them).

group! {
    SpliceCompile;
    /// A card with splice compiles no splice record, so it is never offered
    /// as a splice onto any spell (wrong, CR 702.47a).
    SpliceRecordUnwritten,
    /// The splice record names every card type, so a spell of any quality is
    /// offered the card (wrong, CR 702.47a).
    AnySpellTakesSplice,
    /// The splice record has no cost, so a spliced card is paid for with
    /// nothing (wrong, CR 702.47a, 601.2f).
    FreeSplice,
}

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SpliceRecordUnwritten,
        &["702.47a", "702.47b", "702.47d", "612.10"],
        &[
            "a-real-arcane-splice-adds-a-targeted-damage-text-to-an-untargeted-host",
            "a-real-instant-or-sorcery-splice-is-offered-onto-an-instant-that-is-not-arcane",
            "two-real-spliced-cards-resolve-in-the-order-their-caster-chose",
            "a-spell-whose-only-target-is-in-spliced-text-does-not-resolve-when-it-is-illegal",
        ],
    ),
    (
        M::AnySpellTakesSplice,
        &["702.47a"],
        &["a-splice-onto-arcane-is-not-offered-onto-a-spell-that-is-not-arcane"],
    ),
    (
        M::FreeSplice,
        &["702.47a", "601.2f"],
        &[
            "a-real-arcane-splice-adds-a-targeted-damage-text-to-an-untargeted-host",
            "a-real-instant-or-sorcery-splice-is-offered-onto-an-instant-that-is-not-arcane",
            "two-real-spliced-cards-resolve-in-the-order-their-caster-chose",
        ],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::SpliceRecordUnwritten, "gx-compile::mech::splice"),
    (M::AnySpellTakesSplice, "gx-compile::mech::splice"),
    (M::FreeSplice, "gx-compile::mech::splice"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::SpliceRecordUnwritten => "splice-not-compiled",
        M::AnySpellTakesSplice => "splice-onto-any-spell",
        M::FreeSplice => "splice-cost-dropped",
    }
}
