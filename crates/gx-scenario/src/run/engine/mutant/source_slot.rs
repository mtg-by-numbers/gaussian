// group: SourceSlot + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::source_slot`: the engine point for a source of damage that has ceased to exist
//! (`gx-core::control::choose::mixed`; CR 609.7a, 111.7). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    SourceSlot;
    /// The object that took the slot of a token that is gone is offered as a source of damage (wrong, CR 609.7a).
    ReusedSlotIsASource,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::ReusedSlotIsASource, "source-pick-reads-a-reused-slot")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ReusedSlotIsASource,
    &["609.7a"],
    &["a-source-pick-does-not-offer-an-ability-in-the-place-of-a-token-that-is-gone"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::ReusedSlotIsASource, "gx-core::control")];
