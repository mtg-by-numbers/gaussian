// group: MayBecame + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::may_became`: the wrong compile of "you may
//! exile it" for the card the trigger's source became (CR 608.2d, 400.7e), a
//! `toggle::on("name")` branch in `gx-compile::routine::flow::may` ([`toggle`]
//! names it), turned on while the scenario's `oracle` card table is built.

group! {
    MayBecame;
    /// The question is asked though no card the source became is left in the
    /// zone its event named (wrong, CR 608.2d).
    MayBecameAsks,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems that must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::MayBecameAsks,
    &["608.2d"],
    &[
        "a-may-exile-it-is-not-asked-again-for-a-card-already-exiled",
        "a-real-card-that-left-its-graveyard-is-not-asked-about",
        "a-real-attacker-that-left-the-battlefield-is-not-asked-about",
    ],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(M::MayBecameAsks, "gx-compile::routine::flow::may")];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::MayBecameAsks => "may-became-asks",
    }
}
