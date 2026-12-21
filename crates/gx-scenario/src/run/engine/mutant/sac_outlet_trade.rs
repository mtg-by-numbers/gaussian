// group: SacOutletTrade + HOMES + SCOPED + POINTS
//! Engine points of a sacrifice outlet beside a source whose own mana ability
//! sacrifices it (CR 118.3, 601.2g, 701.21a; #6514): the source makes its own
//! mana or feeds the outlet, whichever the cost needs, and a creature a leg
//! tapped still feeds it. Two outlets of different yields split the
//! permanents both may take (#6403).

group! {
    SacOutletTrade;
    /// The walk's first read of a self-sacrificing source decides between its
    /// own mana and the outlet's, so a cost only the other pays is not listed.
    OutletSpendsSelfSacSource,
    /// The outlet the walk reads first keeps every permanent it took, so a
    /// cost only the other outlet's units pay is not listed.
    OutletSwapNeverPaired,
}

pub const POINTS: &[(M, &str)] = &[
    (M::OutletSpendsSelfSacSource, "sac-outlet-spends-self-sac-source"),
    (M::OutletSwapNeverPaired, "outlet-swap-never-paired"),
];
pub const ALL: &[(M, &[&str])] = &[];
const ALTAR: &str = "a-real-altar-takes-a-tapped-creature-and-one-that-sacrifices-itself";
const PAIR: &str = "a-real-pair-of-outlets-split-the-creatures-a-cast-needs";
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::OutletSpendsSelfSacSource, &["601.2g"], &[ALTAR]),
    (M::OutletSwapNeverPaired, &["601.2g"], &[PAIR]),
];
const TRADE: &str = "gx-core::control::activate::potential::legs::trade";
pub const HOMES: &[(M, &str)] = &[
    (M::OutletSpendsSelfSacSource, TRADE),
    (M::OutletSwapNeverPaired, TRADE),
];
