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
    /// A grant that works from its owner's graveyard is not read from the
    /// graveyard, so a card there grants nothing (wrong, CR 113.6b, 614.1c).
    YardGrantSkipped,
    /// A grant that works from its owner's graveyard is read for the seat of
    /// the entering object rather than the card's owner (wrong, CR 614.1c, 614.12).
    YardGrantAnySeat,
    /// An embalm token enters without the exceptions its own embalm gives
    /// (wrong, CR 702.128a, 707.9b).
    EmbalmExceptionsDropped,
    /// Whether the object was made by its own embalm is not read as it enters,
    /// so its copy condition fails (wrong, CR 702.128a, 614.12).
    EmbalmConditionUnread,
    /// A graveyard-scoped entry grant works from the battlefield too (wrong, CR 113.6b).
    YardGrantOnBattlefield,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EntryGrantReadsPrintedOnly, "entry-grant-reads-printed-only"),
    (M::EntryGrantRowIgnored, "entry-grant-row-ignored"),
    (M::EnteringSpellEffectsUnread, "entry-reads-spell-effects-dropped"),
    (M::YardGrantSkipped, "yard-entry-grant-skipped"),
    (M::YardGrantAnySeat, "yard-entry-grant-any-seat"),
    (M::EmbalmExceptionsDropped, "embalm-exceptions-dropped"),
    (M::EmbalmConditionUnread, "embalm-condition-unread"),
    (
        M::YardGrantOnBattlefield,
        "yard-entry-grant-on-battlefield",
    ),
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
    (
        M::YardGrantSkipped,
        &["614.1c", "614.12"],
        &["a-graveyard-entry-grant-reads-the-human-type-as-it-enters"],
    ),
    (
        M::YardGrantAnySeat,
        &["614.1c", "614.12"],
        &["a-graveyard-entry-grant-does-not-reach-another-players-human"],
    ),
    (
        M::EmbalmExceptionsDropped,
        &["702.128a", "707.9b"],
        &[
            "an-embalmed-token-that-copies-a-creature-keeps-its-embalm-exceptions",
            "an-embalmed-token-that-declines-to-copy-is-a-zero-size-zombie",
            "an-embalmed-token-that-copies-a-legend-is-still-embalmed",
        ],
    ),
    (
        M::EmbalmConditionUnread,
        &["702.128a", "614.12"],
        &["an-embalmed-token-that-copies-a-creature-keeps-its-embalm-exceptions"],
    ),
    (
        M::YardGrantOnBattlefield,
        &["113.6b", "614.1c", "614.12"],
        &[
            "a-graveyard-entry-grant-is-not-read-from-the-battlefield",
            "a-graveyard-entry-grant-works-once-the-source-is-in-a-graveyard",
            "a-graveyard-entry-grant-counts-only-the-graveyard-copy",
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
    (M::YardGrantSkipped, "gx-core::act::entering::grant"),
    (M::YardGrantAnySeat, "gx-core::act::entering::grant"),
    (M::EmbalmExceptionsDropped, "gx-core::exec::faces"),
    (M::EmbalmConditionUnread, "gx-core::act::entering::grant"),
    (
        M::YardGrantOnBattlefield,
        "gx-core::act::entering::gate",
    ),
];
