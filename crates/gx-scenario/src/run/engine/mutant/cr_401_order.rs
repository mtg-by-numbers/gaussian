//! `gx-scenario::run::engine::mutant::cr_401_order`: wrong engines for library
//! order (CR 401.4). The group has no hooks of its own: its one mutation
//! reads the scenario's random picks wrongly (`start`'s `mutate_tape`), as an
//! engine that never shuffles the cards it puts on the bottom "in a random
//! order" would place them.

group! {
    Cr401Order;
    /// Cards put on the bottom of a library in a random order keep their
    /// top-down order: every random pick is the first card left (CR 401.4).
    RandomBottomInOrder,
}

/// No mutation here is rule-wide: `RandomBottomInOrder` applies only to
/// scenarios that put cards on the bottom in a random order.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::RandomBottomInOrder,
    &["401.4"],
    &[
        "look-take-one-rest-on-the-bottom-randomly",
        "reveal-until-a-land-puts-it-onto-the-battlefield",
    ],
)];
