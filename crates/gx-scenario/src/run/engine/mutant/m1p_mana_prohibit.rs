// group: M1pManaProhibit + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::m1p_mana_prohibit`: the wrong engines of mana that can't be
//! spent to cast some spells (CR 106.6, 118.12). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")` in `gx-core::control::admit`; `CoreEngine` turns the `POINTS`
//! name on for each engine call (docs/hld/16-scenarios.md, "Engine points"). Debug builds only.

group! {
    M1pManaProhibit;
    /// A prohibition pays no ability (wrong, CR 106.6, 602.2b). Engine point
    /// `mana-prohibition-ability-ignored`.
    ProhibitionBarsAbility,
    /// A prohibition pays no cost an instruction asks for, a ward included (wrong, CR 106.6,
    /// 118.12). Engine point `mana-prohibition-cost-ignored`.
    BarredManaPaysNoCost,
    /// A prohibition bars no spell: the unit pays a spell of any type (wrong, CR 106.6). Engine
    /// point `mana-prohibition-pays-any-spell`.
    ProhibitedSpellPaid,
    /// A prohibition pays no cost to attack or block (wrong, CR 106.6, 508.1h, 509.1d). Engine
    /// point `mana-prohibition-tax-ignored`.
    BarredManaPaysNoTax,
    /// Any restricted unit pays a cost to attack or block (wrong, CR 106.6, 508.1h). Engine point
    /// `mana-restriction-pays-a-tax`.
    RestrictedManaPaysTax,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ProhibitionBarsAbility, "mana-prohibition-ability-ignored"),
    (M::BarredManaPaysNoCost, "mana-prohibition-cost-ignored"),
    (M::ProhibitedSpellPaid, "mana-prohibition-pays-any-spell"),
    (M::BarredManaPaysNoTax, "mana-prohibition-tax-ignored"),
    (M::RestrictedManaPaysTax, "mana-restriction-pays-a-tax"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ProhibitionBarsAbility,
        &["106.6"],
        &["mana-barred-from-nonartifact-spells-pays-an-ability"],
    ),
    (
        M::BarredManaPaysNoCost,
        &["118.12", "702.37e"],
        &[
            "mana-barred-from-nonartifact-spells-pays-a-ward-cost",
            "mana-barred-from-nonartifact-spells-turns-a-creature-face-up",
        ],
    ),
    (
        M::ProhibitedSpellPaid,
        &["106.6"],
        &["mana-barred-from-nonartifact-spells-pays-an-artifact-spell-only"],
    ),
    (
        M::BarredManaPaysNoTax,
        &["106.6", "508.1h"],
        &["mana-barred-from-nonartifact-spells-pays-an-attack-tax"],
    ),
    (
        M::RestrictedManaPaysTax,
        &["106.6", "508.1h"],
        &["mana-barred-from-nonartifact-spells-pays-an-attack-tax"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ProhibitionBarsAbility, "gx-core::control::admit"),
    (M::BarredManaPaysNoCost, "gx-core::control::admit"),
    (M::ProhibitedSpellPaid, "gx-core::control::admit"),
    (M::BarredManaPaysNoTax, "gx-core::control::admit"),
    (M::RestrictedManaPaysTax, "gx-core::control::admit"),
];
