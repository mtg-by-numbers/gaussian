// group: AttackWithEither + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::attack_with_either`: a wrong reading of an attack with one of two kinds of
//! creature or both (CR 508.3c, 603.2c), behind `toggle::on("name")` ([`toggle`] names it).

group! {
    AttackWithEither;
    /// Each such creature that attacks is an event of its own (wrong, CR 603.2c).
    HeardOfEach,
}

/// No wrong reading is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong readings: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::HeardOfEach,
    &["508.3d"],
    &["a-real-creature-and-the-commander-attack-together-as-one-event"],
)];

/// The module each wrong reading breaks.
pub const HOMES: &[(M, &str)] = &[(M::HeardOfEach, "gx-front::lower::atkdef")];

/// The toggle name a wrong reading turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::HeardOfEach => "attack-with-either-is-heard-of-each",
    }
}
