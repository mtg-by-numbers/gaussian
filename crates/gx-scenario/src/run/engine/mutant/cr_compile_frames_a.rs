//! `gx-scenario::run::engine::mutant::cr_compile_frames_a`: wrong compiles of
//! the card frames (CR 716.1, 716.2). A variant is a one-line wrong branch in
//! `gx-compile` behind `toggle::on("name")`, turned on while the scenario's
//! `oracle` card table is built ([`toggle`] names it).

group! {
    CrCompileFramesA;
    /// The compile gives an Adventure's inset row the creature's card types, so
    /// the Adventure is a creature spell, not an instant or sorcery
    /// (CR 716.1, 716.2).
    AdventureInsetTakesMainTypes,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::AdventureInsetTakesMainTypes,
    &["716.1", "716.2"],
    &["an-adventurer-inset-is-an-instant-or-sorcery-with-its-own-cost"],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(M::AdventureInsetTakesMainTypes, "gx-compile::layout")];

/// The toggle name a wrong compile turns on in `gx_front::toggle` and
/// `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::AdventureInsetTakesMainTypes => "adventure-inset-takes-main-types",
    }
}
