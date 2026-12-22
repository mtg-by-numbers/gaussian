//! `gx-scenario::run::engine::mutant::eng_loses`: the engine points for the
//! "a player loses the game" and "a permanent phases out" triggers (CR 603.9,
//! 603.10b, 603.10f). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngLoses;
    /// A player who loses the game (not one who concedes) triggers no
    /// "whenever a player loses the game" row (CR 603.9).
    LossDoesNotTrigger,
    /// A "when you lose the game" row hears every seat's departure, its seat
    /// relation untested (CR 603.9).
    LeftSeatRelationIgnored,
    /// A "player loses the game" row hears nothing for a source owned by the
    /// leaving seat, as if its objects were gone before the loss (CR 603.10f).
    LosesIgnoresLeavingObjects,
    /// A "phases out" row matches the state after the phasing, not before, so
    /// the permanent that phased out hears nothing (CR 603.10b).
    PhasesOutNoLookBack,
    /// A "phases out" row hears a permanent phasing in, not out (CR 603.10b).
    PhasesOutHearsPhaseIn,
    /// A "phases in" row looks back in time (before the permanent exists
    /// again), so its own trigger never fires (CR 603.10, 702.26c).
    PhasesInLooksBack,
    /// A "phases in" row hears a permanent phasing out, not in (CR 702.26a,
    /// 702.26c).
    PhasesInHearsPhaseOut,
    /// A "damage is prevented" row hears every damage dealt, so unprevented
    /// damage triggers it (CR 615.13).
    PreventedHearsDamage,
    /// A "damage is prevented" row triggers once for each source one prevention
    /// effect stops at once, not once (CR 615.13).
    PreventedTriggersPerSource,
    /// A "damage is prevented" row hears the use of every shield, one that
    /// regenerates or redirects too (CR 615.13, 614.9, 701.19a).
    PreventedHearsEveryShield,
    /// Control-loss trigger reads new controller instead of prior (CR 603.10d).
    ControlChangeReadsNewController,
    /// A "when you lose control of" row hears a change of controller only, never the
    /// object leaving the battlefield, where it has no controller (CR 109.4, 603.10d).
    ControlLossHearsOnlyChanges,
    /// Rebound gives its delayed trigger to active seat, not controller (CR 603.7f).
    ReboundDelayedControllerActive,
    /// Dash/blitz/warp gives its delayed trigger to active seat, not controller (CR 603.7g).
    RiderDelayedControllerActive,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LossDoesNotTrigger, "loss-does-not-trigger"),
    (M::LeftSeatRelationIgnored, "left-seat-relation-ignored"),
    (M::LosesIgnoresLeavingObjects, "loses-ignores-leaving-objects"),
    (M::PhasesOutNoLookBack, "phases-out-no-look-back"),
    (M::PhasesOutHearsPhaseIn, "phases-out-hears-phase-in"),
    (M::PhasesInLooksBack, "phases-in-looks-back"),
    (M::PhasesInHearsPhaseOut, "phases-in-hears-phase-out"),
    (M::PreventedHearsDamage, "prevented-hears-damage"),
    (
        M::PreventedTriggersPerSource,
        "prevented-triggers-per-source",
    ),
    (M::PreventedHearsEveryShield, "prevented-hears-every-shield"),
    (
        M::ControlChangeReadsNewController,
        "control-change-reads-new-controller",
    ),
    (
        M::ControlLossHearsOnlyChanges,
        "control-loss-hears-only-changes",
    ),
    (
        M::ReboundDelayedControllerActive,
        "rebound-delayed-controller-active",
    ),
    (
        M::RiderDelayedControllerActive,
        "rider-delayed-controller-active",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LossDoesNotTrigger,
        &["603.9"],
        &[
            "a-player-losing-on-life-triggers-a-loses-the-game-watcher",
            "two-players-losing-at-once-trigger-a-watcher-twice",
            "a-real-loses-the-game-watcher-triggers-when-a-player-loses",
        ],
    ),
    (
        M::LeftSeatRelationIgnored,
        &["603.9"],
        &["a-watcher-hears-only-the-seats-its-words-name"],
    ),
    (
        M::LosesIgnoresLeavingObjects,
        &["603.10f"],
        &[
            "a-loses-the-game-trigger-looks-back-at-a-permanent-that-leaves-with-the-player",
            "a-real-loses-the-game-watcher-looks-back-at-the-leaving-players-permanent",
        ],
    ),
    (
        M::PhasesOutNoLookBack,
        &["603.10b"],
        &[
            "a-permanent-phasing-out-triggers-its-own-phases-out-watcher",
            "a-real-cards-phase-out-trigger-fires-and-looks-back",
        ],
    ),
    (
        M::PhasesOutHearsPhaseIn,
        &["603.10b"],
        &[
            "a-phases-out-watcher-hears-another-permanent-but-not-its-return",
            "a-real-cards-phase-out-trigger-fires-and-looks-back",
        ],
    ),
    (
        M::PhasesInLooksBack,
        &["702.26c"],
        &["a-real-cards-phase-out-trigger-fires-and-looks-back"],
    ),
    (
        M::PhasesInHearsPhaseOut,
        &["702.26a", "702.26c"],
        &["a-real-cards-phase-out-trigger-fires-and-looks-back"],
    ),
    (
        M::PreventedHearsDamage,
        &["615.13"],
        &["a-shield-preventing-two-sources-damage-triggers-a-watcher-twice"],
    ),
    (
        M::PreventedTriggersPerSource,
        &["615.13"],
        &[
            "one-prevention-of-simultaneous-damage-triggers-once",
            "a-shield-used-up-by-simultaneous-damage-triggers-a-watcher-once",
        ],
    ),
    (
        M::PreventedHearsEveryShield,
        &["615.13"],
        &[
            "regeneration-is-no-prevention-for-a-prevented-damage-watcher",
            "redirected-damage-is-not-prevented-for-a-watcher",
        ],
    ),
    (
        M::ControlChangeReadsNewController,
        &["603.10d"],
        &["a-real-control-change-trigger-looks-back-to-the-prior-controller"],
    ),
    (
        M::ControlLossHearsOnlyChanges,
        &["603.10d"],
        &[
            "a-real-borrowed-creature-that-dies-sets-off-the-loss-of-control",
            "a-real-loss-of-control-triggers-once-for-each-way-a-borrowed-artifact-leaves",
        ],
    ),
    (
        M::ReboundDelayedControllerActive,
        &["603.7f"],
        &["a-real-rebound-instant-gives-its-delayed-trigger-to-its-controller"],
    ),
    (
        M::RiderDelayedControllerActive,
        &["603.7g"],
        &["a-real-blitz-cast-on-another-turn-gives-its-delayed-trigger-to-its-controller"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LossDoesNotTrigger, "gx-core::trigger::program"),
    (M::LeftSeatRelationIgnored, "gx-core::trigger::program"),
    (M::LosesIgnoresLeavingObjects, "gx-core::trigger::program"),
    (M::PhasesOutNoLookBack, "gx-view::trig_index"),
    (M::PhasesOutHearsPhaseIn, "gx-view::trig_index"),
    (M::PhasesInLooksBack, "gx-view::trig_index"),
    (M::PhasesInHearsPhaseOut, "gx-view::trig_index"),
    (M::PreventedHearsDamage, "gx-view::trig_index"),
    (M::PreventedTriggersPerSource, "gx-core::trigger::dmgtrig"),
    (M::PreventedHearsEveryShield, "gx-core::trigger::dmgtrig"),
    (M::ControlChangeReadsNewController, "gx-core::trigger"),
    (M::ControlLossHearsOnlyChanges, "gx-view::trig_index::rebuild"),
    (
        M::ReboundDelayedControllerActive,
        "gx-core::trigger::rebound",
    ),
    (
        M::RiderDelayedControllerActive,
        "gx-core::control::cast::origin::rider",
    ),
];
