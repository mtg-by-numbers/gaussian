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
    /// An entry grant whose objects are a filter row reaches every object its
    /// controller puts onto the battlefield (wrong, CR 614.1c).
    EntryGrantRowIgnored,
    /// The object as it would enter lacks what an effect changed of the permanent spell it was
    /// (wrong, CR 400.7a, 614.12).
    EnteringSpellEffectsUnread,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EntryGrantReadsPrintedOnly, "entry-grant-reads-printed-only"),
    (M::EntryGrantRowIgnored, "entry-grant-row-ignored"),
    (M::EnteringSpellEffectsUnread, "entry-reads-spell-effects-dropped"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EntryGrantReadsPrintedOnly,
        &["701.7b", "614.12"],
        &["an-entry-grant-reads-the-subtypes-a-static-gives-the-entering-object"],
    ),
    (
        M::EntryGrantRowIgnored,
        &["614.1c", "614.12"],
        &[
            "a-real-grant-of-counters-reaches-only-colourless-creatures",
            "a-real-grant-of-counters-skips-the-creatures-of-one-type",
            "a-real-grant-of-counters-depends-on-the-mana-value-of-what-enters",
        ],
    ),
    (
        M::EnteringSpellEffectsUnread,
        &["614.12"],
        &[
            "a-grant-of-counters-reads-the-colour-its-spell-was-given",
            "a-grant-of-counters-reads-a-spell-made-colourless",
            "a-grant-of-counters-reads-a-red-spell-made-colourless-later",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::EntryGrantReadsPrintedOnly,
        "gx-core::act::entering::grant",
    ),
    (M::EntryGrantRowIgnored, "gx-core::act::entering::grant"),
    (M::EnteringSpellEffectsUnread, "gx-core::act::entering::remove_all"),
];
