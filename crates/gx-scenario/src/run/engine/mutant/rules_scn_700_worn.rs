// group: Rules700Worn + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::rules_scn_700_worn`: the engine point for
//! the attachment-state read of "modified" (CR 700.9).

group! {
    Rules700Worn;
    /// An Aura counts toward "modified" whoever controls it, not only the
    /// permanent's own controller (wrong, CR 700.9).
    ModifiedIgnoresAuraController,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::ModifiedIgnoresAuraController,
    "modified-ignores-aura-controller",
)];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ModifiedIgnoresAuraController,
    &["700.9"],
    &["a-modified-creature-has-a-counter-an-equipment-or-its-own-aura"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::ModifiedIgnoresAuraController, "gx-view::chars")];
