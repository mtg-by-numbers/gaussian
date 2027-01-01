// group: WhenYouDoAct + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::when_you_do_act`: the wrong compiles of a "when you do" after an
//! attachment, a change of control or excess damage (CR 120.10, 603.12, 701.3a).

group! {
    WhenYouDoAct;
    /// It triggers though nothing became attached (wrong, CR 603.12, 701.3a).
    AttachedWhenUntested,
    /// It triggers though nobody gained control (wrong, CR 603.12, 608.2c).
    GivenWhenUntested,
    /// It triggers for any damage (wrong, CR 120.10).
    ExcessWhenUntested,
    /// "That amount of excess damage" is 0 (wrong, CR 120.10, 603.12).
    ExcessWhenNumberLost,
    /// It triggers once, however many tokens a replacement made of one (wrong, CR 603.12, 614.6).
    OneTriggerForDoubledTokens,
    /// A token made in place of the one described, or besides it, counts as that one (wrong, CR 603.12, 614.6).
    OtherTokensCountAsMade,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AttachedWhenUntested,
        &["603.3d"],
        &[
            "a-real-equipment-gone-before-it-attaches-makes-no-creature-fight",
            "a-real-king-whose-equipment-is-already-there-or-gone-strikes-nobody",
        ],
    ),
    (
        M::GivenWhenUntested,
        &["110.1"],
        &["a-real-robot-gone-before-it-is-given-draws-nothing"],
    ),
    (
        M::ExcessWhenUntested,
        &["120.10"],
        &[
            "a-real-fight-with-just-lethal-damage-destroys-no-artifact",
            "a-real-fire-with-no-excess-damage-destroys-nothing",
        ],
    ),
    (
        M::ExcessWhenNumberLost,
        &["603.3d"],
        &[
            "a-real-fire-destroys-an-artifact-of-no-more-than-its-excess-damage",
            "a-real-fire-counts-its-excess-damage-to-a-planeswalker",
        ],
    ),
    (
        M::OneTriggerForDoubledTokens,
        &["603.3d"],
        &[
            "a-real-doubled-token-triggers-for-each-one-with-a-target-of-its-own",
            "each-of-two-real-axes-made-at-once-is-attached",
            "one-of-two-real-inklings-just-made-is-chosen-to-take-the-equipment",
        ],
    ),
    (
        M::OtherTokensCountAsMade,
        &["614.6"],
        &[
            "a-real-token-made-with-two-of-other-kinds-triggers-once",
            "a-real-token-replaced-by-another-triggers-nothing",
            "a-real-two-token-spell-replaced-by-other-tokens-triggers-nothing",
            "a-real-two-token-entry-replaced-by-other-tokens-triggers-nothing",
            "a-real-copy-of-a-two-token-spell-replaced-triggers-nothing",
        ],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AttachedWhenUntested, "gx-compile::routine::reflexive"),
    (M::GivenWhenUntested, "gx-front::lower::players::chosen"),
    (M::ExcessWhenUntested, "gx-front::lower::lanes::m1_t12"),
    (M::ExcessWhenNumberLost, "gx-compile::routine::reflexive"),
    (
        M::OneTriggerForDoubledTokens,
        "gx-compile::routine::reflexive",
    ),
    (M::OtherTokensCountAsMade, "gx-compile::routine::reflexive"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` or `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::AttachedWhenUntested => "attached-when-untested",
        M::GivenWhenUntested => "given-when-untested",
        M::ExcessWhenUntested => "excess-when-untested",
        M::ExcessWhenNumberLost => "excess-when-number-lost",
        M::OneTriggerForDoubledTokens => "one-trigger-for-doubled-tokens",
        M::OtherTokensCountAsMade => "other-tokens-count-as-made",
    }
}
