// group: EngEventPlacements + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_event_placements`: engine points for
//! the object a cast trigger's event names and for several counter
//! placements in one batch (CR 603.2, 601.2i, 608.2f, 122.1). A variant is a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngEventPlacements;
    /// A cast trigger's event group names the trigger's own source instead of
    /// the spell that was cast (CR 603.2, 601.2i broken).
    CastSubjectReadsSource,
    /// A counter put in an open batch after another staged event is dropped,
    /// so the second placement of one instruction never happens (CR 608.2f,
    /// 122.1 broken).
    SecondPlacementDropped,
    /// A counters watcher triggers for each placement on its object in one
    /// batch, not once (CR 603.2c broken).
    CounterPlacementsTriggerEach,
    /// A counters watcher that reads how many counters were put reads the
    /// first placement's count on its object, not the batch's sum (CR 608.2h,
    /// 603.2c broken).
    CounterPlacementsSumFirstOnly,
    /// An opponent-loses-life watcher triggers once for each source of one
    /// batch of combat damage to that player, not once (CR 603.2c, 510.2,
    /// 120.3a broken).
    LifeLossTriggersPerSource,
    /// "One or more creatures deal combat damage to one or more players" carries one player,
    /// however many were dealt damage at once (CR 603.2c broken).
    DamageBatchCountsOnePlayer,
    /// A trigger on noncombat damage hears combat damage too (CR 603.2, 120.2 broken).
    NoncombatRowHearsCombat,
    /// "Whenever you tap a permanent" and "turn a permanent face up" read who controls the permanent, not
    /// whose effect did it (CR 701.26a, 708.7 broken).
    TappedByItsController,
    /// What another player chooses and taps by the ability's instruction is tapped by the
    /// ability's controller (CR 701.26a, 608.2d broken).
    AnotherPlayersTapIsYours,
    /// "One or more cards for the first time each turn" counts each card of the batch, so two cards
    /// at once are no first time (CR 603.2, 603.2c broken).
    BatchWatchCountsEachObject,
    /// "Put into exile from your graveyard" hears a card from any zone (CR 603.6c broken).
    ExileHeardFromAnyZone,
    /// A graveyard-to-hand trigger does not look back in time (CR 603.10a broken).
    ToHandNoLookBack,
    /// A to-hand trigger hears only leaves-the-battlefield moves, not moves from a graveyard (CR 603.6 broken).
    ToHandHearsLeaveOnly,
    /// A battlefield-to-command-zone trigger does not look back in time (CR 603.10a broken).
    LeaveToCommandNoLookBack,
    /// A battlefield-to-command-zone trigger hears `ToCommand` instead of `LeaveOther` (CR 903.9b broken).
    LeaveToCommandHearsToCommandOnly,
    /// A battlefield-to-command-zone trigger hears any `LeaveOther` move, not only to the command zone (CR 603.6c broken).
    LeaveToCommandHearsAnyLeaveOther,
    /// A to-library trigger hears only leaves-the-battlefield moves, not moves from a graveyard (CR 603.6c broken).
    ToLibraryHearsLeaveOnly,
    /// A to-library trigger hears cards reordered within a library (CR 400.1 broken).
    ToLibraryHearsSameZone,
    /// A token counts as a card in the signature status bits (CR 108.2b, 111.6 broken).
    TokenCountsAsCard,
    /// A copy of a spell or card counts as a card in the signature status bits (CR 108.2b, 707.10a broken).
    CopyCountsAsCard,
    /// No card hears itself become plotted (CR 702.170a broken).
    PlottedNotHeard,
    /// "Enters attacking" hears no creature put into the attack (CR 508.4 broken).
    EnteredAttackerUnheard,
    /// "Enters attacking" hears a declared attacker too (CR 508.3a broken).
    DeclaredAttackerEnters,
    /// "Mills a card" hears any card put into a graveyard (CR 701.17a broken).
    MillHearsAnyCause,
    /// "Mills a card" does not hear a card a replacement sends elsewhere (CR 701.17c broken).
    MillReplacedNotHeard,
    /// Leaving merged/melded permanent observes only its top component for card triggers (CR 731.3, 713.8).
    MergedCardReadsTopOnly,
    /// Leaving merged/melded permanent repeats its top component instead of observing each component (CR 731.3, 713.8).
    MergedCardMultipliesTop,
    /// Card-destination look-back triggers drop LOOK_BACK, missing departures alongside the watcher (CR 603.10a).
    CardDestDropsLookBack,
    /// A spell whose additional cost sacrifices a permanent does not record the paid object (CR 400.7j, 608.2h broken).
    SpellPaidObjectUnrecorded,
    /// `CAST` drops `ANY_TYPE` so mana of any type cannot be spent to cast the spell (CR 609.4b broken).
    CastAnyTypeDropped,
    /// A graveyard-only blitz/warp permission casts for the printed mana cost instead (CR 702.152a, 702.185a broken).
    YardAltCastsPrinted,
    /// A standing exile permission drops its finality counter rider on entry (CR 122.1h, 614.1c broken).
    ExileRuleFinalityDropped,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CastSubjectReadsSource, "cast-subject-reads-source"),
    (M::SecondPlacementDropped, "second-placement-dropped"),
    (
        M::CounterPlacementsTriggerEach,
        "counter-placements-trigger-each",
    ),
    (
        M::CounterPlacementsSumFirstOnly,
        "counter-placements-sum-first-only",
    ),
    (
        M::LifeLossTriggersPerSource,
        "life-loss-triggers-per-source",
    ),
    (
        M::DamageBatchCountsOnePlayer,
        "damage-batch-counts-one-player",
    ),
    (
        M::NoncombatRowHearsCombat,
        "noncombat-damage-row-hears-combat",
    ),
    (M::TappedByItsController, "tapped-by-its-controller"),
    (M::AnotherPlayersTapIsYours, "another-players-tap-is-yours"),
    (
        M::BatchWatchCountsEachObject,
        "batch-watch-counts-each-object",
    ),
    (M::ExileHeardFromAnyZone, "exile-trigger-from-any-zone"),
    (M::ToHandNoLookBack, "to-hand-no-look-back"),
    (M::ToHandHearsLeaveOnly, "to-hand-hears-leave-only"),
    (M::LeaveToCommandNoLookBack, "leave-to-command-no-look-back"),
    (
        M::LeaveToCommandHearsToCommandOnly,
        "leave-to-command-hears-to-command-only",
    ),
    (
        M::LeaveToCommandHearsAnyLeaveOther,
        "leave-to-command-hears-any-leave-other",
    ),
    (M::ToLibraryHearsLeaveOnly, "to-library-hears-leave-only"),
    (M::ToLibraryHearsSameZone, "to-library-hears-same-zone"),
    (M::TokenCountsAsCard, "token-counts-as-card"),
    (M::CopyCountsAsCard, "copy-counts-as-card"),
    (M::PlottedNotHeard, "plotted-not-heard"),
    (M::EnteredAttackerUnheard, "entered-attacker-unheard"),
    (M::DeclaredAttackerEnters, "declared-attacker-enters"),
    (M::MillHearsAnyCause, "mill-hears-any-cause"),
    (M::MillReplacedNotHeard, "mill-replaced-not-heard"),
    (M::MergedCardReadsTopOnly, "merged-card-reads-top-only"),
    (M::MergedCardMultipliesTop, "merged-card-multiplies-top"),
    (M::CardDestDropsLookBack, "card-dest-drops-look-back"),
    (M::SpellPaidObjectUnrecorded, "spell-paid-object-unrecorded"),
    (M::CastAnyTypeDropped, "cast-any-type-dropped"),
    (M::YardAltCastsPrinted, "yard-alt-casts-printed"),
    (M::ExileRuleFinalityDropped, "exile-rule-finality-dropped"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ExileHeardFromAnyZone,
        &["603.1"],
        &["a-real-creature-grows-by-the-number-of-cards-exiled-from-your-graveyard"],
    ),
    (
        M::ToHandNoLookBack,
        &["603.1"],
        &[
            "a-real-card-gains-life-when-returned-to-hand-from-a-graveyard",
            "two-copies-returned-from-a-graveyard-at-once-each-hear-only-themselves",
        ],
    ),
    (
        M::ToHandHearsLeaveOnly,
        &["603.1"],
        &[
            "a-real-card-gains-life-when-returned-to-hand-from-a-graveyard",
            "two-copies-returned-from-a-graveyard-at-once-each-hear-only-themselves",
        ],
    ),
    (
        M::LeaveToCommandNoLookBack,
        &["603.1"],
        &["a-real-commander-moves-counters-on-death-or-command-zone-return"],
    ),
    (
        M::LeaveToCommandHearsToCommandOnly,
        &["603.1"],
        &["a-real-commander-moves-counters-on-death-or-command-zone-return"],
    ),
    (
        M::LeaveToCommandHearsAnyLeaveOther,
        &["603.1"],
        &["a-real-commander-moves-counters-on-death-or-command-zone-return"],
    ),
    (
        M::ToLibraryHearsLeaveOnly,
        &["603.1"],
        &["a-real-spirit-grows-when-cards-are-put-into-a-library"],
    ),
    (
        M::ToLibraryHearsSameZone,
        &["603.1"],
        &["a-real-spirit-grows-when-cards-are-put-into-a-library"],
    ),
    (
        M::TokenCountsAsCard,
        &["603.1"],
        &[
            "a-real-bird-spirit-makes-tokens-when-cards-are-put-into-a-library",
            "a-real-spirit-grows-when-cards-are-put-into-a-library",
            "a-real-card-exile-trigger-ignores-tokens-and-spell-copies",
        ],
    ),
    (
        M::CopyCountsAsCard,
        &["603.1"],
        &[
            "a-real-bird-spirit-makes-tokens-when-cards-are-put-into-a-library",
            "a-real-spirit-grows-when-cards-are-put-into-a-library",
            "a-real-card-exile-trigger-ignores-tokens-and-spell-copies",
        ],
    ),
    (
        M::PlottedNotHeard,
        &["702.170a"],
        &[
            "a-real-card-deals-damage-as-it-is-plotted",
            "a-real-card-pumps-a-creature-as-it-is-plotted",
        ],
    ),
    (
        M::EnteredAttackerUnheard,
        &["508.4"],
        &["a-creature-put-in-attacking-gets-a-defender-d799e58a"],
    ),
    (
        M::DeclaredAttackerEnters,
        &["508.3a"],
        &["a-real-commander-that-hears-attacks-and-entries-hears-a-declared-attacker-once"],
    ),
    (
        M::MillHearsAnyCause,
        &["701.17a"],
        &["a-real-card-put-into-a-graveyard-while-surveilling-is-not-milled"],
    ),
    (
        M::MillReplacedNotHeard,
        &["701.17c"],
        &["a-real-card-that-is-exiled-instead-is-milled-all-the-same"],
    ),
    (
        M::PlottedNotHeard,
        &["702.170d"],
        &["a-real-card-another-spell-plots-hears-it"],
    ),
    (
        M::TappedByItsController,
        &["603.1"],
        &["a-real-enchantment-puts-a-counter-on-an-opponents-creature-its-controller-turns-face-up"],
    ),
    (
        M::CastSubjectReadsSource,
        &["608.2h"],
        &["a-cast-trigger-reads-the-power-of-the-spell"],
    ),
    (
        M::SecondPlacementDropped,
        &["608.2f"],
        &["two-counter-placements-are-one-instruction-reading-power-first"],
    ),
    (
        M::CounterPlacementsTriggerEach,
        &["608.2f"],
        &["two-counter-placements-on-one-object-trigger-a-counters-watcher-once"],
    ),
    (
        M::CounterPlacementsSumFirstOnly,
        &["608.2h"],
        &["a-counters-watcher-reads-the-sum-of-two-placements-on-its-object"],
    ),
    (
        M::LifeLossTriggersPerSource,
        &["119.3"],
        &["simultaneous-combat-damage-is-one-opponent-life-loss-event"],
    ),
    (
        M::DamageBatchCountsOnePlayer,
        &["608.2h"],
        &[
            "a-real-one-or-more-deal-combat-damage-counts-the-players-dealt-damage",
            "a-real-trigger-may-draw-a-card-for-each-opponent-its-zombies-hit",
        ],
    ),
    (
        M::NoncombatRowHearsCombat,
        &["120.2b"],
        &[
            "real-triggers-on-noncombat-damage-do-not-hear-combat-damage",
            "a-real-creature-dealt-noncombat-damage-makes-that-many-tokens",
        ],
    ),
    (
        M::TappedByItsController,
        &["701.26a"],
        &[
            "a-real-enchantments-own-tap-of-an-opponents-creature-is-heard",
            "a-real-trigger-hears-you-tap-an-opponents-untapped-creature-alone",
        ],
    ),
    (
        M::AnotherPlayersTapIsYours,
        &["701.26a"],
        &["a-real-artifact-has-each-player-tap-their-own-and-its-controller-taps-nothing"],
    ),
    (
        M::BatchWatchCountsEachObject,
        &["701.9a", "603.1"],
        &[
            "a-real-trigger-hears-the-first-discard-of-one-or-more-cards-in-a-turn",
            "a-real-trigger-hears-the-first-land-cards-put-into-your-graveyard-in-a-turn",
        ],
    ),
    (
        M::MergedCardReadsTopOnly,
        &["603.1"],
        &[
            "a-real-merged-or-melded-permanent-counts-each-card-to-graveyard",
            "a-real-merged-permanent-hand-and-commander-components",
            "a-real-merged-permanent-triggers-card-exile-and-library-abilities",
            "a-real-merged-or-melded-permanent-hears-each-component-card",
            "a-real-face-down-merged-permanent-hears-each-card-and-commander",
        ],
    ),
    (
        M::MergedCardMultipliesTop,
        &["603.1"],
        &[
            "a-real-merged-or-melded-permanent-counts-each-card-to-graveyard",
            "a-real-merged-permanent-triggers-card-exile-and-library-abilities",
            "a-real-merged-or-melded-permanent-hears-each-component-card",
        ],
    ),
    (
        M::CardDestDropsLookBack,
        &["603.1"],
        &[
            "a-real-card-exile-watcher-looks-back-when-exiled-with-a-merged-permanent",
            "a-real-library-watcher-looks-back-for-public-moves-but-not-hidden-zones",
        ],
    ),
    (
        M::SpellPaidObjectUnrecorded,
        &["608.2h"],
        &[
            "a-real-spell-sacrifices-creature-and-target-discards-sharing-color",
            "a-real-spell-sacrifices-creature-and-destroys-sharing-creature-type",
        ],
    ),
    (
        M::CastAnyTypeDropped,
        &["609.4b"],
        &[
            "a-real-combat-trigger-casts-from-defenders-graveyard-with-any-mana",
            "a-real-saga-exiles-spells-and-casts-one-with-any-mana",
        ],
    ),
    (
        M::YardAltCastsPrinted,
        &["702.185a"],
        &["a-real-creature-casts-from-graveyard-using-warp-and-returns-from-exile"],
    ),
    (
        M::YardAltCastsPrinted,
        &["702.152a"],
        &["a-real-creature-casts-from-graveyard-using-blitz-and-draws-at-end-step"],
    ),
    (
        M::ExileRuleFinalityDropped,
        &["607.2a"],
        &["a-real-druid-exiles-and-casts-own-dinosaur-with-finality-counter"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ExileHeardFromAnyZone, "gx-core::trigger::program"),
    (M::ToHandNoLookBack, "gx-view::trig_index::rebuild"),
    (M::ToHandHearsLeaveOnly, "gx-view::trig_index::classes"),
    (M::LeaveToCommandNoLookBack, "gx-view::trig_index::rebuild"),
    (
        M::LeaveToCommandHearsToCommandOnly,
        "gx-view::trig_index::classes",
    ),
    (
        M::LeaveToCommandHearsAnyLeaveOther,
        "gx-core::trigger::program",
    ),
    (M::ToLibraryHearsLeaveOnly, "gx-view::trig_index::classes"),
    (M::ToLibraryHearsSameZone, "gx-core::trigger::program"),
    (M::TokenCountsAsCard, "gx-view::emblem"),
    (M::CopyCountsAsCard, "gx-view::emblem"),
    (M::PlottedNotHeard, "gx-core::trigger::subject"),
    (M::EnteredAttackerUnheard, "gx-core::trigger::program"),
    (M::MillHearsAnyCause, "gx-core::trigger::program"),
    (M::MillReplacedNotHeard, "gx-view::trig_index::classes"),
    (M::DeclaredAttackerEnters, "gx-core::trigger::program"),
    (M::CastSubjectReadsSource, "gx-core::trigger::observe"),
    (M::SecondPlacementDropped, "gx-core::exec::seat_ops"),
    (M::CounterPlacementsTriggerEach, "gx-core::trigger::observe"),
    (
        M::CounterPlacementsSumFirstOnly,
        "gx-core::trigger::observe",
    ),
    (M::LifeLossTriggersPerSource, "gx-core::trigger::dmgtrig"),
    (M::DamageBatchCountsOnePlayer, "gx-core::trigger::dmgtrig"),
    (M::NoncombatRowHearsCombat, "gx-core::trigger::dmgtrig"),
    (M::TappedByItsController, "gx-core::trigger::program"),
    (M::AnotherPlayersTapIsYours, "gx-core::exec::obj_ops"),
    (M::BatchWatchCountsEachObject, "gx-core::act::tally"),
    (M::MergedCardReadsTopOnly, "gx-core::trigger::observe"),
    (M::MergedCardMultipliesTop, "gx-core::trigger::observe"),
    (M::CardDestDropsLookBack, "gx-view::trig_index"),
    (
        M::SpellPaidObjectUnrecorded,
        "gx-core::control::cast::paid_cost",
    ),
    (M::CastAnyTypeDropped, "gx-core::control::cast::resolving"),
    (
        M::YardAltCastsPrinted,
        "gx-core::control::cast::origin::alt_cast",
    ),
    (
        M::ExileRuleFinalityDropped,
        "gx-core::control::cast::origin::exile_rule",
    ),
];
