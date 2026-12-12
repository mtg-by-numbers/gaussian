// group: ManaRiderTrigger + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::mana_rider_trigger`: the engine points of
//! mana that makes a trigger when it is spent (CR 106.6, 603.7a): a one-line
//! wrong branch behind `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md,
//! "Engine points").

group! {
    ManaRiderTrigger;
    /// A rider's trigger is made for a spell of any kind (wrong, CR 106.6, 603.7a).
    RiderAnySpellTriggers,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::RiderAnySpellTriggers, "mana-rider-any-spell-triggers")];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::RiderAnySpellTriggers,
    &["106.6"],
    &["mana-spent-on-a-spell-that-shares-nothing-makes-no-trigger"],
)];

pub const HOMES: &[(M, &str)] = &[(M::RiderAnySpellTriggers, "gx-core::mana::rider")];
