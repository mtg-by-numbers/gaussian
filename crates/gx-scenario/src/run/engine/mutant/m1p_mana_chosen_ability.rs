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
    /// An ability of a creature card in a hand is read as one of a permanent: mana of the type
    /// that pays an ability on the battlefield only pays to cycle a card (wrong, CR 109.2,
    /// 602.2b). Engine point `chosen-mana-ability-zone-ignored`.
    AbilityZoneIgnored,
    /// The mana of an ability in any zone pays no ability of a card off the battlefield (wrong,
    /// CR 109.2c, 113.7). Engine point `chosen-mana-any-zone-lost`.
    AnyZoneLost,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AbilityClauseDropped, "chosen-mana-ability-clause-dropped"),
    (M::UnnamedTypeLost, "chosen-mana-unnamed-type-lost"),
    (M::AbilityZoneIgnored, "chosen-mana-ability-zone-ignored"),
    (M::AnyZoneLost, "chosen-mana-any-zone-lost"),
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
    (
        M::AbilityZoneIgnored,
        &["106.6"],
        &["mana-of-a-chosen-type-on-the-battlefield-rejects-cycling-a-creature-card-in-hand"],
    ),
    (
        M::AnyZoneLost,
        &["106.6"],
        &["mana-of-a-chosen-type-pays-cycling-a-creature-card-of-it-in-hand"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AbilityClauseDropped, "gx-core::mana::typed"),
    (M::UnnamedTypeLost, "gx-core::mana::typed"),
    (M::AbilityZoneIgnored, "gx-core::control::admit"),
    (M::AnyZoneLost, "gx-core::control::admit"),
];
