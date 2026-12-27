// group: Deck096A + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::deck_096_a`: wrong engines for the shapes
//! of deck list 096 (#5159): a word-anchored main-phase trigger, a payment of
//! `{X}` picked as it is paid and a cast-only timed exile permission.
//! Each is an engine point behind `gx_state::mutant::on("name")` (`POINTS`) or a
//! toggle (`toggle`, read by `cr_compile`'s `later_toggle`). Debug builds only.

group! {
    Deck096A;
    /// A word-anchored trigger for "each of your main phases" anchors the first
    /// phase alone (wrong, CR 607.2m, 505.1).
    AnchoredMainPhaseFirstOnly,
    /// The `{X}` of a cost picked as it is paid is the pick, not the pick less
    /// the decline (wrong, CR 107.3f).
    PayXPickIsX,
    /// A cast-only permission of a timed exile lets its holder play lands too
    /// (wrong, CR 305.1).
    CastOnlyTimedPermitPlaysLands,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::CastOnlyTimedPermitPlaysLands,
    "cast-only-timed-permit-plays-lands",
)];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AnchoredMainPhaseFirstOnly,
        &["505.1"],
        &["a-real-chosen-word-enchantment-adds-mana-at-the-start-of-each-of-your-main-phases"],
    ),
    (
        M::PayXPickIsX,
        &["107.3f"],
        &[
            "a-real-payment-of-x-picked-as-it-is-paid-sets-the-damage",
            "a-real-when-you-do-reads-the-x-the-payment-chose",
        ],
    ),
    (
        M::CastOnlyTimedPermitPlaysLands,
        &["406.1"],
        &["a-real-combat-damage-exile-lets-its-controller-cast-but-not-play-lands"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::AnchoredMainPhaseFirstOnly,
        "gx-front::lower::lanes::core_word",
    ),
    (M::PayXPickIsX, "gx-compile::routine::pay_any"),
    (
        M::CastOnlyTimedPermitPlaysLands,
        "gx-core::control::cast::origin",
    ),
];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::AnchoredMainPhaseFirstOnly => Some("anchored-main-phase-first-only"),
        M::PayXPickIsX => Some("pay-x-off-by-one"),
        M::CastOnlyTimedPermitPlaysLands => None,
    }
}
