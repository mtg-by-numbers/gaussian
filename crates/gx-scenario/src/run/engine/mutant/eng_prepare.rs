// group: EngPrepare + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_prepare`: engine points for prepared
//! permanents (CR 723.3, 723.3a, 723.3c; `docs/rules/723-prepare.md`). A variant is
//! a one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngPrepare;
    /// Becoming prepared while already prepared makes another copy of the
    /// prepare spell (CR 723.3a, 723.3c).
    PreparedTwiceCopiesTwice,
    /// The permanent stays prepared after its copy is cast (CR 601.2i, 723.3c).
    PreparedStaysAfterCast,
    /// The copy of a prepare spell is offered to its owner, not to the
    /// permanent's controller (CR 723.3c).
    PreparedCopyCastableByOwner,
    /// A card with a prepare spell lists a cast of the spell from its own
    /// card in hand (wrong, CR 723.3, 723.4).
    PrepareSpellCastFromHand,
    /// A permanent that enters prepared is not prepared in the batch of its
    /// entry: no designation and no copy of its prepare spell (CR 723.3a,
    /// 614.1c).
    EntersPreparedLate,
    /// A permanent that is a copy of a prepare card reads the prepare spell
    /// off its own card, not the copiable values (CR 723.2b, 707.2).
    PrepareReadsSlotCard,
    /// The copy of a sorcery prepare spell is cast at instant timing (wrong,
    /// CR 723.1, 601.3).
    PrepareSpellTimingIgnored,
    /// The copy of the prepare spell made as a prepared permanent phases in
    /// reads its own card, not the copiable values' (wrong, CR 723.3c, 723.2b).
    RemakeReadsSlotCard,
    /// A permanent that enters as a copy of a card that enters prepared is asked for the
    /// prepare spell of its own card, so it isn't prepared (wrong, CR 614.12, 723.2b).
    EntryCopyPreparesItsOwnCard,
    /// A cast prepared spell is not recognized as prepared by a cast trigger (wrong, CR 723.3d).
    PreparedSpellUnheard,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::PreparedTwiceCopiesTwice, "prepared-twice-copies-twice"),
    (M::PreparedStaysAfterCast, "prepared-stays-after-cast"),
    (
        M::PreparedCopyCastableByOwner,
        "prepared-copy-castable-by-owner",
    ),
    (M::PrepareSpellCastFromHand, "prepare-spell-cast-from-hand"),
    (M::EntersPreparedLate, "enters-prepared-late"),
    (M::PrepareReadsSlotCard, "prepare-reads-slot-card"),
    (
        M::PrepareSpellTimingIgnored,
        "prepare-spell-timing-ignored",
    ),
    (M::RemakeReadsSlotCard, "remake-reads-slot-card"),
    (
        M::EntryCopyPreparesItsOwnCard,
        "entry-copy-prepares-its-own-card",
    ),
    (M::PreparedSpellUnheard, "prepared-spell-unheard"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PreparedTwiceCopiesTwice,
        &["723.3a", "723.3c"],
        &["a-prepared-permanent-has-one-copy-of-its-prepare-spell-in-exile"],
    ),
    (
        M::PreparedStaysAfterCast,
        &["723.3c"],
        &[
            "the-controller-casts-the-prepare-spell-copy-and-the-permanent-is-unprepared",
        ],
    ),
    (
        M::PreparedCopyCastableByOwner,
        &["723.3c"],
        &["a-prepare-spell-copy-is-offered-to-its-permanents-controller-and-nobody-else"],
    ),
    (
        M::PrepareSpellCastFromHand,
        &["723.3", "723.4"],
        &["the-prepare-spell-is-never-cast-from-its-card"],
    ),
    (
        M::EntersPreparedLate,
        &["723.3a", "614.1c"],
        &[
            "a-real-card-cast-from-hand-enters-prepared",
            "a-real-card-put-onto-the-battlefield-enters-prepared",
            "a-token-copy-of-a-prepare-card-enters-prepared",
            "a-prepare-card-entering-under-another-player-is-prepared-for-them",
        ],
    ),
    (
        M::PrepareReadsSlotCard,
        &["723.2b"],
        &["a-permanent-that-becomes-a-copy-of-a-prepare-card-can-become-prepared"],
    ),
    (
        M::PrepareSpellTimingIgnored,
        &["723.1"],
        &[
            "a-prepare-spell-is-an-instant-or-sorcery-and-is-timed-as-one",
            "the-copy-of-a-sorcery-is-not-cast-for-five-colours-in-the-turn-of-another-player",
        ],
    ),
    (
        M::RemakeReadsSlotCard,
        &["723.3c"],
        &["a-prepared-copy-of-a-prepare-card-has-its-spell-copy-again-as-it-phases-in"],
    ),
    (
        M::EntryCopyPreparesItsOwnCard,
        &["723.3a", "723.2b"],
        &["a-real-creature-that-enters-as-a-copy-of-a-prepare-card-enters-prepared"],
    ),
    (
        M::PreparedSpellUnheard,
        &["723.3d"],
        &["a-real-prepared-spell-cast-from-exile-is-copied-once"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PreparedTwiceCopiesTwice, "gx-core::exec::prepare"),
    (
        M::PreparedStaysAfterCast,
        "gx-core::control::cast::origin::prepared",
    ),
    (
        M::PreparedCopyCastableByOwner,
        "gx-core::control::cast::origin::prepared",
    ),
    (
        M::PrepareSpellCastFromHand,
        "gx-core::control::cast::faces",
    ),
    (M::EntersPreparedLate, "gx-core::act::entering"),
    (M::PrepareReadsSlotCard, "gx-core::exec::prepare"),
    (M::RemakeReadsSlotCard, "gx-core::exec::prepare"),
    (
        M::EntryCopyPreparesItsOwnCard,
        "gx-core::act::entering::prepared",
    ),
    (
        M::PrepareSpellTimingIgnored,
        "gx-core::control::cast::origin::prepared",
    ),
    (M::PreparedSpellUnheard, "gx-core::trigger::program"),
];
