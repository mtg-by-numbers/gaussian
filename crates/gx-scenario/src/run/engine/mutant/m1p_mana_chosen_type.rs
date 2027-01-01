// group: M1pManaChosenType + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::m1p_mana_chosen_type`: the wrong engines of mana that pays
//! only for creature spells of the type its source chose (CR 106.6, 205.3m, 607.2d). A variant is
//! a one-line wrong branch behind `gx_state::mutant::on("name")` in `gx-core::mana::typed` or
//! `gx-core::control::admit`; `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Debug builds only.

group! {
    M1pManaChosenType;
    /// The unit pays a creature spell of any type (wrong, CR 106.6). Engine point
    /// `chosen-mana-pays-any-creature`.
    PaysAnyCreature,
    /// The unit reads the types in play now, not its own: a unit of one type pays a spell of
    /// another type that is chosen (wrong, CR 106.6). Engine point `chosen-mana-follows-source`.
    FollowsSource,
    /// The unit pays a Kindred spell of the type, which is no creature spell (wrong, CR 106.6,
    /// 308.1). Engine point `chosen-mana-pays-kindred`.
    PaysKindred,
    /// A unit for spells of the type with other words beside pays whatever is of the type (wrong,
    /// CR 106.6). Engine point `typed-mana-row-pays-its-type`.
    RowPaysItsType,
    /// A unit that pays some spells of any type beside those of its own pays only its own (wrong,
    /// CR 106.6). Engine point `typed-mana-other-spells-lost`.
    OtherSpellsLost,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::PaysAnyCreature, "chosen-mana-pays-any-creature"),
    (M::FollowsSource, "chosen-mana-follows-source"),
    (M::PaysKindred, "chosen-mana-pays-kindred"),
    (M::RowPaysItsType, "typed-mana-row-pays-its-type"),
    (M::OtherSpellsLost, "typed-mana-other-spells-lost"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PaysAnyCreature,
        &["106.6"],
        &["mana-of-a-chosen-type-pays-only-creature-spells-of-it"],
    ),
    (
        M::FollowsSource,
        &["106.6"],
        &["mana-of-two-chosen-types-keeps-each-units-type"],
    ),
    (
        M::PaysKindred,
        &["106.6"],
        &["mana-of-a-chosen-type-pays-only-creature-spells-of-it"],
    ),
    (
        M::RowPaysItsType,
        &["106.6"],
        &["mana-for-a-creature-spell-of-a-chosen-type-is-not-for-an-instant-of-it"],
    ),
    (
        M::OtherSpellsLost,
        &["106.6"],
        &["mana-for-a-chosen-type-or-a-legend-pays-both-and-no-other"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PaysAnyCreature, "gx-core::mana::typed"),
    (M::FollowsSource, "gx-core::mana::typed"),
    (M::PaysKindred, "gx-core::control::admit"),
    (M::RowPaysItsType, "gx-core::control::admit"),
    (M::OtherSpellsLost, "gx-core::control::admit"),
];
