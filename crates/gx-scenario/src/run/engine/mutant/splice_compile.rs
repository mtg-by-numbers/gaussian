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
    /// The splice record drops its tap leg, so the creature is never tapped
    /// for the splice (wrong, CR 702.47a, 601.2h).
    SpliceTapLegSkipped,
    /// The splice record drops its sacrifice leg (wrong, CR 702.47a, 601.2h).
    SpliceSacrificeLegSkipped,
    /// The splice record drops its return-to-hand leg (wrong, CR 702.47a,
    /// 601.2h).
    SpliceReturnLegSkipped,
    /// The splice record drops its exile-from-graveyard leg (wrong, CR
    /// 702.47a, 601.2h).
    SpliceExileLegSkipped,
}

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SpliceRecordUnwritten,
        &["702.47a"],
        &[
            "a-real-arcane-splice-adds-a-targeted-damage-text-to-an-untargeted-host",
            "a-real-instant-or-sorcery-splice-is-offered-onto-an-instant-that-is-not-arcane",
            "two-real-spliced-cards-resolve-in-the-order-their-caster-chose",
            "a-spell-whose-only-target-is-in-spliced-text-does-not-resolve-when-it-is-illegal",
        ],
    ),
    (
        M::SpliceRecordUnwritten,
        &["702.47"],
        &[
            "a-real-arcane-splice-adds-a-targeted-damage-text-to-an-untargeted-host",
        ],
    ),
    (
        M::SpliceRecordUnwritten,
        &["702.47b"],
        &[
            "a-real-arcane-splice-adds-a-targeted-damage-text-to-an-untargeted-host",
            "two-real-spliced-cards-resolve-in-the-order-their-caster-chose",
        ],
    ),
    (
        M::SpliceRecordUnwritten,
        &["702.47d"],
        &[
            "a-spell-whose-only-target-is-in-spliced-text-does-not-resolve-when-it-is-illegal",
        ],
    ),
    (
        M::SpliceRecordUnwritten,
        &["612.10"],
        &[
            "a-real-arcane-splice-adds-a-targeted-damage-text-to-an-untargeted-host",
            "a-real-instant-or-sorcery-splice-is-offered-onto-an-instant-that-is-not-arcane",
            "two-real-spliced-cards-resolve-in-the-order-their-caster-chose",
        ],
    ),
    (
        M::AnySpellTakesSplice,
        &["702.47a"],
        &["a-splice-onto-arcane-is-not-offered-onto-a-spell-that-is-not-arcane"],
    ),
    (
        M::FreeSplice,
        &["702.47a"],
        &[
            "a-real-arcane-splice-adds-a-targeted-damage-text-to-an-untargeted-host",
            "a-real-instant-or-sorcery-splice-is-offered-onto-an-instant-that-is-not-arcane",
            "two-real-spliced-cards-resolve-in-the-order-their-caster-chose",
        ],
    ),
    (
        M::FreeSplice,
        &["601.2f"],
        &[
            "a-real-arcane-splice-adds-a-targeted-damage-text-to-an-untargeted-host",
            "a-real-instant-or-sorcery-splice-is-offered-onto-an-instant-that-is-not-arcane",
            "two-real-spliced-cards-resolve-in-the-order-their-caster-chose",
        ],
    ),
    (
        M::SpliceTapLegSkipped,
        &["702.47a", "601.2h"],
        &["a-spliced-card-whose-cost-taps-a-creature-taps-it-as-the-spell-is-cast"],
    ),
    (
        M::SpliceSacrificeLegSkipped,
        &["702.47a", "601.2h"],
        &["a-spliced-card-whose-cost-sacrifices-lands-sacrifices-them-as-the-spell-is-cast"],
    ),
    (
        M::SpliceReturnLegSkipped,
        &["702.47a", "601.2h"],
        &["a-spliced-card-whose-cost-returns-a-creature-returns-it-to-hand"],
    ),
    (
        M::SpliceExileLegSkipped,
        &["702.47a", "601.2h"],
        &["a-spliced-card-whose-cost-exiles-graveyard-cards-exiles-them"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::SpliceRecordUnwritten, "gx-compile::mech::splice"),
    (M::AnySpellTakesSplice, "gx-compile::mech::splice"),
    (M::FreeSplice, "gx-compile::mech::splice"),
    (M::SpliceTapLegSkipped, "gx-compile::mech::splice"),
    (M::SpliceSacrificeLegSkipped, "gx-compile::mech::splice"),
    (M::SpliceReturnLegSkipped, "gx-compile::mech::splice"),
    (M::SpliceExileLegSkipped, "gx-compile::mech::splice"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::SpliceRecordUnwritten => "splice-not-compiled",
        M::AnySpellTakesSplice => "splice-onto-any-spell",
        M::FreeSplice => "splice-cost-dropped",
        M::SpliceTapLegSkipped => "splice-tap-leg-skipped",
        M::SpliceSacrificeLegSkipped => "splice-sacrifice-leg-skipped",
        M::SpliceReturnLegSkipped => "splice-return-leg-skipped",
        M::SpliceExileLegSkipped => "splice-exile-leg-skipped",
    }
}
