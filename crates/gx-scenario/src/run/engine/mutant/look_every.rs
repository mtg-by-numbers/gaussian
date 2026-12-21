// group: LookEvery + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::look_every`: the wrong compile of a look or
//! reveal that takes every card that passes (CR 608.2d, 701.20a, 401.4), a branch
//! behind `toggle::on("name")` ([`toggle`] names it).

group! {
    LookEvery;
    /// A take of every revealed card that passes is asked as a pick list, one
    /// card at a time, though the player has nothing to choose (wrong, CR 608.2d).
    EveryCardTakeAsked,
}

const ALL_PERMANENTS: &str =
    "a-real-reveal-that-puts-every-revealed-permanent-onto-the-battlefield-asks-no-order";
const SPELL_TO_BOTTOM: &str =
    "a-real-reveal-puts-its-permanents-onto-the-battlefield-and-a-spell-card-on-the-bottom-unasked";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::EveryCardTakeAsked,
    &["401.4"],
    &[ALL_PERMANENTS, SPELL_TO_BOTTOM],
)];

pub const HOMES: &[(M, &str)] = &[(M::EveryCardTakeAsked, "gx-compile::routine::m1p_look")];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::EveryCardTakeAsked => "every-card-take-asked",
    }
}
