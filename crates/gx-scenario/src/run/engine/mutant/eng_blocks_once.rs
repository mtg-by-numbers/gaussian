// group: EngBlocksOnce + HOMES + SCOPED + POINTS
//! A wrong engine for "whenever this creature blocks" (CR 509.3a).

group! {
    EngBlocksOnce;
    /// The ability triggers once for each creature blocked (wrong, CR 509.3a).
    BlocksHeardPerAttacker,
}

/// Engine point names.
pub const POINTS: &[(M, &str)] = &[(M::BlocksHeardPerAttacker, "blocks-heard-per-attacker")];

/// No rule-wide mutants.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario stems each kills.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::BlocksHeardPerAttacker,
    &["509.3a"],
    &[
        "a-real-creature-that-blocks-two-attackers-triggers-once",
        "a-real-construct-that-blocks-two-creatures-gets-one-counter",
    ],
)];

/// Module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::BlocksHeardPerAttacker, "gx-core::trigger::program")];
