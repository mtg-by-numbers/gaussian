// group: PaidObject + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::paid_object`: the wrong compiles of a step that reads the
//! object a payment took as something resolved (CR 118.12, 608.2h); debug builds only.

group! {
    PaidObject;
    /// The permanent given up is read after it has left (wrong, CR 608.2h).
    PaidObjectReadAfterMove,
    /// A sacrifice nobody could make counts as made (wrong, CR 118.12).
    MovedCountNeverNone,
    /// Any permanent given up counts as a commander (wrong, CR 118.12, 903.3).
    MovedCommanderUnread,
    /// "You may discard your hand" discards one card (CR 701.9a).
    HandPaidWithOneCard,
    /// "If you do" holds after "return up to one target" with none chosen (CR 608.2c).
    PaidMoveNothingCounts,
    /// "A copy of the blighted creature" copies the source (CR 701.68a).
    PaidCopyIsOfSource,
}

/// The compile toggle each wrong compile turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::PaidObjectReadAfterMove => "paid-object-read-after-move",
        M::MovedCountNeverNone => "moved-count-never-none",
        M::MovedCommanderUnread => "moved-commander-unread",
        M::HandPaidWithOneCard => "may-discard-hand-is-one-card",
        M::PaidMoveNothingCounts => "paid-move-nothing-counts",
        M::PaidCopyIsOfSource => "paid-copy-is-of-source",
    }
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong compile, its CR id and the scenario stems it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PaidObjectReadAfterMove,
        &["118.12"],
        &[
            "a-real-power-of-the-creature-paid-is-its-last-power",
            "a-real-cards-and-life-read-the-creature-paid",
            "a-real-token-count-is-the-toughness-of-the-creature-paid",
        ],
    ),
    (
        M::MovedCountNeverNone,
        &["118.12"],
        &["a-real-sacrifice-that-cannot-be-made-costs-seven-life"],
    ),
    (
        M::MovedCommanderUnread,
        &["118.12"],
        &["a-real-paid-permanent-that-is-no-commander-draws-two"],
    ),
    (
        M::HandPaidWithOneCard,
        &["118.12"],
        &["a-real-may-discard-your-hand-discards-every-card-and-then-draws"],
    ),
    (
        M::PaidMoveNothingCounts,
        &["118.12"],
        &[
            "a-real-return-of-up-to-one-gives-a-counter-only-when-something-was-returned",
            "a-real-exile-of-up-to-one-card-makes-a-copy-only-when-one-was-chosen",
            "a-real-cast-trigger-grants-only-when-something-was-exiled",
            "a-later-chapter-with-no-target-makes-no-return-trigger-aa913409",
            "a-first-chapter-with-no-target-makes-no-return-trigger-aa913409",
        ],
    ),
    (
        M::PaidCopyIsOfSource,
        &["701.68a"],
        &["a-real-blight-taken-makes-an-attacking-copy-of-the-blighted-creature"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::PaidObjectReadAfterMove,
        "gx-compile::routine::pay_chosen",
    ),
    (M::MovedCountNeverNone, "gx-compile::routine::sacrifice"),
    (
        M::MovedCommanderUnread,
        "gx-compile::routine::mill_this_way",
    ),
    (M::HandPaidWithOneCard, "gx-compile::routine::pay_chosen"),
    (M::PaidMoveNothingCounts, "gx-front::lower::pay::moved"),
    (M::PaidCopyIsOfSource, "gx-front::lower::lanes::paid_reads"),
];
