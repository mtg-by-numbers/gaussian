//! `gx-scenario::run::engine::mutant::eng_zone`: engine points for zones,
//! stack objects and nested replacements (CR 400.7f, 616.1g). A variant is a
//! one-line wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    EngZone;
    /// A trigger resolving after its source left the battlefield finds no
    /// new object for the source: the Aura that fell off its host keeps no
    /// public `new_ref` (CR 400.7f, 704.5m).
    AuraNewObjectLost,
    /// A permanent spell that resolves leaves the effects scoped to it
    /// behind: the permanent is a new object no record names (CR 400.7a,
    /// 112.4).
    SpellEffectsDropped,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AuraNewObjectLost, "aura-new-object-lost"),
    (M::SpellEffectsDropped, "ce-carry-dropped"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AuraNewObjectLost,
        &["400.7f"],
        &["an-aura-trigger-finds-the-card-it-became-after-its-host-left"],
    ),
    (
        M::SpellEffectsDropped,
        &["400.7a", "112.4"],
        &["an-effect-on-a-creature-spell-carries-to-the-permanent"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AuraNewObjectLost, "gx-core::act::lki::read"),
    (M::SpellEffectsDropped, "gx-state::event::emit::ce"),
];
