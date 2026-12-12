// group: M1pCountedColour + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::m1p_counted_colour`: the wrong compile of
//! a counted number of mana of one chosen colour (CR 106.1, 106.4, 605.1a). A
//! variant is a one-line wrong branch in `gx-compile` behind
//! `toggle::on("name")`, turned on while the scenario's `oracle` card table is
//! built ([`toggle`] names it).

group! {
    M1pCountedColour;
    /// A counted number of mana of one chosen colour makes its first colour
    /// only: the source has no ability for the others (wrong, CR 106.1, 605.1a).
    CountedColourFirstOnly,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::CountedColourFirstOnly,
    &["605.3b"],
    &["a-counted-mana-of-one-chosen-colour-pays-each-colour"],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(M::CountedColourFirstOnly, "gx-compile::routine::mana_choices")];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::CountedColourFirstOnly => "mana-counted-colour-first-only",
    }
}
