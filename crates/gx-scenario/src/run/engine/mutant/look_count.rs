// group: LookCount + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::look_count`: the wrong compile of a look
//! at a number of cards the game gives (CR 401.4, 107.1b, 107.3m), a branch
//! behind `toggle::on("name")` ([`toggle`] names it).

group! {
    LookCount;
    /// A look at "as many cards as the game says" (a mana value, a power)
    /// looks at one card.
    LookCountIsOne,
    /// A triggered ability's "mana value X or less" filter reads the X of its
    /// stack object, which a trigger does not keep, so it reads 0.
    TriggerFilterReadsStackX,
}

const COUNT: &str = "look-at-a-number-read-from-the-game-and-put-the-rest-on-the-bottom-in-any-order";
const CAST_X: &str = "reveal-as-many-as-the-x-it-was-cast-with-and-put-the-rest-on-the-bottom";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::LookCountIsOne, &["401.4"], &[COUNT]),
    (M::TriggerFilterReadsStackX, &["401.4"], &[CAST_X]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::LookCountIsOne, "gx-compile::routine::m1p_look"),
    (M::TriggerFilterReadsStackX, "gx-compile::routine::operand"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::LookCountIsOne => "look-count-is-one",
        M::TriggerFilterReadsStackX => "trigger-filter-reads-stack-x",
    }
}
