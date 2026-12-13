// group: CrLeftA + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_left_a`: a wrong engine of its own
//! for ids the earlier #4806 batches left (CR 109.2, 110.5c, 118.3c, 118.5, 118.5a, 120.2b, 701.28a).
//! Each variant turns on an engine point that breaks the one rule and nothing
//! else the scenario cites; the engine or the card compiler is broken, never
//! a scenario's own card. Compiled in a debug build only.

group! {
    CrLeftA;
    /// The payment window offers no `DONE` while a mana ability is left to
    /// activate: activating mana abilities is mandatory (wrong, CR 118.3c).
    SourcesMandatory,
    /// The payment window offers no `DONE` for a {0} total: the cost cannot be
    /// acknowledged, so it is never paid (wrong, CR 118.5).
    ZeroNoAck,
    /// Damage is dealt by the object it hits, not by the source the effect
    /// names (wrong, CR 120.2b).
    DamageSourceRecipient,
    /// A tapped permanent untaps as combat begins, though nothing changed its
    /// status (wrong, CR 110.5c).
    StatusLostAtStep,
    /// A type word with no zone also names cards of that type in a graveyard,
    /// not only permanents (wrong, CR 109.2).
    TypeWordNamesGraveyard,
    /// A spell whose total is {0} is put on the stack without being cast: no
    /// cast event, so no cast trigger (wrong, CR 118.5a).
    ZeroCostNotCast,
    /// Converting always turns a permanent to its back face, so a second
    /// conversion leaves it there (wrong, CR 701.28a).
    ConvertAlwaysBack,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SourcesMandatory, "pay-window-sources-mandatory"),
    (M::ZeroNoAck, "pay-window-zero-no-ack"),
    (M::DamageSourceRecipient, "damage-source-is-recipient"),
    (M::StatusLostAtStep, "status-lost-at-step-change"),
    (M::TypeWordNamesGraveyard, "type-word-names-graveyard"),
    (M::ZeroCostNotCast, "zero-cost-spell-not-cast"),
    (M::ConvertAlwaysBack, "convert-always-back"),
];

/// No point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: the one CR id and the scenario stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SourcesMandatory,
        &["118.3c"],
        &["a-zero-symbol-is-a-cost-paid-by-acknowledging-it"],
    ),
    (
        M::ZeroNoAck,
        &["118.5"],
        &["a-zero-symbol-is-a-cost-paid-by-acknowledging-it"],
    ),
    (
        M::DamageSourceRecipient,
        &["120.2b"],
        &["the-object-an-effect-names-is-the-source-of-its-damage"],
    ),
    (
        M::StatusLostAtStep,
        &["110.5c"],
        &["a-tapped-permanent-stays-tapped"],
    ),
    (
        M::TypeWordNamesGraveyard,
        &["109.2"],
        &["a-creature-target-is-a-permanent"],
    ),
    (
        M::ZeroCostNotCast,
        &["118.5a"],
        &["a-zero-cost-spell-is-cast-and-triggers-cast-abilities"],
    ),
    (
        M::ConvertAlwaysBack,
        &["701.28a"],
        &["converting-twice-turns-the-permanent-back"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::SourcesMandatory, "gx-core::control::pay"),
    (M::ZeroNoAck, "gx-core::control::pay"),
    (M::DamageSourceRecipient, "gx-core::exec::damage"),
    (M::StatusLostAtStep, "gx-core::control::step"),
    (M::TypeWordNamesGraveyard, "gx-core::target"),
    (M::ZeroCostNotCast, "gx-core::control::cast"),
    (M::ConvertAlwaysBack, "gx-core::exec::faces"),
];
