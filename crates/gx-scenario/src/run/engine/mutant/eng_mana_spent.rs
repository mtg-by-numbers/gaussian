// group: EngManaSpent + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_mana_spent`: the engine point for
//! reading mana spent to cast a spell (CR 601.2h). A variant is a one-line
//! wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngManaSpent;
    /// `gx_core::mana::spent::read` always returns 0, so a spell or entering
    /// permanent sees no mana spent to cast it (CR 601.2h).
    ManaSpentReadsZero,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::ManaSpentReadsZero, "mana-spent-reads-zero")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ManaSpentReadsZero,
    &["601.2h"],
    &["a-real-spell-reads-the-mana-spent-to-cast-it"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::ManaSpentReadsZero, "gx-core::mana::spent")];
