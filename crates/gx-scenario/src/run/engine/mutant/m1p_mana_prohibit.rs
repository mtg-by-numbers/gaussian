// group: M1pManaProhibit + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::m1p_mana_prohibit`: the wrong engines of mana that can't be
//! spent to cast some spells (CR 106.6, 118.12). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")` in `gx-core::control::admit`; `CoreEngine` turns the `POINTS`
//! name on for each engine call (docs/hld/16-scenarios.md, "Engine points"). Debug builds only.

group! {
    M1pManaProhibit;
    /// A prohibition pays no ability (wrong, CR 106.6, 602.2b). Engine point
    /// `mana-prohibition-ability-ignored`.
    ProhibitionPaysNoAbility,
    /// A prohibition pays no cost an instruction asks for, a ward included (wrong, CR 106.6,
    /// 118.12). Engine point `mana-prohibition-cost-ignored`.
    ProhibitionPaysNoCost,
    /// A prohibition bars no spell: the unit pays a spell of any type (wrong, CR 106.6). Engine
    /// point `mana-prohibition-pays-any-spell`.
    ProhibitionPaysAnySpell,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ProhibitionPaysNoAbility, "mana-prohibition-ability-ignored"),
    (M::ProhibitionPaysNoCost, "mana-prohibition-cost-ignored"),
    (M::ProhibitionPaysAnySpell, "mana-prohibition-pays-any-spell"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ProhibitionPaysNoAbility,
        &["106.6"],
        &["mana-barred-from-nonartifact-spells-pays-an-ability"],
    ),
    (
        M::ProhibitionPaysNoCost,
        &["118.12"],
        &["mana-barred-from-nonartifact-spells-pays-a-ward-cost"],
    ),
    (
        M::ProhibitionPaysAnySpell,
        &["106.6"],
        &["mana-barred-from-nonartifact-spells-pays-an-artifact-spell-only"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ProhibitionPaysNoAbility, "gx-core::control::admit"),
    (M::ProhibitionPaysNoCost, "gx-core::control::admit"),
    (M::ProhibitionPaysAnySpell, "gx-core::control::admit"),
];
