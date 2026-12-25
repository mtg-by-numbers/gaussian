// group: EngLess + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_less`: the engine point for damage that a
//! replacement makes less of (CR 614.1a). The variant is a one-line wrong branch
//! in `gx-core` behind `gx_state::mutant::on("name")`, compiled in a debug build
//! only.

group! {
    EngLess;
    /// Damage minus a number, or halved, stays whole (wrong, CR 614.1a).
    DamageNotLessened,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::DamageNotLessened, "damage-not-lessened")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::DamageNotLessened,
    &["614.1a"],
    &[
        "a-real-enchantment-takes-one-off-each-damage-to-your-creatures",
        "a-real-creature-halves-damage-rounded-down",
        "a-real-creature-takes-one-off-the-damage-of-spells-only",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::DamageNotLessened, "gx-core::replace::less")];
