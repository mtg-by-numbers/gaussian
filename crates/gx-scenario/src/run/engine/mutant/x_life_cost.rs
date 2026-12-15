// group: XLifeCost + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::x_life_cost`: the wrong engine of a
//! spell's additional cost of X life (CR 107.3a, 601.2b, 119.4;
//! docs/hld/16-scenarios.md).

group! {
    XLifeCost;
    /// The life paid is nothing, whatever X is (CR 107.3a, 601.2h).
    XLifePaysNothing,
    /// X may pass the caster's life total (CR 119.4, 601.2b).
    XLifeUnbounded,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::XLifePaysNothing, "x-life-pays-nothing"),
    (M::XLifeUnbounded, "x-life-unbounded"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::XLifePaysNothing,
        &["601.2b"],
        &["a-real-spell-pays-x-life-and-reads-the-same-x"],
    ),
    (
        M::XLifeUnbounded,
        &["601.2b"],
        &[
            "an-x-life-cost-is-offered-up-to-the-life-total",
            "a-real-spell-with-x-mana-and-x-life-is-bounded-by-both",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::XLifePaysNothing, "gx-core::control::cast::x_leg"),
    (M::XLifeUnbounded, "gx-core::control::cast::x_leg"),
];
