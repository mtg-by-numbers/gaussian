//! `gx-scenario::run::engine::mutant::eng_lki_counters`: the engine point for
//! the counters a departed source keeps in its last-known row (CR 608.2h,
//! 122.2). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngLkiCounters;
    /// The departing source's counters are not written to the last-known
    /// row's spill pool entries, so the ability that reads them as the source
    /// last existed finds none (CR 608.2h, 122.2).
    LkiCountersDropped,
    /// A count of the counters of every kind stops at the first kind the
    /// object holds, so an object with two kinds counts one (CR 122.1 broken).
    CountAllKindsFirstOnly,
    /// A count of what is attached to an ability's source reads the live
    /// board when the source is gone, not what was attached to it as it left
    /// (CR 113.7a, 608.2h).
    CountAttachedReadsLiveBoard,
    /// A source that left before its trigger resolves was neither equipped, enchanted nor modified
    /// (wrong, CR 608.2h, 700.9).
    LeftSourceWasBare,
    /// A permanent on the battlefield with an Aura attached is not enchanted (wrong, CR 303.4).
    EnchantedPermanentReadsBare,
    /// A count of what was attached to a gone source takes an attached card
    /// that changed zones since for a new object in its slot, and leaves it
    /// out where the rule counts it (CR 400.7, 608.2h).
    CountAttachedIncarnationOnly,
    /// Of more than six objects attached to a source that left, only six are counted (wrong, CR 608.2h).
    AttachedNumberStopsAtSix,
    /// An object that was attached to a gone source is the object its card has become, so "other
    /// than" the Aura that gave the ability counts that Aura (wrong, CR 201.5a, 400.7, 608.2h).
    AttachedAsItLeftIsTheNewObject,
    /// Doubling every kind of counter an object holds doubles only the first
    /// kind, so an object with two kinds keeps the second as it was (CR 701.10e).
    EachKindDoublesFirstOnly,
    /// The counters an object had are not kept for the ability its own leaving
    /// makes, so that ability finds none (CR 122.2, 122.8, 603.10a).
    LeavingCountersNotKept,
    /// The counters an object had are not kept for a delayed trigger watching
    /// it leave the battlefield, so that trigger finds none (CR 122.8, 603.7, 608.2h).
    DelayedLeavingCountersNotKept,
    /// Of an object with more than six kinds of counters only six are kept (CR 122.2).
    LeavingCountersSixKindsOnly,
    /// "Put its counters on" puts only the first kind the object had (CR 122.8).
    PutCountersFirstKindOnly,
    /// "Move all counters" moves only the first kind (CR 122.5).
    MovedCountersFirstKindOnly,
    /// Moving counters copies them: the first object keeps its own (CR 122.5).
    MovedCountersCopied,
    /// How many counters move is asked for though none can (wrong, CR 614.17c, 122.5).
    AskedThoughNoneMoves,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LkiCountersDropped, "lki-counters-dropped"),
    (M::CountAllKindsFirstOnly, "count-all-kinds-first-only"),
    (M::CountAttachedReadsLiveBoard, "count-attached-reads-live-board"),
    (M::LeftSourceWasBare, "left-source-was-bare"),
    (M::EnchantedPermanentReadsBare, "enchanted-permanent-reads-bare"),
    (M::CountAttachedIncarnationOnly, "count-attached-incarnation-only"),
    (M::AttachedNumberStopsAtSix, "attached-number-stops-at-six"),
    (M::AttachedAsItLeftIsTheNewObject, "attached-as-it-left-is-the-new-object"),
    (M::EachKindDoublesFirstOnly, "each-kind-doubles-first-only"),
    (M::LeavingCountersNotKept, "leaving-counters-not-kept"),
    (
        M::DelayedLeavingCountersNotKept,
        "delayed-leaving-counters-not-kept",
    ),
    (M::LeavingCountersSixKindsOnly, "leaving-counters-six-kinds-only"),
    (M::PutCountersFirstKindOnly, "put-its-counters-first-kind-only"),
    (M::MovedCountersFirstKindOnly, "moved-counters-first-kind-only"),
    (M::MovedCountersCopied, "moved-counters-are-copied"),
    (M::AskedThoughNoneMoves, "number-asked-though-none-moves"),
];

/// The rule-wide engine point; every other is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[(M::MovedCountersCopied, &["122.5"])];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LkiCountersDropped,
        &["608.2h"],
        &[
            "a-sacrificed-source-keeps-the-counters-it-last-had",
            "a-sacrificed-source-passes-a-counter-test-it-last-met",
            "a-real-lone-attacker-that-died-is-surveilled-for-with-the-counters-it-had",
        ],
    ),
    (
        M::CountAllKindsFirstOnly,
        &["122.1a"],
        &["a-count-of-every-counter-kind-is-the-sum-over-the-kinds"],
    ),
    (
        M::CountAttachedReadsLiveBoard,
        &["608.2h"],
        &[
            "a-count-of-what-was-attached-reads-last-known-information",
            "a-count-of-what-was-attached-counts-one-that-left-since",
            "a-real-attacker-that-left-counts-an-equipment-token-that-is-gone",
            "a-real-attacker-destroyed-with-its-equipment-counts-them-all",
            "a-real-attacker-that-left-counts-the-aura-that-is-a-creature-since",
            "a-real-attacker-that-left-does-not-count-an-equipment-that-went-before",
        ],
    ),
    (
        M::EnchantedPermanentReadsBare,
        &["303.4"],
        &[
            "a-real-enchanted-creature-attacks-and-exiles-a-permanent",
            "a-real-enchanted-creature-makes-a-token-at-the-upkeep-of-every-player",
        ],
    ),
    (
        M::LeftSourceWasBare,
        &["608.2h"],
        &[
            "a-real-creature-enchanted-by-a-bestowed-aura-leaves-and-exiles-its-target",
            "a-real-creature-enchanted-by-an-aura-token-that-is-gone-too-draws-two",
            "a-real-creature-enchanted-by-an-aura-token-that-is-gone-too-exiles-its-target",
            "a-real-creature-that-died-with-its-aura-in-response-still-draws-the-additional-card",
            "a-real-enchanted-creature-that-phased-out-with-its-aura-draws-two",
            "a-real-tapped-creature-enchanted-by-a-bestowed-aura-leaves-and-makes-its-token",
            "a-real-tapped-creature-that-leaves-together-with-its-aura-makes-its-token",
            "a-real-enchanted-creature-returned-at-the-upkeep-still-makes-its-token",
            "a-real-tapped-creature-enchanted-by-an-aura-token-that-is-gone-too-makes-its-token",
        ],
    ),
    (
        M::CountAttachedIncarnationOnly,
        &["608.2h"],
        &["a-count-of-what-was-attached-counts-a-card-that-moved-beside-a-token"],
    ),
    (
        M::AttachedNumberStopsAtSix,
        &["608.2h"],
        &[
            "a-real-attacker-with-seven-equipment-that-left-makes-seven-tokens",
            "a-real-equipped-attacker-with-seven-equipment-that-left-takes-seven-life",
        ],
    ),
    (
        M::AttachedAsItLeftIsTheNewObject,
        &["201.5a"],
        &[
            "a-real-given-trigger-leaves-its-aura-out-once-the-creature-is-gone",
            "a-real-given-trigger-leaves-its-aura-out-once-both-are-gone",
            "two-real-given-triggers-each-leave-their-own-aura-out-once-the-creature-is-gone",
        ],
    ),
    (
        M::EachKindDoublesFirstOnly,
        &["122.1a", "122.1i"],
        &[
            "a-real-sorcery-takes-every-counter-off-each-opponent",
            "doubling-each-kind-of-counter-on-a-target",
            "doubling-each-kind-on-two-targets-reads-each-number-first",
            "removing-all-counters-takes-every-kind-off-the-target",
            "a-real-choice-doubles-every-kind-on-a-permanent-and-on-its-controller",
        ],
    ),
    (
        M::LeavingCountersNotKept,
        &["122.8", "608.2h"],
        &[
            "a-real-dying-creature-puts-every-kind-of-its-counters-on-another",
            "a-real-copy-of-a-leaving-trigger-puts-the-dead-creatures-counters-too",
            "a-real-watcher-that-dies-with-another-puts-the-counters-of-both",
            "a-real-wipe-of-forty-creatures-with-four-kinds-of-counters-keeps-each-count",
            "a-real-doubler-asks-a-source-that-left-for-the-counters-it-had",
            "a-real-creature-draws-for-each-oil-counter-it-died-with",
        ],
    ),
    (
        M::DelayedLeavingCountersNotKept,
        &["122.8", "603.7c", "608.2h"],
        &["a-real-redirect-delayed-death-trigger-moves-counters-and-draws"],
    ),
    (
        M::LeavingCountersSixKindsOnly,
        &["122.8"],
        &[
            "a-real-dying-creature-puts-all-seven-kinds-of-its-counters-on-another",
            "two-real-creatures-with-seven-and-nine-kinds-of-counters-die-together-and-each-leaves-its-own",
        ],
    ),
    (
        M::PutCountersFirstKindOnly,
        &["122.8"],
        &[
            "a-real-dying-creature-puts-every-kind-of-its-counters-on-another",
            "a-real-creature-asks-as-it-dies-whether-it-had-counters",
        ],
    ),
    (
        M::MovedCountersFirstKindOnly,
        &["122.5"],
        &[
            "a-real-artifact-takes-the-counters-of-the-dead-and-moves-them-all-on",
            "a-real-spell-moves-every-kind-of-counter-between-two-creatures",
        ],
    ),
    (
        M::AskedThoughNoneMoves,
        &["614.17c"],
        &[
            "a-real-move-of-one-kind-that-cant-be-put-there-asks-for-no-number",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::LkiCountersDropped,
        "gx-state::event::emit::triggers::spill",
    ),
    (M::CountAllKindsFirstOnly, "gx-core::exec::counters"),
    (M::CountAttachedReadsLiveBoard, "gx-core::exec::each"),
    (M::LeftSourceWasBare, "gx-core::act::lki"),
    (M::EnchantedPermanentReadsBare, "gx-view::chars::worn"),
    // The row of 303.4 names first where the enchant ability is compiled.
    (M::EnchantedPermanentReadsBare, "gx-compile::keyword"),
    (M::CountAttachedIncarnationOnly, "gx-core::exec::each"),
    (M::AttachedNumberStopsAtSix, "gx-core::act::lki::left"),
    (M::AttachedAsItLeftIsTheNewObject, "gx-core::exec::each"),
    (M::EachKindDoublesFirstOnly, "gx-core::exec::seat_ops"),
    (M::LeavingCountersNotKept, "gx-core::act::lki::left"),
    (M::DelayedLeavingCountersNotKept, "gx-core::act::lki::left"),
    (M::LeavingCountersSixKindsOnly, "gx-state::event::emit::triggers"),
    (M::PutCountersFirstKindOnly, "gx-core::exec::counters"),
    (M::MovedCountersFirstKindOnly, "gx-core::exec::counters"),
    (M::AskedThoughNoneMoves, "gx-core::exec::counters"),
    (M::MovedCountersCopied, "gx-core::exec::counters"),
];
