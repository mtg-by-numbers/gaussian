// group: ColourOnly + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::colour_only`: the wrong engines of a
//! cost reduction that lowers coloured mana only (CR 601.2f, 118.7), behind
//! `gx_state::mutant::on` in `gx-core::cost`. Compiled in a debug build only.

group! {
    ColourOnly;
    /// What a coloured-only reduction has past the coloured mana of the cost
    /// lowers generic mana (CR 118.7c is for the other reductions).
    ColourOnlyReducesGeneric,
    /// A coloured-only reduction is taken after the ordinary ones, which can
    /// cost the caster more than the other order (CR 601.2f).
    ColourOnlyTakenLast,
}


pub const POINTS: &[(M, &str)] = &[
    (M::ColourOnlyReducesGeneric, "colour-only-reduces-generic"),
    (M::ColourOnlyTakenLast, "colour-only-taken-last"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ColourOnlyReducesGeneric,
        &["601.2f", "607.2"],
        &["a-coloured-only-reduction-never-lowers-generic"],
    ),
    (
        M::ColourOnlyTakenLast,
        &["601.2f", "118.7"],
        &["a-coloured-only-reduction-is-taken-before-the-others"],
    ),
];

pub const HOMES: &[(M, &str)] = &[
    (M::ColourOnlyReducesGeneric, "gx-core::cost"),
    (M::ColourOnlyTakenLast, "gx-core::cost"),
];
