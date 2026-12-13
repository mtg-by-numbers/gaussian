// group: ChooseWhenYouDo + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::choose_when_you_do`: the wrong compile of
//! "you may tap (or exile) N things. When you do, ..." (CR 118.12, 603.12, 608.2d).

group! {
    ChooseWhenYouDo;
    /// The second trigger is put with nothing paid (wrong, CR 118.12).
    WhenYouDoWithoutTheTap,
    /// One thing fewer than asked is tapped (wrong, CR 608.2d: N or nothing).
    TapFewerThanAsked,
    /// The payment is made as the second trigger resolves, after its target
    /// was chosen (wrong, CR 603.12, 603.3d).
    WhenYouDoTargetTooEarly,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::WhenYouDoWithoutTheTap,
        &["118.12"],
        &["a-real-optional-tap-of-two-gives-the-second-trigger-after-the-tap"],
    ),
    (
        M::TapFewerThanAsked,
        &["118.12"],
        &["a-real-optional-tap-of-two-with-one-untapped-asks-nothing"],
    ),
    (
        M::WhenYouDoTargetTooEarly,
        &["118.12"],
        &["a-real-exile-of-two-cards-then-the-target-is-chosen-among-the-rest"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::WhenYouDoWithoutTheTap, "gx-compile::routine::reflexive"),
    (M::TapFewerThanAsked, "gx-compile::routine::reflexive"),
    (M::WhenYouDoTargetTooEarly, "gx-compile::routine::reflexive"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::WhenYouDoWithoutTheTap => "when-you-do-without-the-tap",
        M::TapFewerThanAsked => "tap-fewer-than-asked",
        M::WhenYouDoTargetTooEarly => "when-you-do-target-too-early",
    }
}
