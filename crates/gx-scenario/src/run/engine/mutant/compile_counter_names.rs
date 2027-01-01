// group: CompileCounterNames + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::compile_counter_names`: the wrong ids of two counter
//! kinds the rules give a meaning (CR 122.1c, 122.1h), each a `toggle::on("name")` branch in
//! `gx_compile::routine::counter` ([`toggle`]).

group! {
    CompileCounterNames;
    /// A shield counter is a kind without a rules meaning: it replaces nothing (wrong,
    /// CR 122.1c).
    ShieldCounterIsPlain,
    /// A finality counter is put as a shield counter: the creature survives and is not
    /// exiled (wrong, CR 122.1h).
    FinalityCounterIsShield,
    /// Two counter names that few cards use are one kind in a program that has both (wrong, CR 122.1).
    RareCountersShareOnePlace,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ShieldCounterIsPlain,
        &["122.1c"],
        &[
            "a-real-creature-enters-with-a-shield-counter-that-pays-for-one-destruction",
            "a-real-shield-counter-is-removed-in-place-of-a-spells-damage",
            "real-spells-put-shield-counters-that-a-destruction-of-all-spends",
        ],
    ),
    (
        M::FinalityCounterIsShield,
        &["122.1h"],
        &[
            "a-real-finality-counter-does-not-change-a-return-to-hand",
            "a-real-returned-creature-with-a-finality-counter-is-exiled-and-does-not-die",
        ],
    ),
    (
        M::RareCountersShareOnePlace,
        &["122.6"],
        &["two-rare-counter-names-in-one-game-are-two-kinds"],
    ),
];

/// The module each wrong lowering breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ShieldCounterIsPlain, "gx-compile::routine::counter"),
    (M::FinalityCounterIsShield, "gx-compile::routine::counter"),
    (M::RareCountersShareOnePlace, "gx-compile::filter::subtypes"),
];

/// The toggle name a wrong lowering turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ShieldCounterIsPlain => "shield-counter-is-plain",
        M::FinalityCounterIsShield => "finality-counter-is-shield",
        M::RareCountersShareOnePlace => "rare-counters-share-one-place",
    }
}
