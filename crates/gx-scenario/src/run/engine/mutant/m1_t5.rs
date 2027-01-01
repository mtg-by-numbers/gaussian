//! `gx-scenario::run::engine::mutant::m1_t5`: the wrong engines of the
//! M1T-5 lane. Seam stub (SEAM-M1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.
//!
//! Its wrong engine is an engine point: a one-line wrong branch in `gx-core`
//! behind `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md, "Engine
//! points"). Debug builds only.

use super::hooks::Hooks;

group! {
    M1T5;
    /// `TARGET_SHARE` of target `i` reads the share of target `i ^ 1`: the
    /// divided damage lands swapped between the targets (CR 601.2d). Engine
    /// point `divided-shares-swapped` in `gx-core::exec::choice`.
    DividedSharesSwapped,
    /// "X damage divided as you choose among any number of targets" divides at most 8, the places
    /// of a target word, whatever X is (wrong, CR 601.2d). Engine point
    /// `divided-amount-held-to-eight` in `gx-core::control::cast::run` (`allowed`).
    DividedAmountHeldToEight,
    /// A target of another word of the spell takes a share of the divided amount (wrong, CR
    /// 601.2d). Engine point `other-word-takes-a-share` in `gx-core::control::cast::modes`.
    OtherWordTakesAShare,
    /// An activated ability that divides an amount never writes the shares it
    /// is answered, so each target is dealt 0 (CR 601.2d, 602.2b). Engine point `activate-share-dropped` in
    /// `gx-core::control::activate::divide`.
    ActivateShareDropped,
    /// An activated ability's share may be 0, though each target takes at
    /// least 1 (CR 601.2d). Engine point `activate-share-may-be-zero` in
    /// `gx-core::control::activate::divide`.
    ActivateShareMayBeZero,
    /// A triggered ability that divides an amount never writes the shares it
    /// is answered, so each target is dealt 0 (CR 601.2d, 603.3d). Engine
    /// point `trigger-share-dropped` in `gx-core::control::trigger::divide`.
    TriggerShareDropped,
    /// A triggered ability's share may be 0, though each target takes at
    /// least 1 (CR 601.2d, 603.3d). Engine point `trigger-share-may-be-zero`
    /// in `gx-core::control::trigger::divide`.
    TriggerShareMayBeZero,
    /// Divided counters put a fixed 1 counter on each chosen target instead of
    /// its announced share (CR 601.2d, 122.1). Compile toggle
    /// `divided-counters-fixed-one` in `gx-compile::routine::divided`.
    DividedCountersFixedOne,
    /// Trailing effects after a divided batch are dropped (CR 608.2c). Compile
    /// toggle `divided-trailing-dropped` in `gx-compile::routine::divided`.
    DividedTrailingDropped,
    /// Each share of a divided amount is an event of its own (wrong, CR 608.2f). Compile toggle
    /// `divided-shares-apart` in `gx-compile::routine::divided`.
    DividedSharesApart,
    /// Players who make tokens, put counters or are dealt damage at the same time do so in an
    /// event each (wrong, CR 101.4). Compile toggle `each-player-acts-in-turn` in `gx-compile::routine::players`.
    EachPlayerActsInTurn,
    /// "Each player sacrifices all the others" takes what other players control too (wrong, CR
    /// 701.21a). Lowering toggle `each-player-sacrifices-others-too` in `gx-front::lower::sacrifice`.
    EachPlayerSacrificesOthersToo,
    /// Each player's creatures are compared with the last object picked, whoever controls it, not
    /// with the one picked for that player (wrong, CR 608.2c). Compile toggle `pick-of-any-seat` in
    /// `gx-compile::routine::sacrifice`.
    PickOfAnySeat,
    /// Each of several coin flips has its effect before the next coin is flipped (wrong, CR 705.2, 608.2c).
    /// Lowering toggle `each-flip-acts-before-the-next` in `gx-front::lower::players`.
    EachFlipActsBeforeTheNext,
    /// A madness cast's alternative-cost designation is left until commit instead of announce,
    /// so target count and division at 601.2c/601.2d read `AltCostPaid(Madness)` as false (wrong,
    /// CR 601.2b, 702.35a). Engine point `madness-alt-cost-late` in `gx-core::control::cast::origin::alt_ask`.
    MadnessAltCostLate,
    /// "Starting with the next opponent in turn order" starts with the ability's controller instead
    /// (wrong, CR 101.4). Lowering toggle `starting-seat-is-controller` in `gx-front::lower::players`.
    StartingSeatIsController,
}

/// The `gx-compile::toggle` name each wrong-compile variant turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::DividedCountersFixedOne => Some("divided-counters-fixed-one"),
        M::DividedTrailingDropped => Some("divided-trailing-dropped"),
        M::DividedSharesApart => Some("divided-shares-apart"),
        M::EachPlayerActsInTurn => Some("each-player-acts-in-turn"),
        M::EachFlipActsBeforeTheNext => Some("each-flip-acts-before-the-next"),
        M::EachPlayerSacrificesOthersToo => Some("each-player-sacrifices-others-too"),
        M::PickOfAnySeat => Some("pick-of-any-seat"),
        M::StartingSeatIsController => Some("starting-seat-is-controller"),
        _ => None,
    }
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DividedSharesSwapped, "divided-shares-swapped"),
    (M::DividedAmountHeldToEight, "divided-amount-held-to-eight"),
    (M::OtherWordTakesAShare, "other-word-takes-a-share"),
    (M::ActivateShareDropped, "activate-share-dropped"),
    (M::ActivateShareMayBeZero, "activate-share-may-be-zero"),
    (M::TriggerShareDropped, "trigger-share-dropped"),
    (M::TriggerShareMayBeZero, "trigger-share-may-be-zero"),
    (M::MadnessAltCostLate, "madness-alt-cost-late"),
];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EachPlayerSacrificesOthersToo,
        &["101.4"],
        &["a-second-copy-picks-again-among-what-the-first-left"],
    ),
    (
        M::PickOfAnySeat,
        &["101.4"],
        &[
            "a-caster-picks-for-every-seat-and-each-keeps-what-shares-a-type-with-that-seats-own",
            "a-second-copy-picks-again-among-what-the-first-left",
        ],
    ),
    (
        M::EachFlipActsBeforeTheNext,
        &["705.2"],
        &["a-real-entry-flips-a-coin-for-each-opponent-before-any-flip-has-its-effect"],
    ),
    (
        M::StartingSeatIsController,
        &["101.4"],
        &["a-real-sorcery-reveals-ten-and-opponents-pick-in-turn-order"],
    ),
    (
        M::DividedSharesSwapped,
        &["601.2d", "602.2b", "603.3d"],
        &[
            "a-triggered-divided-damage-gives-each-chosen-target-its-share",
            "a-triggered-divided-damage-keeps-the-other-shares-when-a-target-is-gone",
            "an-activated-divided-damage-gives-each-chosen-target-its-share",
            "an-activated-divided-damage-keeps-the-other-shares-when-a-target-is-gone",
            "a-real-divided-damage-gives-each-target-its-share",
            "a-real-divided-counters-spell-gives-each-target-its-share",
            "an-activated-divided-counters-gives-each-target-its-share",
            "a-triggered-divided-counters-keeps-the-other-share-when-a-target-is-gone",
        ],
    ),
    (
        M::DividedAmountHeldToEight,
        &["601.2d", "702.33d", "702.35b"],
        &[
            "a-real-x-of-twelve-is-divided-between-two-attackers",
            "a-real-kicked-divided-damage-splits-ten-and-loses-illegal-share",
            "a-real-madness-divided-damage-splits-x-and-loses-illegal-share",
        ],
    ),
    (
        M::MadnessAltCostLate,
        &["702.35b"],
        &["a-real-madness-divided-damage-splits-x-and-loses-illegal-share"],
    ),
    (
        M::OtherWordTakesAShare,
        &["601.2d", "700.2c"],
        &[
            "a-real-divided-damage-gives-no-share-to-the-target-opponent",
            "a-real-modal-divided-counters-loses-illegal-share",
        ],
    ),
    (
        M::ActivateShareDropped,
        &["602.2b"],
        &["an-activated-divided-damage-with-one-target-gives-it-the-whole-amount"],
    ),
    (
        M::ActivateShareMayBeZero,
        &["602.2b"],
        &[
            "an-activated-divided-damage-gives-each-target-at-least-one",
            "an-activated-divided-counters-gives-each-target-its-share",
        ],
    ),
    (
        M::TriggerShareDropped,
        &["603.3d"],
        &["a-triggered-divided-damage-with-one-target-gives-it-the-whole-amount"],
    ),
    (
        M::TriggerShareMayBeZero,
        &["603.3d"],
        &[
            "a-triggered-divided-damage-gives-each-target-at-least-one",
            "a-triggered-divided-counters-keeps-the-other-share-when-a-target-is-gone",
        ],
    ),
    (
        M::DividedCountersFixedOne,
        &["601.2d", "602.2b", "603.3d", "700.2c"],
        &[
            "a-real-divided-counters-spell-gives-each-target-its-share",
            "an-activated-divided-counters-gives-each-target-its-share",
            "a-triggered-divided-counters-keeps-the-other-share-when-a-target-is-gone",
            "a-triggered-divided-counters-runs-its-trailing-life-gain-after-counters",
            "a-real-modal-divided-counters-loses-illegal-share",
        ],
    ),
    (
        M::DividedTrailingDropped,
        &["603.3d"],
        &["a-triggered-divided-counters-runs-its-trailing-life-gain-after-counters"],
    ),
    (
        M::DividedSharesApart,
        &["601.2d", "603.3d"],
        &[
            "a-real-distribution-after-a-tested-graveyard-is-one-event",
            "a-real-divided-damage-to-creatures-is-one-event",
            "a-real-optional-distribution-of-counters-is-one-event",
            "a-real-divided-damage-after-an-optional-sacrifice-is-one-event",
            "a-real-divided-damage-loses-the-share-of-a-target-that-left",
            "a-real-prevented-share-of-divided-damage-leaves-the-others",
            "a-real-divided-damage-to-a-planeswalker-and-a-creature-is-one-event",
        ],
    ),
    (
        M::EachPlayerActsInTurn,
        &["101.4"],
        &[
            "a-real-token-made-by-each-player-enters-in-one-event",
            "a-real-creature-that-exiled-a-card-of-two-players-gives-both-their-token-in-one-event",
            "a-real-destroyed-creature-leaves-its-controller-a-token-in-one-event",
            "a-real-exile-of-any-number-of-creatures-makes-the-tokens-in-one-event",
            "a-real-exile-of-x-creatures-makes-the-tokens-in-one-event",
            "a-real-damage-to-each-player-by-their-own-lands-is-one-event",
            "a-real-damage-of-half-the-life-to-each-player-is-doubled-and-prevented-for-one-each",
            "a-real-damage-by-the-islands-of-each-opponent-spares-one-with-none",
            "a-real-damage-to-each-opponent-by-a-source-with-lifelink-gains-life-once",
            "each-players-sacrifices-are-one-event-that-a-watcher-among-them-sees-whole",
        ],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DividedSharesSwapped, "gx-core::exec::choice"),
    (M::DividedAmountHeldToEight, "gx-core::control::cast::run"),
    (M::OtherWordTakesAShare, "gx-core::control::cast::modes"),
    (
        M::ActivateShareDropped,
        "gx-core::control::activate::divide",
    ),
    (
        M::ActivateShareMayBeZero,
        "gx-core::control::activate::divide",
    ),
    (M::TriggerShareDropped, "gx-core::control::trigger::divide"),
    (M::TriggerShareMayBeZero, "gx-core::control::trigger::divide"),
    (M::DividedCountersFixedOne, "gx-compile::routine::divided"),
    (M::DividedTrailingDropped, "gx-compile::routine::divided"),
    (M::DividedSharesApart, "gx-compile::routine::divided"),
    (M::EachPlayerActsInTurn, "gx-compile::routine::players"),
    (M::EachFlipActsBeforeTheNext, "gx-front::lower::players"),
    (M::StartingSeatIsController, "gx-front::lower::players"),
    (M::EachPlayerSacrificesOthersToo, "gx-front::lower::sacrifice"),
    (M::PickOfAnySeat, "gx-compile::routine::sacrifice"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
