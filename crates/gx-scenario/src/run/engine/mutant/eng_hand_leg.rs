// group: EngHandLeg + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_hand_leg`: the engine points for the
//! hand cards a mana ability's cost may take, given what the mana is for (CR
//! 601.2a, 601.2g-h, 602.2b, 118.3, 118.10; #6751, #6655, #6755). A variant is
//! a one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngHandLeg;
    /// One more card stays in the hand than what the mana is for needs (wrong,
    /// CR 601.2g, 602.2b, 605.3a: the last hand card may be discarded for mana).
    LastHandCardIsKept,
    /// The card being cast pays for its own mana (wrong, CR 601.2a, 118.3: it
    /// is on the stack before any mana ability is activated).
    HandLegTakesTheCardCast,
    /// The hand card a special action or an ability is worked from pays for
    /// that action's mana (wrong, CR 116.2h, 118.3).
    HandLegTakesTheCardWorked,
    /// A hand card the cost itself takes also pays for mana (wrong, CR 118.3,
    /// 118.10, 601.2h).
    HandLegTakesTheCostCard,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LastHandCardIsKept, "hand-leg-keeps-one-more"),
    (M::HandLegTakesTheCardCast, "hand-leg-takes-the-card-cast"),
    (M::HandLegTakesTheCardWorked, "hand-leg-takes-the-card-worked"),
    (M::HandLegTakesTheCostCard, "hand-leg-takes-the-cost-card"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LastHandCardIsKept,
        &["601.2g", "602.2b", "605.3a"],
        &[
            "a-cast-window-lets-the-last-hand-card-pay-for-mana",
            "the-largest-x-counts-every-other-hand-card",
            "a-hand-card-pays-for-a-spell-beside-a-condition-that-was-read",
            "an-activation-is-paid-with-the-last-hand-card",
            "an-activation-that-discards-is-paid-with-two-hand-cards",
            "an-unless-cost-is-paid-with-the-last-hand-card",
            "a-face-down-creature-turns-up-with-the-last-hand-card",
            "retrace-is-paid-with-a-land-and-another-hand-card",
        ],
    ),
    (
        M::HandLegTakesTheCardCast,
        &["118.3"],
        &[
            "a-spell-does-not-discard-itself-for-its-own-mana",
            "a-spell-that-discards-a-card-or-costs-more-is-not-discarded-for-its-own-mana",
            "a-spell-that-shows-a-card-or-costs-more-is-not-discarded-for-its-own-mana",
            "an-older-spell-that-shows-a-card-or-costs-more-is-not-discarded-for-its-own-mana",
        ],
    ),
    (
        M::HandLegTakesTheCardWorked,
        &["116.2h", "118.3"],
        &["a-card-is-not-discarded-to-foretell-itself"],
    ),
    (
        M::HandLegTakesTheCostCard,
        &["118.3", "118.10"],
        &[
            "a-discard-cost-and-a-mana-ability-need-two-hand-cards",
            "a-card-discarded-for-mana-is-not-beheld-for-a-cast-from-the-library",
            "a-hand-card-is-the-discard-or-the-mana-of-a-cast-from-the-library",
            "a-hand-card-is-the-discard-or-the-mana-of-the-tax-on-a-free-cast",
            "an-activation-that-discards-needs-a-second-card-for-mana",
            "retrace-needs-the-land-it-discards-beside-the-mana",
            "jump-start-needs-the-card-it-discards-beside-the-mana",
            "a-card-discarded-for-mana-is-not-shown-for-the-cost-too",
            "a-card-shown-for-a-cost-is-not-discarded-for-its-seventh-mana",
            "a-card-shown-for-a-cost-is-not-discarded-for-the-seventh-mana-of-a-cast-from-a-graveyard",
            "a-hand-card-is-its-mana-or-the-discard-not-both",
            "the-last-hand-card-is-the-discard-or-the-mana-of-a-hybrid-spell-in-a-graveyard",
            "the-last-hand-card-is-the-discard-or-the-mana-of-a-hybrid-spell-on-the-library",
            "a-real-warrior-is-not-paid-by-the-one-card-that-is-its-mana-too",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::LastHandCardIsKept,
        "gx-core::control::activate::potential::legs::held",
    ),
    (
        M::HandLegTakesTheCardCast,
        "gx-core::control::activate::potential::legs::held",
    ),
    (
        M::HandLegTakesTheCardWorked,
        "gx-core::control::activate::potential::legs::held",
    ),
    (
        M::HandLegTakesTheCostCard,
        "gx-core::control::activate::potential::legs::held",
    ),
];
