// group: EngEntryEffectInBatch + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_entry_effect_in_batch`: engine point for
//! an effect that changes a permanent it puts onto the battlefield
//! (CR 611.2e, 614.12; `docs/rules/611-612-continuous-and-text.md`). A variant is a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngEntryEffectInBatch;
    /// An effect of the same instruction on a permanent put in the open batch
    /// is not staged with the entry, so it is not on the permanent as it
    /// enters and what watches the entry sees the printed types (CR 611.2e).
    EntryEffectAfterEntry,
    /// An effect that says the permanent "becomes" something, made after the
    /// put, is made with the entry, so what watches the entry sees it changed
    /// (CR 611.2e, last sentence: it applies once the permanent is there).
    BecomesInEntryBatch,
    /// A replacement effect reads a permanent without the effect that says what
    /// it is as it enters, so creatures that enter as artifacts enter tapped
    /// under "creatures enter tapped" (CR 611.2e, 614.12).
    EntryEffectUnread,
    /// That effect is put among the active player's rows, in front of the move of another player's
    /// permanent, so a replacement effect reads the permanent without it (CR 614.12, 101.4).
    EntryEffectRankedAlone,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EntryEffectAfterEntry, "entry-effect-after-entry"),
    (M::BecomesInEntryBatch, "becomes-in-entry-batch"),
    (M::EntryEffectUnread, "entry-effect-unread"),
    (M::EntryEffectRankedAlone, "entry-effect-ranked-alone"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EntryEffectAfterEntry,
        &["611.2e"],
        &[
            "a-put-and-made-an-enchantment-enters-as-an-enchantment",
            "a-put-and-made-not-a-creature-enters-as-no-creature",
            "a-group-returned-with-another-type-enters-with-it",
            "a-creature-card-returned-as-a-zombie-enters-as-one",
            "a-dealt-damage-creature-returned-as-a-zombie-enters-as-one",
            "a-paid-return-made-a-zombie-enters-as-one",
        ],
    ),
    (
        M::BecomesInEntryBatch,
        &["611.2e"],
        &["a-put-and-then-becomes-an-enchantment-enters-as-it-was"],
    ),
    (
        M::EntryEffectUnread,
        &["614.12"],
        &[
            "a-group-returned-as-creatures-enters-as-creatures",
            "a-group-put-there-as-artifacts-enters-as-artifacts",
            "a-paid-return-made-a-zombie-gets-type-counter",
        ],
    ),
    (
        M::EntryEffectRankedAlone,
        &["614.12"],
        &["a-permanent-returned-as-an-enchantment-in-another-players-turn-is-judged-as-one"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EntryEffectAfterEntry, "gx-core::exec::effect"),
    (M::BecomesInEntryBatch, "gx-core::exec::entry_mutant"),
    (M::EntryEffectUnread, "gx-core::act::entering::changed"),
    (M::EntryEffectRankedAlone, "gx-core::replace::apnap"),
];
