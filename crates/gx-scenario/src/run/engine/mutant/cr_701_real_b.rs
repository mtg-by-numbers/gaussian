// group: Cr701RealB + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_701_real_b`: a wrong engine of its own
//! for a keyword-action id that a real compiled card already shows (#4823). It
//! is a wrong compile behind `toggle::on("name")` in `gx-compile` ([`toggle`]
//! names it), turned on while the scenario's `oracle` card table is built.
//! Compiled in a debug build only.

group! {
    Cr701RealB;
    /// For a permanent that has left the battlefield the draw goes to its last
    /// controller but the discard to the next seat (wrong, CR 701.50b).
    ConniveGoneNextSeat,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail on an `[expect]`
/// fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ConniveGoneNextSeat,
    &["701.50b"],
    &["a-real-connive-by-a-gone-permanent-still-draws-and-discards"],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(M::ConniveGoneNextSeat, "gx-compile::routine::keyword_act")];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ConniveGoneNextSeat => "connive-gone-next-seat",
    }
}
