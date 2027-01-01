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
    /// The ordering pass ranks a cast spell's mana record rows by the active
    /// seat and not with the move that makes their object, so a spell its
    /// non-active controller cast enters after its own record (CR 101.4, 400.7).
    ManaRecordRankedAlone,
    /// Mana comes from every kind of source that a card asks for (CR 106.3).
    ManaSourceNotAsked,
    /// The mana left in the pool counts as spent on the spell too (CR 601.2h).
    ManaLeftCountsAsSpent,
    /// Mana that may be spent on some things alone says nothing of its source (CR 106.3, 106.6).
    RestrictedManaOfNoSource,
    /// A source that was given up for its own mana ability was nothing (CR 106.3, 113.7a).
    ManaOfAGoneSourceOfNothing,
    /// What one card asks of the source of mana answers what another card asks (CR 106.3).
    ManaSourceMarksShared,
    /// Mana that stayed until end of combat no longer says where it came from after it (CR 106.3, 511.3).
    WornManaOfNoSource,
    /// Mana of the creature type its source chose says nothing of its source (CR 106.3, 106.6).
    TypedManaOfNoSource,
    /// A source that chose no creature type adds no mana (wrong, ruling of 2022-02-18).
    ManaOfNoTypeNotAdded,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ManaSpentReadsZero, "mana-spent-reads-zero"),
    (M::ManaRecordRankedAlone, "mana-record-ranked-alone"),
    (M::ManaSourceNotAsked, "mana-source-not-asked"),
    (M::ManaLeftCountsAsSpent, "mana-left-counts-as-spent"),
    (M::RestrictedManaOfNoSource, "restricted-mana-of-no-source"),
    (M::ManaOfAGoneSourceOfNothing, "mana-of-a-gone-source-of-nothing"),
    (M::ManaSourceMarksShared, "mana-source-marks-shared"),
    (M::WornManaOfNoSource, "worn-mana-of-no-source"),
    (M::TypedManaOfNoSource, "typed-mana-of-no-source"),
    (M::ManaOfNoTypeNotAdded, "mana-of-no-type-not-added"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TypedManaOfNoSource,
        &["608.2h", "614.12"],
        &[
            "a-real-land-that-is-a-creature-says-its-chosen-type-and-its-source",
            "mana-of-a-chosen-type-from-an-artifact-gives-counters",
            "mana-of-a-chosen-type-answers-two-real-cards",
        ],
    ),
    (
        M::ManaOfNoTypeNotAdded,
        &["106.6"],
        &["mana-of-a-real-land-with-no-chosen-type-pays-for-nothing"],
    ),
    (
        M::ManaSpentReadsZero,
        &["601.2h"],
        &[
            "a-real-spell-reads-the-mana-spent-to-cast-it",
            "a-creature-enters-as-a-copy-of-what-costs-no-more-than-the-mana-spent-on-it",
        ],
    ),
    (
        M::ManaSpentReadsZero,
        &["608.2h"],
        &[
            "a-real-enters-trigger-targets-by-the-mana-spent-to-cast-it",
            "a-real-enters-trigger-targets-by-the-colours-of-mana-spent",
        ],
    ),
    (
        M::ManaRecordRankedAlone,
        &["400.7"],
        &["a-spell-cast-at-instant-speed-keeps-its-mana-record-as-it-enters"],
    ),
    (
        M::ManaSourceNotAsked,
        &["608.2h"],
        &[
            "a-real-permanent-hears-a-spell-cast-with-mana-from-a-treasure",
            "a-real-class-hits-for-the-mana-value-of-a-spell-paid-by-a-treasure",
            "a-real-enchantment-makes-a-token-for-each-mana-from-a-cave",
            "a-real-x-spell-makes-a-treasure-for-each-mana-from-a-desert",
            "a-real-discard-is-chosen-when-a-treasure-paid-for-it",
            "a-real-pump-counts-the-mana-from-treasures",
            "a-real-creature-draws-as-it-enters-if-a-treasure-paid-for-it",
            "a-real-construct-replaces-the-treasures-that-paid-for-it",
            "mana-from-a-treasure-is-not-mana-from-a-cave",
            "a-treasure-that-is-a-creature-still-makes-mana-from-a-treasure",
            "mana-from-a-treasure-in-the-pool-pays-for-another-mana-ability",
        ],
    ),
    (
        M::ManaLeftCountsAsSpent,
        &["608.2h"],
        &[
            "a-real-permanent-hears-a-spell-cast-with-mana-from-a-treasure",
        ],
    ),
    (
        M::RestrictedManaOfNoSource,
        &["608.2h"],
        &[
            "restricted-mana-from-a-treasure-is-mana-from-a-treasure",
        ],
    ),
    (
        M::ManaOfAGoneSourceOfNothing,
        &["608.2h"],
        &[
            "a-real-permanent-hears-a-spell-cast-with-mana-from-a-treasure",
            "a-real-dragon-hears-its-own-tapped-treasures-pay-a-turn-later",
            "a-real-class-hits-for-the-mana-value-of-a-spell-paid-by-a-treasure",
            "a-real-discard-is-chosen-when-a-treasure-paid-for-it",
            "a-real-pump-counts-the-mana-from-treasures",
            "a-real-threat-gets-more-when-a-treasure-paid-for-it",
            "a-real-creature-hears-the-treasure-that-automatic-payment-gave-up",
            "a-real-creature-draws-as-it-enters-if-a-treasure-paid-for-it",
            "a-real-dragon-gains-haste-if-a-treasure-paid-for-it",
            "a-real-construct-replaces-the-treasures-that-paid-for-it",
            "mana-from-a-treasure-is-not-mana-from-a-cave",
        ],
    ),
    (
        M::ManaSourceMarksShared,
        &["608.2h"],
        &[
            "mana-from-a-treasure-is-not-mana-from-a-cave",
        ],
    ),
    (
        M::WornManaOfNoSource,
        &["608.2h"],
        &["a-real-creatures-mana-that-outlasts-combat-is-mana-from-creatures"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ManaSpentReadsZero, "gx-core::mana::spent"),
    (M::ManaRecordRankedAlone, "gx-core::replace::apnap"),
    (M::ManaSourceNotAsked, "gx-core::mana::spent"),
    (M::ManaLeftCountsAsSpent, "gx-core::mana::spent"),
    (M::RestrictedManaOfNoSource, "gx-core::mana::spent"),
    (M::ManaOfAGoneSourceOfNothing, "gx-core::exec::seat_ops"),
    (M::ManaSourceMarksShared, "gx-core::mana::spent"),
    (M::WornManaOfNoSource, "gx-core::control::step::pool"),
    (M::TypedManaOfNoSource, "gx-core::mana::spent"),
    (M::ManaOfNoTypeNotAdded, "gx-core::exec::seat_ops"),
];
