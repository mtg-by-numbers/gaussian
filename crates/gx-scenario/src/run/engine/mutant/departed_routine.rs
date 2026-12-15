// group: DepartedRoutine + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::departed_routine`: the engine point for a
//! spell that leaves the stack while it resolves (CR 608.2, 400.7: "exile this
//! spell", then more text that asks a choice). A variant is a one-line wrong
//! branch behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points").

group! {
    DepartedRoutine;
    /// A resolving spell that left the stack has no text left to run once a
    /// choice it posed is answered: the rest of its text is dropped (wrong,
    /// CR 608.2).
    DepartedSpellTextLost,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::DepartedSpellTextLost, "departed-spell-text-lost")];

/// No point is rule-wide: it is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::DepartedSpellTextLost,
    &["701.24a"],
    &["a-sorcery-that-exiles-itself-and-shuffles-every-hand-and-graveyard-resolves"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::DepartedSpellTextLost, "gx-core::control::resolve")];
