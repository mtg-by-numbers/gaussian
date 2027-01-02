// group: EnterBecomes + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::enter_becomes`: wrong compile and runtime engine points
//! for a variable-size creature that chooses (or flips a coin for) a copiable size and
//! abilities as it enters or is turned face up (CR 614.1c, 611.2a, 613.2a, 707.2, 708.11).

group! {
    EnterBecomes;
    /// The entry's copiable form choices are dropped: the creature enters as 0/0 without
    /// choosing or flipping (wrong, CR 614.1c, 708.11).
    EnterBecomesDropped,
    /// Ties the chosen form's Layer-1a duration to a temporary copy effect's duration or
    /// makes a temporary copy permanent on turn-face-up (wrong, CR 611.2a, 708.11).
    BecomesKeepsCopyDuration,
    /// Leaves the answered `CHOSEN_SIZE_LINK` mark row behind when the choice is deferred
    /// under `OWN_DEFERRED` (wrong, CR 616.1e).
    ChosenSizeMarkLeaks,
}

/// The compile toggle of a wrong compile in this group.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::EnterBecomesDropped => Some("enter-becomes-dropped"),
        _ => None,
    }
}

/// Runtime engine points in `gx-core`.
pub const POINTS: &[(M, &str)] = &[
    (M::BecomesKeepsCopyDuration, "becomes-keeps-copy-duration"),
    (M::ChosenSizeMarkLeaks, "chosen-size-mark-leaks"),
];

/// No wrong engine is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EnterBecomesDropped,
        &["614.1c"],
        &[
            "a-real-plasma-shifter-chooses-each-form-and-copies-stack",
            "a-real-void-shifter-is-colourless-and-chooses-each-form",
            "a-real-clay-shifter-chooses-each-form-including-wall",
            "a-real-morph-shifter-chooses-size-on-entry-and-turn-up",
            "a-real-coin-sentry-flips-for-haste-or-defender-and-copies-flip-again",
            "a-real-mutate-on-top-and-under-a-chosen-form-creature",
        ],
    ),
    (
        M::BecomesKeepsCopyDuration,
        &["613.2a", "708.11"],
        &[
            "a-real-temporary-copy-of-a-variable-shifter-keeps-its-form-after-cleanup",
            "a-real-face-down-temporary-copy-turned-up-reverts-face-and-keeps-size",
            "a-real-same-turn-copy-of-temporary-copy-with-chosen-form-keeps-haste",
        ],
    ),
    (
        M::ChosenSizeMarkLeaks,
        &["614.1c"],
        &["a-real-variable-shifter-deferred-choice-leaks-no-linkset"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EnterBecomesDropped, "gx-compile::enter"),
    (
        M::BecomesKeepsCopyDuration,
        "gx-core::control::replace::entry::becomes",
    ),
    (M::ChosenSizeMarkLeaks, "gx-core::act::entering::chosen"),
];
