// group: EngFullStore + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_full_store`: the engine point for a
//! priority list while the store has no free object slot (CR 602.2a; 05 "Dead
//! ends", #6931). Compiled in a debug build only.

group! {
    EngFullStore;
    /// An activated ability is listed with no slot for its object, so answering
    /// it ends the game (wrong, CR 602.2a).
    ActivationListed,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::ActivationListed, "activation-listed-in-a-full-store")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ActivationListed,
    &["602.2a"],
    &["an-activated-ability-is-not-offered-while-the-store-has-no-free-slot"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::ActivationListed, "gx-core::control::activate")];
