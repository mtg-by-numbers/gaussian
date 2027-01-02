// group: SourcePickFired + HOMES + SCOPED + POINTS
//! Engine points: a token that was gone before the delayed trigger that names it fired, once that trigger
//! is on the stack (`gx-core::trigger::held`; CR 609.7a, 603.7c).

group! {
    SourcePickFired;
    /// A token that was gone before its delayed trigger fired is no choice of a source of damage while
    /// the trigger is on the stack (wrong, CR 609.7a).
    SourcePickForgetsATokenOnceItsTriggerFires,
    /// A non-token card that was gone before its delayed trigger fired is no choice of a source of damage
    /// while the trigger is on the stack (wrong, CR 609.7a).
    SourcePickForgetsACardOnceItsTriggerFires,
    /// The ability is still about that token: it counts it (wrong, CR 603.7c, 400.7).
    FiredTriggerCountsAGoneToken,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::SourcePickForgetsATokenOnceItsTriggerFires,
        "source-pick-forgets-a-token-once-its-trigger-fires",
    ),
    (
        M::SourcePickForgetsACardOnceItsTriggerFires,
        "source-pick-forgets-a-card-once-its-trigger-fires",
    ),
    (
        M::FiredTriggerCountsAGoneToken,
        "fired-trigger-counts-a-gone-token",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SourcePickForgetsATokenOnceItsTriggerFires,
        &["609.7a"],
        &[
            "a-real-source-pick-offers-a-token-that-is-gone-once-the-trigger-that-names-it-is-on-the-stack",
        ],
    ),
    (
        M::SourcePickForgetsACardOnceItsTriggerFires,
        &["609.7a"],
        &["a-real-source-pick-offers-a-dead-card-a-delayed-trigger-on-the-stack-names"],
    ),
    (
        M::FiredTriggerCountsAGoneToken,
        &["603.7c"],
        &["a-delayed-trigger-counts-no-token-that-was-gone-before-it-fired"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::SourcePickForgetsATokenOnceItsTriggerFires,
        "gx-core::trigger::held",
    ),
    (
        M::SourcePickForgetsACardOnceItsTriggerFires,
        "gx-core::trigger::held",
    ),
    (M::FiredTriggerCountsAGoneToken, "gx-core::trigger::held"),
];
