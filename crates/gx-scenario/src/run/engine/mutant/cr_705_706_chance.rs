// group: Cr705706Chance + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_705_706_chance`: wrong engines for
//! CR 705.3, 706.2a, 706.2b, and 706.6.

group! {
    Cr705706Chance;
    /// Ignores an effect stating a coin flip's outcome (wrong, CR 705.3).
    CoinStatedResultIgnored,
    /// Withholds mana abilities before applying a paid die modifier (wrong, CR 706.2a).
    DieModNoManaWindow,
    /// Orders numerical die additions ahead of die rerolls (wrong, CR 706.2b).
    DieAddBeforeReroll,
    /// Leaves an ignored die roll in the batch so triggers still fire (wrong, CR 706.6).
    IgnoredDieStillTriggers,
}

pub const POINTS: &[(M, &str)] = &[
    (M::CoinStatedResultIgnored, "coin-stated-result-ignored"),
    (M::DieModNoManaWindow, "die-mod-no-mana-window"),
    (M::DieAddBeforeReroll, "die-add-before-reroll"),
    (M::IgnoredDieStillTriggers, "ignored-die-still-triggers"),
];

pub const ALL: &[(M, &[&str])] = &[];

pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::CoinStatedResultIgnored, &["705.3"], &["an-effect-states-the-result-of-a-coin-flip"]),
    (M::DieModNoManaWindow, &["706.2a"], &["die-modifiers-rerolls-costs-and-order"]),
    (M::DieAddBeforeReroll, &["706.2b"], &["die-modifiers-rerolls-costs-and-order"]),
    (M::IgnoredDieStillTriggers, &["706.6"], &["an-ignored-die-roll-triggers-nothing"]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::CoinStatedResultIgnored, "gx-core::replace::chance"),
    (M::DieModNoManaWindow, "gx-core::replace::chance"),
    (M::DieAddBeforeReroll, "gx-core::replace::chance"),
    (M::IgnoredDieStillTriggers, "gx-core::replace::chance"),
];
