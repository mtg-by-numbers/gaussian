// group: XCardsCost + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::x_cards_cost`: the wrong engine of a
//! spell's additional cost of X cards, discarded or exiled from the graveyard,
//! or of X creatures sacrificed, and the "X target" word that reads it
//! (CR 107.3a, 601.2b, 701.9a, 406.2; docs/hld/16-scenarios.md).

group! {
    XCardsCost;
    /// X may pass the cards in the caster's hand by one (CR 601.2b, 701.9a).
    XDiscardUnbounded,
    /// X may pass the cards in the caster's graveyard by one (CR 601.2b, 406.2).
    XExileUnbounded,
    /// X may pass the creatures the caster controls by one (CR 601.2b, 701.21a).
    SacrificeXUnbounded,
    /// An X no mana symbol shows is not held to the legal targets of an "X
    /// target" word: X is offered up to the cost alone (CR 601.2c, 107.3a).
    CostXCountSkipped,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::XDiscardUnbounded, "x-discard-unbounded"),
    (M::XExileUnbounded, "x-exile-unbounded"),
    (M::SacrificeXUnbounded, "x-sacrifice-unbounded"),
    (M::CostXCountSkipped, "x-cost-count-unbounded"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::XDiscardUnbounded,
        &["601.2b"],
        &["a-discard-x-cost-is-offered-up-to-the-cards-in-hand"],
    ),
    (
        M::XExileUnbounded,
        &["601.2b"],
        &["an-exile-x-cost-with-x-mana-is-bounded-by-both"],
    ),
    (
        M::SacrificeXUnbounded,
        &["601.2b"],
        &["a-sacrifice-x-cost-is-offered-up-to-the-creatures-you-control"],
    ),
    (
        M::CostXCountSkipped,
        &["601.2c"],
        &[
            "a-real-spell-discards-x-lands-and-destroys-x-target-lands",
            "a-real-spell-discards-x-cards-and-returns-x-cards-it-can-target",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::XDiscardUnbounded, "gx-core::control::cast::x_leg"),
    (M::XExileUnbounded, "gx-core::control::cast::x_leg"),
    (M::SacrificeXUnbounded, "gx-core::control::cast::x_leg"),
    (M::CostXCountSkipped, "gx-core::control::cast::candidates::feasible::x"),
];
