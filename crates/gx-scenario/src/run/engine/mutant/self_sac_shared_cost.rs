// group: SelfSacSharedCost + HOMES + SCOPED + POINTS
//! Engine points of a sacrifice outlet beside a source whose own mana ability
//! sacrifices it and also takes a cost other sources share: a hand card,
//! another object, or life (CR 118.3, 601.2g, 605.3a; #6528). The source
//! makes its own mana or feeds the outlet, whichever the cost needs.

group! {
    SelfSacSharedCost;
    /// Such a source is not traded with the outlet, so the walk's first read of
    /// it decides between its own mana and the outlet's, and a cost only the
    /// other pays is not listed (wrong, CR 118.3, 601.2g).
    SharedCostUntraded,
}

pub const POINTS: &[(M, &str)] = &[(M::SharedCostUntraded, "self-sac-shared-cost-untraded")];
pub const ALL: &[(M, &[&str])] = &[];
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::SharedCostUntraded,
    &["601.2g"],
    &["a-real-discarding-creature-feeds-the-altar-instead-of-its-own-mana"],
)];
pub const HOMES: &[(M, &str)] =
    &[(M::SharedCostUntraded, "gx-core::control::activate::potential::legs::trade")];
