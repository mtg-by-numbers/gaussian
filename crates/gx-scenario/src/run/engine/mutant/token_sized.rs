// group: TokenSized + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::token_sized`: the wrong compile of "an X/X token, where X
//! is a count" (CR 111.3, 208.2, 608.2h), a branch behind `toggle::on("name")` ([`toggle`] names it).

group! {
    TokenSized;
    /// The number the token's size is set to is never read: every such token is a 1/1.
    SizedNumberLost,
    /// A size of two different numbers reads only the first: the toughness is
    /// the power too (CR 208.2, 608.2h).
    SizedToughnessIsPower,
    /// Several sized tokens make only one (CR 111.3, 608.2c).
    OnlyOneMade,
    /// A counted run of sized tokens makes one short (CR 111.3, 608.2c).
    OneTokenShort,
}

const STEM: &str = "a-real-wrath-then-token-sized-by-the-creatures-destroyed";
const PAIR: &str = "a-real-instant-makes-a-token-with-the-power-and-toughness-of-the-exiled-card";

const TWO: &str = "a-real-spell-sacrifices-x-lands-and-makes-two-tokens-of-that-size";
const SWARM: &str = "a-real-spell-makes-x-tokens-each-sized-x";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::SizedNumberLost, &["608.2h"], &[STEM, PAIR]),
    (M::SizedToughnessIsPower, &["608.2h"], &[PAIR]),
    (M::OnlyOneMade, &["608.2h"], &[TWO, SWARM]),
    (M::OneTokenShort, &["608.2h"], &[SWARM]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::SizedNumberLost, "gx-compile::routine::tokens"),
    (M::SizedToughnessIsPower, "gx-compile::routine::tokens"),
    (M::OnlyOneMade, "gx-compile::routine::tokens"),
    (M::OneTokenShort, "gx-compile::routine::tokens"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::SizedNumberLost => "token-sized-number-lost",
        M::SizedToughnessIsPower => "token-sized-toughness-is-power",
        M::OnlyOneMade => "token-sized-count-one",
        M::OneTokenShort => "token-sized-count-short",
    }
}
