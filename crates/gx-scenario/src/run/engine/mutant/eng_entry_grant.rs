// group: EngEntryGrant + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_entry_grant`: engine point for entry
//! grants (CR 614.12, 701.7b; `docs/rules/701-moving-cards.md`). A variant is a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngEntryGrant;
    /// An entry grant tests the entering object's printed types and subtypes
    /// and skips the battlefield's continuous effects, so an object a static
    /// makes an Angel as it enters misses an Angel grant (CR 614.12, 701.7b).
    EntryGrantReadsPrintedOnly,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::EntryGrantReadsPrintedOnly, "entry-grant-reads-printed-only")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::EntryGrantReadsPrintedOnly,
    &["701.7b", "614.12"],
    &["an-entry-grant-reads-the-subtypes-a-static-gives-the-entering-object"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::EntryGrantReadsPrintedOnly,
    "gx-core::act::entering::grant",
)];
