// group: EngJudgeCounters + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_judge_counters`: the engine points for a mana ability that
//! removes counters from its source, as the payment judge reads it (CR 118.3, 601.2g, 602.2b; #6734).
//! Compiled in a debug build only.

group! {
    EngJudgeCounters;
    /// A mana ability that removes a counter from its source as its cost, without a tap, is taken to
    /// cost what nobody knows, so it does not pay for another ability of that source (wrong, CR
    /// 601.2g, 602.2b, 605.3a).
    JudgeCounterRemovalUnread,
    /// A counter that the play's own cost removes pays for mana as well (wrong, CR 118.3, 602.2b).
    OwnCountersPayTwice,
    /// One counter pays for any number of activations, so colours that cannot pay are listed (wrong,
    /// CR 118.3, 601.2g).
    JudgeCounterRemovalEndless,
}

/// The name each point reads.
pub const POINTS: &[(M, &str)] = &[
    (M::JudgeCounterRemovalUnread, "judge-counter-removal-unread"),
    (M::OwnCountersPayTwice, "judge-own-counters-pay-twice"),
    (M::JudgeCounterRemovalEndless, "judge-counter-removal-endless"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::JudgeCounterRemovalUnread,
        &["602.2b"],
        &["a-counter-on-the-source-pays-for-its-own-ability-with-a-tap"],
    ),
    (
        M::OwnCountersPayTwice,
        &["118.3"],
        &["a-counter-taken-for-an-ability-is-not-taken-again-for-its-mana"],
    ),
    (
        M::JudgeCounterRemovalEndless,
        &["601.2g"],
        &["one-counter-is-one-mana-however-often-it-is-asked-for"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::JudgeCounterRemovalUnread, "gx-core::control::activate::question::marks"),
    (M::OwnCountersPayTwice, "gx-core::control::activate::question::marks"),
    (M::JudgeCounterRemovalEndless, "gx-core::control::activate::question::marks"),
];
