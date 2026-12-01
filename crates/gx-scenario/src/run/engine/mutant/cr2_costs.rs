//! `gx-scenario::run::engine::mutant::cr2_costs`: the wrong engines of the
//! wave-2 `costs` lane. Seams stub: no variants yet; the lane adds its
//! variants to `group!`, rows to `ALL` and overrides of the
//! [`Hooks`](super::hooks::Hooks) it needs. Only this group's hooks run
//! while one of its mutations is active.

group! {
    Cr2Costs;
    /// A {0} cost reads as {1}: the zero cost is not payable with nothing (CR 107.4d, 118.5).
    ZeroCostCharged,
    /// A card's {X} counts as 2 off the stack (CR 107.3g, 202.3).
    XCountsOffStack,
    /// An activated ability's life part is dropped from the cost (CR 118.1).
    CostPartDropped,
    /// An object with no mana cost has mana value 1 (CR 202.3a).
    NoCostValueOne,
    /// Every mana value reads 0 (CR 202.3).
    ManaValueZero,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::ZeroCostCharged, &["107.4d", "118.5", "118.5a", "118.3c"]),
    (M::XCountsOffStack, &["107.3g"]),
    (M::CostPartDropped, &["118.1"]),
    (M::NoCostValueOne, &["202.3a"]),
    (M::ManaValueZero, &["202.3"]),
];

impl super::hooks::Hooks for M {}
