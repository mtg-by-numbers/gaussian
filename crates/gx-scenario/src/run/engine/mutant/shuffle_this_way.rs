// group: ShuffleThisWay + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::shuffle_this_way`: the wrong compile of "shuffle
//! the cards from a zone into your library" whose cards a later instruction reads
//! (CR 701.24a, 608.2c), a branch behind `toggle::on("name")` ([`toggle`] names it).

group! {
    ShuffleThisWay;
    /// The cards a shuffle-in put on top of the library stay there: the
    /// library is never shuffled (CR 701.24a).
    ShuffledSetNotShuffled,
}

const STEM: &str = "a-real-graveyard-shuffle-gains-life-for-the-nonland-cards-that-went-in";
const HAND: &str = "a-real-enter-trigger-shuffles-the-hand-in-and-draws-that-many";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::ShuffledSetNotShuffled, &["701.24a"], &[STEM, HAND]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::ShuffledSetNotShuffled, "gx-compile::routine::dest"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ShuffledSetNotShuffled => "shuffle-in-set-not-shuffled",
    }
}
