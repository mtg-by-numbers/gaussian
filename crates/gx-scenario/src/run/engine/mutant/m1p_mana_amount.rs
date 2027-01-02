// group: M1pManaAmount + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::m1p_mana_amount`: the wrong engines of a
//! mana amount read from the ability's own source (CR 106.4, 122.1, 605.3b). A
//! variant is a one-line wrong branch behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    M1pManaAmount;
    /// The counters of one kind on a source read as at most one wherever a
    /// mana amount is counted: its mana is one unit whatever it holds (wrong,
    /// CR 106.4, 122.1). Engine point `mana-amount-counters-fixed-at-one` in
    /// `gx-core::control::activate::potential::branch::cond` and `gx-core::exec`.
    ManaAmountCountersFixedAtOne,
    /// The mana potential cannot read a source's own counters or power: such
    /// a source adds nothing to the listing, so a spell it could pay is not
    /// offered (wrong, CR 106.4, 605.3b). Engine point
    /// `mana-amount-potential-blind` in
    /// `gx-core::control::activate::potential::branch::cond`.
    ManaAmountPotentialBlind,
    /// The mana potential reads a source's counters before the counter its
    /// own ability puts first: "put a counter on this, then add one for each"
    /// counts one short, so a spell it pays is not offered (wrong, CR 106.4,
    /// 605.3b, 608.2c). Engine point `mana-amount-own-counter-ignored` in
    /// `gx-core::control::activate::potential::branch::cond`.
    OwnCounterSkippedByPotential,
    /// The mana potential counts "permanents named this" without the source's
    /// name, so it finds none and a spell only that mana pays is not offered
    /// (wrong, CR 201.5, 601.2g).
    OwnNameUnreadByPotential,
    /// The mana potential counts "of the chosen type" without the choice the source keeps, so a
    /// spell only that mana pays is not offered (wrong, CR 601.2g, 607.2d).
    OwnChoiceUnreadByPotential,
    /// The mana potential counts a source among the untapped permanents that
    /// a size counts, though its own `{T}` is paid before its mana is
    /// counted: a spell that mana does not pay is offered (wrong, CR 602.2b,
    /// 605.3b).
    OwnTapUnreadByPotential,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::ManaAmountCountersFixedAtOne,
        "mana-amount-counters-fixed-at-one",
    ),
    (M::ManaAmountPotentialBlind, "mana-amount-potential-blind"),
    (
        M::OwnCounterSkippedByPotential,
        "mana-amount-own-counter-ignored",
    ),
    (M::OwnNameUnreadByPotential, "mana-count-own-name-unread"),
    (
        M::OwnChoiceUnreadByPotential,
        "mana-count-own-choice-unread",
    ),
    (M::OwnTapUnreadByPotential, "mana-count-own-tap-unread"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ManaAmountCountersFixedAtOne,
        &["605.3b"],
        &["a-source-counters-set-the-mana-and-the-castable-spells"],
    ),
    (
        M::ManaAmountPotentialBlind,
        &["605.3b"],
        &[
            "a-source-counters-set-the-mana-and-the-castable-spells",
            "a-sources-power-sets-the-mana-it-adds",
        ],
    ),
    (
        M::OwnCounterSkippedByPotential,
        &["605.3b"],
        &["a-source-that-adds-a-counter-first-reads-the-new-count"],
    ),
    (
        M::OwnNameUnreadByPotential,
        &["601.2g"],
        &["a-source-that-counts-its-own-namesakes-lists-the-spell-only-it-can-pay-for"],
    ),
    (
        M::OwnChoiceUnreadByPotential,
        &["601.2g"],
        &["a-real-land-that-counts-a-chosen-type-lists-the-spell-only-it-can-pay-for"],
    ),
    (
        M::OwnTapUnreadByPotential,
        &["605.3b"],
        &["a-spell-is-not-offered-when-a-sources-own-tap-lowers-the-size-its-mana-counts"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::ManaAmountCountersFixedAtOne,
        "gx-core::control::activate::potential::branch::cond",
    ),
    (
        M::ManaAmountPotentialBlind,
        "gx-core::control::activate::potential::branch::cond",
    ),
    (
        M::OwnCounterSkippedByPotential,
        "gx-core::control::activate::potential::branch::cond",
    ),
    (
        M::OwnNameUnreadByPotential,
        "gx-core::control::activate::potential::branch::cond",
    ),
    (
        M::OwnChoiceUnreadByPotential,
        "gx-core::control::activate::potential::branch::cond",
    ),
    (
        M::OwnTapUnreadByPotential,
        "gx-core::control::activate::potential::branch::own_tap",
    ),
];
