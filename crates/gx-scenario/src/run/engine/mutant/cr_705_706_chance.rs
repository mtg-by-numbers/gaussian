// group: Cr705706Chance + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_705_706_chance`: wrong engines for
//! CR 705.3.

group! {
    Cr705706Chance;
    /// Ignores an effect stating a coin flip's outcome (wrong, CR 705.3).
    CoinStatedResultIgnored,
}

pub const POINTS: &[(M, &str)] = &[(M::CoinStatedResultIgnored, "coin-stated-result-ignored")];

pub const ALL: &[(M, &[&str])] = &[];

pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::CoinStatedResultIgnored,
    &["705.3"],
    &["an-effect-states-the-result-of-a-coin-flip"],
)];

pub const HOMES: &[(M, &str)] = &[(M::CoinStatedResultIgnored, "gx-core::replace::chance")];
