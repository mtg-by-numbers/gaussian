//! `gx-scenario::run::engine::mutant::eng_control`: engine points for the
//! control follow (CR 800.4c), for suspend (CR 116.2f, 702.62a, 702.62b,
//! 702.62d), for foretell (CR 116.2h, 702.143a, 702.143b) and for plot (CR
//! 116.2k, 702.170a, 702.170b, 702.170d). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngControl;
    /// A control effect that ends after the default controller left hands the
    /// object back to the departed seat instead of exiling it (CR 800.4c).
    ControlRevertsToDeparted,
    /// Suspend's special action exiles the card with no time counter (CR
    /// 702.62a).
    SuspendNoCounters,
    /// Suspend's special action is listed whatever the card's timing (CR
    /// 702.62a: only when its owner could begin to cast it).
    SuspendAnyTime,
    /// Suspend's upkeep trigger never triggers (CR 702.62a).
    SuspendUpkeepIgnored,
    /// The upkeep trigger triggers for a card with suspend and no time
    /// counter, which is not suspended (CR 702.62b).
    SuspendTicksWithoutCounters,
    /// Removing the last time counter triggers nothing (CR 702.62a).
    SuspendLastCounterIgnored,
    /// A creature spell cast by its suspend trigger gets no haste (CR
    /// 702.62a).
    SuspendHasteIgnored,
    /// The suspend trigger's cast pays the card's mana cost (CR 702.62a,
    /// 702.62d: "without paying its mana cost").
    SuspendCastPaysManaCost,
    /// Foretell's special action exiles the card face up (CR 702.143a).
    ForetoldFaceUp,
    /// Foretell's special action is listed on another seat's turn too (CR
    /// 702.143a: "during their turn").
    ForetellAnyTurn,
    /// A foretold card is offered in the turn it was foretold in (CR
    /// 702.143a: "on a later turn").
    ForetoldCastSameTurn,
    /// A foretold card's cast pays its mana cost (CR 702.143a: "for its
    /// foretell cost rather than its mana cost").
    ForetoldPaysManaCost,
    /// Suspend's haste survives the permanent changing controller (CR 702.62a).
    SuspendHasteKept,
    /// Suspend's haste is as new as the permanent, not as the cast that gave it (CR 613.7b).
    SuspendHasteStampedLate,
    /// Suspend's haste ends as the permanent phases out, though nobody lost control (CR 702.26d).
    PhasingEndsSuspendHaste,
    /// A card an effect gave suspend in exile does not have it (CR 702.62a).
    GivenSuspendUnread,
    /// At the last time counter a land face is not offered (wrong, CR 702.62a, 305.2).
    SuspendNeverPlaysLand,
    /// A card an effect plots is its controller's to cast, not its owner's (CR 702.170d).
    PlottedForAnother,
    /// Plot's special action leaves the card in its owner's hand (CR 116.2k,
    /// 702.170a: "exile this card from your hand").
    PlotNotExiled,
    /// Plot's special action pays nothing (CR 702.170a: "and pay [cost]").
    PlotCostUnpaid,
    /// Plot's special action is listed outside its owner's main phase or
    /// with a spell on the stack (CR 702.170a, 116.2k).
    PlotAnyTime,
    /// A plotted card is offered in the turn it was plotted in (CR 702.170d:
    /// "during any turn after the turn in which it became plotted").
    PlottedCastSameTurn,
    /// A plotted card's cast pays its mana cost (CR 702.170d: "without paying
    /// its mana cost").
    PlottedPaysManaCost,
    /// An airbent card's cast pays its mana cost (CR 701.65a: "by paying {2}
    /// rather than paying its mana cost").
    AirbentPaysManaCost,
    /// An airbent card exiled in a batch of several gets no permission
    /// (CR 701.65a: every card exiled this way may be cast for {2}).
    AirbendBatchNoPermit,
    AirbendSparesSpells,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::ControlRevertsToDeparted,
        "control-reverts-to-departed-seat",
    ),
    (M::SuspendNoCounters, "suspend-no-counters"),
    (M::SuspendAnyTime, "suspend-any-time"),
    (M::SuspendUpkeepIgnored, "suspend-upkeep-ignored"),
    (
        M::SuspendTicksWithoutCounters,
        "suspend-ticks-without-counters",
    ),
    (M::SuspendLastCounterIgnored, "suspend-last-counter-ignored"),
    (M::SuspendHasteIgnored, "suspend-haste-ignored"),
    (M::SuspendCastPaysManaCost, "suspend-cast-pays-mana-cost"),
    (M::ForetoldFaceUp, "foretold-face-up"),
    (M::ForetellAnyTurn, "foretell-any-turn"),
    (M::ForetoldCastSameTurn, "foretold-cast-same-turn"),
    (M::ForetoldPaysManaCost, "foretold-pays-mana-cost"),
    (M::SuspendHasteKept, "suspend-haste-kept"),
    (M::SuspendHasteStampedLate, "suspend-haste-stamped-late"),
    (M::PhasingEndsSuspendHaste, "phasing-ends-suspend-haste"),
    (M::GivenSuspendUnread, "given-suspend-unread"),
    (M::SuspendNeverPlaysLand, "suspend-never-plays-land"),
    (M::PlottedForAnother, "plotted-for-another"),
    (M::PlotNotExiled, "plot-not-exiled"),
    (M::PlotCostUnpaid, "plot-cost-unpaid"),
    (M::PlotAnyTime, "plot-any-time"),
    (M::PlottedCastSameTurn, "plotted-cast-same-turn"),
    (M::PlottedPaysManaCost, "plotted-pays-mana-cost"),
    (M::AirbentPaysManaCost, "airbent-pays-mana-cost"),
    (M::AirbendBatchNoPermit, "airbend-batch-no-permit"),
    (M::AirbendSparesSpells, "airbend-spares-spells"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// The scenario that casts a suspended creature (CR 702.62a).
const CAST: &str = "a-real-suspended-creature-is-cast-with-haste";

/// The scenario whose suspended card is not cast (CR 702.62a, 702.62b).
const DECLINED: &str = "a-real-suspended-card-not-cast-stays-in-exile";

/// The scenario that casts a foretold card on a later turn (CR 702.143a).
const FORETOLD: &str = "a-real-foretold-card-is-cast-on-a-later-turn-for-its-foretell-cost";

/// The scenario that plots a card (CR 116.2k, 702.170a, 702.170b).
const PLOT: &str = "a-real-plot-card-is-exiled-face-up-for-its-plot-cost";

/// The scenario that casts a plotted card on a later turn (CR 702.170d).
const PLOTTED: &str = "a-real-plotted-card-is-cast-free-on-a-later-turn";

/// The scenario that waits for plot's timing (CR 702.170a, 116.2k).
const PLOT_WAITS: &str = "a-real-plot-card-waits-for-its-owners-main-phase-and-an-empty-stack";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ForetoldFaceUp,
        &["702.143b"],
        &["a-real-foretell-card-is-exiled-face-down-for-two"],
    ),
    (
        M::ForetoldFaceUp,
        &["116.2h"],
        &["a-real-foretell-card-is-exiled-face-down-for-two"],
    ),
    (
        M::ControlRevertsToDeparted,
        &["800.4c"],
        &["a-control-effect-ending-after-its-default-controller-left-exiles-it"],
    ),
    (
        M::SuspendNoCounters,
        &["702.62", "702.62a", "702.62b", "116.2f"],
        &["a-real-suspend-card-is-exiled-with-its-time-counters"],
    ),
    (
        M::SuspendAnyTime,
        &["702.62a", "116.2f"],
        &["a-real-suspend-card-waits-for-its-owners-main-phase"],
    ),
    (
        M::SuspendAnyTime,
        &["116.2f"],
        &["a-real-suspend-card-waits-for-its-owners-main-phase"],
    ),
    (
        M::SuspendUpkeepIgnored,
        &["702.62", "702.62a"],
        &[CAST, DECLINED],
    ),
    (
        M::GivenSuspendUnread,
        &["702.62a"],
        &["a-real-creature-that-suspends-itself-is-cast-again-with-haste"],
    ),
    (
        M::SuspendNeverPlaysLand,
        &["702.62a"],
        &["a-real-card-given-suspend-is-played-as-the-land-its-back-is"],
    ),
    (
        M::PlottedForAnother,
        &["702.170d"],
        &["a-real-spell-exiled-by-another-player-becomes-plotted"],
    ),
    (M::SuspendTicksWithoutCounters, &["702.62b"], &[DECLINED]),
    (M::SuspendLastCounterIgnored, &["702.62a"], &[CAST, DECLINED]),
    (M::SuspendHasteIgnored, &["702.62a"], &[CAST]),
    (M::SuspendCastPaysManaCost, &["702.62d"], &[CAST]),
    (
        M::ForetoldFaceUp,
        &["702.143a", "702.143b", "116.2h"],
        &["a-real-foretell-card-is-exiled-face-down-for-two"],
    ),
    (
        M::ForetellAnyTurn,
        &["702.143a"],
        &["a-real-foretell-card-is-not-foretold-on-another-seats-turn"],
    ),
    (M::ForetoldCastSameTurn, &["702.143a"], &[FORETOLD]),
    (M::ForetoldPaysManaCost, &["702.143a"], &[FORETOLD]),
    (
        M::SuspendHasteKept,
        &["702.62a"],
        &[
            "a-suspended-creature-loses-haste-when-another-player-takes-it",
            "a-suspended-creature-that-comes-back-to-its-player-has-lost-its-haste",
        ],
    ),
    (
        M::SuspendHasteStampedLate,
        &["702.62a"],
        &["a-loss-of-all-abilities-after-the-cast-takes-the-haste-of-suspend"],
    ),
    (
        M::PhasingEndsSuspendHaste,
        &["702.26d"],
        &["a-suspended-creature-that-phases-out-and-in-keeps-its-haste"],
    ),
    (
        M::PlotNotExiled,
        &["702.170", "702.170a", "702.170b", "116.2k"],
        &[PLOT],
    ),
    (
        M::PlotNotExiled,
        &["702.170b"],
        &[PLOT],
    ),
    (M::PlotCostUnpaid, &["702.170a"], &[PLOT]),
    (M::PlotAnyTime, &["702.170a", "116.2k"], &[PLOT_WAITS]),
    (M::PlotAnyTime, &["116.2k"], &[PLOT_WAITS]),
    (M::PlottedCastSameTurn, &["702.170d"], &[PLOTTED]),
    (M::PlottedPaysManaCost, &["702.170d"], &[PLOTTED]),
    (
        M::AirbentPaysManaCost,
        &["701.65a"],
        &["a-real-airbend-exiles-a-creature-its-owner-casts-for-two"],
    ),
    (
        M::AirbendBatchNoPermit,
        &["701.65a"],
        &[
            "a-real-airbend-up-to-two-targets-are-both-castable-for-two",
            "a-real-airbend-any-number-of-targets-each-castable-for-two",
        ],
    ),
    (
        M::AirbendSparesSpells,
        &["701.65a"],
        &["a-real-airbent-spell-leaves-the-stack-and-its-owner-may-cast-it"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::ControlRevertsToDeparted,
        "gx-core::control::follow::sync_at",
    ),
    (M::SuspendNoCounters, "gx-core::control::special::suspend"),
    (M::SuspendAnyTime, "gx-core::control::cast::suspend"),
    (M::SuspendUpkeepIgnored, "gx-core::trigger::suspend"),
    (M::SuspendTicksWithoutCounters, "gx-core::trigger::suspend"),
    (M::SuspendLastCounterIgnored, "gx-core::trigger::suspend"),
    (M::SuspendHasteIgnored, "gx-core::control::cast::suspend"),
    (M::SuspendCastPaysManaCost, "gx-core::trigger::suspend"),
    (M::ForetoldFaceUp, "gx-core::exec::foretell"),
    (M::ForetellAnyTurn, "gx-core::control::special::foretell"),
    (
        M::ForetoldCastSameTurn,
        "gx-core::control::cast::origin::foretell",
    ),
    (
        M::ForetoldPaysManaCost,
        "gx-core::control::cast::origin::foretell",
    ),
    (M::SuspendHasteKept, "gx-core::control::cast::suspend"),
    (M::SuspendHasteStampedLate, "gx-core::control::cast::suspend"),
    (M::PhasingEndsSuspendHaste, "gx-core::control::step::ends"),
    (M::GivenSuspendUnread, "gx-core::trigger::suspend"),
    (M::SuspendNeverPlaysLand, "gx-core::trigger::suspend"),
    (M::PlottedForAnother, "gx-core::exec::may_cast"),
    (M::PlotNotExiled, "gx-core::exec::foretell"),
    (M::PlotCostUnpaid, "gx-core::control::special::plot"),
    (M::PlotAnyTime, "gx-core::control::special::plot"),
    (M::PlottedCastSameTurn, "gx-core::control::cast::origin::plot"),
    (M::PlottedPaysManaCost, "gx-core::control::cast::origin::plot"),
    (M::AirbentPaysManaCost, "gx-core::control::cast::origin::exile_permit"),
    (M::AirbendBatchNoPermit, "gx-core::exec::airbend"),
    (M::AirbendSparesSpells, "gx-core::exec::airbend"),
];
