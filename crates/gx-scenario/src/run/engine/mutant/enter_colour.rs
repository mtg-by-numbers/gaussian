// group: EnterColour + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::enter_colour`: the wrong compile of an
//! entry choice of "a colour other than X" (CR 614.1c, 105.1). A variant is a
//! one-line wrong branch in `gx-compile` behind `toggle::on("name")`, turned
//! on while the scenario's `oracle` card table is built ([`toggle`] names it).

group! {
    EnterColour;
    /// The excluded colour is offered: the entry keeps no excluded colour, so
    /// the choice is one of all five (wrong, CR 105.1, 614.1c).
    ExcludedColourOffered,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ExcludedColourOffered,
    &["614.1c"],
    &["a-real-land-chooses-a-colour-other-than-its-own"],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(M::ExcludedColourOffered, "gx-compile::enter")];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ExcludedColourOffered => "enter-excluded-colour-offered",
    }
}
