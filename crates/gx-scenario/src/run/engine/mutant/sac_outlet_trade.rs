// group: SacOutletTrade + HOMES + SCOPED + POINTS
//! Engine points of a sacrifice outlet beside a source whose own mana ability
//! sacrifices it (CR 118.3, 601.2g, 701.21a; #6514): the source makes its own
//! mana or feeds the outlet, whichever the cost needs, and a creature a leg
//! tapped still feeds it.

group! {
    SacOutletTrade;
    /// The walk's first read of a self-sacrificing source decides between its
    /// own mana and the outlet's, so a cost only the other pays is not listed.
    OutletSpendsSelfSacSource,
}

pub const POINTS: &[(M, &str)] =
    &[(M::OutletSpendsSelfSacSource, "sac-outlet-spends-self-sac-source")];
pub const ALL: &[(M, &[&str])] = &[];
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::OutletSpendsSelfSacSource,
    &["601.2g"],
    &["a-real-altar-takes-a-tapped-creature-and-one-that-sacrifices-itself"],
)];
pub const HOMES: &[(M, &str)] =
    &[(M::OutletSpendsSelfSacSource, "gx-core::control::activate::potential::legs::trade")];
