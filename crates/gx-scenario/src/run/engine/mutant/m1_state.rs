//! `gx-scenario::run::engine::mutant::m1_state`: the wrong engines of the
//! CHUNK-m1state lane. Seam stub (SEAM-M1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::hooks::Hooks;

group! {
    M1State;
    /// A state trigger pends again while its ability is still on the stack
    /// (wrong, CR 603.8).
    StateRepends,
    /// A payment that moves its own source is made although the source left
    /// the battlefield (wrong, CR 400.7).
    MovesGoneSource,
    /// A payment that puts counters on its own source is offered although the source left the
    /// battlefield (wrong, CR 400.7, 118.3).
    PutsCountersOnGoneSource,
    /// A state trigger over a count of permanents counts its own source:
    /// "when you control no other creatures" never holds while the source is
    /// in play (wrong, CR 603.8, 109.2).
    StateCountKeepsSource,
    /// A state trigger is checked only when a player would get priority, not
    /// after each batch: a state that lasts between two batches of one
    /// resolution is never heard (wrong, CR 603.8).
    StateAtPriorityOnly,
    /// A ward trigger asks nothing once its targeting spell left the stack:
    /// the first of two wards countered it, and the second never asks its
    /// controller to pay (wrong, CR 702.21a, 118.12a).
    WardGoneNoAsk,
    /// The cost a resolving ability asks for leaves out what lies in its
    /// source's place now: a source that left and came back is not "another"
    /// creature (wrong, CR 400.7, 109.2).
    CostAnotherComparesThePlace,
    /// A target of a spell changed by another player is heard as that player's
    /// spell, so their own permanent with ward does not trigger (wrong, CR
    /// 702.21a).
    ChangedTargetHeardByChooser,
    /// A target left as it was while new targets are chosen becomes a target
    /// again, and ward triggers a second time (wrong, CR 702.21a, 115.7d).
    KeptTargetHeardAgain,
    /// Two targets of one spell trade places while new targets are chosen, and
    /// the one whose old place was written first becomes a target again (wrong,
    /// CR 702.21a, 115.7d).
    TradedTargetHeardAgain,
    /// The state of a state trigger is asked again as its ability resolves, like
    /// an intervening "if" (wrong, CR 603.8, 603.4).
    StateAskedAgain,
    /// A count of permanents of the chosen colour is none, not undefined, when no colour was
    /// chosen: "you control no permanents of that colour" holds (wrong, CR 607.5a).
    UndefinedChoiceCounted,
    /// A state of a thousand counters reads their number as one byte, and is never heard (wrong, CR 603.8, 122.1).
    CountersReadAsAByte,
    /// "During your untap step" hears what you untap in any player's untap step (wrong, CR 502.3).
    UntapStepOfAnyPlayer,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::StateRepends, "state-trigger-repends"),
    (M::MovesGoneSource, "pay-moves-gone-source"),
    (M::PutsCountersOnGoneSource, "pay-puts-counters-on-gone-source"),
    (M::StateAtPriorityOnly, "state-trigger-only-at-priority"),
    (M::WardGoneNoAsk, "ward-gone-no-ask"),
    (
        M::CostAnotherComparesThePlace,
        "cost-another-compares-the-place",
    ),
    (
        M::ChangedTargetHeardByChooser,
        "changed-target-heard-by-chooser",
    ),
    (M::KeptTargetHeardAgain, "kept-target-heard-again"),
    (M::UndefinedChoiceCounted, "undefined-choice-counts-none"),
    (M::TradedTargetHeardAgain, "traded-target-heard-again"),
    (M::CountersReadAsAByte, "tested-counters-are-a-byte"),
];

/// The `gx_compile::toggle` name of the wrong compile (`cr_compile`'s
/// `compile_toggle`).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::StateCountKeepsSource => Some("state-count-keeps-source"),
        M::StateAskedAgain => Some("state-asked-again"),
        M::UntapStepOfAnyPlayer => Some("untap-step-of-any-player"),
        M::StateRepends
        | M::MovesGoneSource
        | M::PutsCountersOnGoneSource
        | M::StateAtPriorityOnly
        | M::WardGoneNoAsk
        | M::CostAnotherComparesThePlace
        | M::ChangedTargetHeardByChooser
        | M::KeptTargetHeardAgain
        | M::TradedTargetHeardAgain
        | M::UndefinedChoiceCounted
        | M::CountersReadAsAByte => None,
    }
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PutsCountersOnGoneSource,
        &["118.12"],
        &["a-real-citizen-that-was-destroyed-asks-for-no-counter", "a-real-citizen-returned-to-hand-asks-for-no-counter", "a-real-citizen-that-died-in-response-asks-for-no-counter"],
    ),
    (
        M::StateRepends,
        &["603.8"],
        &[
            "a-state-trigger-on-counters-pends-once-and-exiles-its-source",
            "a-state-trigger-over-a-count-pends-once-and-still-resolves",
        ],
    ),
    (
        M::StateCountKeepsSource,
        &["603.8"],
        &["a-state-trigger-over-a-count-pends-once-and-still-resolves"],
    ),
    (
        M::StateAtPriorityOnly,
        &["603.8"],
        &["a-state-trigger-hears-a-state-that-lasts-only-during-a-resolution"],
    ),
    (
        M::WardGoneNoAsk,
        &["702.21a", "118.12a"],
        &["a-second-ward-trigger-still-asks-after-the-first-countered-the-spell"],
    ),
    (
        M::MovesGoneSource,
        &["400.7"],
        &[
            "a-state-trigger-whose-source-left-in-response-gains-nothing",
            "a-real-payment-cannot-sacrifice-a-source-that-left-and-came-back",
        ],
    ),
    (
        M::CostAnotherComparesThePlace,
        &["400.7"],
        &["a-real-payment-returns-the-source-that-left-and-came-back-as-another-creature"],
    ),
    (
        M::ChangedTargetHeardByChooser,
        &["702.21a"],
        &["a-real-ward-hears-an-opponents-spell-its-controller-aimed-at-it"],
    ),
    (
        M::KeptTargetHeardAgain,
        &["702.21a"],
        &["a-real-ward-does-not-hear-a-target-that-was-left-as-it-was"],
    ),
    (
        M::TradedTargetHeardAgain,
        &["702.21a"],
        &["two-warded-targets-that-trade-places-are-not-heard-again"],
    ),
    (
        M::StateAskedAgain,
        &["603.8"],
        &["a-real-state-trigger-over-a-life-total-does-not-ask-it-again"],
    ),
    (
        M::UndefinedChoiceCounted,
        &["607.5a"],
        &["a-real-permanent-that-chose-no-colour-is-not-sacrificed"],
    ),
    (
        M::CountersReadAsAByte,
        &["603.8"],
        &["a-real-artifact-of-a-thousand-counters-is-sacrificed-and-each-opponent-loses-a-thousand"],
    ),
    (
        M::UntapStepOfAnyPlayer,
        &["502.3"],
        &["a-real-artifact-does-not-count-untaps-in-another-players-untap-step"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::StateRepends, "gx-core::trigger::check_state"),
    (M::StateAtPriorityOnly, "gx-core::act::commit"),
    (M::MovesGoneSource, "gx-core::exec::pay::pay_resolve"),
    (M::PutsCountersOnGoneSource, "gx-core::control::activate::cost_only"),
    (M::StateCountKeepsSource, "gx-compile::layout::statetrig"),
    (M::StateAskedAgain, "gx-compile::layout::statetrig"),
    (M::UndefinedChoiceCounted, "gx-core::trigger::cond::tested"),
    (M::CountersReadAsAByte, "gx-core::trigger::cond::tested"),
    (M::UntapStepOfAnyPlayer, "gx-front::lower::flow"),
    (M::WardGoneNoAsk, "gx-core::exec::pay::pay_step"),
    (
        M::CostAnotherComparesThePlace,
        "gx-core::control::activate::cost_only",
    ),
    (
        M::ChangedTargetHeardByChooser,
        "gx-core::control::cast::resolving",
    ),
    (M::KeptTargetHeardAgain, "gx-core::control::cast::resolving"),
    (
        M::TradedTargetHeardAgain,
        "gx-core::control::cast::resolving",
    ),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
