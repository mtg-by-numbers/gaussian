// group: UntilCast + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::until_cast`: the wrong engines of an effect that lasts until a card
//! is cast from exile (CR 611.2a), each behind `gx_state::mutant::on("name")`; debug builds only. The one that
//! never ends is `effects::EffectNeverEnds`.

group! {
    UntilCast;
    /// The cast of any card ends it (wrong, CR 611.2a).
    EndsAtAnyCast,
    /// It ends as the card leaves exile without being cast too (wrong, CR 611.2a).
    EndsAsTheCardLeavesExile,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EndsAtAnyCast, "until-cast-of-any-card"),
    (M::EndsAsTheCardLeavesExile, "until-cast-ends-as-the-card-leaves"),
];

/// No wrong engine is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stems it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::EndsAtAnyCast, &["611.2a"], &["a-real-land-has-the-mana-ability-of-an-exiled-card-until-that-card-is-cast", "a-real-ability-of-a-land-lasts-while-the-exiled-card-that-gave-it-is-not-cast"]),
    (M::EndsAsTheCardLeavesExile, &["611.2a"], &["a-real-ability-of-a-land-stays-for-good-once-the-exiled-card-has-left-exile-uncast"]),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EndsAtAnyCast, "gx-core::control::cast::until_cast"),
    (M::EndsAsTheCardLeavesExile, "gx-view::ce::durations"),
];
