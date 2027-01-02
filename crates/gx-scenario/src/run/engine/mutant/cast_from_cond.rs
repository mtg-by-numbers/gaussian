// group: CastFromCond + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::cast_from_cond`: the wrong compile
//! (`toggle::on`, [`toggle`]) and the engine point ([`POINTS`]) for "if you
//! cast it (from your hand)" (CR 601.2a, 603.4).

group! {
    CastFromCond;
    /// A cast-from test compiles as "was cast from anywhere": a spell cast
    /// from a hand passes "if it was cast from a graveyard" (wrong, CR 601.2a).
    CastFromAnyZone,
    /// The trigger row's cast-from test holds for an object that was put onto
    /// the battlefield, not cast (wrong, CR 400.7, 601.2a).
    CastTestTrueWhenPut,
    /// A negated caster-hand source test drops the "was cast" guard, so an
    /// uncast spell copy on the stack passes "cast from anywhere other than
    /// your hand" (wrong, CR 707.10, 601.2a).
    NotCastFromHandAcceptsCopy,
    /// "If you've cast another spell this turn" counts the spell that asks
    /// (wrong, CR 608.2h, 601.2i).
    AnotherCastCountsItself,
    /// "When you cast this spell while you control" something asks for it again as the trigger
    /// resolves (wrong, CR 603.2).
    CastWhileAskedAgain,
    /// The "was cast" filter holds for every object, a token, a copy or one put onto the
    /// battlefield too (wrong, CR 400.7, 707.10).
    WasCastTrueWhenPut,
    /// The cast of a card whose own face asks nothing is not written down, so another object that
    /// asks finds it "not cast" (wrong, CR 601.2a).
    WasCastNotNoted,
    /// A copy of a card that is cast is not written down, as a copy put straight onto the stack
    /// is not (wrong, CR 707.12).
    CastCopyReadsUncast,
    /// "This spell has flash as long as" lets it be cast so at any time (wrong, CR 601.3d).
    FlashWhileIsAlways,
    /// Such a spell has no flash on the stack (wrong, CR 702.8a).
    OwnFlashNotOnTheStack,
    /// "If you revealed one or controlled one as you cast this spell" asks for the card shown alone
    /// (wrong, CR 601.2i).
    AsCastPairAsksTheCostAlone,
    /// Whether a spell is the first its player cast this game is counted as it resolves (wrong, CR 601.2i).
    FirstOfGameCountedLate,
    /// What was controlled as a spell became cast is not kept (wrong, CR 601.2i, 608.2h).
    AsCastNotNoted,
    /// A copy of a spell has what was controlled as the original was cast (wrong, CR 707.10).
    CopyKeepsTheNote,
    /// "If ..., it can't be countered" holds whatever the condition says: the text is read without it
    /// (wrong, CR 101.2).
    UncounterableWhateverTheCondition,
    /// The same, with the condition kept and not asked (wrong, CR 101.2).
    UncounterableConditionUnasked,
    /// A spell's cost of discarding a card at random lets its caster pick (wrong, CR 701.9b).
    CastRandomDiscardAsks,
    /// A permanent spell cast by another player that enters under your control reads as cast by
    /// you (wrong, CR 601.2a, 603.4).
    CastByOtherIgnored,
    /// A permanent spell cast by another player that enters under your control reads as not cast
    /// (wrong, CR 601.2a, 603.4).
    CastByOtherReadsUncast,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CastTestTrueWhenPut, "cast-test-true-when-put"),
    (M::WasCastTrueWhenPut, "was-cast-true-when-put"),
    (M::WasCastNotNoted, "was-cast-not-noted"),
    (M::CastCopyReadsUncast, "cast-copy-reads-uncast"),
    (M::AsCastNotNoted, "as-cast-not-noted"),
    (M::CopyKeepsTheNote, "copy-keeps-the-note"),
    (M::UncounterableConditionUnasked, "uncounterable-condition-unasked"),
    (M::CastRandomDiscardAsks, "cast-random-discard-asks"),
    (M::CastByOtherIgnored, "cast-by-other-ignored"),
    (M::CastByOtherReadsUncast, "cast-by-other-reads-uncast"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CastFromAnyZone,
        &["601", "608", "601.2a"],
        &[
            "a-real-spell-asking-if-it-was-cast-from-a-graveyard-makes-the-smaller-effect-from-hand",
            "a-real-sorcery-cast-from-graveyard-gives-its-token-a-counter-and-from-hand-does-not",
            "a-real-counter-only-for-a-spell-from-the-graveyard-goes-on-the-token-just-made",
        ],
    ),
    (
        M::CastTestTrueWhenPut,
        &["603"],
        &["a-real-enters-trigger-asking-if-you-cast-it-from-your-hand-ignores-a-creature-put-there"],
    ),
    (
        M::CastByOtherIgnored,
        &["601.2a"],
        &["a-real-creature-enters-if-you-cast-it-ignores-opponents-cast"],
    ),
    (
        M::NotCastFromHandAcceptsCopy,
        &["601", "707"],
        &["a-copy-of-a-real-sorcery-is-not-cast-from-outside-hand"],
    ),
    (
        M::CastWhileAskedAgain,
        &["113.6k"],
        &["a-real-sorcery-is-copied-if-a-creature-was-there-as-it-was-cast"],
    ),
    (
        M::AnotherCastCountsItself,
        &["608.2h"],
        &[
            "a-real-spell-does-not-count-itself-among-the-spells-cast-this-turn",
            "a-copy-of-a-real-spell-counts-the-spell-it-copies-as-another-one-cast",
            "a-real-instant-counts-the-other-spells-its-caster-cast",
            "a-real-sorcery-deals-the-total-mana-value-of-the-other-spells",
        ],
    ),
    (
        M::WasCastTrueWhenPut,
        &["400.7", "707.10", "611.3a"],
        &[
            "a-real-creature-put-onto-the-battlefield-was-not-cast",
            "a-real-copy-of-a-permanent-spell-was-not-cast",
            "a-real-reanimated-creature-is-copied",
            "a-real-creature-blinked-after-it-was-cast-was-not-cast",
            "a-real-reanimated-creature-has-no-haste-or-ward",
            "a-real-only-a-spell-that-was-not-cast-may-be-copied",
        ],
    ),
    (
        M::WasCastNotNoted,
        &["601.2a", "611.3a", "400.7d", "608.2h"],
        &[
            "a-real-creature-you-cast-is-destroyed-and-a-zombie-made",
            "a-real-creature-that-died-before-the-trigger-resolved-was-still-cast",
            "a-real-creature-taken-before-the-trigger-resolved-is-still-one-you-cast",
            "a-real-creature-you-cast-is-not-copied",
            "a-real-commander-cast-from-the-command-zone-was-cast",
            "a-real-cast-creature-has-haste-and-ward-and-keeps-them-when-taken",
            "a-real-cast-aura-fetches-one-and-the-fetched-one-was-not-cast",
        ],
    ),
    (
        M::CastCopyReadsUncast,
        &["707.12"],
        &["a-real-cast-copy-of-a-card-was-cast"],
    ),
    (
        M::FlashWhileIsAlways,
        &["601.3d"],
        &[
            "a-real-sorcery-has-flash-while-its-player-controls-a-merfolk",
            "a-real-sorcery-has-flash-after-a-crime-of-its-player",
            "a-real-creature-has-flash-while-its-player-controls-a-desert",
            "a-real-aura-has-flash-while-its-player-controls-a-spirit",
        ],
    ),
    (
        M::OwnFlashNotOnTheStack,
        &["601.3d"],
        &[
            "a-real-sorcery-has-flash-while-its-player-controls-a-merfolk",
            "a-real-creature-has-flash-while-its-player-controls-a-desert",
        ],
    ),
    (
        M::AsCastPairAsksTheCostAlone,
        &["608.2h", "603.4"],
        &[
            "a-real-counterspell-remembers-the-dragon-controlled-as-it-was-cast",
            "a-real-creature-draws-for-the-dragon-controlled-as-it-was-cast",
        ],
    ),
    (
        M::FirstOfGameCountedLate,
        &["608.2i"],
        &["a-real-spell-is-the-first-its-player-cast-this-game"],
    ),
    (
        M::AsCastNotNoted,
        &["608.2h", "603.4", "707.10"],
        &[
            "a-real-counterspell-remembers-the-dragon-controlled-as-it-was-cast",
            "a-real-creature-draws-for-the-dragon-controlled-as-it-was-cast",
            "a-real-copy-of-a-creature-spell-draws-for-the-card-shown-alone",
            "a-real-copy-has-the-card-shown-and-not-the-dragon-controlled",
        ],
    ),
    (
        M::CopyKeepsTheNote,
        &["707.10", "603.4"],
        &[
            "a-real-copy-has-the-card-shown-and-not-the-dragon-controlled",
            "a-real-copy-of-a-creature-spell-draws-for-the-card-shown-alone",
        ],
    ),
    (
        M::UncounterableWhateverTheCondition,
        &["101.2"],
        &[
            "a-real-spell-cant-be-countered-for-the-card-shown",
            "a-real-spell-cant-be-countered-while-two-instants-are-in-the-graveyard",
        ],
    ),
    (
        M::UncounterableConditionUnasked,
        &["101.2"],
        &[
            "a-real-spell-cant-be-countered-for-the-card-shown",
            "a-real-spell-cant-be-countered-while-two-instants-are-in-the-graveyard",
        ],
    ),
    (
        M::CastRandomDiscardAsks,
        &["701.9a"],
        &["a-real-spell-discards-a-card-at-random-as-it-is-cast"],
    ),
    (
        M::CastByOtherReadsUncast,
        &["601.2a", "603.4", "611.3a"],
        &[
            "a-spell-cast-by-another-that-enters-under-your-control-gives-no-counter",
            "a-spell-cast-by-another-that-enters-under-your-control-makes-no-copy",
            "a-spell-cast-by-another-that-enters-under-your-control-keeps-haste",
            "a-spell-cast-by-another-that-enters-under-your-control-draws-nothing",
        ],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CastFromAnyZone, "gx-compile::routine::flow::row::cast"),
    (M::CastTestTrueWhenPut, "gx-core::trigger::cond"),
    (M::NotCastFromHandAcceptsCopy, "gx-front::lower::flow"),
    (M::AnotherCastCountsItself, "gx-compile::routine::m1p::history"),
    (M::CastWhileAskedAgain, "gx-front::lower::cycling"),
    (M::WasCastTrueWhenPut, "gx-view::chars::subtype"),
    (M::WasCastNotNoted, "gx-core::control::cast::origin::rebound"),
    (M::CastCopyReadsUncast, "gx-core::control::cast::origin::rebound"),
    (M::FlashWhileIsAlways, "gx-front::lower::casting::when"),
    (M::OwnFlashNotOnTheStack, "gx-bench::real::statics"),
    (M::AsCastPairAsksTheCostAlone, "gx-front::lower::casting::as_cast"),
    (M::FirstOfGameCountedLate, "gx-front::lower::casting::as_cast"),
    (M::AsCastNotNoted, "gx-core::control::cast::noted"),
    (M::CopyKeepsTheNote, "gx-core::control::cast::noted"),
    (M::UncounterableWhateverTheCondition, "gx-front::lower::cycling"),
    (M::UncounterableConditionUnasked, "gx-core::exec::zone_ops"),
    (M::CastRandomDiscardAsks, "gx-core::control::cast::costs"),
    (M::CastByOtherIgnored, "gx-state::event::emit::facts"),
    (M::CastByOtherReadsUncast, "gx-state::facts"),
];

/// The wrong-compile toggle a variant turns on while the oracle card table is
/// built (`None` for an engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::CastFromAnyZone => Some("cast-from-any-zone"),
        M::CastTestTrueWhenPut
        | M::WasCastTrueWhenPut
        | M::WasCastNotNoted
        | M::CastCopyReadsUncast
        | M::AsCastNotNoted
        | M::CopyKeepsTheNote
        | M::UncounterableConditionUnasked
        | M::CastRandomDiscardAsks
        | M::CastByOtherIgnored
        | M::CastByOtherReadsUncast => None,
        M::NotCastFromHandAcceptsCopy => Some("not-cast-from-hand-accepts-copy"),
        M::AnotherCastCountsItself => Some("another-cast-counts-itself"),
        M::CastWhileAskedAgain => Some("cast-while-asked-again"),
        M::FlashWhileIsAlways => Some("flash-while-is-always"),
        M::OwnFlashNotOnTheStack => Some("own-flash-not-on-the-stack"),
        M::AsCastPairAsksTheCostAlone => Some("as-cast-pair-asks-the-cost-alone"),
        M::FirstOfGameCountedLate => Some("first-of-the-game-counted-as-it-resolves"),
        M::UncounterableWhateverTheCondition => Some("uncounterable-whatever-the-condition"),
    }
}
