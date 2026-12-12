// group: M1pManaChosenAbility + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::m1p_mana_chosen_ability`: the wrong engine of mana limited to
//! the type its source chose that also pays an ability of a creature of that type (CR 106.6,
//! 602.2b). A variant is a one-line wrong branch behind `gx_state::mutant::on("name")` in
//! `gx-core::mana::typed`; `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Debug builds only.

group! {
    M1pManaChosenAbility;
    /// The ability clause is dropped: the unit pays creature spells of the type and no ability
    /// (wrong, CR 106.6, 602.2b). Engine point `chosen-mana-ability-clause-dropped`.
    AbilityClauseDropped,
    /// A chosen type that no card of the program names adds no mana, so a creature of every type
    /// cannot be cast with it (wrong, CR 106.6, 702.73a). Engine point
    /// `chosen-mana-unnamed-type-lost`.
    UnnamedTypeLost,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AbilityClauseDropped, "chosen-mana-ability-clause-dropped"),
    (M::UnnamedTypeLost, "chosen-mana-unnamed-type-lost"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AbilityClauseDropped,
        &["106.6"],
        &["mana-of-a-chosen-type-pays-an-ability-of-a-creature-of-it"],
    ),
    (
        M::UnnamedTypeLost,
        &["106.6"],
        &["mana-of-a-chosen-type-no-card-names-pays-a-changeling"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AbilityClauseDropped, "gx-core::mana::typed"),
    (M::UnnamedTypeLost, "gx-core::mana::typed"),
];
